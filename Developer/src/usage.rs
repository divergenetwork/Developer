//! Usage trackers: the memory and the disk that something the calling
//! agent owns is using, asked for again and again for a while, kept,
//! and read back as statistics.
//!
//! The daemon answers how much a container is using at the instant it
//! is asked, and keeps nothing of it: no last answer, no peak, no
//! mean. A tracker asks every few seconds and keeps each answer, so
//! that an agent can run something and then read what it cost.
//!
//! The rules:
//!
//! 1. **A tracker is of one thing the caller owns**: an agent or a
//!    standalone tool it made, or a dependency tool that an agent it
//!    made declares. See [`target`](crate::target). It is the agent's
//!    that started it, and no other agent reads it or stops it.
//! 2. **It runs for the time it was started with**, at most
//!    [`LONGEST`] seconds, and is stopped sooner by its agent. Every
//!    `interval_seconds`, from 1 to [`SLOWEST`], it asks the daemon
//!    for the memory and for the disk, and keeps one sample of both.
//! 3. **One thing has one running tracker of an agent's.** Starting
//!    another stops the first. An agent has at most [`RUNNING`]
//!    running at once.
//! 4. **Asking is no use of the container.** It starts nothing, and
//!    keeps nothing from being stopped as idle. A container that is
//!    not running is a sample that says so, with no count: a lazy tool
//!    is counted only while it is up.
//! 5. **A provider that does not count is not asked.** The tracker
//!    then says that count is unsupported, and has no samples of it.
//! 6. **A thing that is gone ends its tracker**, which says why. What
//!    was kept of it is still read.
//! 7. **What is kept is kept in the database**: a tracker and its
//!    samples outlive the container of this tool. A tracker that was
//!    running when the container stopped goes on when it next starts,
//!    with no samples of the time between.
//! 8. **While a tracker runs, this tool holds a list open on the
//!    daemon**, which is what keeps its own container from being
//!    stopped as idle with a tracker still running.
//! 9. **An agent keeps its last [`KEPT`] ended trackers.** An older
//!    one is forgotten, with its samples, when a new one is started.

use std::time::Duration;

use diverge_sdk::daemon::endpoints as daemon;
use diverge_sdk::daemon::endpoints::standalone_tools::list::client::request::{Filter, Frame as Held};
use diverge_sdk::daemon::endpoints::standalone_tools::list::server::response::Frame as Change;
use diverge_sdk::daemon::usage::Frame as Counted;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row as _};

use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::store::failed;
use crate::target::{self, Reached, Target};
use crate::{dependencies, image, register, templates};

/// How long a tracker runs at most, in seconds: rule 2.
pub const LONGEST: u64 = 3600;

/// How often a tracker asks, in seconds, where it is told no other.
pub const EVERY: u64 = 5;

/// The longest a tracker waits between two askings, in seconds.
pub const SLOWEST: u64 = 60;

/// How many trackers of one agent's run at once at most: rule 3.
pub const RUNNING: i64 = 16;

/// How many ended trackers of one agent's are kept: rule 9.
pub const KEPT: i64 = 100;

/// How many samples a page of them holds at most, and where it is told
/// no other.
const PAGE: u64 = 1000;

/// This instant, in seconds since 1970, as the database has it.
macro_rules! now {
    () => {
        "extract(epoch from clock_timestamp())::float8"
    };
}

/// What follows an instant in seconds, to write it as RFC 3339.
macro_rules! written {
    () => {
        ") at time zone 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')"
    };
}

/// The trackers: rules 1 to 3 and 7. `developer` is the Developer tool
/// that asks for it; `every` the seconds between two askings; and
/// `because` why it ended, where it did not run its time out.
pub const TRACKERS: &str = concat!(
    "create table if not exists usage_trackers (id bigint generated always as identity primary key, namespace text not null, agent_template text not null, agent_index bigint not null, developer text not null, ",
    "kind text not null, template text not null, index bigint, owner_template text, owner_index bigint, every bigint not null, started double precision not null default ",
    now!(),
    ", ends double precision not null, stopped double precision, because text, memory_allotted bigint, disk_allotted bigint, memory_unsupported boolean not null default false, disk_unsupported boolean not null default false)"
);

/// An agent's trackers, found by the agent.
pub const OWNERS: &str = "create index if not exists usage_trackers_owner on usage_trackers (namespace, agent_template, agent_index, id)";

/// The samples of a tracker, numbered from 1 in the order they were
/// taken: rule 2. They go with their tracker: rule 9.
pub const SAMPLES: &str = concat!(
    "create table if not exists usage_samples (tracker bigint not null references usage_trackers (id) on delete cascade, n bigint not null, taken double precision not null default ",
    now!(),
    ", deployed boolean not null, memory bigint, disk bigint, primary key (tracker, n))"
);

/// `start_usage_tracker`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Start {
    /// What is tracked: `{"type": "agent", "template", "index"}`,
    /// `{"type": "standalone_tool", "template", "index"}`, or
    /// `{"type": "dependency_tool", "template", "owner"}`, `owner` the
    /// agent whose own it is, absent for one that agents share.
    pub of: Target,
    /// How long it runs, in seconds: 1 to 3600.
    pub duration_seconds: u64,
    /// How often it asks, in seconds: 1 to 60. Absent, 5.
    #[serde(default)]
    pub interval_seconds: Option<u64>,
}

/// The parameters of a tool that names one tracker.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct One {
    /// The tracker, by its number, as `start_usage_tracker` answered
    /// it.
    pub tracker: u64,
}

/// `list_usage_trackers`'s parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the trackers after this one, by its number. The last
    /// `tracker` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<u64>,
    /// List only the trackers before this one. Alone, it asks for the
    /// page that ends just before it.
    #[serde(default)]
    pub before: Option<u64>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// `list_usage_samples`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Samples {
    /// The tracker, by its number.
    pub tracker: u64,
    /// List only the samples after this one, by its `n`. The last `n`
    /// of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<u64>,
    /// List only the samples before this one. Alone, it asks for the
    /// page that ends just before it: the newest, where it is past the
    /// last.
    #[serde(default)]
    pub before: Option<u64>,
    /// How many to answer at most: 1 to 1000. Absent, 1000.
    #[serde(default)]
    pub count: Option<u64>,
}

/// A number, as the database keeps one.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// What names a thing, as a tracker's row keeps it: its kind, its
/// template, its number, and for a dependency tool its owner.
fn kept(reached: &Reached) -> (&'static str, &str, Option<i64>, Option<&str>, Option<i64>) {
    match reached {
        Reached::Agent { template, index } => ("agent", template, Some(signed(*index)), None, None),
        Reached::Tool { template, index } => ("standalone_tool", template, Some(signed(*index)), None, None),
        Reached::Dependency { template, owner: Some((agent, index)) } => ("dependency_tool", template, None, Some(agent), Some(signed(*index))),
        Reached::Dependency { template, owner: None } => ("dependency_tool", template, None, None, None),
    }
}

/// The thing a tracker's row is of.
fn of(row: &PgRow) -> Result<Reached, String> {
    let number = |name: &str| row.try_get::<Option<i64>, _>(name).map(|number| number.map(|number| u64::try_from(number).unwrap_or(0))).map_err(failed);
    let (kind, template): (String, String) = (row.try_get("kind").map_err(failed)?, row.try_get("template").map_err(failed)?);
    match kind.as_str() {
        "agent" => Ok(Reached::Agent { template, index: number("index")?.unwrap_or(0) }),
        "standalone_tool" => Ok(Reached::Tool { template, index: number("index")?.unwrap_or(0) }),
        _ => {
            let agent: Option<String> = row.try_get("owner_template").map_err(failed)?;
            Ok(Reached::Dependency { template, owner: agent.zip(number("owner_index")?) })
        }
    }
}

/// Begin a tracker of `reached` for `whose`, asked for by the tool
/// `developer`, every `every` seconds for `seconds`: rules 2, 3 and 9.
/// Its number, and the number of the one it stopped, if any.
pub async fn begin(pool: &PgPool, whose: Whose<'_>, developer: &str, reached: &Reached, every: u64, seconds: u64, allotted: (Option<u64>, Option<u64>)) -> Result<(i64, Option<i64>), String> {
    let (kind, template, index, owner_template, owner_index) = kept(reached);
    let mut transaction = pool.begin().await.map_err(failed)?;
    // What is decided of an agent's trackers is decided one at a time.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 0))").bind(format!("usage\n{}\n{}\n{}", whose.namespace, whose.owner.template, whose.owner.index)).execute(&mut *transaction).await.map_err(failed)?;
    // Rule 3: one thing has one running tracker.
    let replaced: Option<i64> = sqlx::query(concat!(
        "update usage_trackers set stopped = ",
        now!(),
        ", because = 'replaced' where namespace = $1 and agent_template = $2 and agent_index = $3 and kind = $4 and template = $5 and index is not distinct from $6 and owner_template is not distinct from $7 and owner_index is not distinct from $8 and stopped is null and ends > ",
        now!(),
        " returning id"
    ))
    .bind(whose.namespace)
    .bind(&whose.owner.template)
    .bind(signed(whose.owner.index))
    .bind(kind)
    .bind(template)
    .bind(index)
    .bind(owner_template)
    .bind(owner_index)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(failed)?
    .map(|row| row.get(0));
    let running: i64 = sqlx::query(concat!("select count(*) from usage_trackers where namespace = $1 and agent_template = $2 and agent_index = $3 and stopped is null and ends > ", now!()))
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .fetch_one(&mut *transaction)
        .await
        .map_err(failed)?
        .get(0);
    if running >= RUNNING {
        return Err(format!("this agent has {RUNNING} trackers running, which is as many as run at once: stop one with `stop_usage_tracker`, or wait for one to end"));
    }
    let id: i64 = sqlx::query(concat!(
        "insert into usage_trackers (namespace, agent_template, agent_index, developer, kind, template, index, owner_template, owner_index, every, ends, memory_allotted, disk_allotted) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, ",
        now!(),
        " + $11, $12, $13) returning id"
    ))
    .bind(whose.namespace)
    .bind(&whose.owner.template)
    .bind(signed(whose.owner.index))
    .bind(developer)
    .bind(kind)
    .bind(template)
    .bind(index)
    .bind(owner_template)
    .bind(owner_index)
    .bind(signed(every))
    .bind(seconds as f64)
    .bind(allotted.0.map(signed))
    .bind(allotted.1.map(signed))
    .fetch_one(&mut *transaction)
    .await
    .map_err(failed)?
    .get(0);
    // Rule 9.
    sqlx::query(concat!(
        "delete from usage_trackers where id in (select id from usage_trackers where namespace = $1 and agent_template = $2 and agent_index = $3 and (stopped is not null or ends <= ",
        now!(),
        ") order by id desc offset $4)"
    ))
    .bind(whose.namespace)
    .bind(&whose.owner.template)
    .bind(signed(whose.owner.index))
    .bind(KEPT)
    .execute(&mut *transaction)
    .await
    .map_err(failed)?;
    transaction.commit().await.map_err(failed)?;
    Ok((id, replaced))
}

/// One sample, as it is kept: rules 4 and 5.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    /// Whether the container was running.
    pub deployed: bool,
    /// The memory it held, in bytes, where that was counted.
    pub memory: Option<u64>,
    /// What it had written to its own disk, in bytes, where that was
    /// counted.
    pub disk: Option<u64>,
}

/// Keep `sample` of the tracker `id`, where it is still running:
/// rule 2. `false` where it is not, and nothing is kept.
pub async fn keep(pool: &PgPool, id: i64, sample: Sample) -> Result<bool, String> {
    sqlx::query(concat!(
        "insert into usage_samples (tracker, n, deployed, memory, disk) select $1, coalesce((select max(n) from usage_samples where tracker = $1), 0) + 1, $2, $3, $4 where exists (select 1 from usage_trackers where id = $1 and stopped is null and ends > ",
        now!(),
        ")"
    ))
    .bind(id)
    .bind(sample.deployed)
    .bind(sample.memory.map(signed))
    .bind(sample.disk.map(signed))
    .execute(pool)
    .await
    .map(|done| done.rows_affected() > 0)
    .map_err(failed)
}

/// The tracker `id` ends now, `because`: rule 6. One that ended
/// already is left as it ended.
pub async fn end(pool: &PgPool, id: i64, because: &str) -> Result<(), String> {
    sqlx::query(concat!("update usage_trackers set stopped = ", now!(), ", because = $2 where id = $1 and stopped is null and ends > ", now!())).bind(id).bind(because).execute(pool).await.map_err(failed)?;
    Ok(())
}

/// The provider of the tracker `id`'s thing counts no memory, or no
/// disk: rule 5.
pub async fn uncounted(pool: &PgPool, id: i64, memory: bool, disk: bool) -> Result<(), String> {
    sqlx::query("update usage_trackers set memory_unsupported = memory_unsupported or $2, disk_unsupported = disk_unsupported or $3 where id = $1").bind(id).bind(memory).bind(disk).execute(pool).await.map_err(failed)?;
    Ok(())
}

/// Stop the tracker `id` of `whose`: rule 2. `false` where it is not
/// running, or is not `whose`.
pub async fn stop(pool: &PgPool, whose: Whose<'_>, id: i64) -> Result<bool, String> {
    sqlx::query(concat!("update usage_trackers set stopped = ", now!(), ", because = 'stopped' where id = $1 and namespace = $2 and agent_template = $3 and agent_index = $4 and stopped is null and ends > ", now!()))
        .bind(id)
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .execute(pool)
        .await
        .map(|done| done.rows_affected() > 0)
        .map_err(failed)
}

/// The trackers that the tool `developer` asks for and that are still
/// running: rule 7. Each with what it is of, and how often it asks.
pub async fn resumable(pool: &PgPool, namespace: &str, developer: &str) -> Result<Vec<(i64, Reached, u64)>, String> {
    let rows = sqlx::query(concat!("select id, kind, template, index, owner_template, owner_index, every from usage_trackers where namespace = $1 and developer = $2 and stopped is null and ends > ", now!(), " order by id"))
        .bind(namespace)
        .bind(developer)
        .fetch_all(pool)
        .await
        .map_err(failed)?;
    rows.iter().map(|row| Ok((row.try_get("id").map_err(failed)?, of(row)?, u64::try_from(row.try_get::<i64, _>("every").map_err(failed)?).unwrap_or(EVERY).max(1)))).collect()
}

/// The statistics of one count, `memory` or `disk`, over a tracker's
/// samples.
macro_rules! statistics {
    ($count:literal) => {
        concat!(
            "count(", $count, ") as ", $count, "_n, min(", $count, ") as ", $count, "_min, max(", $count, ") as ", $count, "_max, avg(", $count, ")::float8 as ", $count, "_mean, ",
            "percentile_cont(0.5) within group (order by ", $count, "::float8) as ", $count, "_p50, percentile_cont(0.95) within group (order by ", $count, "::float8) as ", $count, "_p95, ",
            "(array_agg(", $count, " order by n) filter (where ", $count, " is not null))[1] as ", $count, "_first, ",
            "(array_agg(", $count, " order by n desc) filter (where ", $count, " is not null))[1] as ", $count, "_last, ",
            "to_char(to_timestamp((array_agg(taken order by ", $count, " desc, n) filter (where ", $count, " is not null))[1]", written!(), " as ", $count, "_max_at"
        )
    };
}

/// An agent's trackers, each with the statistics of its samples.
macro_rules! select {
    () => {
        concat!(
            "select t.id, t.kind, t.template, t.index, t.owner_template, t.owner_index, t.every, to_char(to_timestamp(t.started", written!(), " as started, to_char(to_timestamp(t.ends", written!(), " as ends, ",
            "to_char(to_timestamp(t.stopped", written!(), " as stopped, t.because, t.memory_allotted, t.disk_allotted, t.memory_unsupported, t.disk_unsupported, (t.stopped is null and t.ends > ", now!(), ") as running, s.* ",
            "from usage_trackers t left join lateral (select count(*) as polls, count(*) filter (where not deployed) as undeployed, ", statistics!("memory"), ", ", statistics!("disk"), " from usage_samples where tracker = t.id) s on true ",
            "where t.namespace = $1 and t.agent_template = $2 and t.agent_index = $3"
        )
    };
}

/// The statistics of one count, as they are read.
#[derive(Debug, Clone, Default, PartialEq)]
struct Statistics {
    /// How many samples have the count.
    samples: i64,
    /// The least, the most, the first and the last, in bytes.
    min: Option<i64>,
    max: Option<i64>,
    first: Option<i64>,
    last: Option<i64>,
    /// When the most was counted.
    max_at: Option<String>,
    /// The mean, the median and the 95th percentile, in bytes.
    mean: Option<f64>,
    p50: Option<f64>,
    p95: Option<f64>,
    /// What the thing was allotted, in bytes, where that is known.
    allotted: Option<i64>,
    /// Whether the provider counts it at all: rule 5.
    unsupported: bool,
}

impl Statistics {
    /// The statistics of `count`, `memory` or `disk`, in `row`.
    fn read(row: &PgRow, count: &str) -> Result<Statistics, String> {
        macro_rules! read {
            ($name:literal) => {
                row.try_get(format!("{count}_{}", $name).as_str()).map_err(failed)?
            };
        }
        Ok(Statistics { samples: read!("n"), min: read!("min"), max: read!("max"), first: read!("first"), last: read!("last"), max_at: read!("max_at"), mean: read!("mean"), p50: read!("p50"), p95: read!("p95"), allotted: read!("allotted"), unsupported: read!("unsupported") })
    }

    /// As a tool states them: every count in bytes. `peak_of_allotted`
    /// is the most counted as a part of what was allotted, from 0.
    fn stated(&self) -> Value {
        let mut stated = Map::new();
        if self.unsupported && self.samples == 0 {
            stated.insert("unsupported".to_string(), json!(true));
            return Value::Object(stated);
        }
        stated.insert("samples".to_string(), json!(self.samples));
        let whole = |number: Option<f64>| number.map(|number| number.round() as i64);
        for (name, value) in [("min", self.min), ("max", self.max), ("mean", whole(self.mean)), ("p50", whole(self.p50)), ("p95", whole(self.p95)), ("first", self.first), ("last", self.last)] {
            if let Some(value) = value {
                stated.insert(name.to_string(), json!(value));
            }
        }
        if let Some(at) = &self.max_at {
            stated.insert("max_at".to_string(), json!(at));
        }
        if let Some(allotted) = self.allotted {
            stated.insert("allotted".to_string(), json!(allotted));
            if let (Some(max), true) = (self.max, allotted > 0) {
                stated.insert("peak_of_allotted".to_string(), json!((max as f64 / allotted as f64 * 10000.0).round() / 10000.0));
            }
        }
        Value::Object(stated)
    }
}

/// Why a tracker ended, in words.
fn ended(because: Option<&str>) -> String {
    match because {
        None => "its time ran out".to_string(),
        Some("stopped") => "it was stopped".to_string(),
        Some("replaced") => "a newer tracker of the same thing was started".to_string(),
        Some(other) => other.to_string(),
    }
}

/// A tracker, as a tool states it, with its statistics where
/// `statistics` asks for them.
fn stated(row: &PgRow, statistics: bool) -> Result<Value, String> {
    let mut stated = Map::new();
    let running: bool = row.try_get("running").map_err(failed)?;
    stated.insert("tracker".to_string(), json!(row.try_get::<i64, _>("id").map_err(failed)?));
    stated.insert("of".to_string(), of(row)?.named());
    stated.insert("state".to_string(), json!(if running { "running" } else { "ended" }));
    stated.insert("started".to_string(), json!(row.try_get::<String, _>("started").map_err(failed)?));
    let ends: String = row.try_get("ends").map_err(failed)?;
    if running {
        stated.insert("ends".to_string(), json!(ends));
    } else {
        let (stopped, because): (Option<String>, Option<String>) = (row.try_get("stopped").map_err(failed)?, row.try_get("because").map_err(failed)?);
        stated.insert("ended".to_string(), json!(stopped.unwrap_or(ends)));
        stated.insert("ended_because".to_string(), json!(ended(because.as_deref())));
    }
    stated.insert("interval_seconds".to_string(), json!(row.try_get::<i64, _>("every").map_err(failed)?));
    stated.insert("polls".to_string(), json!(row.try_get::<i64, _>("polls").map_err(failed)?));
    stated.insert("not_deployed_polls".to_string(), json!(row.try_get::<i64, _>("undeployed").map_err(failed)?));
    if statistics {
        stated.insert("memory".to_string(), Statistics::read(row, "memory")?.stated());
        stated.insert("disk".to_string(), Statistics::read(row, "disk")?.stated());
    }
    Ok(Value::Object(stated))
}

/// The tracker `id` of `whose`, with its statistics. `None` where
/// `whose` has none such: rule 1.
pub async fn tracker(pool: &PgPool, whose: Whose<'_>, id: i64) -> Result<Option<Value>, String> {
    let row = sqlx::query(concat!(select!(), " and t.id = $4")).bind(whose.namespace).bind(&whose.owner.template).bind(signed(whose.owner.index)).bind(id).fetch_optional(pool).await.map_err(failed)?;
    row.as_ref().map(|row| stated(row, true)).transpose()
}

/// Every tracker of `whose`, oldest first, without statistics, each
/// with its number.
pub async fn trackers(pool: &PgPool, whose: Whose<'_>) -> Result<Vec<(i64, Value)>, String> {
    let rows = sqlx::query(concat!(select!(), " order by t.id")).bind(whose.namespace).bind(&whose.owner.template).bind(signed(whose.owner.index)).fetch_all(pool).await.map_err(failed)?;
    rows.iter().map(|row| Ok((row.try_get("id").map_err(failed)?, stated(row, false)?))).collect()
}

/// A page of the samples of the tracker `id`, in the order they were
/// taken, and whether there are more before it and after it.
pub async fn samples(pool: &PgPool, id: i64, after: Option<u64>, before: Option<u64>, count: u64) -> Result<(Vec<Value>, bool, bool), String> {
    macro_rules! page {
        ($order:literal) => {
            concat!("select n, to_char(to_timestamp(taken", written!(), " as taken, deployed, memory, disk from usage_samples where tracker = $1 and ($2::bigint is null or n > $2) and ($3::bigint is null or n < $3) order by n ", $order, " limit $4")
        };
    }
    // `before` alone asks for the page that ends just before it.
    let backwards = before.is_some() && after.is_none();
    let mut rows = sqlx::query(if backwards { page!("desc") } else { page!("asc") }).bind(id).bind(after.map(signed)).bind(before.map(signed)).bind(signed(count)).fetch_all(pool).await.map_err(failed)?;
    if backwards {
        rows.reverse();
    }
    let number = |row: &PgRow| row.try_get::<i64, _>("n").map_err(failed);
    let low = match rows.first() {
        Some(row) => number(row)?,
        None => after.map(|after| signed(after).saturating_add(1)).or(before.map(signed)).unwrap_or(1),
    };
    let high = match rows.last() {
        Some(row) => number(row)?,
        None => low - 1,
    };
    let more = sqlx::query("select exists (select 1 from usage_samples where tracker = $1 and n < $2), exists (select 1 from usage_samples where tracker = $1 and n > $3)").bind(id).bind(low).bind(high).fetch_one(pool).await.map_err(failed)?;
    let mut stated = Vec::with_capacity(rows.len());
    for row in &rows {
        let mut sample = Map::new();
        sample.insert("n".to_string(), json!(number(row)?));
        sample.insert("at".to_string(), json!(row.try_get::<String, _>("taken").map_err(failed)?));
        sample.insert("deployed".to_string(), json!(row.try_get::<bool, _>("deployed").map_err(failed)?));
        for count in ["memory", "disk"] {
            if let Some(bytes) = row.try_get::<Option<i64>, _>(count).map_err(failed)? {
                sample.insert(count.to_string(), json!(bytes));
            }
        }
        stated.push(Value::Object(sample));
    }
    Ok((stated, more.get(0), more.get(1)))
}

/// What the daemon answered of one count.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Read {
    /// The count, in bytes.
    Bytes(u64),
    /// No container is running: rule 4.
    NotDeployed,
    /// The provider does not count it: rule 5.
    Unsupported,
    /// The thing is gone, or is not this tool's to ask of: rule 6.
    Gone(&'static str),
    /// It could not be asked this once.
    Failed,
}

/// What the daemon's answer says.
fn read(answer: Result<Counted, String>) -> Read {
    match answer {
        Ok(Counted::Usage(usage)) => Read::Bytes(usage.bytes),
        Ok(Counted::NotDeployed) => Read::NotDeployed,
        Ok(Counted::Unsupported) => Read::Unsupported,
        Ok(Counted::NotFound) => Read::Gone("the daemon no longer has what it tracked"),
        Ok(Counted::Forbidden) => Read::Gone("the daemon no longer lets this tool ask what it tracked"),
        Ok(Counted::Error(_)) | Err(_) => Read::Failed,
    }
}

/// One sample, of what the daemon answered of the memory and of the
/// disk, and which of the two the provider does not count: rules 4 and
/// 5. Why the tracker ends, where the thing is gone: rule 6.
fn sampled(memory: &Read, disk: &Read) -> Result<(Sample, bool, bool), &'static str> {
    for answer in [memory, disk] {
        if let Read::Gone(why) = answer {
            return Err(why);
        }
    }
    let bytes = |answer: &Read| match answer {
        Read::Bytes(bytes) => Some(*bytes),
        _ => None,
    };
    let deployed = *memory != Read::NotDeployed && *disk != Read::NotDeployed;
    Ok((Sample { deployed, memory: bytes(memory).filter(|_| deployed), disk: bytes(disk).filter(|_| deployed) }, *memory == Read::Unsupported, *disk == Read::Unsupported))
}

/// Ask the daemon for one count of one kind of thing: `$family` is the
/// SDK's module of that kind's requests, `$count` the count's module
/// in it, and `$member` the request's member that names the thing.
macro_rules! counted {
    ($state:expr, $family:ident, $count:ident, $member:ident, $reference:expr) => {{
        use daemon::$family::$count::client::execute::execute;
        use daemon::$family::$count::client::request::Frame as Request;
        let request = &Request { $member: $reference, relay: None };
        read($state.daemon.open(&$state.client, "the usage", |handle| async move { execute(&handle, request).await }).await)
    }};
}

/// The memory and the disk of `reached`, asked of the daemon now.
async fn poll(state: &Shared, reached: &Reached) -> (Read, Read) {
    match reached {
        Reached::Agent { template, index } => (counted!(state, agents, memory_usage, agent, target::agent(template, *index)), counted!(state, agents, disk_usage, agent, target::agent(template, *index))),
        Reached::Tool { template, index } => (counted!(state, standalone_tools, memory_usage, tool, target::tool(template, *index)), counted!(state, standalone_tools, disk_usage, tool, target::tool(template, *index))),
        Reached::Dependency { template, owner } => (
            counted!(state, dependency_tools, memory_usage, dependency, target::dependency(template, owner.as_ref())),
            counted!(state, dependency_tools, disk_usage, dependency, target::dependency(template, owner.as_ref())),
        ),
    }
}

/// The task of one tracker: rules 2 and 4 to 8. It ends when the
/// tracker does.
async fn run(state: Shared, id: i64, reached: Reached, every: u64) {
    use daemon::standalone_tools::list::client::execute::execute;
    // Rule 8. Where the list cannot be opened, the tracker runs for as
    // long as something else keeps this tool's container up.
    let mut held = match register::tag() {
        Ok(tag) => {
            let request = &Held { filter: Filter { all_tags: vec![tag], ..Filter::default() }, count: None, relay: None };
            state.daemon.open(&state.client, "this tool's tools", |handle| async move { execute(&handle, request).await }).await.ok()
        }
        Err(_) => None,
    };
    let mut ticks = tokio::time::interval(Duration::from_secs(every.max(1)));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let (mut memory_uncounted, mut disk_uncounted) = (false, false);
    loop {
        // The next asking, with what the held list says read meanwhile.
        loop {
            let Some((changes, _)) = held.as_mut() else {
                ticks.tick().await;
                break;
            };
            tokio::select! {
                _ = ticks.tick() => break,
                change = changes.next() => if !matches!(change, Some(Ok(Change::Added(_) | Change::Changed(_) | Change::Removed(_) | Change::Listed))) {
                    held = None;
                },
            }
        }
        let Ok(pool) = state.store.pool(&state.client).await else { break };
        let (memory, disk) = poll(&state, &reached).await;
        match sampled(&memory, &disk) {
            // Rule 6.
            Err(why) => {
                let _ = end(pool, id, why).await;
                break;
            }
            Ok((sample, no_memory, no_disk)) => {
                // Rule 5, said once.
                if (no_memory && !memory_uncounted) || (no_disk && !disk_uncounted) {
                    (memory_uncounted, disk_uncounted) = (memory_uncounted || no_memory, disk_uncounted || no_disk);
                    let _ = uncounted(pool, id, no_memory, no_disk).await;
                }
                // Rule 2: one that ended, or was stopped, keeps nothing more.
                if !matches!(keep(pool, id, sample).await, Ok(true)) {
                    break;
                }
            }
        }
    }
    if let Some((_, cancel)) = held {
        let _ = cancel.cancel().await;
    }
}

/// Go on with the trackers this tool was asking for when its container
/// last stopped: rule 7. Called when the tool starts.
pub fn resume(state: &Shared) {
    let state = state.clone();
    tokio::spawn(async move {
        let (Ok(namespace), Ok(developer)) = (register::namespace(), register::this_tool()) else { return };
        let Ok(pool) = state.store.pool(&state.client).await else { return };
        for (id, reached, every) in resumable(pool, namespace, &developer).await.unwrap_or_default() {
            tokio::spawn(run(state.clone(), id, reached, every));
        }
    });
}

/// What `reached` was allotted, in bytes: what its image asks for, and
/// what its template adds to that. Its memory and its disk, each where
/// it could be read.
async fn allotted(state: &Shared, reached: &Reached) -> (Option<u64>, Option<u64>) {
    let said = match reached {
        Reached::Agent { template, .. } => templates::agent::read(state, template).await.ok().flatten().map(|listed| (listed.template.image.digest, json!(listed.template.image.references), listed.template.extra_memory, listed.template.extra_disk)),
        Reached::Tool { template, .. } => templates::tool::read(state, template).await.ok().flatten().map(|listed| (listed.template.image.digest, json!(listed.template.image.references), listed.template.extra_memory, listed.template.extra_disk)),
        Reached::Dependency { template, owner } => dependencies::read(state, &(template.clone(), owner.clone())).await.ok().flatten().map(|listed| (listed.template.image.digest, json!(listed.template.image.references), listed.template.extra_memory, listed.template.extra_disk)),
    };
    let Some((digest, references, extra_memory, extra_disk)) = said else { return (None, None) };
    // The registries that hold the image, where a template names any.
    let references = serde_json::from_value(references).unwrap_or_default();
    let Ok((document, _)) = image::document(state, &digest, references).await else { return (None, None) };
    (document["memory"].as_u64().map(|own| own.saturating_add(extra_memory)), document["disk"].as_u64().map(|own| own.saturating_add(extra_disk)))
}

/// What is wrong with how long and how often a tracker is to ask, if
/// anything: rule 2. How often it asks, where nothing is.
fn paced(parameters: &Start) -> Result<u64, String> {
    if !(1..=LONGEST).contains(&parameters.duration_seconds) {
        return Err(format!("`duration_seconds` is how long the tracker runs, from 1 to {LONGEST}, and {} is not", parameters.duration_seconds));
    }
    let every = parameters.interval_seconds.unwrap_or(EVERY.min(parameters.duration_seconds));
    if !(1..=SLOWEST).contains(&every) {
        return Err(format!("`interval_seconds` is how often the tracker asks, from 1 to {SLOWEST}, and {every} is not"));
    }
    if every > parameters.duration_seconds {
        return Err(format!("a tracker that asks every {every} seconds asks nothing in {}: `interval_seconds` is at most `duration_seconds`", parameters.duration_seconds));
    }
    Ok(every)
}

/// `start_usage_tracker`: rules 1 to 3. The answer is the tracker, by
/// its number, `tracker`, and `replaced`, the one it stopped, if any.
pub async fn start(state: &Shared, owner: &Owner, parameters: Start) -> Result<Value, String> {
    let every = paced(&parameters)?;
    // Rule 1.
    let reached = target::reach(state, owner, &parameters.of).await?;
    let allotted = allotted(state, &reached).await;
    let whose = Whose { namespace: register::namespace()?, owner };
    let pool = state.store.pool(&state.client).await?;
    let (id, replaced) = begin(pool, whose, &register::this_tool()?, &reached, every, parameters.duration_seconds, allotted).await?;
    tokio::spawn(run(state.clone(), id, reached, every));
    let mut answer = tracker(pool, whose, id).await?.ok_or("the tracker was started, and is gone")?;
    if let Some(replaced) = replaced {
        answer["replaced"] = json!(replaced);
    }
    Ok(answer)
}

/// What a tracker that is not the caller's is answered with: rule 1.
fn unowned(tracker: u64) -> String {
    format!("this agent has no usage tracker {tracker}: `list_usage_trackers` lists the ones it started, and an agent keeps its last {KEPT}")
}

/// `stop_usage_tracker`: rule 2. The answer is the tracker, with its
/// statistics. One that ended already is answered as it ended.
pub async fn halt(state: &Shared, owner: &Owner, parameters: One) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let pool = state.store.pool(&state.client).await?;
    stop(pool, whose, signed(parameters.tracker)).await?;
    tracker(pool, whose, signed(parameters.tracker)).await?.ok_or_else(|| unowned(parameters.tracker))
}

/// `get_usage_tracker`: one tracker of `owner`'s, running or ended,
/// with the statistics of what it has kept so far.
pub async fn get(state: &Shared, owner: &Owner, parameters: One) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    tracker(state.store.pool(&state.client).await?, whose, signed(parameters.tracker)).await?.ok_or_else(|| unowned(parameters.tracker))
}

/// A tracker's number, as a page is cut by: in the order of numbers.
fn key(number: u64) -> String {
    format!("{number:020}")
}

/// `list_usage_trackers`: a page of `owner`'s trackers, oldest first,
/// as `trackers`, without their statistics.
pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let all: Vec<(String, Value)> = trackers(state.store.pool(&state.client).await?, whose).await?.into_iter().map(|(id, stated)| (key(u64::try_from(id).unwrap_or(0)), stated)).collect();
    let (after, before) = (parameters.after.map(key), parameters.before.map(key));
    let asked = Asked { after: after.as_deref(), before: before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(all, asked, |sorted, cursor| page::by_key(sorted, cursor, |(key, _)| key.as_str()))?;
    Ok(page::answered("trackers", page.into_iter().map(|(_, stated)| stated).collect(), more_before, more_after))
}

/// `list_usage_samples`: a page of one tracker's samples, in the order
/// they were taken, as `samples`.
pub async fn list_samples(state: &Shared, owner: &Owner, parameters: Samples) -> Result<Value, String> {
    let count = parameters.count.unwrap_or(PAGE);
    if !(1..=PAGE).contains(&count) {
        return Err(format!("`count` is how many samples to answer at most, from 1 to {PAGE}, and {count} is not"));
    }
    let whose = Whose { namespace: register::namespace()?, owner };
    let pool = state.store.pool(&state.client).await?;
    // Rule 1.
    if tracker(pool, whose, signed(parameters.tracker)).await?.is_none() {
        return Err(unowned(parameters.tracker));
    }
    let (samples, more_before, more_after) = samples(pool, signed(parameters.tracker), parameters.after, parameters.before, count).await?;
    Ok(page::answered("samples", samples, more_before, more_after))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(value: Value) -> Start {
        serde_json::from_value(value).expect("parameters")
    }

    #[test]
    fn a_tracker_runs_for_an_hour_at_most_and_asks_once_a_minute_at_least() {
        let of = json!({ "type": "agent", "template": "ab", "index": 0 });
        assert_eq!(paced(&asked(json!({ "of": of, "duration_seconds": 600 }))), Ok(EVERY));
        assert_eq!(paced(&asked(json!({ "of": of, "duration_seconds": 3600, "interval_seconds": 60 }))), Ok(60));
        assert_eq!(paced(&asked(json!({ "of": of, "duration_seconds": 1, "interval_seconds": 1 }))), Ok(1));
        // One shorter than the usual interval asks as often as it lasts.
        assert_eq!(paced(&asked(json!({ "of": of, "duration_seconds": 3 }))), Ok(3));
        for wrong in [json!({ "of": of, "duration_seconds": 0 }), json!({ "of": of, "duration_seconds": 3601 }), json!({ "of": of, "duration_seconds": 60, "interval_seconds": 0 }), json!({ "of": of, "duration_seconds": 600, "interval_seconds": 61 }), json!({ "of": of, "duration_seconds": 10, "interval_seconds": 30 })] {
            assert!(paced(&asked(wrong.clone())).is_err(), "{wrong}");
        }
        // What is tracked and for how long are required, and a member there is none of is refused.
        assert!(serde_json::from_value::<Start>(json!({ "of": of })).is_err());
        assert!(serde_json::from_value::<Start>(json!({ "duration_seconds": 60 })).is_err());
        assert!(serde_json::from_value::<Start>(json!({ "of": of, "duration_seconds": 60, "watch": true })).is_err());
        assert!(serde_json::from_value::<One>(json!({ "tracker": 3 })).is_ok());
        assert!(serde_json::from_value::<One>(json!({})).is_err());
        assert!(serde_json::from_value::<List>(json!({ "after": 3, "count": 5 })).is_ok());
        assert!(serde_json::from_value::<Samples>(json!({ "tracker": 3, "before": 100, "count": 10 })).is_ok());
        assert!(serde_json::from_value::<Samples>(json!({ "after": 3 })).is_err());
    }

    #[test]
    fn a_sample_is_what_the_daemon_answered_of_both_counts() {
        let counted = |bytes| read(Ok(Counted::Usage(serde_json::from_value(json!({ "bytes": bytes })).expect("a count"))));
        // Both counted.
        assert_eq!(sampled(&counted(1024), &counted(4096)), Ok((Sample { deployed: true, memory: Some(1024), disk: Some(4096) }, false, false)));
        // No container running: a sample that says so, with no count.
        assert_eq!(sampled(&read(Ok(Counted::NotDeployed)), &read(Ok(Counted::NotDeployed))), Ok((Sample { deployed: false, memory: None, disk: None }, false, false)));
        // It stopped between the two askings: the one count is not kept without the other's container.
        assert_eq!(sampled(&counted(1024), &read(Ok(Counted::NotDeployed))), Ok((Sample { deployed: false, memory: None, disk: None }, false, false)));
        // A provider that counts one and not the other.
        assert_eq!(sampled(&counted(1024), &read(Ok(Counted::Unsupported))), Ok((Sample { deployed: true, memory: Some(1024), disk: None }, false, true)));
        // One that could not be asked this once is a sample without it.
        assert_eq!(sampled(&read(Err("the daemon is away".to_string())), &counted(4096)), Ok((Sample { deployed: true, memory: None, disk: Some(4096) }, false, false)));
        // A thing that is gone ends the tracker.
        assert!(sampled(&read(Ok(Counted::NotFound)), &counted(4096)).is_err());
        assert!(sampled(&counted(1024), &read(Ok(Counted::Forbidden))).is_err());
    }

    #[test]
    fn statistics_are_stated_in_bytes_with_the_peak_as_a_part_of_what_was_allotted() {
        let counted = Statistics { samples: 4, min: Some(100), max: Some(400), first: Some(100), last: Some(300), max_at: Some("2026-12-10T08:00:05Z".to_string()), mean: Some(250.4), p50: Some(250.0), p95: Some(385.0), allotted: Some(1600), unsupported: false };
        assert_eq!(counted.stated(), json!({ "samples": 4, "min": 100, "max": 400, "mean": 250, "p50": 250, "p95": 385, "first": 100, "last": 300, "max_at": "2026-12-10T08:00:05Z", "allotted": 1600, "peak_of_allotted": 0.25 }));
        // Nothing counted yet, and what was allotted not known.
        assert_eq!(Statistics::default().stated(), json!({ "samples": 0 }));
        // A provider that does not count it.
        assert_eq!(Statistics { unsupported: true, ..Statistics::default() }.stated(), json!({ "unsupported": true }));
        assert_eq!((ended(None), ended(Some("stopped")), ended(Some("replaced")).contains("newer")), ("its time ran out".to_string(), "it was stopped".to_string(), true));
    }

    #[test]
    fn a_thing_is_kept_by_what_names_it() {
        let shared = Reached::Dependency { template: "cd".to_string(), owner: None };
        assert_eq!(kept(&shared), ("dependency_tool", "cd", None, None, None));
        let own = Reached::Dependency { template: "cd".to_string(), owner: Some(("ab".to_string(), 2)) };
        assert_eq!(kept(&own), ("dependency_tool", "cd", None, Some("ab"), Some(2)));
        assert_eq!(kept(&Reached::Agent { template: "ab".to_string(), index: 2 }), ("agent", "ab", Some(2), None, None));
        assert_eq!(kept(&Reached::Tool { template: "ef".to_string(), index: 0 }), ("standalone_tool", "ef", Some(0), None, None));
        assert!(key(9) < key(10));
    }

    /// Everything this asks of the database, against a real one: run
    /// with `DEVELOPER_TEST_POSTGRES` set to the URL of a database that
    /// may be written to. Without it, nothing is tested here.
    #[test]
    fn trackers_and_their_samples_are_kept_and_read_in_the_database() {
        let Ok(url) = std::env::var("DEVELOPER_TEST_POSTGRES") else { return };
        tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime").block_on(async {
            let pool = PgPool::connect(&url).await.expect("the database");
            for statement in ["drop table if exists usage_samples, usage_trackers", TRACKERS, OWNERS, SAMPLES] {
                sqlx::query(statement).execute(&pool).await.expect("a table");
            }
            let (one, other) = (Owner { template: "a".repeat(64), index: 0 }, Owner { template: "a".repeat(64), index: 1 });
            let (mine, theirs) = (Whose { namespace: "team", owner: &one }, Whose { namespace: "team", owner: &other });
            let agent = Reached::Agent { template: "t".repeat(64), index: 3 };
            let own = Reached::Dependency { template: "d".repeat(64), owner: Some(("t".repeat(64), 3)) };
            let shared = Reached::Dependency { template: "d".repeat(64), owner: None };

            // A tracker begins running, with nothing kept yet.
            let (first, replaced) = begin(&pool, mine, "dev/1", &agent, 5, 600, (Some(1600), None)).await.expect("begun");
            assert_eq!(replaced, None);
            let read = tracker(&pool, mine, first).await.expect("read").expect("a tracker");
            assert_eq!((read["state"].clone(), read["polls"].clone(), read["interval_seconds"].clone(), read["memory"].clone()), (json!("running"), json!(0), json!(5), json!({ "samples": 0, "allotted": 1600 })));
            assert_eq!(read["of"], agent.named());
            assert!(read["ends"].as_str().is_some_and(|ends| ends.ends_with('Z')) && read.get("ended").is_none());
            // It is its agent's, and no other's.
            assert_eq!(tracker(&pool, theirs, first).await, Ok(None));
            assert_eq!(stop(&pool, theirs, first).await, Ok(false));

            // Samples are kept in the order they were taken, and the statistics are of them.
            for (memory, disk) in [(Some(100), Some(10)), (Some(400), Some(20)), (None, None), (Some(200), Some(30)), (Some(300), None)] {
                let deployed = memory.is_some() || disk.is_some();
                assert_eq!(keep(&pool, first, Sample { deployed, memory, disk }).await, Ok(true));
            }
            let read = tracker(&pool, mine, first).await.expect("read").expect("a tracker");
            assert_eq!((read["polls"].clone(), read["not_deployed_polls"].clone()), (json!(5), json!(1)));
            let memory = &read["memory"];
            assert_eq!((memory["samples"].clone(), memory["min"].clone(), memory["max"].clone(), memory["mean"].clone(), memory["p50"].clone(), memory["first"].clone(), memory["last"].clone()), (json!(4), json!(100), json!(400), json!(250), json!(250), json!(100), json!(300)));
            assert_eq!((memory["allotted"].clone(), memory["peak_of_allotted"].clone()), (json!(1600), json!(0.25)));
            assert!(memory["max_at"].as_str().is_some_and(|at| at.ends_with('Z')));
            assert_eq!((read["disk"]["samples"].clone(), read["disk"]["max"].clone(), read["disk"]["last"].clone(), read["disk"].get("allotted")), (json!(3), json!(30), json!(30), None));

            // The samples are paged by their number.
            let (page, before, after) = samples(&pool, first, None, None, 2).await.expect("samples");
            assert_eq!((page.len(), page[0]["n"].clone(), page[0]["memory"].clone(), page[0]["deployed"].clone(), before, after), (2, json!(1), json!(100), json!(true), false, true));
            let (page, before, after) = samples(&pool, first, Some(2), None, 2).await.expect("samples");
            assert_eq!((page[0].clone().get("memory").cloned(), page[0]["deployed"].clone(), page[1]["n"].clone(), before, after), (None, json!(false), json!(4), true, true));
            // `before` alone is the page that ends just before it: the newest.
            let (page, before, after) = samples(&pool, first, None, Some(u64::MAX), 2).await.expect("samples");
            assert_eq!((page.iter().map(|sample| sample["n"].clone()).collect::<Vec<_>>(), before, after), (vec![json!(4), json!(5)], true, false));
            let (page, before, after) = samples(&pool, first, Some(5), None, 2).await.expect("samples");
            assert_eq!((page.len(), before, after), (0, true, false));

            // A provider that does not count the disk: said of the tracker.
            uncounted(&pool, first, false, true).await.expect("said");
            assert_eq!(tracker(&pool, mine, first).await.expect("read").expect("a tracker")["disk"]["samples"], json!(3));

            // Another of the same thing stops the first, which keeps nothing more.
            let (second, replaced) = begin(&pool, mine, "dev/1", &agent, 1, 60, (None, None)).await.expect("begun");
            assert_eq!(replaced, Some(first));
            assert_eq!(keep(&pool, first, Sample { deployed: true, memory: Some(1), disk: Some(1) }).await, Ok(false));
            let ended = tracker(&pool, mine, first).await.expect("read").expect("a tracker");
            assert_eq!((ended["state"].clone(), ended["polls"].clone()), (json!("ended"), json!(5)));
            assert!(ended["ended_because"].as_str().is_some_and(|why| why.contains("newer")) && ended.get("ends").is_none());
            // Another agent's tracker of the same thing stops nobody's.
            let (third, replaced) = begin(&pool, theirs, "dev/2", &agent, 5, 60, (None, None)).await.expect("begun");
            assert_eq!(replaced, None);
            // A dependency tool of an agent and the shared one of the same template are two things.
            let (fourth, _) = begin(&pool, mine, "dev/1", &own, 5, 60, (None, None)).await.expect("begun");
            let (fifth, replaced) = begin(&pool, mine, "dev/1", &shared, 5, 60, (None, None)).await.expect("begun");
            assert_eq!(replaced, None);
            assert_eq!((tracker(&pool, mine, fourth).await.expect("read").expect("a tracker")["of"].clone(), tracker(&pool, mine, fifth).await.expect("read").expect("a tracker")["of"].clone()), (own.named(), shared.named()));

            // What a tool goes on with when it starts: its own that still run.
            let mine_running: Vec<i64> = resumable(&pool, "team", "dev/1").await.expect("resumable").into_iter().map(|(id, _, _)| id).collect();
            assert_eq!(mine_running, vec![second, fourth, fifth]);
            assert_eq!(resumable(&pool, "team", "dev/2").await.expect("resumable"), vec![(third, agent.clone(), 5)]);

            // Stopped, it says so, and is stopped once.
            assert_eq!((stop(&pool, mine, second).await, stop(&pool, mine, second).await), (Ok(true), Ok(false)));
            assert_eq!(tracker(&pool, mine, second).await.expect("read").expect("a tracker")["ended_because"], json!("it was stopped"));
            // A thing that is gone ends its tracker, with why.
            end(&pool, fourth, "the daemon no longer has what it tracked").await.expect("ended");
            assert_eq!(tracker(&pool, mine, fourth).await.expect("read").expect("a tracker")["ended_because"], json!("the daemon no longer has what it tracked"));
            // One whose time ran out says that.
            sqlx::query("update usage_trackers set ends = started where id = $1").bind(fifth).execute(&pool).await.expect("ended");
            let timed = tracker(&pool, mine, fifth).await.expect("read").expect("a tracker");
            assert_eq!((timed["state"].clone(), timed["ended_because"].clone()), (json!("ended"), json!("its time ran out")));
            assert_eq!(resumable(&pool, "team", "dev/1").await.expect("resumable").len(), 0);

            // Listed oldest first, each agent its own.
            let listed: Vec<i64> = trackers(&pool, mine).await.expect("listed").into_iter().map(|(id, _)| id).collect();
            assert_eq!(listed, vec![first, second, fourth, fifth]);
            assert!(trackers(&pool, mine).await.expect("listed")[0].1.get("memory").is_none());

            // No more run at once than may.
            for index in 0..RUNNING {
                let thing = Reached::Tool { template: "x".repeat(64), index: index as u64 };
                begin(&pool, mine, "dev/1", &thing, 5, 60, (None, None)).await.expect("begun");
            }
            let over = begin(&pool, mine, "dev/1", &Reached::Tool { template: "y".repeat(64), index: 0 }, 5, 60, (None, None)).await;
            assert!(over.is_err_and(|why| why.contains("running")));
            // The older ended ones are forgotten, with their samples, past what is kept.
            sqlx::query("update usage_trackers set stopped = started where agent_index = 0").execute(&pool).await.expect("ended");
            for index in 0..KEPT {
                let thing = Reached::Tool { template: "z".repeat(64), index: index as u64 };
                let (id, _) = begin(&pool, mine, "dev/1", &thing, 5, 60, (None, None)).await.expect("begun");
                stop(&pool, mine, id).await.expect("stopped");
            }
            assert_eq!(tracker(&pool, mine, first).await, Ok(None));
            let left: i64 = sqlx::query("select count(*) from usage_samples where tracker = $1").bind(first).fetch_one(&pool).await.expect("counted").get(0);
            assert_eq!(left, 0);
            assert!(trackers(&pool, mine).await.expect("listed").len() as i64 <= KEPT + 1);
            // Another agent's are not touched.
            assert!(tracker(&pool, theirs, third).await.expect("read").is_some());
        });
    }
}

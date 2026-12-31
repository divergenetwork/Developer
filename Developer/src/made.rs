//! What this tool's agents made through it, in the image's database:
//! the agent templates, the agents and the tool templates, and whose
//! each is; and the tools an agent was given for itself.
//!
//! The civilization keeps the things themselves. What is kept here is whose
//! each one is, since the civilization says of a record only what made it,
//! and what made every one of these is this tool.
//!
//! The rules:
//!
//! 1. **A thing is an agent's where that agent made it through this
//!    tool**: by its namespace, its template and its number, as a
//!    sandbox is its: see [`sandboxes`](crate::sandboxes).
//! 2. **A template is named by its content.** Its id is a hash of
//!    what it says, so two agents that make the same template have
//!    made one, and each owns it. A template is one row for each
//!    owner.
//! 3. **What this tool created is kept apart**, in
//!    `created_templates`: a template the civilization said was new when
//!    this tool made it. Only such a one is ever deleted from the
//!    civilization by this tool, and only by its last owner: one that was
//!    there before is not this tool's to delete, whoever owns it here.
//! 4. **An instance is one agent's**: an agent, known as the civilization
//!    knows it, by its template's id and its number among the agents
//!    of that template.
//! 5. **A row is written before the civilization is asked to make an
//!    instance**, with the name it is made under and no number yet,
//!    and is given its number once it is made. One with no number is
//!    not made yet, and is listed to nobody. One left so, by a making
//!    that died with its container, is cleaned up later: see
//!    [`abandoned`].
//! 6. **Every row has a number**, `seq`, that counts up and is never
//!    used twice.
//! 7. **A tool an agent was given for itself is kept as a template
//!    is**: one row for the agent and the tool's template, of the kind
//!    [`Kind::Given`]. A tool has no number and no name of its own:
//!    it is that template's, and that agent's.
//! 8. **A shared tool that an agent it made has, or had, is kept so
//!    too**, of the kind [`Kind::Shared`]: a tool stays when no agent has
//!    it, and nothing on the civilization then says whose it was. A tool
//!    that is an agent's own says that itself. See
//!    [`tools`](crate::tools).

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};

use crate::owned::Whose;
use crate::store::failed;

/// What was made: rules 1 to 6. `index` and `name` are null for a
/// template. For an instance, `name` is the name it was made under on
/// the civilization, which no other record there has, and `index` is null
/// until it is made: rule 5.
pub const MADE: &str = "create table if not exists made (
        seq bigint generated always as identity primary key,
        namespace text not null,
        agent_template text not null,
        agent_index bigint not null,
        kind text not null,
        template text not null,
        index bigint,
        name text,
        created timestamptz not null default now()
    )";

/// Rule 2: a template is one row for each owner.
pub const TEMPLATES: &str = "create unique index if not exists made_templates on made (namespace, agent_template, agent_index, kind, template) where name is null";

/// Rule 5: an instance's name is no other's, of its kind.
pub const NAMES: &str = "create unique index if not exists made_names on made (kind, name) where name is not null";

/// The templates this tool created: rule 3.
pub const CREATED: &str = "create table if not exists created_templates (
        kind text not null,
        template text not null,
        primary key (kind, template)
    )";

/// How long an instance may be without a number before it is taken
/// for one whose making died with its container, in seconds. A making
/// is a handful of requests to the civilization.
const ABANDONED: f64 = 600.0;

/// What kind of thing a row is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// An agent template.
    AgentTemplate,
    /// An agent.
    Agent,
    /// A tool template.
    ToolTemplate,
    /// A tool the agent was given for itself: rule 7.
    Given,
    /// A shared tool that an agent it made has or had: rule 8.
    Shared,
}

impl Kind {
    /// The kind, as the table keeps it.
    pub fn word(self) -> &'static str {
        match self {
            Kind::AgentTemplate => "agent_template",
            Kind::Agent => "agent",
            Kind::ToolTemplate => "tool_template",
            Kind::Given => "given_tool",
            Kind::Shared => "shared_tool",
        }
    }

    /// The kind, in words, for an error to name.
    pub fn called(self) -> &'static str {
        match self {
            Kind::AgentTemplate => "agent template",
            Kind::Agent => "agent",
            Kind::ToolTemplate => "tool template",
            Kind::Given | Kind::Shared => "tool",
        }
    }
}

/// One instance, as it is kept: rules 4 and 5.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// Its number here: rule 6.
    pub seq: i64,
    /// Its template, by id.
    pub template: String,
    /// Its number among the things of that template, once it is made.
    pub index: Option<u64>,
    /// The name it was made under on the civilization.
    pub name: String,
    /// When its row was written, in seconds since 1970.
    pub created: i64,
}

/// A number, as the database keeps it.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// What every read of an instance selects.
macro_rules! select {
    () => {
        "select seq, template, index, name, extract(epoch from created)::bigint as created from made"
    };
}

/// A row of an instance, read.
fn read(row: &PgRow) -> Result<Made, sqlx::Error> {
    Ok(Made { seq: row.try_get("seq")?, template: row.try_get("template")?, index: row.try_get::<Option<i64>, _>("index")?.and_then(|index| u64::try_from(index).ok()), name: row.try_get("name")?, created: row.try_get("created")? })
}

/// Rows of instances, read.
fn all(rows: &[PgRow]) -> Result<Vec<Made>, String> {
    rows.iter().map(read).collect::<Result<Vec<_>, _>>().map_err(failed)
}

/// Hold the lock of the template `template` of `kind`, until the
/// transaction `connection` is in ends: what is decided of who else
/// owns one is decided one at a time. It waits for whoever holds it.
pub async fn lock(connection: &mut PgConnection, kind: Kind, template: &str) -> Result<(), String> {
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 0))").bind(format!("{}\n{template}", kind.word())).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// The template `template` of `kind` is `whose`: rule 2. One that is
/// already is left as it is.
pub async fn own(connection: &mut PgConnection, whose: Whose<'_>, kind: Kind, template: &str) -> Result<(), String> {
    sqlx::query("insert into made (namespace, agent_template, agent_index, kind, template) values ($1, $2, $3, $4, $5) on conflict do nothing").bind(whose.namespace).bind(&whose.owner.template).bind(signed(whose.owner.index)).bind(kind.word()).bind(template).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// Whether the template `template` of `kind` is `whose`.
pub async fn owns(pool: &PgPool, whose: Whose<'_>, kind: Kind, template: &str) -> Result<bool, String> {
    sqlx::query_scalar("select exists(select 1 from made where namespace = $1 and agent_template = $2 and agent_index = $3 and kind = $4 and template = $5 and name is null)")
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .bind(kind.word())
        .bind(template)
        .fetch_one(pool)
        .await
        .map_err(failed)
}

/// Every template of `kind` that is `whose`, by id, in order.
pub async fn templates(pool: &PgPool, whose: Whose<'_>, kind: Kind) -> Result<Vec<String>, String> {
    sqlx::query_scalar("select template from made where namespace = $1 and agent_template = $2 and agent_index = $3 and kind = $4 and name is null order by template").bind(whose.namespace).bind(&whose.owner.template).bind(signed(whose.owner.index)).bind(kind.word()).fetch_all(pool).await.map_err(failed)
}

/// The template `template` of `kind` is `whose` no longer.
pub async fn disown(connection: &mut PgConnection, whose: Whose<'_>, kind: Kind, template: &str) -> Result<(), String> {
    sqlx::query("delete from made where namespace = $1 and agent_template = $2 and agent_index = $3 and kind = $4 and template = $5 and name is null").bind(whose.namespace).bind(&whose.owner.template).bind(signed(whose.owner.index)).bind(kind.word()).bind(template).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// How many other owners the template `template` of `kind` has than
/// `whose`: under any namespace, since the civilization's templates are one
/// set for all of them.
pub async fn others(connection: &mut PgConnection, whose: Whose<'_>, kind: Kind, template: &str) -> Result<u64, String> {
    sqlx::query_scalar::<_, i64>("select count(*) from made where kind = $1 and template = $2 and name is null and not (namespace = $3 and agent_template = $4 and agent_index = $5)")
        .bind(kind.word())
        .bind(template)
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .fetch_one(connection)
        .await
        .map(|count| u64::try_from(count).unwrap_or(0))
        .map_err(failed)
}

/// This tool created the template `template` of `kind`: rule 3.
pub async fn create(connection: &mut PgConnection, kind: Kind, template: &str) -> Result<(), String> {
    sqlx::query("insert into created_templates (kind, template) values ($1, $2) on conflict do nothing").bind(kind.word()).bind(template).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// Whether this tool created the template `template` of `kind`: rule 3.
pub async fn created(connection: &mut PgConnection, kind: Kind, template: &str) -> Result<bool, String> {
    sqlx::query_scalar("select exists(select 1 from created_templates where kind = $1 and template = $2)").bind(kind.word()).bind(template).fetch_one(connection).await.map_err(failed)
}

/// The template `template` of `kind` is on the civilization no longer, so
/// nothing is kept of who created it.
pub async fn uncreate(connection: &mut PgConnection, kind: Kind, template: &str) -> Result<(), String> {
    sqlx::query("delete from created_templates where kind = $1 and template = $2").bind(kind.word()).bind(template).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// Keep an instance of `kind`, of the template `template`, that is
/// about to be made for `whose` under `name`: rule 5. `false` where
/// that name is taken already, and nothing is kept.
pub async fn begin(pool: &PgPool, whose: Whose<'_>, kind: Kind, template: &str, name: &str) -> Result<bool, String> {
    sqlx::query("insert into made (namespace, agent_template, agent_index, kind, template, name) values ($1, $2, $3, $4, $5, $6) on conflict do nothing")
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .bind(kind.word())
        .bind(template)
        .bind(name)
        .execute(pool)
        .await
        .map(|done| done.rows_affected() > 0)
        .map_err(failed)
}

/// The instance of `kind` made under `name` is made, and is numbered
/// `index` among the things of its template: rule 5.
pub async fn place(pool: &PgPool, kind: Kind, name: &str, index: u64) -> Result<(), String> {
    sqlx::query("update made set index = $3 where kind = $1 and name = $2").bind(kind.word()).bind(name).bind(signed(index)).execute(pool).await.map_err(failed)?;
    Ok(())
}

/// The instance of `kind` made under `name` is gone from the civilization,
/// or was never made: forget it.
pub async fn forget(pool: &PgPool, kind: Kind, name: &str) -> Result<(), String> {
    sqlx::query("delete from made where kind = $1 and name = $2").bind(kind.word()).bind(name).execute(pool).await.map_err(failed)?;
    Ok(())
}

/// Every instance of `kind` that is `whose` and is made, or only those
/// of the template `template`: by template, and by number in each.
/// Rules 1 and 5.
pub async fn instances(pool: &PgPool, whose: Whose<'_>, kind: Kind, template: Option<&str>) -> Result<Vec<Made>, String> {
    let rows = sqlx::query(concat!(select!(), " where namespace = $1 and agent_template = $2 and agent_index = $3 and kind = $4 and name is not null and index is not null and ($5::text is null or template = $5) order by template, index"))
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .bind(kind.word())
        .bind(template)
        .fetch_all(pool)
        .await
        .map_err(failed)?;
    all(&rows)
}

/// The instance of `kind` numbered `index` of the template `template`,
/// where it is `whose`.
pub async fn instance(pool: &PgPool, whose: Whose<'_>, kind: Kind, template: &str, index: u64) -> Result<Option<Made>, String> {
    Ok(instances(pool, whose, kind, Some(template)).await?.into_iter().find(|made| made.index == Some(index)))
}

/// Every instance of `kind` that was being made for `whose`, left
/// without a number for longer than a making takes: rule 5.
pub async fn abandoned(pool: &PgPool, whose: Whose<'_>, kind: Kind) -> Result<Vec<Made>, String> {
    let rows = sqlx::query(concat!(select!(), " where namespace = $1 and kind = $2 and name is not null and index is null and created < now() - make_interval(secs => $3) and agent_template = $4 and agent_index = $5"))
        .bind(whose.namespace)
        .bind(kind.word())
        .bind(ABANDONED)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .fetch_all(pool)
        .await
        .map_err(failed)?;
    all(&rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sandboxes::Owner;

    #[test]
    fn a_template_is_one_row_for_each_owner_and_an_instance_has_a_name_of_its_own() {
        assert!(TEMPLATES.contains("(namespace, agent_template, agent_index, kind, template) where name is null"));
        assert!(NAMES.contains("(kind, name) where name is not null"));
        assert!(CREATED.contains("primary key (kind, template)"));
        let words: Vec<&str> = [Kind::AgentTemplate, Kind::Agent, Kind::ToolTemplate, Kind::Given, Kind::Shared].iter().map(|kind| kind.word()).collect();
        assert_eq!(words, ["agent_template", "agent", "tool_template", "given_tool", "shared_tool"]);
    }

    /// Everything this asks of the database, against a real one: run
    /// with `DEVELOPER_TEST_POSTGRES` set to the URL of a database that
    /// may be written to. Without it, nothing is tested here.
    #[test]
    fn what_was_made_is_kept_and_owned_in_the_database() {
        let Ok(url) = std::env::var("DEVELOPER_TEST_POSTGRES") else { return };
        tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime").block_on(async {
            let pool = PgPool::connect(&url).await.expect("the database");
            for statement in ["drop table if exists made, created_templates", MADE, TEMPLATES, NAMES, CREATED] {
                sqlx::query(statement).execute(&pool).await.expect("a table");
            }
            let (one, other) = (Owner { template: "a".repeat(64), index: 0 }, Owner { template: "a".repeat(64), index: 1 });
            let (mine, theirs) = (Whose { namespace: "team", owner: &one }, Whose { namespace: "team", owner: &other });
            let (first, second) = ("1".repeat(64), "2".repeat(64));
            let mut connection = pool.acquire().await.expect("a connection");
            // A template is one row for each owner, and made twice is made once.
            own(&mut connection, mine, Kind::AgentTemplate, &second).await.expect("owned");
            own(&mut connection, mine, Kind::AgentTemplate, &first).await.expect("owned");
            own(&mut connection, mine, Kind::AgentTemplate, &first).await.expect("owned");
            own(&mut connection, theirs, Kind::AgentTemplate, &first).await.expect("owned");
            own(&mut connection, mine, Kind::ToolTemplate, &first).await.expect("owned");
            assert_eq!(templates(&pool, mine, Kind::AgentTemplate).await, Ok(vec![first.clone(), second.clone()]));
            assert_eq!(templates(&pool, theirs, Kind::AgentTemplate).await, Ok(vec![first.clone()]));
            assert_eq!((owns(&pool, mine, Kind::AgentTemplate, &second).await, owns(&pool, theirs, Kind::AgentTemplate, &second).await), (Ok(true), Ok(false)));
            // Other owners are of that kind and that template, under any namespace.
            assert_eq!(others(&mut connection, mine, Kind::AgentTemplate, &first).await, Ok(1));
            assert_eq!(others(&mut connection, mine, Kind::AgentTemplate, &second).await, Ok(0));
            assert_eq!(others(&mut connection, mine, Kind::ToolTemplate, &first).await, Ok(0));
            let elsewhere = Whose { namespace: "another", owner: &one };
            own(&mut connection, elsewhere, Kind::ToolTemplate, &first).await.expect("owned");
            assert_eq!(others(&mut connection, mine, Kind::ToolTemplate, &first).await, Ok(1));
            disown(&mut connection, theirs, Kind::AgentTemplate, &first).await.expect("disowned");
            assert_eq!((others(&mut connection, mine, Kind::AgentTemplate, &first).await, owns(&pool, mine, Kind::AgentTemplate, &first).await), (Ok(0), Ok(true)));
            // What this tool created is said once, and unsaid.
            assert_eq!(created(&mut connection, Kind::AgentTemplate, &first).await, Ok(false));
            create(&mut connection, Kind::AgentTemplate, &first).await.expect("created");
            create(&mut connection, Kind::AgentTemplate, &first).await.expect("created");
            assert_eq!((created(&mut connection, Kind::AgentTemplate, &first).await, created(&mut connection, Kind::ToolTemplate, &first).await), (Ok(true), Ok(false)));
            uncreate(&mut connection, Kind::AgentTemplate, &first).await.expect("uncreated");
            assert_eq!(created(&mut connection, Kind::AgentTemplate, &first).await, Ok(false));
            // A tool an agent was given for itself is kept as a template is, and is no template.
            own(&mut connection, mine, Kind::Given, &first).await.expect("given");
            own(&mut connection, mine, Kind::Given, &first).await.expect("given");
            assert_eq!((owns(&pool, mine, Kind::Given, &first).await, owns(&pool, theirs, Kind::Given, &first).await, owns(&pool, mine, Kind::Given, &second).await), (Ok(true), Ok(false), Ok(false)));
            assert_eq!(templates(&pool, mine, Kind::Given).await, Ok(vec![first.clone()]));
            assert_eq!(templates(&pool, mine, Kind::AgentTemplate).await.map(|templates| templates.len()), Ok(2));
            disown(&mut connection, mine, Kind::Given, &first).await.expect("taken");
            assert_eq!(owns(&pool, mine, Kind::Given, &first).await, Ok(false));
            drop(connection);
            // An instance is kept under its name before it is made, and is listed only once it is.
            assert_eq!(begin(&pool, mine, Kind::Agent, &first, "dev-one").await, Ok(true));
            assert_eq!(begin(&pool, theirs, Kind::Agent, &first, "dev-one").await, Ok(false));
            assert_eq!(begin(&pool, mine, Kind::Agent, &first, "dev-four").await, Ok(true));
            assert_eq!(begin(&pool, mine, Kind::Agent, &second, "dev-two").await, Ok(true));
            assert_eq!(begin(&pool, mine, Kind::Agent, &first, "dev-three").await, Ok(true));
            assert!(instances(&pool, mine, Kind::Agent, None).await.expect("read").is_empty());
            place(&pool, Kind::Agent, "dev-two", 4).await.expect("placed");
            place(&pool, Kind::Agent, "dev-three", 7).await.expect("placed");
            place(&pool, Kind::Agent, "dev-one", 2).await.expect("placed");
            let named = |made: Vec<Made>| made.iter().map(|made| (made.name.clone(), made.index)).collect::<Vec<_>>();
            // By template, and by number in each.
            assert_eq!(named(instances(&pool, mine, Kind::Agent, None).await.expect("read")), [("dev-one".to_string(), Some(2)), ("dev-three".to_string(), Some(7)), ("dev-two".to_string(), Some(4))]);
            assert_eq!(named(instances(&pool, mine, Kind::Agent, Some(&second)).await.expect("read")), [("dev-two".to_string(), Some(4))]);
            assert!(instances(&pool, theirs, Kind::Agent, None).await.expect("read").is_empty());
            assert_eq!(instance(&pool, mine, Kind::Agent, &first, 7).await.expect("read").map(|made| made.name), Some("dev-three".to_string()));
            assert!(instance(&pool, mine, Kind::Agent, &first, 4).await.expect("read").is_none());
            assert!(instance(&pool, theirs, Kind::Agent, &first, 7).await.expect("read").is_none());
            // One just begun is not abandoned; an instance is not a template, nor a template an instance.
            assert!(abandoned(&pool, mine, Kind::Agent).await.expect("read").is_empty());
            assert_eq!(templates(&pool, mine, Kind::AgentTemplate).await.expect("read").len(), 2);
            sqlx::query("update made set created = now() - interval '1 hour' where kind = 'agent' and name = 'dev-four'").execute(&pool).await.expect("aged");
            assert_eq!(named(abandoned(&pool, mine, Kind::Agent).await.expect("read")), [("dev-four".to_string(), None)]);
            // Another agent's tool does not clean it up, nor one of another namespace.
            assert!(abandoned(&pool, theirs, Kind::Agent).await.expect("read").is_empty());
            assert!(abandoned(&pool, elsewhere, Kind::Agent).await.expect("read").is_empty());
            forget(&pool, Kind::Agent, "dev-four").await.expect("forgotten");
            assert!(abandoned(&pool, mine, Kind::Agent).await.expect("read").is_empty());
            forget(&pool, Kind::Agent, "dev-one").await.expect("forgotten");
            assert_eq!(instances(&pool, mine, Kind::Agent, None).await.expect("read").len(), 2);
            // The lock of one template is held by one transaction at a time.
            let mut holding = pool.begin().await.expect("a transaction");
            lock(&mut holding, Kind::AgentTemplate, &first).await.expect("locked");
            let mut free = pool.begin().await.expect("a transaction");
            lock(&mut free, Kind::ToolTemplate, &first).await.expect("another kind's lock is free");
            free.commit().await.expect("committed");
            let waiting = tokio::spawn({
                let (pool, first) = (pool.clone(), first.clone());
                async move {
                    let mut waiting = pool.begin().await.expect("a transaction");
                    lock(&mut waiting, Kind::AgentTemplate, &first).await.expect("locked");
                    waiting.commit().await.expect("committed");
                }
            });
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
            assert!(!waiting.is_finished(), "the lock was taken while it was held");
            holding.commit().await.expect("committed");
            waiting.await.expect("the one waiting has the lock once it is let go");
        });
    }
}

//! The images this tool's agents pushed, in the image's database:
//! whose each is, and which of them this tool itself brought onto a
//! provider.
//!
//! An image is in the daemon's Store on a provider, under its digest.
//! The Store is the daemon's and no agent's: it says nothing of who
//! put an image there. What is kept here is that.
//!
//! The rules:
//!
//! 1. **An image is an agent's on a provider where that agent pushed
//!    it there through this tool**: by its namespace, its template and
//!    its number, as a sandbox is its: see
//!    [`sandboxes`](crate::sandboxes). Two agents that push one digest
//!    to one provider each own it there.
//! 2. **An image is one row for each owner and each provider**, and a
//!    push of it again writes no second: it says anew what is known of
//!    it, and when.
//! 3. **Every row has a number**, `seq`, that counts up and is never
//!    used twice: the newest image has the highest, and a list is paged
//!    by it.
//! 4. **What this tool brought onto a provider is kept apart**, in
//!    `brought_images`: an image of a digest that the daemon said was
//!    not on that provider before this tool's push put it there. Only
//!    such an image is ever removed from a provider by this tool: one
//!    that was there before any agent pushed it is not this tool's to
//!    remove, whoever owns it here.
//! 5. **What is done to one image is done one at a time**, by whoever
//!    holds its lock: every Developer tool of this image shares these
//!    tables, and two of them deciding at once whether an image has
//!    another owner would each find none. The lock is the database's,
//!    held for one transaction: see [`lock`].

// Until the tools that push, merge and delete are here, most of this
// has no caller.
#![allow(dead_code)]

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row as _};

use crate::providers::Provider;
use crate::sandboxes::Owner;
use crate::store::failed;

/// The images: rules 1 to 3. `platforms` is a JSON array, `origin` a
/// JSON object, each as last said. `bytes` is null where no push said
/// how large the image is.
pub const IMAGES: &str = "create table if not exists images (
        seq bigint generated always as identity primary key,
        namespace text not null,
        agent_template text not null,
        agent_index bigint not null,
        issuer text not null,
        subject text not null,
        digest text not null,
        platforms text not null,
        bytes bigint,
        origin text not null,
        pushed timestamptz not null default now(),
        unique (namespace, agent_template, agent_index, issuer, subject, digest)
    )";

/// What this tool brought onto a provider: rule 4.
pub const BROUGHT: &str = "create table if not exists brought_images (
        issuer text not null,
        subject text not null,
        digest text not null,
        primary key (issuer, subject, digest)
    )";

/// Whose images: one agent's, under this tool's namespace.
#[derive(Debug, Clone, Copy)]
pub struct Whose<'a> {
    /// This tool's namespace.
    pub namespace: &'a str,
    /// The agent.
    pub owner: &'a Owner,
}

/// One image, as it is kept.
#[derive(Debug, Clone, PartialEq)]
pub struct Owned {
    /// Its number: rule 3.
    pub seq: i64,
    /// The provider it is on.
    pub provider: Provider,
    /// Its digest.
    pub digest: String,
    /// The platforms it has there, as last said.
    pub platforms: Vec<String>,
    /// How large it is, as last said, where anything said.
    pub bytes: Option<u64>,
    /// Where it came from: a sandbox, another provider, a merge.
    pub origin: Value,
    /// When it was last pushed, in seconds since 1970.
    pub pushed: i64,
    /// How long ago that was, in seconds, by the database's clock.
    pub age: i64,
}

/// What every read of an image selects.
macro_rules! select {
    () => {
        "select seq, issuer, subject, digest, platforms, bytes, origin, extract(epoch from pushed)::bigint as pushed, extract(epoch from now() - pushed)::bigint as age from images"
    };
}

/// A number, as the database keeps it.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// A row, read.
fn read(row: &PgRow) -> Result<Owned, sqlx::Error> {
    Ok(Owned {
        seq: row.try_get("seq")?,
        provider: Provider { issuer: row.try_get("issuer")?, subject: row.try_get("subject")? },
        digest: row.try_get("digest")?,
        platforms: serde_json::from_str(&row.try_get::<String, _>("platforms")?).unwrap_or_default(),
        bytes: row.try_get::<Option<i64>, _>("bytes")?.and_then(|bytes| u64::try_from(bytes).ok()),
        origin: serde_json::from_str(&row.try_get::<String, _>("origin")?).unwrap_or_default(),
        pushed: row.try_get("pushed")?,
        age: row.try_get("age")?,
    })
}

/// Rows, read.
fn all(rows: &[PgRow]) -> Result<Vec<Owned>, String> {
    rows.iter().map(read).collect::<Result<Vec<_>, _>>().map_err(failed)
}

/// Hold the lock of the image `digest` on `provider`, until the
/// transaction `connection` is in ends: rule 5. It waits for whoever
/// holds it.
pub async fn lock(connection: &mut PgConnection, provider: &Provider, digest: &str) -> Result<(), String> {
    // One text of the three, which no other three make: none of them holds a newline.
    let named = format!("{}\n{}\n{digest}", provider.issuer, provider.subject);
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 0))").bind(named).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// The image `digest` on `provider` is `whose`: rules 1 and 2. What is
/// said of it now is kept, and how large it is where this says.
pub async fn keep(connection: &mut PgConnection, whose: Whose<'_>, provider: &Provider, digest: &str, platforms: &[String], bytes: Option<u64>, origin: &Value) -> Result<(), String> {
    sqlx::query(
        "insert into images (namespace, agent_template, agent_index, issuer, subject, digest, platforms, bytes, origin) values ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         on conflict (namespace, agent_template, agent_index, issuer, subject, digest) do update set platforms = excluded.platforms, bytes = coalesce(excluded.bytes, images.bytes), origin = excluded.origin, pushed = now()",
    )
    .bind(whose.namespace)
    .bind(&whose.owner.template)
    .bind(signed(whose.owner.index))
    .bind(&provider.issuer)
    .bind(&provider.subject)
    .bind(digest)
    .bind(serde_json::to_string(platforms).unwrap_or_else(|_| "[]".to_string()))
    .bind(bytes.map(signed))
    .bind(origin.to_string())
    .execute(connection)
    .await
    .map_err(failed)?;
    Ok(())
}

/// The image `digest` on `provider`, where it is `whose`.
pub async fn held(pool: &PgPool, whose: Whose<'_>, provider: &Provider, digest: &str) -> Result<Option<Owned>, String> {
    let rows = sqlx::query(concat!(select!(), " where namespace = $1 and agent_template = $2 and agent_index = $3 and issuer = $4 and subject = $5 and digest = $6"))
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .bind(&provider.issuer)
        .bind(&provider.subject)
        .bind(digest)
        .fetch_all(pool)
        .await
        .map_err(failed)?;
    Ok(all(&rows)?.into_iter().next())
}

/// Every provider's image `digest` that is `whose`, the newest first.
pub async fn anywhere(pool: &PgPool, whose: Whose<'_>, digest: &str) -> Result<Vec<Owned>, String> {
    let rows = sqlx::query(concat!(select!(), " where namespace = $1 and agent_template = $2 and agent_index = $3 and digest = $4 order by seq desc")).bind(whose.namespace).bind(&whose.owner.template).bind(signed(whose.owner.index)).bind(digest).fetch_all(pool).await.map_err(failed)?;
    all(&rows)
}

/// Which part of an agent's images a list reads.
#[derive(Debug, Clone, Copy, Default)]
pub struct Reach<'a> {
    /// Only those on this provider.
    pub provider: Option<&'a Provider>,
    /// Only those of this digest.
    pub digest: Option<&'a str>,
    /// Only those listed after this one: older than it, with a lower
    /// number.
    pub after: Option<i64>,
    /// Only those listed before this one: newer than it, with a higher
    /// number.
    pub before: Option<i64>,
}

/// Up to `count` of the images that are `whose`, in `reach`: the
/// newest first, or, with `last`, the oldest of them, which are the
/// ones listed last. Either way they are answered newest first.
pub async fn some(pool: &PgPool, whose: Whose<'_>, reach: Reach<'_>, count: u64, last: bool) -> Result<Vec<Owned>, String> {
    let order = if last { "asc" } else { "desc" };
    let statement = format!(
        "{} where namespace = $1 and agent_template = $2 and agent_index = $3 and ($4::text is null or (issuer = $4 and subject = $5)) and ($6::text is null or digest = $6) \
         and ($7::bigint is null or seq < $7) and ($8::bigint is null or seq > $8) order by seq {order} limit $9",
        select!()
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(statement))
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .bind(reach.provider.map(|provider| provider.issuer.as_str()))
        .bind(reach.provider.map(|provider| provider.subject.as_str()))
        .bind(reach.digest)
        .bind(reach.after)
        .bind(reach.before)
        .bind(signed(count))
        .fetch_all(pool)
        .await
        .map_err(failed)?;
    let mut images = all(&rows)?;
    if last {
        images.reverse();
    }
    Ok(images)
}

/// How many other owners the image `digest` on `provider` has than
/// `whose`: under any namespace, since a provider's Store is one for
/// all of them.
pub async fn others(connection: &mut PgConnection, whose: Whose<'_>, provider: &Provider, digest: &str) -> Result<u64, String> {
    sqlx::query_scalar::<_, i64>("select count(*) from images where issuer = $1 and subject = $2 and digest = $3 and not (namespace = $4 and agent_template = $5 and agent_index = $6)")
        .bind(&provider.issuer)
        .bind(&provider.subject)
        .bind(digest)
        .bind(whose.namespace)
        .bind(&whose.owner.template)
        .bind(signed(whose.owner.index))
        .fetch_one(connection)
        .await
        .map(|count| u64::try_from(count).unwrap_or(0))
        .map_err(failed)
}

/// The image numbered `seq` is its owner's no longer.
pub async fn forget(connection: &mut PgConnection, seq: i64) -> Result<(), String> {
    sqlx::query("delete from images where seq = $1").bind(seq).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// The image numbered `seq` is its owner's no longer, where its last
/// push is at least `settled` seconds ago: one pushed again since is
/// kept. Whether it was deleted.
pub async fn forget_settled(connection: &mut PgConnection, seq: i64, settled: i64) -> Result<bool, String> {
    sqlx::query("delete from images where seq = $1 and pushed <= now() - make_interval(secs => $2)").bind(seq).bind(settled as f64).execute(connection).await.map(|done| done.rows_affected() > 0).map_err(failed)
}

/// The image numbered `seq` has `platforms` now, and is `bytes` large
/// where that is known: what its provider says of it, kept.
pub async fn say(connection: &mut PgConnection, seq: i64, platforms: &[String], bytes: Option<u64>) -> Result<(), String> {
    sqlx::query("update images set platforms = $2, bytes = coalesce($3, bytes) where seq = $1").bind(seq).bind(serde_json::to_string(platforms).unwrap_or_else(|_| "[]".to_string())).bind(bytes.map(signed)).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// This tool brought the image `digest` onto `provider`: rule 4.
pub async fn bring(connection: &mut PgConnection, provider: &Provider, digest: &str) -> Result<(), String> {
    sqlx::query("insert into brought_images (issuer, subject, digest) values ($1, $2, $3) on conflict do nothing").bind(&provider.issuer).bind(&provider.subject).bind(digest).execute(connection).await.map_err(failed)?;
    Ok(())
}

/// Whether this tool brought the image `digest` onto `provider`: rule 4.
pub async fn brought(connection: &mut PgConnection, provider: &Provider, digest: &str) -> Result<bool, String> {
    sqlx::query_scalar("select exists(select 1 from brought_images where issuer = $1 and subject = $2 and digest = $3)").bind(&provider.issuer).bind(&provider.subject).bind(digest).fetch_one(connection).await.map_err(failed)
}

/// The image `digest` is on `provider` no longer, so nothing is kept
/// of who brought it.
pub async fn unbring(connection: &mut PgConnection, provider: &Provider, digest: &str) -> Result<(), String> {
    sqlx::query("delete from brought_images where issuer = $1 and subject = $2 and digest = $3").bind(&provider.issuer).bind(&provider.subject).bind(digest).execute(connection).await.map_err(failed)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_image_is_one_row_for_each_owner_and_each_provider() {
        assert!(IMAGES.contains("unique (namespace, agent_template, agent_index, issuer, subject, digest)"));
        assert!(IMAGES.contains("seq bigint generated always as identity primary key"));
        assert!(BROUGHT.contains("primary key (issuer, subject, digest)"));
    }

    fn provider(subject: &str) -> Provider {
        Provider { issuer: "https://identity.diverge.network".to_string(), subject: subject.to_string() }
    }

    /// Everything the images ask of the database, against a real one:
    /// run with `DEVELOPER_TEST_POSTGRES` set to the URL of a database
    /// that may be written to. Without it, nothing is tested here.
    #[test]
    fn the_images_are_kept_and_owned_in_the_database() {
        let Ok(url) = std::env::var("DEVELOPER_TEST_POSTGRES") else { return };
        tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("a runtime").block_on(async {
            let pool = PgPool::connect(&url).await.expect("the database");
            for statement in ["drop table if exists images, brought_images", IMAGES, BROUGHT] {
                sqlx::query(statement).execute(&pool).await.expect("a table");
            }
            let (one, other) = (Owner { template: "a".repeat(64), index: 0 }, Owner { template: "a".repeat(64), index: 1 });
            let (mine, theirs) = (Whose { namespace: "team", owner: &one }, Whose { namespace: "team", owner: &other });
            let (here, there) = (provider("here"), provider("there"));
            let (first, second) = (format!("sha256:{}", "1".repeat(64)), format!("sha256:{}", "2".repeat(64)));
            let mut connection = pool.acquire().await.expect("a connection");
            // Kept: one row for each owner and each provider.
            keep(&mut connection, mine, &here, &first, &["linux/amd64".to_string()], Some(100), &json!({ "sandbox": "main" })).await.expect("kept");
            keep(&mut connection, mine, &there, &first, &["linux/amd64".to_string()], None, &json!({ "provider": "here" })).await.expect("kept");
            keep(&mut connection, mine, &here, &second, &["linux/arm64".to_string()], Some(7), &json!({ "sandbox": "main" })).await.expect("kept");
            keep(&mut connection, theirs, &here, &first, &["linux/amd64".to_string()], Some(100), &json!({ "sandbox": "other" })).await.expect("kept");
            let image = held(&pool, mine, &here, &first).await.expect("read").expect("the image");
            assert_eq!((image.platforms.clone(), image.bytes, image.origin.clone()), (vec!["linux/amd64".to_string()], Some(100), json!({ "sandbox": "main" })));
            assert!(image.pushed > 1_700_000_000 && (0..60).contains(&image.age));
            // Pushed again: the same row, with what is said now, and the size kept where none is said.
            keep(&mut connection, mine, &here, &first, &["linux/amd64".to_string(), "linux/arm64".to_string()], None, &json!({ "sandbox": "again" })).await.expect("kept");
            let again = held(&pool, mine, &here, &first).await.expect("read").expect("the image");
            assert_eq!((again.seq, again.platforms.len(), again.bytes, again.origin), (image.seq, 2, Some(100), json!({ "sandbox": "again" })));
            // An agent's own, and no other's; on every provider, by digest.
            assert!(held(&pool, theirs, &there, &first).await.expect("read").is_none());
            assert_eq!(anywhere(&pool, mine, &first).await.expect("read").iter().map(|image| image.provider.subject.clone()).collect::<Vec<_>>(), ["there", "here"]);
            assert!(anywhere(&pool, theirs, &second).await.expect("read").is_empty());
            // A list is the newest first, in reach, a part at a time, from either end.
            let numbers = |images: Vec<Owned>| images.iter().map(|image| image.seq).collect::<Vec<_>>();
            let every = numbers(some(&pool, mine, Reach::default(), 50, false).await.expect("read"));
            assert_eq!(every.len(), 3);
            assert!(every.windows(2).all(|pair| pair[0] > pair[1]));
            assert_eq!(numbers(some(&pool, mine, Reach::default(), 2, false).await.expect("read")), every[..2]);
            assert_eq!(numbers(some(&pool, mine, Reach { after: Some(every[0]), ..Reach::default() }, 50, false).await.expect("read")), every[1..]);
            assert_eq!(numbers(some(&pool, mine, Reach { before: Some(every[2]), ..Reach::default() }, 1, true).await.expect("read")), every[1..2]);
            assert_eq!(numbers(some(&pool, mine, Reach { before: Some(every[2]), ..Reach::default() }, 50, true).await.expect("read")), every[..2]);
            assert_eq!(some(&pool, mine, Reach { provider: Some(&there), ..Reach::default() }, 50, false).await.expect("read").len(), 1);
            assert_eq!(some(&pool, mine, Reach { digest: Some(&second), ..Reach::default() }, 50, false).await.expect("read").len(), 1);
            assert_eq!(some(&pool, mine, Reach { provider: Some(&here), digest: Some(&first), ..Reach::default() }, 50, false).await.expect("read").len(), 1);
            // Other owners are counted on that provider alone, under any namespace.
            assert_eq!(others(&mut connection, mine, &here, &first).await, Ok(1));
            assert_eq!(others(&mut connection, mine, &there, &first).await, Ok(0));
            let elsewhere = Whose { namespace: "another", owner: &one };
            keep(&mut connection, elsewhere, &there, &first, &[], None, &json!({})).await.expect("kept");
            assert_eq!(others(&mut connection, mine, &there, &first).await, Ok(1));
            // What its provider says of it is kept; forgotten, it is its owner's no longer.
            say(&mut connection, again.seq, &["linux/arm64".to_string()], Some(40)).await.expect("said");
            let said = held(&pool, mine, &here, &first).await.expect("read").expect("the image");
            assert_eq!((said.platforms, said.bytes), (vec!["linux/arm64".to_string()], Some(40)));
            // One just pushed is not forgotten as settled; one as old as asked is.
            assert_eq!(forget_settled(&mut connection, again.seq, 60).await, Ok(false));
            assert!(held(&pool, mine, &here, &first).await.expect("read").is_some());
            let third = held(&pool, mine, &here, &second).await.expect("read").expect("the image");
            assert_eq!(forget_settled(&mut connection, third.seq, 0).await, Ok(true));
            assert!(held(&pool, mine, &here, &second).await.expect("read").is_none());
            forget(&mut connection, again.seq).await.expect("forgotten");
            assert!(held(&pool, mine, &here, &first).await.expect("read").is_none());
            assert_eq!(others(&mut connection, theirs, &here, &first).await, Ok(0));
            // What this tool brought is said once, and unsaid.
            assert_eq!(brought(&mut connection, &here, &first).await, Ok(false));
            bring(&mut connection, &here, &first).await.expect("brought");
            bring(&mut connection, &here, &first).await.expect("brought");
            assert_eq!((brought(&mut connection, &here, &first).await, brought(&mut connection, &there, &first).await), (Ok(true), Ok(false)));
            unbring(&mut connection, &here, &first).await.expect("unbrought");
            assert_eq!(brought(&mut connection, &here, &first).await, Ok(false));
            drop(connection);
            // The lock of one image is held by one transaction at a time, and another image's is free.
            let mut holding = pool.begin().await.expect("a transaction");
            lock(&mut holding, &here, &first).await.expect("locked");
            let mut free = pool.begin().await.expect("a transaction");
            lock(&mut free, &here, &second).await.expect("another image's lock is free");
            free.commit().await.expect("committed");
            let waiting = tokio::spawn({
                let (pool, here, first) = (pool.clone(), here.clone(), first.clone());
                async move {
                    let mut waiting = pool.begin().await.expect("a transaction");
                    lock(&mut waiting, &here, &first).await.expect("locked");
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

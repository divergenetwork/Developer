//! `persist_path`, `list_persisted_paths` and `delete_persisted_path`:
//! directories that outlast the container.
//!
//! A sandbox's container is new from its image at every start, and is
//! stopped with no warning once nothing uses it. What an agent writes
//! in it is gone then. A directory it persists is not: its contents
//! are kept in the sandbox's own database, and put back at every
//! start, before any tool is served: see [`restore`](crate::restore).
//!
//! # A persist is a snapshot
//!
//! What is kept is the directory as it was when `persist_path` was
//! called. Nothing is saved when the container stops, since nothing
//! is told that it will. What changes afterwards is kept by persisting
//! again, with `overwrite`.
//!
//! # No two persisted paths overlap
//!
//! A path is refused where it is inside a persisted path, or has one
//! inside it: restoring one would write into the other. Two beside
//! each other never overlap. The same path again is by `overwrite`:
//!
//! | call | the exact path is persisted | it is not |
//! |---|---|---|
//! | without `overwrite` | refused | kept |
//! | with `overwrite` | replaced | refused |
//!
//! So nothing is replaced without being asked to be, and `overwrite`
//! never makes a path that was not there.

use std::path::Path;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use diverge_sdk::container_proxy::inside::{Client, Scope};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row as _};
use tokio::sync::{Mutex, OnceCell, mpsc};

use crate::page::{self, Asked};
use crate::{archive, restore};

/// The harness's own folder, which is never persisted: the image's
/// document, the proxy, and everything the sandbox keeps for itself.
const HARNESS: &str = "/.diverge";

/// Every statement that makes the tables, in order; each safe to run
/// again. The third keeps Postgres from compressing what is compressed
/// already. The last two are no part of what is persisted, and are
/// here since this is the sandbox's one database: the one GitHub
/// account kept as the active one, which is [`github`](crate::github)'s,
/// and the directory and the environment the last command of each
/// channel left, which are [`bash`](crate::bash)'s.
const STATEMENTS: [&str; 6] = [
    "create table if not exists persisted (
        path text primary key,
        files bigint not null,
        bytes bigint not null,
        stored_bytes bigint not null,
        chunks integer not null,
        saved timestamptz not null default now()
    )",
    "create table if not exists persisted_chunks (
        path text not null references persisted (path) on delete cascade,
        part integer not null,
        data bytea not null,
        primary key (path, part)
    )",
    "alter table persisted_chunks alter column data set storage external",
    "create table if not exists github_active (
        one boolean primary key default true check (one),
        id bigint not null
    )",
    "create table if not exists bash_state (
        channel integer primary key,
        cwd text not null,
        env text not null
    )",
    // The pushes this sandbox made, which are what it may publish.
    crate::publish::STATEMENT,
];

/// How many times the tables are ensured before giving up: two
/// programs that make one table at one instant can have one refused.
const ENSURED: usize = 3;

/// How long a connection is waited for. The database is on the
/// loopback: one that has not answered by then is not there.
const WAITED: Duration = Duration::from_secs(10);

/// The proxy beside the program.
static CLIENT: LazyLock<Client> = LazyLock::new(Client::new);

/// The pool, made and the tables ensured on first use. A failure
/// leaves nothing behind, so the next use tries again.
static POOL: OnceCell<PgPool> = OnceCell::const_new();

/// One change to what is persisted at a time: a persist, or a delete.
static CHANGING: Mutex<()> = Mutex::const_new(());

/// A failure of the database, said.
pub fn failed(error: sqlx::Error) -> String {
    format!("the sandbox's database could not be reached: {error}")
}

/// The pool: the sandbox's own database, `Instance`, which is this
/// one sandbox's, outlasts its container, and goes when the sandbox is
/// deleted.
pub async fn pool() -> Result<&'static PgPool, String> {
    POOL.get_or_try_init(|| async {
        let pool = PgPoolOptions::new().max_connections(4).acquire_timeout(WAITED).connect(&CLIENT.postgres_url(Scope::Instance)).await?;
        let mut attempt = 1;
        loop {
            let ensured = async {
                for statement in STATEMENTS {
                    sqlx::query(statement).execute(&pool).await?;
                }
                Ok::<_, sqlx::Error>(())
            };
            match ensured.await {
                Ok(()) => break,
                Err(error) if attempt == ENSURED => return Err(error),
                Err(_) => attempt += 1,
            }
        }
        Ok(pool)
    })
    .await
    .map_err(failed)
}

/// The parts of a path: what is between its `/`s, none of them empty.
fn parts(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').filter(|part| !part.is_empty())
}

/// `path` as it is written once: absolute, each part once, with one
/// `/` between two and none at its end. `None` for a path that is not
/// absolute, or that has a `.` or a `..` in it, which name no one
/// place by themselves.
fn normal(path: &str) -> Option<String> {
    if !path.starts_with('/') || path.contains('\0') || parts(path).any(|part| part == "." || part == "..") {
        return None;
    }
    Some(format!("/{}", parts(path).collect::<Vec<_>>().join("/")))
}

/// Whether `inner` is `outer` or beneath it, part by part: `/a/bc` is
/// not within `/a/b`.
fn within(inner: &str, outer: &str) -> bool {
    let mut inner = parts(inner);
    parts(outer).all(|part| inner.next() == Some(part))
}

/// How a path stands to one that is persisted.
#[derive(Debug, PartialEq, Eq)]
enum Clash<'a> {
    /// It is that path.
    Equal,
    /// It is inside that path.
    Inside(&'a str),
    /// That path is inside it.
    Contains(&'a str),
}

/// How `new` stands to the persisted paths `kept`: the first it is,
/// is inside, or contains. `None` where it overlaps none.
fn clash<'a>(new: &str, kept: &'a [String]) -> Option<Clash<'a>> {
    kept.iter().find_map(|kept| match (within(new, kept), within(kept, new)) {
        (true, true) => Some(Clash::Equal),
        (true, false) => Some(Clash::Inside(kept)),
        (false, true) => Some(Clash::Contains(kept)),
        (false, false) => None,
    })
}

/// Whether `new` may be persisted, `kept` being what is: `true` where
/// it replaces what is kept of it, `false` where it is kept anew, and
/// otherwise why not. See [No two persisted paths overlap](self).
fn decided(new: &str, overwrite: bool, kept: &[String]) -> Result<bool, String> {
    match (clash(new, kept), overwrite) {
        (Some(Clash::Inside(kept)), _) => Err(format!("{new} is inside {kept}, which is persisted: what is in a persisted directory is kept with it")),
        (Some(Clash::Contains(kept)), _) => Err(format!("{new} has {kept} inside it, which is persisted: delete that one first, to persist the whole")),
        (Some(Clash::Equal), true) => Ok(true),
        (Some(Clash::Equal), false) => Err(format!("{new} is persisted already: pass `overwrite` to replace what is kept of it")),
        (None, false) => Ok(false),
        (None, true) => Err(format!("{new} is not persisted, so there is nothing to overwrite: persist it without `overwrite`")),
    }
}

/// The places something is mounted at, as `/proc/self/mountinfo`
/// lists them: the fifth word of each line, with the spaces and the
/// like that the kernel writes as `\040` put back.
fn mounts(mountinfo: &str) -> Vec<String> {
    let unescaped = |written: &str| {
        let (mut read, mut bytes) = (Vec::new(), written.bytes().peekable());
        while let Some(byte) = bytes.next() {
            let digits: Vec<u8> = if byte == b'\\' { bytes.clone().take(3).collect() } else { Vec::new() };
            match std::str::from_utf8(&digits).ok().filter(|digits| digits.len() == 3).and_then(|digits| u8::from_str_radix(digits, 8).ok()) {
                Some(escaped) => {
                    read.push(escaped);
                    bytes.nth(2);
                }
                None => read.push(byte),
            }
        }
        String::from_utf8_lossy(&read).into_owned()
    };
    mountinfo.lines().filter_map(|line| line.split(' ').nth(4)).map(unescaped).collect()
}

/// The places something is mounted at in this container, now. None
/// where the kernel cannot be asked.
pub fn mounted() -> Vec<String> {
    std::fs::read_to_string("/proc/self/mountinfo").map(|mountinfo| mounts(&mountinfo)).unwrap_or_default()
}

/// Why `path` is never persisted, `mounts` being where something is
/// mounted, or `None` where it may be. The rules:
///
/// 1. **Not the root**: everything is inside it.
/// 2. **Not the harness's folder**, nor anything in it, nor anything
///    that has it inside.
/// 3. **Not a place something is mounted at**, nor anything inside
///    one, nor anything that has one inside. What is mounted is not
///    the container's to keep: the kernel's own filesystems, a volume,
///    which is kept by itself, and the files the container's runtime
///    puts in `/etc`. The root's own mount is the one every path is
///    inside, and is not counted.
pub fn refused(path: &str, mounts: &[String]) -> Option<String> {
    if parts(path).next().is_none() {
        return Some("the root is not persisted: everything is inside it".to_string());
    }
    if within(path, HARNESS) || within(HARNESS, path) {
        return Some(format!("{path} is, is in, or holds {HARNESS}, the harness's own folder, which is not persisted"));
    }
    mounts.iter().filter(|mount| parts(mount).next().is_some()).find(|mount| within(path, mount) || within(mount, path)).map(|mount| format!("{path} is, is in, or holds {mount}, where something is mounted: what is mounted is not the container's to persist"))
}

/// The directory `path` names, as it is written once: every link in
/// it followed, so that two spellings of one directory are one path.
fn canonical(path: &str) -> Result<String, String> {
    if normal(path).is_none() {
        return Err(format!("`path` is an absolute path with no `.` and no `..` in it, and {path:?} is not"));
    }
    let followed = std::fs::canonicalize(path).map_err(|error| format!("{path} could not be read: {error}"))?;
    if !followed.is_dir() {
        return Err(format!("{path} is not a directory: a directory is what is persisted"));
    }
    let followed = followed.to_str().ok_or_else(|| format!("{path} is not named in UTF-8"))?;
    normal(followed).ok_or_else(|| format!("{path} names no absolute path"))
}

/// One persisted path, as the database keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    /// The path.
    pub path: String,
    /// How many files and links it held.
    pub files: i64,
    /// How many bytes its files held.
    pub bytes: i64,
    /// How many bytes its archive is.
    pub stored_bytes: i64,
    /// How many pieces its archive is in.
    pub chunks: i32,
    /// When it was kept, in seconds since 1970.
    pub saved: i64,
}

/// Every persisted path, in no order.
pub async fn kept() -> Result<Vec<Kept>, String> {
    let rows = sqlx::query("select path, files, bytes, stored_bytes, chunks, extract(epoch from saved)::bigint as saved from persisted").fetch_all(pool().await?).await.map_err(failed)?;
    rows.iter()
        .map(|row| Ok(Kept { path: row.try_get("path")?, files: row.try_get("files")?, bytes: row.try_get("bytes")?, stored_bytes: row.try_get("stored_bytes")?, chunks: row.try_get("chunks")?, saved: row.try_get("saved")? }))
        .collect::<Result<_, sqlx::Error>>()
        .map_err(failed)
}

/// One piece of a persisted path's archive, or `None` where there is
/// no such piece.
pub async fn piece(path: &str, part: i32) -> Result<Option<Vec<u8>>, String> {
    let row = sqlx::query("select data from persisted_chunks where path = $1 and part = $2").bind(path).bind(part).fetch_optional(pool().await?).await.map_err(failed)?;
    row.map(|row| row.try_get("data")).transpose().map_err(failed)
}

/// `persist_path`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Persist {
    /// The directory to persist, as an absolute path in the sandbox.
    pub path: String,
    /// Replace what is kept of this exact path. With it, the path must
    /// be persisted already; without it, the path must not be. Absent,
    /// `false`.
    #[serde(default)]
    pub overwrite: bool,
}

/// `list_persisted_paths`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the paths after this one. The last `path` of one
    /// answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the paths before this one. Alone, it asks for the
    /// page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// `delete_persisted_path`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// The persisted path, as `list_persisted_paths` gives it.
    pub path: String,
}

/// `persist_path`: the directory, kept.
///
/// The rules:
///
/// 1. **The path is checked before anything is read**: that it names a
///    directory, that it may be persisted at all, and how it stands to
///    what is persisted.
/// 2. **It is kept whole or not at all.** The directory's archive and
///    the record of it are written in one transaction, which is
///    committed only once the whole directory has been read. With
///    `overwrite`, what was kept before is replaced in that same
///    transaction: a failure part way, or the container stopped,
///    leaves it as it was.
/// 3. **The answer says what was kept**: `path`, as it is kept;
///    `files`, how many files and links; `bytes`, what they hold;
///    `stored_bytes`, what the archive takes in the database;
///    `skipped`, how many sockets, pipes and devices were left out;
///    and `seconds`, how long it took.
pub async fn persist(parameters: Persist) -> Result<Value, String> {
    let _changing = CHANGING.lock().await;
    // Rule 1.
    let path = canonical(&parameters.path)?;
    if let Some(why) = refused(&path, &mounted()) {
        return Err(why);
    }
    let pool = pool().await?;
    let persisted: Vec<String> = kept().await?.into_iter().map(|kept| kept.path).collect();
    let replaced = decided(&path, parameters.overwrite, &persisted)?;
    // Rule 2.
    let began = Instant::now();
    let mut transaction = pool.begin().await.map_err(failed)?;
    if replaced {
        sqlx::query("delete from persisted where path = $1").bind(&path).execute(&mut *transaction).await.map_err(failed)?;
    }
    sqlx::query("insert into persisted (path, files, bytes, stored_bytes, chunks) values ($1, 0, 0, 0, 0)").bind(&path).execute(&mut *transaction).await.map_err(failed)?;
    // The directory is read on a thread of its own, a piece at a time:
    // the next is not made until this one has been written.
    let (pieces, mut made) = mpsc::channel::<Vec<u8>>(1);
    let root = path.clone();
    let reading = tokio::task::spawn_blocking(move || archive::pack(Path::new(&root), archive::CHUNK, |piece| pieces.blocking_send(piece).map_err(|_| std::io::Error::other("the persist was given up"))));
    let mut part = 0i32;
    let mut written = Ok(());
    while let Some(piece) = made.recv().await {
        written = sqlx::query("insert into persisted_chunks (path, part, data) values ($1, $2, $3)").bind(&path).bind(part).bind(piece).execute(&mut *transaction).await.map(|_| ()).map_err(failed);
        if written.is_err() {
            break;
        }
        part += 1;
    }
    // Let go of, so that a reading that still has a piece to hand over
    // is told nobody takes it, and ends.
    drop(made);
    let packed = reading.await.map_err(|error| format!("the directory could not be read: {error}"));
    written?;
    let packed = packed??;
    sqlx::query("update persisted set files = $2, bytes = $3, stored_bytes = $4, chunks = $5, saved = now() where path = $1")
        .bind(&path)
        .bind(i64::try_from(packed.files).unwrap_or(i64::MAX))
        .bind(i64::try_from(packed.bytes).unwrap_or(i64::MAX))
        .bind(i64::try_from(packed.stored_bytes).unwrap_or(i64::MAX))
        .bind(i32::try_from(packed.chunks).map_err(|_| "the directory's archive is in more pieces than can be counted".to_string())?)
        .execute(&mut *transaction)
        .await
        .map_err(failed)?;
    transaction.commit().await.map_err(failed)?;
    // What is on the disk is what is kept: there is nothing to restore
    // of it at this start.
    restore::kept(&path);
    // Rule 3.
    Ok(json!({ "path": path, "files": packed.files, "bytes": packed.bytes, "stored_bytes": packed.stored_bytes, "skipped": packed.skipped, "seconds": began.elapsed().as_secs() }))
}

/// `list_persisted_paths`: a page of the persisted paths, sorted by
/// `path`, as `paths`, with `more_before` and `more_after`. Each has
/// `path`; `files`; `bytes`, what its files held; `stored_bytes`, what
/// it takes in the database; `saved`, when it was kept; and
/// `restored`, whether it is on the disk as it was kept, with `error`,
/// why not, where it could not be put back at this start.
pub async fn list(parameters: List) -> Result<Value, String> {
    let mut kept = kept().await?;
    kept.sort_by(|a, b| a.path.cmp(&b.path));
    let asked = Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(kept, asked, |sorted, cursor| page::by_key(sorted, cursor, |kept| &kept.path))?;
    let paths = page
        .iter()
        .map(|kept| {
            let mut entry = json!({ "path": kept.path, "files": kept.files, "bytes": kept.bytes, "stored_bytes": kept.stored_bytes, "saved": kept.saved });
            let failed = restore::failed(&kept.path);
            entry["restored"] = json!(failed.is_none());
            if let Some(why) = failed {
                entry["error"] = json!(why);
            }
            entry
        })
        .collect();
    Ok(page::answered("paths", paths, more_before, more_after))
}

/// `delete_persisted_path`: what is kept of a path, deleted, as
/// `deleted`: `false` where the path was not persisted. The directory
/// on the disk is left as it is, and is gone at the next start, as
/// everything not persisted is. The path is named as it is kept:
/// nothing is read from the disk, where it may be no longer.
pub async fn delete(parameters: Delete) -> Result<Value, String> {
    let _changing = CHANGING.lock().await;
    let path = normal(&parameters.path).ok_or_else(|| format!("`path` is a persisted path, as `list_persisted_paths` gives it, and {:?} is not one", parameters.path))?;
    let deleted = sqlx::query("delete from persisted where path = $1").bind(&path).execute(pool().await?).await.map_err(failed)?;
    restore::forgotten(&path);
    Ok(json!({ "deleted": deleted.rows_affected() > 0 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(paths: &[&str]) -> Vec<String> {
        paths.iter().map(|path| path.to_string()).collect()
    }

    #[test]
    fn a_path_is_written_once() {
        assert_eq!(normal("/root").as_deref(), Some("/root"));
        assert_eq!(normal("/root/").as_deref(), Some("/root"));
        assert_eq!(normal("//root///work/").as_deref(), Some("/root/work"));
        assert_eq!(normal("/").as_deref(), Some("/"));
        for path in ["root", "", "/root/../etc", "/root/./work", "./root"] {
            assert_eq!(normal(path), None, "{path}");
        }
    }

    #[test]
    fn how_two_paths_stand() {
        let persisted = kept(&["/root", "/work/a"]);
        assert_eq!(clash("/root", &persisted), Some(Clash::Equal));
        assert_eq!(clash("/root/foo", &persisted), Some(Clash::Inside("/root")));
        assert_eq!(clash("/work", &persisted), Some(Clash::Contains("/work/a")));
        // Beside one another, and a name that only begins as another does.
        assert_eq!(clash("/work/b", &persisted), None);
        assert_eq!(clash("/rooted", &persisted), None);
        assert_eq!(clash("/work/ab", &persisted), None);
        assert_eq!(clash("/root/foo", &kept(&["/root/bar"])), None);
    }

    #[test]
    fn overwrite_only_ever_replaces_the_very_path() {
        let persisted = kept(&["/root"]);
        // The exact path: refused without, replaced with.
        assert!(decided("/root", false, &persisted).is_err());
        assert_eq!(decided("/root", true, &persisted), Ok(true));
        // A path that is not there: kept without, refused with.
        assert_eq!(decided("/work", false, &persisted), Ok(false));
        assert!(decided("/work", true, &persisted).is_err());
        // Inside a persisted path, and holding one: refused either way.
        for overwrite in [false, true] {
            assert!(decided("/root/foo", overwrite, &persisted).is_err());
            assert!(decided("/root/foo", overwrite, &kept(&["/root/foo/bar"])).is_err());
        }
        // Two beside each other are both kept.
        assert_eq!(decided("/root/foo", false, &kept(&["/root/bar"])), Ok(false));
    }

    #[test]
    fn where_something_is_mounted() {
        let mountinfo = "\
22 1 0:20 / / rw,relatime - overlay overlay rw
23 22 0:21 / /proc rw,nosuid - proc proc rw
24 22 0:22 / /dev rw,nosuid - tmpfs tmpfs rw
30 22 8:1 /containers/x/hosts /etc/hosts rw - ext4 /dev/sda1 rw
31 22 8:1 /volumes/data /data/my\\040volume rw - ext4 /dev/sda1 rw
32 22 8:1 /proxy /.diverge/diverge-container-proxy ro - ext4 /dev/sda1 ro
";
        assert_eq!(mounts(mountinfo), ["/", "/proc", "/dev", "/etc/hosts", "/data/my volume", "/.diverge/diverge-container-proxy"]);
    }

    #[test]
    fn what_is_never_persisted() {
        let mounts = kept(&["/", "/proc", "/dev", "/etc/hosts", "/data/volume"]);
        // What an agent works in is persisted.
        for path in ["/root", "/work/my-tool", "/home/agent/.cargo", "/.divergent", "/etcetera", "/data/other"] {
            assert_eq!(refused(path, &mounts), None, "{path}");
        }
        // The root, the harness's folder, and what is mounted.
        for path in ["/", "/.diverge", "/.diverge/sandbox/buildah", "/proc", "/proc/self", "/dev/shm", "/etc", "/etc/hosts", "/data", "/data/volume", "/data/volume/inner"] {
            assert!(refused(path, &mounts).is_some(), "{path}");
        }
    }

    #[test]
    fn the_parameters_are_read() {
        let persist: Persist = serde_json::from_value(json!({ "path": "/work" })).expect("the path alone");
        assert!(!persist.overwrite);
        assert!(serde_json::from_value::<Persist>(json!({ "path": "/work", "overwrite": true })).expect("with overwrite").overwrite);
        assert!(serde_json::from_value::<Persist>(json!({})).is_err());
        assert!(serde_json::from_value::<Persist>(json!({ "path": "/work", "force": true })).is_err());
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<Delete>(json!({})).is_err());
    }
}

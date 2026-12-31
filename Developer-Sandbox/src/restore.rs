//! Every persisted path, put back at the container's start, before
//! any tool is served.
//!
//! The container is new from its image at every start, so what was
//! persisted is not on its disk until it is put there. That begins the
//! moment the sandbox is registered, and every tool call waits for it:
//! see [`ready`].
//!
//! The rules:
//!
//! 1. **It begins when the registration is answered**, and not before:
//!    the database cannot be reached until then.
//! 2. **Every tool call waits for it.** A tool never runs on a disk
//!    that is half put back.
//! 3. **Each path is put back once in a container's life.** One that
//!    is on the disk as it was kept is not unpacked again.
//! 4. **A path that cannot be put back does not lock the sandbox.**
//!    It is tried again at each call, and until it is there, every
//!    tool but the two that list and delete persisted paths says why.
//!    Deleting what is kept of it ends that.
//! 5. **A database that cannot be reached stops every tool**, with
//!    why: what is persisted is not known, so nothing can be said to
//!    be put back.
//! 6. **One attempt at a time, to its end.** An attempt is a task of
//!    its own, so a call that goes away leaves no directory half
//!    unpacked, and two calls never unpack one path at once.
//!
//! What this cannot hold back is what does not come through the
//! sandbox's own tools: a command run in the container from outside,
//! or a file read there, the moment the container is up. Such a caller
//! may find a persisted path not yet there.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::sync::{Mutex, mpsc};

use crate::persist::{self, Kept};
use crate::archive;

/// How long after the registration is answered the first attempt is
/// made: the proxy opens the database to the program once it has the
/// answer, which is a moment after the program has given it.
const SETTLE: Duration = Duration::from_millis(200);

/// What is known of the persisted paths at this start.
struct Known {
    /// The paths that are on the disk as they are kept: put back at this
    /// start, or persisted since.
    there: BTreeSet<String>,
    /// The paths that could not be put back, each with why.
    failed: BTreeMap<String, String>,
}

/// See [`Known`]. Held for no longer than it takes to look.
static KNOWN: Mutex<Known> = Mutex::const_new(Known { there: BTreeSet::new(), failed: BTreeMap::new() });

/// Whether everything persisted is on the disk: nothing is left to
/// try, and a call need not ask.
static SETTLED: AtomicBool = AtomicBool::new(false);

/// One attempt at a time: rule 6.
static ATTEMPT: Mutex<()> = Mutex::const_new(());

/// `path` was persisted a moment ago: what is on the disk is what is
/// kept.
pub async fn kept(path: &str) {
    let mut known = KNOWN.lock().await;
    known.there.insert(path.to_string());
    known.failed.remove(path);
}

/// What was kept of `path` was deleted: there is nothing of it to put
/// back.
pub async fn forgotten(path: &str) {
    let mut known = KNOWN.lock().await;
    known.there.remove(path);
    known.failed.remove(path);
}

/// Why `path` could not be put back at this start, or `None` where it
/// is on the disk as it was kept, or has not been tried.
pub async fn failed(path: &str) -> Option<String> {
    KNOWN.lock().await.failed.get(path).cloned()
}

/// Begin putting back what is persisted: rule 1. Called when the
/// registration is answered. Whatever becomes of it, the first tool
/// call asks again.
pub fn begin() {
    tokio::spawn(async {
        tokio::time::sleep(SETTLE).await;
        let _ = ready(false).await;
    });
}

/// Wait until what is persisted has been put back: rule 2. `strict`
/// is whether a path that could not be is this call's failure, which
/// it is for every tool but the two that list and delete persisted
/// paths: rule 4.
pub async fn ready(strict: bool) -> Result<(), String> {
    if !SETTLED.load(Ordering::Acquire) {
        // Rule 6: a task of its own, which ends when the attempt has.
        tokio::spawn(attempt()).await.map_err(|error| format!("what is persisted could not be put back: {error}"))??;
    }
    if strict && let Some((path, why)) = KNOWN.lock().await.failed.first_key_value() {
        return Err(format!("the persisted path {path} could not be put back, so the sandbox's disk is not as it was kept: {why}. It is tried again at each call. `delete_persisted_path` deletes what is kept of it."));
    }
    Ok(())
}

/// One attempt: every persisted path that is not there yet, put back.
/// Its error is rule 5; a path's own failure is kept beside the path.
async fn attempt() -> Result<(), String> {
    let _attempt = ATTEMPT.lock().await;
    if SETTLED.load(Ordering::Acquire) {
        return Ok(());
    }
    // Rule 5.
    let persisted = persist::kept().await?;
    let mounts = persist::mounted();
    for kept in &persisted {
        // Rule 3.
        if KNOWN.lock().await.there.contains(&kept.path) {
            continue;
        }
        match one(kept, &mounts).await {
            Ok(()) => self::kept(&kept.path).await,
            Err(why) => {
                KNOWN.lock().await.failed.insert(kept.path.clone(), why);
            }
        }
    }
    // What is no longer persisted has nothing to fail at.
    let mut known = KNOWN.lock().await;
    known.failed.retain(|path, _| persisted.iter().any(|kept| &kept.path == path));
    if known.failed.is_empty() {
        SETTLED.store(true, Ordering::Release);
    }
    Ok(())
}

/// Put one persisted path back: its archive read from the database a
/// piece at a time, and unpacked on a thread of its own as the pieces
/// come.
async fn one(kept: &Kept, mounts: &[String]) -> Result<(), String> {
    // A path that was persisted, and where something is mounted now,
    // is not written over.
    if let Some(why) = persist::refused(&kept.path, mounts) {
        return Err(why);
    }
    let expected = u64::try_from(kept.stored_bytes).unwrap_or(0);
    let (pieces, mut asked) = mpsc::channel::<Vec<u8>>(1);
    let path = kept.path.clone();
    let unpacking = tokio::task::spawn_blocking(move || archive::unpack(|| Ok(asked.blocking_recv()), expected, Path::new(&path)));
    let mut read = Ok(());
    for part in 0..kept.chunks {
        match persist::piece(&kept.path, part).await {
            Ok(Some(piece)) => {
                // Nobody takes it: the unpacking has failed, and says why.
                if pieces.send(piece).await.is_err() {
                    break;
                }
            }
            Ok(None) => {
                read = Err(format!("piece {part} of its {} is not in the database", kept.chunks));
                break;
            }
            Err(why) => {
                read = Err(why);
                break;
            }
        }
    }
    // The end of the pieces. One that was missing ends them early,
    // which the unpacking finds, and leaves the path as it was.
    drop(pieces);
    let unpacked = unpacking.await.map_err(|error| format!("it could not be unpacked: {error}"));
    read?;
    unpacked?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_path_is_there_once_persisted_and_not_once_deleted() {
        // Names of this test's own: the state is the program's.
        let (one, other) = ("/restore-test/one", "/restore-test/other");
        KNOWN.lock().await.failed.insert(one.to_string(), "it was not there".to_string());
        assert_eq!(failed(one).await.as_deref(), Some("it was not there"));
        // Persisting it again is what is on the disk: no failure is left.
        kept(one).await;
        assert_eq!(failed(one).await, None);
        assert!(KNOWN.lock().await.there.contains(one));
        // Deleting it forgets it either way.
        KNOWN.lock().await.failed.insert(other.to_string(), "a reason".to_string());
        forgotten(other).await;
        forgotten(one).await;
        assert_eq!(failed(other).await, None);
        assert!(!KNOWN.lock().await.there.contains(one));
    }
}

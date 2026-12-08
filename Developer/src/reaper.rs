//! The sandboxes owed a deletion, deleted as soon as the daemon lets
//! them be.
//!
//! The daemon deletes no tool that is attached anywhere, and detaches
//! none itself. This tool detaches a sandbox from the agent it
//! attached it to. Another attachment, made by somebody else, is not
//! this tool's to undo: it is waited for.
//!
//! The rules:
//!
//! 1. **What is owed is kept in the database**, not here: a sandbox
//!    marked `deleting`, and one left `deploying` by a container that
//!    stopped part way. So nothing is forgotten when the container
//!    stops.
//! 2. **One task tries them all**, every [`INTERVAL`] seconds, and at
//!    once when the daemon says one of this tool's sandboxes changed,
//!    as when its last other attachment is undone.
//! 3. **The task lives only while something is owed.** It is begun by
//!    [`wake`], and ends when nothing is left.
//! 4. **While it lives, it holds a list open on the daemon**, which is
//!    how it hears of a change, and what keeps this tool's container
//!    from being stopped as idle with a deletion still owed.
//! 5. **A container that is stopped anyway**, as when the daemon
//!    restarts, tries again when it next starts, which is when this
//!    tool is next used: nothing wakes a tool that nobody uses.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use diverge_sdk::daemon::endpoints::standalone_tools::list::client::execute::execute;
use diverge_sdk::daemon::endpoints::standalone_tools::list::client::request::{Filter, Frame as Request};
use diverge_sdk::daemon::endpoints::standalone_tools::list::server::response::Frame as Listed;
use futures_util::StreamExt as _;

use crate::sandbox::{self, Deleted};
use crate::sandboxes::{Sandbox, Which};
use crate::state::Shared;
use crate::register;

/// How often what is owed is tried again, in seconds.
pub const INTERVAL: u64 = 60;

/// Whether the task is running: rule 3.
static RUNNING: AtomicBool = AtomicBool::new(false);

/// What one try at deleting a sandbox came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// Whether it is detached from the agent that deployed it.
    pub detached: bool,
    /// Whether it is gone from the daemon.
    pub deleted: bool,
    /// Why it is not, where it is not.
    pub waiting_on: Option<String>,
}

/// Try to delete `sandbox`: detach it from its agent, where that is
/// not done, and delete it. What it comes to is kept beside the
/// sandbox, and one that is gone is forgotten.
///
/// A sandbox the daemon never made that far was never attached, and
/// is named by its name on the daemon.
pub async fn attempt(state: &Shared, namespace: &str, sandbox: &Sandbox) -> Attempt {
    let owner = &sandbox.owner;
    let which = Which { namespace, owner, name: &sandbox.name };
    let waiting = |detached: bool, why: String| async move {
        let _ = state.store.waiting(&state.client, which, &why).await;
        Attempt { detached, deleted: false, waiting_on: Some(why) }
    };
    let mut detached = sandbox.detached || sandbox.placed().is_none();
    if !detached {
        if let Err(why) = sandbox::detach(state, sandbox::named(&sandbox.tool_name, sandbox.placed()), &owner.template, owner.index).await {
            return waiting(false, why).await;
        }
        let _ = state.store.detached(&state.client, which).await;
        detached = true;
    }
    match sandbox::delete(state, sandbox::named(&sandbox.tool_name, sandbox.placed())).await {
        Ok(Deleted::Gone) => {
            if let Err(why) = state.store.forget(&state.client, which).await {
                return Attempt { detached, deleted: true, waiting_on: Some(format!("it is deleted, and could not be taken off the list: {why}")) };
            }
            // Its template, where that was the last tool made from it.
            if let Some(template) = &sandbox.template {
                sandbox::delete_template(state, template).await;
            }
            Attempt { detached, deleted: true, waiting_on: None }
        }
        Ok(Deleted::Attached) => waiting(detached, "it is still attached to another agent or agent template, which this tool did not attach and does not detach".to_string()).await,
        Err(why) => waiting(detached, why).await,
    }
}

/// Begin the task, where it is not running: rule 3. Called when a
/// sandbox becomes owed a deletion, and when the tool starts.
pub fn wake(state: &Shared) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    let state = state.clone();
    tokio::spawn(async move {
        loop {
            run(&state).await;
            RUNNING.store(false, Ordering::Release);
            // One that became owed as the task ended is not left: the
            // task begins again, unless another already has.
            let owed = match register::namespace() {
                Ok(namespace) => state.store.owed(&state.client, namespace).await.is_ok_and(|owed| !owed.is_empty()),
                Err(_) => false,
            };
            if !owed || RUNNING.swap(true, Ordering::AcqRel) {
                return;
            }
        }
    });
}

/// The task: rules 2 and 4. It ends when nothing is owed, or the
/// database cannot say what is.
async fn run(state: &Shared) {
    let Ok(namespace) = register::namespace() else {
        return;
    };
    // Rule 4. Where the list cannot be opened, the interval alone is
    // what tries again.
    let request = &Request { filter: Filter { all_tags: vec![sandbox::TAG.to_string()], ..Filter::default() }, count: None, relay: None };
    let mut held = state.daemon.open(&state.client, "this tool's sandboxes", |handle| async move { execute(&handle, request).await }).await.ok();
    loop {
        let Ok(owed) = state.store.owed(&state.client, namespace).await else {
            break;
        };
        if owed.is_empty() {
            break;
        }
        let mut left = false;
        for sandbox in &owed {
            left |= !attempt(state, namespace, sandbox).await.deleted;
        }
        if !left {
            continue;
        }
        // Rule 2: the interval, or a change, whichever is first.
        let interval = tokio::time::sleep(Duration::from_secs(INTERVAL));
        tokio::pin!(interval);
        loop {
            let Some((changes, _)) = held.as_mut() else {
                interval.as_mut().await;
                break;
            };
            tokio::select! {
                () = &mut interval => break,
                change = changes.next() => match change {
                    // A sandbox changed, or went: try at once.
                    Some(Ok(Listed::Changed(_) | Listed::Removed(_))) => break,
                    // What the list opens with, which is no change.
                    Some(Ok(Listed::Added(_) | Listed::Listed)) => {}
                    // The list is over: the interval is what is left.
                    Some(Ok(Listed::Forbidden | Listed::Error(_))) | Some(Err(_)) | None => held = None,
                },
            }
        }
    }
    if let Some((_, cancel)) = held {
        let _ = cancel.cancel().await;
    }
}

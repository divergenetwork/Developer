//! `deploy_sandbox`, `list_sandboxes` and `delete_sandbox`: a sandbox
//! of the calling agent's own.
//!
//! The rules:
//!
//! 1. **Only an agent calls these.** A sandbox is attached to the
//!    agent that deploys it, and there is no agent where a person or a
//!    tool calls.
//! 2. **An agent has only its own.** It lists the sandboxes it
//!    deployed, and deletes those, and no other agent's are named to
//!    it or reached by it: see [`sandboxes`](crate::sandboxes).
//! 3. **Deploying attaches, and deleting detaches.** A sandbox
//!    deployed is the agent's to use at once. One deleted is detached
//!    from it at once, and then deleted from the daemon.
//! 4. **A delete the daemon refuses is not given up.** The daemon
//!    deletes no tool that is attached anywhere, and a sandbox may
//!    have been attached to another agent by somebody else. It stays
//!    listed, as `deleting`, and is tried again until it goes: see
//!    [`reaper`](crate::reaper).

use std::hash::{BuildHasher as _, Hasher as _};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::page::{self, Asked};
use crate::sandboxes::{DELETING, Owner, Sandbox, Which};
use crate::state::Shared;
use crate::{reaper, register, sandbox};

/// How long a sandbox's name is at most, in characters.
const LONGEST: usize = 64;

/// `deploy_sandbox`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Deploy {
    /// The name the sandbox is the agent's by: 1 to 64 letters,
    /// digits, `-`, `_` and `.`. It names the sandbox to
    /// `delete_sandbox`, and is the agent's own: no other agent's
    /// sandbox is in its way.
    pub name: String,
    /// Memory beyond the sandbox's own 128 MiB, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_memory: Option<u64>,
    /// Disk beyond the sandbox's own 1 GiB, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_disk: Option<u64>,
}

/// `list_sandboxes`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the sandboxes after this one, by `name`. The last
    /// `name` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the sandboxes before this one, by `name`. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// `delete_sandbox`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// The sandbox's name, as `list_sandboxes` gives it.
    pub name: String,
}

/// What is wrong with a sandbox's name, or `None` where nothing is.
fn refused(name: &str) -> Option<String> {
    let written = !name.is_empty() && name.chars().count() <= LONGEST && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    (!written).then(|| format!("`name` is 1 to {LONGEST} letters, digits, `-`, `_` and `.`, and {name:?} is not"))
}

/// The name a sandbox has on the daemon, where no two tools have one
/// name: the agent's name for it, and eight characters no other has.
fn tool_name(name: &str) -> String {
    let chance = std::collections::hash_map::RandomState::new().build_hasher().finish();
    format!("sandbox-{name}-{:08x}", chance as u32)
}

/// A sandbox, as `list_sandboxes` states it.
fn stated(sandbox: &Sandbox) -> Value {
    let mut stated = json!({
        "name": sandbox.name,
        "template": sandbox.template,
        "index": sandbox.index,
        "memory": sandbox::MEMORY.saturating_add(sandbox.extra_memory),
        "disk": sandbox::DISK.saturating_add(sandbox.extra_disk),
        "created": sandbox.created,
        "status": sandbox.status,
    });
    if sandbox.status == DELETING
        && let Some(why) = &sandbox.waiting_on
    {
        stated["waiting_on"] = json!(why);
    }
    stated
}

/// `deploy_sandbox`: a sandbox, made and attached to the agent that
/// asked.
///
/// The rules:
///
/// 1. It is kept before the daemon is asked for anything, so that a
///    deployment that fails, or dies with the container, is cleaned
///    up: see [`sandboxes`](crate::sandboxes).
/// 2. The template is the sandbox's image, with the memory and the
///    disk asked for beyond its own, and this tool as the one it has
///    its GitHub accounts from. One the same is used again.
/// 3. The sandbox is made from it, and attached to the agent.
/// 4. A failure at any step is this tool's error, and what was made
///    is deleted, now or as soon as it can be.
/// 5. The answer is `name`, `template` and `index`, which name the
///    sandbox on the daemon, and `memory` and `disk`, what it has in
///    all, in bytes.
pub async fn deploy(state: &Shared, owner: Owner, parameters: Deploy) -> Result<Value, String> {
    if let Some(why) = refused(&parameters.name) {
        return Err(why);
    }
    if !sandbox::released() {
        return Err("this Developer tool was built before the sandbox's image was released, and has no image to deploy: a later release of it does".to_string());
    }
    let (extra_memory, extra_disk) = (parameters.extra_memory.unwrap_or(0), parameters.extra_disk.unwrap_or(0));
    let (namespace, name) = (register::namespace()?, parameters.name.as_str());
    let (developer, number) = register::own()?;
    let which = Which { namespace, owner: &owner, name };
    // Rule 1.
    let tool_name = tool_name(name);
    if !state.store.begin(&state.client, which, &tool_name, extra_memory, extra_disk).await? {
        return Err(format!("this agent has a sandbox named {name} already: `list_sandboxes` lists them. A name is free once its sandbox is deleted from the daemon, and not while it is `deleting`"));
    }
    let deployed = async {
        // Rule 2.
        let template = sandbox::make_template(state, sandbox::template(extra_memory, extra_disk, developer, number)).await?;
        state.store.place(&state.client, which, &template, None).await?;
        // Rule 3.
        let index = sandbox::make(state, &template, &tool_name).await?;
        state.store.place(&state.client, which, &template, Some(index)).await?;
        sandbox::attach(state, sandbox::named(&tool_name, Some((&template, index))), &owner.template, owner.index).await?;
        state.store.attached(&state.client, which).await?;
        Ok::<_, String>((template, index))
    }
    .await;
    match deployed {
        // Rule 5.
        Ok((template, index)) => Ok(json!({ "name": name, "template": template, "index": index, "memory": sandbox::MEMORY.saturating_add(extra_memory), "disk": sandbox::DISK.saturating_add(extra_disk) })),
        // Rule 4.
        Err(why) => {
            let _ = state.store.deleting(&state.client, which).await;
            reaper::wake(state);
            Err(format!("the sandbox {name} was not deployed: {why}. What was made of it is being deleted"))
        }
    }
}

/// `list_sandboxes`: the sandboxes the calling agent deployed, as
/// `sandboxes`, sorted by `name`, with `more_before` and `more_after`.
/// Each has `name`; `template` and `index`, which name it on the
/// daemon; `memory` and `disk`, in bytes; `created`; and `status`,
/// `attached` or `deleting`, with `waiting_on`, why it is not deleted
/// yet.
pub async fn list(state: &Shared, owner: Owner, parameters: List) -> Result<Value, String> {
    let sandboxes = state.store.of(&state.client, register::namespace()?, &owner).await?;
    let asked = Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(sandboxes, asked, |sorted, cursor| page::by_key(sorted, cursor, |sandbox| &sandbox.name))?;
    Ok(page::answered("sandboxes", page.iter().map(stated).collect(), more_before, more_after))
}

/// What `delete_sandbox` answers of an attempt.
fn answered(attempt: &reaper::Attempt) -> Value {
    let mut answered = json!({ "detached": attempt.detached, "deleted": attempt.deleted });
    if let Some(why) = &attempt.waiting_on {
        answered["retrying"] = json!(format!("{why}. It is tried again every {} seconds until it is deleted, and is listed as `deleting` until then", reaper::INTERVAL));
    }
    answered
}

/// `delete_sandbox`: the sandbox `name` of the calling agent, detached
/// from it and deleted from the daemon.
///
/// The rules:
///
/// 1. It is marked to be deleted before the daemon is asked for
///    anything, so that nothing forgets it.
/// 2. It is detached from the agent at once, and then deleted. The
///    answer is `detached` and `deleted`.
/// 3. Where it is not deleted, the answer has `retrying`, why not: it
///    is tried again until it goes. That is no failure of this tool.
pub async fn delete(state: &Shared, owner: Owner, parameters: Delete) -> Result<Value, String> {
    let (namespace, name) = (register::namespace()?, parameters.name.trim());
    let which = Which { namespace, owner: &owner, name };
    let kept = state.store.one(&state.client, which).await?.ok_or_else(|| format!("this agent has no sandbox named {name}: `list_sandboxes` lists the ones it has"))?;
    // Rule 1.
    state.store.deleting(&state.client, which).await?;
    // Rule 2.
    let attempt = reaper::attempt(state, namespace, &kept).await;
    // Rule 3.
    if !attempt.deleted {
        reaper::wake(state);
    }
    Ok(answered(&attempt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_read() {
        let deploy: Deploy = serde_json::from_value(json!({ "name": "main" })).expect("the name alone");
        assert_eq!((deploy.extra_memory, deploy.extra_disk), (None, None));
        assert!(serde_json::from_value::<Deploy>(json!({ "name": "main", "extra_memory": 1073741824u64, "extra_disk": 0 })).is_ok());
        assert!(serde_json::from_value::<Deploy>(json!({})).is_err());
        // A sandbox takes no volume, and nothing else.
        assert!(serde_json::from_value::<Deploy>(json!({ "name": "main", "volume_mounts": [] })).is_err());
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<Delete>(json!({})).is_err());
    }

    #[test]
    fn a_sandbox_is_named_plainly_and_uniquely_on_the_daemon() {
        for name in ["main", "my-tool_2.dev", &"n".repeat(64)] {
            assert_eq!(refused(name), None, "{name}");
        }
        for name in ["", "my tool", "a/b", &"n".repeat(65)] {
            assert!(refused(name).is_some(), "{name}");
        }
        let (one, other) = (tool_name("main"), tool_name("main"));
        assert!(one.starts_with("sandbox-main-") && one.len() == "sandbox-main-".len() + 8, "{one}");
        assert_ne!(one, other);
    }

    #[test]
    fn a_sandbox_is_stated_with_what_it_has_in_all() {
        let mut kept = Sandbox { owner: Owner { template: "a".to_string(), index: 0 }, name: "main".to_string(), tool_name: "sandbox-main-0".to_string(), template: Some("t".to_string()), index: Some(2), extra_memory: 1024, extra_disk: 0, status: "attached".to_string(), detached: false, waiting_on: Some("left over".to_string()), created: 7 };
        assert_eq!(stated(&kept), json!({ "name": "main", "template": "t", "index": 2, "memory": sandbox::MEMORY + 1024, "disk": sandbox::DISK, "created": 7, "status": "attached" }));
        // Why it waits is said only while it is being deleted.
        kept.status = DELETING.to_string();
        assert_eq!(stated(&kept)["waiting_on"], "left over");
    }

    #[test]
    fn a_delete_says_what_was_done_and_what_is_tried_again() {
        assert_eq!(answered(&reaper::Attempt { detached: true, deleted: true, waiting_on: None }), json!({ "detached": true, "deleted": true }));
        let waiting = answered(&reaper::Attempt { detached: true, deleted: false, waiting_on: Some("it is attached elsewhere".to_string()) });
        assert_eq!((waiting["detached"].clone(), waiting["deleted"].clone()), (json!(true), json!(false)));
        assert!(waiting["retrying"].as_str().is_some_and(|why| why.starts_with("it is attached elsewhere. It is tried again every 60 seconds")), "{waiting}");
    }
}

//! `deploy_sandbox`, `list_sandboxes` and `delete_sandbox`: a sandbox
//! of the calling agent's own.
//!
//! The rules:
//!
//! 1. **Only an agent calls these.** A sandbox is the agent's that
//!    deploys it, and there is no agent where a person or a tool
//!    calls.
//! 2. **An agent has only its own.** It lists the sandboxes it
//!    deployed, and deletes those, and no other agent's are named to
//!    it or reached by it: see [`sandboxes`](crate::sandboxes).
//! 3. **Deploying gives, and deleting takes.** A sandbox deployed is
//!    the agent's to use at once, its tools named
//!    `sandbox-<name>_<tool>`. One deleted is taken from the agent and
//!    deleted, with everything in it.
//! 4. **A delete that has to wait is not given up.** The civilization
//!    detaches no tool from an agent in the middle of a call into it,
//!    and deletes none that another agent has. The sandbox stays
//!    listed, as `deleting`, and is tried again until it goes: see
//!    [`reaper`](crate::reaper). One that is refused is asked for again
//!    only by its agent.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::page::{self, Asked};
use crate::sandboxes::{DELETING, Owner, Sandbox, Which};
use crate::state::Shared;
use crate::why::For;
use crate::{reaper, register, sandbox};

/// How long a sandbox's name is at most, in characters: what the
/// sandbox's own image takes.
const LONGEST: usize = 24;

/// `deploy_sandbox`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Deploy {
    /// The name the sandbox is the agent's by: 1 to 24 lowercase
    /// letters and digits, with single dashes between them, as `main`
    /// or `api-v2`. The agent has the sandbox's tools as
    /// `sandbox-<name>_<tool>`. It names the sandbox to
    /// `delete_sandbox`. No two sandboxes of one agent have one name;
    /// another agent's sandbox is not in its way.
    #[schemars(length(min = 1, max = 24), pattern(r"^[a-z0-9]+(-[a-z0-9]+)*$"))]
    pub name: String,
    /// Memory beyond the sandbox's own 128 MiB, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_memory: Option<u64>,
    /// Disk beyond the sandbox's own 1 GiB, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_disk: Option<u64>,
    /// Why, for whoever authorizes it.
    pub justification: String,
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
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// What is wrong with a sandbox's name, or `None` where nothing is.
/// It is the rule the sandbox's own image holds its `name` to: what an
/// agent sees a tool's server as is its name, lowercased, with every
/// other character made a dash, so a name that is so already is seen
/// exactly as it was given.
fn refused(name: &str) -> Option<String> {
    let written = !name.is_empty() && name.len() <= LONGEST && name.split('-').all(|run| !run.is_empty() && run.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
    (!written).then(|| format!("`name` is 1 to {LONGEST} lowercase letters and digits, with single dashes between them, as `main` or `api-v2`, and {name:?} is not"))
}

/// A sandbox, as `list_sandboxes` states it.
fn stated(sandbox: &Sandbox) -> Value {
    let mut stated = json!({
        "name": sandbox.name,
        "prefix": sandbox::prefix(&sandbox.name),
        "template": sandbox.template,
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

/// `deploy_sandbox`: a sandbox, made and given to the agent that
/// asked.
///
/// The rules:
///
/// 1. It is kept before the civilization is asked for anything, so that a
///    deployment that fails, or dies with the container, is cleaned
///    up: see [`sandboxes`](crate::sandboxes).
/// 2. The template is the sandbox's image, with its name, the memory
///    and the disk asked for beyond its own, and this tool as the one
///    it has its GitHub accounts from.
/// 3. The agent is given it, and has its tools at once.
/// 4. A failure at any step is this tool's error, and what was made
///    is deleted, now or as soon as it can be.
/// 5. The answer is `name`; `prefix`, what the agent has its tools
///    under; `template`, which with the agent names the sandbox on the
///    civilization; and `memory` and `disk`, what it has in all, in bytes.
/// 6. A name the agent has a sandbox of already is refused, and
///    nothing is made: see [`sandboxes`](crate::sandboxes).
pub async fn deploy(state: &Shared, owner: Owner, parameters: Deploy) -> Result<Value, String> {
    if let Some(why) = refused(&parameters.name) {
        return Err(why);
    }
    if !sandbox::released() {
        return Err("this Developer tool was built before the sandbox's image was released, and has no image to deploy: a later release of it does".to_string());
    }
    let (extra_memory, extra_disk) = (parameters.extra_memory.unwrap_or(0), parameters.extra_disk.unwrap_or(0));
    let why = For::asked(&owner, &parameters.justification)?;
    let (own, name) = (register::registered()?, parameters.name.as_str());
    let which = Which { namespace: register::namespace()?, owner: &owner, name };
    // No two sandboxes of one agent have one name. The civilization says
    // what the agent has, whichever Developer tool deployed it; this
    // tool's own rows say what is being deployed or deleted now.
    if sandbox::names(state, why, &owner).await.map_err(|why| format!("the sandboxes this agent has could not be read, so none was deployed: {why}"))?.iter().any(|taken| taken == name) && state.store.one(&state.client, which).await?.is_none() {
        return Err(format!("this agent has a sandbox named {name} already, which this Developer tool did not deploy, and no two of an agent's sandboxes have one name: choose another name, or have that one taken from this agent"));
    }
    // Rule 1.
    if !state.store.begin(&state.client, which, extra_memory, extra_disk, &parameters.justification).await? {
        return Err(format!("this agent has a sandbox named {name} already, and no two of an agent's sandboxes have one name: `list_sandboxes` lists the ones this tool deployed, and a Developer tool of another namespace may have deployed that one. A name is free once its sandbox is deleted, and not while it is `deleting`"));
    }
    let deployed = async {
        // Rule 2.
        let template = sandbox::make_template(state, why, name, &sandbox::template(name, extra_memory, extra_disk, own)).await?;
        // Kept before it is given: a sandbox asks this tool for its
        // accounts as it starts, and is answered by this record of it.
        state.store.place(&state.client, which, &template).await?;
        // Rule 3.
        sandbox::give(state, why, name, &template, &owner).await?;
        state.store.attached(&state.client, which).await?;
        Ok::<_, String>(template)
    }
    .await;
    match deployed {
        // Rule 5.
        Ok(template) => Ok(json!({ "name": name, "prefix": sandbox::prefix(name), "template": template, "memory": sandbox::MEMORY.saturating_add(extra_memory), "disk": sandbox::DISK.saturating_add(extra_disk) })),
        // Rule 4.
        Err(why) => {
            let _ = state.store.deleting(&state.client, which, "its deployment failed").await;
            reaper::wake(state);
            Err(format!("the sandbox {name} was not deployed: {why}. What was made of it is being deleted"))
        }
    }
}

/// `list_sandboxes`: the sandboxes the calling agent deployed, as
/// `sandboxes`, sorted by `name`, with `more_before` and `more_after`.
/// Each has `name`; `prefix`, what its tools are named under;
/// `template`, which with the agent names it on the civilization; `memory`
/// and `disk`, in bytes; `created`; and `status`, `attached` or
/// `deleting`, with `waiting_on`, why it is not deleted yet.
pub async fn list(state: &Shared, owner: Owner, parameters: List) -> Result<Value, String> {
    let sandboxes = state.store.of(&state.client, register::namespace()?, &owner).await?;
    let asked = Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(sandboxes, asked, |sorted, cursor| page::by_key(sorted, cursor, |sandbox| &sandbox.name))?;
    Ok(page::answered("sandboxes", page.iter().map(stated).collect(), more_before, more_after))
}

/// What `delete_sandbox` answers of an attempt.
fn answered(attempt: &reaper::Attempt) -> Value {
    let mut answered = json!({ "deleted": attempt.deleted });
    if let Some(why) = &attempt.waiting_on {
        answered[if attempt.refused { "refused" } else { "retrying" }] = json!(match attempt.refused {
            true => format!("{why}. It is not asked for again until `delete_sandbox` is called again"),
            false => format!("{why}. It is tried again every {} seconds until it is deleted, and is listed as `deleting` until then", reaper::INTERVAL),
        });
    }
    answered
}

/// `delete_sandbox`: the sandbox `name` of the calling agent, taken
/// from it and deleted.
///
/// The rules:
///
/// 1. It is marked to be deleted before the civilization is asked for
///    anything, so that nothing forgets it.
/// 2. It is deleted at once. The answer is `deleted`.
/// 3. Where it has to wait, the answer has `retrying`, why: it is tried
///    again until it goes. That is no failure of this tool.
/// 4. Where it was refused, the answer has `refused`, why: it is asked
///    for again only when this is called again.
pub async fn delete(state: &Shared, owner: Owner, parameters: Delete) -> Result<Value, String> {
    let (namespace, name) = (register::namespace()?, parameters.name.trim());
    For::asked(&owner, &parameters.justification)?;
    let which = Which { namespace, owner: &owner, name };
    let mut kept = state.store.one(&state.client, which).await?.ok_or_else(|| format!("this agent has no sandbox named {name}: `list_sandboxes` lists the ones it has"))?;
    // Rule 1.
    state.store.deleting(&state.client, which, &parameters.justification).await?;
    kept.reason = parameters.justification.clone();
    // Rule 2.
    let attempt = reaper::attempt(state, namespace, &kept).await;
    // Rule 3.
    if !attempt.deleted && !attempt.refused {
        reaper::wake(state);
    }
    Ok(answered(&attempt))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_read() {
        let deploy: Deploy = serde_json::from_value(json!({ "name": "main", "justification": "why" })).expect("the name alone");
        assert_eq!((deploy.extra_memory, deploy.extra_disk), (None, None));
        assert!(serde_json::from_value::<Deploy>(json!({ "name": "main", "extra_memory": 1073741824u64, "extra_disk": 0, "justification": "why" })).is_ok());
        assert!(serde_json::from_value::<Deploy>(json!({ "name": "main" })).is_err());
        // A sandbox takes no volume, and nothing else.
        assert!(serde_json::from_value::<Deploy>(json!({ "name": "main", "volume_mounts": [], "justification": "why" })).is_err());
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<Delete>(json!({})).is_err());
    }

    #[test]
    fn a_sandbox_is_named_as_its_image_takes_a_name() {
        for name in ["main", "api-v2", "build1", "a", &"n".repeat(24)] {
            assert_eq!(refused(name), None, "{name}");
        }
        for name in ["", "Main", "my_box", "a.b", "-x", "x-", "a--b", "my tool", "a/b", &"n".repeat(25)] {
            assert!(refused(name).is_some(), "{name}");
        }
        // The sandbox is a crate of this workspace: its own source says the rule.
        let sandbox = include_str!("../../Developer-Sandbox/src/main.rs");
        assert!(sandbox.contains(&format!("const LONGEST: usize = {LONGEST};")), "the sandbox takes a name of another length");
        assert!(sandbox.contains(r#"pattern(r"^[a-z0-9]+(-[a-z0-9]+)*$")"#));
    }

    #[test]
    fn a_sandbox_is_stated_with_what_it_has_in_all() {
        let mut kept = Sandbox { owner: Owner { template: "a".to_string(), index: 0 }, name: "main".to_string(), template: Some("t".to_string()), extra_memory: 1024, extra_disk: 0, status: "attached".to_string(), waiting_on: Some("left over".to_string()), refused: false, reason: "why".to_string(), created: 7 };
        assert_eq!(stated(&kept), json!({ "name": "main", "prefix": "sandbox-main", "template": "t", "memory": sandbox::MEMORY + 1024, "disk": sandbox::DISK, "created": 7, "status": "attached" }));
        // Why it waits is said only while it is being deleted.
        kept.status = DELETING.to_string();
        assert_eq!(stated(&kept)["waiting_on"], "left over");
    }

    #[test]
    fn a_delete_says_what_was_done_and_what_is_tried_again() {
        assert_eq!(answered(&reaper::Attempt { deleted: true, waiting_on: None, refused: false }), json!({ "deleted": true }));
        let waiting = answered(&reaper::Attempt { deleted: false, waiting_on: Some("its agent is in a call into it".to_string()), refused: false });
        assert_eq!((waiting.get("detached"), waiting["deleted"].clone()), (None, json!(false)));
        assert!(waiting["retrying"].as_str().is_some_and(|why| why.starts_with("its agent is in a call into it. It is tried again every 60 seconds")), "{waiting}");
        // A refusal is respected: it is asked for again only by the agent.
        let refused = answered(&reaper::Attempt { deleted: false, waiting_on: Some("not authorized: keep it".to_string()), refused: true });
        assert_eq!(refused, json!({ "deleted": false, "refused": "not authorized: keep it. It is not asked for again until `delete_sandbox` is called again" }));
    }
}

//! A sandbox, as the civilization has it: the template it is made from, and
//! each thing asked of the civilization about one.
//!
//! A sandbox is a tool of the Developer-Sandbox image, and the calling
//! agent's own. This tool makes its template, gives it to the agent
//! that asked, and takes it away again, all through the civilization, as
//! itself.
//!
//! The rules:
//!
//! 1. **The image is named here, by its digest**: see [`DIGEST`]. A
//!    release of the sandbox this tool is to deploy is a new digest
//!    here, and a release of this tool.
//! 2. **A sandbox is made with its name and with this tool's own
//!    template id**, as its arguments. Its MCP server names itself by
//!    the name, and it has its GitHub accounts from this tool's API.
//! 3. **A sandbox is a template of its own.** The name is part of the
//!    template, so two sandboxes of one agent are two templates, and
//!    the agent has a tool of each.
//! 4. **A sandbox has no volume, no mount and no exposure.**
//! 5. **Every template and every sandbox this tool makes carries
//!    [`TAG`]**, and the civilization lets this tool act on what carries it
//!    and on nothing else. A container has no leave over what it made
//!    by having made it: the tag is the leave.
//! 6. **A sandbox exists while its agent has it.** Nothing deletes
//!    one: taken from its agent, it is gone, and its database with it.

use diverge_sdk::shared::containers::request::{Image, Reference};
use diverge_sdk::civilization::endpoints::tools;
use diverge_sdk::civilization::endpoints::tools::templates::Template;
use serde_json::json;

use crate::state::Shared;
use crate::target;
use crate::tools::{self as having, Refused};

/// The digest that stood where the sandbox's image was not released
/// yet: no image has it. A test fails where it stands again.
const PLACEHOLDER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// The sandbox's image, by its digest: rule 1. Developer-Sandbox, as
/// `registry.diverge.network/diverge/developer-sandbox` has it.
/// Version 1.0.3.
///
/// A new release of the sandbox has a new digest, which goes here,
/// and this tool is released after it.
pub const DIGEST: &str = "sha256:1c3279b8611b36f9070cdf5c67c160ad8ec32daf9bcd2d96ae6c94aea89708fa";

/// The registry the sandbox's image is fetched from.
pub const REGISTRY: &str = "registry.diverge.network";

/// The sandbox's repository there. It is no part of a template's id:
/// a reference says where the bytes are, not what the tool is.
pub const REPOSITORY: &str = "diverge/developer-sandbox";

/// The memory a sandbox has with nothing more asked for, in bytes:
/// what its image's document says. 128 MiB.
pub const MEMORY: u64 = 134_217_728;

/// The disk a sandbox has with nothing more asked for, in bytes: what
/// its image's document says. 1 GiB.
pub const DISK: u64 = 1_073_741_824;

/// The tag on everything this tool makes: rule 5.
pub const TAG: &str = "developer-sandbox";

/// Whether the sandbox's image is released, and so can be deployed.
pub fn released() -> bool {
    DIGEST != PLACEHOLDER
}

/// The template of the sandbox named `name`, with `extra_memory` and
/// `extra_disk` bytes beyond its image's own, made by a Developer tool
/// of the template `developer`: rules 2 to 4.
pub fn template(name: &str, extra_memory: u64, extra_disk: u64, developer: &str) -> Template {
    Template {
        image: Image { digest: DIGEST.to_string(), references: vec![Reference { registry: REGISTRY.to_string(), name: REPOSITORY.to_string() }] },
        extra_memory,
        extra_disk,
        arguments: json!({ "name": name, "developer_template": developer }),
        provider: None,
        fuse_file_mounts: Vec::new(),
        fuse_directory_mounts: Vec::new(),
        agent_fuse_file_mounts: Vec::new(),
        agent_fuse_directory_mounts: Vec::new(),
        expose: Vec::new(),
    }
}

/// The name the sandbox named `name` gives its MCP server, which is
/// what its agent sees its tools under: `sandbox-<name>`.
pub fn prefix(name: &str) -> String {
    format!("sandbox-{name}")
}

/// The tags a record is given: [`TAG`].
fn tags() -> Vec<String> {
    vec![TAG.to_string()]
}

/// Make the template `template`, or find it made already, and tag it.
/// It answers the template's id.
pub async fn make_template(state: &Shared, template: Template) -> Result<String, String> {
    use tools::templates::create::client::execute::execute;
    use tools::templates::create::client::request::Frame as Request;
    use tools::templates::create::server::response::Frame as Answer;
    let request = &Request { template, relay: None };
    let id = match state.civilization.open(&state.client, "the sandbox's template", |handle| async move { execute(&handle, request).await }).await? {
        // One made before, by this tool or by any other, is the same
        // template: its id is its contents.
        Answer::Created(id) | Answer::Exists(id) => id,
        Answer::Forbidden => return Err("the civilization does not let this tool make a tool template".to_string()),
        Answer::Error(error) => return Err(format!("the sandbox's template could not be made: {}", error.0)),
    };
    use tools::templates::tag::client::execute::execute as tag;
    use tools::templates::tag::client::request::Frame as Tag;
    use tools::templates::tag::server::response::Frame as Tagged;
    let request = &Tag { id: id.clone(), tags: tags(), relay: None };
    match state.civilization.open(&state.client, "the sandbox's template", |handle| async move { tag(&handle, request).await }).await? {
        Tagged::Tagged => Ok(id),
        Tagged::NotFound => Err("the sandbox's template was made, and is gone".to_string()),
        Tagged::Forbidden => Err("the civilization does not let this tool tag the template it made".to_string()),
        Tagged::Error(error) => Err(format!("the sandbox's template could not be tagged: {}", error.0)),
    }
}

/// Give the agent numbered `agent_index` of the template
/// `agent_template` the sandbox of the template `template`, and tag
/// it: rules 5 and 6. An agent that is running has the sandbox's tools
/// at once.
pub async fn give(state: &Shared, template: &str, agent_template: &str, agent_index: u64) -> Result<(), String> {
    having::give(state, target::agent(agent_template, agent_index), template).await.map_err(|refused| match refused {
        Refused::Forbidden => "the civilization does not let this tool give the sandbox to the agent that asked: it asks to give and take the tool templates it tagged, to and from the agent that has it".to_string(),
        Refused::NoAgent => "the civilization has no such agent as the one that asked".to_string(),
        other => other.to_string(),
    })?;
    use tools::tag::client::execute::execute;
    use tools::tag::client::request::Frame as Request;
    use tools::tag::server::response::Frame as Answer;
    let request = &Request { tool: target::tool(template, Some(&(agent_template.to_string(), agent_index))), tags: tags(), relay: None };
    match state.civilization.open(&state.client, "the sandbox", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Tagged => Ok(()),
        Answer::NotFound => Err("the sandbox was given to the agent, and is gone".to_string()),
        Answer::Forbidden => Err("the civilization does not let this tool tag the sandbox it made".to_string()),
        Answer::Error(error) => Err(format!("the sandbox could not be tagged: {}", error.0)),
    }
}

/// The name a sandbox was made with, as its template's arguments say
/// it: `None` for arguments that say none.
fn name_of(arguments: Option<&serde_json::Value>) -> Option<String> {
    arguments?.get("name")?.as_str().map(str::to_string)
}

/// The names of the sandboxes that agent has on the civilization now,
/// whichever Developer tool deployed each: every tool it owns that
/// carries [`TAG`], by the `name` its template was made with.
///
/// This tool's own database knows the sandboxes of its own release. A
/// Developer tool of another release keeps another, and its sandboxes
/// stay on the agent when it is replaced: the civilization is who knows
/// every one.
pub async fn names(state: &Shared, agent_template: &str, agent_index: u64) -> Result<Vec<String>, String> {
    use futures_util::StreamExt as _;
    use tools::list::client::execute::execute;
    use tools::list::client::request::{Filter, Frame as Request};
    use tools::list::server::response::Frame as Answer;
    let owner = diverge_sdk::civilization::reference::Owner::Agent(target::agent(agent_template, agent_index));
    let request = &Request { filter: Filter { owners: vec![owner], all_tags: tags(), ..Filter::default() }, arguments: true, count: None, relay: None };
    let (mut answers, cancel) = state.civilization.open(&state.client, "the agent's sandboxes", |handle| async move { execute(&handle, request).await }).await?;
    let mut found: Vec<(String, Option<String>)> = Vec::new();
    let outcome = loop {
        match answers.next().await {
            Some(Ok(Answer::Added(listed) | Answer::Changed(listed))) => {
                found.retain(|(id, _)| *id != listed.id);
                let name = name_of(listed.template.as_ref().and_then(|shown| shown.arguments.as_ref()));
                found.push((listed.id, name));
            }
            Some(Ok(Answer::Removed(listed))) => found.retain(|(id, _)| *id != listed.id),
            Some(Ok(Answer::Listed)) => break Ok(found.into_iter().filter_map(|(_, name)| name).collect()),
            Some(Ok(Answer::Forbidden)) => break Err("the civilization does not let this tool list the agent's sandboxes".to_string()),
            Some(Ok(Answer::Error(error))) => break Err(error.0.to_string()),
            Some(Err(error)) => break Err(error.to_string()),
            None => break Err("the civilization ended the list before it was whole".to_string()),
        }
    };
    let _ = cancel.cancel().await;
    outcome
}

/// What taking a sandbox from its agent came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// The agent has it no more, and so it is gone: taken now, or not
    /// there to take.
    Gone,
    /// The agent is in the middle of a call into it: the civilization takes
    /// no tool from an agent that is, and nothing was done.
    Active,
}

/// Take the sandbox of the template `template` from that agent: rule
/// 6. One the agent has not, and an agent that is gone, are taken.
///
/// The agent is read first: a sandbox whose deployment failed before
/// it was given is not on its agent, and there is nothing to ask the
/// civilization to take.
pub async fn take(state: &Shared, template: &str, agent_template: &str, agent_index: u64) -> Result<Taken, String> {
    match crate::instances::agent::read(state, target::agent(agent_template, agent_index)).await? {
        Some(record) if record.tools.contains_key(template) => {}
        _ => return Ok(Taken::Gone),
    }
    match having::take(state, target::agent(agent_template, agent_index), template).await {
        Ok(()) | Err(Refused::NoAgent) => Ok(Taken::Gone),
        Err(Refused::Active) => Ok(Taken::Active),
        Err(Refused::Forbidden) => Err("the civilization does not let this tool take the sandbox from its agent".to_string()),
        Err(other) => Err(other.to_string()),
    }
}

/// Delete the template `id`, where no agent has a sandbox of it any
/// longer. One that is in use, by another agent's sandbox of the same
/// name and size, is left, and so is one that cannot be deleted: a
/// template nobody uses costs nothing.
pub async fn delete_template(state: &Shared, id: &str) {
    use tools::templates::delete::client::execute::execute;
    use tools::templates::delete::client::request::Frame as Request;
    let request = &Request { id: id.to_string(), relay: None };
    let _ = state.civilization.open(&state.client, "the sandbox's template", |handle| async move { execute(&handle, request).await }).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sandbox_it_deploys_is_a_released_one() {
        assert!(released(), "the sandbox's digest is the placeholder: release Developer-Sandbox, and put its digest here");
        assert!(DIGEST.strip_prefix("sha256:").is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))));
    }

    #[test]
    fn a_sandbox_is_made_with_its_name_and_this_tools_own_template() {
        let made = serde_json::to_value(template("main", 0, 1024, &"ab".repeat(32))).expect("JSON");
        assert_eq!(
            made,
            json!({
                "image": { "digest": DIGEST, "references": [{ "registry": REGISTRY, "name": REPOSITORY }] },
                "extra_memory": 0,
                "extra_disk": 1024,
                "arguments": { "name": "main", "developer_template": "ab".repeat(32) },
            })
        );
        // Two names are two templates: an agent has a tool of each.
        assert_ne!(template("main", 0, 0, "ab"), template("other", 0, 0, "ab"));
        assert_eq!(prefix("main"), "sandbox-main");
    }

    #[test]
    fn a_sandboxs_name_is_read_from_what_it_was_made_with() {
        let made = template("api-v2", 0, 0, "ab");
        assert_eq!(name_of(Some(&made.arguments)), Some("api-v2".to_string()));
        // Arguments that were not answered, and ones that say no name, name nothing.
        assert_eq!(name_of(None), None);
        assert_eq!(name_of(Some(&json!({ "developer_template": "ab" }))), None);
        assert_eq!(name_of(Some(&json!({ "name": 7 }))), None);
    }

    #[test]
    fn the_baseline_and_the_arguments_are_what_the_sandboxs_document_says() {
        // The sandbox is a crate of this workspace: its own document
        // says what a sandbox has with nothing more asked for, and
        // what it is made with.
        let document = include_str!("../../Developer-Sandbox/.diverge/DIVERGE.md").replace("\r\n", "\n");
        assert!(document.contains(&format!("\"memory\": {MEMORY},\n")), "the sandbox's document states another memory");
        assert!(document.contains(&format!("\"disk\": {DISK},\n")), "the sandbox's document states another disk");
        assert_eq!((MEMORY, DISK), (128 * 1024 * 1024, 1024 * 1024 * 1024));
        for member in ["\"name\": {", "\"developer_template\": {"] {
            assert!(document.contains(member), "the sandbox's document has no argument {member}");
        }
        // Its own source says how its server names itself.
        assert!(include_str!("../../Developer-Sandbox/src/main.rs").contains("format!(\"sandbox-{name}\")"));
    }
}

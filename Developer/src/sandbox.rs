//! A sandbox, as the daemon has it: the template it is made from, and
//! each thing asked of the daemon about one.
//!
//! A sandbox is a standalone tool of the Developer-Sandbox image. This
//! tool makes it, attaches it to the agent that asked, and deletes it
//! again, all through the daemon, as itself.
//!
//! The rules:
//!
//! 1. **The image is named here, by its digest**: see [`DIGEST`]. A
//!    release of the sandbox this tool is to deploy is a new digest
//!    here, and a release of this tool.
//! 2. **A sandbox is made with this tool's own template id and
//!    number**, as its arguments: it then has its GitHub accounts
//!    from this tool's API.
//! 3. **A sandbox has no volume, no mount and no exposure.**
//! 4. **Everything this tool makes carries [`TAG`]**, and the daemon
//!    lets this tool act on what carries it and on nothing else. A
//!    container has no leave over what it made by having made it: the
//!    tag is the leave.

use diverge_sdk::daemon::create::Inner;
use diverge_sdk::daemon::endpoints::standalone_tools as tools;
use diverge_sdk::daemon::endpoints::standalone_tools::templates::{Template, ToolType};
use diverge_sdk::daemon::reference;
use diverge_sdk::daemon::endpoints::agents::create::client::request::{Image, Reference};
use serde_json::json;

use crate::state::Shared;

/// The digest that stood where the sandbox's image was not released
/// yet: no image has it. A test fails where it stands again.
const PLACEHOLDER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// The sandbox's image, by its digest: rule 1. Developer-Sandbox
/// 1.0.0, as `registry.diverge.network/diverge/developer-sandbox`
/// has it.
///
/// A new release of the sandbox has a new digest, which goes here,
/// and this tool is released after it.
pub const DIGEST: &str = "sha256:566eabfd47032229c7f56fdddf2143441c8d0c4c9af2e0d8f462f0d258d7690f";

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

/// The tag on everything this tool makes: rule 4.
pub const TAG: &str = "developer-sandbox";

/// Whether the sandbox's image is released, and so can be deployed.
pub fn released() -> bool {
    DIGEST != PLACEHOLDER
}

/// The template of a sandbox with `extra_memory` and `extra_disk`
/// bytes beyond its image's own, made by the Developer tool numbered
/// `index` of the template `developer`: rules 2 and 3.
pub fn template(extra_memory: u64, extra_disk: u64, developer: &str, index: u64) -> Template {
    Template {
        r#type: ToolType::default(),
        image: Image { digest: DIGEST.to_string(), references: vec![Reference { registry: REGISTRY.to_string(), name: REPOSITORY.to_string() }] },
        extra_memory,
        extra_disk,
        arguments: json!({ "developer_template": developer, "developer_index": index }),
        provider: None,
        fuse_file_mounts: Vec::new(),
        fuse_directory_mounts: Vec::new(),
    }
}

/// A sandbox, as a request names it: by its template and its number
/// where the number is known, and by its name where it is not yet.
pub fn named(tool_name: &str, placed: Option<(&str, u64)>) -> reference::Tool {
    match placed {
        Some((template, index)) => reference::Tool::TemplateIndex { template: template.to_string(), index },
        None => reference::Tool::Name { name: tool_name.to_string() },
    }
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
    let id = match state.daemon.open(&state.client, "the sandbox's template", |handle| async move { execute(&handle, request).await }).await? {
        // One made before, by this tool or by any other, is the same
        // template: its id is its contents.
        Answer::Created(id) | Answer::Exists(id) => id,
        Answer::Forbidden => return Err("the daemon does not let this tool make a standalone tool template".to_string()),
        Answer::Error(error) => return Err(format!("the sandbox's template could not be made: {}", error.0)),
    };
    use tools::templates::tag::client::execute::execute as tag;
    use tools::templates::tag::client::request::Frame as Tag;
    use tools::templates::tag::server::response::Frame as Tagged;
    let request = &Tag { id: id.clone(), tags: tags(), relay: None };
    match state.daemon.open(&state.client, "the sandbox's template", |handle| async move { tag(&handle, request).await }).await? {
        Tagged::Tagged => Ok(id),
        Tagged::NotFound => Err("the sandbox's template was made, and is gone".to_string()),
        Tagged::Forbidden => Err("the daemon does not let this tool tag the template it made".to_string()),
        Tagged::Error(error) => Err(format!("the sandbox's template could not be tagged: {}", error.0)),
    }
}

/// Make a sandbox from the template `template`, with the name
/// `tool_name`, which no tool on the daemon has; tag it; and answer
/// its number among the tools of that template.
///
/// The daemon answers a tool made with nothing of it, so it is made
/// with a name and then asked for by that name.
pub async fn make(state: &Shared, template: &str, tool_name: &str) -> Result<u64, String> {
    use tools::create::client::execute::execute;
    use tools::create::client::request::Frame as Request;
    use tools::create::server::response::Frame as Answer;
    let request = &Request { inner: Inner { template: template.to_string(), provider: None, volume_mounts: Vec::new(), fuse_file_mounts: Vec::new(), fuse_directory_mounts: Vec::new() }, expose: Vec::new(), name: Some(tool_name.to_string()), relay: None };
    match state.daemon.open(&state.client, "the sandbox", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Created => {}
        Answer::InUse => return Err(format!("a tool on the daemon is named {tool_name} already")),
        Answer::Forbidden => return Err("the daemon does not let this tool make a standalone tool".to_string()),
        Answer::Error(error) => return Err(format!("the sandbox could not be made: {}", error.0)),
    }
    // Tagged before it is asked for: this tool may ask only for what
    // carries its tag.
    use tools::tag::client::execute::execute as tag;
    use tools::tag::client::request::Frame as Tag;
    use tools::tag::server::response::Frame as Tagged;
    let request = &Tag { tool: named(tool_name, None), tags: tags(), relay: None };
    match state.daemon.open(&state.client, "the sandbox", |handle| async move { tag(&handle, request).await }).await? {
        Tagged::Tagged => {}
        Tagged::NotFound => return Err("the sandbox was made, and is gone".to_string()),
        Tagged::Forbidden => return Err("the daemon does not let this tool tag the sandbox it made".to_string()),
        Tagged::Error(error) => return Err(format!("the sandbox could not be tagged: {}", error.0)),
    }
    use tools::get::client::execute::execute as get;
    use tools::get::client::request::Frame as Get;
    use tools::get::server::response::Frame as Got;
    let request = &Get { tool: named(tool_name, None), relay: None };
    match state.daemon.open(&state.client, "the sandbox", |handle| async move { get(&handle, request).await }).await? {
        Got::Found(tool) => Ok(tool.index),
        Got::NotFound => Err("the sandbox was made, and is gone".to_string()),
        Got::Forbidden => Err("the daemon does not let this tool read the sandbox it made".to_string()),
        Got::Error(error) => Err(format!("the sandbox could not be read: {}", error.0)),
    }
}

/// The agent numbered `index` of the template `template`, as a
/// request names it. Never by its name, which may change.
fn agent(template: &str, index: u64) -> reference::Agent {
    reference::Agent::TemplateIndex { template: template.to_string(), index }
}

/// Attach the sandbox `tool` to the agent numbered `agent_index` of
/// the template `agent_template`. An agent that is running has the
/// sandbox's tools at once.
pub async fn attach(state: &Shared, tool: reference::Tool, agent_template: &str, agent_index: u64) -> Result<(), String> {
    use tools::attach_agent_instance::client::execute::execute;
    use tools::attach_agent_instance::client::request::Frame as Request;
    use tools::attach_agent_instance::server::response::Frame as Answer;
    let request = &Request { tool, agent: agent(agent_template, agent_index), relay: None };
    match state.daemon.open(&state.client, "the sandbox", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Attached => Ok(()),
        Answer::NoTool => Err("the sandbox was made, and is gone".to_string()),
        Answer::NoAgent => Err("the daemon has no such agent as the one that asked".to_string()),
        Answer::Forbidden => Err("the daemon does not let this tool attach the sandbox to the agent that asked: it asks for `attach` over the tools it tagged, and `edit` over the agents it is attached to".to_string()),
        Answer::Error(error) => Err(format!("the sandbox could not be attached: {}", error.0)),
    }
}

/// Detach the sandbox `tool` from that agent. One that is not
/// attached, a sandbox that is gone and an agent that is gone are all
/// detached.
pub async fn detach(state: &Shared, tool: reference::Tool, agent_template: &str, agent_index: u64) -> Result<(), String> {
    use tools::detach_agent_instance::client::execute::execute;
    use tools::detach_agent_instance::client::request::Frame as Request;
    use tools::detach_agent_instance::server::response::Frame as Answer;
    let request = &Request { tool, agent: agent(agent_template, agent_index), relay: None };
    match state.daemon.open(&state.client, "the sandbox", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Detached | Answer::NoTool | Answer::NoAgent => Ok(()),
        Answer::Forbidden => Err("the daemon does not let this tool detach the sandbox from its agent".to_string()),
        Answer::Error(error) => Err(format!("the sandbox could not be detached: {}", error.0)),
    }
}

/// What a delete came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    /// The sandbox is gone: deleted now, or not there to delete.
    Gone,
    /// It is attached still, to an agent or an agent template: the
    /// daemon deletes no tool that is, and detaches none itself.
    Attached,
}

/// Delete the sandbox `tool`: its container stopped, and its database
/// with it.
pub async fn delete(state: &Shared, tool: reference::Tool) -> Result<Deleted, String> {
    use tools::delete::client::execute::execute;
    use tools::delete::client::request::Frame as Request;
    use tools::delete::server::response::Frame as Answer;
    let request = &Request { tool, relay: None };
    match state.daemon.open(&state.client, "the sandbox", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Deleted | Answer::NotFound => Ok(Deleted::Gone),
        Answer::Attached => Ok(Deleted::Attached),
        Answer::Forbidden => Err("the daemon does not let this tool delete the sandbox".to_string()),
        Answer::Error(error) => Err(format!("the sandbox could not be deleted: {}", error.0)),
    }
}

/// Delete the template `id`, where no tool is made from it any
/// longer. One that is in use, by a sandbox of this tool's or by
/// anyone's tool, is left, and so is one that cannot be deleted: a
/// template nobody uses costs nothing.
pub async fn delete_template(state: &Shared, id: &str) {
    use tools::templates::delete::client::execute::execute;
    use tools::templates::delete::client::request::Frame as Request;
    let request = &Request { id: id.to_string(), relay: None };
    let _ = state.daemon.open(&state.client, "the sandbox's template", |handle| async move { execute(&handle, request).await }).await;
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
    fn a_sandbox_is_made_with_this_tools_own_template_and_number() {
        let template = serde_json::to_value(template(0, 1024, &"ab".repeat(32), 2)).expect("JSON");
        assert_eq!(
            template,
            json!({
                "type": "tool",
                "image": { "digest": DIGEST, "references": [{ "registry": REGISTRY, "name": REPOSITORY }] },
                "extra_memory": 0,
                "extra_disk": 1024,
                "arguments": { "developer_template": "ab".repeat(32), "developer_index": 2 },
            })
        );
    }

    #[test]
    fn the_baseline_is_what_the_sandboxs_document_says() {
        // The sandbox is a crate of this workspace: its own document
        // says what a sandbox has with nothing more asked for.
        let document = include_str!("../../Developer-Sandbox/.diverge/DIVERGE.md").replace("\r\n", "\n");
        assert!(document.contains(&format!("\"memory\": {MEMORY},\n")), "the sandbox's document states another memory");
        assert!(document.contains(&format!("\"disk\": {DISK},\n")), "the sandbox's document states another disk");
        assert_eq!((MEMORY, DISK), (128 * 1024 * 1024, 1024 * 1024 * 1024));
    }

    #[test]
    fn a_sandbox_is_named_by_its_number_once_that_is_known() {
        assert_eq!(serde_json::to_value(named("sandbox-main-1a2b3c4d", None)).expect("JSON"), json!({ "name": "sandbox-main-1a2b3c4d" }));
        assert_eq!(serde_json::to_value(named("sandbox-main-1a2b3c4d", Some(("abc", 3)))).expect("JSON"), json!({ "template": "abc", "index": 3 }));
    }
}

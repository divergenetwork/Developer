//! A sandbox, as the civilization has it: the template it is made from, and
//! each thing asked of the civilization about one.
//!
//! A sandbox is a tool of the Developer-Sandbox image. This tool makes its
//! template, gives it to the agent that asked, and deletes it, all
//! through the civilization, as itself.
//!
//! The rules:
//!
//! 1. **The image is named here, by its digest**: see [`DIGEST`]. A
//!    release of the sandbox this tool is to deploy is a new digest
//!    here, and a release of this tool.
//! 2. **A sandbox is made with its name and with what names this tool**,
//!    as its arguments. Its MCP server names itself by the name, and it
//!    has its GitHub accounts from this tool's API.
//! 3. **A sandbox is a template of its own.** The name and this tool are
//!    part of the template, so two sandboxes of one agent are two
//!    templates, and so are two agents' of one name.
//! 4. **Its authorizer is this tool**, which allows it to have its
//!    GitHub accounts and nothing else: see
//!    [`authorizer`](crate::authorizer).
//! 5. **It is shared by whoever has it**, as its image's scope says. So
//!    another agent, such as one that reviews what is built in it, may
//!    be given the same sandbox, and reads the same files.
//! 6. **It is deleted here**: detached from the agent it was deployed
//!    for, then deleted, and then its template. The civilization
//!    deletes no tool that an agent still has.

use diverge_sdk::shared::containers::request::{Image, Reference};
use diverge_sdk::civilization::authorizer::{Authorizer, Instance};
use diverge_sdk::civilization::endpoints::{agents, tools};
use diverge_sdk::civilization::endpoints::tools::templates::Template;
use diverge_sdk::civilization::key::exact;
use serde_json::json;

use crate::civilization::asked;
use crate::fault::Fault;
use crate::instances;
use crate::register::Registered;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target;
use crate::tools::{self as having, Named};
use crate::why::For;

/// The digest that stood where the sandbox's image was not released
/// yet: no image has it. A test fails where it stands again.
const PLACEHOLDER: &str = "sha256:0000000000000000000000000000000000000000000000000000000000000000";

/// The sandbox's image, by its digest: rule 1. Developer-Sandbox, as
/// `registry.diverge.network/diverge/developer-sandbox` has it.
/// Version 1.0.7.
///
/// A new release of the sandbox has a new digest, which goes here,
/// and this tool is released after it.
pub const DIGEST: &str = "sha256:e4088e4ba7a5374ac9397c7b2b683f4511b301e974268484e9ab9b1392c2c742";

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

/// Whether the sandbox's image is released, and so can be deployed.
pub fn released() -> bool {
    DIGEST != PLACEHOLDER
}

/// The template of the sandbox named `name`, with `extra_memory` and
/// `extra_disk` bytes beyond its image's own, made by the Developer
/// tool `own`: rules 2 to 4.
pub fn template(name: &str, extra_memory: u64, extra_disk: u64, own: &Registered) -> Template {
    let agent = exact::Agent { template: own.agent.template.clone(), index: own.agent.index };
    Template {
        image: Image { digest: DIGEST.to_string(), references: vec![Reference { registry: REGISTRY.to_string(), name: REPOSITORY.to_string() }] },
        extra_memory,
        extra_disk,
        arguments: json!({ "name": name, "developer": { "template": own.template, "agent": agent } }),
        authorizer: Authorizer::Instance(Instance { template: own.template.clone(), agent }),
        expose: Vec::new(),
    }
}

/// Whether `image` is a sandbox's, of whichever release.
fn sandboxed(image: &Image) -> bool {
    image.digest == DIGEST || image.references.iter().any(|reference| reference.registry == REGISTRY && reference.name == REPOSITORY)
}

/// The name the sandbox named `name` gives its MCP server, which is
/// what its agent sees its tools under: `sandbox-<name>`.
pub fn prefix(name: &str) -> String {
    format!("sandbox-{name}")
}

/// Make the template `template` of the sandbox named `name`, or find it
/// made already. It answers the template's id.
pub async fn make_template(state: &Shared, why: For<'_>, name: &str, template: &Template) -> Result<String, Fault> {
    asked!(state, tools::templates::create, why, format!("make the tool template of the sandbox {name}"), { template: template.clone() }, {
        // One made before is the same template: its id is its contents.
        Answer::Created(id) | Answer::Exists(id) => Ok(id),
        Answer::AuthorizerNotFound => Err(Fault::Settled("the civilization has no record of this Developer tool, which is to be the sandbox's authorizer".to_string())),
    })
}

/// Give `owner` the sandbox named `name`, of the template `template`:
/// an agent that is running has its tools at once.
pub async fn give(state: &Shared, why: For<'_>, name: &str, template: &str, owner: &Owner) -> Result<(), Fault> {
    asked!(state, agents::attach, why, format!("attach the sandbox {name}, of the tool template {template}, to the agent {owner}"), { agent: target::agent(&owner.template, owner.index), template: template.to_string() }, {
        Answer::Attached => Ok(()),
        Answer::NotFound => Err(Fault::Settled(format!("the civilization has no agent {owner}"))),
        Answer::TemplateNotFound => Err(Fault::Settled("the sandbox's template was made, and is gone".to_string())),
        Answer::InTemplate => Err(Fault::Settled("the agent's own template lists that sandbox already".to_string())),
    })
}

/// The name a sandbox was made with, as its template's arguments say
/// it: `None` for arguments that say none.
fn name_of(arguments: Option<&serde_json::Value>) -> Option<String> {
    arguments?.get("name")?.as_str().map(str::to_string)
}

/// The names of the sandboxes that `owner` has on the civilization now,
/// whichever Developer tool deployed each.
///
/// This tool's own database knows the sandboxes of its own release. A
/// Developer tool of another release keeps another, and its sandboxes
/// stay on the agent when it is replaced: the civilization is who knows
/// every one. Only a sandbox's arguments are asked for: another tool's
/// may hold a credential.
pub async fn names(state: &Shared, why: For<'_>, owner: &Owner) -> Result<Vec<String>, Fault> {
    let Some(record) = instances::agent::read(state, why, target::agent(&owner.template, owner.index)).await? else {
        return Ok(Vec::new());
    };
    let has: Vec<String> = record.tools.into_keys().collect();
    let sandboxes: Vec<String> = crate::templates::tool::listed(state, why, &has, false).await?.into_iter().filter(|listed| sandboxed(&listed.template.image)).map(|listed| listed.id).collect();
    Ok(crate::templates::tool::listed(state, why, &sandboxes, true).await?.iter().filter_map(|listed| name_of(listed.template.arguments.as_ref())).collect())
}

/// What deleting a sandbox came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deleted {
    /// It is gone: deleted now, or not there to delete.
    Gone,
    /// The civilization does not delete it now, and why.
    Waiting(String),
}

/// Delete the sandbox named `name`, of the template `template`, which
/// was deployed for `owner`: rule 6.
///
/// It is read first: a sandbox whose deployment failed before it was
/// given is not there, and there is nothing to ask for.
pub async fn delete(state: &Shared, why: For<'_>, name: &str, template: &str, owner: &Owner) -> Result<Deleted, Fault> {
    let named: Named = (template.to_string(), None);
    let Some(record) = having::listed(state, why, std::slice::from_ref(&named)).await?.into_iter().next() else {
        return Ok(Deleted::Gone);
    };
    if record.agents.iter().any(|agent| agent.template == owner.template && agent.index == owner.index) {
        let waiting = having::take(state, why, &format!("detach the sandbox {name}, of the tool template {template}, from the agent {owner}"), owner, template).await?;
        if let Some(why) = waiting {
            return Ok(Deleted::Waiting(why));
        }
    }
    asked!(state, tools::delete, why, format!("delete the sandbox {name}, of the tool template {template}, with everything in it"), { tool: target::tool(template, None) }, {
        Answer::Deleted | Answer::NotFound => Ok(Deleted::Gone),
        Answer::InUse { agents, named } => Ok(Deleted::Waiting(having::in_use(&agents, &named))),
    })
}

/// Delete the template `id`, once its sandbox is gone. One that cannot
/// be is left: a template nobody uses costs nothing.
pub async fn delete_template(state: &Shared, why: For<'_>, name: &str, id: &str) {
    let _: Result<(), Fault> = asked!(state, tools::templates::delete, why, format!("delete the tool template {id} of the sandbox {name}, which is deleted"), { id: id.to_string() }, {
        Answer::Deleted | Answer::NotFound | Answer::InUse => Ok(()),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sandbox_it_deploys_is_a_released_one() {
        assert!(released(), "the sandbox's digest is the placeholder: release Developer-Sandbox, and put its digest here");
        assert!(DIGEST.strip_prefix("sha256:").is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))));
    }

    /// The Developer tool of the template `own`, of the agent 2 of `9f2c`.
    fn own(template: &str) -> Registered {
        let agent = diverge_sdk::civilization::key::Agent { template: "9f2c".to_string(), index: 2, name: Some("dev".to_string()) };
        Registered { arguments: serde_json::from_value(json!({ "namespace": "a" })).expect("arguments"), template: template.to_string(), image: "sha256:0".to_string(), agent }
    }

    #[test]
    fn a_sandbox_is_made_with_its_name_and_this_tool_which_is_its_authorizer() {
        let made = serde_json::to_value(template("main", 0, 1024, &own("ab"))).expect("JSON");
        let tool = json!({ "template": "ab", "agent": { "template": "9f2c", "index": 2 } });
        assert_eq!(
            made,
            json!({
                "image": { "digest": DIGEST, "references": [{ "registry": REGISTRY, "name": REPOSITORY }] },
                "extra_memory": 0,
                "extra_disk": 1024,
                "arguments": { "name": "main", "developer": tool },
                "authorizer": tool,
            })
        );
        // Two names, and two Developer tools, are two templates.
        assert_ne!(template("main", 0, 0, &own("ab")), template("other", 0, 0, &own("ab")));
        assert_ne!(template("main", 0, 0, &own("ab")), template("main", 0, 0, &own("cd")));
        assert_eq!(prefix("main"), "sandbox-main");
    }

    #[test]
    fn a_sandbox_is_told_from_any_other_tool_by_its_image_whatever_its_release() {
        let image = |digest: &str, registry: &str, name: &str| Image { digest: digest.to_string(), references: vec![Reference { registry: registry.to_string(), name: name.to_string() }] };
        assert!(sandboxed(&Image { digest: DIGEST.to_string(), references: Vec::new() }));
        assert!(sandboxed(&image("sha256:old", REGISTRY, REPOSITORY)));
        assert!(!sandboxed(&image("sha256:old", "docker.io", REPOSITORY)));
        assert!(!sandboxed(&image("sha256:old", REGISTRY, "diverge/keyring")));
    }

    #[test]
    fn a_sandboxs_name_is_read_from_what_it_was_made_with() {
        let made = template("api-v2", 0, 0, &own("ab"));
        assert_eq!(name_of(Some(&made.arguments)), Some("api-v2".to_string()));
        // Arguments that were not answered, and ones that say no name, name nothing.
        assert_eq!(name_of(None), None);
        assert_eq!(name_of(Some(&json!({ "developer": "ab" }))), None);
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
        for member in ["\"name\": {", "\"developer\": {"] {
            assert!(document.contains(member), "the sandbox's document has no argument {member}");
        }
        // Its own source says how its server names itself.
        assert!(include_str!("../../Developer-Sandbox/src/main.rs").contains("format!(\"sandbox-{name}\")"));
    }
}

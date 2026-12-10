//! `POST /register`: the registration, once, and what the tool asks of
//! the daemon.

use std::sync::OnceLock;

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{self, Grant, Reach, Tagging, Tags, accounts, agents, dependency_tools, images, providers, standalone_tools, standalone_tools_templates as templates};
use serde_json::{Value, json};

use crate::arguments::Arguments;
use crate::identity;
use crate::sandbox::TAG;

/// The one registration, and its arguments as they were read.
static REGISTERED: OnceLock<(Request, Arguments)> = OnceLock::new();

/// The namespace the tool was made with: whose GitHub accounts it
/// keeps. The proxy lets nothing reach the program before it is
/// registered, so one that is not is a caller that is not the proxy.
pub fn namespace() -> Result<&'static str, String> {
    REGISTERED.get().map(|(_, arguments)| arguments.namespace.as_str()).ok_or_else(|| "the tool is not registered yet, so it has no namespace".to_string())
}

/// This tool's own template, by id, and its own number among the
/// tools of that template: what a sandbox it deploys is made with, so
/// that the sandbox has its GitHub accounts from this very tool.
pub fn own() -> Result<(&'static str, u64), String> {
    match REGISTERED.get() {
        Some((request, _)) => match request.which {
            Which::Index(index) => Ok((request.template.as_str(), index)),
            Which::Owner(_) => Err("this tool was made as a dependency tool, and a sandbox is deployed by one made as a standalone tool".to_string()),
        },
        None => Err("the tool is not registered yet".to_string()),
    }
}

/// What the tool asks of the daemon, and nothing else.
///
/// **To put a request to anyone.**
///
/// A GitHub account is signed in by a person, at GitHub's own page.
/// The tool asks for that by a request, which gives the page and the
/// code, to whoever the caller names: an account, an agent, a
/// standalone tool or a dependency tool, or all of them. Each of the
/// four kinds has its own grant.
///
/// **To deploy sandboxes, and to delete the ones it deployed.** A
/// container has no leave over what it made by having made it, so
/// everything this tool makes it tags, and it asks for leave over what
/// carries its tag and nothing else:
///
/// 1. To make a standalone tool template, and a standalone tool.
/// 2. To put its own tag, and no other, on one of either. That is
///    over any of them, since one just made has no tag to be reached
///    by: the program tags only what it made.
/// 3. Over the templates that carry its tag: to read and delete them.
/// 4. Over the tools that carry its tag: to read, list, attach,
///    detach and delete them, and to use their API, which is how an
///    image built in a sandbox is pushed: see [`push`](crate::push).
/// 5. To change the agents it is attached to, which is what attaching
///    a tool to an agent is: the agent that asks for a sandbox is one
///    of them.
///
/// **To use the API of the identity tool of its own namespace**, and
/// no other tool's: that is where it has an account's credential at
/// the registry from, for a repository and a publisher. An identity
/// tool of another namespace is another
/// tool, which this one neither asks for nor reaches.
///
/// **To keep the images its agents push.** An image is pushed into the
/// daemon's Store on a provider, and this tool is who pushes it, so
/// that it knows whose each is:
///
/// 1. Over images, on any provider: to push one, to ask whether one is
///    there, to delete one, and to merge.
/// 2. Over providers: to list them, and to ask of one whether it is
///    there to be asked.
fn permissions(arguments: &Arguments) -> Vec<Grant> {
    let identity = dependency_tools::Key { template: identity::asks(&arguments.namespace).to_string(), owner: dependency_tools::Owner::Template };
    let (tagged, tag) = (Tags { all_tags: vec![TAG.to_string()], any_tags: Vec::new() }, vec![TAG.to_string()]);
    vec![
        Grant::StandaloneToolsTemplates(templates::Permission::Make(vec![templates::Make::Create])),
        Grant::StandaloneToolsTemplates(templates::Permission::Tags { actions: vec![Tagging::Tag], within: templates::Within::Any, tags: permission::Within::Only(tag.clone()) }),
        Grant::StandaloneToolsTemplates(templates::Permission::Over { actions: vec![templates::Over::Get, templates::Over::Delete], within: templates::Within::Only(tagged.clone()) }),
        Grant::StandaloneTools(standalone_tools::Permission::Make(vec![standalone_tools::Make::Create])),
        Grant::StandaloneTools(standalone_tools::Permission::Tags { actions: vec![Tagging::Tag], within: standalone_tools::Within::Any, tags: permission::Within::Only(tag) }),
        Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Get, standalone_tools::Over::List, standalone_tools::Over::Attach, standalone_tools::Over::Detach, standalone_tools::Over::Delete, standalone_tools::Over::Api], within: standalone_tools::Within::Only(tagged) }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Edit], within: agents::Within::Attached }),
        Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Api], within: dependency_tools::Within::Tools(vec![identity]) }),
        Grant::Accounts(accounts::Permission::Over { actions: vec![accounts::Over::Request], within: Reach::Any }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Request], within: agents::Within::Any }),
        Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Request], within: standalone_tools::Within::Any }),
        Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Request], within: dependency_tools::Within::Any }),
        Grant::Images(images::Permission::Over { actions: vec![images::Action::Push, images::Action::Get, images::Action::Delete, images::Action::Merge], within: Reach::Any }),
        Grant::Providers(providers::Permission::Over { actions: vec![providers::Over::List, providers::Over::Get], within: Reach::Any }),
    ]
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`] are `400`, with why: this
///    is the only check of them there is, and what it says is what a
///    person reads as the tool's start error.
/// 2. A second registration is `409`, whatever it carries.
/// 3. Otherwise `200`, with [`permissions`]. A tool declares no
///    dependencies.
///
/// Nothing of the proxy's is touched here: the database and the
/// daemon are reached on first use.
pub async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| error.to_string()).and_then(|arguments| arguments.refused().map_or(Ok(arguments), Err)).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error }))))?;
    // Rule 2.
    let permissions = permissions(&arguments);
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // Rule 3.
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tool_asks_for_what_carries_its_tag_and_no_other_tool() {
        let asked = serde_json::to_value(permissions(&Arguments { namespace: "my-team".to_string() })).expect("JSON");
        let tagged = json!({ "all_tags": [TAG] });
        for grant in [
            json!({ "standalone_tools_templates": ["create"] }),
            json!({ "standalone_tools_templates": { "actions": ["tag"], "within": "any", "tags": [TAG] } }),
            json!({ "standalone_tools_templates": { "actions": ["get", "delete"], "within": tagged } }),
            json!({ "standalone_tools": ["create"] }),
            json!({ "standalone_tools": { "actions": ["tag"], "within": "any", "tags": [TAG] } }),
            json!({ "standalone_tools": { "actions": ["get", "list", "attach", "detach", "delete", "api"], "within": tagged } }),
            json!({ "agents": { "actions": ["edit"], "within": "attached" } }),
            // The identity tool of its own namespace, and no other.
            json!({ "dependency_tools": { "actions": ["api"], "within": { "tools": [{ "template": identity::id_of("my-team"), "owner": "template" }] } } }),
            // The images its agents push, on any provider, and the providers themselves.
            json!({ "images": { "actions": ["push", "get", "delete", "merge"], "within": "any" } }),
            json!({ "providers": { "actions": ["list", "get"], "within": "any" } }),
        ] {
            assert!(asked.as_array().is_some_and(|asked| asked.contains(&grant)), "{grant} is not among {asked}");
        }
        // Nothing reaches a tool for anything but a request, a tag, or by the tag.
        assert_eq!(asked.as_array().map(Vec::len), Some(14));
    }
}

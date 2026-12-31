//! `POST /register`: the registration, once, and what it says this tool
//! is.

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::civilization::creator::Creator;
use diverge_sdk::civilization::key;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::shared::containers::request::Which;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::arguments::Arguments;
use crate::sandboxes::Owner;

/// What a registration says this Developer tool is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Registered {
    /// Its arguments.
    pub arguments: Arguments,
    /// Its own template, by id.
    pub template: String,
    /// Its image, by digest.
    pub image: String,
    /// The one agent whose own it is.
    pub agent: key::Agent,
}

/// The one registration.
static REGISTERED: OnceCell<Registered> = OnceCell::const_new();

/// What this tool is. The proxy lets nothing reach the program before it
/// is registered, so one that is not is asked by a caller that is not the
/// proxy.
pub fn registered() -> Result<&'static Registered, String> {
    REGISTERED.get().ok_or_else(|| "the tool is not registered yet".to_string())
}

/// The namespace the tool was made with: whose GitHub accounts it
/// keeps.
pub fn namespace() -> Result<&'static str, String> {
    registered().map(|own| own.arguments.namespace.as_str())
}

/// Whether `creator` is the tool `own`.
fn same(creator: &Creator, own: &Registered) -> bool {
    match creator {
        Creator::Tool(made) => made.template == own.template && matches!(&made.owner, key::Owner::Agent(agent) if agent.template == own.agent.template && agent.index == own.agent.index),
        _ => false,
    }
}

/// What names this tool among every Developer tool that shares its
/// database: its template, and the agent whose own it is.
pub fn this_tool() -> Result<String, String> {
    registered().map(|own| format!("{}\n{}\n{}", own.template, own.agent.template, own.agent.index))
}

/// Whether `creator`, who made a record on the civilization, is this tool
/// itself.
pub fn is_this_tool(creator: &Creator) -> bool {
    registered().is_ok_and(|own| same(creator, own))
}

/// The agent whose own this tool is: the one agent it works for.
/// What a container left half done is cleaned up by the tool of the
/// agent it was for, and by no other agent's.
pub fn agent() -> Result<Owner, String> {
    registered().map(|own| Owner { template: own.agent.template.clone(), index: own.agent.index })
}

/// What `request` says this tool is. A Developer tool is one agent's own,
/// which is what its image's scope, `instance`, makes every tool of it: a
/// registration that names no agent as its owner is not one the
/// civilization makes of this image.
fn read(request: Request) -> Result<Registered, (&'static str, String)> {
    let arguments = serde_json::from_value::<Arguments>(request.arguments).map_err(|error| ("arguments", error.to_string()))?;
    if let Some(why) = arguments.refused() {
        return Err(("arguments", why));
    }
    match request.which {
        Which::Owner(key::Owner::Agent(agent)) => Ok(Registered { arguments, template: request.template, image: request.image.digest, agent }),
        _ => Err(("owner", "a Developer tool is one agent's own, and this registration names no agent as its owner".to_string())),
    }
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`], and a tool that is not one
///    agent's own, are `400`, with why: this is the only check of them
///    there is, and what it says is what a person reads as the tool's
///    start error.
/// 2. A second registration is `409`, whatever it carries.
/// 3. Otherwise `204`.
pub async fn register(Json(request): Json<Request>) -> Result<StatusCode, (StatusCode, Json<Value>)> {
    // Rule 1.
    let own = read(request).map_err(|(kind, why)| (StatusCode::BAD_REQUEST, Json(json!({ "kind": kind, "error": why }))))?;
    // Rule 2.
    if REGISTERED.set(own).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // Rule 3.
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The registration of a Developer tool of the template `own`, of the
    /// agent 2 of `9f2c`, with `changed` written over it.
    pub fn registration(changed: Value) -> Request {
        let mut request = json!({
            "arguments": { "namespace": "my-team" }, "template": "own", "image": { "digest": format!("sha256:{}", "0".repeat(64)), "references": [] }, "kind": "tool",
            "owner": { "agent": { "template": "9f2c", "index": 2, "name": "dev" } },
        });
        request.as_object_mut().expect("an object").extend(changed.as_object().expect("an object").clone());
        serde_json::from_value(request).expect("a registration")
    }

    #[test]
    fn a_developer_tool_is_one_agents_own() {
        let own = read(registration(json!({}))).expect("an agent's");
        assert_eq!((own.template.as_str(), own.agent.template.as_str(), own.agent.index, own.arguments.allow_admin), ("own", "9f2c", 2, false));
        assert_eq!(read(registration(json!({ "owner": "template" }))).expect_err("no agent's").0, "owner");
        for arguments in [json!({}), json!({ "namespace": "a b" }), json!({ "namespace": "a", "identity_diverge_network": "x" })] {
            assert_eq!(read(registration(json!({ "arguments": arguments }))).expect_err("refused").0, "arguments");
        }
    }

    #[test]
    fn a_record_is_this_tools_where_its_template_and_its_agent_are() {
        let own = read(registration(json!({}))).expect("an agent's");
        let creator = |creator: Value| serde_json::from_value::<Creator>(creator).expect("a creator");
        // The agent's name says nothing: it may have none, or have changed.
        assert!(same(&creator(json!({ "type": "tool", "template": "own", "owner": { "agent": { "template": "9f2c", "index": 2 } } })), &own));
        for other in [
            json!({ "type": "tool", "template": "own", "owner": { "agent": { "template": "9f2c", "index": 3 } } }),
            json!({ "type": "tool", "template": "other", "owner": { "agent": { "template": "9f2c", "index": 2 } } }),
            json!({ "type": "tool", "template": "own", "owner": "template" }),
            json!({ "type": "agent", "template": "9f2c", "index": 2 }),
            json!({ "type": "client", "identity": { "issuer": "i", "subject": "s" } }),
        ] {
            assert!(!same(&creator(other.clone()), &own), "{other}");
        }
    }
}

//! Who is calling: as the civilization attests it, never as the request
//! says.
//!
//! The civilization stamps every request that reaches the tool with its
//! caller, in place of anything the caller sent: on a tool call, in
//! the call's `_meta`; on a frontend or an API request, in the
//! `diverge.network` header.

use axum::http::HeaderMap;
use diverge_sdk::shared::mcp::attestation::{self, Caller};
use rmcp::model::MetaObject;

/// A caller, in words, for a greeting to be kept under.
///
/// `public` is a request through a public URL the tool is exposed at,
/// which no authorizer was asked about.
fn named(caller: Caller) -> String {
    match caller {
        Caller::Agent(agent) => match agent.key.name {
            Some(name) => format!("the agent {name}"),
            None => format!("the agent {} of the template {}", agent.key.index, agent.key.template),
        },
        Caller::Client { identity, .. } => format!("the account {identity}"),
        Caller::Tool { .. } => "a tool".to_string(),
        Caller::Public { .. } => "the public".to_string(),
    }
}

/// The caller of a tool call, from its `_meta`.
pub fn of_call(meta: &MetaObject) -> Result<String, String> {
    attestation::request(meta).map(named).map_err(|error| format!("the call carries no caller the civilization attested: {error}"))
}

/// The caller of a frontend or an API request, from its header. A
/// request with no stamp, or one that does not read, is refused. So is
/// the public: this tool publishes nothing.
pub fn of_request(headers: &HeaderMap) -> Result<String, String> {
    let stamp = headers.get(diverge_sdk::shared::mcp::KEY).ok_or_else(|| "the request carries no caller".to_string())?;
    let text = stamp.to_str().map_err(|error| error.to_string())?;
    match serde_json::from_str::<Caller>(text) {
        Ok(Caller::Public { .. }) => Err("the public is not served".to_string()),
        Ok(caller) => Ok(named(caller)),
        Err(error) => Err(format!("the request's caller does not read: {error}")),
    }
}

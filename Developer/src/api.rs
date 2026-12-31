//! The API, beneath `/api`: what a sandbox has from this tool.
//!
//! A sandbox runs `gh` and `git`, and has no account of its own for
//! them. It is made with the name of this tool, and asks here, over
//! its own connection to the civilization, which says who is asking. It asks
//! this tool alone.
//!
//! The rules:
//!
//! 1. `GET /api/github-accounts` is every account of this tool's
//!    namespace. The request names no namespace: a tool answers its
//!    own, and no other.
//! 2. The answer is `namespace`, and `accounts`, sorted by login: each
//!    with `id`, `login`, `token` and `scopes`. The token is the
//!    account: whoever holds it can do what the account can, within
//!    its scopes.
//! 3. **It is answered to this tool's own sandboxes, and to nobody
//!    else**: `403`. The civilization stamps every request with its
//!    caller, and a sandbox is one by this tool's own record of what it
//!    deployed: see [`sandboxes`](crate::sandboxes).
//! 4. A failure to read the accounts is `502`. Each refusal is
//!    `{"error":…}`.
//! 5. No answer is to be kept by anything between: `Cache-Control:
//!    no-store`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use diverge_sdk::civilization::key;
use diverge_sdk::shared::mcp::attestation::Caller;
use serde_json::json;

use crate::register;
use crate::state::Shared;

/// What anyone but a sandbox of this tool's is told.
const REFUSED: &str = "a Developer tool answers its GitHub accounts to the sandboxes it deployed, and to nobody else";

/// The path of the accounts.
pub const ACCOUNTS: &str = "/api/github-accounts";

/// The routes beneath `/api`.
pub fn routes(state: Shared) -> Router {
    Router::new().route(ACCOUNTS, get(accounts)).with_state(state)
}

/// Rule 4: a refusal, its status and why.
fn refused(status: StatusCode, why: impl Into<String>) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(json!({ "error": why.into() }))).into_response()
}

/// Rule 3: the template of the shared tool the request's caller is, which
/// is all a sandbox can be, or why nobody else is answered.
fn caller(headers: &HeaderMap) -> Result<String, String> {
    let stamp = headers.get(diverge_sdk::shared::mcp::KEY).ok_or("the request carries no caller")?;
    let text = stamp.to_str().map_err(|error| error.to_string())?;
    match serde_json::from_str::<Caller>(text) {
        Ok(Caller::Tool { tool, .. }) if tool.owner == key::Owner::Template => Ok(tool.template),
        Ok(_) => Err(REFUSED.to_string()),
        Err(error) => Err(format!("the request's caller does not read: {error}")),
    }
}

/// Rules 1 and 2.
async fn accounts(State(state): State<Shared>, headers: HeaderMap) -> Response {
    let template = match caller(&headers) {
        Ok(template) => template,
        Err(why) => return refused(StatusCode::FORBIDDEN, why),
    };
    let own = match register::registered() {
        Ok(own) => own,
        Err(why) => return refused(StatusCode::BAD_GATEWAY, why),
    };
    match state.store.knows(&state.client, own, &template).await {
        Ok(true) => {}
        Ok(false) => return refused(StatusCode::FORBIDDEN, REFUSED),
        Err(why) => return refused(StatusCode::BAD_GATEWAY, why),
    }
    let namespace = own.arguments.namespace.as_str();
    match state.store.held(&state.client, namespace).await {
        Ok(held) => ([(header::CACHE_CONTROL, "no-store")], Json(json!({ "namespace": namespace, "accounts": held }))).into_response(),
        Err(why) => refused(StatusCode::BAD_GATEWAY, why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Headers stamped with `caller`, as the civilization stamps a request.
    fn stamped(caller: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(diverge_sdk::shared::mcp::KEY, caller.parse().expect("a header's value"));
        headers
    }

    #[test]
    fn only_a_shared_tool_may_be_a_sandbox_and_nobody_else_is_looked_up() {
        assert!(caller(&HeaderMap::new()).is_err());
        assert!(caller(&stamped("not json")).is_err());
        let digest = format!("sha256:{}", "a".repeat(64));
        let tool = |owner: serde_json::Value| json!({ "kind": "tool", "tool": { "kind": "tool", "image": { "digest": digest }, "template": "sandbox", "owner": owner }, "scope": "x" }).to_string();
        // A sandbox, as the civilization names a tool.
        assert_eq!(caller(&stamped(&tool(json!("template")))), Ok("sandbox".to_string()));
        // An agent's own tool, a person, and the public.
        for other in [tool(json!({ "agent": { "template": "9f2c", "index": 0 } })), r#"{"kind":"client","identity":{"issuer":"i","subject":"s"},"scope":"x"}"#.to_string(), r#"{"kind":"public"}"#.to_string()] {
            assert!(caller(&stamped(&other)).is_err(), "{other}");
        }
    }

    #[test]
    fn the_api_is_beneath_api() {
        // The proxy serves a tool's API beneath `/api`, and nothing else.
        assert!(ACCOUNTS.starts_with("/api/"));
    }
}

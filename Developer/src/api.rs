//! The API, beneath `/api`: what a sandbox has from this tool.
//!
//! A sandbox runs `gh` and `git`, and publishes the images it built,
//! and has no account of its own for either. It is made with this
//! tool's template id, and asks here, over its own connection to the
//! daemon, which says who is asking. It asks this tool alone: the
//! identity tool's accounts reach a sandbox through here, and a
//! sandbox has no leave to ask the identity tool itself.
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
//! 3. Every request carries its caller, stamped by the daemon. One
//!    with none, and the public, is `403`: a token is never
//!    published. Which callers reach the API at all is the daemon's
//!    to say, by who it grants `api` over this tool.
//! 4. A failure to read the accounts is `502`. Each refusal is
//!    `{"error":…}`.
//! 5. No answer is to be kept by anything between: `Cache-Control:
//!    no-store`.
//! 6. `GET /api/registry-credentials/{account}` is the credential an
//!    image is published with as `account`, at
//!    `registry.diverge.network`: `account`, `issuer`, `username`,
//!    `token` and `expires`, as the identity tool of this tool's
//!    namespace answers them. `account` is a username, or
//!    `<issuer>.<id>`. An account that identity tool does not keep is
//!    `404`; one signed out at its issuer is `409`; an identity tool
//!    that cannot be asked is `502`. Rules 3 and 5 hold of it too.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use diverge_sdk::shared::mcp::attestation::Caller;
use serde_json::json;

use crate::{identity, register};
use crate::state::Shared;

/// The path of the accounts.
pub const ACCOUNTS: &str = "/api/github-accounts";

/// The path of an account's credential at the registry: rule 6.
pub const CREDENTIALS: &str = "/api/registry-credentials/{account}";

/// The routes beneath `/api`.
pub fn routes(state: Shared) -> Router {
    Router::new().route(ACCOUNTS, get(accounts)).route(CREDENTIALS, get(credential)).with_state(state)
}

/// Rule 4: a refusal, its status and why.
fn refused(status: StatusCode, why: impl Into<String>) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(json!({ "error": why.into() }))).into_response()
}

/// Rule 3: whether the request's caller is one the accounts are
/// answered to, or why not.
fn admitted(headers: &HeaderMap) -> Result<(), String> {
    let stamp = headers.get(diverge_sdk::shared::mcp::KEY).ok_or("the request carries no caller")?;
    let text = stamp.to_str().map_err(|error| error.to_string())?;
    match serde_json::from_str::<Caller>(text) {
        Ok(Caller::Public { .. }) => Err("the public is not served: a token is never published".to_string()),
        Ok(_) => Ok(()),
        Err(error) => Err(format!("the request's caller does not read: {error}")),
    }
}

/// Rules 1 and 2.
async fn accounts(State(state): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(why) = admitted(&headers) {
        return refused(StatusCode::FORBIDDEN, why);
    }
    let namespace = match register::namespace() {
        Ok(namespace) => namespace,
        Err(why) => return refused(StatusCode::BAD_GATEWAY, why),
    };
    match state.store.held(&state.client, namespace).await {
        Ok(held) => ([(header::CACHE_CONTROL, "no-store")], Json(json!({ "namespace": namespace, "accounts": held }))).into_response(),
        Err(why) => refused(StatusCode::BAD_GATEWAY, why),
    }
}

/// Rule 6.
async fn credential(State(state): State<Shared>, headers: HeaderMap, Path(account): Path<String>) -> Response {
    if let Err(why) = admitted(&headers) {
        return refused(StatusCode::FORBIDDEN, why);
    }
    match identity::of(&state, &account).await {
        Ok(credential) => ([(header::CACHE_CONTROL, "no-store")], Json(json!(credential))).into_response(),
        Err((status, why)) => refused(StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY), why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Headers stamped with `caller`, as the daemon stamps a request.
    fn stamped(caller: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(diverge_sdk::shared::mcp::KEY, caller.parse().expect("a header's value"));
        headers
    }

    #[test]
    fn the_accounts_are_answered_to_a_caller_the_daemon_names_and_never_to_the_public() {
        assert!(admitted(&HeaderMap::new()).is_err());
        assert!(admitted(&stamped("not json")).is_err());
        assert!(admitted(&stamped(r#"{"kind":"client","identity":{"issuer":"https://identity.diverge.network","subject":"ronald.admin"},"scope":"x"}"#)).is_ok());
        // A sandbox, as the daemon names a standalone tool.
        let digest = format!("sha256:{}", "a".repeat(64));
        let sandbox = json!({ "kind": "tool", "tool": { "kind": "created", "image": { "digest": digest }, "template": "b".repeat(64), "index": 0 }, "scope": "x" });
        assert!(admitted(&stamped(&sandbox.to_string())).is_ok(), "{:?}", admitted(&stamped(&sandbox.to_string())));
        assert!(admitted(&stamped(r#"{"kind":"public"}"#)).is_err());
    }

    #[test]
    fn the_api_is_beneath_api() {
        // The proxy serves a tool's API beneath `/api`, and nothing else.
        assert!(ACCOUNTS.starts_with("/api/") && CREDENTIALS.starts_with("/api/"));
    }
}

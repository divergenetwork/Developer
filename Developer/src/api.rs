//! The API, beneath `/api`: what a sandbox has from this tool, its GitHub
//! accounts and the push of an image built there.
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
//! 5. `POST /api/pushes` pushes an image built in the sandbox that asks:
//!    `digest`, its digest there, `provider` and `justification`. It is
//!    this tool's `push_image`, for the agent whose sandbox it is, and is
//!    answered as that is, once the push has ended. The sandbox is held in
//!    use by it, so the image is there for as long as it is read. A push
//!    that did not end with the image there is `502`, and a body that does
//!    not read is `400`.
//! 6. No answer is to be kept by anything between: `Cache-Control:
//!    no-store`.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use diverge_sdk::civilization::key;
use diverge_sdk::shared::mcp::attestation::Caller;
use serde::Deserialize;
use serde_json::json;

use crate::providers::Provider;
use crate::push::{self, Push, Source};
use crate::register::{self, Registered};
use crate::sandboxes::Owner;
use crate::state::Shared;

/// What anyone but a sandbox of this tool's is told.
const REFUSED: &str = "a Developer tool answers the sandboxes it deployed, and nobody else";

/// The path of the accounts.
pub const ACCOUNTS: &str = "/api/github-accounts";

/// The path of a push: rule 5.
pub const PUSHES: &str = "/api/pushes";

/// The body of a push: rule 5.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    /// The image, by its digest in the sandbox.
    digest: String,
    /// The provider it is pushed to.
    provider: Provider,
    /// The agent's reason.
    justification: String,
}

/// The routes beneath `/api`.
pub fn routes(state: Shared) -> Router {
    Router::new().route(ACCOUNTS, get(accounts)).route(PUSHES, post(pushes)).layer(DefaultBodyLimit::disable()).with_state(state)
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

/// Rule 3: this tool's registration, and the name of the sandbox of its
/// that is asking, or the refusal.
async fn asking(state: &Shared, headers: &HeaderMap) -> Result<(&'static Registered, String), Response> {
    let template = caller(headers).map_err(|why| refused(StatusCode::FORBIDDEN, why))?;
    let own = register::registered().map_err(|why| refused(StatusCode::BAD_GATEWAY, why))?;
    let name = state.store.known(&state.client, own, &template).await.map_err(|why| refused(StatusCode::BAD_GATEWAY, why))?;
    Ok((own, name.ok_or_else(|| refused(StatusCode::FORBIDDEN, REFUSED))?))
}

/// Rule 5.
async fn pushes(State(state): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
    let (own, sandbox) = match asking(&state, &headers).await {
        Ok(asking) => asking,
        Err(refusal) => return refusal,
    };
    let asked: Asked = match serde_json::from_slice(&body) {
        Ok(asked) => asked,
        Err(error) => return refused(StatusCode::BAD_REQUEST, format!("the push does not read: {error}")),
    };
    let owner = Owner { template: own.agent.template.clone(), index: own.agent.index };
    let push = Push { provider: asked.provider, source: Source::Sandbox { sandbox, digest: asked.digest }, justification: asked.justification };
    match push::push(&state, owner, push).await {
        Ok(answer) => Json(answer).into_response(),
        Err(why) => refused(StatusCode::BAD_GATEWAY, why),
    }
}

/// Rules 1 and 2.
async fn accounts(State(state): State<Shared>, headers: HeaderMap) -> Response {
    let own = match asking(&state, &headers).await {
        Ok((own, _)) => own,
        Err(refusal) => return refusal,
    };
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
        assert!(ACCOUNTS.starts_with("/api/") && PUSHES.starts_with("/api/"));
    }

    #[test]
    fn a_push_is_read_whole() {
        let push = json!({ "digest": "sha256:a", "provider": { "issuer": "i", "subject": "s" }, "justification": "why" });
        assert!(serde_json::from_value::<Asked>(push.clone()).is_ok());
        for member in ["digest", "provider", "justification"] {
            let mut without = push.clone();
            without.as_object_mut().expect("an object").remove(member);
            assert!(serde_json::from_value::<Asked>(without).is_err(), "{member}");
        }
    }
}

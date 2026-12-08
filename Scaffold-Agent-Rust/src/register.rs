//! `POST /register`: the registration, once; the tools the agent
//! depends on; and what it asks of the daemon.

use std::sync::OnceLock;

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::shared::permission::Grant;
use serde_json::{Value, json};

use crate::arguments::Arguments;

/// The one registration: the request, and its arguments as read.
static REGISTERED: OnceLock<(Request, Arguments)> = OnceLock::new();

/// The arguments the agent was made with, once it is registered.
pub fn arguments() -> Option<&'static Arguments> {
    REGISTERED.get().map(|(_, arguments)| arguments)
}

/// What the agent asks of the daemon: nothing.
///
/// Asking the daemon its version, which the word `daemon` does, needs
/// no grant. An agent that does more states each grant it uses here,
/// and no more than it uses.
fn permissions() -> Vec<Grant> {
    Vec::new()
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`] are `400`, with why: this
///    is the only check of them there is, and what it says is what a
///    person reads as the agent's start error.
/// 2. A second registration is `409`, whatever it carries.
/// 3. Otherwise `200`, with the dependencies the arguments name and
///    [`permissions`]. The daemon deploys every dependency, and holds
///    the program to the permissions, before the first run.
///
/// Nothing of the proxy's is touched here: the databases, the tools
/// and the daemon are reached on first use.
pub async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error.to_string() }))))?;
    let dependencies = arguments.dependencies.clone();
    // Rule 2.
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // Rule 3.
    Ok((StatusCode::OK, Json(Response { dependencies, permissions: permissions() })))
}

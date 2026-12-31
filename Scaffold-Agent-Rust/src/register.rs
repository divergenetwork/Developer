//! `POST /register`: the registration, once.

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use crate::arguments::Arguments;

/// The one registration: the request, and its arguments as read.
static REGISTERED: OnceCell<(Request, Arguments)> = OnceCell::const_new();

/// The arguments the agent was made with, once it is registered.
pub fn arguments() -> Option<&'static Arguments> {
    REGISTERED.get().map(|(_, arguments)| arguments)
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`] are `400`, with why: this
///    is the only check of them there is, and what it says is what a
///    person reads as the agent's start error.
/// 2. A second registration is `409`, whatever it carries.
/// 3. Otherwise `204`.
///
/// Nothing of the proxy's is touched here: the databases, the tools
/// and the civilization are reached on first use.
pub async fn register(Json(request): Json<Request>) -> Result<StatusCode, (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error.to_string() }))))?;
    // Rule 2.
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // Rule 3.
    Ok(StatusCode::NO_CONTENT)
}

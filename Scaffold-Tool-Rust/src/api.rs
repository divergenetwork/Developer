//! The API, beneath `/api`: plain HTTP, for a caller that knows it.
//!
//! An agent or another tool reaches it over its own civilization connection,
//! and a person with `diverge run tools api`. Nothing
//! outside `/frontend` and `/api` is reachable from outside the
//! container. The rules:
//!
//! 1. `GET /api/greetings` is the latest greetings, the newest first:
//!    `{"greetings":[{"id":…,"said":…,"greeter":…}]}`.
//! 2. `POST /api/greetings`, with `{"name":…}` or `{}`, greets and
//!    keeps the greeting, and answers it: `201`.
//! 3. Every request carries its caller, stamped by the civilization. One
//!    with none, and the public, is `403`.
//! 4. A failure is its status and `{"error":…}`.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use crate::caller;
use crate::state::Shared;

/// The routes beneath `/api`.
pub fn routes(state: Shared) -> Router {
    Router::new().route("/api/greetings", get(list).post(greet)).with_state(state)
}

/// Rule 4.
fn refused(status: StatusCode, why: String) -> Response {
    (status, Json(json!({ "error": why }))).into_response()
}

/// Rule 1.
pub async fn list(State(state): State<Shared>, headers: HeaderMap) -> Response {
    if let Err(why) = caller::of_request(&headers) {
        return refused(StatusCode::FORBIDDEN, why);
    }
    match state.store.latest(&state.client).await {
        Ok(greetings) => Json(json!({ "greetings": greetings })).into_response(),
        Err(why) => refused(StatusCode::BAD_GATEWAY, why),
    }
}

/// What a greeting is asked with.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Greet {
    /// Who to greet. Absent, the world.
    #[serde(default)]
    name: Option<String>,
}

/// Rule 2.
pub async fn greet(State(state): State<Shared>, headers: HeaderMap, Json(asked): Json<Greet>) -> Response {
    let greeter = match caller::of_request(&headers) {
        Ok(greeter) => greeter,
        Err(why) => return refused(StatusCode::FORBIDDEN, why),
    };
    match state.greet(asked.name.as_deref(), &greeter).await {
        Ok(greeting) => (StatusCode::CREATED, Json(greeting)).into_response(),
        Err(why) => refused(StatusCode::BAD_GATEWAY, why),
    }
}

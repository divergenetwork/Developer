//! The frontend, beneath `/frontend`: a page for a person.
//!
//! The rules:
//!
//! 1. `GET /frontend` sends the page on to `/frontend/`, where it is
//!    served whole: one HTML file, its script and its style inline.
//! 2. The page reads and writes beneath `/frontend/api`, which is the
//!    [`api`](crate::api)'s two requests under the frontend's own
//!    path: a page reaches nothing outside `/frontend`.
//! 3. Every request carries its caller, stamped by the civilization. One
//!    with none, and the public, is `403`.

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::get;

use crate::state::Shared;
use crate::{api, caller};

/// The page, whole.
const PAGE: &str = include_str!("page.html");

/// The routes beneath `/frontend`.
pub fn routes(state: Shared) -> Router {
    Router::new()
        .route("/frontend", get(|| async { Redirect::permanent("/frontend/") }))
        .route("/frontend/", get(page))
        .route("/frontend/api/greetings", get(api::list).post(api::greet))
        .with_state(state)
}

/// Rule 1.
async fn page(headers: HeaderMap) -> Response {
    match caller::of_request(&headers) {
        Ok(_) => Html(PAGE).into_response(),
        Err(why) => (StatusCode::FORBIDDEN, why).into_response(),
    }
}

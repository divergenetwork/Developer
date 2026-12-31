//! Developer, as a tool container: the tool an agent develops Diverge
//! tools and agents with.
//!
//! It deploys sandboxes: a Developer-Sandbox made and attached to the
//! agent that asks, and deleted again. And it keeps GitHub accounts,
//! for one namespace: each signed in by a person the tool asks,
//! listed and forgotten. They are what a sandbox clones, pushes and
//! makes repositories as: it has them from this tool's API.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names, and
//! the proxy the provider puts beside it is its only caller:
//!
//! | path | what it is | where |
//! |---|---|---|
//! | `POST /register` | the registration, once | [`register`] |
//! | `POST /authorizer` | what this tool's sandboxes may do | [`authorizer`] |
//! | `/mcp` | the MCP server: the tools an agent calls | [`mcp`] |
//! | `/api/…` | the API: the accounts and a push, for a sandbox | [`api`] |
//!
//! `--schema`, the program's one argument, prints the JSON Schema of
//! the arguments it takes, which is the `schema` of the image's
//! `.diverge/DIVERGE.md`.
//!
//! # Nothing of the proxy's before it is needed
//!
//! The proxy may not be up until a request comes. So nothing here
//! touches it at registration: the database and the civilization are reached
//! on first use.

mod api;
mod arguments;
mod authority;
mod authorizer;
mod caller;
mod civilization;
mod databases;
mod delete;
mod deploy;
mod exec;
mod fault;
mod github;
mod http;
mod identity;
mod image;
mod images;
mod instances;
mod logs;
mod made;
mod mcp;
mod merge;
mod message;
mod origin;
mod owned;
mod page;
mod pg;
mod pipe;
mod providers;
mod push;
mod reaper;
mod register;
mod registry;
mod relay;
mod requests;
mod sandbox;
mod sandboxes;
mod sign_in;
mod state;
mod store;
mod sync;
mod target;
mod templates;
mod tools;
mod usage;
mod why;

use std::io::Write as _;
use std::sync::Arc;

use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};

use crate::arguments::Arguments;
use crate::state::State;

/// The image's name, as its MCP server states it. The same as `name`
/// in `.diverge/DIVERGE.md`.
const NAME: &str = "developer";

/// The program: the server, or, on `--schema`, the schema.
fn main() {
    let mut arguments = std::env::args_os().skip(1);
    match (arguments.next(), arguments.next()) {
        (None, None) => {}
        (Some(argument), None) if argument == "--schema" => return schema(),
        _ => {
            let _ = writeln!(std::io::stderr(), "usage: {NAME} [--schema]");
            std::process::exit(2);
        }
    }
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("the runtime could not be built");
    runtime.block_on(serve());
}

/// `--schema`: the JSON Schema of [`Arguments`] on stdout.
fn schema() {
    let text = serde_json::to_string_pretty(&schemars::schema_for!(Arguments)).expect("the schema is JSON");
    if let Err(error) = writeln!(std::io::stdout(), "{text}") {
        let _ = writeln!(std::io::stderr(), "{error}");
        std::process::exit(1);
    }
}

/// The server, for the container's life, bound on the loopback: the
/// proxy is the only thing that dials it, and it is beside it.
async fn serve() {
    let state = Arc::new(State::default());
    // No MCP session ends for being idle, and none for being slow to
    // begin. rmcp's defaults end a session after five minutes in which
    // neither side sent anything, and one that is not initialized in
    // time. A sign-in is waited for far longer than that, and the only
    // caller here is the proxy, which keeps one session for as long as
    // it needs it: a session ends when the proxy ends it, or the
    // container does.
    let mut sessions = LocalSessionManager::default();
    sessions.session_config.keep_alive = None;
    sessions.session_config.init_timeout = None;
    let api = api::routes(state.clone());
    // The sandboxes still owed a deletion when the container last
    // stopped are tried again from its start: once it is registered,
    // and a moment after, since neither the database nor the civilization is
    // reached before the registration is answered.
    let owed = state.clone();
    tokio::spawn(async move {
        while register::namespace().is_err() {
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        reaper::wake(&owed);
        // The usage trackers that were running go on.
        usage::resume(&owed);
    });
    // No limit on a request here or at the MCP server: the civilization's
    // own, 64 MiB for each message, is the only one.
    let routes = axum::Router::new().route("/register", axum::routing::post(register::register)).route("/authorizer", axum::routing::post(authorizer::authorize)).layer(axum::extract::DefaultBodyLimit::disable()).with_state(state.clone());
    let mcp = StreamableHttpService::new(move || Ok(mcp::Server(state.clone())), Arc::new(sessions), StreamableHttpServerConfig::default().with_max_request_body_bytes(usize::MAX));
    let app = routes.nest_service("/mcp", mcp).merge(api);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", diverge_sdk::container_proxy::inside::port())).await.expect("the port could not be bound");
    axum::serve(listener, app).await.expect("the server stopped unexpectedly");
}

#[cfg(test)]
mod tests {
    use diverge_sdk::shared::containers::info::Document;

    use super::*;

    /// The image's `.diverge/DIVERGE.md` is one Diverge accepts, and
    /// says what the program says: its type, its name, and the schema
    /// of its arguments. A change to [`Arguments`] fails this until the
    /// document's `schema` is what `--schema` prints.
    #[test]
    fn the_document_agrees_with_the_program() {
        let document = Document::parse(include_str!("../.diverge/DIVERGE.md"), false).expect("the document is valid");
        let document = serde_json::to_value(&document).expect("the document is JSON");
        assert_eq!(document["type"], "tool");
        assert_eq!(document["name"], NAME);
        // It is asked what its sandboxes may do only where the document says it answers.
        assert_eq!(document["authorizer"], true);
        assert_eq!(document["scope"], "instance");
        // The API is served only where the document says there is one.
        assert_eq!(document["api"], true);
        assert_eq!(document["schema"], serde_json::to_value(schemars::schema_for!(Arguments)).expect("the schema is JSON"));
    }
}

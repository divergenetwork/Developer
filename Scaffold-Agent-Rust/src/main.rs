//! A Diverge agent, as a starting point: it answers with fixed words,
//! and does once each thing an agent can do.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names, and
//! the proxy the provider puts beside it is its only caller:
//!
//! | path | what it is | where |
//! |---|---|---|
//! | `POST /register` | the registration, once | [`register`] |
//! | `POST /run` | one run, as a stream of chunks | [`run`] |
//! | `POST /enqueue` | messages for the run in progress | [`run`] |
//!
//! `--schema`, the program's one argument, prints the JSON Schema of
//! the arguments it takes, which is the `schema` of the image's
//! `.diverge/DIVERGE.md`.
//!
//! What a run does is in [`chat`] and [`decision`]. What the program
//! asks in return is on the proxy: the tools it is served ([`tools`]),
//! its databases ([`store`]), the civilization ([`civilization`]), and a run of
//! its own.
//!
//! # Nothing of the proxy's before it is needed
//!
//! The proxy may not be up until a request comes. So nothing here
//! touches it at registration: everything of it is reached on first
//! use.

mod arguments;
mod chat;
mod chunks;
mod claim;
mod civilization;
mod decision;
mod queue;
mod register;
mod run;
mod state;
mod store;
mod tools;

use std::io::Write as _;
use std::sync::Arc;

use crate::arguments::Arguments;
use crate::state::State;

/// The image's name. The same as `name` in `.diverge/DIVERGE.md`.
const NAME: &str = "scaffold-agent";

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
    let app = axum::Router::new()
        .route("/register", axum::routing::post(register::register))
        .route("/run", axum::routing::post(run::run))
        .route("/enqueue", axum::routing::post(run::enqueue))
        // A body is as long as the civilization lets it be.
        .layer(axum::extract::DefaultBodyLimit::disable())
        .with_state(Arc::new(State::default()));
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
        assert_eq!(document["type"], "agent");
        assert_eq!(document["name"], NAME);
        assert_eq!(document["schema"], serde_json::to_value(schemars::schema_for!(Arguments)).expect("the schema is JSON"));
    }
}

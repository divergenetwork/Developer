//! Developer-Sandbox, as a tool container: where Diverge tools and
//! agents are developed, and their images built with `buildah`.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names: `POST
//! /register` once, and the MCP server at `/mcp`. `--schema`, its one
//! argument, prints the JSON Schema of its arguments.
//!
//! Its tools run `buildah`, and push what it built to the daemon: see
//! [`tools`].

mod archive;
mod build;
mod buildah;
mod cache;
mod images;
mod layout;
mod page;
mod paths;
mod persist;
mod providers;
mod push;
mod restore;
mod scaffold;
mod tools;

use std::io::Write as _;
use std::sync::{Arc, OnceLock};

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::shared::permission::{self, Grant, Reach};
use rmcp::model::{CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The image's name, as its MCP server states it.
const NAME: &str = "developer-sandbox";

/// The arguments a Developer-Sandbox tool is made with.
///
/// None. `{}` is the one value; any member is refused, so a misspelled
/// setting is never silently ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {}

/// The one registration.
static REGISTERED: OnceLock<Request> = OnceLock::new();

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

/// The server, for the container's life.
async fn serve() {
    // No session ends for being idle, and none for being slow to
    // begin. rmcp's defaults end a session after five minutes in which
    // neither side sent anything, and one that is not initialized in
    // time. A build is quiet for longer than that, and the only caller
    // here is the proxy beside this program, on the loopback: a session
    // of its ends when it ends it or the container does.
    let mut sessions = LocalSessionManager::default();
    sessions.session_config.keep_alive = None;
    sessions.session_config.init_timeout = None;
    let mcp = StreamableHttpService::new(|| Ok(Server), Arc::new(sessions), StreamableHttpServerConfig::default());
    let app = axum::Router::new().route("/register", axum::routing::post(register)).nest_service("/mcp", mcp);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", diverge_sdk::container_proxy::inside::port())).await.expect("the port could not be bound");
    axum::serve(listener, app).await.expect("the server stopped unexpectedly");
}

/// What the sandbox asks of the daemon, and nothing else:
///
/// 1. `push` over images, into the daemon's Store on any provider,
///    which is what `push_image` does.
/// 2. `list` over providers, which is what `list_providers` does.
fn permissions() -> Vec<Grant> {
    vec![
        Grant::Images(permission::images::Permission::Over { actions: vec![permission::images::Action::Push], within: Reach::Any }),
        Grant::Providers(permission::providers::Permission::Over { actions: vec![permission::providers::Over::List], within: Reach::Any }),
    ]
}

/// `POST /register`: arguments that are not [`Arguments`] are `400`; a
/// second registration is `409`; otherwise `200`, with [`permissions`].
async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error.to_string() }))))?;
    if REGISTERED.set(request).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // What was persisted is put back from here on, and every tool
    // call waits for it. Not before: the database cannot be reached
    // until this is answered.
    restore::begin();
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions: permissions() })))
}

/// The MCP server.
#[derive(Clone)]
struct Server;

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new(NAME, env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools::all()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if !tools::NAMES.contains(&request.name.as_ref()) {
            return Err(ErrorData::invalid_params(format!("there is no tool named {}", request.name), None));
        }
        Ok(CallToolResponse::from(tools::call(&request.name, request.arguments.unwrap_or_default()).await))
    }
}

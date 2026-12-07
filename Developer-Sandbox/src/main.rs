//! Developer-Sandbox, as a tool container: where Diverge tools and
//! agents are developed, and their images built with `buildah`.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names: `POST
//! /register` once, and the MCP server at `/mcp`. `--schema`, its one
//! argument, prints the JSON Schema of its arguments.
//!
//! For now its tools are hello world: each runs `buildah` once and
//! answers what it said.

mod buildah;

use std::io::Write as _;
use std::sync::{Arc, OnceLock};

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The image's name, as its MCP server states it.
const NAME: &str = "developer-sandbox";

/// Every tool: its name, what it does, and the arguments `buildah` is
/// run with for it.
const TOOLS: [(&str, &str, &[&str]); 2] = [
    ("buildah_version", "The version of `buildah` in the sandbox.", &["--version"]),
    ("buildah_info", "What `buildah` says of itself and of where it runs: its storage, its host and its registries, as JSON.", &["info"]),
];

/// The arguments a Developer-Sandbox tool is made with.
///
/// None. `{}` is the one value; any member is refused, so a misspelled
/// setting is never silently ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {}

/// The parameters of a tool that takes none.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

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

/// `POST /register`: arguments that are not [`Arguments`] are `400`; a
/// second registration is `409`; otherwise `200`, asking for nothing.
async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error.to_string() }))))?;
    if REGISTERED.set(request).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions: Vec::new() })))
}

/// The MCP server.
#[derive(Clone)]
struct Server;

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new(NAME, env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        let schema = Arc::new(serde_json::to_value(schemars::schema_for!(Nothing)).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default());
        Ok(ListToolsResult::with_all_items(TOOLS.iter().map(|(name, description, _)| Tool::new(*name, *description, schema.clone())).collect()))
    }

    /// Every tool takes no parameters and runs `buildah` once. What
    /// `buildah` wrote is the result; that it failed, and why, is the
    /// tool's error result, for the agent to read.
    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        let Some((_, _, arguments)) = TOOLS.iter().find(|(name, _, _)| *name == request.name) else {
            return Err(ErrorData::invalid_params(format!("there is no tool named {}", request.name), None));
        };
        if let Err(error) = serde_json::from_value::<Nothing>(Value::Object(request.arguments.unwrap_or_default())) {
            return Ok(CallToolResponse::from(CallToolResult::error(vec![ContentBlock::text(format!("the parameters are not what this tool takes: {error}"))])));
        }
        Ok(CallToolResponse::from(match buildah::run(arguments).await {
            Ok(said) => CallToolResult::success(vec![ContentBlock::text(said)]),
            Err(why) => CallToolResult::error(vec![ContentBlock::text(why)]),
        }))
    }
}

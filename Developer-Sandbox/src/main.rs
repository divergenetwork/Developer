//! Developer-Sandbox, as a tool container: where Diverge tools and
//! agents are developed, and their images built with `buildah`.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names: `POST
//! /register` once, and the MCP server at `/mcp`. `--schema`, its one
//! argument, prints the JSON Schema of its arguments.
//!
//! Its tools run any command in it, `buildah`, and push what it built
//! to the daemon: see [`tools`]. Its image has `git` and `gh` too,
//! which an agent runs by the `bash` tool, signed in as the GitHub
//! accounts of the Developer tool the sandbox was made with: see
//! [`github`].

mod api;
mod archive;
mod bash;
mod build;
mod buildah;
mod cache;
mod developer;
mod export;
mod github;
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
use diverge_sdk::shared::permission::{self, Grant, Reach, standalone_tools};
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
/// Both are optional, and `{}` is a sandbox with no GitHub accounts.
/// Any other member is refused, so a misspelled setting is never
/// silently ignored.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// The template id of the Developer tool whose GitHub accounts
    /// this sandbox works as: 64 lowercase hexadecimal characters. A
    /// Developer tool is made with a namespace, so its template's id
    /// names the namespace too. The sandbox asks that tool for its
    /// accounts at every start, and signs `gh` and `git` in as them.
    /// Absent, the sandbox has no GitHub accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(r"^[0-9a-f]{64}$"))]
    pub developer_template: Option<String>,
    /// Which tool of that template: its number among the tools made
    /// from it, as the daemon lists it. Absent, `0`, the first. It is
    /// given only with `developer_template`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub developer_index: Option<u64>,
}

impl Arguments {
    /// What is wrong with the arguments as they are written, or `None`
    /// where nothing is.
    fn refused(&self) -> Option<String> {
        match (&self.developer_template, self.developer_index) {
            (Some(template), _) if template.len() != 64 || !template.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) => Some(format!("`developer_template` is a template's id, 64 lowercase hexadecimal characters, and {template:?} is not")),
            (None, Some(_)) => Some("`developer_index` is given only with `developer_template`, which it numbers a tool of".to_string()),
            _ => None,
        }
    }

    /// The Developer tool the sandbox was made with: its template's id
    /// and its number, where there is one.
    fn developer(&self) -> Option<(String, u64)> {
        self.developer_template.clone().map(|template| (template, self.developer_index.unwrap_or(0)))
    }
}

/// The one registration, and its arguments as they were read.
static REGISTERED: OnceLock<(Request, Arguments)> = OnceLock::new();

/// The Developer tool this sandbox was made with, where it was made
/// with one: its template's id, and its number. None before the
/// sandbox is registered.
pub fn developer() -> Option<(String, u64)> {
    REGISTERED.get().and_then(|(_, arguments)| arguments.developer())
}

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
    let app = axum::Router::new().route("/register", axum::routing::post(register)).nest_service("/mcp", mcp).merge(api::routes(Arc::new(export::Exports::default())));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", diverge_sdk::container_proxy::inside::port())).await.expect("the port could not be bound");
    axum::serve(listener, app).await.expect("the server stopped unexpectedly");
}

/// What the sandbox asks of the daemon, and nothing else:
///
/// 1. `push` over images, into the daemon's Store on any provider,
///    which is what `push_image` does.
/// 2. `list` over providers, which is what `list_providers` does.
/// 3. `api` over the one Developer tool it was made with, and no
///    other tool, which is how it has its GitHub accounts. A sandbox
///    made with none asks for no such thing.
fn permissions(arguments: &Arguments) -> Vec<Grant> {
    let mut permissions = vec![
        Grant::Images(permission::images::Permission::Over { actions: vec![permission::images::Action::Push], within: Reach::Any }),
        Grant::Providers(permission::providers::Permission::Over { actions: vec![permission::providers::Over::List], within: Reach::Any }),
    ];
    if let Some((template, index)) = arguments.developer() {
        permissions.push(Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Api], within: standalone_tools::Within::Tools(vec![standalone_tools::Key { template, index }]) }));
    }
    permissions
}

/// `POST /register`: arguments that are not [`Arguments`] are `400`; a
/// second registration is `409`; otherwise `200`, with [`permissions`].
async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| error.to_string()).and_then(|arguments| arguments.refused().map_or(Ok(arguments), Err)).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error }))))?;
    let permissions = permissions(&arguments);
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // What was persisted is put back from here on, and `gh` and `git`
    // signed in, and every tool call waits for both. Not before:
    // neither the database nor the daemon can be reached until this is
    // answered.
    restore::begin();
    github::begin();
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions })))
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
        // It serves an API: the Developer tool it was made with pushes its images over it.
        assert_eq!(document["api"], true);
        assert_eq!(document["schema"], serde_json::to_value(schemars::schema_for!(Arguments)).expect("the schema is JSON"));
    }

    #[test]
    fn the_arguments_are_read() {
        let template = "ab".repeat(32);
        // None: a sandbox with no GitHub accounts.
        let none: Arguments = serde_json::from_str("{}").expect("no member is required");
        assert_eq!((none.refused(), none.developer()), (None, None));
        // The template alone is its first tool.
        let first: Arguments = serde_json::from_value(json!({ "developer_template": template })).expect("the template alone");
        assert_eq!((first.refused(), first.developer()), (None, Some((template.clone(), 0))));
        let third: Arguments = serde_json::from_value(json!({ "developer_template": template, "developer_index": 2 })).expect("with an index");
        assert_eq!(third.developer(), Some((template.clone(), 2)));
        // What is no template's id, an index of nothing, and any other member.
        for template in ["", "abc", &"AB".repeat(32), &"ab".repeat(33), &"zz".repeat(32)] {
            assert!(Arguments { developer_template: Some(template.to_string()), developer_index: None }.refused().is_some(), "{template}");
        }
        assert!(Arguments { developer_template: None, developer_index: Some(0) }.refused().is_some());
        assert!(serde_json::from_value::<Arguments>(json!({ "namespace": "my-team" })).is_err());
    }

    #[test]
    fn the_sandbox_asks_for_the_one_developer_tool_and_no_other() {
        let template = "ab".repeat(32);
        let asked = |arguments: &Arguments| serde_json::to_value(permissions(arguments)).expect("JSON");
        // With none, nothing of any tool is asked for.
        let none = asked(&Arguments::default());
        assert_eq!(none.as_array().map(Vec::len), Some(2));
        assert_eq!(none[0], json!({ "images": { "actions": ["push"], "within": "any" } }));
        assert!(!none.to_string().contains("standalone_tools"), "{none}");
        // With one, `api` over exactly it.
        let one = asked(&Arguments { developer_template: Some(template.clone()), developer_index: Some(3) });
        assert_eq!(one[2], json!({ "standalone_tools": { "actions": ["api"], "within": { "tools": [{ "template": template, "index": 3 }] } } }));
    }
}

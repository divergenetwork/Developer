//! Developer-Sandbox, as a tool container: where Diverge tools and
//! agents are developed, and their images built with `buildah`.
//!
//! The program is an HTTP server on the container's loopback, at the
//! port [`diverge_sdk::container_proxy::inside::port()`] names: `POST
//! /register` once, and the MCP server at `/mcp`. `--schema`, its one
//! argument, prints the JSON Schema of its arguments.
//!
//! Its tools run any command in it, `buildah`, and push what it built
//! to the civilization: see [`tools`]. Its image has `git` and `gh` too,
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
mod restore;
mod scaffold;
mod tools;

use std::io::Write as _;
use std::sync::{Arc, OnceLock};

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::civilization::key;
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{self, Grant, agents};
use rmcp::model::{CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The image's name, as its document states it.
const NAME: &str = "developer-sandbox";

/// How long a sandbox's name is at most, in characters.
const LONGEST: usize = 24;

/// A sandbox's name, and the Developer tool it works through.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// The sandbox's name: 1 to 24 lowercase letters and digits, with
    /// single dashes between them, as `main` or `api-v2`. An agent
    /// sees this sandbox's tools as `sandbox-<name>_<tool>`, which is
    /// how it tells one sandbox from another.
    #[schemars(length(min = 1, max = 24), pattern(r"^[a-z0-9]+(-[a-z0-9]+)*$"))]
    pub name: String,
    /// The template id of the Developer tool whose GitHub accounts
    /// this sandbox works as: 64 lowercase hexadecimal characters. It
    /// is the Developer tool of the agent the sandbox is of. Absent,
    /// the sandbox has no GitHub accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(r"^[0-9a-f]{64}$"))]
    pub developer_template: Option<String>,
}

/// Whether `name` is a sandbox's name: lowercase letters and digits,
/// in runs joined by single dashes, 24 characters at most. The rules:
///
/// 1. **It is what the civilization would make of it.** An agent sees a
///    tool's MCP tools under its server's name, lowercased, with every
///    other character made a dash and runs of dashes made one. A name
///    that is so already is seen exactly as it was given, so no two
///    names are ever seen alike.
/// 2. **It has no underscore.** The civilization reads a tool's name up to
///    its first underscore as the server's.
/// 3. **It leaves room.** With `sandbox-` before it and the longest of
///    this image's tools after, a tool's whole name stays under the
///    64 characters some models take.
pub fn named(name: &str) -> bool {
    !name.is_empty() && name.len() <= LONGEST && name.split('-').all(|run| !run.is_empty() && run.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()))
}

/// The name the MCP server of the sandbox named `name` gives itself,
/// which is the prefix an agent sees its tools under.
pub fn server_name(name: &str) -> String {
    format!("sandbox-{name}")
}

impl Arguments {
    /// What is wrong with the arguments as they are written, or `None`
    /// where nothing is.
    fn refused(&self) -> Option<String> {
        if !named(&self.name) {
            return Some(format!("`name` is 1 to {LONGEST} lowercase letters and digits, with single dashes between them, as `main` or `api-v2`, and {:?} is not", self.name));
        }
        match &self.developer_template {
            Some(template) if template.len() != 64 || !template.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')) => Some(format!("`developer_template` is a template's id, 64 lowercase hexadecimal characters, and {template:?} is not")),
            _ => None,
        }
    }
}

/// The Developer tool a sandbox works through: its template, and the
/// agent that owns it, which is the agent the sandbox is of. A
/// Developer tool and its sandboxes are one agent's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Developer {
    /// Its template, by id.
    pub template: String,
    /// The agent that owns it: that agent's template, by id.
    pub agent: String,
    /// And that agent's number among the agents of its template.
    pub index: u64,
}

/// The Developer tool of `arguments`, for a sandbox that `which` says
/// is whose: none where it was made with no `developer_template`, or
/// is no agent's own.
fn developer_of(arguments: &Arguments, which: &Which) -> Option<Developer> {
    match (&arguments.developer_template, which) {
        (Some(template), Which::Owner(key::Owner::Agent(agent))) => Some(Developer { template: template.clone(), agent: agent.template.clone(), index: agent.index }),
        _ => None,
    }
}

/// The one registration, and its arguments as they were read.
static REGISTERED: OnceLock<(Request, Arguments)> = OnceLock::new();

/// The Developer tool this sandbox was made with, where it was made
/// with one. None before the sandbox is registered.
pub fn developer() -> Option<Developer> {
    REGISTERED.get().and_then(|(request, arguments)| developer_of(arguments, &request.which))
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

/// What the sandbox asks of the civilization, and nothing else:
///
/// `api` over the one Developer tool it was made with, and no other
/// tool, which is how it has its GitHub accounts. A sandbox made with
/// none asks for nothing at all.
///
/// It asks for nothing over images or providers: an image built here
/// is pushed by that Developer tool, which has it from the sandbox's
/// own API. See [`api`].
fn permissions(developer: Option<Developer>) -> Vec<Grant> {
    let mut permissions = Vec::new();
    if let Some(Developer { template, agent, index }) = developer {
        let own = permission::tools::Key { template, owner: permission::tools::Owner::Agent(agents::Key { template: agent, index }) };
        permissions.push(Grant::Tools(permission::tools::Permission::Over { actions: vec![permission::tools::Over::Api], within: permission::tools::Within::Tools(vec![own]) }));
    }
    permissions
}

/// `POST /register`: arguments that are not [`Arguments`] are `400`; a
/// second registration is `409`; otherwise `200`, with [`permissions`].
async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| error.to_string()).and_then(|arguments| arguments.refused().map_or(Ok(arguments), Err)).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error }))))?;
    let permissions = permissions(developer_of(&arguments, &request.which));
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // What was persisted is put back from here on, and `gh` and `git`
    // signed in, and every tool call waits for both. Not before:
    // neither the database nor the civilization can be reached until this is
    // answered.
    restore::begin();
    github::begin();
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions })))
}

/// The MCP server.
#[derive(Clone)]
struct Server;

impl ServerHandler for Server {
    /// The server names itself after its sandbox, `sandbox-<name>`,
    /// which is what an agent sees its tools under. The proxy asks its
    /// name once the sandbox is registered; asked before, it has no
    /// name of its own yet, and says the image's.
    fn get_info(&self) -> ServerConfig {
        let name = REGISTERED.get().map_or_else(|| NAME.to_string(), |(_, arguments)| server_name(&arguments.name));
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new(name, env!("CARGO_PKG_VERSION")))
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
        // The name alone: a sandbox with no GitHub accounts.
        let alone: Arguments = serde_json::from_value(json!({ "name": "main" })).expect("the name alone");
        assert_eq!((alone.refused(), alone.developer_template.clone()), (None, None));
        let with: Arguments = serde_json::from_value(json!({ "name": "api-v2", "developer_template": template })).expect("with a Developer tool");
        assert_eq!(with.refused(), None);
        // A name is required, and no other member is taken: a Developer tool is one agent's, and is not numbered.
        assert!(serde_json::from_str::<Arguments>("{}").is_err());
        assert!(serde_json::from_value::<Arguments>(json!({ "name": "main", "developer_index": 0 })).is_err());
        assert!(serde_json::from_value::<Arguments>(json!({ "name": "main", "namespace": "my-team" })).is_err());
        // What is no template's id.
        for template in ["", "abc", &"AB".repeat(32), &"ab".repeat(33), &"zz".repeat(32)] {
            assert!(Arguments { name: "main".to_string(), developer_template: Some(template.to_string()) }.refused().is_some(), "{template}");
        }
    }

    #[test]
    fn a_name_is_what_an_agent_sees_it_as() {
        for name in ["main", "api-v2", "build1", "a", "0", &"a".repeat(24), "a-b-c"] {
            assert!(named(name), "{name}");
            assert!(Arguments { name: name.to_string(), developer_template: None }.refused().is_none(), "{name}");
        }
        for name in ["", "Main", "my_box", "a.b", "-x", "x-", "a--b", "a b", "é", &"a".repeat(25)] {
            assert!(!named(name), "{name}");
            assert!(Arguments { name: name.to_string(), developer_template: None }.refused().is_some_and(|why| why.contains("`name`")), "{name}");
        }
        // The server's name is the prefix, and with the longest tool of the image it stays under 64 characters.
        assert_eq!(server_name("main"), "sandbox-main");
        let longest = tools::NAMES.iter().map(|tool| tool.len()).max().expect("a tool");
        assert!(server_name(&"a".repeat(LONGEST)).len() + 1 + longest < 64);
        // The schema says the same rule the program holds.
        let schema = serde_json::to_value(schemars::schema_for!(Arguments)).expect("the schema is JSON");
        assert_eq!((schema["properties"]["name"]["pattern"].clone(), schema["properties"]["name"]["maxLength"].clone(), schema["required"].clone()), (json!("^[a-z0-9]+(-[a-z0-9]+)*$"), json!(24), json!(["name"])));
    }

    #[test]
    fn the_sandbox_asks_for_the_one_developer_tool_and_no_other() {
        let template = "ab".repeat(32);
        let asked = |developer| serde_json::to_value(permissions(developer)).expect("JSON");
        // With none, nothing is asked for at all: not of any tool, and not over images or providers.
        assert_eq!(asked(None), json!([]));
        // With one, `api` over exactly it: the Developer tool of the agent the sandbox is of.
        let own: Which = serde_json::from_value(json!({ "owner": { "agent": { "template": "9f2c", "index": 3 } } })).expect("an agent's own");
        let arguments = Arguments { name: "main".to_string(), developer_template: Some(template.clone()) };
        let developer = developer_of(&arguments, &own);
        assert_eq!(developer, Some(Developer { template: template.clone(), agent: "9f2c".to_string(), index: 3 }));
        assert_eq!(asked(developer), json!([{ "tools": { "actions": ["api"], "within": { "tools": [{ "template": template, "owner": { "agent": { "template": "9f2c", "index": 3 } } }] } } }]));
        // Made with no Developer tool, it has none.
        assert_eq!(developer_of(&Arguments { name: "main".to_string(), developer_template: None }, &own), None);
    }
}

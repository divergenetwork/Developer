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
mod runtime;
mod scaffold;
mod tools;

use std::io::Write as _;
use std::sync::Arc;

use axum::Json;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::shared::mcp::attestation::{self, Caller};
use rmcp::model::{CallToolRequestParams, CallToolResponse, Implementation, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{ErrorData, RoleServer, ServerHandler};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::OnceCell;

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
    /// The Developer tool that deployed this sandbox: the sandbox works
    /// as its GitHub accounts, and only it can push the images built
    /// here. Absent, the sandbox has neither.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub developer: Option<Developer>,
}

/// The Developer tool a sandbox works through. A Developer tool is one
/// agent's, so it is named by its template and that agent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Developer {
    /// The Developer tool's template id.
    #[schemars(pattern(r"^[0-9a-f]{64}$"))]
    pub template: String,
    /// The agent whose tool it is.
    pub agent: Agent,
}

/// An agent, by its template and its number among that template's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    /// The agent's template id.
    #[schemars(pattern(r"^[0-9a-f]{64}$"))]
    pub template: String,
    /// The agent's index among the agents of that template.
    pub index: u64,
}

/// Whether `id` is a template's id as it is written: 64 lowercase
/// hexadecimal characters.
fn template_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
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
        let developer = self.developer.as_ref()?;
        [("developer.template", &developer.template), ("developer.agent.template", &developer.agent.template)].into_iter().find(|(_, id)| !template_id(id)).map(|(name, id)| format!("`{name}` is a template's id, 64 lowercase hexadecimal characters, and {id:?} is not"))
    }
}

/// The sandbox's arguments, once it is registered, and never changed.
static REGISTERED: OnceCell<Arguments> = OnceCell::const_new();

/// The sandbox's name, once it is registered.
pub fn name() -> Option<&'static str> {
    REGISTERED.get().map(|arguments| arguments.name.as_str())
}

/// The Developer tool this sandbox was made with, where it was made
/// with one. None before the sandbox is registered.
pub fn developer() -> Option<&'static Developer> {
    REGISTERED.get().and_then(|arguments| arguments.developer.as_ref())
}

fn main() {
    // Called as the runtime: what `buildah` runs a step by, and nothing else.
    #[cfg(target_os = "linux")]
    if std::env::args_os().next().is_some_and(|called| std::path::Path::new(&called).file_name() == Some(std::ffi::OsStr::new(runtime::CALLED))) {
        std::process::exit(runtime::main(std::env::args().skip(1)));
    }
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
    let mcp = StreamableHttpService::new(|| Ok(Server), Arc::new(sessions), StreamableHttpServerConfig::default().with_max_request_body_bytes(usize::MAX));
    // No limit on a request, at the MCP server above or here: the
    // civilization's own, 64 MiB for each message, is the only one.
    let app = axum::Router::new().route("/register", axum::routing::post(register)).merge(api::routes(Arc::new(export::Exports::default()))).layer(DefaultBodyLimit::disable()).nest_service("/mcp", mcp);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", diverge_sdk::container_proxy::inside::port())).await.expect("the port could not be bound");
    axum::serve(listener, app).await.expect("the server stopped unexpectedly");
}

/// `POST /register`: arguments that are not [`Arguments`] are `400`; a
/// second registration is `409`; otherwise `204`.
async fn register(Json(request): Json<Request>) -> Result<StatusCode, (StatusCode, Json<Value>)> {
    let arguments = serde_json::from_value::<Arguments>(request.arguments).map_err(|error| error.to_string()).and_then(|arguments| arguments.refused().map_or(Ok(arguments), Err)).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error }))))?;
    if REGISTERED.set(arguments).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // What was persisted is put back from here on, and `gh` and `git`
    // signed in, and every tool call waits for both. Not before:
    // neither the database nor the civilization can be reached until this is
    // answered.
    restore::begin();
    github::begin();
    Ok(StatusCode::NO_CONTENT)
}

/// The agent that is calling, by the `_meta` the civilization stamped, or
/// `None` where the caller is none. rmcp moves a request's `_meta` into
/// the context before the handler runs, unless only the request has it.
fn caller(request: &CallToolRequestParams, context: &RequestContext<RoleServer>) -> Option<Agent> {
    let stamped = [Some(&context.meta.0), request.meta.as_ref().map(|meta| &meta.0)].into_iter().flatten().find(|meta| meta.0.contains_key(diverge_sdk::shared::mcp::KEY))?;
    match attestation::request(stamped) {
        Ok(Caller::Agent(agent)) => Some(Agent { template: agent.key.template, index: agent.key.index }),
        _ => None,
    }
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
        let name = name().map_or_else(|| NAME.to_string(), server_name);
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new(name, env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(tools::all()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if !tools::NAMES.contains(&request.name.as_ref()) {
            return Err(ErrorData::invalid_params(format!("there is no tool named {}", request.name), None));
        }
        let caller = caller(&request, &context);
        Ok(CallToolResponse::from(tools::call(&request.name, request.arguments.unwrap_or_default(), caller.as_ref()).await))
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
        let (developer, agent) = ("ab".repeat(32), "cd".repeat(32));
        // The name alone: a sandbox with no GitHub accounts.
        let alone: Arguments = serde_json::from_value(json!({ "name": "main" })).expect("the name alone");
        assert_eq!((alone.refused(), alone.developer.clone()), (None, None));
        let written = json!({ "name": "api-v2", "developer": { "template": developer, "agent": { "template": agent, "index": 3 } } });
        let with: Arguments = serde_json::from_value(written.clone()).expect("with a Developer tool");
        assert_eq!((with.refused(), with.developer.clone()), (None, Some(Developer { template: developer.clone(), agent: Agent { template: agent.clone(), index: 3 } })));
        // The Developer tool writes what this reads, member for member.
        assert_eq!(serde_json::to_value(&with).expect("JSON"), written);
        // A name is required, a Developer tool is whole, and no other member is taken.
        for wrong in [
            json!({}),
            json!({ "name": "main", "developer_template": developer }),
            json!({ "name": "main", "developer": { "template": developer } }),
            json!({ "name": "main", "developer": { "template": developer, "agent": { "template": agent } } }),
            json!({ "name": "main", "developer": { "template": developer, "agent": { "template": agent, "index": -1 } } }),
            json!({ "name": "main", "developer": { "template": developer, "agent": { "template": agent, "index": 0, "name": "x" } } }),
            json!({ "name": "main", "namespace": "my-team" }),
        ] {
            assert!(serde_json::from_value::<Arguments>(wrong.clone()).is_err(), "{wrong}");
        }
        // What is no template's id, in either place.
        for id in ["", "abc", &"AB".repeat(32), &"ab".repeat(33), &"zz".repeat(32)] {
            let with = |developer: &str, agent: &str| Arguments { name: "main".to_string(), developer: Some(Developer { template: developer.to_string(), agent: Agent { template: agent.to_string(), index: 0 } }) }.refused().unwrap_or_default();
            assert!(with(id, &agent).contains("`developer.template`"), "{id}");
            assert!(with(&developer, id).contains("`developer.agent.template`"), "{id}");
        }
    }

    #[test]
    fn a_name_is_what_an_agent_sees_it_as() {
        for name in ["main", "api-v2", "build1", "a", "0", &"a".repeat(24), "a-b-c"] {
            assert!(named(name), "{name}");
            assert!(Arguments { name: name.to_string(), developer: None }.refused().is_none(), "{name}");
        }
        for name in ["", "Main", "my_box", "a.b", "-x", "x-", "a--b", "a b", "é", &"a".repeat(25)] {
            assert!(!named(name), "{name}");
            assert!(Arguments { name: name.to_string(), developer: None }.refused().is_some_and(|why| why.contains("`name`")), "{name}");
        }
        // The server's name is the prefix, and with the longest tool of the image it stays under 64 characters.
        assert_eq!(server_name("main"), "sandbox-main");
        let longest = tools::NAMES.iter().map(|tool| tool.len()).max().expect("a tool");
        assert!(server_name(&"a".repeat(LONGEST)).len() + 1 + longest < 64);
        // The schema says the same rule the program holds.
        let schema = serde_json::to_value(schemars::schema_for!(Arguments)).expect("the schema is JSON");
        assert_eq!((schema["properties"]["name"]["pattern"].clone(), schema["properties"]["name"]["maxLength"].clone(), schema["required"].clone()), (json!("^[a-z0-9]+(-[a-z0-9]+)*$"), json!(24), json!(["name"])));
    }
}

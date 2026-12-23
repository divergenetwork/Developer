//! The MCP server at `/mcp`: the tools an agent calls.
//!
//! To add a tool: a parameters type, an entry in [`NAMES`] and in
//! [`all`], and an arm in [`call`].

use std::sync::Arc;

use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListToolsResult, MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::state::Shared;
use crate::{NAME, caller, civilization};

/// The parameters of a tool that takes none.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// `hello`'s parameters.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    /// Who to greet. Absent, the world.
    #[serde(default)]
    pub name: Option<String>,
}

/// Every tool's name, in the order they are listed.
pub const NAMES: [&str; 3] = ["hello", "greetings", "civilization_version"];

/// Every tool, as `tools/list` states them.
///
/// A description is what an agent reads to decide whether to call the
/// tool and how: say what it does, what it answers and what it keeps.
pub fn all() -> Vec<Tool> {
    vec![
        tool::<Hello>("hello", "Greet someone, and keep the greeting. Answers the greeting as it was kept: `id`, `said` and `greeter`, who asked for it."),
        tool::<Nothing>("greetings", "The latest greetings kept, the newest first, as `greetings`: each with `id`, `said` and `greeter`."),
        tool::<Nothing>("civilization_version", "The version of the Diverge civilization this tool runs under."),
    ]
}

/// Call the tool `name` with `arguments`, for the caller `meta`
/// attests. A tool's own failure is its error result, for the agent to
/// read.
async fn call(state: &Shared, name: &str, arguments: JsonObject, meta: &MetaObject) -> CallToolResult {
    let outcome = async {
        Ok(match name {
            "hello" => {
                let hello: Hello = parameters(arguments)?;
                let greeter = caller::of_call(meta)?;
                json!(state.greet(hello.name.as_deref(), &greeter).await?)
            }
            "greetings" => {
                parameters::<Nothing>(arguments)?;
                json!({ "greetings": state.store.latest(&state.client).await? })
            }
            "civilization_version" => {
                parameters::<Nothing>(arguments)?;
                Value::String(civilization::version(&state.client).await?)
            }
            _ => return Err(format!("there is no tool named {name}")),
        })
    }
    .await;
    match outcome {
        Ok(Value::String(said)) => CallToolResult::success(vec![ContentBlock::text(said)]),
        Ok(value) => CallToolResult::structured(value),
        Err(why) => CallToolResult::error(vec![ContentBlock::text(why)]),
    }
}

/// A tool, its input schema the JSON Schema of its parameters.
fn tool<P: JsonSchema>(name: &'static str, description: &'static str) -> Tool {
    let schema = serde_json::to_value(schemars::schema_for!(P)).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Tool::new(name, description, Arc::new(schema))
}

/// The call's arguments, read as the tool's parameters.
fn parameters<P: DeserializeOwned>(arguments: JsonObject) -> Result<P, String> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| format!("the parameters are not what this tool takes: {error}"))
}

/// The MCP server: one for each session the proxy opens, all sharing
/// the container's state.
#[derive(Clone)]
pub struct Server(pub Shared);

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new(NAME, env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(all()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if !NAMES.contains(&request.name.as_ref()) {
            return Err(ErrorData::invalid_params(format!("there is no tool named {}", request.name), None));
        }
        // rmcp moves a request's `_meta` into the context; the caller
        // the civilization attested is read from whichever of the two has it.
        let attested = |meta: &MetaObject| meta.0.contains_key(diverge_sdk::shared::mcp::KEY);
        let meta = match request.meta.as_ref() {
            Some(meta) if !attested(&context.meta) && attested(meta) => meta,
            _ => &context.meta,
        };
        Ok(CallToolResponse::from(call(&self.0, &request.name, request.arguments.clone().unwrap_or_default(), meta).await))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_tool() {
        assert_eq!(all().iter().map(|tool| tool.name.as_ref()).collect::<Vec<_>>(), NAMES);
    }
}

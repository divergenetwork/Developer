//! The MCP server at `/mcp`: the tools an agent calls.
//!
//! To add a tool: a parameters type, an entry in [`NAMES`] and in
//! [`all`], and an arm in [`call`].

use std::sync::Arc;

use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::page::{self, Asked};
use crate::state::Shared;
use crate::{NAME, register, sign_in};

/// `list_github_accounts`' parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Accounts {
    /// List only the accounts after this one, by `login`. The last
    /// `login` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the accounts before this one, by `login`. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// `remove_github_account`'s parameters.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Remove {
    /// The account's login at GitHub, as `list_github_accounts` gives
    /// it.
    pub login: String,
}

/// Every tool's name, in the order they are listed.
pub const NAMES: [&str; 3] = ["list_github_accounts", "add_github_account", "remove_github_account"];

/// Every tool, as `tools/list` states them.
pub fn all() -> Vec<Tool> {
    vec![
        tool::<Accounts>(
            "list_github_accounts",
            "The GitHub accounts this tool keeps for its namespace, as `accounts`, sorted by `login`: each with `login`, which names it; `id`, its id at GitHub, which never changes; `scopes`, what its token may do; and `added`, when it was signed in here. No token is ever answered. \
             `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `login` answered. `before` asks for the page that ends just before one. \
             They are the accounts of this tool's namespace: every Developer tool made with the same namespace keeps the same ones, and one made with another keeps none of them.",
        ),
        tool::<sign_in::Add>(
            "add_github_account",
            "Add a GitHub account, which a person signs in. The tool asks GitHub for a code and puts a request to `recipients`, or to everyone where none is named, that gives the page to open and the code to enter there. It then waits until somebody has signed in, and withdraws the request. \
             `recipients` may name accounts, agents, standalone tools and dependency tools, by name or by tag, more than one of each. `timeout_seconds` is how long to wait: absent, and at most, for as long as the code is good, about fifteen minutes. \
             The account added is the one of whoever signs in. Its token may reach its repositories, organizations, gists and workflows, as the GitHub CLI's does. Answers `login`, `id` and `scopes`. An account signed in again replaces what was kept of it. \
             A sign-in that is denied, that nobody makes in time, or whose request would go to nobody, is this tool's error, and nothing is kept.",
        ),
        tool::<Remove>(
            "remove_github_account",
            "Forget a GitHub account this tool keeps, by its `login` as `list_github_accounts` gives it. Answers `removed`, false where no such account was kept. \
             Its token is deleted here and revoked nowhere: at GitHub it is good until its owner revokes it there, under the applications they have authorized. It cannot be undone: the account is signed in again to have it back.",
        ),
    ]
}

/// Call the tool `name` with `arguments`. A tool's own failure is its
/// error result, for the agent to read.
async fn call(state: &Shared, name: &str, arguments: JsonObject) -> CallToolResult {
    let outcome: Result<Value, String> = async {
        Ok(match name {
            "list_github_accounts" => {
                let asked: Accounts = parameters(arguments)?;
                let asked = Asked { after: asked.after.as_deref(), before: asked.before.as_deref(), count: asked.count };
                let (accounts, more_before, more_after) = state.store.list(&state.client, register::namespace()?, asked).await?;
                page::answered("accounts", accounts.iter().map(|account| json!(account)).collect(), more_before, more_after)
            }
            "add_github_account" => sign_in::add(state, parameters(arguments)?).await?,
            "remove_github_account" => {
                let remove: Remove = parameters(arguments)?;
                if remove.login.trim().is_empty() {
                    return Err("`login` is an account's login at GitHub, and is not empty".to_string());
                }
                json!({ "removed": state.store.remove(&state.client, register::namespace()?, remove.login.trim()).await? })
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

    async fn call_tool(&self, request: CallToolRequestParams, _context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if !NAMES.contains(&request.name.as_ref()) {
            return Err(ErrorData::invalid_params(format!("there is no tool named {}", request.name), None));
        }
        Ok(CallToolResponse::from(call(&self.0, &request.name, request.arguments.unwrap_or_default()).await))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_tool_and_no_description_breaks_a_line() {
        let tools = all();
        assert_eq!(tools.iter().map(|tool| tool.name.as_ref()).collect::<Vec<_>>(), NAMES);
        for tool in &tools {
            let description = tool.description.as_deref().unwrap_or_default();
            assert!(!description.is_empty() && !description.contains('\n') && !description.contains("  "), "{}: {description:?}", tool.name);
        }
    }

}

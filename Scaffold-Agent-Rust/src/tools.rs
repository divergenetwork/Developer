//! The tools the agent is served: the ones attached to it, and the
//! ones it depends on.
//!
//! The proxy beside the program is one MCP server that serves them
//! all. Each tool's name carries a prefix that says which tool serves
//! it, as `memory_remember` does.

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::provider::endpoints::containers::agents::run::server::response::{AgenticLoopChunk, AssistantToolCallChunk, ToolResponseChunk};
use rmcp::model::CallToolRequestParams;

/// The name of every tool the agent is served, in the proxy's order.
pub async fn names(client: &Client) -> Result<Vec<String>, String> {
    let peer = client.mcp_peer().await.map_err(|error| format!("the tools could not be reached: {error}"))?;
    let tools = peer.list_all_tools().await.map_err(|error| format!("the tools could not be listed: {error}"))?;
    Ok(tools.into_iter().map(|tool| tool.name.into_owned()).collect())
}

/// Call the tool `name` with `arguments`, which is JSON text or
/// nothing, and answer the two chunks a call is in a run: the call,
/// as the agent made it, and the tool's response. `id` ties the two.
///
/// A tool that refuses, or fails, answers so in its response, which is
/// a chunk like any other. An error here is a call that could not be
/// made at all, and then only the call chunk was said.
pub async fn call(client: &Client, id: &str, name: &str, arguments: Option<&str>) -> (AgenticLoopChunk, Result<AgenticLoopChunk, String>) {
    let called = AgenticLoopChunk::AssistantToolCall(AssistantToolCallChunk { r#type: Default::default(), parent_tool_call_id: None, id: id.to_string(), meta: None, name: name.to_string(), arguments: arguments.map(str::to_string) });
    let mut parameters = CallToolRequestParams::new(name.to_string());
    // Arguments that are not a JSON object are sent as none; the
    // tool's refusal comes back as its response.
    parameters.arguments = arguments.and_then(|arguments| serde_json::from_str(arguments).ok());
    let response = client
        .mcp_call_tool(parameters)
        .await
        .map(|result| AgenticLoopChunk::ToolResponse(ToolResponseChunk { r#type: Default::default(), parent_tool_call_id: None, id: id.to_string(), inner: result }))
        .map_err(|error| format!("the tool {name} could not be called: {error}"));
    (called, response)
}

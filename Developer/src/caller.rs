//! Who is calling a tool: the civilization's word for it.
//!
//! The civilization stamps every MCP request it routes with its caller, in
//! the request's `_meta`, and writes over whatever was there: an agent
//! cannot say it is another. A sandbox is the agent's that deployed
//! it, and this is where that agent is read.

use diverge_sdk::shared::mcp::attestation::{self, Caller};
use rmcp::model::{CallToolRequestParams, MetaObject};
use rmcp::RoleServer;
use rmcp::service::RequestContext;

use crate::sandboxes::Owner;

/// The `_meta` the civilization stamped, of a call and its context. rmcp
/// moves a request's `_meta` into the context before the handler
/// runs, so that is where it is, unless only the request has it.
pub fn meta<'a>(request: &'a CallToolRequestParams, context: &'a RequestContext<RoleServer>) -> &'a MetaObject {
    let stamped = |meta: &MetaObject| meta.0.contains_key(diverge_sdk::shared::mcp::KEY);
    match request.meta.as_ref() {
        Some(meta) if !stamped(&context.meta.0) && stamped(&meta.0) => &meta.0,
        _ => &context.meta.0,
    }
}

/// The agent that is calling, by its template and its number, or why
/// the caller is none: a sandbox is attached to an agent, and a person
/// or a tool that calls is none to attach to.
pub fn agent(meta: &MetaObject) -> Result<Owner, String> {
    match attestation::request(meta) {
        Ok(Caller::Agent(agent)) => Ok(Owner { template: agent.key.template, index: agent.key.index }),
        Ok(_) => Err("a sandbox is an agent's: this tool is called by the agent the sandbox is for, and the caller is no agent".to_string()),
        Err(error) => Err(format!("the civilization did not say who is calling, so there is no agent to deploy a sandbox for: {error}")),
    }
}

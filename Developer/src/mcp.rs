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

use crate::page::{self, Asked};
use crate::state::Shared;
use crate::{NAME, caller, databases, delete, deploy, exec, http, image, images, instances, logs, merge, message, providers, push, register, registry, requests, sign_in, templates, tools, usage};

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
pub const NAMES: [&str; 55] = ["deploy_sandbox", "list_sandboxes", "delete_sandbox", "list_providers", "push_image", "list_images", "merge_images", "delete_image", "list_registry_accounts", "list_registry_repositories", "create_registry_repository", "set_registry_repository_visibility", "add_registry_publisher", "list_github_accounts", "add_github_account", "remove_github_account", "create_agent_template", "get_agent_template", "list_agent_templates", "delete_agent_template", "create_tool_template", "get_tool_template", "list_tool_templates", "delete_tool_template", "create_agent_instance", "get_agent_instance", "list_agent_instances", "delete_agent_instance", "get_agent_instance_self", "add_tool", "remove_tool", "delete_tool", "get_tool", "list_tools", "get_tool_developer", "exec", "api_request", "frontend_request", "logs", "get_image_info", "get_image_readme", "get_image_schema", "message_agent_chat", "message_agent_structured_decision", "list_databases", "query_database", "delete_database", "list_requests", "wait_request", "answer_request", "start_usage_tracker", "stop_usage_tracker", "get_usage_tracker", "list_usage_trackers", "list_usage_samples"];

/// Every tool, as `tools/list` states them.
pub fn all() -> Vec<Tool> {
    vec![
        tool::<deploy::Deploy>("deploy_sandbox", "Deploy a sandbox and give it to you: a container to develop a Diverge tool or agent in, with bash, git, gh and buildah, signed in to GitHub as the accounts this tool keeps. You have its tools at once, as `sandbox-<name>_bash` and so on. It has 128 MiB of memory and 1 GiB of disk beyond what you add, enough for a shell and git: compiling or building an image needs gigabytes of each. Neither can be changed afterwards. What is written in it is kept across a restart only where its own `persist_path` keeps it. Answers `name`, `prefix`, `template`, `memory` and `disk`."),
        tool::<deploy::List>("list_sandboxes", "The sandboxes you deployed, by `name`. One whose `status` is `deleting` is not deleted yet, and `waiting_on` says why."),
        tool::<deploy::Delete>("delete_sandbox", "Take a sandbox you deployed from you and delete it, with everything in it. It cannot be undone. Where it has to wait, for a call into it to end or for another agent that has it, the answer has `retrying`, why, and it is tried again every minute: nothing more need be done. Where it was not authorized, the answer has `refused`, and it is tried again only when you call this again."),
        tool::<providers::List>("list_providers", "The providers an image can be pushed to now, by subject: each with `provider`, as `push_image` takes it, and `store_free_bytes`, the room left there."),
        tool::<push::Push>("push_image", "Push an image to a provider, where Diverge runs it from, and keep it as yours there. `source` is `{\"sandbox\", \"digest\"}`, an image a sandbox of yours still has, or `{\"provider\", \"digest\"}`, an image of yours on another provider. A sandbox loses its images seconds after its last use: its `build_image` pushes with `push_to`. Only what the provider lacks moves. Answers `digest`, the one a template names, which may differ from the one built; `platforms`; and `pushed`, false where the provider had it already."),
        tool::<images::List>("list_images", "The images you own, the newest first: each with its `provider`, `digest`, `platforms` and `origin`, where it came from. `state` is `accessible`; `pending`, pushed a moment ago and not listed by its provider yet; or `inaccessible`, its provider not to be asked now, with `why`. One that is gone from its provider is forgotten."),
        tool::<merge::Merge>("merge_images", "Make one image of the platforms of several, on a provider: one for `linux/amd64` and one for `linux/arm64` become one image of both. They are images you own, on any provider. One entry that takes some of an image's platforms splits them off. An image the provider lacks is brought there first, and is yours there too: `brought`. Answers `digest`, the image made, which is yours; the ones merged stay as they are."),
        tool::<delete::Delete>("delete_image", "Delete an image you own from a provider, or only some `platforms` of it, which keeps its digest. It stays there, and only your ownership ends, where another agent owns it too or it was there before this tool pushed it: `left_because` says which. One that a container is running from is not deleted. It cannot be undone."),
        tool::<registry::Accounts>("list_registry_accounts", "The accounts you may act as at registry.diverge.network, which this installation's identity tool keeps: each with `account`, which names it here, and `username`, the namespace it owns there, null where it has set none."),
        tool::<registry::Repositories>("list_registry_repositories", "The repositories an account has at registry.diverge.network, the private ones among them, ten to a page."),
        tool::<registry::CreateRepository>("create_registry_repository", "Make a repository at registry.diverge.network, which an image is released into, in the account's own namespace. Answers `image`, the name it is published and pulled by."),
        tool::<registry::Visibility>("set_registry_repository_visibility", "Make a repository at registry.diverge.network private or public."),
        tool::<registry::AddPublisher>("add_registry_publisher", "Let the GitHub Actions workflows of one GitHub repository publish to a repository at registry.diverge.network, with no secret kept anywhere. `gh api repos/<owner>/<repo> --jq '.owner.id, .id'` answers the two ids."),
        tool::<Accounts>("list_github_accounts", "The GitHub accounts this tool keeps, which every sandbox is signed in as, by `login`. No token is answered."),
        tool::<sign_in::Add>("add_github_account", "Add a GitHub account. A request with GitHub's page and a code goes to `recipients`, or to everyone, and this waits until a person has signed in there. The account is the one of whoever signs in, with the reach the GitHub CLI has. Answers `login`, `id` and `scopes`."),
        tool::<Remove>("remove_github_account", "Forget a GitHub account this tool keeps. Its token is good at GitHub until its owner revokes it there."),
        tool::<templates::CreateAgent>("create_agent_template", "Make an agent template, which `create_agent_instance` makes agents from. `authorizer` judges every request an agent of it makes: `\"none\"` allows none, which suits an image that asks the civilization for nothing; `\"admin\"` allows all; a tool is asked of each. This tool may not let you give `\"admin\"`, or a tool an agent made. The same template made again answers the same id. Answers `template`, the id, and `created`."),
        tool::<templates::One>("get_agent_template", "One agent template you made, with its arguments."),
        tool::<templates::List>("list_agent_templates", "The agent templates you made, by id, without their arguments."),
        tool::<templates::Delete>("delete_agent_template", "Delete an agent template you made, once no agent of it is left. It stays on the civilization, and only your ownership ends, where another agent owns it too or this tool did not make it: `left_because` says which."),
        tool::<templates::CreateTool>("create_tool_template", "Make a tool template, which `add_tool` gives an agent a tool of, and an agent template's `tools` lists. `authorizer` is as in `create_agent_template`. The same template made again answers the same id. Answers `template`, the id, and `created`."),
        tool::<templates::One>("get_tool_template", "One tool template you made, with its arguments."),
        tool::<templates::List>("list_tool_templates", "The tool templates you made, by id, without their arguments."),
        tool::<templates::Delete>("delete_tool_template", "Delete a tool template you made, once no tool of it is left (`delete_tool`) and no template names it. Otherwise as `delete_agent_template`."),
        tool::<instances::Create>("create_agent_instance", "Make an agent from an agent template you made. Answers `template`, `index`, which with it names the agent to every other tool, and `name`. An eager image starts at once, a lazy one at its first message."),
        tool::<instances::At>("get_agent_instance", "One agent you made: whether it is deployed and active, its error if it has one, and `tools`, the ones attached to it. Those its template lists are in the template."),
        tool::<instances::List>("list_agent_instances", "The agents you made, by template and index, each as `get_agent_instance` answers one."),
        tool::<instances::Delete>("delete_agent_instance", "Delete an agent you made, with its data and the tools that are its own. One in a run is not deleted."),
        tool::<instances::Nothing>("get_agent_instance_self", "You, as `get_agent_instance` answers an agent."),
        tool::<tools::Give>("add_tool", "Give an agent you made, or yourself, a tool of a tool template you made. The agent has it at once, its MCP tools named `<server>_<tool>`. The image's `scope` says whether each agent has one of its own or all share one. Answers `tool`, what names it to `exec`, `logs` and the rest."),
        tool::<tools::Give>("remove_tool", "Take a tool from an agent you made, or from yourself. The tool stays, with its data, and is still yours, until `delete_tool`. One the agent's own template lists cannot be taken, nor one the agent is in the middle of a call into."),
        tool::<tools::Delete>("delete_tool", "Delete a tool of yours that no agent has any more, with its data. It cannot be undone."),
        tool::<tools::One>("get_tool", "One tool of yours, with its arguments: a tool of an agent you made, or one `add_tool` gave you. `agents` is who has it now."),
        tool::<tools::List>("list_tools", "The tools of the agents you made, and the ones `add_tool` gave you, without their arguments. One that agents share is listed once. Sandboxes are in `list_sandboxes`."),
        tool::<instances::Nothing>("get_tool_developer", "This Developer tool, as the civilization has it: what a program names to make a request of it."),
        tool::<exec::Exec>("exec", "Run one command in the container of an agent or a tool of yours. There is no shell unless `argv` names one, as `[\"sh\", \"-c\", \"...\"]`. Answers `exit_code`, or `signal`, with `stdout` and `stderr`, each up to 1 MiB."),
        tool::<http::Ask>("api_request", "Send one HTTP request to the API of a tool of yours. Answers `status`, `headers` and `body`, or `body_base64` where it is not text, up to 1 MiB. The tool sees it as coming from this Developer tool."),
        tool::<http::Ask>("frontend_request", "As `api_request`, to the website a tool of yours serves: a page or an asset, as it is served."),
        tool::<logs::Logs>("logs", "Read the log of an agent or a tool of yours, oldest first: what an agent was told, said and did, and when a container started and stopped. It does not wait: to follow a log, ask again with `logs_index_from` one past the last answered."),
        tool::<image::One>("get_image_info", "What any image's `DIVERGE.md` states of it: its type, name, memory, disk, `mode`, `scope`, what it serves and takes, and its platforms."),
        tool::<image::One>("get_image_readme", "What any image's author wrote for whoever uses it."),
        tool::<image::One>("get_image_schema", "The JSON Schema of the `arguments` a template of any image takes."),
        tool::<message::Chat>("message_agent_chat", "Send a chat message to an agent you made, as `text` or `content`. It answers once the message is delivered: what the agent then says is in its `logs`."),
        tool::<message::Decision>("message_agent_structured_decision", "Put questions with typed answers to an agent you made. It answers once they are delivered: the agent's answers are in its `logs`, as `structured_decisions_response`."),
        tool::<databases::List>("list_databases", "The Postgres databases of the agents and tools of yours, each named by `of` and `scope`. One that is not `made` was never opened by its program, and is neither queried nor deleted. A tool that agents share has no `instance` database."),
        tool::<databases::Query>("query_database", "Run SQL in a database of yours, as its owner. Answers `results`, one for each statement: `columns` and `rows`, every value as text, and `count`. `truncated` says rows were dropped, past `max_rows` or 1 MiB. With a `target`, the rows of one statement go into a new table of another database of yours, which is how data is moved between versions: a column of a type that is the database's own is cast first, as `kind::text`."),
        tool::<databases::Delete>("delete_database", "Delete an `image` database of yours, once no template uses that image. Every other goes with what it is of."),
        tool::<requests::List>("list_requests", "The pending requests that agents and tools of yours have made of this Developer tool: each with `id`, `from`, `respondable` and `request`. Only one made of this tool is heard: its maker names it, as `get_tool_developer` answers it, among whom it asks."),
        tool::<requests::Wait>("wait_request", "Wait for a request as `list_requests` lists them. One pending already is answered at once. Where the time runs out, `request` is null."),
        tool::<requests::Respond>("answer_request", "Answer a pending request, once, as `text` or `content`: its maker's program receives it."),
        tool::<usage::Start>("start_usage_tracker", "Sample every 5 seconds how much memory and disk an agent or a tool of yours is using. It starts nothing: a container that is not up is a sample that says so. Another tracker of the same thing replaces it, and 16 run at once at most. Answers `tracker`, its number."),
        tool::<usage::One>("stop_usage_tracker", "Stop a usage tracker you started, and answer it as `get_usage_tracker` does. Its samples are kept."),
        tool::<usage::One>("get_usage_tracker", "A usage tracker you started, with its statistics so far, in bytes: `min`, `max`, `mean`, `p50`, `p95`, `first`, `last`, `allotted`, and `peak_of_allotted`, the most used as a part of that. `disk` is what the container wrote, not its image."),
        tool::<usage::List>("list_usage_trackers", "The usage trackers you started, oldest first, without statistics. The last 100 that ended are kept."),
        tool::<usage::Samples>("list_usage_samples", "The samples of a usage tracker, in the order they were taken: `n`, `at`, `deployed`, `memory` and `disk`. `before` alone, past the last, asks for the newest."),
    ]
}

/// Call the tool `name` with `arguments`. `meta` is what the civilization
/// stamped the call with, which says who is calling: a sandbox is the
/// calling agent's. A tool's own failure is its error result, for the
/// agent to read.
async fn call(state: &Shared, name: &str, arguments: JsonObject, meta: &MetaObject) -> CallToolResult {
    let outcome: Result<Value, String> = async {
        Ok(match name {
            "deploy_sandbox" => deploy::deploy(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_sandboxes" => deploy::list(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_sandbox" => deploy::delete(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_providers" => providers::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "push_image" => push::push(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_images" => images::list(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "merge_images" => merge::merge(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_image" => delete::delete(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_registry_accounts" => registry::accounts(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_registry_repositories" => registry::repositories(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "create_registry_repository" => registry::create_registry_repository(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "set_registry_repository_visibility" => registry::visibility(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "add_registry_publisher" => registry::add_registry_publisher(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_github_accounts" => {
                let asked: Accounts = parameters(arguments)?;
                let asked = Asked { after: asked.after.as_deref(), before: asked.before.as_deref(), count: asked.count };
                let (accounts, more_before, more_after) = state.store.list(&state.client, register::namespace()?, asked).await?;
                page::answered("accounts", accounts.iter().map(|account| json!(account)).collect(), more_before, more_after)
            }
            "add_github_account" => sign_in::add(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "remove_github_account" => {
                let remove: Remove = parameters(arguments)?;
                if remove.login.trim().is_empty() {
                    return Err("`login` is an account's login at GitHub, and is not empty".to_string());
                }
                json!({ "removed": state.store.remove(&state.client, register::namespace()?, remove.login.trim()).await? })
            }
            "create_agent_template" => templates::create_agent(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_agent_template" => templates::agent::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_agent_templates" => templates::agent::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_agent_template" => templates::agent::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "create_tool_template" => templates::create_tool(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_tool_template" => templates::tool::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_tool_templates" => templates::tool::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_tool_template" => templates::tool::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "create_agent_instance" => instances::create(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_agent_instance" => instances::agent::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_agent_instances" => instances::agent::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_agent_instance" => instances::agent::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_agent_instance_self" => { parameters::<instances::Nothing>(arguments)?; instances::itself(state, &caller::agent(meta)?).await? },
            "add_tool" => tools::add(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "remove_tool" => tools::remove(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_tool" => tools::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_tool" => tools::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_tools" => tools::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_tool_developer" => { parameters::<instances::Nothing>(arguments)?; instances::developer(state, &caller::agent(meta)?).await? },
            "exec" => exec::exec(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "api_request" => http::ask(state, &caller::agent(meta)?, http::Door::Api, parameters(arguments)?).await?,
            "frontend_request" => http::ask(state, &caller::agent(meta)?, http::Door::Frontend, parameters(arguments)?).await?,
            "logs" => logs::logs(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_image_info" => image::get(state, &caller::agent(meta)?, image::Part::Info, parameters(arguments)?).await?,
            "get_image_readme" => image::get(state, &caller::agent(meta)?, image::Part::Readme, parameters(arguments)?).await?,
            "get_image_schema" => image::get(state, &caller::agent(meta)?, image::Part::Schema, parameters(arguments)?).await?,
            "message_agent_chat" => message::chat(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "message_agent_structured_decision" => message::decision(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_databases" => databases::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "query_database" => databases::query(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_database" => databases::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_requests" => requests::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "wait_request" => requests::wait(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "answer_request" => requests::answer(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "start_usage_tracker" => usage::start(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "stop_usage_tracker" => usage::halt(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_usage_tracker" => usage::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_usage_trackers" => usage::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_usage_samples" => usage::list_samples(state, &caller::agent(meta)?, parameters(arguments)?).await?,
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
    let mut schema = serde_json::to_value(schemars::schema_for!(P)).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    schema.remove("description");
    let mut schema = Value::Object(schema);
    trim(&mut schema);
    // Definitions that only something trimmed named, until none is left.
    while let Some(definitions) = schema.get("$defs").and_then(Value::as_object) {
        let text = schema.to_string();
        let unnamed: Vec<String> = definitions.keys().filter(|name| !text.contains(&format!("\"#/$defs/{name}\""))).cloned().collect();
        if unnamed.is_empty() {
            break;
        }
        for name in unnamed {
            schema["$defs"].as_object_mut().map(|definitions| definitions.remove(&name));
        }
    }
    let schema = schema.as_object().cloned().unwrap_or_default();
    Tool::new(name, description, Arc::new(schema))
}

/// Take from `schema`, all through it, what tells a caller nothing: every
/// agent reads it at every start. It takes the same values after as before.
fn trim(schema: &mut Value) {
    let Value::Object(members) = schema else {
        if let Value::Array(schemas) = schema {
            schemas.iter_mut().for_each(trim);
        }
        return;
    };
    for said in ["$schema", "title", "format"] {
        members.remove(said);
    }
    // One that is absent is null: `required` says which may be.
    if members.get("default").is_some_and(Value::is_null) {
        members.remove("default");
    }
    if let Some(Value::String(description)) = members.get_mut("description") {
        *description = plain(description);
    }
    for (member, value) in members.iter_mut() {
        match member.as_str() {
            // Here the members are names, and not the schema's own words.
            "properties" | "$defs" => {
                if let Value::Object(named) = value {
                    // A content block's, which MCP lets be left out.
                    named.remove("_meta");
                    named.remove("annotations");
                    named.values_mut().for_each(trim);
                }
            }
            "const" | "enum" | "default" | "examples" => {}
            _ => trim(value),
        }
    }
}

/// A description on one line. The SDK's own types are described for whoever
/// writes a program with it, with links into its source: of one of those,
/// only what comes before its first aside or its second sentence.
fn plain(description: &str) -> String {
    let line = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if !line.contains("[`") && !line.contains("](") {
        return line;
    }
    let end = [". ", " \u{2014} ", ": see [", ", see ["].iter().filter_map(|end| line.find(end)).min().unwrap_or(line.len());
    // A link is what it says: its brackets go, and where it leads.
    let mut said = String::new();
    let mut rest = line[..end].trim_end_matches('.');
    while let Some((before, linked)) = rest.split_once('[') {
        said.push_str(before);
        let (text, after) = linked.split_once(']').unwrap_or((linked, ""));
        said.push_str(text);
        rest = after.strip_prefix('(').and_then(|after| after.split_once(')')).map_or(after, |(_, after)| after);
    }
    said.push_str(rest);
    said.push('.');
    said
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
        let meta = caller::meta(&request, &context).clone();
        Ok(CallToolResponse::from(call(&self.0, &request.name, request.arguments.unwrap_or_default(), &meta).await))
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
            // A rule's number is for whoever reads the source.
            let schema = Value::Object((*tool.input_schema).clone()).to_string();
            assert!(!schema.contains(": rule ") && !schema.contains(": see [`") && !schema.contains("](crate::"), "{}: {schema}", tool.name);
        }
    }

    #[test]
    fn a_schema_loses_only_what_says_nothing() {
        let mut schema = json!({ "$schema": "x", "title": "T", "type": "object", "properties": { "title": { "type": "string", "description": "A\ntitle." }, "count": { "type": ["integer", "null"], "format": "uint64", "default": null, "minimum": 0 }, "on": { "type": "boolean", "default": false }, "_meta": { "$ref": "#/$defs/M" } }, "$defs": { "M": { "type": "object" } }, "required": ["title"] });
        trim(&mut schema);
        assert_eq!(schema, json!({ "type": "object", "properties": { "title": { "type": "string", "description": "A title." }, "count": { "type": ["integer", "null"], "minimum": 0 }, "on": { "type": "boolean", "default": false } }, "$defs": { "M": { "type": "object" } }, "required": ["title"] }));
        assert_eq!(plain("One door of a\ntool, at a [public](super) URL: see [`expose`](super).\n\n# Which\n\nMore."), "One door of a tool, at a public URL.");
        assert_eq!(plain("The image \u{2014} what [`read`](crate::read) asks about."), "The image.");
        assert_eq!(plain("As `[\"sh\", \"-c\"]`. Then more."), "As `[\"sh\", \"-c\"]`. Then more.");
        // Every definition that is named is there, and none that is not.
        for tool in all() {
            let schema = Value::Object((*tool.input_schema).clone());
            let text = schema.to_string();
            for part in text.split("\"#/$defs/").skip(1) {
                let name = part.split('"').next().unwrap_or_default();
                assert!(schema["$defs"].get(name).is_some(), "{} names {name}", tool.name);
            }
            for name in schema.get("$defs").and_then(Value::as_object).into_iter().flat_map(|definitions| definitions.keys()) {
                assert!(text.contains(&format!("\"#/$defs/{name}\"")), "{} does not name {name}", tool.name);
            }
        }
    }
}

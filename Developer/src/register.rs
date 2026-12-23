//! `POST /register`: the registration, once, and what the tool asks of
//! the civilization.

use std::sync::OnceLock;

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::civilization::creator::Creator;
use diverge_sdk::civilization::key;
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{self, Grant, Reach, Tagging, Tags, accounts, agents, agents_templates, images, postgres_compartments, providers, tools, tools_templates as templates};
use serde_json::{Value, json};

use crate::arguments::Arguments;
use crate::identity;
use crate::sandbox::TAG;

/// The one registration, and its arguments as they were read.
static REGISTERED: OnceLock<(Request, Arguments)> = OnceLock::new();

/// The namespace the tool was made with: whose GitHub accounts it
/// keeps. The proxy lets nothing reach the program before it is
/// registered, so one that is not is a caller that is not the proxy.
pub fn namespace() -> Result<&'static str, String> {
    REGISTERED.get().map(|(_, arguments)| arguments.namespace.as_str()).ok_or_else(|| "the tool is not registered yet, so it has no namespace".to_string())
}

/// How much of the tool's own template id its tag carries.
const TAGGED: usize = 16;

/// The tag of a Developer tool of the template `template`: what it
/// puts on everything it acts on but its sandboxes, and holds its
/// leave over. It is that template's own, so that a Developer tool of
/// another template, one under test among them, has no leave over what
/// this one made.
fn tag_of(template: &str) -> String {
    format!("developer-{}", template.get(..TAGGED).unwrap_or(template))
}

/// This tool's tag: see [`tag_of`].
pub fn tag() -> Result<String, String> {
    REGISTERED.get().map(|(request, _)| tag_of(&request.template)).ok_or_else(|| "the tool is not registered yet".to_string())
}

/// The registration, as the civilization made it: by what this tool is
/// known.
pub fn registered() -> Result<&'static Request, String> {
    REGISTERED.get().map(|(request, _)| request).ok_or_else(|| "the tool is not registered yet".to_string())
}

/// Whether `creator` is the tool of the template `template` that
/// `which` says: the one of that owner.
fn same(creator: &Creator, template: &str, which: &Which) -> bool {
    match (creator, which) {
        (Creator::Tool(made), Which::Owner(own)) => made.template == template && made.owner == *own,
        _ => false,
    }
}

/// What names this tool among every Developer tool that shares its
/// database: its template, and which tool of that template it is.
pub fn this_tool() -> Result<String, String> {
    let request = registered()?;
    Ok(format!("{}\n{}", request.template, serde_json::to_string(&request.which).unwrap_or_default()))
}

/// Whether `creator`, who made a record on the civilization, is this tool
/// itself.
pub fn is_this_tool(creator: &Creator) -> bool {
    registered().is_ok_and(|request| same(creator, &request.template, &request.which))
}

/// This tool's own template, by id, and the agent whose own it is. Its
/// image's scope is `instance`, so the civilization registers every tool of
/// it with an agent as its owner, and the other arm is never taken: it
/// is there because the owner is read from a value that has other
/// shapes.
pub fn this() -> Result<(&'static str, &'static key::Agent), String> {
    match REGISTERED.get() {
        Some((request, _)) => match &request.which {
            Which::Owner(key::Owner::Agent(agent)) => Ok((request.template.as_str(), agent)),
            _ => Err("a Developer tool is one agent's own, and this registration names no agent as its owner".to_string()),
        },
        None => Err("the tool is not registered yet".to_string()),
    }
}

/// The agent whose own this tool is: the one agent it works for.
/// What a container left half done is cleaned up by the tool of the
/// agent it was for, and by no other agent's.
pub fn agent() -> Result<crate::sandboxes::Owner, String> {
    this().map(|(_, agent)| crate::sandboxes::Owner { template: agent.template.clone(), index: agent.index })
}

/// This tool's own template, by id: what a sandbox it deploys is made
/// with, so that the sandbox has its GitHub accounts from the
/// Developer tool of its own agent, which is this one.
pub fn own() -> Result<&'static str, String> {
    this().map(|(template, _)| template)
}

/// What the tool asks of the civilization, and nothing else.
///
/// **To put a request to anyone.**
///
/// A GitHub account is signed in by a person, at GitHub's own page.
/// The tool asks for that by a request, which gives the page and the
/// code, to whoever the caller names: an account, an agent or a tool,
/// or all of them. Each of the three kinds has its own grant.
///
/// **To deploy sandboxes, and to delete the ones it deployed.** A
/// container has no leave over what it made by having made it, so
/// everything this tool makes it tags, and it asks for leave over what
/// carries its tag and nothing else:
///
/// 1. To make a tool template.
/// 2. To put the sandboxes' tag, and no other, on a tool template and
///    on a tool. That is over any of them, since one just made has no
///    tag to be reached by: the program tags only what it made.
/// 3. Over the templates that carry that tag: to read and delete
///    them, and to give one to the agent that has this tool and take
///    it again, which is what deploying a sandbox and deleting one
///    are. It gives them to no other agent.
/// 4. Over the tools that carry that tag: to read and list them, with
///    what each was made with, which is how it knows the names of the
///    sandboxes an agent has; and to use their API, which is how an
///    image built in a sandbox is pushed: see [`push`](crate::push).
///
/// **To use the API of the identity tool of its own namespace**, and
/// no other tool's: that is where it has an account's credential at
/// the registry from, for a repository and a publisher. An identity
/// tool of another namespace is another
/// tool, which this one neither asks for nor reaches.
///
/// **To keep the images its agents push.** An image is pushed into the
/// civilization's Store on a provider, and this tool is who pushes it, so
/// that it knows whose each is:
///
/// 1. Over images, on any provider: to push one, to ask whether one is
///    there, to delete one, and to merge.
/// 2. Over providers: to list them, and to ask of one whether it is
///    there to be asked.
///
/// **To make what its agents develop, and to act on it.** An agent
/// makes agent templates, agents and tool templates through this tool,
/// gives its agents tools of those templates, and then runs commands
/// in them, asks their APIs, reads their logs and their databases. A
/// grant cannot say "what I made", so this tool puts a tag of its own,
/// see [`tag_of`], on what it acts on, and asks for leave over what
/// carries it:
///
/// 1. To make an agent template and an agent, beside the tool template
///    it makes already.
/// 2. To put its own tag, and no other, on any agent, any tool, any
///    template of either and any database. That is over any of them,
///    since what was just made has no tag to be reached by, and a tool
///    or a database was never made by this tool at all: the program
///    tags only what the agent that asks owns.
/// 3. Over what carries it, what the tools do: see each grant.
/// 4. To give a tool template that carries it to an agent that carries
///    it, or to the agent that has this tool, and to take it again.
/// 5. To read the agent that has it, and itself.
/// 6. To read an image's document, which is `read` over providers.
fn permissions(arguments: &Arguments, template: &str) -> Vec<Grant> {
    let (own, mine) = (Tags { all_tags: vec![tag_of(template)], any_tags: Vec::new() }, vec![tag_of(template)]);
    let identity = tools::Key { template: identity::asks(&arguments.namespace).to_string(), owner: tools::Owner::Template };
    let (tagged, tag) = (Tags { all_tags: vec![TAG.to_string()], any_tags: Vec::new() }, vec![TAG.to_string()]);
    let both = || vec![templates::Attach::Attach, templates::Attach::Detach];
    vec![
        Grant::ToolsTemplates(templates::Permission::Make(vec![templates::Make::Create])),
        Grant::ToolsTemplates(templates::Permission::Tags { actions: vec![Tagging::Tag], within: templates::Within::Any, tags: permission::Within::Only(tag.clone()) }),
        Grant::ToolsTemplates(templates::Permission::Over { actions: vec![templates::Over::Get, templates::Over::Delete], within: templates::Within::Only(tagged.clone()) }),
        Grant::ToolsTemplates(templates::Permission::Attach { actions: both(), within: templates::Within::Only(tagged.clone()), agents: agents::Within::Attached }),
        Grant::Tools(tools::Permission::Tags { actions: vec![Tagging::Tag], within: tools::Within::Any, tags: permission::Within::Only(tag) }),
        Grant::Tools(tools::Permission::Over { actions: vec![tools::Over::Get, tools::Over::List, tools::Over::Arguments, tools::Over::Api], within: tools::Within::Only(tagged) }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Get], within: agents::Within::Attached }),
        Grant::Tools(tools::Permission::Over { actions: vec![tools::Over::Api], within: tools::Within::Tools(vec![identity]) }),
        Grant::Accounts(accounts::Permission::Over { actions: vec![accounts::Over::Request], within: Reach::Any }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Request], within: agents::Within::Any }),
        Grant::Tools(tools::Permission::Over { actions: vec![tools::Over::Request], within: tools::Within::Any }),
        Grant::Images(images::Permission::Over { actions: vec![images::Action::Push, images::Action::Get, images::Action::Delete, images::Action::Merge], within: Reach::Any }),
        Grant::Providers(providers::Permission::Over { actions: vec![providers::Over::List, providers::Over::Get, providers::Over::Read], within: Reach::Any }),
        // What its agents develop: made, tagged, and acted on by the tag.
        Grant::AgentsTemplates(agents_templates::Permission::Make(vec![agents_templates::Make::Create])),
        Grant::AgentsTemplates(agents_templates::Permission::Tags { actions: vec![Tagging::Tag], within: agents_templates::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::AgentsTemplates(agents_templates::Permission::Over { actions: vec![agents_templates::Over::Get, agents_templates::Over::Arguments, agents_templates::Over::List, agents_templates::Over::Delete], within: agents_templates::Within::Only(own.clone()) }),
        Grant::Agents(agents::Permission::Make(vec![agents::Make::Create])),
        Grant::Agents(agents::Permission::Tags { actions: vec![Tagging::Tag], within: agents::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Get, agents::Over::List, agents::Over::Delete, agents::Over::Message, agents::Over::Logs, agents::Over::Exec, agents::Over::Usage], within: agents::Within::Only(own.clone()) }),
        Grant::ToolsTemplates(templates::Permission::Tags { actions: vec![Tagging::Tag], within: templates::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::ToolsTemplates(templates::Permission::Over { actions: vec![templates::Over::Get, templates::Over::Arguments, templates::Over::List, templates::Over::Delete], within: templates::Within::Only(own.clone()) }),
        // Its agents' tools: given to the agents it made and to the agent that has it, and taken again.
        Grant::ToolsTemplates(templates::Permission::Attach { actions: both(), within: templates::Within::Only(own.clone()), agents: agents::Within::Only(own.clone()) }),
        Grant::ToolsTemplates(templates::Permission::Attach { actions: both(), within: templates::Within::Only(own.clone()), agents: agents::Within::Attached }),
        Grant::Tools(tools::Permission::Tags { actions: vec![Tagging::Tag], within: tools::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::Tools(tools::Permission::Over {
            actions: vec![tools::Over::Get, tools::Over::List, tools::Over::Arguments, tools::Over::Exec, tools::Over::Api, tools::Over::Frontend, tools::Over::Logs, tools::Over::Usage],
            within: tools::Within::Only(own.clone()),
        }),
        Grant::Tools(tools::Permission::Over { actions: vec![tools::Over::Get], within: tools::Within::Itself }),
        Grant::PostgresCompartments(postgres_compartments::Permission::Tags { actions: vec![Tagging::Tag], within: Reach::Any, tags: permission::Within::Only(mine) }),
        Grant::PostgresCompartments(postgres_compartments::Permission::Over { actions: vec![postgres_compartments::Over::Get, postgres_compartments::Over::List, postgres_compartments::Over::Connect, postgres_compartments::Over::Delete], within: Reach::Tags(own) }),
    ]
}

/// `POST /register`. The rules:
///
/// 1. Arguments that are not [`Arguments`] are `400`, with why: this
///    is the only check of them there is, and what it says is what a
///    person reads as the tool's start error.
/// 2. A second registration is `409`, whatever it carries.
/// 3. Otherwise `200`, with [`permissions`]. This tool declares no
///    tools of its own.
///
/// Nothing of the proxy's is touched here: the database and the
/// civilization are reached on first use.
pub async fn register(Json(request): Json<Request>) -> Result<(StatusCode, Json<Response>), (StatusCode, Json<Value>)> {
    // Rule 1.
    let arguments = serde_json::from_value::<Arguments>(request.arguments.clone()).map_err(|error| error.to_string()).and_then(|arguments| arguments.refused().map_or(Ok(arguments), Err)).map_err(|error| (StatusCode::BAD_REQUEST, Json(json!({ "kind": "arguments", "error": error }))))?;
    // Rule 2.
    let permissions = permissions(&arguments, &request.template);
    if REGISTERED.set((request, arguments)).is_err() {
        return Err((StatusCode::CONFLICT, Json(json!({ "kind": "registered", "error": "already registered, and it never changes" }))));
    }
    // Rule 3.
    Ok((StatusCode::OK, Json(Response { dependencies: Vec::new(), permissions })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_this_tools_where_this_tool_made_it() {
        let made_by = |creator: serde_json::Value| serde_json::from_value::<Creator>(creator).expect("a creator");
        let agent = key::Owner::Agent(serde_json::from_value(json!({ "template": "ab", "index": 2 })).expect("an agent"));
        // The tool of its own template and owner, and no other.
        let own = Which::Owner(agent);
        assert!(same(&made_by(json!({ "type": "tool", "template": "dev", "owner": { "agent": { "template": "ab", "index": 2 } } })), "dev", &own));
        assert!(!same(&made_by(json!({ "type": "tool", "template": "dev", "owner": { "agent": { "template": "ab", "index": 5 } } })), "dev", &own));
        assert!(!same(&made_by(json!({ "type": "tool", "template": "other", "owner": { "agent": { "template": "ab", "index": 2 } } })), "dev", &own));
        assert!(!same(&made_by(json!({ "type": "tool", "template": "dev", "owner": "template" })), "dev", &own));
        assert!(!same(&made_by(json!({ "type": "agent", "template": "ab", "index": 2 })), "dev", &own));
    }

    #[test]
    fn the_tool_asks_for_what_carries_its_tag_and_no_other_tool() {
        let template = "ab".repeat(32);
        let asked = serde_json::to_value(permissions(&Arguments { namespace: "my-team".to_string() }, &template)).expect("JSON");
        // Its own tag carries its own template's id, and is no other Developer tool's.
        let own = tag_of(&template);
        assert_eq!(own, "developer-abababababababab");
        assert_ne!(own, tag_of(&"cd".repeat(32)));
        let mine = json!({ "all_tags": [own] });
        let tagged = json!({ "all_tags": [TAG] });
        let both = json!(["attach", "detach"]);
        for grant in [
            json!({ "tools_templates": ["create"] }),
            json!({ "tools_templates": { "actions": ["tag"], "within": "any", "tags": [TAG] } }),
            json!({ "tools_templates": { "actions": ["get", "delete"], "within": tagged } }),
            // A sandbox is given to the agent that has this tool, and to no other.
            json!({ "tools_templates": { "actions": both, "within": tagged, "agents": "attached" } }),
            json!({ "tools": { "actions": ["tag"], "within": "any", "tags": [TAG] } }),
            // `arguments` is how it reads a sandbox's name, so that no two of an agent's have one.
            json!({ "tools": { "actions": ["get", "list", "arguments", "api"], "within": tagged } }),
            json!({ "agents": { "actions": ["get"], "within": "attached" } }),
            // The identity tool of its own namespace, and no other.
            json!({ "tools": { "actions": ["api"], "within": { "tools": [{ "template": identity::id_of("my-team"), "owner": "template" }] } } }),
            // A request, to any of the three kinds that take one.
            json!({ "accounts": { "actions": ["request"], "within": "any" } }),
            json!({ "agents": { "actions": ["request"], "within": "any" } }),
            json!({ "tools": { "actions": ["request"], "within": "any" } }),
            // The images its agents push, on any provider, and the providers themselves.
            json!({ "images": { "actions": ["push", "get", "delete", "merge"], "within": "any" } }),
            json!({ "providers": { "actions": ["list", "get", "read"], "within": "any" } }),
            // What its agents develop: made, tagged with its own tag, and acted on by that tag alone.
            json!({ "agents_templates": ["create"] }),
            json!({ "agents_templates": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "agents_templates": { "actions": ["get", "arguments", "list", "delete"], "within": mine } }),
            json!({ "agents": ["create"] }),
            json!({ "agents": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "agents": { "actions": ["get", "list", "delete", "message", "logs", "exec", "usage"], "within": mine } }),
            json!({ "tools_templates": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "tools_templates": { "actions": ["get", "arguments", "list", "delete"], "within": mine } }),
            // A tool of its agents' templates is given to an agent it made, or to the agent that has it.
            json!({ "tools_templates": { "actions": both, "within": mine, "agents": mine } }),
            json!({ "tools_templates": { "actions": both, "within": mine, "agents": "attached" } }),
            json!({ "tools": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "tools": { "actions": ["get", "list", "arguments", "exec", "api", "frontend", "logs", "usage"], "within": mine } }),
            json!({ "tools": { "actions": ["get"], "within": "self" } }),
            json!({ "postgres_compartments": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "postgres_compartments": { "actions": ["get", "list", "connect", "delete"], "within": mine } }),
        ] {
            assert!(asked.as_array().is_some_and(|asked| asked.contains(&grant)), "{grant} is not among {asked}");
        }
        // Nothing reaches a tool for anything but a request, a tag, or by the tag.
        assert_eq!(asked.as_array().map(Vec::len), Some(28));
        // It changes no agent but in the tools it has: nothing asks to edit one.
        assert!(!asked.to_string().contains("\"edit\""));
        // The two kinds of tool there were are named nowhere.
        for gone in ["standalone_tools", "dependency_tools"] {
            assert!(!asked.to_string().contains(gone), "{gone}");
        }
    }
}

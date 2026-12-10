//! `POST /register`: the registration, once, and what the tool asks of
//! the daemon.

use std::sync::OnceLock;

use axum::Json;
use axum::http::StatusCode;
use diverge_sdk::container_proxy::inside::register::request::Request;
use diverge_sdk::container_proxy::inside::register::response::Response;
use diverge_sdk::daemon::creator::{Creator, Tool as Maker};
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission::{self, Grant, Reach, Tagging, Tags, accounts, agents, agents_templates, dependency_tools, images, postgres_compartments, providers, standalone_tools, standalone_tools_templates as templates};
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

/// The registration, as the daemon made it: which kind of tool this
/// is, and by what it is known.
pub fn registered() -> Result<&'static Request, String> {
    REGISTERED.get().map(|(request, _)| request).ok_or_else(|| "the tool is not registered yet".to_string())
}

/// Whether `creator` is the tool of the template `template` that
/// `which` says: the standalone tool of that number, or the dependency
/// tool of that owner.
fn same(creator: &Creator, template: &str, which: &Which) -> bool {
    match (creator, which) {
        (Creator::Tool(Maker::Record { template: made, index, .. }), Which::Index(own)) => made == template && index == own,
        (Creator::Tool(Maker::Dependency { template: made, owner }), Which::Owner(own)) => made == template && owner == own,
        _ => false,
    }
}

/// What names this tool among every Developer tool that shares its
/// database: its template, and which tool of that template it is.
pub fn this_tool() -> Result<String, String> {
    let request = registered()?;
    Ok(format!("{}\n{}", request.template, serde_json::to_string(&request.which).unwrap_or_default()))
}

/// Whether `creator`, who made a record on the daemon, is this tool
/// itself.
pub fn is_this_tool(creator: &Creator) -> bool {
    registered().is_ok_and(|request| same(creator, &request.template, &request.which))
}

/// This tool's own template, by id, and its own number among the
/// tools of that template: what a sandbox it deploys is made with, so
/// that the sandbox has its GitHub accounts from this very tool.
pub fn own() -> Result<(&'static str, u64), String> {
    match REGISTERED.get() {
        Some((request, _)) => match request.which {
            Which::Index(index) => Ok((request.template.as_str(), index)),
            Which::Owner(_) => Err("this tool was made as a dependency tool, and a sandbox is deployed by one made as a standalone tool".to_string()),
        },
        None => Err("the tool is not registered yet".to_string()),
    }
}

/// What the tool asks of the daemon, and nothing else.
///
/// **To put a request to anyone.**
///
/// A GitHub account is signed in by a person, at GitHub's own page.
/// The tool asks for that by a request, which gives the page and the
/// code, to whoever the caller names: an account, an agent, a
/// standalone tool or a dependency tool, or all of them. Each of the
/// four kinds has its own grant.
///
/// **To deploy sandboxes, and to delete the ones it deployed.** A
/// container has no leave over what it made by having made it, so
/// everything this tool makes it tags, and it asks for leave over what
/// carries its tag and nothing else:
///
/// 1. To make a standalone tool template, and a standalone tool.
/// 2. To put its own tag, and no other, on one of either. That is
///    over any of them, since one just made has no tag to be reached
///    by: the program tags only what it made.
/// 3. Over the templates that carry its tag: to read and delete them.
/// 4. Over the tools that carry its tag: to read, list, attach,
///    detach and delete them, and to use their API, which is how an
///    image built in a sandbox is pushed: see [`push`](crate::push).
/// 5. To change the agents it is attached to, which is what attaching
///    a tool to an agent is: the agent that asks for a sandbox is one
///    of them.
///
/// **To use the API of the identity tool of its own namespace**, and
/// no other tool's: that is where it has an account's credential at
/// the registry from, for a repository and a publisher. An identity
/// tool of another namespace is another
/// tool, which this one neither asks for nor reaches.
///
/// **To keep the images its agents push.** An image is pushed into the
/// daemon's Store on a provider, and this tool is who pushes it, so
/// that it knows whose each is:
///
/// 1. Over images, on any provider: to push one, to ask whether one is
///    there, to delete one, and to merge.
/// 2. Over providers: to list them, and to ask of one whether it is
///    there to be asked.
///
/// **To make what its agents develop, and to act on it.** An agent
/// makes agent templates, agents, standalone tool templates and
/// standalone tools through this tool, and then runs commands in them,
/// asks their APIs, reads their logs and their databases. A grant
/// cannot say "what I made", so this tool puts a tag of its own, see
/// [`tag_of`], on what it acts on, and asks for leave over what carries
/// it:
///
/// 1. To make an agent template and an agent, beside the standalone
///    tool template and the standalone tool it makes already.
/// 2. To put its own tag, and no other, on any agent, any standalone
///    tool, any template of either, any dependency tool and any
///    database. That is over any of them, since what was just made has
///    no tag to be reached by, and a dependency tool or a database was
///    never made by this tool at all: the program tags only what the
///    agent that asks owns.
/// 3. Over what carries it, what the tools do: see each grant.
/// 4. To read the agent it is attached to, and itself.
/// 5. To read an image's document, which is `read` over providers.
fn permissions(arguments: &Arguments, template: &str) -> Vec<Grant> {
    let (own, mine) = (Tags { all_tags: vec![tag_of(template)], any_tags: Vec::new() }, vec![tag_of(template)]);
    let identity = dependency_tools::Key { template: identity::asks(&arguments.namespace).to_string(), owner: dependency_tools::Owner::Template };
    let (tagged, tag) = (Tags { all_tags: vec![TAG.to_string()], any_tags: Vec::new() }, vec![TAG.to_string()]);
    vec![
        Grant::StandaloneToolsTemplates(templates::Permission::Make(vec![templates::Make::Create])),
        Grant::StandaloneToolsTemplates(templates::Permission::Tags { actions: vec![Tagging::Tag], within: templates::Within::Any, tags: permission::Within::Only(tag.clone()) }),
        Grant::StandaloneToolsTemplates(templates::Permission::Over { actions: vec![templates::Over::Get, templates::Over::Delete], within: templates::Within::Only(tagged.clone()) }),
        Grant::StandaloneTools(standalone_tools::Permission::Make(vec![standalone_tools::Make::Create])),
        Grant::StandaloneTools(standalone_tools::Permission::Tags { actions: vec![Tagging::Tag], within: standalone_tools::Within::Any, tags: permission::Within::Only(tag) }),
        Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Get, standalone_tools::Over::List, standalone_tools::Over::Attach, standalone_tools::Over::Detach, standalone_tools::Over::Delete, standalone_tools::Over::Api], within: standalone_tools::Within::Only(tagged) }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Get, agents::Over::Edit], within: agents::Within::Attached }),
        Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Api], within: dependency_tools::Within::Tools(vec![identity]) }),
        Grant::Accounts(accounts::Permission::Over { actions: vec![accounts::Over::Request], within: Reach::Any }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Request], within: agents::Within::Any }),
        Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Request], within: standalone_tools::Within::Any }),
        Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Request], within: dependency_tools::Within::Any }),
        Grant::Images(images::Permission::Over { actions: vec![images::Action::Push, images::Action::Get, images::Action::Delete, images::Action::Merge], within: Reach::Any }),
        Grant::Providers(providers::Permission::Over { actions: vec![providers::Over::List, providers::Over::Get, providers::Over::Read], within: Reach::Any }),
        // What its agents develop: made, tagged, and acted on by the tag.
        Grant::AgentsTemplates(agents_templates::Permission::Make(vec![agents_templates::Make::Create])),
        Grant::AgentsTemplates(agents_templates::Permission::Tags { actions: vec![Tagging::Tag], within: agents_templates::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::AgentsTemplates(agents_templates::Permission::Over { actions: vec![agents_templates::Over::Get, agents_templates::Over::Arguments, agents_templates::Over::List, agents_templates::Over::Delete], within: agents_templates::Within::Only(own.clone()) }),
        Grant::Agents(agents::Permission::Make(vec![agents::Make::Create])),
        Grant::Agents(agents::Permission::Tags { actions: vec![Tagging::Tag], within: agents::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::Agents(agents::Permission::Over { actions: vec![agents::Over::Get, agents::Over::List, agents::Over::Edit, agents::Over::Delete, agents::Over::Message, agents::Over::Logs, agents::Over::Exec, agents::Over::Usage], within: agents::Within::Only(own.clone()) }),
        Grant::StandaloneToolsTemplates(templates::Permission::Tags { actions: vec![Tagging::Tag], within: templates::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::StandaloneToolsTemplates(templates::Permission::Over { actions: vec![templates::Over::Get, templates::Over::Arguments, templates::Over::List, templates::Over::Delete], within: templates::Within::Only(own.clone()) }),
        Grant::StandaloneTools(standalone_tools::Permission::Tags { actions: vec![Tagging::Tag], within: standalone_tools::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::StandaloneTools(standalone_tools::Permission::Over {
            actions: vec![standalone_tools::Over::Get, standalone_tools::Over::List, standalone_tools::Over::Attach, standalone_tools::Over::Detach, standalone_tools::Over::Delete, standalone_tools::Over::Exec, standalone_tools::Over::Api, standalone_tools::Over::Frontend, standalone_tools::Over::Logs, standalone_tools::Over::Usage],
            within: standalone_tools::Within::Only(own.clone()),
        }),
        Grant::StandaloneTools(standalone_tools::Permission::Over { actions: vec![standalone_tools::Over::Get], within: standalone_tools::Within::Itself }),
        Grant::DependencyTools(dependency_tools::Permission::Tags { actions: vec![Tagging::Tag], within: dependency_tools::Within::Any, tags: permission::Within::Only(mine.clone()) }),
        Grant::DependencyTools(dependency_tools::Permission::Over {
            actions: vec![dependency_tools::Over::Get, dependency_tools::Over::List, dependency_tools::Over::Arguments, dependency_tools::Over::Exec, dependency_tools::Over::Api, dependency_tools::Over::Frontend, dependency_tools::Over::Logs, dependency_tools::Over::Usage],
            within: dependency_tools::Within::Only(own.clone()),
        }),
        Grant::DependencyTools(dependency_tools::Permission::Over { actions: vec![dependency_tools::Over::Get], within: dependency_tools::Within::Itself }),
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
/// 3. Otherwise `200`, with [`permissions`]. A tool declares no
///    dependencies.
///
/// Nothing of the proxy's is touched here: the database and the
/// daemon are reached on first use.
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
        let agent = diverge_sdk::daemon::key::Owner::Agent(serde_json::from_value(json!({ "template": "ab", "index": 2 })).expect("an agent"));
        // As a standalone tool: the tool of its own template and number, and no other.
        let standalone = Which::Index(3);
        assert!(same(&made_by(json!({ "type": "tool", "record": { "template": "dev", "index": 3, "name": "developer" } })), "dev", &standalone));
        assert!(!same(&made_by(json!({ "type": "tool", "record": { "template": "dev", "index": 4 } })), "dev", &standalone));
        assert!(!same(&made_by(json!({ "type": "tool", "record": { "template": "other", "index": 3 } })), "dev", &standalone));
        assert!(!same(&made_by(json!({ "type": "agent", "template": "dev", "index": 3 })), "dev", &standalone));
        assert!(!same(&made_by(json!({ "type": "tool", "dependency": { "template": "dev", "owner": "template" } })), "dev", &standalone));
        // As a dependency tool: the one of its own template and owner.
        let own = Which::Owner(agent);
        assert!(same(&made_by(json!({ "type": "tool", "dependency": { "template": "dev", "owner": { "agent": { "template": "ab", "index": 2 } } } })), "dev", &own));
        assert!(!same(&made_by(json!({ "type": "tool", "dependency": { "template": "dev", "owner": { "agent": { "template": "ab", "index": 5 } } } })), "dev", &own));
        assert!(!same(&made_by(json!({ "type": "tool", "dependency": { "template": "dev", "owner": "template" } })), "dev", &own));
        assert!(same(&made_by(json!({ "type": "tool", "dependency": { "template": "dev", "owner": "template" } })), "dev", &Which::Owner(diverge_sdk::daemon::key::Owner::Template)));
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
        for grant in [
            json!({ "standalone_tools_templates": ["create"] }),
            json!({ "standalone_tools_templates": { "actions": ["tag"], "within": "any", "tags": [TAG] } }),
            json!({ "standalone_tools_templates": { "actions": ["get", "delete"], "within": tagged } }),
            json!({ "standalone_tools": ["create"] }),
            json!({ "standalone_tools": { "actions": ["tag"], "within": "any", "tags": [TAG] } }),
            json!({ "standalone_tools": { "actions": ["get", "list", "attach", "detach", "delete", "api"], "within": tagged } }),
            json!({ "agents": { "actions": ["get", "edit"], "within": "attached" } }),
            // The identity tool of its own namespace, and no other.
            json!({ "dependency_tools": { "actions": ["api"], "within": { "tools": [{ "template": identity::id_of("my-team"), "owner": "template" }] } } }),
            // The images its agents push, on any provider, and the providers themselves.
            json!({ "images": { "actions": ["push", "get", "delete", "merge"], "within": "any" } }),
            json!({ "providers": { "actions": ["list", "get", "read"], "within": "any" } }),
            // What its agents develop: made, tagged with its own tag, and acted on by that tag alone.
            json!({ "agents_templates": ["create"] }),
            json!({ "agents_templates": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "agents_templates": { "actions": ["get", "arguments", "list", "delete"], "within": mine } }),
            json!({ "agents": ["create"] }),
            json!({ "agents": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "agents": { "actions": ["get", "list", "edit", "delete", "message", "logs", "exec", "usage"], "within": mine } }),
            json!({ "standalone_tools_templates": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "standalone_tools_templates": { "actions": ["get", "arguments", "list", "delete"], "within": mine } }),
            json!({ "standalone_tools": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "standalone_tools": { "actions": ["get", "list", "attach", "detach", "delete", "exec", "api", "frontend", "logs", "usage"], "within": mine } }),
            json!({ "standalone_tools": { "actions": ["get"], "within": "self" } }),
            json!({ "dependency_tools": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "dependency_tools": { "actions": ["get", "list", "arguments", "exec", "api", "frontend", "logs", "usage"], "within": mine } }),
            json!({ "dependency_tools": { "actions": ["get"], "within": "self" } }),
            json!({ "postgres_compartments": { "actions": ["tag"], "within": "any", "tags": [own] } }),
            json!({ "postgres_compartments": { "actions": ["get", "list", "connect", "delete"], "within": mine } }),
        ] {
            assert!(asked.as_array().is_some_and(|asked| asked.contains(&grant)), "{grant} is not among {asked}");
        }
        // Nothing reaches a tool for anything but a request, a tag, or by the tag.
        assert_eq!(asked.as_array().map(Vec::len), Some(30));
    }
}

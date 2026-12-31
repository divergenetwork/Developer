//! `POST /authorizer`: what this tool's sandboxes may ask of the
//! civilization.
//!
//! Every sandbox's template names this tool as its authorizer, so the
//! civilization puts each request a sandbox makes to it. A sandbox needs
//! one request and makes no other: for the GitHub accounts it works as.
//! So that is all that is authorized, and it is held to every part of it.
//! The rules:
//!
//! 1. **The caller is a sandbox this tool deployed**: see
//!    [`Store::knows`](crate::store::Store::knows). The civilization states
//!    who is asking, and no caller can state another.
//! 2. **The request is `tools/api`, of this very tool**: of its template,
//!    and of the agent whose own it is.
//! 3. **It is `GET` of [`ACCOUNTS`]**, and of nothing else.
//! 4. **It is not relayed**: this tool is on this civilization.
//! 5. **Anything else is refused**, with why: a sandbox's request that is
//!    another, as anything run in one may make, and every request of
//!    whatever is no sandbox of this tool's but names it its authorizer.
//! 6. **Where the database does not answer, there is no answer**: `500`,
//!    which the civilization tells the sandbox as an authorizer that could
//!    not decide, so the sandbox asks again.
//!
//! It waits for no call of an agent's: a sandbox asks while the call that
//! deploys it is still being answered.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use diverge_sdk::civilization::creator::Creator;
use diverge_sdk::civilization::endpoints::tools::api::client::request::Frame;
use diverge_sdk::civilization::key;
use diverge_sdk::shared::containers::authorizer::request::Request;
use diverge_sdk::shared::containers::authorizer::response::Answer;
use serde_json::{Value, json};

use crate::api::ACCOUNTS;
use crate::register::{self, Registered};
use crate::state::Shared;
use crate::target;

/// The one request there is to authorize, as the civilization names it.
const API: &str = "tools/api";

/// What anything refused is told.
const REFUSED: &str = "a Developer tool authorizes its own sandboxes to have its GitHub accounts, and nothing else";

/// Rules 2 to 4: whether the request at `path` is the one for the GitHub
/// accounts of the tool `own`.
fn accounts(path: &str, request: Value, own: &Registered) -> bool {
    let Ok(request) = serde_json::from_value::<Frame>(request) else {
        return false;
    };
    path == API && request.relay.is_none() && request.tool == target::tool(&own.template, Some(&(own.agent.template.clone(), own.agent.index))) && request.head.method == "GET" && request.head.path == ACCOUNTS
}

/// The template of the sandbox `asked` may come from, or `None` for what
/// is refused before anything is looked up: rules 1 to 4.
fn sandbox(asked: Request, own: &Registered) -> Option<String> {
    match asked.caller {
        Creator::Tool(tool) if tool.owner == key::Owner::Template && accounts(&asked.path, asked.request, own) => Some(tool.template),
        _ => None,
    }
}

/// `POST /authorizer`: the module's rules.
pub async fn authorize(State(state): State<Shared>, Json(asked): Json<Request>) -> Result<Json<Answer>, (StatusCode, Json<Value>)> {
    let answer = |authorized: bool| Ok(Json(Answer { authorized, message: (!authorized).then(|| REFUSED.to_string()) }));
    let Some((own, template)) = register::registered().ok().and_then(|own| Some((own, sandbox(asked, own)?))) else {
        return answer(false);
    };
    match state.store.knows(&state.client, own, &template).await {
        Ok(known) => answer(known),
        // Rule 6.
        Err(why) => Err((StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "kind": "database", "error": why })))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own() -> Registered {
        Registered {
            arguments: serde_json::from_value(json!({ "namespace": "a" })).expect("arguments"),
            template: "own".to_string(),
            image: "sha256:0".to_string(),
            agent: key::Agent { template: "9f2c".to_string(), index: 2, name: Some("dev".to_string()) },
        }
    }

    /// The question about the request a sandbox makes, with `changed`
    /// written over the request.
    fn asked(caller: Value, path: &str, changed: Value) -> Request {
        let mut request = json!({ "justification": "why", "tool": { "template": "own", "owner": { "agent": { "template": "9f2c", "index": 2 } } }, "method": "GET", "path": "/api/github-accounts", "headers": [] });
        request.as_object_mut().expect("an object").extend(changed.as_object().expect("an object").clone());
        serde_json::from_value(json!({ "caller": caller, "path": path, "request": request })).expect("a question")
    }

    #[test]
    fn only_a_sandbox_asking_this_tool_for_its_accounts_is_looked_up() {
        let me = json!({ "type": "tool", "template": "sandbox", "owner": "template" });
        assert_eq!(sandbox(asked(me.clone(), API, json!({})), &own()), Some("sandbox".to_string()));
        for path in ["tools/frontend", "agents/message", "tools/api/", "TOOLS/API", "tools/exec", ""] {
            assert_eq!(sandbox(asked(me.clone(), path, json!({})), &own()), None, "{path}");
        }
        for (wrong, changed) in [
            ("another tool", json!({ "tool": { "template": "other", "owner": { "agent": { "template": "9f2c", "index": 2 } } } })),
            ("another agent's Developer tool", json!({ "tool": { "template": "own", "owner": { "agent": { "template": "9f2c", "index": 3 } } } })),
            ("a shared tool of the same template", json!({ "tool": { "template": "own", "owner": "template" } })),
            ("another method", json!({ "method": "POST" })),
            ("another path", json!({ "path": "/api" })),
            ("a query", json!({ "path": "/api/github-accounts?x=1" })),
            ("a relay", json!({ "relay": ["4fQz"] })),
            ("a relay of nothing", json!({ "relay": [] })),
        ] {
            assert_eq!(sandbox(asked(me.clone(), API, changed), &own()), None, "{wrong}");
        }
        // Whoever is no shared tool is refused, and nothing is looked up.
        for caller in [
            json!({ "type": "client", "identity": { "issuer": "i", "subject": "s" } }),
            json!({ "type": "agent", "template": "9f2c", "index": 2 }),
            json!({ "type": "tool", "template": "sandbox", "owner": { "agent": { "template": "9f2c", "index": 2 } } }),
        ] {
            assert_eq!(sandbox(asked(caller.clone(), API, json!({})), &own()), None, "{caller}");
        }
    }

    /// What a sandbox itself writes is what is authorized: its source is a
    /// crate of this workspace.
    #[test]
    fn the_request_is_the_one_the_sandbox_makes() {
        let sandbox = include_str!("../../Developer-Sandbox/src/developer.rs");
        assert!(sandbox.contains(&format!("const ACCOUNTS: &str = \"{ACCOUNTS}\";")));
        assert!(sandbox.contains("owner: Owner::Agent(Agent::TemplateIndex {"));
    }
}

//! The Developer tool, as the sandbox asks it: over its API, through
//! the civilization.
//!
//! The sandbox has no account of its own, at GitHub or at the
//! registry. It is made with the template id of a Developer tool,
//! whose arguments name a namespace, and that tool, the one of the
//! agent the sandbox is of, answers what the sandbox works as: the
//! GitHub accounts of its namespace. The sandbox
//! asks for exactly that leave at registration: `api` over that one
//! tool. It asks no other tool.

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::civilization::endpoints::tools::api::client::execute::execute;
use diverge_sdk::civilization::endpoints::tools::api::client::request::Frame as Request;
use diverge_sdk::civilization::endpoints::tools::api::server::response::Frame as Answer;
use diverge_sdk::civilization::reference::{Agent, Owner, Tool};
use diverge_sdk::shared::containers::api::request::Head;
use futures_util::StreamExt as _;
use serde::Deserialize;

/// The path of the Developer tool's API that answers its accounts.
const ACCOUNTS: &str = "/api/github-accounts";

/// One GitHub account, as the Developer tool answers it. It has no
/// `Debug`: its token is never written anywhere but `gh`'s own file.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Account {
    /// Its id at GitHub, which never changes.
    pub id: i64,
    /// Its login at GitHub.
    pub login: String,
    /// Its token, which is the account.
    pub token: String,
    /// What its token may do.
    #[serde(default)]
    pub scopes: Vec<String>,
}

/// The Developer tool's answer of its accounts.
#[derive(Deserialize)]
struct Answered {
    accounts: Vec<Account>,
}

/// What an answer the Developer tool refused with says, in its own
/// words.
fn why(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body).ok().and_then(|body| body.get("error").and_then(serde_json::Value::as_str).map(str::to_string)).unwrap_or_else(|| String::from_utf8_lossy(body).into_owned())
}

/// The accounts in an answer's body. `status` is what it was answered
/// with.
fn read(status: Option<u16>, body: &[u8]) -> Result<Vec<Account>, String> {
    match status {
        Some(200) => serde_json::from_slice::<Answered>(body).map(|answered| answered.accounts).map_err(|error| format!("the Developer tool answered accounts that do not read: {error}")),
        Some(status) => Err(format!("the Developer tool did not answer its GitHub accounts ({status}): {}", why(body))),
        None => Err("the Developer tool answered nothing".to_string()),
    }
}

/// Ask the Developer tool `developer` for `path` of its API: one
/// request, through the civilization. It answers the status and the body.
async fn get(developer: &crate::Developer, path: String) -> Result<(Option<u16>, Vec<u8>), String> {
    let handle = Client::new().civilization().await.map_err(|error| format!("the civilization could not be reached: {error}"))?;
    let tool = Tool { template: developer.template.clone(), owner: Owner::Agent(Agent::TemplateIndex { template: developer.agent.clone(), index: developer.index }) };
    let request = Request { tool, head: Head { method: "GET".to_string(), path, headers: Vec::new() }, relay: None };
    let (mut answers, api) = execute(&handle, &request).await.map_err(|error| format!("the Developer tool could not be asked: {error}"))?;
    // The request has no body, and is not served until that is said.
    api.end().await.map_err(|error| format!("the Developer tool could not be asked: {error}"))?;
    let (mut status, mut body) = (None, Vec::new());
    while let Some(answer) = answers.next().await {
        match answer.map_err(|error| format!("the Developer tool's answer did not arrive: {error}"))? {
            Answer::Head(head) => status = Some(head.status),
            Answer::Body(bytes) => body.extend_from_slice(&bytes),
            Answer::NotFound => return Err(format!("the civilization has no tool of the template {} that this sandbox's agent owns: the sandbox's `developer_template` names the Developer tool it works through", developer.template)),
            Answer::Forbidden => return Err("the civilization does not let this sandbox use the Developer tool's API: it asked for `api` over that tool when it registered, and was not given it".to_string()),
            Answer::NoApi => return Err(format!("the tool of the template {} serves no API, so it is no Developer tool", developer.template)),
            Answer::Error(error) => return Err(format!("the Developer tool could not be asked: {}", error.0)),
        }
    }
    Ok((status, body))
}

/// The GitHub accounts of that Developer tool.
pub async fn accounts(developer: &crate::Developer) -> Result<Vec<Account>, String> {
    let (status, body) = get(developer, ACCOUNTS.to_string()).await?;
    read(status, &body)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_is_read() {
        let body = br#"{"namespace":"my-team","accounts":[{"id":583231,"login":"octocat","token":"a-token","scopes":["repo","workflow"]},{"id":7,"login":"hubot","token":"another"}]}"#;
        let accounts = read(Some(200), body).expect("two accounts");
        assert_eq!(accounts.len(), 2);
        assert!(accounts[0].id == 583231 && accounts[0].login == "octocat" && accounts[0].token == "a-token" && accounts[0].scopes == ["repo", "workflow"]);
        assert!(accounts[1].scopes.is_empty());
        // A refusal is said with the tool's own words.
        let refused = read(Some(403), br#"{"error":"the public is not served"}"#).err().expect("a refusal");
        assert!(refused.contains("403") && refused.contains("the public is not served"), "{refused}");
        assert!(read(None, b"").is_err());
        assert!(read(Some(200), b"not json").is_err());
    }

    #[test]
    fn the_paths_are_the_ones_the_developer_tool_serves() {
        // The Developer tool is a crate of this workspace: its own
        // source says the paths.
        let api = include_str!("../../Developer/src/api.rs");
        assert!(api.contains(&format!("pub const ACCOUNTS: &str = \"{ACCOUNTS}\";")), "the Developer tool serves another path for its accounts");
    }
}

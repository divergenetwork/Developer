//! The Developer tool, as the sandbox asks it: over its API, through
//! the civilization.
//!
//! The sandbox has no account of its own, at GitHub or at the
//! registry. Its arguments name the Developer tool that deployed it,
//! which keeps the GitHub accounts of a namespace, and the sandbox works
//! as those. That tool is also the sandbox's authorizer, and lets it ask
//! this one thing. It asks no other tool.

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::civilization::endpoints::tools::api::client::execute::execute;
use diverge_sdk::civilization::endpoints::tools::api::client::request::Frame as Request;
use diverge_sdk::civilization::endpoints::tools::api::server::response::Frame as Answer;
use diverge_sdk::civilization::reference::{Agent, Owner, Tool};
use diverge_sdk::shared::containers::api::request::Head;
use diverge_sdk::shared::error::Error;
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

/// Why the Developer tool could not be asked.
#[derive(Debug, PartialEq, Eq)]
enum Fault {
    /// The authorizer could not decide, and nothing was done.
    Undecided(String),
    /// Anything else, a refusal among it: it is not asked again.
    Settled(String),
}

/// An error in the words of whoever gave it.
fn said(error: &Error) -> String {
    error.0.as_str().map_or_else(|| error.0.to_string(), str::to_string)
}

/// What the request is made for, for the authorizer to read.
fn justification(name: &str, agent: &crate::Agent) -> String {
    format!("To sign `git` and `gh` in, in the sandbox {name:?} of the agent {}/{}, as the GitHub accounts its Developer tool keeps.", agent.template, agent.index)
}

/// Ask the Developer tool `developer` for `path` of its API: one
/// request, through the civilization. It answers the status and the body.
async fn get(developer: &crate::Developer, path: &str) -> Result<(Option<u16>, Vec<u8>), Fault> {
    let handle = Client::new().civilization().await.map_err(|error| Fault::Settled(format!("the civilization could not be reached: {error}")))?;
    let tool = Tool { template: developer.template.clone(), owner: Owner::Agent(Agent::TemplateIndex { template: developer.agent.template.clone(), index: developer.agent.index }) };
    let justification = justification(crate::name().unwrap_or_default(), &developer.agent);
    let request = Request { justification: Some(justification), relay: None, tool, head: Head { method: "GET".to_string(), path: path.to_string(), headers: Vec::new() } };
    let (mut answers, api) = execute(&handle, &request).await.map_err(|error| Fault::Settled(format!("the Developer tool could not be asked: {error}")))?;
    // The request has no body, and is not served until that is said. It
    // fails where the answer is here already, as a refusal is, and the
    // answer is what says why.
    let _ = api.end().await;
    let (mut status, mut body) = (None, Vec::new());
    while let Some(answer) = answers.next().await {
        match answer.map_err(|error| Fault::Settled(format!("the Developer tool's answer did not arrive: {error}")))? {
            Answer::Head(head) => status = Some(head.status),
            Answer::Body(bytes) => body.extend_from_slice(&bytes),
            answer => return Err(fault(answer, &developer.template)),
        }
    }
    Ok((status, body))
}

/// What an answer that is none of the Developer tool's own says.
fn fault(answer: Answer, template: &str) -> Fault {
    Fault::Settled(match answer {
        Answer::UnauthorizedWithError(error) => return Fault::Undecided(format!("whether this sandbox may ask the Developer tool for its GitHub accounts could not be decided by its authorizer: {}", said(&error))),
        Answer::Unauthorized => "this sandbox is not authorized to ask the Developer tool for its GitHub accounts".to_string(),
        Answer::UnauthorizedWithMessage(message) => format!("this sandbox is not authorized to ask the Developer tool for its GitHub accounts: {message}"),
        Answer::NotFound => format!("the civilization has no tool of the template {template} of the agent this sandbox was made for: the sandbox's `developer` names the Developer tool it works through"),
        Answer::NoApi => format!("the tool of the template {template} serves no API, so it is no Developer tool"),
        Answer::Error(error) => format!("the Developer tool could not be asked: {}", said(&error)),
        Answer::Head(_) | Answer::Body(_) => "the Developer tool's answer was not in order".to_string(),
    })
}

/// The GitHub accounts of that Developer tool.
pub async fn accounts(developer: &crate::Developer) -> Result<Vec<Account>, String> {
    let answered = match get(developer, ACCOUNTS).await {
        // Once more, and only here: a refusal is respected.
        Err(Fault::Undecided(_)) => get(developer, ACCOUNTS).await,
        answered => answered,
    };
    let (status, body) = answered.map_err(|(Fault::Undecided(why) | Fault::Settled(why))| why)?;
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
    fn a_refusal_is_said_and_only_no_decision_is_asked_again() {
        let error = |text: &str| Error(serde_json::json!(text));
        assert!(matches!(fault(Answer::UnauthorizedWithError(error("it did not start")), "ab"), Fault::Undecided(why) if why.contains("it did not start")));
        for (answer, says) in [
            (Answer::Unauthorized, "not authorized"),
            (Answer::UnauthorizedWithMessage("not one of mine".to_string()), "not authorized to ask the Developer tool for its GitHub accounts: not one of mine"),
            (Answer::NotFound, "no tool of the template ab"),
            (Answer::NoApi, "serves no API"),
            (Answer::Error(error("it stopped")), "could not be asked: it stopped"),
        ] {
            let fault = fault(answer, "ab");
            assert!(matches!(&fault, Fault::Settled(why) if why.contains(says)), "{fault:?}");
        }
        assert_eq!(justification("main", &crate::Agent { template: "9f2c".to_string(), index: 3 }), "To sign `git` and `gh` in, in the sandbox \"main\" of the agent 9f2c/3, as the GitHub accounts its Developer tool keeps.");
    }

    #[test]
    fn the_paths_are_the_ones_the_developer_tool_serves() {
        // The Developer tool is a crate of this workspace: its own
        // source says the paths.
        let api = include_str!("../../Developer/src/api.rs");
        assert!(api.contains(&format!("pub const ACCOUNTS: &str = \"{ACCOUNTS}\";")), "the Developer tool serves another path for its accounts");
    }
}

//! `list_requests`, `wait_request` and `answer_request`: the questions
//! that what the calling agent owns has asked, a wait for the next, and
//! their answers.
//!
//! A program asks a question of accounts and of tools with the
//! daemon's `requests`, and waits for one answer. Something under
//! development that asks one is answered here, by the agent that
//! develops it, in the place of whoever it would ask.
//!
//! The rules:
//!
//! 1. **Only a request made of this tool is heard.** The daemon tells
//!    a request to whom it was made of, and to no other. So a request
//!    is here only where its maker named this Developer tool among
//!    whom it asked: `get_tool_developer` says what names it.
//!    One made of a person alone is seen in its maker's log, and is
//!    not this tool's to answer.
//! 2. **Only a request whose maker the caller owns is the caller's**:
//!    an agent it made, a tool that an agent it made has, or a tool
//!    it was given by `add_tool`. Any other request this tool hears is
//!    neither listed to the caller nor answered by it.
//! 3. **Each call listens anew.** The daemon keeps no list to read: it
//!    sends what is pending to one that begins to listen, and says
//!    nothing when that is all. So a call listens, takes what arrives
//!    until nothing has come for [`QUIET`], or for [`LONGEST`] in all,
//!    and stops listening.
//! 4. **One call listens at a time**, since the daemon lets a tool
//!    listen once: a second call waits for the first.
//! 5. **A request has one answer.** One that was answered or withdrawn
//!    first is not answered again, and that is the tool's error.

use std::time::Duration;

use diverge_sdk::daemon::creator::Creator;
use diverge_sdk::daemon::endpoints::requests::listen::client::execute::{ExecuteStream, Responder, execute};
use diverge_sdk::daemon::endpoints::requests::listen::client::request::Frame as Request;
use diverge_sdk::daemon::endpoints::requests::listen::server::channel_response::Frame as Delivery;
use diverge_sdk::daemon::endpoints::requests::listen::server::response::{Asked as Heard, Frame as Answer};
use diverge_sdk::daemon::key;
use futures_util::StreamExt as _;
use rmcp::model::ContentBlock;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::made::{self, Kind};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::Reached;
use crate::instances::At;
use crate::{message, register, tools};

/// How long nothing must arrive for what is pending to be taken as
/// all of it: rule 3.
pub const QUIET: Duration = Duration::from_millis(750);

/// How long a call listens at most: rule 3.
pub const LONGEST: Duration = Duration::from_secs(5);

/// Rule 4.
static LISTENING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// `list_requests`'s parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the requests after this one, by its id. The last `id`
    /// of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the requests before this one, by its id. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// The longest `wait_request` waits, in seconds.
pub const WAIT_MOST: u64 = 3600;

/// `wait_request`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Wait {
    /// How long to wait, in seconds: 1 to 3600. Required.
    pub timeout_seconds: u64,
    /// Wait only for a request made by this one, as `list_requests`
    /// names who made a request: `{"type": "agent", "template",
    /// "index"}` or `{"type": "tool", "template", "owner"}`. Absent,
    /// any request the calling agent's own have made of this tool.
    #[serde(default)]
    pub from: Option<Value>,
}

/// `answer_request`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Respond {
    /// The request, by its id, as `list_requests` lists it.
    pub id: String,
    /// The answer, where it is only text.
    #[serde(default)]
    pub text: Option<String>,
    /// The answer, as content blocks, as MCP writes them. Not beside
    /// `text`.
    #[serde(default)]
    pub content: Option<Vec<ContentBlock>>,
}

/// Who made a request, as one of the things an agent may own; `None`
/// for a maker that is none of them: a person, or a tool on another
/// daemon. Rule 2.
fn maker(from: &Creator) -> Option<Reached> {
    match from {
        Creator::Agent(agent) => Some(Reached::Agent { template: agent.template.clone(), index: agent.index }),
        Creator::Tool(tool) => match &tool.owner {
            key::Owner::Agent(agent) => Some(Reached::Tool { template: tool.template.clone(), owner: Some((agent.template.clone(), agent.index)) }),
            key::Owner::Template => Some(Reached::Tool { template: tool.template.clone(), owner: None }),
            key::Owner::Daemon(_) => None,
        },
        Creator::Client(_) => None,
    }
}

/// Whether `maker` is `whose`: rule 2.
async fn mine(state: &Shared, whose: Whose<'_>, maker: &Reached) -> Result<bool, String> {
    let pool = state.store.pool(&state.client).await?;
    match maker {
        Reached::Agent { template, index } => Ok(made::instance(pool, whose, Kind::Agent, template, *index).await?.is_some()),
        // An agent's own tool is whose the agent is.
        Reached::Tool { owner: Some((agent, index)), .. } if made::instance(pool, whose, Kind::Agent, agent, *index).await?.is_some() => Ok(true),
        // One the caller was given for itself, and a shared one that an agent of the caller's has.
        Reached::Tool { template, owner } => Ok(tools::owned(state, whose, template, owner.as_ref().map(|(template, index)| At { template: template.clone(), index: *index }).as_ref()).await.is_ok()),
    }
}

/// What is taken of a listen: one frame of it, or that it went quiet.
enum Taken {
    /// A request was told, or told again.
    Told(Heard),
    /// The request of this id is wanted no more.
    Withdrawn(String),
    /// Nothing more is coming.
    Quiet,
}

/// What is pending, kept as each frame is taken: a request told twice
/// is kept once, and one withdrawn is dropped.
fn keep(pending: &mut Vec<Heard>, taken: Taken) -> bool {
    match taken {
        Taken::Told(heard) => {
            pending.retain(|known| known.id.0 != heard.id.0);
            pending.push(heard);
            true
        }
        Taken::Withdrawn(id) => {
            pending.retain(|known| known.id.0 != id);
            true
        }
        Taken::Quiet => false,
    }
}

/// Listen, and take what is pending: rule 3. The stream is the
/// listen, and is kept for as long as an answer may be given on it.
async fn heard(state: &Shared) -> Result<(Vec<Heard>, ExecuteStream, Responder), String> {
    let request = &Request { relay: None };
    let (mut answers, responder) = state.daemon.open(&state.client, "the requests", |handle| async move { execute(&handle, request).await }).await?;
    let (mut pending, end) = (Vec::new(), Instant::now() + LONGEST);
    let outcome = loop {
        let taken = match tokio::time::timeout_at(end.min(Instant::now() + QUIET), answers.next()).await {
            Err(_) | Ok(None) => Taken::Quiet,
            Ok(Some(Ok(Answer::Request(heard)))) => Taken::Told(heard),
            Ok(Some(Ok(Answer::Withdrawn(withdrawn)))) => Taken::Withdrawn(withdrawn.id.0),
            Ok(Some(Ok(Answer::AlreadyOpen))) => break Err("this tool is listening for requests already, on another connection".to_string()),
            Ok(Some(Ok(Answer::Forbidden))) => break Err("the daemon does not let this tool listen for requests".to_string()),
            Ok(Some(Ok(Answer::Error(error)))) => break Err(error.0.to_string()),
            Ok(Some(Err(error))) => break Err(error.to_string()),
        };
        if !keep(&mut pending, taken) {
            break Ok(());
        }
    };
    match outcome {
        Ok(()) => Ok((pending, answers, responder)),
        Err(why) => {
            let _ = responder.cancel().await;
            Err(format!("the requests could not be heard: {why}"))
        }
    }
}

/// What is pending that is `owner`'s, each with who made it: rules 2
/// and 3.
async fn pending(state: &Shared, owner: &Owner) -> Result<(Vec<(Heard, Reached)>, ExecuteStream, Responder), String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let (all, answers, responder) = heard(state).await?;
    let mut owned = Vec::new();
    for heard in all {
        let Some(maker) = maker(&heard.from) else { continue };
        match mine(state, whose, &maker).await {
            Ok(true) => owned.push((heard, maker)),
            Ok(false) => {}
            Err(why) => {
                let _ = responder.cancel().await;
                return Err(why);
            }
        }
    }
    Ok((owned, answers, responder))
}

/// `list_requests`: a page of the pending requests that what `owner`
/// owns has made of this tool, as `requests`, by id, with
/// `more_before` and `more_after`. Each has its `id`; `from`, who made
/// it; and `request`, what it asks, as content blocks. Rules 1 to 4.
pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    let _one = LISTENING.lock().await;
    let (mut owned, answers, responder) = pending(state, owner).await?;
    // Rule 3.
    let _ = responder.cancel().await;
    drop(answers);
    owned.sort_by(|one, other| one.0.id.0.cmp(&other.0.id.0));
    let asked = Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(owned, asked, |sorted, cursor| page::by_key(sorted, cursor.trim(), |(heard, _)| heard.id.0.as_str()))?;
    let requests = page.iter().map(|(heard, maker)| json!({ "id": heard.id.0, "from": maker.named(), "respondable": heard.respondable, "request": heard.request })).collect();
    Ok(page::answered("requests", requests, more_before, more_after))
}

/// `wait_request`: the first pending request that what `owner` owns
/// made of this tool, and that `from` made where it names one, as soon
/// as there is one, for `timeout_seconds` at most. One pending already
/// is answered at once. Rules 1, 2 and 4: the listen is held for the
/// whole wait, so a call to list or answer waits for it.
pub async fn wait(state: &Shared, owner: &Owner, parameters: Wait) -> Result<Value, String> {
    if !(1..=WAIT_MOST).contains(&parameters.timeout_seconds) {
        return Err(format!("`timeout_seconds` is from 1 to {WAIT_MOST}, and {} is not", parameters.timeout_seconds));
    }
    let whose = Whose { namespace: register::namespace()?, owner };
    let _one = LISTENING.lock().await;
    let request = &Request { relay: None };
    let (mut answers, responder) = state.daemon.open(&state.client, "the requests", |handle| async move { execute(&handle, request).await }).await?;
    let end = Instant::now() + Duration::from_secs(parameters.timeout_seconds);
    let outcome = loop {
        match tokio::time::timeout_at(end, answers.next()).await {
            Err(_) => break Ok(None),
            Ok(Some(Ok(Answer::Request(heard)))) => {
                // Rule 2, and `from`.
                let Some(maker) = maker(&heard.from) else { continue };
                if parameters.from.as_ref().is_some_and(|from| *from != maker.named()) {
                    continue;
                }
                match mine(state, whose, &maker).await {
                    Ok(true) => break Ok(Some((heard, maker))),
                    Ok(false) => {}
                    Err(why) => break Err(why),
                }
            }
            Ok(Some(Ok(Answer::Withdrawn(_)))) => {}
            Ok(Some(Ok(Answer::AlreadyOpen))) => break Err("this tool is listening for requests already, on another connection".to_string()),
            Ok(Some(Ok(Answer::Forbidden))) => break Err("the daemon does not let this tool listen for requests".to_string()),
            Ok(Some(Ok(Answer::Error(error)))) => break Err(error.0.to_string()),
            Ok(Some(Err(error))) => break Err(error.to_string()),
            Ok(None) => break Err("the daemon ended the listen".to_string()),
        }
    };
    let _ = responder.cancel().await;
    match outcome.map_err(|why| format!("the requests could not be heard: {why}"))? {
        Some((heard, maker)) => Ok(json!({ "request": { "id": heard.id.0, "from": maker.named(), "respondable": heard.respondable, "request": heard.request } })),
        None => Ok(json!({ "request": null, "timed_out": true })),
    }
}

/// `answer_request`: rules 1 to 5. The answer is `answered`, true.
pub async fn answer(state: &Shared, owner: &Owner, parameters: Respond) -> Result<Value, String> {
    let id = parameters.id.trim().to_string();
    let content = message::content(parameters.text, parameters.content)?;
    let _one = LISTENING.lock().await;
    let (owned, answers, responder) = pending(state, owner).await?;
    let answered = match owned.into_iter().find(|(heard, _)| heard.id.0 == id) {
        // Rule 2: one that is not the caller's is as though it were not there.
        None => Err(format!("no request {id} that something this agent owns made of this tool is pending: `list_requests` lists the ones that are")),
        Some((heard, _)) if !heard.respondable => Err(format!("the request {id} takes no answer: it stands until whoever asked takes it back")),
        Some((heard, maker)) => match responder.respond(heard.id, content).await {
            Ok(Delivery::Delivered) => Ok(json!({ "answered": true, "from": maker.named() })),
            // Rule 5.
            Ok(Delivery::NotDelivered) => Err(format!("the request {id} was answered or withdrawn first, and has no second answer")),
            Err(error) => Err(format!("the answer to the request {id} could not be sent: {error}")),
        },
    };
    let _ = responder.cancel().await;
    drop(answers);
    answered
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(id: &str, from: Value) -> Heard {
        serde_json::from_value(json!({ "id": id, "request": [{ "type": "text", "text": "May I?" }], "respondable": true, "from": from })).expect("a request")
    }

    #[test]
    fn a_requests_maker_is_one_of_the_things_an_agent_may_own_or_none() {
        let made_by = |from: Value| maker(&told("r1", from).from);
        assert_eq!(made_by(json!({ "type": "agent", "template": "ab", "index": 2, "name": "main" })), Some(Reached::Agent { template: "ab".to_string(), index: 2 }));
        assert_eq!(made_by(json!({ "type": "tool", "template": "cd", "owner": { "agent": { "template": "ab", "index": 2 } } })), Some(Reached::Tool { template: "cd".to_string(), owner: Some(("ab".to_string(), 2)) }));
        assert_eq!(made_by(json!({ "type": "tool", "template": "cd", "owner": "template" })), Some(Reached::Tool { template: "cd".to_string(), owner: None }));
        // A person is none of them.
        assert_eq!(made_by(json!({ "type": "client", "identity": { "issuer": "i", "subject": "s" } })), None);
    }

    #[test]
    fn what_is_pending_is_each_request_once_without_the_withdrawn() {
        let agent = json!({ "type": "agent", "template": "ab", "index": 2 });
        let mut pending = Vec::new();
        assert!(keep(&mut pending, Taken::Told(told("r1", agent.clone()))));
        assert!(keep(&mut pending, Taken::Told(told("r2", agent.clone()))));
        // Told again, it is kept once.
        assert!(keep(&mut pending, Taken::Told(told("r1", agent.clone()))));
        assert_eq!(pending.iter().map(|heard| heard.id.0.as_str()).collect::<Vec<_>>(), ["r2", "r1"]);
        // Withdrawn, it is dropped; the withdrawal of one never told is nothing.
        assert!(keep(&mut pending, Taken::Withdrawn("r2".to_string())));
        assert!(keep(&mut pending, Taken::Withdrawn("r9".to_string())));
        assert_eq!(pending.iter().map(|heard| heard.id.0.as_str()).collect::<Vec<_>>(), ["r1"]);
        // Quiet ends the taking.
        assert!(!keep(&mut pending, Taken::Quiet));
    }

    #[test]
    fn the_parameters_are_read() {
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<List>(json!({ "after": "r1", "count": 5 })).is_ok());
        assert!(serde_json::from_value::<List>(json!({ "from": "x" })).is_err());
        assert!(serde_json::from_value::<Respond>(json!({ "id": "r1", "text": "Yes." })).is_ok());
        assert!(serde_json::from_value::<Respond>(json!({ "id": "r1", "content": [{ "type": "text", "text": "Yes." }] })).is_ok());
        assert!(serde_json::from_value::<Respond>(json!({ "text": "Yes." })).is_err());
        assert!(serde_json::from_value::<Respond>(json!({ "id": "r1", "text": "Yes.", "to": "x" })).is_err());
    }

    #[test]
    fn a_wait_needs_its_timeout_and_may_name_who_asks() {
        assert!(serde_json::from_value::<Wait>(json!({})).is_err(), "the timeout is required");
        let wait: Wait = serde_json::from_value(json!({ "timeout_seconds": 60 })).expect("a wait");
        assert!(wait.from.is_none());
        let wait: Wait = serde_json::from_value(json!({ "timeout_seconds": 3600, "from": { "type": "agent", "template": "ab", "index": 2 } })).expect("a wait from one");
        assert_eq!(wait.from, Some(json!({ "type": "agent", "template": "ab", "index": 2 })));
        assert!(serde_json::from_value::<Wait>(json!({ "timeout_seconds": 5, "for": 1 })).is_err());
    }
}

//! `message_agent_chat` and `message_agent_structured_decision`: one
//! message sent to an agent the calling agent made.
//!
//! The rules:
//!
//! 1. **The agent is one the caller made**, and no other: see
//!    [`made`](crate::made). A puppet, and the caller itself, are not.
//! 2. **They send, and that is all.** The answer says the message was
//!    delivered, or why it was not. What the agent then says and does
//!    is in its log, which `logs` reads.
//! 3. **A message is what the civilization's own `agents message` takes**:
//!    content blocks, and for a structured decision the questions. A
//!    message that is only text may be written as `text`.
//! 4. **An agent takes what its image says it takes.** One whose image
//!    takes no chat, or no structured decisions, or not the kinds of
//!    content sent, refuses the message, and the answer says which.

use diverge_sdk::civilization::endpoints::agents::message::client::execute::execute;
use diverge_sdk::civilization::endpoints::agents::message::client::request::{Frame as Request, Message, Recipient};
use diverge_sdk::civilization::endpoints::agents::message::server::response::Frame as Answer;
use diverge_sdk::shared::containers::structured_decisions::Question;
use rmcp::model::ContentBlock;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::instances::{self, At};
use crate::owned::Whose;
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target;

/// `message_agent_chat`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Chat {
    /// The agent: one the calling agent made, by its `template` and
    /// `index`.
    pub agent: At,
    /// The message, where it is only text.
    #[serde(default)]
    pub text: Option<String>,
    /// The message, as content blocks, as MCP writes them:
    /// `{"type": "text", "text": "…"}`, an image, audio, a resource.
    /// Not beside `text`.
    #[serde(default)]
    pub content: Option<Vec<ContentBlock>>,
}

/// `message_agent_structured_decision`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Decision {
    /// The agent: one the calling agent made, by its `template` and
    /// `index`.
    pub agent: At,
    /// What the questions are asked about, where it is only text.
    #[serde(default)]
    pub text: Option<String>,
    /// What the questions are asked about, as content blocks. Not
    /// beside `text`.
    #[serde(default)]
    pub content: Option<Vec<ContentBlock>>,
    /// The questions, in order, each with an `id` no other has and
    /// `instructions`, content blocks: `{"type": "noul", …}`, answered
    /// with a single number; `{"type": "choice", …, "options"}`, with
    /// a probability for each option; `{"type": "score", …,
    /// "levels"}`, with a probability for each level.
    pub questions: Vec<Question>,
}

/// The content a message carries: `text` or `content`, and exactly
/// one of them. Rule 3.
pub fn content(text: Option<String>, content: Option<Vec<ContentBlock>>) -> Result<Vec<ContentBlock>, String> {
    match (text, content) {
        (Some(_), Some(_)) => Err("a message is written once: as `text`, or as `content`, and not both".to_string()),
        (None, None) => Err("a message says something: `text`, or `content`".to_string()),
        (Some(text), None) => serde_json::from_value(json!([{ "type": "text", "text": text }])).map_err(|error| format!("the text could not be made a content block: {error}")),
        (None, Some(content)) if content.is_empty() => Err("`content` has at least one block".to_string()),
        (None, Some(content)) => Ok(content),
    }
}

/// What the civilization's answer to a message says: rules 2 and 4.
fn answered(answer: Answer) -> Result<Value, String> {
    match answer {
        Answer::Delivered => Ok(json!({ "delivered": true })),
        Answer::NoChat => Err("the agent's image takes no chat: `get_image_info` says what an image takes".to_string()),
        Answer::NoStructuredDecisions => Err("the agent's image takes no structured decisions: `get_image_info` says what an image takes".to_string()),
        Answer::UnsupportedModalities(lacking) => Err(format!("the agent's image does not take every kind of content sent: {}", serde_json::to_value(&lacking).unwrap_or_default())),
        Answer::Forbidden => Err("the civilization does not let this tool message that agent".to_string()),
        Answer::NotConnected => Err("the civilization holds no connection to this tool for that agent".to_string()),
        Answer::Error(error) => Err(error.0.to_string()),
        // What follows a delivery, to one that watches: this does not.
        Answer::Item(_) | Answer::Dropped => Err("the civilization answered as to one that watches, and the message was not watched".to_string()),
    }
}

/// Send `message` to the agent at `agent`, one of `owner`'s: rules 1
/// and 2.
async fn send(state: &Shared, owner: &Owner, agent: &At, message: Message) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    // Rule 1.
    let kept = instances::agent::owned(state, whose, agent).await?;
    let request = &Request { agent: Recipient::Here(target::agent(&kept.template, agent.index)), message, watch: None, relay: None, account: None };
    let answer = state.civilization.open(&state.client, "the agent", |handle| async move { execute(&handle, request).await }).await?;
    answered(answer).map_err(|why| format!("the message was not delivered to the agent {} of the template {}: {why}", agent.index, kept.template))
}

/// `message_agent_chat`. The answer is `delivered`, true.
pub async fn chat(state: &Shared, owner: &Owner, parameters: Chat) -> Result<Value, String> {
    let message = Message::Chat { content: content(parameters.text, parameters.content)? };
    send(state, owner, &parameters.agent, message).await
}

/// `message_agent_structured_decision`. The answer is `delivered`,
/// true.
pub async fn decision(state: &Shared, owner: &Owner, parameters: Decision) -> Result<Value, String> {
    if parameters.questions.is_empty() {
        return Err("a structured decision asks at least one question".to_string());
    }
    let mut ids: Vec<&str> = parameters.questions.iter().map(Question::id).collect();
    ids.sort_unstable();
    if let Some(twice) = ids.windows(2).find(|pair| pair[0] == pair[1]) {
        return Err(format!("the question id {:?} is used twice: each question has an `id` no other has", twice[0]));
    }
    let message = Message::StructuredDecisions { content: content(parameters.text, parameters.content)?, questions: parameters.questions };
    send(state, owner, &parameters.agent, message).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_text_or_content_and_one_of_them() {
        let agent = json!({ "template": "ab", "index": 0 });
        let text: Chat = serde_json::from_value(json!({ "agent": agent, "text": "hello" })).expect("a message");
        let blocks = content(text.text, text.content).expect("content");
        assert_eq!(serde_json::to_value(&blocks).expect("JSON"), json!([{ "type": "text", "text": "hello" }]));
        let written: Chat = serde_json::from_value(json!({ "agent": agent, "content": [{ "type": "text", "text": "a" }, { "type": "text", "text": "b" }] })).expect("a message");
        assert_eq!(content(written.text, written.content).expect("content").len(), 2);
        // Both, neither, and no blocks at all are no message.
        let both: Chat = serde_json::from_value(json!({ "agent": agent, "text": "a", "content": [{ "type": "text", "text": "a" }] })).expect("parameters");
        assert!(content(both.text, both.content).is_err());
        assert!(content(None, None).is_err());
        assert!(content(None, Some(Vec::new())).is_err());
        // The agent is required, and named by its template and its number.
        assert!(serde_json::from_value::<Chat>(json!({ "text": "a" })).is_err());
        assert!(serde_json::from_value::<Chat>(json!({ "agent": { "name": "main" }, "text": "a" })).is_err());
        assert!(serde_json::from_value::<Chat>(json!({ "agent": agent, "text": "a", "watch": true })).is_err());
    }

    #[test]
    fn a_structured_decision_carries_its_questions_as_the_civilization_takes_them() {
        let agent = json!({ "template": "ab", "index": 0 });
        let instructions = json!([{ "type": "text", "text": "Is it done?" }]);
        let asked: Decision = serde_json::from_value(json!({ "agent": agent, "text": "The build.", "questions": [{ "type": "noul", "id": "done", "instructions": instructions }] })).expect("a decision");
        let message = Message::StructuredDecisions { content: content(asked.text, asked.content).expect("content"), questions: asked.questions };
        let sent = serde_json::to_value(&Request { agent: Recipient::Here(target::agent("ab", 0)), message, watch: None, relay: None, account: None }).expect("JSON");
        assert_eq!(sent["type"], json!("structured_decisions"));
        assert_eq!(sent["questions"][0], json!({ "type": "noul", "id": "done", "instructions": instructions }));
        assert_eq!(sent["agent"], json!({ "template": "ab", "index": 0 }));
        assert!(sent.get("watch").is_none());
        // Questions are required, and a kind there is none of is refused.
        assert!(serde_json::from_value::<Decision>(json!({ "agent": agent, "text": "x" })).is_err());
        assert!(serde_json::from_value::<Decision>(json!({ "agent": agent, "text": "x", "questions": [{ "type": "essay", "id": "a", "instructions": instructions }] })).is_err());
    }

    #[test]
    fn the_answer_says_it_was_delivered_or_why_not() {
        assert_eq!(answered(Answer::Delivered), Ok(json!({ "delivered": true })));
        assert!(answered(Answer::NoChat).is_err_and(|why| why.contains("no chat")));
        assert!(answered(Answer::NoStructuredDecisions).is_err_and(|why| why.contains("no structured decisions")));
        assert!(answered(Answer::Forbidden).is_err());
        assert!(answered(Answer::Dropped).is_err());
    }
}

//! `POST /run` and `POST /enqueue`: the two calls a run is made of.
//!
//! The proxy starts every run. It posts `/run` when the agent is
//! handed something and no run is in progress, and `/enqueue` with
//! whatever arrives while one is.

use std::convert::Infallible;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{Event, Sse};
use diverge_sdk::container_proxy::inside::agent::enqueue;
use diverge_sdk::container_proxy::inside::agent::run::request::{Message, Request};
use diverge_sdk::provider::endpoints::containers::agents::run::server::response::AgenticLoopChunk;
use futures_util::Stream;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::chunks::{Out, notification};
use crate::claim::Claim;
use crate::queue::{DECISIONS, QUEUE};
use crate::state::Shared;
use crate::{chat, decision, register};

/// A refusal: a status, and `{"kind":…,"error":…}`.
type Refusal = (StatusCode, Json<Value>);

/// A refusal.
fn refused(status: StatusCode, kind: &str, error: &str) -> Refusal {
    (status, Json(json!({ "kind": kind, "error": error })))
}

/// What is wrong with messages the agent will not take: none at all,
/// or one with no content.
fn empty(messages: &[Message]) -> bool {
    messages.is_empty() || messages.iter().any(|message| message.content.is_empty())
}

/// `POST /run`: one run. The body says which kind, by its `type`:
///
/// | `type` | the run |
/// |---|---|
/// | `chat` | messages, answered: [`chat`] |
/// | `structured_decisions` | decisions, answered with probabilities: [`decision`] |
/// | `autonomous` | nothing handed: a run the agent asked for itself, also [`chat`] |
///
/// The rules:
///
/// 1. A run before the registration is `409 {"kind":"unregistered"}`.
/// 2. One run at a time: a run while another is in progress is
///    `409 {"kind":"busy"}`.
/// 3. Messages the agent will not take are `400`, nothing begun.
/// 4. Otherwise `200`, as server-sent events: every `data:` one chunk
///    of the run, as JSON, and the stream's end the run's end. `200`
///    is the messages taken, which is what the proxy reports as their
///    delivery.
/// 5. The stream never carries an error. A run that cannot go on
///    after it began says so as a fatal notification, its last chunk.
pub async fn run(State(state): State<Shared>, Json(request): Json<Request>) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, Refusal> {
    // Rule 1.
    if register::arguments().is_none() {
        return Err(refused(StatusCode::CONFLICT, "unregistered", "no agent has been registered"));
    }
    // Rule 3, before the lock is taken.
    if let Request::Chat { messages } = &request
        && empty(messages)
    {
        return Err(refused(StatusCode::BAD_REQUEST, "content", "a message needs content"));
    }
    // Rule 2.
    let Some(claim) = Claim::take() else {
        return Err(refused(StatusCode::CONFLICT, "busy", "a run is in progress"));
    };
    // The run is a task of its own, and the stream is what it says:
    // the run goes on at its own pace, and ends when it is done or
    // when nobody is listening.
    let (sender, receiver) = mpsc::channel(64);
    let failed = sender.clone();
    let work = match request {
        Request::Chat { messages } => tokio::spawn(chat::run(state, claim, QUEUE.open().await, Some(messages), Out(sender))),
        Request::Autonomous => tokio::spawn(chat::run(state, claim, QUEUE.open().await, None, Out(sender))),
        Request::StructuredDecisions(decision) => tokio::spawn(decision::run(claim, DECISIONS.open().await, decision, Out(sender))),
    };
    // Rule 5: a run that panicked says so, and its stream ends.
    tokio::spawn(async move {
        if let Err(error) = work.await {
            let _ = failed.send(notification("run", error.to_string(), true)).await;
        }
    });
    // Rule 4.
    Ok(Sse::new(futures_util::stream::unfold(receiver, |mut receiver| async move { receiver.recv().await.map(|chunk| (Ok(event(&chunk)), receiver)) })))
}

/// `POST /enqueue`: messages for the chat run in progress, or one
/// decision for the decision run in progress, answered at once. The
/// rules:
///
/// 1. Messages the agent will not take are `400`, none accepted.
/// 2. `204` is everything accepted: the run takes it when it has
///    finished what it is on.
/// 3. A run that has taken its last look, a run of the other kind, or
///    no run at all, is `409 {"kind":"closed"}`, nothing accepted: the
///    proxy keeps it, and starts the next run on it.
pub async fn enqueue(Json(request): Json<enqueue::request::Request>) -> Result<StatusCode, Refusal> {
    let accepted = match request {
        enqueue::request::Request::Chat { messages } => {
            // Rule 1.
            if empty(&messages) {
                return Err(refused(StatusCode::BAD_REQUEST, "content", "a message needs content"));
            }
            QUEUE.enqueue(messages).await
        }
        enqueue::request::Request::StructuredDecisions(decision) => DECISIONS.enqueue(vec![decision]).await,
    };
    match accepted {
        // Rule 2.
        Ok(()) => Ok(StatusCode::NO_CONTENT),
        // Rule 3.
        Err(_) => Err(refused(StatusCode::CONFLICT, "closed", "the run has closed")),
    }
}

/// One chunk, as the event that carries it: its JSON as the data.
fn event(chunk: &AgenticLoopChunk) -> Event {
    Event::default().data(serde_json::to_string(chunk).unwrap_or_else(|error| json!({ "type": "notification", "is_fatal": true, "message": { "kind": "chunk", "error": error.to_string() } }).to_string()))
}

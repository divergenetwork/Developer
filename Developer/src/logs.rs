//! `logs`: the log of something the calling agent owns, read.
//!
//! The rules:
//!
//! 1. **It is the civilization's own `logs` request, member for member**:
//!    `of`, `logs_index_from`, `logs_index_to`, `created_from`,
//!    `created_to`, `include` or `exclude`, `last` and `count`. It has
//!    no `watch`: what is in the log now is answered, and the call
//!    ends.
//! 2. **`of` is required, and names something the caller owns**: an
//!    agent it made, or a tool of its own. See
//!    [`target`](crate::target). An account's log and an administrator's are not read here.
//! 3. **Nothing is cut here.** `last` and `count` are what bound an
//!    answer, as they bound the civilization's.

use diverge_sdk::civilization::endpoints::logs::list::client::execute::execute;
use diverge_sdk::civilization::endpoints::logs::list::client::request::{Every, Exclude, Frame as Request, Include, ItemType, Types};
use diverge_sdk::civilization::endpoints::logs::Subject;
use diverge_sdk::civilization::endpoints::logs::list::server::response::Frame as Answer;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::fault::{Fault, once_more};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::{self, Reached, Target};
use crate::why::For;

/// `logs`'s parameters: rule 1.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Logs {
    /// Whose log: `{"type": "agent", "template", "index"}`,
    /// or `{"type": "tool", "template", "owner"}`, `owner` the agent
    /// whose own it is, absent for one that agents share.
    pub of: Target,
    /// The first `logs_index` to read, inclusive. Absent, the log's
    /// first.
    #[serde(default)]
    pub logs_index_from: Option<u64>,
    /// The last `logs_index` to read, inclusive. Absent, the log's
    /// last.
    #[serde(default)]
    pub logs_index_to: Option<u64>,
    /// The earliest `created` to read, inclusive, as RFC 3339:
    /// `2026-12-10T08:00:00Z`. Absent, the log's first.
    #[serde(default)]
    pub created_from: Option<String>,
    /// The latest `created` to read, inclusive, as RFC 3339. Absent,
    /// the log's last.
    #[serde(default)]
    pub created_to: Option<String>,
    /// Only items of these kinds, by their `type`. Not beside
    /// `exclude`. Neither, every kind.
    #[serde(default)]
    pub include: Option<Vec<ItemType>>,
    /// Every item but those of these kinds. Not beside `include`.
    #[serde(default)]
    pub exclude: Option<Vec<ItemType>>,
    /// Begin at the last this-many items the filter lets through,
    /// counted from the newest. Absent, at the first the spans hold.
    #[serde(default)]
    pub last: Option<u64>,
    /// How many items to answer at most. Absent, no cap.
    #[serde(default)]
    pub count: Option<u64>,
}

/// A time, as the civilization takes one, from how `member` wrote it.
fn time<T: DeserializeOwned>(member: &str, written: &Option<String>) -> Result<Option<T>, String> {
    written.as_deref().map(|text| serde_json::from_value(json!(text.trim())).map_err(|_| format!("`{member}` is a time as RFC 3339, as `2026-12-10T08:00:00Z`, and {text:?} is not"))).transpose()
}

/// The request these parameters say, of the log of `subject`: rule 1.
fn request(parameters: &Logs, justification: Option<String>, of: Subject) -> Result<Request, String> {
    let types = match (&parameters.include, &parameters.exclude) {
        (Some(_), Some(_)) => return Err("a read names the kinds it wants, `include`, or the kinds it does not, `exclude`, and not both".to_string()),
        (Some(include), None) => Types::Include(Include { include: include.clone() }),
        (None, Some(exclude)) => Types::Exclude(Exclude { exclude: exclude.clone() }),
        (None, None) => Types::Every(Every {}),
    };
    Ok(Request {
        justification,
        of,
        logs_index_from: parameters.logs_index_from,
        logs_index_to: parameters.logs_index_to,
        created_from: time("created_from", &parameters.created_from)?,
        created_to: time("created_to", &parameters.created_to)?,
        types,
        last: parameters.last,
        count: parameters.count,
        watch: None,
        relay: None,
    })
}

/// How the civilization's `logs` names what was reached.
fn subject(reached: &Reached) -> Subject {
    match reached {
        Reached::Agent { template, index } => Subject::Agent(target::agent(template, *index)),
        Reached::Tool { template, owner } => Subject::Tool(target::tool(template, owner.as_ref())),
    }
}

/// `logs`: rules 1 to 3. The answer is `items`, the log's items as
/// the civilization has them, oldest first.
pub async fn logs(state: &Shared, owner: &Owner, parameters: Logs) -> Result<Value, String> {
    // What is wrong with the request is said before anything is reached.
    request(&parameters, None, Subject::Agent(target::agent("", 0)))?;
    // Rule 2.
    let why = For::agent(owner);
    let reached = target::reach(state, owner, why, &parameters.of).await?;
    let doing = &format!("read the log of {}", reached.called());
    let request = &request(&parameters, Some(why.says(doing)), subject(&reached))?;
    let items = once_more(|| async {
        let (mut answers, cancel) = state.civilization.open(&state.client, |handle| async move { execute(&handle, request).await }).await?;
        let mut items = Vec::new();
        let outcome = loop {
            match answers.next().await {
                Some(Ok(Answer::Item(entry))) => items.push(serde_json::to_value(&entry).unwrap_or_default()),
                // What is in the log now was sent: rule 1.
                Some(Ok(Answer::Watch)) | None => break Ok(items),
                Some(Ok(Answer::Unauthorized)) => break Err(Fault::refused(doing, None)),
                Some(Ok(Answer::UnauthorizedWithMessage(message))) => break Err(Fault::refused(doing, Some(message))),
                Some(Ok(Answer::UnauthorizedWithError(error))) => break Err(Fault::undecided(doing, &error)),
                Some(Ok(Answer::Error(error))) => break Err(Fault::failed(doing, &error)),
                Some(Err(error)) => break Err(Fault::Settled(format!("the log of {} did not arrive whole: {error}", reached.called()))),
            }
        };
        if outcome.is_err() {
            let _ = cancel.cancel().await;
        }
        outcome
    })
    .await?;
    Ok(json!({ "items": items }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(value: Value) -> Result<Logs, serde_json::Error> {
        serde_json::from_value(value)
    }

    fn of() -> Value {
        json!({ "type": "agent", "template": "ab", "index": 3 })
    }

    #[test]
    fn the_request_is_the_civilizations_own_without_a_watch() {
        let agent = || Subject::Agent(target::agent("ab", 3));
        // The least: whose log, and so every item of it.
        let least = request(&asked(json!({ "of": of() })).expect("parameters"), None, agent()).expect("a request");
        assert_eq!(serde_json::to_value(&least).expect("JSON"), json!({ "of": { "type": "agent", "template": "ab", "index": 3 } }));
        // Every member, as the civilization takes it.
        let whole = asked(json!({ "of": of(), "logs_index_from": 2, "logs_index_to": 9, "created_from": "2026-12-10T08:00:00Z", "created_to": "2026-12-10T09:00:00+00:00", "include": ["assistant_text_content", "error"], "last": 5, "count": 3 })).expect("parameters");
        let sent = serde_json::to_value(request(&whole, None, agent()).expect("a request")).expect("JSON");
        assert_eq!((sent["logs_index_from"].clone(), sent["logs_index_to"].clone(), sent["last"].clone(), sent["count"].clone()), (json!(2), json!(9), json!(5), json!(3)));
        assert_eq!(sent["include"], json!(["assistant_text_content", "error"]));
        assert!(sent["created_from"].as_str().is_some_and(|time| time.starts_with("2026-12-10T08:00:00")));
        assert!(sent.get("watch").is_none() && sent.get("exclude").is_none());
        let without = request(&asked(json!({ "of": of(), "exclude": ["notification"] })).expect("parameters"), None, agent()).expect("a request");
        assert_eq!(serde_json::to_value(&without).expect("JSON")["exclude"], json!(["notification"]));
        // A tool's log is named by its template and its owner.
        let shared = Reached::Tool { template: "cd".to_string(), owner: None };
        assert_eq!(serde_json::to_value(subject(&shared)).expect("JSON"), json!({ "type": "tool", "template": "cd", "owner": "template" }));
        let own = Reached::Tool { template: "ef".to_string(), owner: Some(("ab".to_string(), 1)) };
        assert_eq!(serde_json::to_value(subject(&own)).expect("JSON"), json!({ "type": "tool", "template": "ef", "owner": { "agent": { "template": "ab", "index": 1 } } }));
    }

    #[test]
    fn what_is_no_read_is_refused() {
        let agent = || Subject::Agent(target::agent("ab", 3));
        // Both kinds of filter, and a time that is none.
        assert!(request(&asked(json!({ "of": of(), "include": ["error"], "exclude": ["error"] })).expect("parameters"), None, agent()).is_err());
        assert!(request(&asked(json!({ "of": of(), "created_from": "yesterday" })).expect("parameters"), None, agent()).is_err());
        // No `of`, a watch, a kind of item there is none of, and a log that is not a container's.
        assert!(asked(json!({})).is_err());
        assert!(asked(json!({ "of": of(), "watch": true })).is_err());
        assert!(asked(json!({ "of": of(), "include": ["everything"] })).is_err());
        assert!(asked(json!({ "of": { "type": "admin", "issuer": "i", "subject": "s" } })).is_err());
    }
}

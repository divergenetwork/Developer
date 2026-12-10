//! `logs`: the log of something the calling agent owns, read.
//!
//! The rules:
//!
//! 1. **It is the daemon's own `logs` request, member for member**:
//!    `of`, `logs_index_from`, `logs_index_to`, `created_from`,
//!    `created_to`, `include` or `exclude`, `last` and `count`. It has
//!    no `watch`: what is in the log now is answered, and the call
//!    ends.
//! 2. **`of` is required, and names something the caller owns**: an
//!    agent or a standalone tool it made, or a dependency tool that an
//!    agent it made declares. See [`target`](crate::target). An
//!    account's log and an administrator's are not read here.
//! 3. **Nothing is cut here.** `last` and `count` are what bound an
//!    answer, as they bound the daemon's.

use diverge_sdk::daemon::endpoints::logs::client::execute::execute;
use diverge_sdk::daemon::endpoints::logs::client::request::{Every, Exclude, Frame as Request, Include, ItemType, Subject, Types};
use diverge_sdk::daemon::endpoints::logs::server::response::Frame as Answer;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::{self, Reached, Target};

/// `logs`'s parameters: rule 1.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Logs {
    /// Whose log: `{"type": "agent", "template", "index"}`,
    /// `{"type": "standalone_tool", "template", "index"}`, or
    /// `{"type": "dependency_tool", "template", "owner"}`, `owner` the
    /// agent whose own it is, absent for one that agents share.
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

/// A time, as the daemon takes one, from how `member` wrote it.
fn time<T: DeserializeOwned>(member: &str, written: &Option<String>) -> Result<Option<T>, String> {
    written.as_deref().map(|text| serde_json::from_value(json!(text.trim())).map_err(|_| format!("`{member}` is a time as RFC 3339, as `2026-12-10T08:00:00Z`, and {text:?} is not"))).transpose()
}

/// The request these parameters say, of the log of `subject`: rule 1.
fn request(parameters: &Logs, of: Subject) -> Result<Request, String> {
    let types = match (&parameters.include, &parameters.exclude) {
        (Some(_), Some(_)) => return Err("a read names the kinds it wants, `include`, or the kinds it does not, `exclude`, and not both".to_string()),
        (Some(include), None) => Types::Include(Include { include: include.clone() }),
        (None, Some(exclude)) => Types::Exclude(Exclude { exclude: exclude.clone() }),
        (None, None) => Types::Every(Every {}),
    };
    Ok(Request {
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

/// How the daemon's `logs` names what was reached.
fn subject(reached: &Reached) -> Subject {
    match reached {
        Reached::Agent { template, index } => Subject::Agent(target::agent(template, *index)),
        Reached::Tool { template, index } => Subject::StandaloneTool(target::tool(template, *index)),
        Reached::Dependency { template, owner } => Subject::DependencyTool(target::dependency(template, owner.as_ref())),
    }
}

/// `logs`: rules 1 to 3. The answer is `items`, the log's items as
/// the daemon has them, oldest first.
pub async fn logs(state: &Shared, owner: &Owner, parameters: Logs) -> Result<Value, String> {
    // What is wrong with the request is said before anything is reached.
    request(&parameters, Subject::Agent(target::agent("", 0)))?;
    // Rule 2.
    let reached = target::reach(state, owner, &parameters.of).await?;
    let request = &request(&parameters, subject(&reached))?;
    let unread = |why: String| format!("the log of {} was not read: {why}", reached.called());
    let (mut answers, cancel) = state.daemon.open(&state.client, "the log", |handle| async move { execute(&handle, request).await }).await.map_err(unread)?;
    let mut items = Vec::new();
    let outcome = loop {
        match answers.next().await {
            Some(Ok(Answer::Item(entry))) => items.push(serde_json::to_value(&entry).unwrap_or_default()),
            // What is in the log now was sent: rule 1.
            Some(Ok(Answer::Watch)) | None => break Ok(()),
            Some(Ok(Answer::Forbidden)) => break Err("the daemon does not let this tool read that log".to_string()),
            Some(Ok(Answer::Error(error))) => break Err(error.0.to_string()),
            Some(Err(error)) => break Err(error.to_string()),
        }
    };
    if outcome.is_err() {
        let _ = cancel.cancel().await;
    }
    outcome.map_err(unread)?;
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
    fn the_request_is_the_daemons_own_without_a_watch() {
        let agent = || Subject::Agent(target::agent("ab", 3));
        // The least: whose log, and so every item of it.
        let least = request(&asked(json!({ "of": of() })).expect("parameters"), agent()).expect("a request");
        assert_eq!(serde_json::to_value(&least).expect("JSON"), json!({ "of": { "type": "agent", "template": "ab", "index": 3 } }));
        // Every member, as the daemon takes it.
        let whole = asked(json!({ "of": of(), "logs_index_from": 2, "logs_index_to": 9, "created_from": "2026-12-10T08:00:00Z", "created_to": "2026-12-10T09:00:00+00:00", "include": ["assistant_text_content", "error"], "last": 5, "count": 3 })).expect("parameters");
        let sent = serde_json::to_value(request(&whole, agent()).expect("a request")).expect("JSON");
        assert_eq!((sent["logs_index_from"].clone(), sent["logs_index_to"].clone(), sent["last"].clone(), sent["count"].clone()), (json!(2), json!(9), json!(5), json!(3)));
        assert_eq!(sent["include"], json!(["assistant_text_content", "error"]));
        assert!(sent["created_from"].as_str().is_some_and(|time| time.starts_with("2026-12-10T08:00:00")));
        assert!(sent.get("watch").is_none() && sent.get("exclude").is_none());
        let without = request(&asked(json!({ "of": of(), "exclude": ["notification"] })).expect("parameters"), agent()).expect("a request");
        assert_eq!(serde_json::to_value(&without).expect("JSON")["exclude"], json!(["notification"]));
        // A dependency tool's log is named by its template and its owner.
        let shared = Reached::Dependency { template: "cd".to_string(), owner: None };
        assert_eq!(serde_json::to_value(subject(&shared)).expect("JSON"), json!({ "type": "dependency_tool", "template": "cd", "owner": "template" }));
        let tool = Reached::Tool { template: "ef".to_string(), index: 1 };
        assert_eq!(serde_json::to_value(subject(&tool)).expect("JSON"), json!({ "type": "standalone_tool", "template": "ef", "index": 1 }));
    }

    #[test]
    fn what_is_no_read_is_refused() {
        let agent = || Subject::Agent(target::agent("ab", 3));
        // Both kinds of filter, and a time that is none.
        assert!(request(&asked(json!({ "of": of(), "include": ["error"], "exclude": ["error"] })).expect("parameters"), agent()).is_err());
        assert!(request(&asked(json!({ "of": of(), "created_from": "yesterday" })).expect("parameters"), agent()).is_err());
        // No `of`, a watch, a kind of item there is none of, and a log that is not a container's.
        assert!(asked(json!({})).is_err());
        assert!(asked(json!({ "of": of(), "watch": true })).is_err());
        assert!(asked(json!({ "of": of(), "include": ["everything"] })).is_err());
        assert!(asked(json!({ "of": { "type": "admin", "issuer": "i", "subject": "s" } })).is_err());
    }
}

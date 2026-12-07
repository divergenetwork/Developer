//! `list_providers`: the providers the daemon has a record of, in
//! alphabetical order, a page at a time.
//!
//! A push names the provider it goes to, and this is where an agent
//! finds one: each provider with its identity, whether the daemon is
//! connected to it, whether it keeps a Store to push into and how much
//! room that has, and the platforms it runs containers on.

use std::cmp::Ordering;

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::daemon::endpoints::providers::Status;
use diverge_sdk::daemon::endpoints::providers::list::client::execute::execute;
use diverge_sdk::daemon::endpoints::providers::list::client::request::Frame as Request;
use diverge_sdk::daemon::endpoints::providers::list::server::response::{Frame as Answer, Provider as Record};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// How many providers a list answers where `count` is absent.
const COUNT: u64 = 50;

/// A provider, by its identity, as `list_providers` states it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    /// The issuer of the provider's identity, as
    /// `https://identity.diverge.network` is.
    pub issuer: String,
    /// The subject of the provider's identity.
    pub subject: String,
}

impl Provider {
    /// Where the provider stands in the list's order: see [`order`].
    fn place(&self, issuer: &str, subject: &str) -> Ordering {
        order(&self.issuer, &self.subject, issuer, subject)
    }
}

/// The list's order, between two providers: alphabetical by subject,
/// then by issuer, without regard to case; two that differ only by
/// case, by their own characters. No two providers are equal in it,
/// since no two have one identity.
fn order(issuer: &str, subject: &str, other_issuer: &str, other_subject: &str) -> Ordering {
    let folded = |text: &str| text.to_lowercase();
    folded(subject)
        .cmp(&folded(other_subject))
        .then_with(|| folded(issuer).cmp(&folded(other_issuer)))
        .then_with(|| subject.cmp(other_subject))
        .then_with(|| issuer.cmp(other_issuer))
}

/// `list_providers`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the providers after this one in the list's order.
    /// The last provider of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<Provider>,
    /// List only the providers before this one in the list's order.
    /// The first provider of one answer, to have the page before it.
    #[serde(default)]
    pub before: Option<Provider>,
    /// How many providers to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// The page of `sorted` that `list` asks for, and whether there are
/// providers before it and after it. The rules:
///
/// 1. Only what is after `after` and before `before` is in reach.
/// 2. With `before` and no `after`, the page is the LAST `count` in
///    reach: the page that ends just before `before`.
/// 3. Otherwise it is the FIRST `count` in reach.
/// 4. Either way it is in the list's order.
fn page<T>(sorted: Vec<T>, list: &List, identity: impl Fn(&T) -> (&str, &str)) -> (Vec<T>, bool, bool) {
    let count = usize::try_from(list.count.unwrap_or(COUNT)).unwrap_or(usize::MAX);
    let within = |item: &T| {
        let (issuer, subject) = identity(item);
        list.after.as_ref().is_none_or(|after| after.place(issuer, subject) == Ordering::Less) && list.before.as_ref().is_none_or(|before| before.place(issuer, subject) == Ordering::Greater)
    };
    // Rule 1. The list is sorted, so what is in reach is one run of it.
    let first = sorted.iter().position(&within).unwrap_or(sorted.len());
    let reach = sorted.iter().skip(first).take_while(|item| within(item)).count();
    // Rules 2 and 3.
    let skipped = if list.before.is_some() && list.after.is_none() { reach.saturating_sub(count) } else { 0 };
    let taken = reach.min(count);
    let (start, total) = (first + skipped, sorted.len());
    (sorted.into_iter().skip(start).take(taken).collect(), start > 0, start + taken < total)
}

/// One provider, as the list answers it. The rules:
///
/// 1. `provider` is its identity, as `push_image` takes it.
/// 2. `status` is `connected`, `disconnected` or `different_version`.
///    Only a connected one can be pushed to. One that is not says
///    `reason`, where the daemon has one.
/// 3. `version`, `store`, `platforms` and the room it has are what the
///    provider answered the daemon, so they are there only while the
///    daemon holds a connection to it.
/// 4. `store` is whether it keeps a Store, which a push goes into;
///    `store_free_bytes` is the room left in it.
/// 5. `platforms` are the ones it runs containers on: an image of
///    another platform can be pushed to it and not run on it. Absent,
///    it runs no containers.
/// 6. `container_memory_free_bytes` and `container_disk_free_bytes`
///    are the room it has for a container, where it runs them.
fn entry(record: &Record) -> Value {
    let mut entry = Map::new();
    entry.insert("provider".to_string(), json!({ "issuer": record.identity.issuer, "subject": record.identity.subject }));
    if !record.description.is_empty() {
        entry.insert("description".to_string(), json!(record.description));
    }
    if !record.tags.is_empty() {
        entry.insert("tags".to_string(), json!(record.tags));
    }
    entry.insert("enabled".to_string(), json!(record.enabled));
    let (status, info) = match &record.status {
        Status::Connected { info } => ("connected", Some(info)),
        Status::DifferentVersion { info } => ("different_version", Some(info)),
        Status::Disconnected { reason } => {
            if let Some(reason) = reason {
                entry.insert("reason".to_string(), json!(reason));
            }
            ("disconnected", None)
        }
    };
    entry.insert("status".to_string(), json!(status));
    // Rule 3.
    if let Some(info) = info {
        entry.insert("version".to_string(), json!(info.version));
        let store = info.capabilities.images.store.is_some();
        entry.insert("store".to_string(), json!(store));
        if let Some(containers) = &info.capabilities.containers {
            entry.insert("platforms".to_string(), json!(containers.platforms));
        }
        if let Some(capacity) = &record.capacity {
            if store {
                entry.insert("store_free_bytes".to_string(), json!(capacity.images_disk));
            }
            if info.capabilities.containers.is_some() {
                entry.insert("container_memory_free_bytes".to_string(), json!(capacity.container_memory));
                entry.insert("container_disk_free_bytes".to_string(), json!(capacity.container_disk));
            }
        }
    }
    Value::Object(entry)
}

/// Every provider the daemon lets the sandbox see: its list, read to
/// its end, and let go.
async fn records() -> Result<Vec<Record>, String> {
    let handle = Client::new().daemon().await.map_err(|error| format!("the daemon could not be reached: {error}"))?;
    let (mut answers, cancel) = execute(&handle, &Request::default()).await.map_err(|error| format!("the providers could not be asked of the daemon: {error}"))?;
    let mut records: Vec<Record> = Vec::new();
    let outcome = loop {
        match answers.next().await {
            Some(Ok(Answer::Added(record) | Answer::Changed(record))) => {
                records.retain(|known| known.identity != record.identity);
                records.push(record);
            }
            Some(Ok(Answer::Removed(record))) => records.retain(|known| known.identity != record.identity),
            Some(Ok(Answer::Listed)) => break Ok(records),
            Some(Ok(Answer::Forbidden)) => break Err("the daemon does not let the sandbox list its providers".to_string()),
            Some(Ok(Answer::Error(error))) => break Err(error.0.to_string()),
            Some(Err(error)) => break Err(error.to_string()),
            None => break Err("the daemon ended the list before it was whole".to_string()),
        }
    };
    let _ = cancel.cancel().await;
    outcome
}

/// `list_providers`: a page of the daemon's providers, in the list's
/// order, as `providers`; and `more_before` and `more_after`, whether
/// there are providers before the page and after it.
pub async fn list(parameters: List) -> Result<Value, String> {
    if parameters.count == Some(0) {
        return Err("`count` is how many providers to answer at most, and is at least 1".to_string());
    }
    let mut records = records().await?;
    records.sort_by(|a, b| order(&a.identity.issuer, &a.identity.subject, &b.identity.issuer, &b.identity.subject));
    let (page, more_before, more_after) = page(records, &parameters, |record| (&record.identity.issuer, &record.identity.subject));
    Ok(json!({ "providers": page.iter().map(entry).collect::<Vec<_>>(), "more_before": more_before, "more_after": more_after }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A provider of the one issuer, by its subject.
    fn named(subject: &str) -> Provider {
        Provider { issuer: "https://identity.diverge.network".to_string(), subject: subject.to_string() }
    }

    /// The subjects of the page `list` asks for, of the providers
    /// `a` to `e`, and whether there is more either side.
    fn asked(list: List) -> (Vec<String>, bool, bool) {
        let sorted: Vec<Provider> = ["a", "b", "c", "d", "e"].iter().map(|subject| named(subject)).collect();
        let (page, before, after) = page(sorted, &list, |provider| (&provider.issuer, &provider.subject));
        (page.into_iter().map(|provider| provider.subject).collect(), before, after)
    }

    #[test]
    fn the_order_is_alphabetical_by_subject() {
        let mut providers = [named("ronald.provider"), named("Acme.gpu"), named("acme.cpu"), Provider { issuer: "https://a.example".to_string(), subject: "ronald.provider".to_string() }];
        providers.sort_by(|a, b| order(&a.issuer, &a.subject, &b.issuer, &b.subject));
        let subjects: Vec<(&str, &str)> = providers.iter().map(|provider| (provider.subject.as_str(), provider.issuer.as_str())).collect();
        assert_eq!(
            subjects,
            [("acme.cpu", "https://identity.diverge.network"), ("Acme.gpu", "https://identity.diverge.network"), ("ronald.provider", "https://a.example"), ("ronald.provider", "https://identity.diverge.network")]
        );
    }

    #[test]
    fn a_page_of_the_list() {
        let letters = |letters: &[&str]| letters.iter().map(|letter| letter.to_string()).collect::<Vec<_>>();
        // The whole list, and its first two.
        assert_eq!(asked(List::default()), (letters(&["a", "b", "c", "d", "e"]), false, false));
        assert_eq!(asked(List { count: Some(2), ..List::default() }), (letters(&["a", "b"]), false, true));
        // The page after one, and the last page.
        assert_eq!(asked(List { after: Some(named("b")), count: Some(2), ..List::default() }), (letters(&["c", "d"]), true, true));
        assert_eq!(asked(List { after: Some(named("d")), count: Some(2), ..List::default() }), (letters(&["e"]), true, false));
        // The page before one is the one that ends just before it.
        assert_eq!(asked(List { before: Some(named("e")), count: Some(2), ..List::default() }), (letters(&["c", "d"]), true, true));
        assert_eq!(asked(List { before: Some(named("b")), count: Some(2), ..List::default() }), (letters(&["a"]), false, true));
        // Between two, from the first.
        assert_eq!(asked(List { after: Some(named("a")), before: Some(named("e")), count: Some(2) }), (letters(&["b", "c"]), true, true));
        // A provider that is not in the list still marks a place.
        assert_eq!(asked(List { after: Some(named("bb")), count: Some(1), ..List::default() }), (letters(&["c"]), true, true));
        // Nothing in reach.
        assert_eq!(asked(List { after: Some(named("e")), ..List::default() }), (letters(&[]), true, false));
    }

    #[test]
    fn what_a_provider_says() {
        let record: Record = serde_json::from_value(json!({
            "identity": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
            "direction": "incoming",
            "announcement": false,
            "accept_daemons": false,
            "messageable": false,
            "enabled": true,
            "description": "",
            "tags": ["gpu"],
            "created": "2026-01-01T00:00:00Z",
            "creator": { "type": "client", "identity": { "issuer": "https://identity.diverge.network", "subject": "ronald.admin" } },
            "status": { "type": "connected", "info": { "version": "1.0.3", "capabilities": {
                "containers": { "platforms": ["linux/amd64"] },
                "images": { "store": {}, "registries": ["docker.io"] }
            } } },
            "capacity": { "volumes_disk": 1, "images_disk": 2, "container_memory": 3, "container_disk": 4, "fuse_disk": 5 }
        }))
        .expect("a provider's record");
        assert_eq!(
            entry(&record),
            json!({
                "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
                "tags": ["gpu"],
                "enabled": true,
                "status": "connected",
                "version": "1.0.3",
                "store": true,
                "platforms": ["linux/amd64"],
                "store_free_bytes": 2,
                "container_memory_free_bytes": 3,
                "container_disk_free_bytes": 4,
            })
        );
    }
}

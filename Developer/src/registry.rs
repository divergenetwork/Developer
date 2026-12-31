//! `list_registry_accounts`, `list_registry_repositories`,
//! `create_registry_repository`, `set_registry_repository_visibility`
//! and `add_registry_publisher`: what a tool or an agent needs at
//! `registry.diverge.network` before it can be released.
//!
//! An image is released into a **repository**, in the **namespace** of
//! the account that owns it, which is the account's username. A
//! release made by GitHub Actions is let in by a **trusted
//! publisher**: the one GitHub repository whose workflow may push to
//! that repository, with no secret kept anywhere.
//!
//! The rules:
//!
//! 1. **Every call names the account it acts as**, by its username or
//!    as `<issuer>.<id>`. It is an account the identity tool of this
//!    tool's namespace keeps, and no other: see
//!    [`identity`](crate::identity).
//! 2. **The namespace is the account's own**, its username, and is not
//!    named apart from it: an account makes repositories in the
//!    namespace it owns.
//! 3. **The registry is asked directly**, over HTTPS, with the
//!    account's credential. What it refuses is said as it said it.

use reqwest::Method;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::identity::{self, Credential};
use crate::page::{self, Asked};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::why::For;

/// The registry's API.
const REGISTRY: &str = "https://registry.diverge.network";

/// `list_registry_accounts`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Accounts {
    /// List only the accounts after this one, by `account`. The last
    /// `account` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the accounts before this one, by `account`. Alone,
    /// it asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// What a list of repositories is ordered by: the highest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    /// The newest made first.
    Created,
    /// The last pushed to first.
    Updated,
    /// The most starred first.
    Stars,
    /// The most pulled first.
    Pulls,
}

impl SortBy {
    /// The order's name, as the registry reads it.
    fn name(self) -> &'static str {
        match self {
            SortBy::Created => "created",
            SortBy::Updated => "updated",
            SortBy::Stars => "stars",
            SortBy::Pulls => "pulls",
        }
    }
}

/// `list_registry_repositories`' parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Repositories {
    /// The account whose repositories are listed, and who reads them:
    /// its username, or `<issuer>.<id>`. They are the repositories of
    /// its own namespace, the private ones among them.
    pub account: String,
    /// What they are ordered by, the highest first: `created`,
    /// `updated`, `stars` or `pulls`.
    pub sort_by: SortBy,
    /// Which page, from 1: a page is 10 repositories. Absent, the
    /// first.
    #[serde(default)]
    pub page: Option<u64>,
}

/// `set_registry_repository_visibility`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Visibility {
    /// The account that owns the repository: its username, or
    /// `<issuer>.<id>`.
    pub account: String,
    /// The repository's name in that account's namespace.
    pub repository: String,
    /// Whether only the account may read it from now on: `true` makes
    /// it private, and `false` public, for anyone to pull.
    pub private: bool,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// `create_registry_repository`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateRepository {
    /// The account that makes the repository, and owns it: its
    /// username, or `<issuer>.<id>` as the identity tool's
    /// `list_accounts` names it. The repository is made in that
    /// account's namespace, which is its username.
    pub account: String,
    /// The repository's name in that namespace, as `my-tool` is: the
    /// image is then `registry.diverge.network/<username>/<name>`.
    pub name: String,
    /// Whether only the account may read it. Absent, `false`: anyone
    /// may pull the image, which is what a tool or an agent that
    /// others are to use needs.
    #[serde(default)]
    pub private: Option<bool>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// `add_registry_publisher`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AddPublisher {
    /// The account that owns the repository: its username, or
    /// `<issuer>.<id>`.
    pub account: String,
    /// The repository's name in that account's namespace.
    pub repository: String,
    /// The id at GitHub of the user or organization that owns the
    /// GitHub repository: a number, which never changes.
    /// `gh api repos/<owner>/<repo> --jq .owner.id` answers it.
    pub owner_id: u64,
    /// The GitHub repository's own id: a number, which never changes.
    /// `gh api repos/<owner>/<repo> --jq .id` answers it.
    pub repository_id: u64,
    /// The GitHub Actions environment the release job runs in, where
    /// only a job of that environment is to be let in. Absent, a job
    /// of any environment, and of none, is.
    #[serde(default)]
    pub environment: Option<String>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// Whether `name` may be one part of a path at the registry.
fn named(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && !name.contains(['/', '?', '#', '%', ' ']) && name != "." && name != ".."
}

/// What the registry refused with, said as it said it.
fn refused(status: u16, body: &[u8]) -> String {
    let said: Vec<String> = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|body| body.get("errors").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|error| Some(format!("{}: {}", error.get("code")?.as_str()?, error.get("message").and_then(Value::as_str).unwrap_or_default())))
        .collect();
    if said.is_empty() { format!("the registry answered {status}: {}", String::from_utf8_lossy(body)) } else { format!("the registry refused, {status}: {}", said.join("; ")) }
}

/// Ask the registry for the path `segments`, with `query` and `body`
/// where there are any, as the account of `credential`, and answer
/// what it answered: rule 3.
async fn ask(http: &reqwest::Client, method: Method, segments: &[&str], query: &[(&str, String)], body: Option<&Value>, credential: &Credential) -> Result<Value, String> {
    let unreachable = |error: &dyn std::fmt::Display| format!("the registry could not be asked: {error}");
    let mut url = reqwest::Url::parse(REGISTRY).map_err(|error| unreachable(&error))?;
    url.path_segments_mut().map_err(|()| unreachable(&"its address has no path"))?.pop_if_empty().extend(segments);
    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query.iter().map(|(name, value)| (*name, value.as_str())));
    }
    let mut request = http.request(method, url).header(reqwest::header::ACCEPT, "application/json").header(reqwest::header::AUTHORIZATION, credential.bearer());
    if let Some(body) = body {
        request = request.json(body);
    }
    let response = request.send().await.map_err(|error| unreachable(&error))?;
    let status = response.status().as_u16();
    let answered = response.bytes().await.map_err(|error| unreachable(&error))?;
    if !(200..300).contains(&status) {
        return Err(refused(status, &answered));
    }
    serde_json::from_slice(&answered).map_err(|error| format!("the registry answered what does not read as JSON: {error}"))
}

/// `list_registry_accounts`: the accounts these tools may act as, as
/// `accounts`, sorted by `account`, with `more_before` and
/// `more_after`. They are the accounts the identity tool of this
/// tool's namespace keeps, asked of it now. Each has `account`, which
/// names it here; `issuer` and `id`; `username`, the namespace it owns
/// at the registry, or null where it has set none and so owns none;
/// and `added`. No token is answered.
pub async fn accounts(state: &Shared, owner: &Owner, parameters: Accounts) -> Result<Value, String> {
    let accounts = identity::accounts(state, For::agent(owner)).await?;
    let asked = Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(accounts, asked, |sorted, cursor| page::by_key(sorted, cursor, |account| &account.account))?;
    Ok(page::answered("accounts", page.iter().map(|account| json!(account)).collect(), more_before, more_after))
}

/// `list_registry_repositories`: the repositories of the account's own
/// namespace, a page of ten at a time, read as the account, so that
/// its private ones are among them. It answers `namespace`;
/// `repositories`, each as the registry states one, with its `name`,
/// `is_private`, `type`, `star_count`, `pull_count`,
/// `latest_diverge_version`, `date_registered` and `last_updated`;
/// `count`, how many there are in all; `page`; and `more_before` and
/// `more_after`.
pub async fn repositories(state: &Shared, owner: &Owner, parameters: Repositories) -> Result<Value, String> {
    let page = match parameters.page {
        Some(0) => return Err("`page` is from 1".to_string()),
        page => page.unwrap_or(1),
    };
    let why = For::agent(owner);
    let credential = identity::of(state, parameters.account.trim(), why).await?;
    let namespace = credential.namespace()?;
    let query = [("sort_by", parameters.sort_by.name().to_string()), ("page", page.to_string())];
    let answered = ask(&state.http, Method::GET, &["namespaces", namespace, "repositories"], &query, None, &credential).await?;
    Ok(json!({
        "namespace": namespace,
        "repositories": answered.get("results").cloned().unwrap_or_else(|| json!([])),
        "count": answered.get("count").cloned().unwrap_or(Value::Null),
        "page": page,
        "more_before": answered.get("previous").is_some_and(|previous| !previous.is_null()),
        "more_after": answered.get("next").is_some_and(|next| !next.is_null()),
    }))
}

/// `set_registry_repository_visibility`: a repository of the account's
/// made private, or public. Nothing else of it changes. It answers
/// the repository, as the registry states it now.
pub async fn visibility(state: &Shared, owner: &Owner, parameters: Visibility) -> Result<Value, String> {
    if !named(&parameters.repository) {
        return Err(format!("`repository` is a repository's name, as `my-tool` is, and {:?} is not", parameters.repository));
    }
    let why = For::asked(owner, &parameters.justification)?.noting("It is then used to change who may read a repository of the account's at registry.diverge.network.");
    let credential = identity::of(state, parameters.account.trim(), why).await?;
    let namespace = credential.namespace()?;
    ask(&state.http, Method::PATCH, &["namespaces", namespace, "repositories", &parameters.repository], &[], Some(&json!({ "is_private": parameters.private })), &credential).await
}

/// `create_registry_repository`: a repository, made in the account's own
/// namespace. It answers `namespace`, `repository`, `private`, and
/// `image`, the name the image is published and pulled by.
pub async fn create_registry_repository(state: &Shared, owner: &Owner, parameters: CreateRepository) -> Result<Value, String> {
    if !named(&parameters.name) {
        return Err(format!("`name` is a repository's name, as `my-tool` is, and {:?} is not", parameters.name));
    }
    let why = For::asked(owner, &parameters.justification)?.noting("It is then used to make a repository of the account's at registry.diverge.network.");
    let credential = identity::of(state, parameters.account.trim(), why).await?;
    // Rule 2.
    let namespace = credential.namespace()?;
    let private = parameters.private.unwrap_or(false);
    ask(&state.http, Method::POST, &["namespaces", namespace, "repositories"], &[], Some(&json!({ "name": parameters.name, "is_private": private })), &credential).await?;
    Ok(json!({ "namespace": namespace, "repository": parameters.name, "private": private, "image": format!("registry.diverge.network/{namespace}/{}", parameters.name) }))
}

/// `add_registry_publisher`: a GitHub repository, named as the one whose
/// workflow may publish to a repository of the account's. It answers
/// what the registry answered: the publisher, with its `id`.
pub async fn add_registry_publisher(state: &Shared, owner: &Owner, parameters: AddPublisher) -> Result<Value, String> {
    if !named(&parameters.repository) {
        return Err(format!("`repository` is a repository's name, as `my-tool` is, and {:?} is not", parameters.repository));
    }
    if parameters.owner_id == 0 || parameters.repository_id == 0 {
        return Err("`owner_id` and `repository_id` are GitHub's ids: numbers above zero".to_string());
    }
    if parameters.environment.as_deref().is_some_and(|environment| environment.trim().is_empty()) {
        return Err("`environment` is a GitHub Actions environment's name, and is not empty: leave it out to let in a job of any".to_string());
    }
    let why = For::asked(owner, &parameters.justification)?.noting("It is then used to let a GitHub repository publish to one of the account's at registry.diverge.network.");
    let credential = identity::of(state, parameters.account.trim(), why).await?;
    let namespace = credential.namespace()?;
    let mut body = json!({ "kind": "github", "owner_id": parameters.owner_id, "repository_id": parameters.repository_id });
    if let Some(environment) = &parameters.environment {
        body["environment"] = json!(environment);
    }
    ask(&state.http, Method::POST, &["namespaces", namespace, "repositories", &parameters.repository, "publishers"], &[], Some(&body), &credential).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_read() {
        let create: CreateRepository = serde_json::from_value(json!({ "justification": "why", "account": "ronald", "name": "my-tool" })).expect("an account and a name");
        assert_eq!(create.private, None);
        assert!(serde_json::from_value::<CreateRepository>(json!({ "justification": "why", "name": "my-tool" })).is_err());
        assert!(serde_json::from_value::<CreateRepository>(json!({ "justification": "why", "account": "ronald", "name": "my-tool", "namespace": "other" })).is_err());
        let add: AddPublisher = serde_json::from_value(json!({ "justification": "why", "account": "ronald", "repository": "my-tool", "owner_id": 7, "repository_id": 9 })).expect("the ids");
        assert_eq!(add.environment, None);
        assert!(serde_json::from_value::<AddPublisher>(json!({ "justification": "why", "account": "ronald", "repository": "my-tool", "owner_id": 7 })).is_err());
        let list: Repositories = serde_json::from_value(json!({ "account": "ronald", "sort_by": "updated" })).expect("an account and an order");
        assert_eq!((list.sort_by, list.page), (SortBy::Updated, None));
        assert!(serde_json::from_value::<Repositories>(json!({ "account": "ronald", "sort_by": "pulls", "page": 2 })).is_ok());
        // The order is always said.
        assert!(serde_json::from_value::<Repositories>(json!({ "account": "ronald" })).is_err());
        assert!(serde_json::from_value::<Repositories>(json!({ "account": "ronald", "sort_by": "name" })).is_err());
        // Which way it goes is always said.
        assert!(serde_json::from_value::<Visibility>(json!({ "justification": "why", "account": "ronald", "repository": "my-tool", "private": true })).is_ok());
        assert!(serde_json::from_value::<Visibility>(json!({ "justification": "why", "account": "ronald", "repository": "my-tool" })).is_err());
    }

    #[test]
    fn a_refusal_is_said_as_the_registry_said_it() {
        assert_eq!(refused(409, br#"{"errors":[{"code":"NAME_INVALID","message":"a repository of that name exists"}]}"#), "the registry refused, 409: NAME_INVALID: a repository of that name exists");
        assert_eq!(refused(502, b"bad gateway"), "the registry answered 502: bad gateway");
    }

    #[test]
    fn what_a_name_may_be_in_a_path() {
        for name in ["ronald", "my-tool", "a.b_c"] {
            assert!(named(name), "{name}");
        }
        for name in ["", "a/b", "..", "a b", "a?b", "a%2fb"] {
            assert!(!named(name), "{name}");
        }
    }
}

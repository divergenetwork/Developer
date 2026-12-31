//! The identity tool, as this tool asks it: an account's credential
//! at `registry.diverge.network`.
//!
//! The registry takes an account's own token, the GitHub or Google
//! sign-in that `identity.diverge.network` knows it by. This tool
//! keeps no such account. The identity tool,
//! Identity-Diverge-Network, does, and answers a token for one over
//! its API, which this tool reaches through the civilization, as itself.
//!
//! The rules:
//!
//! 1. **The identity tool asked is the one this tool's arguments name**,
//!    by its template's id, as `identity_diverge_network`. Named by none,
//!    there is no account to act as, and that is said.
//! 2. **It must be there already**: a request to a tool makes none. It is
//!    one tool for every agent that has it.
//! 3. **An account is named two ways**: by its username, as `ronald`
//!    is, which is the namespace it owns at the registry; or as the
//!    identity tool's `list_accounts` names it, `<issuer>.<id>`, as
//!    `github.12345` is. A username has no period, so the two are
//!    told apart by one.
//! 4. **Nothing is kept here.** Each credential is asked for when it
//!    is used: the identity tool keeps its tokens good, and says when
//!    an account is gone.

use diverge_sdk::civilization::endpoints::tools::api::client::execute::execute;
use diverge_sdk::civilization::endpoints::tools::api::client::request::Frame as Request;
use diverge_sdk::civilization::endpoints::tools::api::server::response::Frame as Answer;
use diverge_sdk::civilization::reference::{Owner, Tool};
use diverge_sdk::shared::containers::api::request::Head;
use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};

use crate::fault::{Fault, once_more};
use crate::register;
use crate::state::Shared;
use crate::why::For;

/// An account's credential at the registry, as the identity tool
/// answers it. It has no `Debug`: its token is the account.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Credential {
    /// The account, written `<issuer>.<id>`.
    pub account: String,
    /// The account's issuer, by name: `github` or `google`. It is what
    /// the token is presented with.
    pub issuer: String,
    /// The account's username, which is the namespace it owns at the
    /// registry. Null where it has set none.
    #[serde(default)]
    pub username: Option<String>,
    /// The token of that issuer's the registry takes, good now.
    pub token: String,
    /// When the token expires, in seconds since 1970, where it does.
    #[serde(default)]
    pub expires: Option<i64>,
}

impl Credential {
    /// The credential, as a request's `Authorization` carries it.
    pub fn bearer(&self) -> String {
        format!("Bearer {}:{}", self.issuer, self.token)
    }

    /// The namespace the account owns at the registry: its username.
    /// An account that has set none owns none.
    pub fn namespace(&self) -> Result<&str, String> {
        self.username.as_deref().ok_or_else(|| format!("the account {} has no username at identity.diverge.network, so it owns no namespace at the registry: the identity tool's `set_account_username` sets one", self.account))
    }
}

/// The path of the identity tool's API that answers the token of
/// `account`: rule 3. `None` for what names no account.
fn path(account: &str) -> Option<String> {
    let safe = |part: &str| !part.is_empty() && part.len() <= 128 && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    if !safe(account) {
        return None;
    }
    Some(if account.contains('.') { format!("/api/accounts/{account}/token") } else { format!("/api/usernames/{account}/token") })
}

/// The path of the identity tool's API that answers its accounts.
const ACCOUNTS: &str = "/api/accounts";

/// One account the identity tool keeps, as it lists it: no token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// The account, written `<issuer>.<id>`.
    pub account: String,
    /// Its issuer's name: `github` or `google`.
    pub issuer: String,
    /// Its id at that issuer.
    pub id: String,
    /// Its username, which is the namespace it owns at the registry,
    /// or null where it has set none.
    #[serde(default)]
    pub username: Option<String>,
    /// When it was signed in at the identity tool, in seconds since
    /// 1970.
    pub added: i64,
}

/// The identity tool's answer of its accounts.
#[derive(Deserialize)]
struct Listed {
    accounts: Vec<Account>,
}

/// What an answer the identity tool refused with says, in its own
/// words.
fn why(body: &[u8]) -> String {
    serde_json::from_slice::<serde_json::Value>(body).ok().and_then(|body| body.get("error").and_then(serde_json::Value::as_str).map(str::to_string)).unwrap_or_else(|| String::from_utf8_lossy(body).into_owned())
}

/// Ask the identity tool `template` for `path` of its API: one request,
/// through the civilization. It answers the status and the body.
async fn get(state: &Shared, template: &str, path: &str, why: For<'_>, doing: &str) -> Result<(u16, Vec<u8>), Fault> {
    let request = &Request { justification: Some(why.says(doing)), relay: None, tool: Tool { template: template.to_string(), owner: Owner::Template }, head: Head { method: "GET".to_string(), path: path.to_string(), headers: Vec::new() } };
    let (mut answers, api) = state.civilization.open(&state.client, |handle| async move { execute(&handle, request).await }).await?;
    // The request has no body, and is not served until that is said. It
    // fails where the answer is here already, as a refusal is, and the
    // answer is what says why.
    let _ = api.end().await;
    let (mut status, mut body) = (None, Vec::new());
    while let Some(answer) = answers.next().await {
        match answer.map_err(|error| Fault::Settled(format!("the identity tool's answer did not arrive: {error}")))? {
            Answer::Head(head) => status = Some(head.status),
            Answer::Body(bytes) => body.extend_from_slice(&bytes),
            Answer::NotFound => return Err(Fault::Settled(format!("the civilization has no tool of the template {template}, which this tool's `identity_diverge_network` names: an agent is given the identity tool first"))),
            Answer::NoApi => return Err(Fault::Settled(format!("the tool of the template {template}, which this tool's `identity_diverge_network` names, serves no API, so it is no identity tool"))),
            Answer::Unauthorized => return Err(Fault::refused(doing, None)),
            Answer::UnauthorizedWithMessage(message) => return Err(Fault::refused(doing, Some(message))),
            Answer::UnauthorizedWithError(error) => return Err(Fault::undecided(doing, &error)),
            Answer::Error(error) => return Err(Fault::failed(doing, &error)),
        }
    }
    status.map(|status| (status, body)).ok_or_else(|| Fault::Settled("the identity tool answered nothing".to_string()))
}

/// Ask the identity tool this tool's arguments name: rules 1 and 2.
async fn ask(state: &Shared, path: &str, why: For<'_>, doing: &str) -> Result<(u16, Vec<u8>), String> {
    let template = register::registered()?.arguments.identity_diverge_network.as_deref().ok_or("this Developer tool was made with no identity tool, so it has no account at registry.diverge.network: its `identity_diverge_network` argument names one")?;
    Ok(once_more(|| get(state, template, path, why, doing)).await?)
}

/// The credential of `account`, good now. Rule 4.
pub async fn of(state: &Shared, account: &str, why: For<'_>) -> Result<Credential, String> {
    let path = path(account).ok_or_else(|| format!("`account` is an account's username, or the account as the identity tool names it, `<issuer>.<id>`, and {account:?} is neither"))?;
    match ask(state, &path, why, &format!("have the token of the registry.diverge.network account {account}")).await? {
        (200, body) => serde_json::from_slice(&body).map_err(|error| format!("the identity tool answered a token that does not read: {error}")),
        // An account it does not keep, and one signed out at its
        // issuer, are said as the identity tool said them.
        (404 | 409, body) => Err(format!("the identity tool has no credential for the account {account}: {}", self::why(&body))),
        (status, body) => Err(format!("the identity tool answered {status}: {}", self::why(&body))),
    }
}

/// Every account the identity tool keeps, sorted by `account`, with no
/// token.
pub async fn accounts(state: &Shared, why: For<'_>) -> Result<Vec<Account>, String> {
    match ask(state, ACCOUNTS, why, "list the registry.diverge.network accounts").await? {
        (200, body) => {
            let mut accounts = serde_json::from_slice::<Listed>(&body).map(|listed| listed.accounts).map_err(|error| format!("the identity tool answered accounts that do not read: {error}"))?;
            accounts.sort_by(|a, b| a.account.cmp(&b.account));
            Ok(accounts)
        }
        (status, body) => Err(format!("the identity tool did not answer its accounts ({status}): {}", self::why(&body))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_named_by_its_username_or_as_the_identity_tool_names_it() {
        assert_eq!(path("ronald").as_deref(), Some("/api/usernames/ronald/token"));
        assert_eq!(path("github.12345").as_deref(), Some("/api/accounts/github.12345/token"));
        for account in ["", "a/b", "a b", "ronald?x", "../x"] {
            assert_eq!(path(account), None, "{account}");
        }
    }

    #[test]
    fn the_accounts_are_read_with_no_token() {
        let listed: Listed = serde_json::from_str(r#"{"accounts":[{"account":"github.12345","issuer":"github","id":"12345","username":"ronald","added":7},{"account":"google.9","issuer":"google","id":"9","username":null,"added":8}]}"#).expect("the identity tool's answer");
        assert_eq!(listed.accounts[0], Account { account: "github.12345".to_string(), issuer: "github".to_string(), id: "12345".to_string(), username: Some("ronald".to_string()), added: 7 });
        assert_eq!(listed.accounts[1].username, None);
        assert_eq!(why(br#"{"error":"the public is not served"}"#), "the public is not served");
    }

    #[test]
    fn a_credential_is_presented_with_its_issuer_and_owns_its_username() {
        let credential: Credential = serde_json::from_str(r#"{"account":"github.12345","issuer":"github","username":"ronald","token":"gho_x","expires":null}"#).expect("the identity tool's answer");
        assert_eq!(credential.bearer(), "Bearer github:gho_x");
        assert_eq!(credential.namespace(), Ok("ronald"));
        let unnamed: Credential = serde_json::from_str(r#"{"account":"github.7","issuer":"github","username":null,"token":"t","expires":9}"#).expect("an account with no username");
        assert!(unnamed.namespace().is_err());
    }
}

//! The identity tool, as this tool asks it: an account's credential
//! at `registry.diverge.network`.
//!
//! The registry takes an account's own token, the GitHub or Google
//! sign-in that `identity.diverge.network` knows it by. This tool
//! keeps no such account. The identity tool,
//! Identity-Diverge-Network, does, and answers a token for one over
//! its API, which this tool reaches through the daemon, as itself.
//!
//! The rules:
//!
//! 1. **The identity tool asked is the one of this tool's own
//!    namespace**, and no other. The identity tool is made with a
//!    namespace, as this tool is, and keeps that namespace's accounts
//!    alone. This tool names it by the id of its template, which is
//!    made from the namespace: so it asks for, and reaches, the
//!    accounts of its own namespace, and has no name for another's.
//! 2. **The identity tool is a dependency tool, shared**: one for
//!    every agent that declares it. An agent declares exactly
//!    [`template`], or this tool finds no identity tool: the same
//!    image, nothing beyond what the image needs, and the namespace.
//! 3. **An account is named two ways**: by its username, as `ronald`
//!    is, which is the namespace it owns at the registry; or as the
//!    identity tool's `list_accounts` names it, `<issuer>.<id>`, as
//!    `github.12345` is. A username has no period, so the two are
//!    told apart by one.
//! 4. **Nothing is kept here.** Each credential is asked for when it
//!    is used: the identity tool keeps its tokens good, and says when
//!    an account is gone.

use std::sync::OnceLock;

use diverge_sdk::daemon::endpoints::dependency_tools::api::client::execute::execute;
use diverge_sdk::daemon::endpoints::dependency_tools::api::client::request::Frame as Request;
use diverge_sdk::daemon::endpoints::dependency_tools::api::server::response::Frame as Answer;
use diverge_sdk::daemon::reference::{Dependency, Owner};
use diverge_sdk::shared::canonical;
use diverge_sdk::shared::containers::api::request::Head;
use diverge_sdk::shared::containers::dependencies::Template;
use diverge_sdk::shared::containers::request::{Image, Reference};
use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

use crate::state::Shared;

/// The identity tool's image: Identity-Diverge-Network 1.0.2, by its
/// digest. A release of the identity tool this tool is to ask is a
/// new digest here, and a release of this tool.
pub const DIGEST: &str = "sha256:81082bcce52afb7c600f35787d576901d1ec6005eb3b2911f98a818cf695d682";

/// The registry the identity tool's image is fetched from.
pub const REGISTRY: &str = "registry.diverge.network";

/// The identity tool's repository there. It is no part of the
/// template's id: a reference says where the bytes are, not what the
/// tool is.
pub const REPOSITORY: &str = "diverge/identity-diverge-network";

/// The identity tool of `namespace`, as an agent declares it: its
/// dependency template. Rule 2.
pub fn template(namespace: &str) -> Template {
    Template {
        image: Image { digest: DIGEST.to_string(), references: vec![Reference { registry: REGISTRY.to_string(), name: REPOSITORY.to_string() }] },
        extra_memory: 0,
        extra_disk: 0,
        arguments: serde_json::json!({ "namespace": namespace }),
        provider: None,
        fuse_file_mounts: Vec::new(),
        fuse_directory_mounts: Vec::new(),
        agent_fuse_file_mounts: Vec::new(),
        agent_fuse_directory_mounts: Vec::new(),
        expose: Vec::new(),
    }
}

/// The identity tool of `namespace`, as the daemon names it: the id of
/// [`template`], which is the lowercase hexadecimal SHA-256 of the
/// template's canonical bytes, its image's references left out.
pub fn id_of(namespace: &str) -> String {
    // A template of strings and numbers always serializes.
    let bytes = canonical::bytes(&template(namespace).hashed()).unwrap_or_default();
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The identity tool this tool asks, by its id: rule 1. Kept at
/// registration, and the same from then on.
static ASKED: OnceLock<String> = OnceLock::new();

/// Keep the identity tool of `namespace` as the one this tool asks,
/// and answer its id. Called once, at registration.
pub fn asks(namespace: &str) -> &'static str {
    ASKED.get_or_init(|| id_of(namespace))
}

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

/// Why a credential was not had: the status an API of this tool's
/// answers it with, and why.
pub type Refused = (u16, String);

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

/// Ask the identity tool of this tool's namespace for `path` of its
/// API: one request, through the daemon. It answers the status and
/// the body. Rules 1 and 2.
async fn get(state: &Shared, path: String) -> Result<(u16, Vec<u8>), Refused> {
    let asked = ASKED.get().ok_or_else(|| (502, "the tool is not registered yet, so it has no identity tool to ask".to_string()))?;
    let request = &Request { dependency: Dependency { template: asked.clone(), owner: Owner::Template }, head: Head { method: "GET".to_string(), path, headers: Vec::new() }, relay: None };
    let unreachable = |why: String| (502, why);
    let (mut answers, api) = state.daemon.open(&state.client, "the identity tool", |handle| async move { execute(&handle, request).await }).await.map_err(unreachable)?;
    // The request has no body.
    api.end().await.map_err(|error| unreachable(format!("the identity tool could not be asked: {error}")))?;
    let (mut status, mut body) = (None, Vec::new());
    while let Some(answer) = answers.next().await {
        match answer.map_err(|error| unreachable(format!("the identity tool's answer did not arrive: {error}")))? {
            Answer::Head(head) => status = Some(head.status),
            Answer::Body(bytes) => body.extend_from_slice(&bytes),
            Answer::NotFound => return Err(unreachable("the daemon has no identity tool of this tool's namespace to ask: an agent declares it as a dependency, exactly as this tool's document says, and none has".to_string())),
            Answer::Forbidden => return Err(unreachable("the daemon does not let this tool use the identity tool's API".to_string())),
            Answer::NoApi => return Err(unreachable("the tool the daemon has under the identity tool's template serves no API".to_string())),
            Answer::Error(error) => return Err(unreachable(format!("the identity tool could not be asked: {}", error.0))),
        }
    }
    status.map(|status| (status, body)).ok_or_else(|| unreachable("the identity tool answered nothing".to_string()))
}

/// The credential of `account`, good now. Rule 4.
pub async fn of(state: &Shared, account: &str) -> Result<Credential, Refused> {
    let path = path(account).ok_or_else(|| (404, format!("`account` is an account's username, or the account as the identity tool names it, `<issuer>.<id>`, and {account:?} is neither")))?;
    match get(state, path).await? {
        (200, body) => serde_json::from_slice(&body).map_err(|error| (502, format!("the identity tool answered a token that does not read: {error}"))),
        // An account it does not keep, and one signed out at its
        // issuer, are said as the identity tool said them.
        (status @ (404 | 409), body) => Err((status, format!("the identity tool has no credential for the account {account}: {}", why(&body)))),
        (status, body) => Err((502, format!("the identity tool answered {status}: {}", why(&body)))),
    }
}

/// Every account the identity tool of this tool's namespace keeps,
/// sorted by `account`, with no token.
pub async fn accounts(state: &Shared) -> Result<Vec<Account>, String> {
    match get(state, ACCOUNTS.to_string()).await.map_err(|(_, why)| why)? {
        (200, body) => {
            let mut accounts = serde_json::from_slice::<Listed>(&body).map(|listed| listed.accounts).map_err(|error| format!("the identity tool answered accounts that do not read: {error}"))?;
            accounts.sort_by(|a, b| a.account.cmp(&b.account));
            Ok(accounts)
        }
        (status, body) => Err(format!("the identity tool did not answer its accounts ({status}): {}", why(&body))),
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
    fn the_identity_tool_asked_is_the_one_of_the_namespace() {
        // The template, as it is hashed: no reference, and no member that is absent.
        let hashed = String::from_utf8(canonical::bytes(&template("my-team").hashed()).expect("the template serializes")).expect("JSON is text");
        assert_eq!(hashed, format!(r#"{{"arguments":{{"namespace":"my-team"}},"extra_disk":0,"extra_memory":0,"image":{{"digest":"{DIGEST}"}}}}"#));
        let id = id_of("my-team");
        assert!(id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)), "{id}");
        // Another namespace is another tool, which this one has no name for.
        assert_ne!(id, id_of("other-team"));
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

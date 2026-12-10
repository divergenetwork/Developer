//! `push_image`: an image put into the daemon's Store on a provider,
//! and kept as the calling agent's.
//!
//! An agent or a tool is made from an image a provider holds. This is
//! how an image an agent built comes to be there, and how this tool
//! knows whose it is. The rules:
//!
//! 1. **An image is pushed from a source the calling agent owns**: a
//!    sandbox it deployed, where the image was built; or another
//!    provider, where the agent already owns it.
//! 2. **From a sandbox, this tool is only a relay**: see
//!    [`relay`](crate::relay). The sandbox writes the image out and
//!    answers what the provider asks, the proof included, and this tool
//!    passes each ask on. The digest pushed is the digest of the image
//!    as the sandbox wrote it out, which is the one named unless
//!    writing it out changed its manifest.
//! 3. **A push that ends with the image on the provider makes it the
//!    agent's there**: see [`owned`](crate::owned). So does one that
//!    found it there already, where nothing moved.
//! 4. **This tool brought an image onto a provider only where the
//!    daemon said it was not there before the push**, and the push then
//!    put it there. Where the daemon could not say, it is taken to have
//!    been there: this tool never removes what it may not have brought.
//! 5. **Any other end is the tool's error, in words**, and nothing is
//!    kept. Where a layer did not arrive whole, that is what is said,
//!    and not only that the provider found the image malformed.

use std::sync::Arc;

use diverge_sdk::daemon::endpoints::images::push::client::execute::execute;
use diverge_sdk::daemon::endpoints::images::push::client::request::{Frame as Request, Source as From};
use diverge_sdk::daemon::endpoints::images::push::server::response::Frame as Answer;
use diverge_sdk::provider::client::OciStore;
use diverge_sdk::shared::containers::request::Image;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::owned::{self, Whose};
use crate::providers::Provider;
use crate::register;
use crate::relay::{self, Relay, Sandbox};
use crate::sandboxes::{ATTACHED, Owner, Which};
use crate::state::Shared;
use crate::store::failed;
use crate::sync::{self, Seen};

/// `push_image`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Push {
    /// The provider the image is pushed to, by its identity:
    /// `list_providers` lists them.
    pub provider: Provider,
    /// Where the image is pushed from.
    pub source: Source,
}

/// Where an image is pushed from: rule 1.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Source {
    /// A sandbox of the calling agent's, where the image was built.
    Sandbox {
        /// The sandbox, by its name: `list_sandboxes` lists them.
        sandbox: String,
        /// The image, by its digest in the sandbox: the one its
        /// `build_image` answered, or one its `list_images` lists.
        digest: String,
    },
}

/// What is wrong with `digest` as it is written, if anything.
fn refused(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:").unwrap_or("");
    (hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| format!("`digest` is an image's digest, `sha256:` and 64 hexadecimal characters, and {digest:?} is not"))
}

/// What is wrong with `provider` as it is written, if anything.
pub fn unnamed(provider: &Provider) -> Option<String> {
    (provider.issuer.is_empty() || provider.subject.is_empty()).then(|| "`provider` is a provider's identity: its `issuer` and its `subject`, neither empty".to_string())
}

/// How a push ended well: rule 3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Landed {
    /// The digest the image is held under.
    pub digest: String,
    /// The platforms of it the provider holds by this push.
    pub platforms: Vec<String>,
    /// How many bytes moved, where any did.
    pub bytes: Option<u64>,
    /// Whether anything moved: false where the provider held it
    /// already.
    pub pushed: bool,
}

/// Why a push did not end with the image on the provider: rule 5, in
/// the daemon's word for it.
fn why(answer: Option<Result<Answer, String>>, platforms: &[String]) -> String {
    match answer {
        Some(Ok(Answer::InsufficientCapacity)) => "the provider's Store has no room for it".to_string(),
        Some(Ok(Answer::Unavailable)) => "the provider asked for a part of the image and was not answered".to_string(),
        Some(Ok(Answer::ProofFailed)) => "the provider could not be shown that the image is held whole".to_string(),
        Some(Ok(Answer::Malformed)) => "the provider does not take the image as it was sent".to_string(),
        Some(Ok(Answer::Unsupported)) => "the provider keeps no Store".to_string(),
        Some(Ok(Answer::Forbidden)) => "the daemon does not let this tool push to that provider".to_string(),
        Some(Ok(Answer::NotFound)) => "the daemon has no record of that provider".to_string(),
        Some(Ok(Answer::PlatformNotFound)) => format!("the provider did not find the platform {} in the image", platforms.join(", ")),
        Some(Ok(Answer::Error(error))) => error.0.to_string(),
        Some(Err(error)) => error,
        // Not an end: said only where the daemon ended on one.
        Some(Ok(Answer::Blob(_) | Answer::Added(_) | Answer::Pushed(_) | Answer::Exists(_))) | None => "the daemon ended the push before saying how it ended".to_string(),
    }
}

/// Push the image `digest`, of `platforms`, to `provider`, with `store`
/// answering what the provider asks where `from` is the client: the
/// daemon's `images::push`, read to its end. Rules 3 and 5.
pub async fn pushed<O: OciStore + 'static>(state: &Shared, provider: &Provider, digest: &str, platforms: &[String], from: From, store: Arc<O>) -> Result<Landed, String> {
    let request = &Request { provider: sync::identity(provider), image: Image { digest: digest.to_string(), references: Vec::new() }, source: from, platforms: platforms.to_vec(), relay: None };
    let mut answers = state
        .daemon
        .open(&state.client, "the push", |handle| {
            let store = store.clone();
            async move { execute(&handle, request, store).await }
        })
        .await?;
    loop {
        match answers.next().await {
            // Progress: a blob the provider took, platforms it now holds.
            Some(Ok(Answer::Blob(_) | Answer::Added(_))) => {}
            Some(Ok(Answer::Pushed(pushed))) => return Ok(Landed { digest: pushed.digest, platforms: pushed.platforms, bytes: Some(pushed.bytes), pushed: true }),
            Some(Ok(Answer::Exists(exists))) => return Ok(Landed { digest: exists.digest, platforms: platforms.to_vec(), bytes: None, pushed: false }),
            other => return Err(why(other.map(|answer| answer.map_err(|error| error.to_string())), platforms)),
        }
    }
}

/// The image that landed is `whose`, on `provider`: rules 3 and 4.
/// `was_there` is whether the daemon said it was there before the push.
pub async fn kept(state: &Shared, whose: Whose<'_>, provider: &Provider, landed: &Landed, was_there: bool, origin: &Value) -> Result<(), String> {
    let mut transaction = state.store.pool(&state.client).await?.begin().await.map_err(failed)?;
    owned::lock(&mut transaction, provider, &landed.digest).await?;
    owned::keep(&mut transaction, whose, provider, &landed.digest, &landed.platforms, landed.bytes, origin).await?;
    // Rule 4.
    if landed.pushed && !was_there {
        owned::bring(&mut transaction, provider, &landed.digest).await?;
    }
    transaction.commit().await.map_err(failed)
}

/// What a push answers: `digest`, the digest the image is held under,
/// which is the one a template names; `provider`; `platforms`; `pushed`,
/// false where the provider held it already and nothing moved; and,
/// where it moved, `bytes`.
fn answered(provider: &Provider, landed: &Landed) -> Value {
    let mut answer = json!({ "digest": landed.digest, "provider": { "issuer": provider.issuer, "subject": provider.subject }, "platforms": landed.platforms, "pushed": landed.pushed });
    if let Some(bytes) = landed.bytes {
        answer["bytes"] = json!(bytes);
    }
    answer
}

/// Rule 2: the image `digest` of the sandbox `name`, pushed to
/// `provider` and kept as `owner`'s.
async fn from_sandbox(state: &Shared, owner: &Owner, provider: &Provider, name: &str, digest: &str) -> Result<Value, String> {
    let namespace = register::namespace()?;
    let name = name.trim();
    // Rule 1.
    let kept_sandbox = state.store.one(&state.client, Which { namespace, owner, name }).await?.ok_or_else(|| format!("this agent has no sandbox named {name}: `list_sandboxes` lists the ones it has"))?;
    let Some((template, index)) = kept_sandbox.placed().filter(|_| kept_sandbox.status == ATTACHED) else {
        return Err(format!("the sandbox {name} is not deployed and attached now, so nothing can be pushed from it: it is {}", kept_sandbox.status));
    };
    let sandbox = Arc::new(Sandbox { state: state.clone(), template: template.to_string(), index });
    // The export is held until this ends, however it ends: dropped, the sandbox removes it.
    let export = relay::open(&*sandbox, digest).await.map_err(|why| format!("the sandbox {name} did not write the image out: {why}"))?;
    let stated = &export.stated;
    // Rule 4, before anything moves.
    let was_there = !matches!(sync::seen(state, provider, &stated.digest).await, Seen::NotFound);
    let relay = Relay::new(sandbox, stated);
    let landed = pushed(state, provider, &stated.digest, std::slice::from_ref(&stated.platform), From::Client, relay.clone()).await.map_err(|why| {
        // Rule 5.
        match relay.failure() {
            Some(first) => format!("the image {} was not pushed: {first}. The provider then said: {why}", stated.digest),
            None => format!("the image {} was not pushed: {why}", stated.digest),
        }
    })?;
    kept(state, Whose { namespace, owner }, provider, &landed, was_there, &json!({ "sandbox": name, "built": digest })).await?;
    drop(export);
    Ok(answered(provider, &landed))
}

/// `push_image`: rules 1 to 5.
pub async fn push(state: &Shared, owner: Owner, parameters: Push) -> Result<Value, String> {
    if let Some(why) = unnamed(&parameters.provider) {
        return Err(why);
    }
    match &parameters.source {
        Source::Sandbox { sandbox, digest } => {
            if let Some(why) = refused(digest) {
                return Err(why);
            }
            from_sandbox(state, &owner, &parameters.provider, sandbox, digest).await
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest() -> String {
        format!("sha256:{}", "ab".repeat(32))
    }

    #[test]
    fn the_parameters_are_read() {
        let provider = json!({ "issuer": "https://identity.diverge.network", "subject": "ronald.provider" });
        let push: Push = serde_json::from_value(json!({ "provider": provider, "source": { "sandbox": "main", "digest": digest() } })).expect("a push");
        assert!(matches!(&push.source, Source::Sandbox { sandbox, .. } if sandbox == "main"));
        // A source is one thing, named whole.
        for source in [json!({}), json!({ "sandbox": "main" }), json!({ "digest": digest() }), json!("main")] {
            assert!(serde_json::from_value::<Push>(json!({ "provider": provider, "source": source })).is_err(), "{source}");
        }
        assert!(serde_json::from_value::<Push>(json!({ "source": { "sandbox": "main", "digest": digest() } })).is_err());
        assert_eq!(refused(&digest()), None);
        for wrong in ["", "sha256:abc", "5d1e"] {
            assert!(refused(wrong).is_some(), "{wrong}");
        }
        assert!(unnamed(&Provider { issuer: String::new(), subject: "s".to_string() }).is_some());
        assert!(unnamed(&Provider { issuer: "i".to_string(), subject: "s".to_string() }).is_none());
    }

    #[test]
    fn a_push_answers_where_the_image_is_and_whether_it_moved() {
        let provider = Provider { issuer: "i".to_string(), subject: "s".to_string() };
        let moved = Landed { digest: digest(), platforms: vec!["linux/amd64".to_string()], bytes: Some(9), pushed: true };
        assert_eq!(answered(&provider, &moved), json!({ "digest": digest(), "provider": { "issuer": "i", "subject": "s" }, "platforms": ["linux/amd64"], "pushed": true, "bytes": 9 }));
        let there = Landed { bytes: None, pushed: false, ..moved };
        let answer = answered(&provider, &there);
        assert_eq!(answer["pushed"], false);
        assert!(answer.get("bytes").is_none());
    }

    #[test]
    fn every_other_end_is_said_in_words() {
        let platforms = ["linux/amd64".to_string()];
        assert!(why(Some(Ok(Answer::InsufficientCapacity)), &platforms).contains("no room"));
        assert!(why(Some(Ok(Answer::PlatformNotFound)), &platforms).contains("linux/amd64"));
        assert!(why(Some(Err("the connection ended".to_string())), &platforms).contains("the connection ended"));
        assert!(why(None, &platforms).contains("before saying how it ended"));
    }
}

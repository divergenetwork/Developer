//! `push_image`: an image put into the civilization's Store on a provider,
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
//! 3. **From another provider, the civilization copies the image itself**,
//!    provider to provider, and no byte of it passes through this
//!    tool. The civilization picks where the bytes come from, among every
//!    place that holds that digest: the provider named is where the
//!    agent owns the image, and cannot be made the one it is read from.
//!    They are the same bytes, since an image is named by its digest.
//! 4. **A push that ends with the image on the provider makes it the
//!    agent's there**: see [`owned`](crate::owned). So does one that
//!    found it there already, where nothing moved. Where it was built is
//!    kept with it: see [`origin`](crate::origin).
//! 5. **This tool brought an image onto a provider only where the
//!    civilization said it was not there before the push**, and the push then
//!    put it there. Where the civilization could not say, it is taken to have
//!    been there: this tool never removes what it may not have brought.
//! 6. **Any other end is the tool's error, in words**, and nothing is
//!    kept. Where a layer did not arrive whole, that is what is said,
//!    and not only that the provider found the image malformed.

use std::sync::Arc;

use diverge_sdk::civilization::endpoints::images::push::client::execute::execute;
use diverge_sdk::civilization::endpoints::images::push::client::request::{Frame as Request, Source as From};
use diverge_sdk::civilization::endpoints::images::push::server::response::Frame as Answer;
use diverge_sdk::provider::client::{Manifest, OciStore};
use diverge_sdk::shared::containers::oci::prove::request::Request as Proving;
use diverge_sdk::shared::containers::request::Image;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fault::{Fault, once_more, said};
use crate::origin;
use crate::owned::{self, Whose};
use crate::providers::Provider;
use crate::register;
use crate::relay::{self, Relay, Sandbox};
use crate::sandboxes::{ATTACHED, Owner, Which};
use crate::state::Shared;
use crate::store::failed;
use crate::sync::{self, Seen, Verdict};
use crate::why::For;

/// `push_image`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Push {
    /// The provider the image is pushed to, by its identity:
    /// `list_providers` lists them.
    pub provider: Provider,
    /// Where the image is pushed from.
    pub source: Source,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// Where an image is pushed from: rule 1.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
pub enum Source {
    /// A sandbox of the calling agent's, where the image was built.
    Sandbox {
        /// The sandbox, by its name: `list_sandboxes` lists them.
        sandbox: String,
        /// The image, by its digest in the sandbox: the one its
        /// `build_image` answered, or one its `list_images` lists.
        digest: String,
    },
    /// Another provider, where the calling agent owns the image.
    Provider {
        /// That provider, by its identity.
        provider: Provider,
        /// The image, by its digest, as `list_images` gives it.
        digest: String,
    },
}

/// Nobody's images: what answers a provider where the civilization is the
/// source, and so nothing is asked of whoever pushes.
struct Nobody;

impl OciStore for Nobody {
    type Blob = futures_util::stream::Empty<bytes::Bytes>;

    async fn holds(&self, _image: &Image) -> Option<String> {
        None
    }

    async fn manifest(&self, _image: &Image, _digest: &str) -> Option<Manifest> {
        None
    }

    async fn blob(&self, _image: &Image, _digest: &str) -> Option<Self::Blob> {
        None
    }

    async fn prove(&self, _image: &Image, _request: &Proving) -> Option<[u8; 32]> {
        None
    }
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

/// How a push ended well: rule 4.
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

/// Why a push, which is `doing`, did not end with the image on the
/// provider: rule 6, in the civilization's word for it.
fn why(doing: &str, answer: Option<Result<Answer, String>>, platforms: &[String]) -> Fault {
    let settled = |why: &str| Fault::Settled(why.to_string());
    match answer {
        Some(Ok(Answer::Unauthorized)) => Fault::refused(doing, None),
        Some(Ok(Answer::UnauthorizedWithMessage(message))) => Fault::refused(doing, Some(message)),
        Some(Ok(Answer::UnauthorizedWithError(error))) => Fault::undecided(doing, &error),
        Some(Ok(Answer::InsufficientCapacity)) => settled("the provider's Store has no room for it"),
        Some(Ok(Answer::Unavailable)) => settled("the provider asked for a part of the image and was not answered"),
        Some(Ok(Answer::ProofFailed)) => settled("the provider could not be shown that the image is held whole"),
        Some(Ok(Answer::Malformed)) => settled("the provider does not take the image as it was sent"),
        Some(Ok(Answer::Unsupported)) => settled("the provider keeps no Store"),
        Some(Ok(Answer::NotFound)) => settled("the civilization has no record of that provider"),
        Some(Ok(Answer::PlatformNotFound)) => settled(&format!("the provider did not find the platform {} in the image", platforms.join(", "))),
        Some(Ok(Answer::Error(error))) => settled(&said(&error)),
        Some(Err(error)) => settled(&error),
        // Not an end: said only where the civilization ended on one.
        Some(Ok(Answer::Blob(_) | Answer::Added(_) | Answer::Pushed(_) | Answer::Exists(_))) | None => settled("the civilization ended the push before saying how it ended"),
    }
}

/// Push the image `digest`, of `platforms`, to `provider`, with `store`
/// answering what the provider asks where `from` is the client: the
/// civilization's `images::push`, read to its end. Rules 4 and 6.
async fn pushed<O: OciStore + 'static>(state: &Shared, reason: For<'_>, provider: &Provider, digest: &str, platforms: &[String], from: From, store: Arc<O>) -> Result<Landed, Fault> {
    let doing = &format!("push the image {digest} to the provider {}", provider.subject);
    let request = &Request { justification: Some(reason.says(doing)), provider: sync::identity(provider), image: Image { digest: digest.to_string(), references: Vec::new() }, source: from, platforms: platforms.to_vec(), relay: None };
    let store = &store;
    once_more(|| async {
        let mut answers = state.civilization.open(&state.client, |handle| async move { execute(&handle, request, store.clone()).await }).await?;
        loop {
            match answers.next().await {
                // Progress: a blob the provider took, platforms it now holds.
                Some(Ok(Answer::Blob(_) | Answer::Added(_))) => {}
                Some(Ok(Answer::Pushed(pushed))) => return Ok(Landed { digest: pushed.digest, platforms: pushed.platforms, bytes: Some(pushed.bytes), pushed: true }),
                Some(Ok(Answer::Exists(exists))) => return Ok(Landed { digest: exists.digest, platforms: platforms.to_vec(), bytes: None, pushed: false }),
                other => return Err(why(doing, other.map(|answer| answer.map_err(|error| error.to_string())), platforms)),
            }
        }
    })
    .await
}

/// The image that landed is `whose`, on `provider`: rules 4 and 5.
/// `was_there` is whether the civilization said it was there before the push.
async fn kept(state: &Shared, whose: Whose<'_>, provider: &Provider, landed: &Landed, was_there: bool, origin: &Value) -> Result<(), String> {
    let mut transaction = state.store.pool(&state.client).await?.begin().await.map_err(failed)?;
    owned::lock(&mut transaction, provider, &landed.digest).await?;
    owned::keep(&mut transaction, whose, provider, &landed.digest, &landed.platforms, landed.bytes, origin).await?;
    // Rule 5.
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
async fn from_sandbox(state: &Shared, justification: &str, owner: &Owner, provider: &Provider, name: &str, digest: &str) -> Result<Value, String> {
    let reason = For::asked(owner, justification)?;
    let namespace = register::namespace()?;
    let name = name.trim();
    // Rule 1.
    let kept_sandbox = state.store.one(&state.client, Which { namespace, owner, name }).await?.ok_or_else(|| format!("this agent has no sandbox named {name}: `list_sandboxes` lists the ones it has"))?;
    let Some(template) = kept_sandbox.template.as_deref().filter(|_| kept_sandbox.status == ATTACHED) else {
        return Err(format!("the sandbox {name} is not deployed now, so nothing can be pushed from it: it is {}", kept_sandbox.status));
    };
    let sandbox = Arc::new(Sandbox { state: state.clone(), name: name.to_string(), template: template.to_string(), owner: owner.clone(), reason: justification.to_string() });
    // The export is held until this ends, however it ends: dropped, the sandbox removes it.
    let export = relay::open(&*sandbox, digest).await.map_err(|why| format!("the sandbox {name} did not write the image out: {why}"))?;
    let stated = &export.stated;
    // Rule 5, before anything moves.
    let was_there = !matches!(sync::seen(state, reason, provider, &stated.digest).await, Seen::NotFound);
    let relay = Relay::new(sandbox, stated);
    let landed = pushed(state, reason, provider, &stated.digest, std::slice::from_ref(&stated.platform), From::Client, relay.clone()).await.map_err(|why| {
        // Rule 6.
        match relay.failure() {
            Some(first) => format!("the image {} was not pushed: {first}. The provider then said: {why}", stated.digest),
            None => format!("the image {} was not pushed: {why}", stated.digest),
        }
    })?;
    kept(state, Whose { namespace, owner }, provider, &landed, was_there, &origin::sandbox(name, template, digest, stated)).await?;
    drop(export);
    Ok(answered(provider, &landed))
}

/// Rule 3: the image `digest`, which `owner` has on the provider
/// `from`, copied to `provider` and kept as `owner`'s there too.
async fn from_provider(state: &Shared, justification: &str, owner: &Owner, provider: &Provider, from: &Provider, digest: &str) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let reason = For::asked(owner, justification)?;
    if from == provider {
        return Err("the image is pushed from one provider to another, and `source` names the provider it is pushed to".to_string());
    }
    // Rule 1.
    let unowned = || format!("this agent owns no image {digest} on the provider {} of {}: `list_images` lists the ones it owns", from.subject, from.issuer);
    let image = owned::held(state.store.pool(&state.client).await?, whose, from, digest).await?.ok_or_else(unowned)?;
    // One that is gone from there is the agent's no longer.
    let Some((image, verdict)) = sync::synchronize(state, reason, vec![image]).await?.into_iter().next() else {
        return Err(format!("the image {digest} is gone from the provider {} of {}, and is this agent's there no longer", from.subject, from.issuer));
    };
    // What its provider holds of it now, or what was last known where it cannot be asked.
    let platforms = match verdict {
        Verdict::Live(facts) => facts.platforms,
        _ => image.platforms.clone(),
    };
    if platforms.is_empty() {
        return Err(format!("nothing is known of which platforms the image {digest} has, so there is nothing to ask the civilization to copy: its provider cannot be asked now"));
    }
    // Rule 5, before anything moves.
    let was_there = !matches!(sync::seen(state, reason, provider, digest).await, Seen::NotFound);
    let landed = pushed(state, reason, provider, digest, &platforms, From::Civilization, Arc::new(Nobody)).await.map_err(|why| format!("the image {digest} was not pushed: {why}"))?;
    kept(state, whose, provider, &landed, was_there, &json!({ "provider": { "issuer": from.issuer, "subject": from.subject }, "of": image.origin })).await?;
    Ok(answered(provider, &landed))
}

/// `push_image`: rules 1 to 6.
pub async fn push(state: &Shared, owner: Owner, parameters: Push) -> Result<Value, String> {
    if let Some(why) = unnamed(&parameters.provider) {
        return Err(why);
    }
    match &parameters.source {
        Source::Sandbox { sandbox, digest } => {
            if let Some(why) = refused(digest) {
                return Err(why);
            }
            from_sandbox(state, &parameters.justification, &owner, &parameters.provider, sandbox, digest).await
        }
        Source::Provider { provider, digest } => {
            if let Some(why) = unnamed(provider).or_else(|| refused(digest)) {
                return Err(why);
            }
            from_provider(state, &parameters.justification, &owner, &parameters.provider, provider, digest).await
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
        let push: Push = serde_json::from_value(json!({ "provider": provider, "source": { "sandbox": "main", "digest": digest() }, "justification": "why" })).expect("a push");
        assert!(matches!(&push.source, Source::Sandbox { sandbox, .. } if sandbox == "main"));
        let mirrored: Push = serde_json::from_value(json!({ "provider": provider, "source": { "provider": { "issuer": "i", "subject": "other" }, "digest": digest() }, "justification": "why" })).expect("a push");
        assert!(matches!(&mirrored.source, Source::Provider { provider, .. } if provider.subject == "other"));
        // A source is one thing, named whole, and one kind of thing.
        for source in [json!({}), json!({ "sandbox": "main" }), json!({ "digest": digest() }), json!("main"), json!({ "sandbox": "main", "provider": provider, "digest": digest() }), json!({ "provider": "other", "digest": digest() })] {
            assert!(serde_json::from_value::<Push>(json!({ "provider": provider, "source": source, "justification": "why" })).is_err(), "{source}");
        }
        assert!(serde_json::from_value::<Push>(json!({ "source": { "sandbox": "main", "digest": digest() }, "justification": "why" })).is_err());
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
        assert!(why("push it", Some(Ok(Answer::InsufficientCapacity)), &platforms).to_string().contains("no room"));
        assert!(why("push it", Some(Ok(Answer::PlatformNotFound)), &platforms).to_string().contains("linux/amd64"));
        assert!(why("push it", Some(Err("the connection ended".to_string())), &platforms).to_string().contains("the connection ended"));
        assert!(why("push it", None, &platforms).to_string().contains("before saying how it ended"));
    }
}

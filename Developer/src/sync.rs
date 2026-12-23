//! Whether an image an agent owns is really where it is kept as being:
//! what the civilization says of it, held against what this tool keeps.
//!
//! An image can leave a provider with nothing told here: somebody
//! deletes it, or the provider's Store is emptied. So everything that
//! reads an agent's images asks first. The rules:
//!
//! 1. **The civilization is asked of each image**, by its provider and its
//!    digest. It answers from its own copy of that provider's Store,
//!    which the provider keeps current.
//! 2. **Found** is an image that is there: it is accessible, and what
//!    the civilization says of it, its platforms and its size, is kept.
//! 3. **Not found, of a provider that is there to be asked**, is an
//!    image that is gone: its row is deleted then. The provider is
//!    asked of only after "not found", and is there to be asked where
//!    the civilization has a record of it, that record is enabled, the civilization
//!    holds a connection to it, and it keeps a Store.
//! 4. **But not in an image's first [`PENDING`] seconds.** The
//!    civilization's copy of a Store follows a push by a moment, and an
//!    image just pushed can be "not found" in that moment. Such a one
//!    is pending, and is kept.
//! 5. **Anything else is an image that cannot be asked of now**: the
//!    civilization has no record of the provider, the provider is disabled,
//!    or not connected, or keeps no Store, or the civilization did not
//!    answer. It is kept, and said to be inaccessible, with why.
//! 6. **A row is deleted on rule 3 and on nothing else.**

use std::collections::HashMap;

use diverge_sdk::civilization::agent_log::Identity;
use diverge_sdk::civilization::endpoints::images::get::client::execute::execute as get_image;
use diverge_sdk::civilization::endpoints::images::get::client::request::Frame as ImageAsked;
use diverge_sdk::civilization::endpoints::images::get::server::response::Frame as ImageAnswer;
use diverge_sdk::civilization::endpoints::providers::Status;
use diverge_sdk::civilization::endpoints::providers::get::client::execute::execute as get_provider;
use diverge_sdk::civilization::endpoints::providers::get::client::request::Frame as ProviderAsked;
use diverge_sdk::civilization::endpoints::providers::get::server::response::Frame as ProviderAnswer;
use diverge_sdk::civilization::endpoints::providers::list::server::response::Provider as Record;
use futures_util::StreamExt as _;
use tokio::sync::Mutex;

use crate::owned::{self, Owned};
use crate::providers::Provider;
use crate::state::Shared;
use crate::store::failed;

/// How long after its push an image that is not found is taken to be
/// pending, in seconds: rule 4.
pub const PENDING: i64 = 60;

/// How many images are asked of at once.
const AT_ONCE: usize = 8;

/// What the civilization says of an image that is there: rule 2.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    /// The platforms of it the provider holds.
    pub platforms: Vec<String>,
    /// The platforms its manifest names, held or not.
    pub manifest_platforms: Vec<String>,
    /// How large it is there.
    pub bytes: u64,
}

/// What the civilization answered of an image: rule 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seen {
    /// It is there.
    Found(Facts),
    /// It is not, or its provider is one the civilization has no record of:
    /// the answer does not say which.
    NotFound,
    /// The civilization could not say, and why.
    Unreachable(String),
}

/// What a provider is, asked after an image was not found: rule 3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// There to be asked.
    Up,
    /// Not there to be asked now, and why.
    Down(String),
}

/// What is so of an image an agent owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Rule 2.
    Live(Facts),
    /// Rule 4.
    Pending,
    /// Rule 5, with why.
    Inaccessible(String),
    /// Rule 3.
    Gone,
}

/// What is so of an image `age` seconds after its push, where the
/// civilization said `seen` of it and, after a "not found", `provider` of
/// its provider: `None` where the provider could not be asked of.
/// Rules 2 to 6.
pub fn decide(seen: &Seen, provider: Option<&Standing>, age: i64) -> Verdict {
    match (seen, provider) {
        (Seen::Found(facts), _) => Verdict::Live(facts.clone()),
        (Seen::Unreachable(why), _) => Verdict::Inaccessible(why.clone()),
        (Seen::NotFound, Some(Standing::Up)) if age < PENDING => Verdict::Pending,
        (Seen::NotFound, Some(Standing::Up)) => Verdict::Gone,
        (Seen::NotFound, Some(Standing::Down(why))) => Verdict::Inaccessible(why.clone()),
        (Seen::NotFound, None) => Verdict::Inaccessible("the civilization did not say whether the provider is there to be asked".to_string()),
    }
}

/// A provider, as the civilization names one.
pub fn identity(provider: &Provider) -> Identity {
    Identity { issuer: provider.issuer.clone(), subject: provider.subject.clone() }
}

/// What a provider is, by the civilization's record of it: rule 3.
fn standing(record: &Record) -> Standing {
    if !record.enabled {
        return Standing::Down("the provider is disabled".to_string());
    }
    match &record.status {
        Status::Connected { info } if info.capabilities.images.store.is_some() => Standing::Up,
        Status::Connected { .. } => Standing::Down("the provider keeps no Store".to_string()),
        _ => Standing::Down("the civilization is not connected to the provider now".to_string()),
    }
}

/// Ask the civilization of the image `digest` on `provider`: rule 1.
pub async fn seen(state: &Shared, provider: &Provider, digest: &str) -> Seen {
    let request = &ImageAsked { provider: identity(provider), digest: digest.to_string(), relay: None };
    match state.civilization.open(&state.client, "the image", |handle| async move { get_image(&handle, request).await }).await {
        Ok(ImageAnswer::Found(image)) => Seen::Found(Facts { platforms: image.platforms, manifest_platforms: image.manifest_platforms, bytes: image.bytes }),
        Ok(ImageAnswer::NotFound) => Seen::NotFound,
        Ok(ImageAnswer::Forbidden) => Seen::Unreachable("the civilization does not let this tool ask of images on that provider".to_string()),
        Ok(ImageAnswer::Error(error)) => Seen::Unreachable(error.0.to_string()),
        Err(why) => Seen::Unreachable(why),
    }
}

/// Ask the civilization what `provider` is: rule 3. `None` where it did not
/// say.
pub async fn asked(state: &Shared, provider: &Provider) -> Option<Standing> {
    let request = &ProviderAsked { identity: diverge_sdk::shared::Identity { issuer: provider.issuer.clone(), subject: provider.subject.clone() }, relay: None };
    match state.civilization.open(&state.client, "the provider", |handle| async move { get_provider(&handle, request).await }).await {
        Ok(ProviderAnswer::Found(record)) => Some(standing(&record)),
        Ok(ProviderAnswer::NotFound) => Some(Standing::Down("the civilization has no record of that provider".to_string())),
        Ok(ProviderAnswer::Forbidden | ProviderAnswer::Error(_)) | Err(_) => None,
    }
}

/// The providers asked of in one synchronization, each once.
type Asked = Mutex<HashMap<Provider, Option<Standing>>>;

/// What is so of `image`: rules 1 to 5. A provider is asked of once,
/// whatever number of its images were not found.
async fn check(state: &Shared, providers: &Asked, image: &Owned) -> Verdict {
    let seen = seen(state, &image.provider, &image.digest).await;
    let provider = match seen {
        Seen::NotFound => {
            let mut providers = providers.lock().await;
            match providers.get(&image.provider) {
                Some(known) => known.clone(),
                None => {
                    let standing = asked(state, &image.provider).await;
                    providers.insert(image.provider.clone(), standing.clone());
                    standing
                }
            }
        }
        _ => None,
    };
    decide(&seen, provider.as_ref(), image.age)
}

/// An image that is gone is its owner's no longer: rule 3. Under its
/// lock, and only where it is still as old as rule 4 asks, so that one
/// pushed again meanwhile is kept. Nothing is kept of who brought an
/// image that is not there.
async fn forget(state: &Shared, image: &Owned) -> Result<(), String> {
    let mut transaction = state.store.pool(&state.client).await?.begin().await.map_err(failed)?;
    owned::lock(&mut transaction, &image.provider, &image.digest).await?;
    if owned::forget_listed(&mut transaction, image.seq, PENDING).await? {
        owned::unbring(&mut transaction, &image.provider, &image.digest).await?;
    }
    transaction.commit().await.map_err(failed)
}

/// Each of `images` with what is so of it, in their order: the ones
/// that are gone deleted and left out, and what the civilization says of the
/// ones that are there kept. Rules 1 to 6.
pub async fn synchronize(state: &Shared, images: Vec<Owned>) -> Result<Vec<(Owned, Verdict)>, String> {
    let providers = Asked::default();
    let checked: Vec<(Owned, Verdict)> = futures_util::stream::iter(images)
        .map(|image| {
            let providers = &providers;
            async move {
                let verdict = check(state, providers, &image).await;
                (image, verdict)
            }
        })
        .buffered(AT_ONCE)
        .collect()
        .await;
    let mut kept = Vec::with_capacity(checked.len());
    for (mut image, verdict) in checked {
        match &verdict {
            Verdict::Gone => {
                forget(state, &image).await?;
                continue;
            }
            // Rule 2: said only where it is news.
            Verdict::Live(facts) if facts.platforms != image.platforms || Some(facts.bytes) != image.bytes => {
                let mut connection = state.store.pool(&state.client).await?.acquire().await.map_err(failed)?;
                owned::say(&mut connection, image.seq, &facts.platforms, Some(facts.bytes)).await?;
                (image.platforms, image.bytes) = (facts.platforms.clone(), Some(facts.bytes));
            }
            _ => {}
        }
        kept.push((image, verdict));
    }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_so_of_an_image_is_decided_from_what_the_civilization_said() {
        let facts = Facts { platforms: vec!["linux/amd64".to_string()], manifest_platforms: vec!["linux/amd64".to_string()], bytes: 9 };
        let down = Standing::Down("the provider is disabled".to_string());
        // Found: there, whatever else, and however young.
        for provider in [None, Some(&Standing::Up), Some(&down)] {
            assert_eq!(decide(&Seen::Found(facts.clone()), provider, 0), Verdict::Live(facts.clone()));
        }
        // Not found, of a provider that is there to be asked: gone, once it is pending no longer, and not before.
        assert_eq!(decide(&Seen::NotFound, Some(&Standing::Up), PENDING), Verdict::Gone);
        assert_eq!(decide(&Seen::NotFound, Some(&Standing::Up), PENDING * 100), Verdict::Gone);
        assert_eq!(decide(&Seen::NotFound, Some(&Standing::Up), PENDING - 1), Verdict::Pending);
        assert_eq!(decide(&Seen::NotFound, Some(&Standing::Up), 0), Verdict::Pending);
        // Not found, of a provider that is not: kept, however old, with why.
        assert_eq!(decide(&Seen::NotFound, Some(&down), PENDING * 100), Verdict::Inaccessible("the provider is disabled".to_string()));
        // Not found, and the provider could not be asked of: kept.
        assert!(matches!(decide(&Seen::NotFound, None, PENDING * 100), Verdict::Inaccessible(_)));
        // The civilization could not say: kept, with what it said, whatever the provider is.
        for provider in [None, Some(&Standing::Up), Some(&down)] {
            assert_eq!(decide(&Seen::Unreachable("no answer".to_string()), provider, PENDING * 100), Verdict::Inaccessible("no answer".to_string()));
        }
        // Gone is rule 3's alone: no other answer deletes.
        let every = [Seen::Found(facts), Seen::NotFound, Seen::Unreachable("x".to_string())];
        let gone = every.iter().flat_map(|seen| [None, Some(&Standing::Up), Some(&down)].map(|provider| (seen, provider))).filter(|(seen, provider)| decide(seen, *provider, PENDING) == Verdict::Gone).count();
        assert_eq!(gone, 1);
    }
}

//! `merge_images`: one image made of the platforms of several, on a
//! provider, from images the calling agent owns.
//!
//! An image of several platforms is an index over one image for each.
//! A build makes an image of one platform, so an image of two is made
//! by merging two. The same request takes an image apart: one entry
//! that takes some of an image's platforms makes an image of those
//! alone. The rules:
//!
//! 1. **Every image merged is one the calling agent owns**, on some
//!    provider: on the one merged on, or on another. One it does not
//!    own is the tool's error, and nothing is done.
//! 2. **The civilization merges, on the provider named.** No byte passes
//!    through this tool. An image the provider lacks is brought onto
//!    it by the civilization first, from wherever it finds it.
//! 3. **The image made is the agent's**, on that provider. Its digest
//!    is the same for the same entries on every provider. One entry
//!    that takes every platform its image has makes nothing new: the
//!    answer names that image itself.
//! 4. **An image the merge brought onto the provider is the agent's
//!    there too**: it is an image of its own there from then, and
//!    nothing is left on a provider that no agent owns. It is kept as
//!    brought by this tool where the civilization said it was not there
//!    before the merge.
//! 5. **A merge that fails after it may have moved something keeps
//!    what it may have brought**, as rule 4 says: what did land is the
//!    agent's, and what did not is found gone and forgotten at the next
//!    check: see [`sync`](crate::sync).

use std::collections::BTreeSet;

use diverge_sdk::civilization::endpoints::images::merge::client::execute::execute;
use diverge_sdk::civilization::endpoints::images::merge::client::request::{Frame as Request, Part};
use diverge_sdk::civilization::endpoints::images::merge::server::response::{Frame as Answer, Merged};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fault::{Fault, once_more, said};
use crate::owned::{self, Whose};
use crate::providers::Provider;
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::store::failed;
use crate::sync::{self, Seen};
use crate::why::For;

/// `merge_images`' parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Merge {
    /// The provider the image is made on, by its identity.
    pub provider: Provider,
    /// The images merged, one or more.
    pub images: Vec<Entry>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// One image merged, and what is taken of it.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// The image, by its digest, as `list_images` gives it.
    pub digest: String,
    /// The platforms taken of it, as `linux/arm64`. Absent, every
    /// platform it has.
    #[serde(default)]
    pub platforms: Option<Vec<String>>,
}

/// What is wrong with the entries as they are written, if anything.
fn refused(images: &[Entry]) -> Option<String> {
    if images.is_empty() {
        return Some("`images` names one image or more".to_string());
    }
    images.iter().find_map(|entry| match &entry.platforms {
        Some(platforms) if platforms.is_empty() => Some(format!("`platforms` of {} names one platform or more, or is absent for every platform it has", entry.digest)),
        _ => None,
    })
}

/// How a merge, which is `doing`, ended otherwise than with an image made:
/// [`Fault::Lost`] where something may have moved before it. Rule 5.
fn why(doing: &str, answer: Option<Result<Answer, String>>) -> Fault {
    let settled = |why: &str| Fault::Settled(why.to_string());
    let moved = |why: &str| Fault::Lost(why.to_string());
    match answer {
        // Refused before anything was asked for.
        Some(Ok(Answer::Unauthorized)) => Fault::refused(doing, None),
        Some(Ok(Answer::UnauthorizedWithMessage(message))) => Fault::refused(doing, Some(message)),
        Some(Ok(Answer::UnauthorizedWithError(error))) => Fault::undecided(doing, &error),
        Some(Ok(Answer::NotFound)) => settled("the civilization has no record of that provider"),
        Some(Ok(Answer::Unsupported)) => settled("the provider keeps no Store"),
        Some(Ok(Answer::PlatformRepeated)) => settled("two entries take one platform, and an image holds a platform once"),
        // Ended on the way.
        Some(Ok(Answer::Unavailable)) => moved("an image, or a platform taken of it, was found nowhere the civilization can read it from"),
        Some(Ok(Answer::PlatformNotFound)) => moved("an entry takes a platform its image has not"),
        Some(Ok(Answer::InsufficientCapacity)) => moved("the provider's Store has no room for it"),
        Some(Ok(Answer::ProofFailed)) => moved("a source did not show that it holds what it supplied"),
        Some(Ok(Answer::Malformed)) => moved("what a source supplied is no image"),
        Some(Ok(Answer::Error(error))) => moved(&said(&error)),
        Some(Err(error)) => moved(&error),
        Some(Ok(Answer::Blob(_) | Answer::Added(_) | Answer::Merged(_))) | None => moved("the civilization ended the merge before saying how it ended"),
    }
}

/// Have the civilization merge `images` on `provider`: rule 2. The image
/// made, or why none was.
async fn merged(state: &Shared, reason: For<'_>, provider: &Provider, images: &[Entry]) -> Result<Merged, Fault> {
    let digests: Vec<&str> = images.iter().map(|entry| entry.digest.as_str()).collect();
    let doing = &format!("merge {} into one image on the provider {}", digests.join(" and "), provider.subject);
    let request = &Request { justification: Some(reason.says(doing)), provider: sync::identity(provider), images: images.iter().map(|entry| Part { digest: entry.digest.clone(), platforms: entry.platforms.clone() }).collect(), relay: None };
    once_more(|| async {
        let mut answers = state.civilization.open(&state.client, |handle| async move { execute(&handle, request).await }).await?;
        loop {
            match answers.next().await {
                Some(Ok(Answer::Blob(_) | Answer::Added(_))) => {}
                Some(Ok(Answer::Merged(merged))) => return Ok(merged),
                other => return Err(why(doing, other.map(|answer| answer.map_err(|error| error.to_string())))),
            }
        }
    })
    .await
}

/// `merge_images`: rules 1 to 5.
pub async fn merge(state: &Shared, owner: Owner, parameters: Merge) -> Result<Value, String> {
    let Merge { provider, images, justification } = parameters;
    let reason = For::asked(&owner, &justification)?;
    if let Some(why) = crate::push::unnamed(&provider).or_else(|| refused(&images)) {
        return Err(why);
    }
    let whose = Whose { namespace: register::namespace()?, owner: &owner };
    let pool = state.store.pool(&state.client).await?;
    // Rule 1, and what is last known of each image merged.
    let digests: BTreeSet<&str> = images.iter().map(|entry| entry.digest.as_str()).collect();
    let mut known = Vec::with_capacity(digests.len());
    for digest in &digests {
        let anywhere = owned::anywhere(pool, whose, digest).await?;
        let Some(newest) = anywhere.into_iter().next() else {
            return Err(format!("this agent owns no image {digest}, on any provider: `list_images` lists the ones it owns. Nothing was merged"));
        };
        known.push(newest);
    }
    // Rule 4, before anything moves: which of them the provider lacks.
    let mut lacking = Vec::new();
    for image in &known {
        if matches!(sync::seen(state, reason, &provider, &image.digest).await, Seen::NotFound) {
            lacking.push(image);
        }
    }
    let outcome = merged(state, reason, &provider, &images).await;
    let place = json!({ "issuer": provider.issuer, "subject": provider.subject });
    let moved = matches!(&outcome, Ok(_) | Err(Fault::Lost(_)));
    // Rules 4 and 5.
    let mut brought = Vec::new();
    if moved {
        for image in &lacking {
            // The image made is kept below, with what is known of it.
            if outcome.as_ref().is_ok_and(|merged| merged.digest == image.digest) {
                continue;
            }
            let mut transaction = pool.begin().await.map_err(failed)?;
            owned::lock(&mut transaction, &provider, &image.digest).await?;
            owned::keep(&mut transaction, whose, &provider, &image.digest, &image.platforms, image.bytes, &json!({ "merge": true, "provider": { "issuer": image.provider.issuer, "subject": image.provider.subject }, "of": image.origin })).await?;
            owned::bring(&mut transaction, &provider, &image.digest).await?;
            transaction.commit().await.map_err(failed)?;
            brought.push(image.digest.clone());
        }
    }
    let made = outcome.map_err(|why| match brought.is_empty() {
        true => format!("no image was made: {why}"),
        false => format!("no image was made: {why}. What the merge may have brought onto the provider first is kept as this agent's there, and `list_images` says which of it arrived: {}", brought.join(", ")),
    })?;
    // Rule 3. What the provider holds of it is asked, where it lists it yet.
    let platforms = match sync::seen(state, reason, &provider, &made.digest).await {
        Seen::Found(facts) => facts.platforms,
        _ => images.iter().flat_map(|entry| entry.platforms.clone().unwrap_or_default()).collect(),
    };
    // Each with where it came from: see `origin`.
    let of = |digest: &str| known.iter().find(|image| image.digest == digest).map(|image| &image.origin);
    let origin = match known.iter().find(|image| image.digest == made.digest) {
        // The image itself, of which nothing new was made.
        Some(image) => image.origin.clone(),
        None => json!({ "merged": images.iter().map(|entry| json!({ "digest": entry.digest, "platforms": entry.platforms, "of": of(&entry.digest) })).collect::<Vec<_>>() }),
    };
    let was_lacking = lacking.iter().any(|image| image.digest == made.digest);
    let mut transaction = pool.begin().await.map_err(failed)?;
    owned::lock(&mut transaction, &provider, &made.digest).await?;
    owned::keep(&mut transaction, whose, &provider, &made.digest, &platforms, made.bytes, &origin).await?;
    if made.created || was_lacking {
        owned::bring(&mut transaction, &provider, &made.digest).await?;
    }
    transaction.commit().await.map_err(failed)?;
    let mut answer = json!({ "digest": made.digest, "provider": place, "created": made.created, "platforms": platforms, "brought": brought });
    if let Some(bytes) = made.bytes {
        answer["bytes"] = json!(bytes);
    }
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_read() {
        let provider = json!({ "issuer": "i", "subject": "s" });
        let merge: Merge = serde_json::from_value(json!({ "provider": provider, "images": [{ "digest": "sha256:aa" }, { "digest": "sha256:bb", "platforms": ["linux/arm64"] }], "justification": "why" })).expect("a merge");
        assert_eq!((merge.images[0].platforms.clone(), merge.images[1].platforms.clone()), (None, Some(vec!["linux/arm64".to_string()])));
        assert_eq!(refused(&merge.images), None);
        // No image, and an entry that takes no platform, ask for nothing.
        assert!(refused(&[]).is_some());
        assert!(refused(&[Entry { digest: "sha256:aa".to_string(), platforms: Some(Vec::new()) }]).is_some_and(|why| why.contains("sha256:aa")));
        assert!(serde_json::from_value::<Merge>(json!({ "provider": provider, "justification": "why" })).is_err());
        assert!(serde_json::from_value::<Merge>(json!({ "provider": provider, "images": [{ "digest": "sha256:aa", "tag": "latest" }], "justification": "why" })).is_err());
    }

    #[test]
    fn a_merge_that_was_refused_moved_nothing_and_one_that_ended_on_the_way_may_have() {
        for refused in [Answer::Unauthorized, Answer::UnauthorizedWithMessage("no".to_string()), Answer::NotFound, Answer::Unsupported, Answer::PlatformRepeated] {
            assert!(!matches!(why("merge", Some(Ok(refused.clone()))), Fault::Lost(_)), "{refused:?}");
        }
        for ended in [Answer::Unavailable, Answer::InsufficientCapacity, Answer::ProofFailed, Answer::Malformed] {
            assert!(matches!(why("merge", Some(Ok(ended.clone()))), Fault::Lost(_)), "{ended:?}");
        }
        assert!(matches!(why("merge", Some(Err("the connection ended".to_string()))), Fault::Lost(_)));
        // A refusal says what was refused, in the authorizer's words.
        assert!(why("merge", Some(Ok(Answer::UnauthorizedWithMessage("not there".to_string())))).to_string().ends_with("merge: not there"));
        assert!(why("merge", None).to_string().contains("before saying how it ended"));
    }
}

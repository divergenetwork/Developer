//! `list_images`: the images the calling agent owns, each held against
//! what its provider has now.
//!
//! An agent owns an image on a provider where it pushed it there
//! through this tool: see [`owned`](crate::owned). The rules:
//!
//! 1. **An agent lists its own images, and no other agent's.**
//! 2. **The newest first.** Each has `seq`, its number: the newest has
//!    the highest, and a list is paged by it.
//! 3. **Every image listed is asked of first**: see
//!    [`sync`](crate::sync). One that is gone from a provider that is
//!    there to be asked is deleted then, and is not listed. One whose
//!    provider cannot be asked now is listed all the same, as
//!    inaccessible, with why.
//! 4. **A page is filled.** Where images of it were found gone, the
//!    ones that follow take their places, so a page is short only at
//!    the list's end.

use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::owned::{self, Owned, Reach, Whose};
use crate::page;
use crate::providers::Provider;
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::sync::{self, Verdict};
use crate::why::For;

/// `list_images`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the images on this provider, by its identity as
    /// `list_providers` gives it.
    #[serde(default)]
    pub provider: Option<Provider>,
    /// List only the images of this digest.
    #[serde(default)]
    pub digest: Option<String>,
    /// List only the images after this one, by its `seq`. The last
    /// `seq` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<i64>,
    /// List only the images before this one, by its `seq`. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<i64>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// One image, as a list states it. The rules:
///
/// 1. `seq`, `provider`, `digest`, `pushed` and `origin` are what this
///    tool keeps of it.
/// 2. `state` is `accessible` for one that is there; `pending` for one
///    pushed a moment ago that its provider does not list yet; and
///    `inaccessible` for one whose provider cannot be asked now, with
///    `why`.
/// 3. `platforms` and `bytes` are what its provider has now, where it
///    is accessible, and what was last known of it otherwise.
///    `manifest_platforms`, there where it is accessible, is every
///    platform its manifest names, held or not.
pub fn stated(image: &Owned, verdict: &Verdict) -> Value {
    let mut stated = Map::new();
    stated.insert("seq".to_string(), json!(image.seq));
    stated.insert("provider".to_string(), json!({ "issuer": image.provider.issuer, "subject": image.provider.subject }));
    stated.insert("digest".to_string(), json!(image.digest));
    stated.insert("platforms".to_string(), json!(image.platforms));
    if let Verdict::Live(facts) = verdict {
        stated.insert("manifest_platforms".to_string(), json!(facts.manifest_platforms));
    }
    stated.insert("bytes".to_string(), json!(image.bytes));
    stated.insert("pushed".to_string(), json!(image.pushed));
    stated.insert("origin".to_string(), image.origin.clone());
    let (state, why) = match verdict {
        Verdict::Live(_) => ("accessible", None),
        Verdict::Pending => ("pending", None),
        Verdict::Inaccessible(why) => ("inaccessible", Some(why)),
        // Never listed: it is deleted.
        Verdict::Gone => ("gone", None),
    };
    stated.insert("state".to_string(), json!(state));
    if let Some(why) = why {
        stated.insert("why".to_string(), json!(why));
    }
    Value::Object(stated)
}

/// Which way a page is read: rule 4 fills it the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// From the newest in reach, downwards.
    Down,
    /// The ones nearest before a cursor, upwards from it.
    Up,
}

/// The page asked for, of the images that are `whose`: rules 2 to 4.
/// Each image with what is so of it, the newest first.
async fn paged(state: &Shared, whose: Whose<'_>, parameters: &List, count: u64) -> Result<Vec<(Owned, Verdict)>, String> {
    let pool = state.store.pool(&state.client).await?;
    let way = if parameters.before.is_some() && parameters.after.is_none() { Way::Up } else { Way::Down };
    let (mut after, mut before) = (parameters.after, parameters.before);
    let mut page: Vec<(Owned, Verdict)> = Vec::new();
    loop {
        let wanted = count.saturating_sub(page.len() as u64);
        if wanted == 0 {
            break;
        }
        let reach = Reach { provider: parameters.provider.as_ref(), digest: parameters.digest.as_deref(), after, before };
        let images = owned::some(pool, whose, reach, wanted, way == Way::Up).await?;
        // Rule 4: what was read moves the cursor, kept or gone.
        let (Some(newest), Some(oldest)) = (images.first().map(|image| image.seq), images.last().map(|image| image.seq)) else {
            break;
        };
        // Rule 3.
        let mut kept = sync::synchronize(state, For::agent(whose.owner), images).await?;
        match way {
            Way::Down => {
                after = Some(oldest);
                page.append(&mut kept);
            }
            Way::Up => {
                before = Some(newest);
                kept.append(&mut page);
                page = kept;
            }
        }
    }
    Ok(page)
}

/// Whether the agent has an image in `reach`.
async fn any(state: &Shared, whose: Whose<'_>, reach: Reach<'_>) -> Result<bool, String> {
    Ok(!owned::some(state.store.pool(&state.client).await?, whose, reach, 1, false).await?.is_empty())
}

/// `list_images`: a page of the calling agent's images, as `images`,
/// with `more_before` and `more_after`.
pub async fn list(state: &Shared, owner: Owner, parameters: List) -> Result<Value, String> {
    let count = match parameters.count {
        Some(0) => return Err("`count` is how many to answer at most, and is at least 1".to_string()),
        Some(count) => count,
        None => page::COUNT,
    };
    let whose = Whose { namespace: register::namespace()?, owner: &owner };
    let images = paged(state, whose, &parameters, count).await?;
    // What is either side of the page, in the same reach, whatever became of it since.
    let within = |after, before| Reach { provider: parameters.provider.as_ref(), digest: parameters.digest.as_deref(), after, before };
    let (more_before, more_after) = match (images.first(), images.last()) {
        (Some((first, _)), Some((last, _))) => (any(state, whose, within(None, Some(first.seq))).await?, any(state, whose, within(Some(last.seq), None)).await?),
        // An empty page stands where it was asked for.
        _ => (
            match parameters.after {
                Some(after) => any(state, whose, within(None, Some(after.saturating_sub(1)))).await?,
                None => false,
            },
            match parameters.before {
                Some(before) => any(state, whose, within(Some(before.saturating_add(1)), None)).await?,
                None => false,
            },
        ),
    };
    Ok(page::answered("images", images.iter().map(|(image, verdict)| stated(image, verdict)).collect(), more_before, more_after))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sync::Facts;

    #[test]
    fn the_parameters_are_read() {
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        let list: List = serde_json::from_value(json!({ "provider": { "issuer": "i", "subject": "s" }, "digest": "sha256:aa", "after": 7, "count": 5 })).expect("a list");
        assert_eq!((list.provider.map(|provider| provider.subject), list.after, list.before, list.count), (Some("s".to_string()), Some(7), None, Some(5)));
        assert!(serde_json::from_value::<List>(json!({ "after": "sha256:aa" })).is_err());
        assert!(serde_json::from_value::<List>(json!({ "all": true })).is_err());
    }

    #[test]
    fn an_image_is_stated_with_what_is_so_of_it() {
        let image = Owned { seq: 4, provider: Provider { issuer: "i".to_string(), subject: "s".to_string() }, digest: "sha256:aa".to_string(), platforms: vec!["linux/amd64".to_string()], bytes: Some(9), origin: json!({ "sandbox": "main" }), pushed: 100, age: 5 };
        // One that is there has every platform its manifest names beside the ones held.
        let facts = Facts { platforms: vec!["linux/amd64".to_string()], manifest_platforms: vec!["linux/amd64".to_string(), "linux/arm64".to_string()], bytes: 9 };
        assert_eq!(
            stated(&image, &Verdict::Live(facts)),
            json!({ "seq": 4, "provider": { "issuer": "i", "subject": "s" }, "digest": "sha256:aa", "platforms": ["linux/amd64"], "manifest_platforms": ["linux/amd64", "linux/arm64"], "bytes": 9, "pushed": 100, "origin": { "sandbox": "main" }, "state": "accessible" })
        );
        // One whose provider cannot be asked is listed, with why, and with what was last known.
        let unreachable = stated(&image, &Verdict::Inaccessible("the provider is disabled".to_string()));
        assert_eq!((unreachable["state"].clone(), unreachable["why"].clone(), unreachable["platforms"].clone()), (json!("inaccessible"), json!("the provider is disabled"), json!(["linux/amd64"])));
        assert!(unreachable.get("manifest_platforms").is_none());
        let pending = stated(&image, &Verdict::Pending);
        assert_eq!(pending["state"], "pending");
        assert!(pending.get("why").is_none());
    }
}

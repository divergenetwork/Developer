//! `delete_image`: an image of the calling agent's, deleted from a
//! provider, or some of its platforms dropped from it there.
//!
//! An image is an agent's by this tool's own record: see
//! [`owned`](crate::owned). A provider's Store is the civilization's, and is
//! one for every agent: so deleting an agent's image is not always
//! deleting it from the provider. The rules:
//!
//! 1. **An agent deletes only its own image.** One it does not own on
//!    that provider is the tool's error, and nothing is done.
//! 2. **Where other agents own it there too**, only this agent's
//!    ownership ends: the image stays on the provider, for them.
//! 3. **Where this agent is its last owner, and this tool brought it
//!    onto the provider**, it is deleted from the provider, and then
//!    the ownership ends. A provider that says the image is in use, by
//!    a container running from it, or that cannot be asked now, is the
//!    tool's error: nothing is deleted, and the image is still the
//!    agent's. One that says it has no such image has none to delete,
//!    and the ownership ends.
//! 4. **Where this agent is its last owner, and the image was on the
//!    provider before this tool pushed it**, only the ownership ends.
//!    This tool removes from a provider only what it brought there.
//! 5. **With `platforms`, those platforms are dropped from the image
//!    in place**, on the provider: it keeps its digest, and holds
//!    fewer platforms. That is done only where rule 3 would delete the
//!    whole image: where others own it, or it was there before, it is
//!    the tool's error. Every platform the image holds, named, is the
//!    whole image, deleted as rule 3 says.
//! 6. **One image is decided one at a time**: under its lock, so that
//!    two owners deleting at once do not each find the other still
//!    there, and leave the image on the provider for nobody.

use diverge_sdk::civilization::endpoints::images::delete::client::execute::execute;
use diverge_sdk::civilization::endpoints::images::delete::client::request::Frame as Request;
use diverge_sdk::civilization::endpoints::images::delete::server::response::Frame as Answer;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::owned::{self, Whose};
use crate::providers::Provider;
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::store::failed;
use crate::sync::{self, Seen};

/// `delete_image`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// The provider the image is on, by its identity.
    pub provider: Provider,
    /// The image, by its digest, as `list_images` gives it.
    pub digest: String,
    /// The platforms to drop from the image, where only some of it is
    /// to go: as `linux/arm64`. Absent or empty, the whole image.
    #[serde(default)]
    pub platforms: Vec<String>,
}

/// What is to be done about an image, from who else owns it and
/// whether this tool brought it: rules 2 to 5.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Plan {
    /// Rule 3: deleted from the provider, and the ownership ended.
    Whole,
    /// Rule 5: these platforms dropped, and these left.
    Platforms { dropped: Vec<String>, left: Vec<String> },
    /// Rules 2 and 4: the ownership ended, and the image left where it
    /// is, for this reason.
    Ownership(&'static str),
    /// Rule 5: nothing done, for this reason.
    Refused(String),
}

/// Why an image is left on its provider where others own it too.
const OTHERS: &str = "other agents own it on that provider too";

/// Why an image is left on its provider where it was there before.
const BEFORE: &str = "it was on that provider before this tool pushed it there";

/// Rules 2 to 5. `others` is how many other owners the image has on the
/// provider, `brought` whether this tool brought it there, `asked` the
/// platforms to drop, and `held` the platforms the provider holds of
/// it now, where it said.
fn plan(others: u64, brought: bool, asked: &[String], held: Option<&[String]>) -> Plan {
    if asked.is_empty() {
        return match (others, brought) {
            (1.., _) => Plan::Ownership(OTHERS),
            (0, true) => Plan::Whole,
            (0, false) => Plan::Ownership(BEFORE),
        };
    }
    // Rule 5.
    if others > 0 {
        return Plan::Refused(format!("{OTHERS}, so no platform of it is dropped there: nothing was done"));
    }
    if !brought {
        return Plan::Refused(format!("{BEFORE}, so no platform of it is dropped there: nothing was done"));
    }
    let Some(held) = held else {
        return Plan::Refused("the provider cannot be asked which platforms of it it holds now, so none is dropped: nothing was done".to_string());
    };
    if let Some(absent) = asked.iter().find(|platform| !held.contains(platform)) {
        return Plan::Refused(format!("the provider holds no platform {absent} of it: it holds {}. Nothing was done", held.join(", ")));
    }
    let left: Vec<String> = held.iter().filter(|platform| !asked.contains(platform)).cloned().collect();
    if left.is_empty() { Plan::Whole } else { Plan::Platforms { dropped: asked.to_vec(), left } }
}

/// What the civilization said of a deletion, as whether it is done: `Ok` for
/// done, and for an image the provider has not, which is none to
/// delete; else why not. Rule 3.
fn done(answer: Result<Answer, String>) -> Result<(), String> {
    match answer {
        Ok(Answer::Deleted | Answer::NotFound) => Ok(()),
        Ok(Answer::InUse) => Err("a container is running from it".to_string()),
        Ok(Answer::PlatformNotHeld) => Err("the provider holds no such platform of it".to_string()),
        Ok(Answer::Unsupported) => Err("the provider keeps no Store".to_string()),
        Ok(Answer::Forbidden) => Err("the civilization does not let this tool delete images on that provider".to_string()),
        Ok(Answer::Error(error)) => Err(error.0.to_string()),
        Err(why) => Err(why),
    }
}

/// Have the civilization delete the image `digest` from `provider`, or only
/// `platforms` of it.
async fn deleted(state: &Shared, provider: &Provider, digest: &str, platforms: &[String]) -> Result<(), String> {
    let request = &Request { provider: sync::identity(provider), digest: digest.to_string(), platforms: platforms.to_vec(), relay: None };
    done(state.civilization.open(&state.client, "the deletion", |handle| async move { execute(&handle, request).await }).await)
}

/// `delete_image`: rules 1 to 6.
pub async fn delete(state: &Shared, owner: Owner, parameters: Delete) -> Result<Value, String> {
    let Delete { provider, digest, platforms } = parameters;
    if let Some(why) = crate::push::unnamed(&provider) {
        return Err(why);
    }
    let whose = Whose { namespace: register::namespace()?, owner: &owner };
    let pool = state.store.pool(&state.client).await?;
    let named = format!("the image {digest} on the provider {} of {}", provider.subject, provider.issuer);
    // Rule 6.
    let mut transaction = pool.begin().await.map_err(failed)?;
    owned::lock(&mut transaction, &provider, &digest).await?;
    // Rule 1, under the lock: what another just did is seen.
    let image = owned::held(pool, whose, &provider, &digest).await?.ok_or_else(|| format!("this agent does not own {named}: `list_images` lists the ones it owns"))?;
    let (others, brought) = (owned::others(&mut transaction, whose, &provider, &digest).await?, owned::brought(&mut transaction, &provider, &digest).await?);
    // What the provider holds of it now is asked only where platforms are to go.
    let held = match platforms.is_empty() {
        true => None,
        false => match sync::seen(state, &provider, &digest).await {
            Seen::Found(facts) => Some(facts.platforms),
            _ => None,
        },
    };
    let place = json!({ "issuer": provider.issuer, "subject": provider.subject });
    let answer = match plan(others, brought, &platforms, held.as_deref()) {
        // Rule 3.
        Plan::Whole => {
            deleted(state, &provider, &digest, &[]).await.map_err(|why| format!("{named} was not deleted, and is still this agent's: {why}"))?;
            owned::forget(&mut transaction, image.seq).await?;
            owned::unbring(&mut transaction, &provider, &digest).await?;
            json!({ "deleted": true, "provider": place, "digest": digest, "removed_from_provider": true })
        }
        // Rule 5.
        Plan::Platforms { dropped, left } => {
            deleted(state, &provider, &digest, &dropped).await.map_err(|why| format!("no platform was dropped from {named}: {why}"))?;
            owned::say(&mut transaction, image.seq, &left, None).await?;
            json!({ "deleted": false, "provider": place, "digest": digest, "dropped": dropped, "platforms": left })
        }
        // Rules 2 and 4.
        Plan::Ownership(why) => {
            owned::forget(&mut transaction, image.seq).await?;
            json!({ "deleted": true, "provider": place, "digest": digest, "removed_from_provider": false, "left_because": why })
        }
        Plan::Refused(why) => return Err(format!("{named}: {why}")),
    };
    transaction.commit().await.map_err(failed)?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn platforms(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_parameters_are_read() {
        let provider = json!({ "issuer": "i", "subject": "s" });
        let whole: Delete = serde_json::from_value(json!({ "provider": provider, "digest": "sha256:aa" })).expect("a deletion");
        assert!(whole.platforms.is_empty());
        let some: Delete = serde_json::from_value(json!({ "provider": provider, "digest": "sha256:aa", "platforms": ["linux/arm64"] })).expect("a deletion");
        assert_eq!(some.platforms, ["linux/arm64"]);
        assert!(serde_json::from_value::<Delete>(json!({ "digest": "sha256:aa" })).is_err());
        assert!(serde_json::from_value::<Delete>(json!({ "provider": provider, "digest": "sha256:aa", "force": true })).is_err());
    }

    #[test]
    fn a_whole_image_leaves_its_provider_only_where_this_tool_brought_it_and_nobody_else_owns_it() {
        assert_eq!(plan(0, true, &[], None), Plan::Whole);
        // Others own it: it stays for them, whoever brought it.
        assert_eq!(plan(1, true, &[], None), Plan::Ownership(OTHERS));
        assert_eq!(plan(3, false, &[], None), Plan::Ownership(OTHERS));
        // It was there before any push through this tool: it stays.
        assert_eq!(plan(0, false, &[], None), Plan::Ownership(BEFORE));
    }

    #[test]
    fn platforms_are_dropped_only_where_the_whole_image_could_be_deleted() {
        let (both, arm) = (platforms(&["linux/amd64", "linux/arm64"]), platforms(&["linux/arm64"]));
        assert_eq!(plan(0, true, &arm, Some(&both)), Plan::Platforms { dropped: arm.clone(), left: platforms(&["linux/amd64"]) });
        // Every platform it holds, named, is the whole image.
        assert_eq!(plan(0, true, &both, Some(&both)), Plan::Whole);
        assert_eq!(plan(0, true, &arm, Some(&arm)), Plan::Whole);
        // Others own it, or it was there before, or the provider cannot be asked: nothing is done.
        for refused in [plan(1, true, &arm, Some(&both)), plan(0, false, &arm, Some(&both)), plan(0, true, &arm, None)] {
            assert!(matches!(&refused, Plan::Refused(why) if why.ends_with("othing was done")), "{refused:?}");
        }
        // A platform it does not hold is named, with the ones it does.
        assert!(matches!(plan(0, true, &platforms(&["linux/riscv64"]), Some(&both)), Plan::Refused(why) if why.contains("linux/riscv64") && why.contains("linux/amd64, linux/arm64")));
    }

    #[test]
    fn a_deletion_is_done_where_the_provider_did_it_or_has_none_to_do() {
        assert_eq!(done(Ok(Answer::Deleted)), Ok(()));
        assert_eq!(done(Ok(Answer::NotFound)), Ok(()));
        assert!(done(Ok(Answer::InUse)).is_err_and(|why| why.contains("running from it")));
        assert!(done(Ok(Answer::PlatformNotHeld)).is_err());
        assert!(done(Err("the civilization could not be reached".to_string())).is_err());
    }
}

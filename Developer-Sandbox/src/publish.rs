//! `publish_image`: an image this sandbox pushed, published to
//! `registry.diverge.network`.
//!
//! A push puts an image into the daemon's Store on a provider, where
//! the daemon can run it. A publish sends it on from there to the
//! registry, where anyone can pull it.
//!
//! The rules:
//!
//! 1. **The sandbox publishes only what it pushed.** Every push made
//!    with `push_image` is kept in the sandbox's database, by the
//!    image's digest and the provider it went to, and a publish of
//!    any other digest is refused. An image somebody else put in the
//!    Store is not this sandbox's to publish.
//! 2. **It is published from the provider it was pushed to**: the one
//!    named, where it was pushed there, and otherwise the last one it
//!    was pushed to.
//! 3. **It is published as an account**, into that account's own
//!    namespace, which is its username. The credential is the
//!    Developer tool's to give: it has it of the identity tool of its
//!    namespace, and the sandbox asks the Developer tool and no other.
//! 4. **The credential is used for the one publish**, and kept
//!    nowhere: not in the database, and not on the disk.

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::daemon::agent_log::Identity;
use diverge_sdk::daemon::endpoints::images::publish::client::execute::execute;
use diverge_sdk::daemon::endpoints::images::publish::client::request::{Credential, Frame as Request, Part};
use diverge_sdk::daemon::endpoints::images::publish::server::response::Frame as Answer;
use diverge_sdk::shared::containers::request::Reference;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::Row as _;

use crate::providers::Provider;
use crate::{developer, persist};

/// The registry an image is published to.
const HOST: &str = "registry.diverge.network";

/// The pushes this sandbox made: rule 1.
pub const STATEMENT: &str = "create table if not exists pushed (
        digest text not null,
        issuer text not null,
        subject text not null,
        pushed timestamptz not null default now(),
        primary key (digest, issuer, subject)
    )";

/// `publish_image`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Publish {
    /// The image, by its digest as `push_image` answered it. Only an
    /// image this sandbox pushed is published.
    pub digest: String,
    /// The account it is published as: its username, or
    /// `<issuer>.<id>`. It goes into that account's own namespace at
    /// the registry, which is its username.
    pub account: String,
    /// The repository it goes into, in that namespace, by its name: one
    /// that is there already, as the Developer tool's
    /// `create_registry_repository` makes it.
    pub repository: String,
    /// The tags it is given there, as `1.0.0` and `latest` are. Absent,
    /// none: it is reached by its digest alone.
    #[serde(default)]
    pub tags: Vec<String>,
    /// The provider it is published from, where it was pushed to more
    /// than one: one of those. Absent, the last it was pushed to.
    #[serde(default)]
    pub provider: Option<Provider>,
}

/// Keep that the image `digest` was pushed to `provider`: rule 1. An
/// image pushed there again is kept as pushed now.
pub async fn record(digest: &str, provider: &Provider) -> Result<(), String> {
    sqlx::query("insert into pushed (digest, issuer, subject) values ($1, $2, $3) on conflict (digest, issuer, subject) do update set pushed = now()").bind(digest).bind(&provider.issuer).bind(&provider.subject).execute(persist::pool().await?).await.map_err(persist::failed)?;
    Ok(())
}

/// The providers the image `digest` was pushed to by this sandbox,
/// the last first.
async fn pushed_to(digest: &str) -> Result<Vec<Provider>, String> {
    let rows = sqlx::query("select issuer, subject from pushed where digest = $1 order by pushed desc").bind(digest).fetch_all(persist::pool().await?).await.map_err(persist::failed)?;
    rows.iter().map(|row| Ok(Provider { issuer: row.try_get("issuer")?, subject: row.try_get("subject")? })).collect::<Result<_, sqlx::Error>>().map_err(persist::failed)
}

/// The provider a publish is made from: rules 1 and 2. `pushed` is
/// where the image was pushed to, the last first, and `asked` the one
/// the caller named, where it named one.
fn from(digest: &str, pushed: Vec<Provider>, asked: Option<Provider>) -> Result<Provider, String> {
    if pushed.is_empty() {
        return Err(format!("this sandbox did not push an image with the digest {digest}, and it publishes only what it pushed: `push_image` pushes one, and answers the digest to give here"));
    }
    match asked {
        Some(asked) if pushed.contains(&asked) => Ok(asked),
        Some(asked) => Err(format!("this sandbox did not push the image to the provider {} of {}: it pushed it to {}", asked.subject, asked.issuer, pushed.iter().map(|provider| format!("{} of {}", provider.subject, provider.issuer)).collect::<Vec<_>>().join(", "))),
        None => pushed.into_iter().next().ok_or_else(|| "the image was pushed nowhere".to_string()),
    }
}

/// Whether `name` may be a repository's name, or a tag.
fn named(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && !name.contains(['/', '?', '#', '%', ' ', ':', '@']) && name != "." && name != ".."
}

/// `publish_image`: the image, published. It answers `image`, the
/// name it is pulled by, and `published`, what the registry now has
/// of it: its digest there, and its tags.
pub async fn publish(parameters: Publish) -> Result<Value, String> {
    if !named(&parameters.repository) {
        return Err(format!("`repository` is a repository's name, as `my-tool` is, and {:?} is not", parameters.repository));
    }
    if let Some(tag) = parameters.tags.iter().find(|tag| !named(tag)) {
        return Err(format!("a tag is a short name, as `1.0.0` is, and {tag:?} is not"));
    }
    let (template, index) = crate::developer().ok_or("this sandbox was made with no `developer_template`, so it has no account to publish as: a sandbox is made with the template id of the Developer tool it works through")?;
    // Rules 1 and 2.
    let provider = from(&parameters.digest, pushed_to(&parameters.digest).await?, parameters.provider)?;
    // Rule 3.
    let credential = developer::credential(&template, index, parameters.account.trim()).await?;
    let namespace = credential.username.as_deref().ok_or_else(|| format!("the account {} has no username at identity.diverge.network, so it owns no namespace at the registry to publish into", parameters.account))?;
    let image = format!("{HOST}/{namespace}/{}", parameters.repository);
    let request = Request {
        images: vec![Part { digest: parameters.digest.clone(), platforms: None }],
        reference: Reference { registry: HOST.to_string(), name: format!("{namespace}/{}", parameters.repository) },
        tags: parameters.tags,
        // Rule 4.
        credential: Some(Credential { username: credential.issuer, password: credential.token }),
        provider: Some(Identity { issuer: provider.issuer, subject: provider.subject }),
        relay: None,
    };
    let handle = Client::new().daemon().await.map_err(|error| format!("the daemon could not be reached: {error}"))?;
    let mut answers = execute(&handle, &request).await.map_err(|error| format!("the publish could not be asked of the daemon: {error}"))?;
    loop {
        let why = match answers.next().await {
            // Progress: a blob moved, platforms landed, images merged,
            // a blob the registry took.
            Some(Ok(Answer::Blob(_) | Answer::Added(_) | Answer::Merged(_) | Answer::Uploaded(_))) => continue,
            Some(Ok(Answer::Published(published))) => return Ok(json!({ "image": image, "published": published })),
            Some(Ok(Answer::Forbidden)) => "the daemon does not let the sandbox publish images".to_string(),
            Some(Ok(Answer::NotFound)) => "the daemon has no record of the provider the image was pushed to".to_string(),
            Some(Ok(Answer::NoProvider)) => "no provider the daemon reaches keeps a Store and uses the registry".to_string(),
            Some(Ok(Answer::RegistryUnlisted)) => "the provider the image was pushed to does not use the registry".to_string(),
            Some(Ok(Answer::Unsupported)) => "the provider the image was pushed to keeps no Store".to_string(),
            Some(Ok(Answer::Unavailable)) => "the image is no longer in the Store it was pushed to: push it again".to_string(),
            Some(Ok(Answer::PlatformRepeated)) => "two of the images take the same platform".to_string(),
            Some(Ok(Answer::PlatformNotFound)) => "a platform named is not one the image has".to_string(),
            Some(Ok(Answer::InsufficientCapacity)) => "the provider's Store has no room to gather the image".to_string(),
            Some(Ok(Answer::ProofFailed)) => "a source did not prove it holds what it sent".to_string(),
            Some(Ok(Answer::Malformed)) => "what was to be published is no image the registry takes, or a tag or the repository's name is none".to_string(),
            Some(Ok(Answer::Unauthorized)) => "the registry refused the account's credential".to_string(),
            Some(Ok(Answer::Denied)) => format!("the registry does not let the account write to {image}: the repository is not there, or is another account's. The Developer tool's `create_registry_repository` makes one"),
            Some(Ok(Answer::Error(error))) => error.0.to_string(),
            Some(Err(error)) => error.to_string(),
            None => "the daemon ended the publish before saying how it ended".to_string(),
        };
        return Err(format!("nothing was published: {why}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn provider(subject: &str) -> Provider {
        Provider { issuer: "https://identity.diverge.network".to_string(), subject: subject.to_string() }
    }

    #[test]
    fn the_parameters_are_read() {
        let publish: Publish = serde_json::from_value(json!({ "digest": "sha256:aa", "account": "ronald", "repository": "my-tool" })).expect("the three that are required");
        assert!(publish.tags.is_empty() && publish.provider.is_none());
        assert!(serde_json::from_value::<Publish>(json!({ "digest": "sha256:aa", "repository": "my-tool" })).is_err());
        // The namespace is the account's own, and is not named.
        assert!(serde_json::from_value::<Publish>(json!({ "digest": "sha256:aa", "account": "ronald", "repository": "my-tool", "namespace": "other" })).is_err());
    }

    #[test]
    fn only_what_was_pushed_here_is_published_from_where_it_was_pushed() {
        // Never pushed: refused, whatever is asked.
        assert!(from("sha256:aa", Vec::new(), None).is_err());
        assert!(from("sha256:aa", Vec::new(), Some(provider("one"))).is_err());
        // Pushed to two: the last, unless one of them is named.
        let pushed = vec![provider("last"), provider("first")];
        assert_eq!(from("sha256:aa", pushed.clone(), None), Ok(provider("last")));
        assert_eq!(from("sha256:aa", pushed.clone(), Some(provider("first"))), Ok(provider("first")));
        // A provider it was not pushed to is refused, with where it was.
        let refused = from("sha256:aa", pushed, Some(provider("other"))).expect_err("not pushed there");
        assert!(refused.contains("last") && refused.contains("first"), "{refused}");
    }

    #[test]
    fn what_a_repository_and_a_tag_may_be() {
        for name in ["my-tool", "1.0.0", "latest", "a_b"] {
            assert!(named(name), "{name}");
        }
        for name in ["", "a/b", "a:b", "a@b", "..", "a b"] {
            assert!(!named(name), "{name}");
        }
    }
}

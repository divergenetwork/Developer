//! `push_image`: an image built in the sandbox, pushed into the
//! daemon's Store on a provider.
//!
//! The daemon's `images::push`, with the sandbox as its source: the
//! provider asks for the image's manifest, each blob it does not hold
//! and a proof, the daemon carries each ask here, and each is answered
//! from the image as `buildah` wrote it out: see
//! [`layout`](crate::layout).

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::daemon::agent_log::Identity;
use diverge_sdk::daemon::endpoints::images::push::client::execute::execute;
use diverge_sdk::daemon::endpoints::images::push::client::request::{Frame as Request, Source};
use diverge_sdk::daemon::endpoints::images::push::server::response::Frame as Answer;
use diverge_sdk::shared::containers::request::Image;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::build::end;
use crate::layout::Layout;
use crate::providers::Provider;
use crate::{buildah, images};

/// `push_image`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Push {
    /// The image to push, by its digest in the sandbox: the `digest`
    /// a `build_image` answered, or one `list_images` lists.
    pub digest: String,
    /// The provider whose Store of the daemon's the image goes into,
    /// by its identity: `list_providers` lists them.
    pub provider: Provider,
}

impl Push {
    /// What is wrong with the parameters as they are written.
    fn refused(&self) -> Option<String> {
        let hex = self.digest.strip_prefix("sha256:").unwrap_or("");
        if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Some(format!("`digest` is a digest a build answered, `sha256:` and 64 hexadecimal characters, and {:?} is not", self.digest));
        }
        if self.provider.issuer.is_empty() || self.provider.subject.is_empty() {
            return Some("`provider` is a provider's identity: its `issuer` and its `subject`, neither empty".to_string());
        }
        None
    }

}

/// The arguments `buildah` is run with to write the image `id` out as
/// an OCI image layout in `directory`.
///
/// `--disable-compression`: the layers are written as they are. In
/// `buildah`'s storage a layer is its files, and no archive of it is
/// kept, so compressing would be done again, for every layer, at
/// every push, and the image would be held under another digest than
/// the one a build answered.
fn arguments(id: &str, directory: &str) -> [String; 4] {
    ["push".to_string(), "--disable-compression".to_string(), id.to_string(), format!("oci:{directory}")]
}

/// A directory no other push writes its image to, among the
/// sandbox's own temporary files.
fn directory() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    format!("{}/{}-{}.oci", crate::paths::TMP, std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

/// `push_image`: the image pushed, and the digest it is held under.
///
/// The rules:
///
/// 1. The image is the one in `buildah`'s storage that has the digest
///    named. It is written out as an OCI image layout, in a directory
///    of the push's own, which is removed when the push ends, however
///    it ends.
/// 2. The digest pushed is the digest of the image as written out,
///    read from what was written and not taken from the caller: it is
///    the digest named unless writing the image out changed its
///    manifest. The platform is the one its config states, and is not
///    asked of the caller.
/// 3. A push that ends with the image in the Store answers `digest`,
///    which a template names; `pushed`, `false` where the Store held
///    it already and nothing moved; `platforms`; and, where it moved,
///    `bytes`.
/// 4. Any other end is the tool's error, in words.
pub async fn push(parameters: Push) -> Result<Value, String> {
    if let Some(why) = parameters.refused() {
        return Err(why);
    }
    tokio::fs::create_dir_all(crate::paths::TMP).await.map_err(|error| format!("the sandbox's temporary directory could not be made: {error}"))?;
    let directory = directory();
    let outcome = written(&parameters, &directory).await;
    // Rule 1.
    let _ = tokio::fs::remove_dir_all(&directory).await;
    outcome
}

/// The push, the image written to `directory` first.
/// What a push answers, `answer`, once the push is kept as one this
/// sandbox made: `publish_image` publishes only those. Where it could
/// not be kept, the image is in the Store all the same, and the answer
/// says what that leaves undone.
async fn recorded(mut answer: Value, provider: &Provider) -> Value {
    let digest = answer["digest"].as_str().unwrap_or_default().to_string();
    if let Err(why) = crate::publish::record(&digest, provider).await {
        answer["note"] = json!(format!("the image is in the Store, and could not be kept as pushed by this sandbox, so `publish_image` will refuse it until it is pushed again: {why}"));
    }
    answer
}

async fn written(parameters: &Push, directory: &str) -> Result<Value, String> {
    // Rule 1.
    let id = images::id_of(&parameters.digest).await?;
    let said = buildah::say(&arguments(&id, directory)).await?;
    if !said.success {
        return Err(format!("the image could not be written out of buildah's storage, {}:\n{}", said.status, end(&said.output())));
    }
    let layout = Layout::read(Path::new(directory)).await.map_err(|why| format!("the image was written out, and could not be read back: {why}"))?;
    // Rule 2.
    let (digest, platform) = (layout.digest().to_string(), layout.platform().to_string());
    let request = Request {
        provider: Identity { issuer: parameters.provider.issuer.clone(), subject: parameters.provider.subject.clone() },
        image: Image { digest: digest.clone(), references: Vec::new() },
        source: Source::Client,
        platforms: vec![platform.clone()],
        relay: None,
    };
    let handle = Client::new().daemon().await.map_err(|error| format!("the daemon could not be reached: {error}"))?;
    let mut answers = execute(&handle, &request, Arc::new(layout)).await.map_err(|error| format!("the push could not be asked of the daemon: {error}"))?;
    loop {
        let why = match answers.next().await {
            // Progress: a blob the provider took, platforms it now holds.
            Some(Ok(Answer::Blob(_) | Answer::Added(_))) => continue,
            // Rule 3.
            Some(Ok(Answer::Pushed(pushed))) => return Ok(recorded(json!({ "digest": pushed.digest, "pushed": true, "platforms": pushed.platforms, "bytes": pushed.bytes }), &parameters.provider).await),
            Some(Ok(Answer::Exists(exists))) => return Ok(recorded(json!({ "digest": exists.digest, "pushed": false, "platforms": [platform] }), &parameters.provider).await),
            // Rule 4.
            Some(Ok(Answer::InsufficientCapacity)) => "the provider's Store has no room for it".to_string(),
            Some(Ok(Answer::Unavailable)) => "the provider asked for a part of the image and was not answered".to_string(),
            Some(Ok(Answer::ProofFailed)) => "the provider could not be shown that the sandbox holds the image".to_string(),
            Some(Ok(Answer::Malformed)) => "the provider does not take the image as it was written out".to_string(),
            Some(Ok(Answer::Unsupported)) => "the provider keeps no Store".to_string(),
            Some(Ok(Answer::Forbidden)) => "the daemon does not let the sandbox push to that provider".to_string(),
            Some(Ok(Answer::NotFound)) => "the daemon has no record of that provider".to_string(),
            Some(Ok(Answer::PlatformNotFound)) => format!("the provider did not find the platform {platform} in the image"),
            Some(Ok(Answer::Error(error))) => error.0.to_string(),
            Some(Err(error)) => error.to_string(),
            None => "the daemon ended the push before saying how it ended".to_string(),
        };
        return Err(format!("the image {digest} was not pushed: {why}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameters(value: Value) -> Push {
        serde_json::from_value(value).expect("the parameters decode")
    }

    #[test]
    fn the_arguments_of_a_push() {
        let (id, digest) = ("ab".repeat(32), format!("sha256:{}", "cd".repeat(32)));
        let provider = json!({ "issuer": "https://identity.diverge.network", "subject": "ronald.provider" });
        let push = parameters(json!({ "digest": digest, "provider": provider }));
        assert_eq!(push.refused(), None);
        assert_eq!(arguments(&id, "/tmp/x.oci"), ["push", "--disable-compression", id.as_str(), "oci:/tmp/x.oci"]);
        assert!(serde_json::from_value::<Push>(json!({ "digest": digest, "provider": provider, "compress": true })).is_err());
    }

    #[test]
    fn what_is_refused() {
        let provider = json!({ "issuer": "i", "subject": "s" });
        let digest = format!("sha256:{}", "ab".repeat(32));
        assert!(parameters(json!({ "digest": "--all", "provider": provider })).refused().is_some());
        assert!(parameters(json!({ "digest": "ab".repeat(32), "provider": provider })).refused().is_some());
        assert!(parameters(json!({ "digest": digest, "provider": { "issuer": "", "subject": "s" } })).refused().is_some());
        assert!(serde_json::from_value::<Push>(json!({ "digest": digest })).is_err());
        assert!(serde_json::from_value::<Push>(json!({ "id": "ab".repeat(32), "provider": provider })).is_err());
    }
}

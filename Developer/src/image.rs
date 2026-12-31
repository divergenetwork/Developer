//! `get_image_info`, `get_image_readme` and `get_image_schema`: what
//! an image's `/.diverge/DIVERGE.md` says of it, by the image's digest.
//!
//! The rules:
//!
//! 1. **It is one read, answered in three parts**, because two of them
//!    are long: `get_image_schema` answers the schema of the arguments
//!    the image takes; `get_image_readme` the document's text; and
//!    `get_image_info` everything else it states.
//! 2. **They are for any image**, and not only one the calling agent
//!    owns. Everything else of this tool is for what the caller owns.
//! 3. **The image is found wherever the civilization can find it**: on a
//!    provider that holds it, or in a registry that `references`
//!    names. One found nowhere is this tool's error.
//! 4. **An image with no document is no agent and no tool**, and that
//!    is this tool's error too.

use diverge_sdk::civilization::client::stream::OpenError;
use diverge_sdk::civilization::endpoints::images::read::client::execute::{ExecuteError, execute};
use diverge_sdk::civilization::endpoints::images::read::client::request::Frame as Request;
use diverge_sdk::shared::containers::info::response::Frame as Info;
use diverge_sdk::shared::containers::request::{Image, Reference};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fault::{Fault, once_more, said};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::why::For;

/// The parameters of the three tools: one image.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct One {
    /// The image, by its digest: `sha256:` and 64 hexadecimal digits,
    /// as `push_image` and `list_images` answer it.
    pub digest: String,
    /// The registries that hold it, each a `registry` and a `name`,
    /// where no provider holds it. Absent, none.
    #[serde(default)]
    pub references: Vec<Reference>,
}

/// Which part of the document a tool answers: rule 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// Everything but the schema and the text.
    Info,
    /// The text.
    Readme,
    /// The schema of the arguments.
    Schema,
}

/// What is wrong with `digest` as it is written, if anything.
fn refused(digest: &str) -> Option<String> {
    let fit = digest.strip_prefix("sha256:").is_some_and(|hex| hex.len() == 64 && hex.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')));
    (!fit).then(|| format!("`digest` is `sha256:` and 64 lowercase hexadecimal digits, and {digest:?} is not"))
}

/// The part `part` of the document `document`, an image's whole
/// document as JSON, with the platforms it was found for: rule 1.
fn answered(part: Part, mut document: Value, digest: &str, platforms: &[String]) -> Value {
    let (schema, body) = (document.get_mut("schema").map(Value::take).unwrap_or_default(), document.get_mut("body").map(Value::take).unwrap_or_default());
    match part {
        Part::Schema => json!({ "digest": digest, "schema": schema }),
        Part::Readme => json!({ "digest": digest, "readme": body }),
        Part::Info => {
            if let Some(members) = document.as_object_mut() {
                members.remove("schema");
                members.remove("body");
                members.insert("digest".to_string(), json!(digest));
                members.insert("platforms".to_string(), json!(platforms));
            }
            document
        }
    }
}

/// The document of the image `digest`, whole, as JSON, and the
/// platforms it was found for: rules 3 and 4.
pub async fn document(state: &Shared, why: For<'_>, digest: &str, references: Vec<Reference>) -> Result<(Value, Vec<String>), String> {
    let doing = &format!("read what the image {digest} says of itself");
    let request = &Request { justification: Some(why.says(doing)), image: Image { digest: digest.to_string(), references }, platforms: None, ignore: Vec::new(), relay: None };
    let reading = once_more(|| async {
        let opened = state
            .civilization
            .open(&state.client, |handle| async move {
                match execute(&handle, request).await {
                    Err(ExecuteError::Send(error)) => Err(OpenError::Send(error)),
                    Err(ExecuteError::Request(error)) => Err(OpenError::Request(error)),
                    answered => Ok(answered),
                }
            })
            .await?;
        opened.map_err(|error| match error {
            // Rule 3.
            ExecuteError::NotFound => Fault::Settled(format!("the image {digest} was not read: no provider the civilization reaches holds it, and no registry named holds it")),
            ExecuteError::Unauthorized => Fault::refused(doing, None),
            ExecuteError::UnauthorizedWithMessage(message) => Fault::refused(doing, Some(message)),
            ExecuteError::UnauthorizedWithError(error) => Fault::undecided(doing, &error),
            ExecuteError::Civilization(error) => Fault::failed(doing, &error),
            other => Fault::Settled(format!("the image {digest} was not read: {other}")),
        })
    })
    .await?;
    let platforms = reading.platforms().to_vec();
    let info = reading.info_frame().await;
    let _ = reading.cancel().await;
    match info.map_err(|error| format!("the document of the image {digest} was not read: {error}"))? {
        Info::Info(document) => Ok((serde_json::to_value(&document).unwrap_or_default(), platforms)),
        // Rule 4.
        Info::Missing => Err(format!("the image {digest} has no `/.diverge/DIVERGE.md`: it is no agent and no tool")),
        Info::TooLarge => Err(format!("the `/.diverge/DIVERGE.md` of the image {digest} is larger than a document may be")),
        Info::Error(error) => Err(format!("the document of the image {digest} was not read: {}", said(&error))),
    }
}

/// One of the three tools: rules 1 to 4.
pub async fn get(state: &Shared, owner: &Owner, part: Part, parameters: One) -> Result<Value, String> {
    let digest = parameters.digest.trim().to_string();
    if let Some(why) = refused(&digest) {
        return Err(why);
    }
    let (document, platforms) = document(state, For::agent(owner), &digest, parameters.references).await?;
    Ok(answered(part, document, &digest, &platforms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_named_by_its_digest() {
        let digest = format!("sha256:{}", "ab".repeat(32));
        assert_eq!(refused(&digest), None);
        for wrong in ["", "ab", &"ab".repeat(32), &format!("sha256:{}", "AB".repeat(32)), &format!("sha256:{}", "ab".repeat(31)), &format!("sha512:{}", "ab".repeat(32))] {
            assert!(refused(wrong).is_some(), "{wrong:?}");
        }
        assert!(serde_json::from_value::<One>(json!({ "digest": digest })).is_ok());
        assert!(serde_json::from_value::<One>(json!({ "digest": digest, "references": [{ "registry": "registry.diverge.network", "name": "diverge/x" }] })).is_ok());
        assert!(serde_json::from_value::<One>(json!({})).is_err());
        assert!(serde_json::from_value::<One>(json!({ "digest": digest, "platforms": [] })).is_err());
    }

    #[test]
    fn the_document_is_answered_in_three_parts() {
        let document = || json!({ "type": "tool", "name": "Notes", "description": "Keeps notes.", "schema": { "type": "object" }, "memory": 1024, "disk": 2048, "mode": "lazy", "scope": "instance", "api": true, "body": "# Notes\n" });
        let platforms = ["linux/amd64".to_string()];
        assert_eq!(answered(Part::Schema, document(), "sha256:aa", &platforms), json!({ "digest": "sha256:aa", "schema": { "type": "object" } }));
        assert_eq!(answered(Part::Readme, document(), "sha256:aa", &platforms), json!({ "digest": "sha256:aa", "readme": "# Notes\n" }));
        // Everything else, with the image and the platforms it was found for.
        assert_eq!(
            answered(Part::Info, document(), "sha256:aa", &platforms),
            json!({ "type": "tool", "name": "Notes", "description": "Keeps notes.", "memory": 1024, "disk": 2048, "mode": "lazy", "scope": "instance", "api": true, "digest": "sha256:aa", "platforms": ["linux/amd64"] })
        );
    }
}

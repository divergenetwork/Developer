//! `build_image`: an image, built from a Containerfile the agent
//! wrote, and its digest.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::{buildah, developer, images};

/// How much of what a build wrote is answered: its end, where a
/// failure says why and a success says what was cached.
const OUTPUT_CHARACTERS: usize = 20_000;

/// `build_image`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(extend("required" = ["context", "push_to"]))]
pub struct Build {
    /// The build's context: the directory the Containerfile's `COPY`
    /// and `ADD` read from. An absolute path in the sandbox.
    pub context: String,
    /// The Containerfile, as an absolute path in the sandbox. Absent,
    /// the file named `Containerfile` in the context.
    #[serde(default)]
    pub containerfile: Option<String>,
    /// Directories of the sandbox mounted into every `RUN` step, read
    /// and written: what a package manager or a compiler keeps between
    /// builds. A build never puts them in the image. Yours to fill and
    /// to empty; one that does not exist is made.
    #[serde(default)]
    pub mounts: Vec<Mount>,
    /// A value for each `ARG` of the Containerfile, by its name.
    #[serde(default)]
    pub build_args: BTreeMap<String, String>,
    /// Where the image is pushed once it is built, to be run in Diverge.
    /// `null` pushes nothing: the image is gone when the sandbox stops,
    /// seconds after its last use.
    #[serde(deserialize_with = "written")]
    pub push_to: Option<PushTo>,
}

/// A member that may be `null`, and must be written.
fn written<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<PushTo>, D::Error> {
    Option::deserialize(deserializer)
}

/// Where a built image is pushed, and why.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PushTo {
    /// The provider, by its identity: the Developer tool's
    /// `list_providers` lists them.
    pub provider: Provider,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// A provider's identity.
#[derive(Debug, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    pub issuer: String,
    pub subject: String,
}

/// Rule 6: the Developer tool that pushes for a build asked by `caller`,
/// or why none does.
fn pusher<'a>(to: &PushTo, developer: Option<&'a crate::Developer>, caller: Option<&crate::Agent>) -> Result<&'a crate::Developer, String> {
    if to.provider.issuer.is_empty() || to.provider.subject.is_empty() {
        return Err("`push_to.provider` is a provider's identity: its `issuer` and its `subject`, neither empty".to_string());
    }
    if to.justification.trim().is_empty() {
        return Err("`push_to.justification` says why, for whoever authorizes it, and is empty".to_string());
    }
    let developer = developer.ok_or("this sandbox was made with no Developer tool, so nothing pushes its images: `push_to` is `null`")?;
    if caller != Some(&developer.agent) {
        return Err("an image built here is pushed for the agent whose sandbox this is, and another is calling: `push_to` is `null`".to_string());
    }
    Ok(developer)
}

/// A directory of the sandbox, mounted into a build's `RUN` steps.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Mount {
    /// The directory, as an absolute path in the sandbox.
    pub source: String,
    /// Where a `RUN` step finds it, as an absolute path.
    pub target: String,
}

/// Whether `path` is an absolute path that `buildah` can be handed:
/// from the root, and with nothing in it that an argument splits on.
fn absolute(path: &str) -> bool {
    path.starts_with('/') && !path.contains(':') && !path.contains(',') && !path.contains('\0')
}

impl Build {
    /// The Containerfile's path: the one named, or `Containerfile` in
    /// the context.
    fn containerfile(&self) -> String {
        match &self.containerfile {
            Some(containerfile) => containerfile.clone(),
            None => format!("{}/Containerfile", self.context.trim_end_matches('/')),
        }
    }

    /// What is wrong with the parameters as they are written, before
    /// anything is looked at.
    fn refused(&self) -> Option<String> {
        if !absolute(&self.context) {
            return Some(format!("`context` is an absolute path, and {:?} is not", self.context));
        }
        if let Some(containerfile) = &self.containerfile
            && !absolute(containerfile)
        {
            return Some(format!("`containerfile` is an absolute path, and {containerfile:?} is not"));
        }
        for mount in &self.mounts {
            if !absolute(&mount.source) {
                return Some(format!("a mount's `source` is an absolute path, and {:?} is not", mount.source));
            }
            if !absolute(&mount.target) {
                return Some(format!("a mount's `target` is an absolute path, and {:?} is not", mount.target));
            }
        }
        for name in self.build_args.keys() {
            if name.is_empty() || name.contains('=') {
                return Some(format!("a build argument's name is not empty and has no `=`, and {name:?} is not that"));
            }
        }
        None
    }

    /// The arguments `buildah` is run with, the image's id written to
    /// `iidfile`.
    ///
    /// `--layers=true` is the layer cache: every step's layer is kept,
    /// and a step whose inputs have not changed is not run again.
    fn arguments(&self, iidfile: &str) -> Vec<String> {
        let mut arguments = vec!["build".to_string(), "--layers=true".to_string(), "--iidfile".to_string(), iidfile.to_string(), "--file".to_string(), self.containerfile()];
        for mount in &self.mounts {
            arguments.push("--volume".to_string());
            arguments.push(format!("{}:{}:rw", mount.source, mount.target));
        }
        for (name, value) in &self.build_args {
            arguments.push("--build-arg".to_string());
            arguments.push(format!("{name}={value}"));
        }
        arguments.push(self.context.clone());
        arguments
    }
}

/// The end of `text`, at most [`OUTPUT_CHARACTERS`] of it.
pub(crate) fn end(text: &str) -> String {
    let count = text.chars().count();
    if count <= OUTPUT_CHARACTERS {
        return text.to_string();
    }
    let kept: String = text.chars().skip(count - OUTPUT_CHARACTERS).collect();
    format!("[{} characters before this are left out]\n{kept}", count - OUTPUT_CHARACTERS)
}

/// A file no other build writes its image's id to, among the
/// sandbox's own temporary files.
fn iidfile() -> String {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    format!("{}/{}-{}.iid", crate::paths::TMP, std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed))
}

/// The digest of the image `id` names, in `buildah`'s storage: what
/// `buildah inspect` says it is, or else what `buildah images` lists
/// beside it.
async fn digest(id: &str) -> Result<String, String> {
    let digest = |text: &str| {
        let text = text.trim();
        (text.starts_with("sha256:") && text.len() == 71).then(|| text.to_string())
    };
    let inspected = buildah::run(&["inspect", "--type", "image", "--format", "{{.FromImageDigest}}", id]).await;
    if let Some(found) = inspected.as_deref().ok().and_then(digest) {
        return Ok(found);
    }
    let bare = id.trim_start_matches("sha256:");
    images::stored(true)
        .await?
        .into_iter()
        .find(|image| image.id == bare)
        .and_then(|image| image.digest.as_deref().and_then(digest))
        .ok_or_else(|| format!("the image {id} was built, and buildah states no digest for it"))
}

/// `build_image`: the image built, and the digest of it.
///
/// The rules:
///
/// 1. The parameters are refused as written before anything is looked
///    at; then the context is a directory and the Containerfile a
///    file, or the build is refused.
/// 2. A mount's directory that does not exist is made.
/// 3. A build that fails answers how it ended and the end of what it
///    wrote.
/// 4. A build that succeeds answers `digest`, the image's digest in
///    the sandbox's storage; `id`, the image's id there; and `output`,
///    the end of what the build wrote.
/// 5. A build that succeeds is put into the record of builds, with
///    its context and its Containerfile, for `list_images`.
/// 6. **With `push_to`, a build is answered once its image is pushed.**
///    The sandbox stops seconds after its last use, and the image with
///    it, so a push asked for afterwards may come too late. The call is a
///    use, and holds the sandbox until the push has ended. `digest` is
///    then the one pushed, which a template names, and `built` the one
///    here. What cannot be pushed at all is refused before the build.
pub async fn build(parameters: Build, caller: Option<&crate::Agent>) -> Result<Value, String> {
    if let Some(why) = parameters.refused() {
        return Err(why);
    }
    let push = match &parameters.push_to {
        Some(to) => Some((pusher(to, crate::developer(), caller)?, to)),
        None => None,
    };
    if !Path::new(&parameters.context).is_dir() {
        return Err(format!("the context {} is not a directory", parameters.context));
    }
    let containerfile = parameters.containerfile();
    if !Path::new(&containerfile).is_file() {
        return Err(format!("the Containerfile {containerfile} is not a file"));
    }
    for mount in &parameters.mounts {
        tokio::fs::create_dir_all(&mount.source).await.map_err(|error| format!("the mount {} could not be made: {error}", mount.source))?;
    }
    tokio::fs::create_dir_all(crate::paths::TMP).await.map_err(|error| format!("the sandbox's temporary directory could not be made: {error}"))?;
    let iidfile = iidfile();
    let said = buildah::say(&parameters.arguments(&iidfile)).await;
    let id = tokio::fs::read_to_string(&iidfile).await;
    let _ = tokio::fs::remove_file(&iidfile).await;
    let said = said?;
    if !said.success {
        return Err(format!("the build failed, {}:\n{}", said.status, end(&said.output())));
    }
    let id = id.map_err(|error| format!("the build succeeded, and the id of its image could not be read: {error}"))?;
    let id = id.trim();
    let digest = digest(id).await?;
    // Rule 5.
    images::remember(images::Built::now(id, &digest, &parameters.context, &containerfile)).await;
    let output = end(&said.output());
    // Rule 6.
    let Some((developer, to)) = push else {
        return Ok(json!({ "digest": digest, "id": id, "output": output }));
    };
    let pushed = developer::push(developer, &digest, to).await.map_err(|why| format!("the image {digest} was built, and was not pushed: {why}"))?;
    Ok(answered(pushed, &digest, id, &output))
}

/// Rule 6: the answer of a build whose image was pushed, `pushed` being
/// what the push answered.
fn answered(pushed: Value, digest: &str, id: &str, output: &str) -> Value {
    let mut answer = pushed;
    answer["built"] = json!(digest);
    answer["id"] = json!(id);
    answer["output"] = json!(output);
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameters(mut value: Value) -> Build {
        value["push_to"] = Value::Null;
        serde_json::from_value(value).expect("the parameters decode")
    }

    #[test]
    fn the_arguments_of_a_build() {
        let build = parameters(json!({
            "context": "/work/tool/",
            "mounts": [{ "source": "/cache/cargo", "target": "/usr/local/cargo/registry" }],
            "build_args": { "PROFILE": "release" },
        }));
        assert_eq!(build.refused(), None);
        assert_eq!(
            build.arguments("/tmp/x.iid"),
            ["build", "--layers=true", "--iidfile", "/tmp/x.iid", "--file", "/work/tool/Containerfile", "--volume", "/cache/cargo:/usr/local/cargo/registry:rw", "--build-arg", "PROFILE=release", "/work/tool/"]
        );
    }

    #[test]
    fn a_containerfile_named_is_the_one_used() {
        let build = parameters(json!({ "context": "/work", "containerfile": "/work/tool/Containerfile" }));
        assert_eq!(build.arguments("i"), ["build", "--layers=true", "--iidfile", "i", "--file", "/work/tool/Containerfile", "/work"]);
    }

    #[test]
    fn what_is_refused() {
        assert!(parameters(json!({ "context": "work" })).refused().is_some());
        assert!(parameters(json!({ "context": "/work", "containerfile": "Containerfile" })).refused().is_some());
        assert!(parameters(json!({ "context": "/work", "mounts": [{ "source": "/a:/b", "target": "/c" }] })).refused().is_some());
        assert!(parameters(json!({ "context": "/work", "mounts": [{ "source": "/a", "target": "c" }] })).refused().is_some());
        assert!(parameters(json!({ "context": "/work", "build_args": { "A=B": "c" } })).refused().is_some());
        assert!(serde_json::from_value::<Build>(json!({ "context": "/work", "push_to": null, "other": 1 })).is_err());
    }

    #[test]
    fn where_an_image_is_pushed_must_be_said() {
        assert!(serde_json::from_value::<Build>(json!({ "context": "/work" })).is_err_and(|error| error.to_string().contains("push_to")));
        assert!(serde_json::from_value::<Build>(json!({ "context": "/work", "push_to": null })).expect("nothing is pushed").push_to.is_none());
        let schema = serde_json::to_value(schemars::schema_for!(Build)).expect("the schema is JSON");
        assert_eq!(schema["required"], json!(["context", "push_to"]));
        assert!(schema["properties"]["push_to"].to_string().contains("null"), "{}", schema["properties"]["push_to"]);
    }

    #[test]
    fn what_cannot_be_pushed_is_refused_before_the_build() {
        let to = |issuer: &str, why: &str| -> PushTo { serde_json::from_value(json!({ "provider": { "issuer": issuer, "subject": "s" }, "justification": why })).expect("a push") };
        let agent = |index| crate::Agent { template: "9f2c".to_string(), index };
        let developer = crate::Developer { template: "ab".to_string(), agent: agent(3) };
        assert_eq!(pusher(&to("i", "why"), Some(&developer), Some(&agent(3))), Ok(&developer));
        for (to, developer, caller, says) in [
            (to("", "why"), Some(&developer), Some(agent(3)), "identity"),
            (to("i", " "), Some(&developer), Some(agent(3)), "justification"),
            (to("i", "why"), None, Some(agent(3)), "no Developer tool"),
            (to("i", "why"), Some(&developer), Some(agent(4)), "another is calling"),
            (to("i", "why"), Some(&developer), None, "another is calling"),
        ] {
            assert!(pusher(&to, developer, caller.as_ref()).is_err_and(|why| why.contains(says)), "{says}");
        }
    }

    #[test]
    fn a_pushed_build_answers_the_digest_a_template_names() {
        let answer = answered(json!({ "digest": "sha256:b", "provider": { "issuer": "i", "subject": "s" }, "platforms": ["linux/amd64"], "pushed": true }), "sha256:a", "sha256:c", "STEP 1");
        assert_eq!((&answer["digest"], &answer["built"], &answer["id"], &answer["output"], &answer["pushed"]), (&json!("sha256:b"), &json!("sha256:a"), &json!("sha256:c"), &json!("STEP 1"), &json!(true)));
    }

    #[test]
    fn the_end_of_a_long_output() {
        let long = "x".repeat(OUTPUT_CHARACTERS + 5);
        let kept = end(&long);
        assert!(kept.starts_with("[5 characters before this are left out]\n"));
        assert!(kept.ends_with(&"x".repeat(OUTPUT_CHARACTERS)));
        assert_eq!(end("short"), "short");
    }
}

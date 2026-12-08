//! `build_image`: an image, built from a Containerfile the agent
//! wrote, and its digest.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{buildah, images};

/// How much of what a build wrote is answered: its end, where a
/// failure says why and a success says what was cached.
const OUTPUT_CHARACTERS: usize = 20_000;

/// `build_image`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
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
pub async fn build(parameters: Build) -> Result<Value, String> {
    if let Some(why) = parameters.refused() {
        return Err(why);
    }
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
    Ok(json!({ "digest": digest, "id": id, "output": end(&said.output()) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parameters(value: Value) -> Build {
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
        assert!(serde_json::from_value::<Build>(json!({ "context": "/work", "other": 1 })).is_err());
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

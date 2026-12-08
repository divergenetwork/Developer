//! `buildah`, the image builder in the sandbox's image, run as a
//! command.

use std::process::Stdio;

use crate::paths::BUILDAH_TMP;

/// What one run of `buildah` came to.
#[derive(Debug)]
pub struct Said {
    /// Whether it ended in success.
    pub success: bool,
    /// How it ended, in words: its exit status.
    pub status: String,
    /// What it wrote to its standard output.
    pub stdout: String,
    /// What it wrote to its standard error.
    pub stderr: String,
}

impl Said {
    /// Everything it wrote: its standard output, then its standard
    /// error.
    pub fn output(&self) -> String {
        match (self.stdout.trim_end(), self.stderr.trim_end()) {
            (out, "") => out.to_string(),
            ("", error) => error.to_string(),
            (out, error) => format!("{out}\n{error}"),
        }
    }
}

/// Run `buildah` with `arguments` to its end, whatever its end is.
///
/// An error is `buildah` not having been started at all. A call that
/// is dropped kills its `buildah`. It is run with the sandbox's own
/// folder as its temporary directory: see [`paths`](crate::paths).
pub async fn say<S: AsRef<str>>(arguments: &[S]) -> Result<Said, String> {
    // Its temporary directory is the sandbox's own, and is there
    // before it is named: `buildah` does not make it.
    tokio::fs::create_dir_all(BUILDAH_TMP).await.map_err(|error| format!("buildah's temporary directory {BUILDAH_TMP} could not be made: {error}"))?;
    let output = tokio::process::Command::new("buildah")
        .args(arguments.iter().map(AsRef::as_ref))
        .env("TMPDIR", BUILDAH_TMP)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|error| format!("buildah could not be started: {error}"))?;
    Ok(Said {
        success: output.status.success(),
        status: output.status.to_string(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

/// Run `buildah` with `arguments` to its end.
///
/// What it wrote to its standard output, where it succeeded. Otherwise
/// why it did not, for the calling agent to read: that it could not be
/// started, or how it ended and what it wrote to its standard error.
pub async fn run<S: AsRef<str>>(arguments: &[S]) -> Result<String, String> {
    let said = say(arguments).await?;
    if said.success {
        Ok(said.stdout.trim_end().to_string())
    } else {
        let command = arguments.iter().map(AsRef::as_ref).collect::<Vec<_>>().join(" ");
        Err(format!("`buildah {command}` failed, {}: {}", said.status, said.stderr.trim_end()))
    }
}

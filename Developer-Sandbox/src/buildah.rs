//! `buildah`, the image builder in the sandbox's image, run as a
//! command.

use std::process::Stdio;

/// Run `buildah` with `arguments` to its end.
///
/// What it wrote to its standard output, where it succeeded. Otherwise
/// why it did not, for the calling agent to read: that it could not be
/// started, or how it ended and what it wrote to its standard error.
///
/// A call that is dropped kills its `buildah`.
pub async fn run(arguments: &[&str]) -> Result<String, String> {
    let output = tokio::process::Command::new("buildah")
        .args(arguments)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|error| format!("buildah could not be started: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_string())
    } else {
        Err(format!("`buildah {}` failed, {}: {}", arguments.join(" "), output.status, String::from_utf8_lossy(&output.stderr).trim_end()))
    }
}

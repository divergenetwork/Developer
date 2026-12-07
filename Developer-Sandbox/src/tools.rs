//! The tools: `buildah`, run for the calling agent, and what it built
//! pushed to the daemon.

use std::sync::Arc;

use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{build, buildah, cache, push};

/// The parameters of a tool that takes none.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// Every tool's name, in the order they are listed.
pub const NAMES: [&str; 6] = ["buildah_version", "buildah_info", "buildah_build", "buildah_cache_size", "buildah_cache_clear", "diverge_push"];

/// Every tool, as `tools/list` states them.
pub fn all() -> Vec<Tool> {
    vec![
        tool::<Nothing>("buildah_version", "The version of `buildah` in the sandbox."),
        tool::<Nothing>("buildah_info", "What `buildah` says of itself and of where it runs: its storage, its host and its registries, as JSON."),
        tool::<build::Build>(
            "buildah_build",
            "Build an image from a Containerfile in the sandbox, with `buildah`. Layers are cached: a step whose inputs have not changed is not run again. \
             `mounts` are directories of yours mounted into every `RUN` step, for what a package manager or a compiler keeps between builds. \
             Answers `digest`, the image's digest; `id`, its id in the sandbox's storage; and `output`, the end of what the build wrote. \
             A build that fails answers how it ended and the end of what it wrote. A build is never cut short for taking long. \n             To run the image in Diverge, hand `id` to `diverge_push`, and name the image by the digest that answers.",
        ),
        tool::<Nothing>(
            "buildah_cache_size",
            "How many bytes `buildah`'s cache takes on the disk: `storage_bytes`, its images and the layers a build reuses; `cache_mounts_bytes`, what `RUN --mount=type=cache` steps keep; and `total_bytes`. \
             The directories you hand a build as `mounts` are yours, and are not counted.",
        ),
        tool::<Nothing>(
            "buildah_cache_clear",
            "Empty `buildah`'s cache: every image and every layer, the images built here included, and everything `RUN --mount=type=cache` steps kept. The next build runs every step again. \
             The directories you hand a build as `mounts` are yours, and are left as they are. Answers the cache's size afterwards and `freed_bytes`.",
        ),
        tool::<push::Push>(
            "diverge_push",
            "Push an image built here into the daemon's Store on a provider, where Diverge runs it from: an agent or a tool is then made from a template that names its digest, with no registry. \n             `id` is the id `buildah_build` answered; `provider` is the provider's identity. \n             Answers `digest`, the digest the image is held under, which is the one a template names and may differ from the build's; `pushed`, false where the Store held it already; `platforms`; and `bytes`. \n             Only what the provider lacks is sent, so a push after a small change is small.",
        ),
    ]
}

/// Call the tool `name` with `arguments`. A tool's own failure is its
/// error result, for the agent to read.
pub async fn call(name: &str, arguments: JsonObject) -> CallToolResult {
    let outcome = async {
        Ok(match name {
            "buildah_version" => {
                parameters::<Nothing>(arguments)?;
                Value::String(buildah::run(&["--version"]).await?)
            }
            "buildah_info" => {
                parameters::<Nothing>(arguments)?;
                Value::String(buildah::run(&["info"]).await?)
            }
            "buildah_build" => build::build(parameters(arguments)?).await?,
            "buildah_cache_size" => {
                parameters::<Nothing>(arguments)?;
                cache::size().await?
            }
            "buildah_cache_clear" => {
                parameters::<Nothing>(arguments)?;
                cache::clear().await?
            }
            "diverge_push" => push::push(parameters(arguments)?).await?,
            _ => return Err(format!("there is no tool named {name}")),
        })
    }
    .await;
    match outcome {
        Ok(Value::String(said)) => CallToolResult::success(vec![ContentBlock::text(said)]),
        Ok(value) => CallToolResult::structured(value),
        Err(why) => CallToolResult::error(vec![ContentBlock::text(why)]),
    }
}

/// A tool, its input schema the JSON Schema of its parameters.
fn tool<P: JsonSchema>(name: &'static str, description: &'static str) -> Tool {
    let schema = serde_json::to_value(schemars::schema_for!(P)).ok().and_then(|value| value.as_object().cloned()).unwrap_or_default();
    Tool::new(name, description, Arc::new(schema))
}

/// The call's arguments, read as the tool's parameters.
fn parameters<P: DeserializeOwned>(arguments: JsonObject) -> Result<P, String> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| format!("the parameters are not what this tool takes: {error}"))
}

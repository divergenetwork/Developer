//! The tools: a project started from a scaffold, directories kept
//! from one start to the next, an image built with `buildah`, listed,
//! and pushed to the daemon.

use std::sync::Arc;

use rmcp::model::{CallToolResult, ContentBlock, JsonObject, Tool};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{bash, build, buildah, cache, github, images, persist, providers, publish, push, restore, scaffold};

/// The parameters of a tool that takes none.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// Every tool's name, in the order they are listed.
pub const NAMES: [&str; 14] = ["bash", "deploy_scaffold", "persist_path", "list_persisted_paths", "delete_persisted_path", "build_image", "list_images", "list_providers", "push_image", "publish_image", "image_cache_size", "clear_image_cache", "buildah_version", "buildah_info"];

/// Every tool, as `tools/list` states them.
pub fn all() -> Vec<Tool> {
    vec![
        tool::<bash::Bash>(
            "bash",
            "Run a command in the sandbox with bash, and answer its output: both streams together, in the order written. It is how everything in the sandbox is done that no other tool does: reading and writing files, `git`, `gh`, any program in the image. \
             `channel` is required: a number from 0 to 65535 that names a shell of its own. Each channel keeps its own working directory and exported environment from one command to the next, and across the sandbox's restarts: a `cd` or an `export` holds for the next command on that channel, and for no other. Nothing else is kept: a shell function, an alias, an unexported variable and a process left running end with the command or with the container. A channel's first command runs in `/work`. Use one channel for one line of work, and another to run something beside it. \
             A channel runs one command at a time, and channels run beside each other. A call on a channel that is running another command waits its turn, in the order asked, for `lock_timeout_seconds`: 120 where absent, 3600 at most. One that has waited that long is refused, and its command is not run. \
             The answer is the output, and beneath it, in brackets, only what the output does not say: a non-zero exit code, a timeout, a new working directory. A command that fails is not an error of this tool. An output past 30000 characters has its middle cut, and the whole of it is left in a file the answer names. \
             `timeout_seconds` is how long the command may run before it and everything it started are killed: 120 where absent, 3600 at most. There is no terminal: a command that asks a question gets no answer, so pass what it needs as arguments. \
             `gh` and `git` are signed in already, as the GitHub accounts of the Developer tool this sandbox was made with: `gh auth status` lists them, and `gh auth switch --user <login>` changes which one `gh` and `git` act as, on every channel, which the sandbox then keeps for its later starts. Commits are made as the new account from the command after the switch, not within the same one. The files are every channel's alike, and those outside a directory kept with `persist_path` are gone at the sandbox's next start.",
        ),
        tool::<scaffold::Deploy>(
            "deploy_scaffold",
            "Start a project from a scaffold: a Diverge agent or tool that works as it is, unpacked into `path`. \
             It is a whole project: its source, which uses the Diverge SDK, its `Containerfile`, its `.diverge/DIVERGE.md`, its lockfile and a README that says what each part is and how to make it yours, its name first. Read the README first. \
             A tool has MCP tools, a frontend, an API and a database. An agent has chat, structured decisions, tool calls and two databases, and no model. \
             The files go into `path` itself, with no folder made for them: `<path>/Cargo.toml`. `path` may hold other files, and nothing is written over: where one of the project's files is already there, nothing is unpacked. \
             Answers `files`, every file of the project. `build_image` builds it with `context` the same `path`.",
        ),
        tool::<persist::Persist>(
            "persist_path",
            "Persist a directory: keep its contents in the sandbox's database, so that it is put back at every start of the sandbox. Without this, everything written in the sandbox is gone when its container stops, which it does with no warning once nothing uses it. \
             What is kept is the directory as it is NOW. Later changes are kept by calling this again with `overwrite`, which replaces what is kept of that exact path and is refused for a path that is not persisted. Without `overwrite`, a path already persisted is refused. \
             A path inside a persisted path, or with one inside it, is always refused; two beside each other are both kept. The harness's folder `/.diverge`, and anything mounted, are never persisted. \
             Everything persisted is unpacked at every start, so persist source and small caches, and not build output. Answers `path`, `files`, `bytes`, `stored_bytes`, `skipped` and `seconds`.",
        ),
        tool::<persist::List>(
            "list_persisted_paths",
            "The persisted paths, as `paths`, sorted by `path`: each with `files`; `bytes`, what its files held; `stored_bytes`, what it takes in the database; `saved`, when it was kept; and `restored`, whether it is on the disk as it was kept, with `error`, why not, where it could not be put back at this start. \
             `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `path` answered. `before` asks for the page that ends just before one.",
        ),
        tool::<persist::Delete>(
            "delete_persisted_path",
            "Delete what is kept of a persisted path, by its `path` as `list_persisted_paths` gives it. Answers `deleted`, false where it was not persisted. \
             The directory on the disk is left as it is, and is gone at the next start, as everything not persisted is. It cannot be undone: the directory is persisted again to keep it.",
        ),
        tool::<build::Build>(
            "build_image",
            "Build an image from a Containerfile in the sandbox, with `buildah`. Layers are cached: a step whose inputs have not changed is not run again. \
             `mounts` are directories of yours mounted into every `RUN` step, for what a package manager or a compiler keeps between builds. \
             Answers `digest`, the image's digest; `id`, its id in the sandbox's storage; and `output`, the end of what the build wrote. \
             A build that fails answers how it ended and the end of what it wrote. A build is never cut short for taking long. \
             To run the image in Diverge, hand `digest` to `push_image`.",
        ),
        tool::<images::List>(
            "list_images",
            "A page of the images in the sandbox, the newest first, as `images`: each with its `digest`, which `push_image` takes, its `id`, and when it was made. \
             One built here also has the `context` and the `containerfile` it was built from, and `built`, when. \
             Any other was pulled by a build's `FROM`, and has its `names`. The layers a build keeps for its cache are not listed. \
             `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `id` answered. `before` asks for the page that ends just before an `id`.",
        ),
        tool::<providers::List>(
            "list_providers",
            "The providers an image can be pushed to, in alphabetical order by subject: each with `provider`, its identity as `push_image` takes it; \
             its `description` and its `tags`, where it has them; and `store_free_bytes`, the room left in its Store. \
             A provider a push would not work on is not listed: one the daemon is not connected to, one that is disabled, one that keeps no Store. \
             `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `provider` answered. \
             `before` asks for the page that ends just before a provider.",
        ),
        tool::<push::Push>(
            "push_image",
            "Push an image built here into the daemon's Store on a provider, where Diverge runs it from: \
             an agent or a tool is then made from a template that names its digest, with no registry. \
             `digest` is the one `build_image` answered or `list_images` lists; `provider` is a provider's identity, as `list_providers` answers it. \
             Answers `digest`, the digest the image is held under, which is the one a template names; \
             `pushed`, false where the Store held it already; `platforms`; and `bytes`. \
             Only what the provider lacks is sent, so a push after a small change is small.",
        ),
        tool::<publish::Publish>(
            "publish_image",
            "Publish an image this sandbox pushed to registry.diverge.network, where anyone can pull it: `digest` is the image's digest as `push_image` answered it. Only an image this sandbox pushed is published, and from the provider it was pushed to. \
             `account` is the account it is published as, by its username or as `<issuer>.<id>`: one the Developer tool this sandbox was made with has a credential for. It goes into that account's own namespace, which is its username, into `repository`, which is there already: the Developer tool's `create_registry_repository` makes one. `tags` are the tags it is given, as `1.0.0` and `latest` are; with none, it is reached by its digest alone. \
             `provider` chooses among the providers it was pushed to, where there is more than one: absent, the last. Answers `image`, the name it is pulled by, and `published`, what the registry now has of it. A repository that is not there, or is another account's, is refused.",
        ),
        tool::<Nothing>(
            "image_cache_size",
            "How many bytes `buildah`'s cache takes on the disk: `storage_bytes`, its images and the layers a build reuses; \
             `cache_mounts_bytes`, what `RUN --mount=type=cache` steps keep; and `total_bytes`. \
             The directories you hand a build as `mounts` are yours, and are not counted.",
        ),
        tool::<Nothing>(
            "clear_image_cache",
            "Empty `buildah`'s cache: every image and every layer, the images built here included, and everything `RUN --mount=type=cache` steps kept. \
             The next build runs every step again, and `list_images` lists nothing. \
             The directories you hand a build as `mounts` are yours, and are left as they are. Answers the cache's size afterwards and `freed_bytes`.",
        ),
        tool::<Nothing>("buildah_version", "The version of `buildah` in the sandbox."),
        tool::<Nothing>("buildah_info", "What `buildah` says of itself and of where it runs: its host and its storage, as JSON."),
    ]
}

/// Call the tool `name` with `arguments`. A tool's own failure is its
/// error result, for the agent to read.
///
/// Before any tool runs, what was persisted has been put back: see
/// [`restore`]. The two tools that list and delete persisted paths run
/// even where one of them could not be, since they are how that is
/// seen and ended.
pub async fn call(name: &str, arguments: JsonObject) -> CallToolResult {
    let strict = !matches!(name, "list_persisted_paths" | "delete_persisted_path");
    if let Err(why) = restore::ready(strict).await {
        return CallToolResult::error(vec![ContentBlock::text(why)]);
    }
    // And `gh` and `git` have been signed in, or could not be, which
    // is no tool's failure: a command then finds `gh` signed out.
    github::ready().await;
    let outcome = async {
        Ok(match name {
            "bash" => bash::bash(parameters(arguments)?).await?,
            "deploy_scaffold" => scaffold::deploy(parameters(arguments)?).await?,
            "persist_path" => persist::persist(parameters(arguments)?).await?,
            "list_persisted_paths" => persist::list(parameters(arguments)?).await?,
            "delete_persisted_path" => persist::delete(parameters(arguments)?).await?,
            "build_image" => build::build(parameters(arguments)?).await?,
            "list_images" => images::list(parameters(arguments)?).await?,
            "list_providers" => providers::list(parameters(arguments)?).await?,
            "push_image" => push::push(parameters(arguments)?).await?,
            "publish_image" => publish::publish(parameters(arguments)?).await?,
            "image_cache_size" => {
                parameters::<Nothing>(arguments)?;
                cache::size().await?
            }
            "clear_image_cache" => {
                parameters::<Nothing>(arguments)?;
                cache::clear().await?
            }
            "buildah_version" => {
                parameters::<Nothing>(arguments)?;
                Value::String(buildah::run(&["--version"]).await?)
            }
            "buildah_info" => {
                parameters::<Nothing>(arguments)?;
                Value::String(buildah::run(&["info"]).await?)
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_is_a_tool_and_no_description_breaks_a_line() {
        let tools = all();
        assert_eq!(tools.iter().map(|tool| tool.name.as_ref()).collect::<Vec<_>>(), NAMES);
        for tool in &tools {
            let description = tool.description.as_deref().unwrap_or_default();
            assert!(!description.is_empty() && !description.contains('\n') && !description.contains("  "), "{}: {description:?}", tool.name);
        }
    }
}

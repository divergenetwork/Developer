//! The MCP server at `/mcp`: the tools an agent calls.
//!
//! To add a tool: a parameters type, an entry in [`NAMES`] and in
//! [`all`], and an arm in [`call`].

use std::sync::Arc;

use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation, JsonObject, ListToolsResult, MetaObject, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool};
use rmcp::service::RequestContext;
use rmcp::{ErrorData, RoleServer, ServerHandler};
use schemars::JsonSchema;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::page::{self, Asked};
use crate::state::Shared;
use crate::{NAME, caller, databases, delete, dependencies, deploy, exec, http, image, images, instances, logs, merge, message, providers, push, register, registry, requests, sign_in, templates, usage};

/// `list_github_accounts`' parameters.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Accounts {
    /// List only the accounts after this one, by `login`. The last
    /// `login` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the accounts before this one, by `login`. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// `remove_github_account`'s parameters.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Remove {
    /// The account's login at GitHub, as `list_github_accounts` gives
    /// it.
    pub login: String,
}

/// Every tool's name, in the order they are listed.
pub const NAMES: [&str; 57] = ["deploy_sandbox", "list_sandboxes", "delete_sandbox", "list_providers", "push_image", "list_images", "merge_images", "delete_image", "list_registry_accounts", "list_registry_repositories", "create_registry_repository", "set_registry_repository_visibility", "add_registry_publisher", "list_github_accounts", "add_github_account", "remove_github_account", "create_agent_template", "get_agent_template", "list_agent_templates", "delete_agent_template", "create_standalone_tool_template", "get_standalone_tool_template", "list_standalone_tool_templates", "delete_standalone_tool_template", "create_agent_instance", "get_agent_instance", "list_agent_instances", "delete_agent_instance", "get_agent_instance_self", "create_standalone_tool_instance", "get_standalone_tool_instance", "list_standalone_tool_instances", "delete_standalone_tool_instance", "attach_standalone_tool_instance", "detach_standalone_tool_instance", "get_tool_instance_developer", "get_dependency_tool", "list_dependency_tools", "exec", "api_request", "frontend_request", "logs", "get_image_info", "get_image_readme", "get_image_schema", "message_agent_chat", "message_agent_structured_decision", "list_databases", "query_database", "delete_database", "list_requests", "answer_request", "start_usage_tracker", "stop_usage_tracker", "get_usage_tracker", "list_usage_trackers", "list_usage_samples"];

/// Every tool, as `tools/list` states them.
pub fn all() -> Vec<Tool> {
    vec![
        tool::<deploy::Deploy>(
            "deploy_sandbox",
            "Deploy a sandbox for the agent that calls this, and attach it to that agent: a container to develop a Diverge tool or agent in, with bash, git, gh and buildah, whose tools the agent has at once. It is signed in to GitHub as the accounts this tool keeps. \
             `name` is the agent's own name for it, 1 to 64 letters, digits, `-`, `_` and `.`, which names it to `delete_sandbox`. A sandbox has 128 MiB of memory and 1 GiB of disk unless more is asked for: `extra_memory` and `extra_disk` are bytes beyond those, 0 where absent. That baseline runs a shell and git, and little more: compiling, or building an image, needs gigabytes of each, so ask for what the work needs. Neither can be changed afterwards: a sandbox that is too small is deleted and deployed again. \
             Answers `name`; `template` and `index`, which name the sandbox on the daemon; and `memory` and `disk`, what it has in all, in bytes. A sandbox has no volume: what is written in it is kept only where its own `persist_path` keeps it.",
        ),
        tool::<deploy::List>(
            "list_sandboxes",
            "The sandboxes the calling agent deployed, and no other agent's, as `sandboxes`, sorted by `name`: each with `name`; `template` and `index`, which name it on the daemon; `memory` and `disk`, in bytes; `created`; and `status`, `attached` or `deleting`. One that is `deleting` has been detached and is not deleted yet, with `waiting_on`, why not: it is listed until it is gone. \
             `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `name` answered. `before` asks for the page that ends just before one.",
        ),
        tool::<deploy::Delete>(
            "delete_sandbox",
            "Delete a sandbox the calling agent deployed, by its `name` as `list_sandboxes` gives it: it is detached from the agent at once, and deleted from the daemon, with everything in it and everything it persisted. It cannot be undone. \
             Answers `detached` and `deleted`. Where it could not be deleted yet, which is so while somebody else has it attached to another agent, `deleted` is false and `retrying` says why: it is tried again every minute until it goes, and is listed as `deleting` until then. That is no error, and needs nothing more done.",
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
            "Push an image into the daemon's Store on a provider, where Diverge runs it from, and keep it as the calling agent's: an agent or a tool is then made from a template that names its digest, with no registry. `provider` is the provider's identity, as `list_providers` gives it. \
             `source` is where the image is pushed from: `{\"sandbox\": <name>, \"digest\": <digest>}` is an image built in a sandbox the calling agent deployed, by the sandbox's name and the digest its `build_image` answered. The sandbox writes the image out, and this tool passes on what the provider asks for: only what the provider lacks moves, so a push after a small change is small. \
             Or `{\"provider\": <a provider's identity>, \"digest\": <digest>}` is an image the calling agent already owns on another provider, as `list_images` lists it: the daemon copies it from provider to provider itself, and picks where it reads the bytes from among every place that holds that digest. \
             Answers `digest`, the digest the image is held under, which is the one a template names and may differ from the one named where writing the image out changed it; `provider`; `platforms`; `pushed`, false where the provider held it already; and `bytes`, where anything moved. \
             The image is the calling agent's on that provider from then: `list_images` lists it.",
        ),
        tool::<images::List>(
            "list_images",
            "The images the calling agent owns, and no other agent's, as `images`, the newest first: an agent owns an image on a provider where it pushed it there with `push_image`, or made it there with `merge_images`. \
             Each has `seq`, its number here; `provider`, the provider it is on; `digest`; `platforms`, the ones the provider holds; `bytes`; `pushed`, when; and `origin`, where it came from. \
             Every image is asked of its provider as it is listed, and `state` says what was found: `accessible` for one that is there, which also has `manifest_platforms`, every platform its manifest names; \
             `pending` for one pushed a moment ago that its provider does not list yet; and `inaccessible`, with `why`, for one whose provider cannot be asked now, because it is down, disabled or gone from the daemon. An inaccessible image is still the agent's, and is listed with what was last known of it. \
             One that is gone from a provider that is there to be asked is the agent's no longer: it is forgotten then, and not listed. \
             `provider` and `digest` list only the images on that provider, or of that digest. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `seq` answered. `before` asks for the page that ends just before a `seq`.",
        ),
        tool::<merge::Merge>(
            "merge_images",
            "Make one image of the platforms of several, on a provider, from images the calling agent owns: an image for `linux/amd64` and one for `linux/arm64` become one image of both. `provider` is where it is made; `images` is one entry or more, each a `digest` as `list_images` gives it, on that provider or any other. \
             An entry's `platforms` takes only those platforms of its image, and absent takes every one it has: so one entry that takes some of an image's platforms splits them off, as an image of those alone. Two entries may not take one platform. \
             The daemon merges on the provider, and no byte passes through this tool. An image the provider lacks is brought onto it first, and is the calling agent's there from then: `brought` lists those. \
             Answers `digest`, the image made, which is the same for the same entries on every provider; `provider`; `platforms`; `created`, false where the provider had that image already; and `bytes`, where anything moved. One entry that takes every platform of its image makes nothing new, and `digest` is that image's own. \
             The images merged stay as they are. The image made is the calling agent's on that provider: `list_images` lists it.",
        ),
        tool::<delete::Delete>(
            "delete_image",
            "Delete an image the calling agent owns from a provider: `provider` and `digest`, as `list_images` gives them. An agent deletes only its own. \
             A provider's Store is one for every agent, so the image leaves the provider only where the calling agent is its last owner and this tool brought it there: `removed_from_provider` says whether it did. Where other agents own it there too, or it was on the provider before this tool pushed it, it stays there and only the calling agent's ownership ends: `left_because` says which. \
             A provider that says a container is running from the image, or that cannot be asked now, is this tool's error: nothing is deleted, and the image is still the agent's. A template that names the image does not keep it: one that runs nothing is not in use. \
             `platforms` drops only those platforms from the image, as `linux/arm64`, in place: it keeps its digest and holds fewer platforms. That is done only where the whole image could be removed from the provider, and answers `dropped` and the `platforms` left. Every platform it holds, named, is the whole image. \
             It cannot be undone: the image is pushed again to have it back. Answers `deleted`, true where the image is the agent's no longer.",
        ),
        tool::<registry::Accounts>(
            "list_registry_accounts",
            "The accounts `create_registry_repository` and `add_registry_publisher` may act as, as `accounts`, sorted by `account`: each with `account`, written `<issuer>.<id>`, which names it to those tools; `issuer` and `id`; `username`, the namespace it owns at registry.diverge.network, which names it too, or null where it has set none and so owns no namespace yet; and `added`. No token is ever answered. \
             They are the accounts the identity tool of this tool's namespace keeps, asked of it at each call: one is signed in there, and given its username there. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `account` answered. `before` asks for the page that ends just before one.",
        ),
        tool::<registry::Repositories>(
            "list_registry_repositories",
            "The repositories an account has at registry.diverge.network, in its own namespace, a page of ten at a time. `account` is whose, by its username or as `<issuer>.<id>`: one `list_registry_accounts` lists. They are read as that account, so its private repositories are among them. \
             Answers `namespace`; `repositories`, each with its `name`, `is_private`, `type`, `star_count`, `pull_count`, `latest_diverge_version`, `date_registered` and `last_updated`; `count`, how many there are in all; `page`; and `more_before` and `more_after`. `sort_by` is required, and is what they are ordered by, the highest first: `created`, `updated`, `stars` or `pulls`. `page` is which page, from 1.",
        ),
        tool::<registry::CreateRepository>(
            "create_registry_repository",
            "Make a repository at registry.diverge.network, which an image is released into: `registry.diverge.network/<username>/<name>`. `account` is the account that makes and owns it, by its username or as `<issuer>.<id>`: one the identity tool of this tool's namespace keeps. The repository is made in that account's own namespace, which is its username. `name` is the repository's name there. \
             `private` is whether only the account may read it: false where absent, so anyone may pull the image. Answers `namespace`, `repository`, `private`, and `image`, the name the image is published and pulled by. A repository of that name that is there already is the registry's refusal.",
        ),
        tool::<registry::Visibility>(
            "set_registry_repository_visibility",
            "Make a repository at registry.diverge.network private, or public: `private` true is for the account alone to read, and false for anyone to pull. `account` is the account that owns it, by its username or as `<issuer>.<id>`, and `repository` its name in that account's namespace. Nothing else of the repository changes, and it may be changed back. \
             Answers the repository, as the registry states it now, with its `is_private`.",
        ),
        tool::<registry::AddPublisher>(
            "add_registry_publisher",
            "Name a GitHub repository as a trusted publisher of a repository at registry.diverge.network: a workflow of that GitHub repository may then publish to it, as GitHub Actions signs its run, with no secret kept anywhere. `account` is the account that owns the registry repository, by its username or as `<issuer>.<id>`, and `repository` its name there. \
             `owner_id` and `repository_id` are GitHub's own ids of the GitHub repository's owner and of the repository, numbers that never change: `gh api repos/<owner>/<repo> --jq '.owner.id, .id'` answers both. `environment` is a GitHub Actions environment, where only a job of that environment is to be let in: absent, a job of any is. Answers the publisher, with its `id`.",
        ),
        tool::<Accounts>(
            "list_github_accounts",
            "The GitHub accounts this tool keeps for its namespace, as `accounts`, sorted by `login`: each with `login`, which names it; `id`, its id at GitHub, which never changes; `scopes`, what its token may do; and `added`, when it was signed in here. No token is ever answered. \
             `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `login` answered. `before` asks for the page that ends just before one. \
             They are the accounts of this tool's namespace: every Developer tool made with the same namespace keeps the same ones, and one made with another keeps none of them.",
        ),
        tool::<sign_in::Add>(
            "add_github_account",
            "Add a GitHub account, which a person signs in. The tool asks GitHub for a code and puts a request to `recipients`, or to everyone where none is named, that gives the page to open and the code to enter there. It then waits until somebody has signed in, and withdraws the request. \
             `recipients` may name accounts, agents, standalone tools and dependency tools, by name or by tag, more than one of each. `timeout_seconds` is how long to wait: absent, and at most, for as long as the code is good, about fifteen minutes. \
             The account added is the one of whoever signs in. Its token may reach its repositories, organizations, gists and workflows, as the GitHub CLI's does. Answers `login`, `id` and `scopes`. An account signed in again replaces what was kept of it. \
             A sign-in that is denied, that nobody makes in time, or whose request would go to nobody, is this tool's error, and nothing is kept.",
        ),
        tool::<Remove>(
            "remove_github_account",
            "Forget a GitHub account this tool keeps, by its `login` as `list_github_accounts` gives it. Answers `removed`, false where no such account was kept. \
             Its token is deleted here and revoked nowhere: at GitHub it is good until its owner revokes it there, under the applications they have authorized. It cannot be undone: the account is signed in again to have it back.",
        ),
        tool::<templates::CreateAgent>(
            "create_agent_template",
            "Make an agent template for the calling agent: what an agent is made from. `image` is the image an agent of it runs, by its `digest` as `push_image` answered it, and optionally `references`, the registries that hold it. \
             `arguments` is what an agent of it is made with, as the image's schema says, which `get_image_schema` answers: `{}` where absent. `extra_memory` and `extra_disk` are bytes beyond the image's own, 0 where absent. `provider`, with the volumes of it to mount, and the two kinds of FUSE mount, are as the daemon's own templates take them. \
             A template is named by what it says: its id is a hash of it. Making one that is there already makes nothing new and answers the same id. Answers `template`, the id, and `created`, false where it was there already. Either way it is the calling agent's from then, and `create_agent_instance` makes an agent from it.",
        ),
        tool::<templates::One>(
            "get_agent_template",
            "One agent template the calling agent made, by `template`, its id: what it says, its `image`, `extra_memory`, `extra_disk` and `arguments`, with `created`, its `tags`, and `tools`, the tools attached to it. An agent reads only its own.",
        ),
        tool::<templates::List>(
            "list_agent_templates",
            "The agent templates the calling agent made, and no other agent's, as `templates`, by id: each with `template`, its id, and what it says, without its arguments, which `get_agent_template` answers. One the daemon no longer has is forgotten, and not listed. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `template` answered. `before` asks for the page that ends just before one.",
        ),
        tool::<templates::One>(
            "delete_agent_template",
            "Delete an agent template the calling agent made, by `template`, its id. It is deleted from the daemon only where the calling agent is its last owner and this tool created it: `removed_from_daemon` says whether it was. Where other agents own it too, or it was on the daemon before this tool made it, it stays there and only the calling agent's ownership ends: `left_because` says which. One that agents were made from is not deleted while they are there: that is this tool's error, and the agents are deleted first. Answers `deleted`, true.",
        ),
        tool::<templates::CreateTool>(
            "create_standalone_tool_template",
            "Make a standalone tool template for the calling agent: what a standalone tool is made from. `image` is the image a tool of it runs, by its `digest` as `push_image` answered it, and optionally `references`, the registries that hold it. \
             `arguments` is what a tool of it is made with, as the image's schema says, which `get_image_schema` answers: `{}` where absent. `extra_memory` and `extra_disk` are bytes beyond the image's own, 0 where absent. `expose` is what a tool of it opens to the internet, its frontend, its API or both, on a provider that offers that: nothing where absent. `provider` and the two kinds of FUSE mount are as the daemon's own templates take them. \
             A template is named by what it says: its id is a hash of it. Making one that is there already makes nothing new and answers the same id. Answers `template`, the id, and `created`, false where it was there already. Either way it is the calling agent's from then, and `create_standalone_tool_instance` makes a tool from it.",
        ),
        tool::<templates::One>(
            "get_standalone_tool_template",
            "One standalone tool template the calling agent made, by `template`, its id: what it says, its `image`, `extra_memory`, `extra_disk`, `arguments` and `expose`, with `created` and its `tags`. An agent reads only its own.",
        ),
        tool::<templates::List>(
            "list_standalone_tool_templates",
            "The standalone tool templates the calling agent made, and no other agent's, as `templates`, by id: each with `template`, its id, and what it says, without its arguments, which `get_standalone_tool_template` answers. One the daemon no longer has is forgotten, and not listed. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `template` answered. `before` asks for the page that ends just before one.",
        ),
        tool::<templates::One>(
            "delete_standalone_tool_template",
            "Delete a standalone tool template the calling agent made, by `template`, its id. It is deleted from the daemon only where the calling agent is its last owner and this tool created it: `removed_from_daemon` says whether it was. Where other agents own it too, or it was on the daemon before this tool made it, it stays there and only the calling agent's ownership ends: `left_because` says which. One that tools were made from is not deleted while they are there: that is this tool's error, and the tools are deleted first. Answers `deleted`, true.",
        ),
        tool::<instances::Create>(
            "create_agent_instance",
            "Make an agent from an agent template the calling agent made, named by `template`, its id. `name` is the name it has on the daemon, which no other agent has: 1 to 64 of letters, digits, `-`, `_` and `.`; one is made up where absent. `provider` is the provider it runs on, by its identity, where its template names none: `list_providers` answers them. Answers `template`, `index`, its number among the agents of that template, and `name`. The agent is the calling agent's from then: an agent whose image is eager starts at once, and a lazy one at its first message.",
        ),
        tool::<instances::At>(
            "get_agent_instance",
            "One agent the calling agent made, by `template` and `index`, as the daemon has it: whether it is deployed and active, its error if it has one, its tools, its dependency tools, its tags and its usage. An agent reads only the ones it made.",
        ),
        tool::<instances::List>(
            "list_agent_instances",
            "The agents the calling agent made, and no other agent's, as `agents`, by template and by number in each, each as `get_agent_instance` answers one. `template` lists only the ones of one template. One the daemon no longer has is forgotten, and not listed. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the `template` and `index` of the last answered. `before` asks for the page that ends just before one.",
        ),
        tool::<instances::At>(
            "delete_agent_instance",
            "Delete an agent the calling agent made, by `template` and `index`, with its container and what is its alone. One that is in a run is not deleted: that is this tool's error, and nothing is done. Answers `deleted`, true.",
        ),
        tool::<instances::Nothing>(
            "get_agent_instance_self",
            "The calling agent itself, as `get_agent_instance` answers one: its `template` and `index`, its name, its tools and its dependency tools. It takes no parameters.",
        ),
        tool::<instances::Create>(
            "create_standalone_tool_instance",
            "Make a standalone tool from a standalone tool template the calling agent made, named by `template`, its id. `name` is the name it has on the daemon, which no other tool has: 1 to 64 of letters, digits, `-`, `_` and `.`; one is made up where absent. `provider` is the provider it runs on, by its identity, where its template names none. Answers `template`, `index`, its number among the tools of that template, and `name`. The tool is the calling agent's from then, and is attached to no agent: `attach_standalone_tool_instance` attaches it.",
        ),
        tool::<instances::At>(
            "get_standalone_tool_instance",
            "One standalone tool the calling agent made, by `template` and `index`, as the daemon has it: whether it is deployed and active, its error if it has one, the agents it is attached to, its tags and its usage. An agent reads only the ones it made.",
        ),
        tool::<instances::List>(
            "list_standalone_tool_instances",
            "The standalone tools the calling agent made, and no other agent's, as `tools`, by template and by number in each, each as `get_standalone_tool_instance` answers one. Sandboxes are not among them: `list_sandboxes` answers those. `template` lists only the ones of one template. One the daemon no longer has is forgotten, and not listed. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the `template` and `index` of the last answered. `before` asks for the page that ends just before one.",
        ),
        tool::<instances::At>(
            "delete_standalone_tool_instance",
            "Delete a standalone tool the calling agent made, by `template` and `index`, with its container and what is its alone. It is detached first from every agent it is attached to. Answers `deleted`, true.",
        ),
        tool::<instances::Attach>(
            "attach_standalone_tool_instance",
            "Attach a standalone tool the calling agent made, `tool`, by its `template` and `index`, to an agent: `agent`, one the calling agent made, by its `template` and `index`, or the calling agent itself where `agent` is absent. It is attached to no other agent. The agent has the tool's MCP tools from its next run. Answers `attached`, true, and the `agent`.",
        ),
        tool::<instances::Attach>(
            "detach_standalone_tool_instance",
            "Detach a standalone tool the calling agent made, `tool`, by its `template` and `index`, from an agent: `agent`, one the calling agent made, or the calling agent itself where `agent` is absent. One that was not attached is detached. Answers `detached`, true, and the `agent`.",
        ),
        tool::<instances::Nothing>(
            "get_tool_instance_developer",
            "This Developer tool, the one the calling agent is using, as the daemon has it, whichever way the agent has it: `kind` is `standalone_tool`, one attached to the agent, or `dependency_tool`, one the agent's image declares. It takes no parameters.",
        ),
        tool::<dependencies::One>(
            "get_dependency_tool",
            "One dependency tool, as the daemon has it: a tool that an agent's image declares, which the daemon makes and runs for it. It is named by `template`, its template's id, and `owner`, the agent whose own it is, by its `template` and `index`; `owner` is absent for one that agents share. It is the calling agent's to read where an agent the calling agent made declares it, whenever that tool was first started. Answers its image, its `arguments`, its `mode` and `scope`, `agents`, the agents that declare it, whether it is deployed and active, and its `run` where its container runs. An agent that has never started has declared nothing yet.",
        ),
        tool::<dependencies::List>(
            "list_dependency_tools",
            "The dependency tools that the agents the calling agent made declare, as `dependency_tools`, each as `get_dependency_tool` answers one, without its arguments. With no `agent`, each is listed once: one that several agents share is not repeated. `agent`, an agent the calling agent made, by its `template` and `index`, lists only what that agent declares, the shared ones among them. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the `template` and `owner` of the last answered. `before` asks for the page that ends just before one.",
        ),
        tool::<exec::Exec>(
            "exec",
            "Run one command in the container of something the calling agent owns, and answer its result. `in` names where: `{\"type\": \"agent\", \"template\", \"index\"}`, an agent the calling agent made; `{\"type\": \"standalone_tool\", \"template\", \"index\"}`, a standalone tool it made; or `{\"type\": \"dependency_tool\", \"template\", \"owner\"}`, a dependency tool that an agent it made declares, `owner` being that agent, by its `template` and `index`, and absent for one that agents share. \
             `argv` is the command and its arguments, run as they are with no shell between: a shell is asked for by name, as `[\"sh\", \"-c\", \"...\"]`. `cwd` is the directory it runs in, an absolute path, the container's own working directory where absent. `env` sets variables for it. `timeout_seconds` is how long it may take: at the limit it is cancelled and what it wrote is answered with `timed_out`; absent, the call waits for the command. \
             Answers `exit_code`, or `signal` where a signal ended it, with `stdout` and `stderr` as text, each up to 1 MiB: `stdout_truncated` or `stderr_truncated` says one was cut. A command that fails is no error of this tool; one that never ran is. A command that ends the container's own program restarts the container.",
        ),
        tool::<http::Ask>(
            "api_request",
            "Send one HTTP request to the API of a tool the calling agent owns, and answer what it answered. `tool` is `{\"type\": \"standalone_tool\", \"template\", \"index\"}`, a standalone tool the calling agent made, or `{\"type\": \"dependency_tool\", \"template\", \"owner\"}`, a dependency tool that an agent it made declares, `owner` being that agent and absent for one that agents share. \
             The request is written as curl would: `method`, `GET` where absent; `path`, with its query, which is `/api` or beneath it; `headers`, an object of names and values, or a list of `[name, value]` pairs; and a body, as `body`, text, or as `body_base64`. `content-length` is set to the body's own length. The tool's program sees the request as coming from this Developer tool. \
             Answers `status`, `headers`, as a list of `[name, value]` pairs, and the body: `body` where it is text, `body_base64` where it is not, up to 1 MiB, with `body_truncated` where it was cut. A status is an answer, whatever it is: the tool's `404` is no error of this tool. It is plain HTTP: a WebSocket and gRPC are not carried.",
        ),
        tool::<http::Ask>(
            "frontend_request",
            "Send one HTTP request to the frontend of a tool the calling agent owns, the website it serves to people, and answer what it answered. It is `api_request` in every member and in its answer, but for the door: `path` is `/frontend` or beneath it. It reads a page or an asset as the tool serves it; it runs no script and draws nothing.",
        ),
        tool::<logs::Logs>(
            "logs",
            "Read the log of something the calling agent owns: what an agent was told and said and did, and when a container was deployed, became active and stopped. `of` is required: `{\"type\": \"agent\", \"template\", \"index\"}`, an agent the calling agent made; `{\"type\": \"standalone_tool\", \"template\", \"index\"}`, a standalone tool it made; or `{\"type\": \"dependency_tool\", \"template\", \"owner\"}`, a dependency tool that an agent it made declares, `owner` being that agent and absent for one that agents share. \
             The rest is the daemon's own `logs` request, member for member. `logs_index_from` and `logs_index_to` bound it by an item's `logs_index`, inclusive, and `created_from` and `created_to` by its time, as RFC 3339. `include` reads only items of the listed kinds, by their `type`, and `exclude` every kind but those listed; not both. `last` begins at the last that many items the filter lets through, and `count` is how many to answer at most. \
             Answers `items`, oldest first, each as the daemon has it, with its `logs_index`, its `created` and its `type`. Nothing is cut here: `last` and `count` are what bound an answer. It does not watch: what is in the log now is answered. To follow a log, ask again with `logs_index_from` one past the last `logs_index` answered.",
        ),
        tool::<image::One>(
            "get_image_info",
            "What an image's `/.diverge/DIVERGE.md` states of it, but for its schema and its text: its `type`, `agent` or `tool`; its `name` and `description`; the `memory` and `disk` it asks for, in bytes; its `mode`, `lazy` or `eager`; for an agent, whether it takes `chat` and `structured_decisions`; for a tool, its `scope` and whether it has a `frontend` and an `api`; and `platforms`, the platforms it was found for. `digest` names the image, as `push_image` answered it; `references` names registries that hold it, where no provider does. It is for any image, and not only one the calling agent owns. `get_image_schema` answers its schema, and `get_image_readme` its text.",
        ),
        tool::<image::One>(
            "get_image_readme",
            "The text of an image's `/.diverge/DIVERGE.md`, what its author wrote for whoever uses it, as `readme`. `digest` names the image; `references` names registries that hold it, where no provider does. It is for any image.",
        ),
        tool::<image::One>(
            "get_image_schema",
            "The schema of the arguments an image takes, a JSON Schema, as `schema`: what the `arguments` of a template of that image are held to. `digest` names the image; `references` names registries that hold it, where no provider does. It is for any image.",
        ),
        tool::<message::Chat>(
            "message_agent_chat",
            "Send a chat message to an agent the calling agent made: `agent`, by its `template` and `index`. The message is `text`, where it is only text, or `content`, content blocks as MCP writes them; not both. It sends, and that is all: the answer is `delivered`, true, once the agent has the message, and a lazy agent is started for it. What the agent then says and does is in its log, which `logs` reads. An agent whose image takes no chat, or not the kinds of content sent, refuses it: that is this tool's error, and says which.",
        ),
        tool::<message::Decision>(
            "message_agent_structured_decision",
            "Send a structured decision to an agent the calling agent made: `agent`, by its `template` and `index`. What the questions are asked about is `text`, or `content`, content blocks; not both. `questions` are the questions, in order, each with an `id` no other has and `instructions`, content blocks: `{\"type\": \"noul\"}`, answered with a single number; `{\"type\": \"choice\", \"options\"}`, with a probability for each option; `{\"type\": \"score\", \"levels\"}`, with a probability for each level. It sends, and that is all: the answer is `delivered`, true. The agent's answers are in its log, as an item of the type `structured_decisions_response`, which `logs` reads. An agent whose image takes no structured decisions refuses it: that is this tool's error.",
        ),
        tool::<databases::List>(
            "list_databases",
            "The Postgres databases of what the calling agent owns, as `databases`. Every container reaches three: `instance`, its own; `template`, the one every container of its template shares; and `image`, the one every container of its image shares. A database is the calling agent's where it is the database of an agent or a standalone tool it made, or of a dependency tool that an agent it made declares, however long that tool has been there. \
             Each is named by `of`, what it is a database of, and `scope`, and says whether it is `made`: a database is made when its program first opens it, and one never opened is neither queried nor deleted. One that is made says when it was `created`, how many `connections` are open in it, and whether it is `deletable`. One that several things share is listed once. A shared dependency tool has no `instance` database. \
             `of` lists only the databases of one thing: `{\"type\": \"agent\", \"template\", \"index\"}`, `{\"type\": \"standalone_tool\", \"template\", \"index\"}`, or `{\"type\": \"dependency_tool\", \"template\", \"owner\"}`. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the `of` and `scope` of the last answered. `before` asks for the page that ends just before one.",
        ),
        tool::<databases::Query>(
            "query_database",
            "Run SQL in a database of something the calling agent owns, as that database's owner: anything may be read, changed, made and dropped in it. `database` names it by `of` and `scope`, as `list_databases` lists it. `sql` is the SQL, with its values written in it: there are no parameters. Several statements, separated by `;`, run as one transaction unless a statement says otherwise. \
             Answers `results`, one for each statement: `columns` and `rows` where it answers rows, every value as text as Postgres writes it and a null as null, and `count`, how many rows it answered or changed. At most `max_rows` rows are answered over every statement, 500 where absent, and at most 1 MiB of values: `truncated` says rows were dropped, though every statement ran to its end. \
             `target` carries a result into another database, which is how data is moved from one version's database to the next: `target.database` is another database the calling agent owns, and `target.table` the name of a new table to make there. `sql` is then exactly one statement that answers rows. The table is made from the query's own column names and types, the rows are put into it, and none is answered: the answer is `table`, its `columns`, and `rows`, how many were put. A table of that name already there is an error, and nothing is done. A column of a type that is the source database's own, an enum say, is cast in the query, as `kind::text`. The table is an ordinary one: a later query moves its rows where they belong, and drops it.",
        ),
        tool::<databases::Delete>(
            "delete_database",
            "Delete a database of something the calling agent owns, with everything in it: `database` names it by `of` and `scope`, as `list_databases` lists it. Only what the daemon lets be deleted is: a dependency tool's `template` database, once no agent declares that tool, and an `image` database, once no template uses that image; `list_databases` says which are `deletable`. Every other goes with what it is of, when that is deleted: that is this tool's error, and says which. One with a connection open in it is not deleted either. Answers `deleted`, true.",
        ),
        tool::<requests::List>(
            "list_requests",
            "The pending requests that what the calling agent owns has made of this Developer tool, as `requests`, by id. A request is a question a program puts to accounts and to tools with the daemon's `requests`, and waits on for one answer. Each has its `id`; `from`, who made it, as `{\"type\": \"agent\", ...}`, `{\"type\": \"standalone_tool\", ...}` or `{\"type\": \"dependency_tool\", ...}`; and `request`, what it asks, as content blocks. \
             Only a request whose maker the calling agent owns is listed: an agent or a standalone tool it made, or a dependency tool that an agent it made declares. And only one made of this tool is heard at all: the daemon tells a request to whom it was made of, so the maker names this Developer tool among whom it asks, and `get_tool_instance_developer` says what names it. A request made of a person alone is seen in its maker's log, and is not listed here. \
             The daemon keeps no list to read, so each call listens for a moment, up to 5 seconds, and answers what was pending then. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `id` answered. `before` asks for the page that ends just before one.",
        ),
        tool::<requests::Respond>(
            "answer_request",
            "Answer one pending request that something the calling agent owns made of this Developer tool: `id`, as `list_requests` lists it. The answer is `text`, where it is only text, or `content`, content blocks; not both. The maker's program receives it as the request's one answer. A request has one answer: one that was answered or withdrawn first is not answered again, and that is this tool's error. A request whose maker the calling agent does not own is answered as though it were not there. Answers `answered`, true, and `from`, who made it.",
        ),
        tool::<usage::Start>(
            "start_usage_tracker",
            "Start tracking the memory and the disk that something the calling agent owns is using. `of` names it: `{\"type\": \"agent\", \"template\", \"index\"}`, an agent the calling agent made; `{\"type\": \"standalone_tool\", \"template\", \"index\"}`, a standalone tool it made; or `{\"type\": \"dependency_tool\", \"template\", \"owner\"}`, a dependency tool that an agent it made declares. `duration_seconds` is how long the tracker runs, from 1 to 3600. `interval_seconds` is how often it asks, from 1 to 60, 5 where absent. \
             The daemon answers what a container is using at the instant it is asked, and keeps nothing of it: the tracker asks again and again, and keeps each answer as a sample. Asking starts nothing and keeps nothing running: a container that is not up is a sample that says so, with no count, so a lazy tool is counted only while it is up. One thing has one running tracker of an agent's: starting another stops the first, and `replaced` says which. An agent has at most 16 running at once. \
             Answers the tracker: `tracker`, its number; `of`; `state`, `running`; `started` and `ends`. `stop_usage_tracker` stops it sooner, `get_usage_tracker` reads its statistics while it runs and after, and `list_usage_samples` reads the samples themselves.",
        ),
        tool::<usage::One>(
            "stop_usage_tracker",
            "Stop a usage tracker the calling agent started, by `tracker`, its number, before its time runs out, and answer it with its statistics, as `get_usage_tracker` answers one. One that ended already is answered as it ended. What it kept stays, and is still read.",
        ),
        tool::<usage::One>(
            "get_usage_tracker",
            "One usage tracker the calling agent started, by `tracker`, its number, running or ended, with the statistics of what it has kept so far. It says `of`, what it tracks; `state`, `running` or `ended`; `started`, and `ends` or `ended` with `ended_because`; `interval_seconds`; `polls`, how many times it asked; and `not_deployed_polls`, how many of those found no container running. \
             `memory` and `disk` are the statistics of each count, in bytes: `samples`, how many times it was counted; `min`, `max` and `max_at`, when the most was counted; `mean`, `p50` and `p95`; `first` and `last`, so that growth over the run is seen; `allotted`, what the thing may use, which is what its image asks for and what its template adds; and `peak_of_allotted`, the most counted as a part of that, from 0. A count the provider does not take is `unsupported`. Memory is what the provider counts the container as holding, and disk what the container wrote to its own writable layer: not its image, and not a volume.",
        ),
        tool::<usage::List>(
            "list_usage_trackers",
            "The usage trackers the calling agent started, and no other agent's, as `trackers`, oldest first, each as `get_usage_tracker` answers one without its statistics. An agent keeps its last 100 ended trackers: an older one is forgotten, with its samples, when a new one is started. `count` is how many to answer at most, 50 where absent. `more_after` says there are more: ask again with `after` the last `tracker` answered. `before` asks for the page that ends just before one.",
        ),
        tool::<usage::Samples>(
            "list_usage_samples",
            "The samples of a usage tracker the calling agent started, by `tracker`, its number, as `samples`, in the order they were taken: each with `n`, its number from 1; `at`, when; `deployed`, whether a container was running; and `memory` and `disk`, in bytes, each where it was counted. `count` is how many to answer at most, from 1 to 1000, 1000 where absent. `more_after` says there are more: ask again with `after` the last `n` answered. `before` asks for the page that ends just before one, so `before` alone, past the last, asks for the newest.",
        ),
    ]
}

/// Call the tool `name` with `arguments`. `meta` is what the daemon
/// stamped the call with, which says who is calling: a sandbox is the
/// calling agent's. A tool's own failure is its error result, for the
/// agent to read.
async fn call(state: &Shared, name: &str, arguments: JsonObject, meta: &MetaObject) -> CallToolResult {
    let outcome: Result<Value, String> = async {
        Ok(match name {
            "deploy_sandbox" => deploy::deploy(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_sandboxes" => deploy::list(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_sandbox" => deploy::delete(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_providers" => providers::list(state, parameters(arguments)?).await?,
            "push_image" => push::push(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_images" => images::list(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "merge_images" => merge::merge(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_image" => delete::delete(state, caller::agent(meta)?, parameters(arguments)?).await?,
            "list_registry_accounts" => registry::accounts(state, parameters(arguments)?).await?,
            "list_registry_repositories" => registry::repositories(state, parameters(arguments)?).await?,
            "create_registry_repository" => registry::create_registry_repository(state, parameters(arguments)?).await?,
            "set_registry_repository_visibility" => registry::visibility(state, parameters(arguments)?).await?,
            "add_registry_publisher" => registry::add_registry_publisher(state, parameters(arguments)?).await?,
            "list_github_accounts" => {
                let asked: Accounts = parameters(arguments)?;
                let asked = Asked { after: asked.after.as_deref(), before: asked.before.as_deref(), count: asked.count };
                let (accounts, more_before, more_after) = state.store.list(&state.client, register::namespace()?, asked).await?;
                page::answered("accounts", accounts.iter().map(|account| json!(account)).collect(), more_before, more_after)
            }
            "add_github_account" => sign_in::add(state, parameters(arguments)?).await?,
            "remove_github_account" => {
                let remove: Remove = parameters(arguments)?;
                if remove.login.trim().is_empty() {
                    return Err("`login` is an account's login at GitHub, and is not empty".to_string());
                }
                json!({ "removed": state.store.remove(&state.client, register::namespace()?, remove.login.trim()).await? })
            }
            "create_agent_template" => templates::agent::create(state, &caller::agent(meta)?, parameters::<templates::CreateAgent>(arguments)?.template()).await?,
            "get_agent_template" => templates::agent::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_agent_templates" => templates::agent::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_agent_template" => templates::agent::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "create_standalone_tool_template" => templates::tool::create(state, &caller::agent(meta)?, parameters::<templates::CreateTool>(arguments)?.template()).await?,
            "get_standalone_tool_template" => templates::tool::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_standalone_tool_templates" => templates::tool::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_standalone_tool_template" => templates::tool::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "create_agent_instance" => instances::create_agent(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_agent_instance" => instances::get_agent(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_agent_instances" => instances::list_agents(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_agent_instance" => instances::delete_agent(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_agent_instance_self" => { parameters::<instances::Nothing>(arguments)?; instances::itself(state, &caller::agent(meta)?).await? },
            "create_standalone_tool_instance" => instances::create_tool(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_standalone_tool_instance" => instances::get_tool(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_standalone_tool_instances" => instances::list_tools(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_standalone_tool_instance" => instances::delete_tool(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "attach_standalone_tool_instance" => instances::attach(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "detach_standalone_tool_instance" => instances::detach(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_tool_instance_developer" => { parameters::<instances::Nothing>(arguments)?; caller::agent(meta)?; instances::developer(state).await? },
            "get_dependency_tool" => dependencies::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_dependency_tools" => dependencies::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "exec" => exec::exec(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "api_request" => http::ask(state, &caller::agent(meta)?, http::Door::Api, parameters(arguments)?).await?,
            "frontend_request" => http::ask(state, &caller::agent(meta)?, http::Door::Frontend, parameters(arguments)?).await?,
            "logs" => logs::logs(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_image_info" => { caller::agent(meta)?; image::get(state, image::Part::Info, parameters(arguments)?).await? },
            "get_image_readme" => { caller::agent(meta)?; image::get(state, image::Part::Readme, parameters(arguments)?).await? },
            "get_image_schema" => { caller::agent(meta)?; image::get(state, image::Part::Schema, parameters(arguments)?).await? },
            "message_agent_chat" => message::chat(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "message_agent_structured_decision" => message::decision(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_databases" => databases::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "query_database" => databases::query(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "delete_database" => databases::delete(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_requests" => requests::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "answer_request" => requests::answer(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "start_usage_tracker" => usage::start(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "stop_usage_tracker" => usage::halt(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "get_usage_tracker" => usage::get(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_usage_trackers" => usage::list(state, &caller::agent(meta)?, parameters(arguments)?).await?,
            "list_usage_samples" => usage::list_samples(state, &caller::agent(meta)?, parameters(arguments)?).await?,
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

/// The MCP server: one for each session the proxy opens, all sharing
/// the container's state.
#[derive(Clone)]
pub struct Server(pub Shared);

impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build()).with_server_info(Implementation::new(NAME, env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(&self, _request: Option<PaginatedRequestParams>, _context: RequestContext<RoleServer>) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(all()))
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        if !NAMES.contains(&request.name.as_ref()) {
            return Err(ErrorData::invalid_params(format!("there is no tool named {}", request.name), None));
        }
        let meta = caller::meta(&request, &context).clone();
        Ok(CallToolResponse::from(call(&self.0, &request.name, request.arguments.unwrap_or_default(), &meta).await))
    }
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

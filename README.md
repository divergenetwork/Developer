# Developer

A tool for [Diverge](https://github.com/divergenetwork/Diverge),
optimized for developing Diverge agents and tools.

| image | folder | what it is |
|---|---|---|
| [`registry.diverge.network/diverge/developer`](https://diverge.network/registry/diverge/developer) | [`Developer`](Developer) | the tool an agent develops with |
| [`registry.diverge.network/diverge/developer-sandbox`](https://diverge.network/registry/diverge/developer-sandbox) | [`Developer-Sandbox`](Developer-Sandbox) | the sandbox tools and agents are developed in, and their images built in |

Developer deploys a sandbox for the agent that asks, with
`deploy_sandbox`, and deletes it again; it pushes an image built in
one into the daemon's Store on a provider, with `push_image`, and
keeps it as that agent's, so that `list_images` lists an agent's own
images, `merge_images` makes one of several, and `delete_image`
deletes one, with `list_providers` for where to push; it makes a repository at the
registry, and names its trusted publisher, with `create_registry_repository`
and `add_registry_publisher`, as an account `list_registry_accounts` lists; and it keeps the GitHub
accounts a sandbox works as, for one namespace, and serves them to it
over its API:
`add_github_account` has a person sign one in, by a request that
gives the page and the code; `list_github_accounts` and
`remove_github_account` are the rest.

Developer also makes what was built, and acts on it. An agent makes a
template and then an instance of it, for agents and for standalone
tools, each with its `create_`, `get_`, `list_` and `delete_` tool;
attaches a standalone tool to an agent it made, or to itself; and
reads the dependency tools its agents declare. On what it owns it runs
a command with `exec`, sends a request with `api_request` and
`frontend_request`, sends a message with `message_agent_chat` and
`message_agent_structured_decision`, reads a log with `logs`, and
lists, queries and deletes the Postgres databases with
`list_databases`, `query_database` and `delete_database`: a query's
result may be put into a table of another database, which is how data
is moved from one version to the next. `list_requests` and
`answer_request` answer the questions that what it owns asks of
Developer. `start_usage_tracker` asks the daemon, every few seconds
for up to an hour, how much memory and disk one of them is using, and
`get_usage_tracker` answers the statistics of that: the peak, the
mean, the percentiles, and the peak as a part of what the thing was
allotted. `get_image_info`, `get_image_readme` and
`get_image_schema` read any image's document. An agent owns what it
made through Developer, and the dependency tools that agents it made
declare; every tool but the three image tools acts on what the caller
owns, and on nothing else.

The sandbox has
bash, [buildah](https://buildah.io), `git`, `gh` and the scaffolds in its image:
`bash` runs any command in it, on a numbered channel that is a shell of
its own, and keeps each channel's working directory and exported
environment from one command to the next; `git` and `gh` are
there, signed in as the accounts of the Developer tool the sandbox was
made with, for an agent to use by it; `deploy_scaffold` starts a
project from a scaffold; `persist_path`
keeps a directory in the sandbox's database, so that it is put back at
every start of its container, which is otherwise new each time;
`build_image` builds an image from a Containerfile, with its layers
cached, and answers the image's digest; `list_images` lists what was
built; `image_cache_size` and `clear_image_cache` measure and empty
the cache. A sandbox pushes nothing itself: the Developer tool it was
made with pushes its images, and has each from the sandbox's API. An
image is published to the registry by its repository's GitHub
workflow, and not from a sandbox.

## Scaffolds

Two projects that work as they are, to start a tool or an agent from.
Each is a project of its own, with its own `Cargo.lock`, and no member
of this repository's workspace: it builds alone, wherever it is put.
Each is also a GitHub repository as it is, with the workflow that
releases its image to the Diverge registry.
The sandbox's image carries both, and `deploy_scaffold` unpacks one
into the directory an agent names.

Everything that is the sandbox's own is in one folder of its
container, `/.diverge/sandbox`: the scaffolds, buildah's storage and
cache, its temporary files, and the record of what was built.

| folder | what it is |
|---|---|
| [`Scaffold-Tool-Rust`](Scaffold-Tool-Rust) | a tool in Rust: MCP tools, a frontend, an API, a database, and the daemon asked through the proxy |
| [`Scaffold-Agent-Rust`](Scaffold-Agent-Rust) | an agent in Rust, with no model: chat, messages mid-run, structured decisions, a run of its own, tool calls, and two databases |

## Releasing

Each image is released by hand, from Actions: **release developer** or
**release developer-sandbox**. The version is the `version`
in the image's own `Cargo.toml`.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.

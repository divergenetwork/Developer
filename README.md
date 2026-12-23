# Developer

A tool for [Diverge](https://github.com/divergenetwork/Diverge),
optimized for developing Diverge agents and tools.

| image | folder | what it is |
|---|---|---|
| [`registry.diverge.network/diverge/developer`](https://diverge.network/registry/diverge/developer) | [`Developer`](Developer) | the tool an agent develops with |
| [`registry.diverge.network/diverge/developer-sandbox`](https://diverge.network/registry/diverge/developer-sandbox) | [`Developer-Sandbox`](Developer-Sandbox) | the sandbox tools and agents are developed in, and their images built in |

Give an agent the Developer tool, and it develops Diverge tools and
agents by itself: it deploys a sandbox, writes and builds a project
there, pushes the image to a provider, makes agents and tools of it,
runs and reads them, and sets up the project's release. Each image's
page says how to set it up and what an agent then has:

- [Developer](Developer/.diverge/DIVERGE.md): the tool you give the
  agent.
- [Developer-Sandbox](Developer-Sandbox/.diverge/DIVERGE.md): the
  sandbox the agent deploys with it. You do not set one up yourself.

Both are built for Diverge 1.0.6.

What follows is for working on this repository.

## Scaffolds

Two projects that work as they are, to start a tool or an agent from.
Each is a project of its own, with its own `Cargo.lock`, and no member
of this repository's workspace: it builds alone, wherever it is put.
Each is also a GitHub repository as it is, with the workflow that
releases its image to the Diverge registry.
The sandbox's image carries both, and `deploy_scaffold` unpacks one
into the directory an agent names.

| folder | what it is |
|---|---|
| [`Scaffold-Tool-Rust`](Scaffold-Tool-Rust) | a tool in Rust: MCP tools, a frontend, an API, a database, and the civilization asked through the proxy |
| [`Scaffold-Agent-Rust`](Scaffold-Agent-Rust) | an agent in Rust, with no model: chat, messages mid-run, structured decisions, a run of its own, tool calls, and two databases |

## Releasing

Each image is released by hand, from Actions: **release developer** or
**release developer-sandbox**. The version is the `version`
in the image's own `Cargo.toml`.

The Developer tool names the sandbox it deploys by its digest, in
`Developer/src/sandbox.rs`, and the identity tool it asks, in
`Developer/src/identity.rs`. A release of either is a new digest
there, and a release of the Developer tool after it. The sandbox's
image carries the two scaffolds, so a change to a scaffold is a
release of the sandbox.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.

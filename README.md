# Developer

A tool for [Diverge](https://github.com/divergenetwork/Diverge),
optimized for developing Diverge agents and tools.

| image | folder | what it is |
|---|---|---|
| [`registry.diverge.network/diverge/developer`](https://diverge.network/registry/diverge/developer) | [`Developer`](Developer) | the tool an agent develops with |
| [`registry.diverge.network/diverge/developer-sandbox`](https://diverge.network/registry/diverge/developer-sandbox) | [`Developer-Sandbox`](Developer-Sandbox) | the sandbox Developer deploys tools into |

Both are hello world for now: one tool, `hello`.

## Releasing

Each image is released by hand, from Actions: **release developer** or
**release developer-sandbox**. The version is the `version` in the
image's own `Cargo.toml`.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.

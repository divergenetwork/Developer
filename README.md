# Developer

A tool for [Diverge](https://github.com/divergenetwork/Diverge),
optimized for developing Diverge agents and tools.

| image | folder | what it is |
|---|---|---|
| [`registry.diverge.network/diverge/developer`](https://diverge.network/registry/diverge/developer) | [`Developer`](Developer) | the tool an agent develops with |
| [`registry.diverge.network/diverge/developer-sandbox-rust-tool`](https://diverge.network/registry/diverge/developer-sandbox-rust-tool) | [`Developer-Sandbox-Rust-Tool`](Developer-Sandbox-Rust-Tool) | the sandbox for developing a tool in Rust |

Both are hello world for now: one tool, `hello`. The project a Rust
tool sandbox starts from is
[`Developer-Sandbox-Rust-Tool/project`](Developer-Sandbox-Rust-Tool/project),
its own Cargo project, copied into the image as `/project`; it, too,
is hello world.

## Releasing

Each image is released by hand, from Actions: **release developer** or
**release developer-sandbox-rust-tool**. The version is the `version`
in the image's own `Cargo.toml`.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.

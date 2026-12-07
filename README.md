# Developer

A tool for [Diverge](https://github.com/divergenetwork/Diverge),
optimized for developing Diverge agents and tools.

| image | folder | what it is |
|---|---|---|
| [`registry.diverge.network/diverge/developer`](https://diverge.network/registry/diverge/developer) | [`Developer`](Developer) | the tool an agent develops with |
| [`registry.diverge.network/diverge/developer-sandbox`](https://diverge.network/registry/diverge/developer-sandbox) | [`Developer-Sandbox`](Developer-Sandbox) | the sandbox tools and agents are developed in, and their images built in |

Developer is hello world for now: one tool, `hello`. The sandbox has
[buildah](https://buildah.io) in its image, and its tools run it:
`build_image` builds an image from a Containerfile, with its layers
cached, and answers the image's digest; `list_images` lists what was
built; `list_providers` lists the providers one can be pushed to; `push_image`
pushes an image built there into the daemon's Store on one of them; `image_cache_size` and `clear_image_cache` measure and empty
the cache.

## Releasing

Each image is released by hand, from Actions: **release developer** or
**release developer-sandbox**. The version is the `version`
in the image's own `Cargo.toml`.

## License

[MIT](LICENSE), © Objective Artificial Intelligence, Inc.

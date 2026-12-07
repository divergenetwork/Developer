---
{
  "type": "tool",
  "name": "developer-sandbox",
  "description": "A sandbox for developing Diverge tools and agents, with buildah to build their images.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Developer-Sandbox tool is made with.\n\nNone. `{}` is the one value; any member is refused, so a misspelled\nsetting is never silently ignored.",
    "type": "object",
    "additionalProperties": false
  },
  "memory": 1073741824,
  "disk": 8589934592,
  "mode": "lazy",
  "scope": "instance"
}
---
# Developer-Sandbox

A sandbox for developing Diverge tools and agents. It has
[buildah](https://buildah.io) in it, to build their images, and its
tools run it. Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

## Tools

| tool | what it does |
|---|---|
| `buildah_version` | the version of buildah in the sandbox |
| `buildah_info` | what buildah says of itself and of where it runs, as JSON |
| `buildah_build` | builds an image from a Containerfile, and answers its digest |
| `buildah_cache_size` | how many bytes buildah's cache takes on the disk |
| `buildah_cache_clear` | empties buildah's cache |

A tool's call is never cut short for being quiet or for taking long: a
build may say nothing for a long while.

## Building: `buildah_build`

The agent writes the code and the Containerfile in the sandbox, and
names them:

```json
{
  "context": "/work/my-tool",
  "containerfile": "/work/my-tool/Containerfile",
  "mounts": [{ "source": "/cache/cargo", "target": "/usr/local/cargo/registry" }],
  "build_args": { "PROFILE": "release" }
}
```

- **`context`:** the directory `COPY` and `ADD` read from, as an
  absolute path. The only one required.
- **`containerfile`:** absent, `Containerfile` in the context.
- **`mounts`:** directories of the sandbox mounted into every `RUN`
  step, read and written: what a package manager or a compiler keeps
  between builds. They are the agent's, to fill beforehand or to
  empty, and are never part of the image.
- **`build_args`:** a value for each `ARG`.

It answers `digest`, the image's digest; `id`, its id in the
sandbox's storage; and `output`, the end of what the build wrote. A
build that fails answers how it ended and the end of what it wrote.

Layers are cached: a step whose inputs have not changed is not run
again.

## The cache

What buildah keeps between builds is its storage (every image, and
the layers a build reuses) and what `RUN --mount=type=cache` steps
keep. `buildah_cache_size` measures both; `buildah_cache_clear`
empties both, the images built here included, so the next build runs
every step again. Neither touches the directories handed to a build as
`mounts`.

## What it needs

1 GiB of memory and 8 GiB of disk, at least. A build's `RUN` steps
run in the sandbox, and every layer is kept on its disk: an agent that
compiles in a build, or builds large images, declares more.

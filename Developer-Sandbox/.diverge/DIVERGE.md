---
{
  "type": "tool",
  "name": "developer-sandbox",
  "description": "A sandbox for developing Diverge tools and agents: it builds their images and pushes them to Diverge.",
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
tools run it and push what it built into Diverge. Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

## Tools

| tool | what it does |
|---|---|
| `buildah_version` | the version of buildah in the sandbox |
| `buildah_info` | what buildah says of itself and of where it runs, as JSON |
| `buildah_build` | builds an image from a Containerfile, and answers its digest |
| `buildah_cache_size` | how many bytes buildah's cache takes on the disk |
| `buildah_cache_clear` | empties buildah's cache |
| `diverge_push` | pushes an image built here into the daemon's Store on a provider |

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

It answers `digest`, the image's digest in the sandbox; `id`, its id
in the sandbox's storage; and `output`, the end of what the build
wrote. A build that fails answers how it ended and the end of what it
wrote. The `id` is what `diverge_push` takes.

Layers are cached: a step whose inputs have not changed is not run
again.

## Pushing: `diverge_push`

An image built here is in the sandbox and nowhere else. A push puts
it into the daemon's Store on a provider, and from then on a template
that names its digest runs it there, with no registry.

```json
{
  "id": "9f2c…",
  "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
  "compress": false
}
```

- **`id`:** the `id` a `buildah_build` answered. Required.
- **`provider`:** the provider whose Store the image goes into, by
  its identity, as the daemon's list of providers states it. Required.
- **`compress`:** absent, `false`: the layers are sent as they are.
  `true` compresses them with gzip first, which takes longer to
  prepare and sends less: for an image that will be published to a
  registry from there. The digest differs between the two.

It answers `digest`, `pushed`, `platforms` and, where anything moved,
`bytes`.

- **`digest` is the one a template names.** It is the digest of the
  image as it was sent, and may differ from the one the build
  answered.
- **`pushed`** is `false` where the Store held that image already,
  and nothing moved.
- **The platform is the image's own**, the one of the machine the
  sandbox runs on. It is not asked for.
- **Only what the provider lacks is sent.** After a small change,
  the layers that did not change are already there.
- While it runs, a push keeps a second copy of the image on the
  sandbox's disk, removed when it ends.

A push that fails says why: the daemon has no record of the provider,
the provider keeps no Store or has no room, or the daemon does not let
the sandbox push there.

## The cache

What buildah keeps between builds is its storage (every image, and
the layers a build reuses) and what `RUN --mount=type=cache` steps
keep. `buildah_cache_size` measures both; `buildah_cache_clear`
empties both, the images built here included, so the next build runs
every step again. Neither touches the directories handed to a build as
`mounts`.

## What it needs

One permission of the daemon: `push` over images, to any provider.
It asks for nothing else, and reads nothing of the daemon's.

1 GiB of memory and 8 GiB of disk, at least. A build's `RUN` steps
run in the sandbox, and every layer is kept on its disk: an agent that
compiles in a build, or builds large images, declares more.

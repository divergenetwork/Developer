---
{
  "type": "tool",
  "name": "developer-sandbox",
  "description": "A sandbox for developing Diverge tools and agents: it starts a project, builds its image and pushes it to Diverge.",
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

A sandbox for developing Diverge tools and agents. Its tools start a
project from a scaffold, build its image with
[buildah](https://buildah.io), and push what was built into Diverge.
Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

## Tools

| tool | what it does |
|---|---|
| `deploy_scaffold` | starts a project: an agent or a tool that works as it is |
| `build_image` | builds an image from a Containerfile, and answers its digest |
| `list_images` | the images in the sandbox, and what each was built from |
| `list_providers` | the providers an image can be pushed to |
| `push_image` | pushes an image built here into the daemon's Store on a provider |
| `image_cache_size` | how many bytes buildah's cache takes on the disk |
| `clear_image_cache` | empties buildah's cache |
| `buildah_version` | the version of buildah in the sandbox |
| `buildah_info` | what buildah says of itself and of where it runs, as JSON |

A tool's call is never cut short for being quiet or for taking long: a
build may say nothing for a long while.

## Starting a project: `deploy_scaffold`

A scaffold is a whole project that works as it is: an agent or a tool
written with the Diverge SDK, with its `Containerfile`, its
`.diverge/DIVERGE.md`, its lockfile, a GitHub workflow that releases
its image to the Diverge registry, and a README that says what each
part is, how to make it the agent's own and how to release it. The
folder is a GitHub repository as it is.

```json
{ "language": "rust", "type": "tool", "path": "/work/my-tool" }
```

- **`language`:** `rust`.
- **`type`:** `agent` or `tool`.
- **`path`:** the directory the project's files go into, as an
  absolute path. They go into it itself, with no folder made for them:
  the project's `Cargo.toml` is then `<path>/Cargo.toml`. A directory
  that is not there is made.

All three are required. It answers `path`, `language`, `type` and
`files`, every file of the project.

- **Nothing is written over.** `path` may hold other files, a clone
  of a repository among them. Where one of the project's own files is
  already there, the whole is refused, and nothing is unpacked.
- **The project is named for its scaffold**, `scaffold-tool` or
  `scaffold-agent`, until it is renamed. Its README says every place
  the name is in.

| scaffold | what it has |
|---|---|
| a tool | MCP tools, a frontend, an API, its own database, and the daemon asked through the proxy |
| an agent | chat, messages taken mid-run, structured decisions, a run of its own, tool calls, two databases, and no model |

The project builds as it is: `build_image` with `context` the same
`path`.

## Building: `build_image`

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
wrote. The `digest` is what `push_image` takes.

Layers are cached: a step whose inputs have not changed is not run
again.

## What was built: `list_images`

Every image in the sandbox, the newest first. It takes nothing.

```json
{ "images": [
  { "digest": "sha256:9f2c…", "id": "5d1e…", "created": 1796240000,
    "context": "/work/my-tool", "containerfile": "/work/my-tool/Containerfile", "built": 1796240003 },
  { "digest": "sha256:28bd…", "id": "a606…", "created": 1790000000, "names": ["docker.io/library/alpine:latest"] }
] }
```

- **An image built here** has the `context` and the `containerfile`
  it was built from, and `built`, when the build ended.
- **Any other** was pulled by a build's `FROM`, and has its `names`.
- The layers a build keeps for its cache are not listed.
- Times are seconds since 1970. `size`, where it is there, is in
  buildah's own words.

## Where to push: `list_providers`

The providers an image can be pushed to, in alphabetical order by
subject, a page at a time. A provider a push would not work on is not
listed: one the daemon is not connected to, one that is disabled, one
that keeps no Store.

```json
{ "after": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" }, "count": 20 }
```

- **`count`:** how many to answer at most. Absent, 50.
- **`after`:** only the providers after this one. The last `provider`
  of one answer, to have the next page.
- **`before`:** only the providers before this one. Alone, it asks
  for the page that ends just before it.

It answers `providers`, and `more_before` and `more_after`: whether
there are providers before the page and after it.

```json
{ "providers": [
  { "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
    "description": "the big one", "tags": ["gpu"], "store_free_bytes": 53687091200 }
], "more_before": false, "more_after": false }
```

- **`provider`** is the identity `push_image` takes, as it is.
- **`description`** and **`tags`** are there where the provider's
  record has them.
- **`store_free_bytes`** is the room left in its Store.

## Pushing: `push_image`

An image built here is in the sandbox and nowhere else. A push puts
it into the daemon's Store on a provider, and from then on a template
that names its digest runs it there, with no registry.

```json
{
  "digest": "sha256:9f2c…",
  "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" }
}
```

- **`digest`:** the `digest` a `build_image` answered, or one
  `list_images` lists. Required.
- **`provider`:** the provider whose Store the image goes into, by
  its identity, as `list_providers` answers it. Required.

It answers `digest`, `pushed`, `platforms` and, where anything moved,
`bytes`.

- **`digest` is the one a template names.** It is the digest of the
  image as it was sent.
- **The layers are sent as they are, not compressed.** Nothing is
  spent preparing them.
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
keep. `image_cache_size` measures both; `clear_image_cache`
empties both, the images built here included, so the next build runs
every step again and `list_images` lists nothing. Neither touches the directories handed to a build as
`mounts`.

## Where the sandbox keeps its own

Everything that is the sandbox's and not the agent's is in one folder,
`/.diverge/sandbox`, and nowhere else:

| in `/.diverge/sandbox` | what it is |
|---|---|
| `scaffolds/` | the scaffolds `deploy_scaffold` unpacks |
| `buildah/` | buildah's storage: its images, the layers a build reuses, and what `RUN --mount=type=cache` steps keep |
| `tmp/` | an image's id as it is built, and the copy of an image a push sends |
| `builds.json` | the record of what was built here |

Leave it alone: the tools read and write it. `image_cache_size` and
`clear_image_cache` are how its size is read and emptied. The rest of
the filesystem is the agent's to work in.

A project has a `.diverge` folder of its own, inside the project,
which holds its image's `DIVERGE.md`. That is another folder.

## What it needs

Two permissions of the daemon, and nothing else: `push` over images,
to any provider, and `list` over providers.

1 GiB of memory and 8 GiB of disk, at least. A build's `RUN` steps
run in the sandbox, and every layer is kept on its disk: an agent that
compiles in a build, or builds large images, declares more.

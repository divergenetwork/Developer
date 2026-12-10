---
{
  "type": "tool",
  "name": "developer-sandbox",
  "description": "A sandbox for developing Diverge tools and agents: bash, git and gh, a project started, kept, and its image built and pushed.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Developer-Sandbox tool is made with.\n\nBoth are optional, and `{}` is a sandbox with no GitHub accounts.\nAny other member is refused, so a misspelled setting is never\nsilently ignored.",
    "type": "object",
    "properties": {
      "developer_template": {
        "description": "The template id of the Developer tool whose GitHub accounts\nthis sandbox works as: 64 lowercase hexadecimal characters. A\nDeveloper tool is made with a namespace, so its template's id\nnames the namespace too. The sandbox asks that tool for its\naccounts at every start, and signs `gh` and `git` in as them.\nAbsent, the sandbox has no GitHub accounts.",
        "type": [
          "string",
          "null"
        ],
        "pattern": "^[0-9a-f]{64}$"
      },
      "developer_index": {
        "description": "Which tool of that template: its number among the tools made\nfrom it, as the daemon lists it. Absent, `0`, the first. It is\ngiven only with `developer_template`.",
        "type": [
          "integer",
          "null"
        ],
        "format": "uint64",
        "minimum": 0
      }
    },
    "additionalProperties": false
  },
  "memory": 134217728,
  "disk": 1073741824,
  "mode": "lazy",
  "scope": "instance"
}
---
# Developer-Sandbox

A sandbox for developing Diverge tools and agents. An agent works in
it with `bash`, which runs any command: `git`, `gh`, whatever the
image has. Its other tools start a project from a scaffold, keep a
directory from one start to the next, build its image with
[buildah](https://buildah.io), and push what was built into Diverge.
Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

## Arguments

```json
{ "developer_template": "<the Developer tool's template id>" }
```

- **`developer_template`:** the template id of the
  [Developer](https://diverge.network/registry/diverge/developer) tool
  whose GitHub accounts this sandbox works as: 64 lowercase
  hexadecimal characters. A Developer tool is made with a namespace,
  and a template's id is made from its arguments, so this one id names
  the tool and the namespace both.
- **`developer_index`:** which tool of that template, by its number
  among the tools made from it. Absent, `0`, the first.

Both are optional. A sandbox made with `{}` has no GitHub accounts, and
everything else works as it does with them.

## Tools

| tool | what it does |
|---|---|
| `bash` | runs a command in the sandbox, and answers its output |
| `deploy_scaffold` | starts a project: an agent or a tool that works as it is |
| `persist_path` | keeps a directory, so that it is put back at every start |
| `list_persisted_paths` | the directories kept, and their sizes |
| `delete_persisted_path` | deletes what is kept of one |
| `build_image` | builds an image from a Containerfile, and answers its digest |
| `list_images` | the images in the sandbox, and what each was built from |
| `list_providers` | the providers an image can be pushed to |
| `push_image` | pushes an image built here into the daemon's Store on a provider |
| `publish_image` | publishes an image this sandbox pushed to the registry |
| `image_cache_size` | how many bytes buildah's cache takes on the disk |
| `clear_image_cache` | empties buildah's cache |
| `buildah_version` | the version of buildah in the sandbox |
| `buildah_info` | what buildah says of itself and of where it runs, as JSON |

A tool's call is never cut short for being quiet or for taking long: a
build may say nothing for a long while.

## Running a command: `bash`

```json
{ "command": "cd my-tool && cargo check", "channel": 0, "timeout_seconds": 600 }
```

- **`command`:** the command, as bash reads it: pipes, `&&`,
  redirections, several lines. Required.
- **`channel`:** which shell it runs on, a number from 0 to 65535.
  Required: see [Channels](#channels).
- **`timeout_seconds`:** how long it may run before it and everything
  it started are killed. Absent, 120. At most 3600.
- **`lock_timeout_seconds`:** how long to wait for the channel, where
  another command is running on it. Absent, 120. At most 3600.

It answers the command's output as text: both streams together, in the
order written. Beneath it, in brackets, is only what the output does
not say:

```text
error: could not find `Cargo.toml` in `/work`
[exit code 101]
[working directory: /work/my-tool]
```

- **A command that fails is not the tool's failure.** The answer is
  its output and its exit code. The tool fails only where the command
  could not be run at all.
- **A long output has its middle cut.** Past 30000 characters, the
  first 10000 and the last 20000 are answered, and the whole of it is
  left in a file the answer names, to `grep` or `tail`.
- **There is no terminal.** A command that asks a question gets no
  answer: pass what it needs as arguments.

### What is kept between commands

| kept | not kept |
|---|---|
| the working directory: a `cd` holds | a shell function, an alias |
| the exported environment: an `export` holds, and an `unset` | a variable that is not exported |
| | a process left running with `&`: it ends with the container |

- **They are kept for each channel apart**, in the sandbox's database,
  so they hold across the sandbox's restarts too.
- **They are kept however the command ends**: in success, in failure,
  or by `exit`. Not where it timed out: they are then as they were
  before it.
- **A channel's first command runs in `/work`.** A kept directory that is gone
  at a later start, since it was not persisted, is `/work` again, and
  the answer says so.
- **The files are another matter**: what a command writes is gone at
  the next start, unless it is in a directory kept with
  [`persist_path`](#keeping-a-directory-persist_path).

### Channels

A channel is a shell of its own, named by a number from 0 to 65535.
Any number may be named at any time: a channel is there when it is
first used.

- **Each channel keeps its own working directory and exported
  environment.** A `cd` on channel 0 is not a `cd` on channel 1.
- **A channel runs one command at a time.** A call on a channel that
  is running another command waits its turn, and callers of one
  channel are served in the order they asked.
- **Channels run beside each other.** A build on one channel does not
  hold up a `git status` on another.
- **A call waits `lock_timeout_seconds` for its channel**, and is then
  refused: the tool fails, and the command was not run. Wait longer,
  or use another channel.
- **A channel belongs to whoever names it.** Two agents that use one
  sandbox and name one channel share that shell; two that name
  different channels never wait for each other.
- **The files are every channel's alike**, and so is the account `gh`
  acts as: channels are shells in one container.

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

## Keeping a directory: `persist_path`

**Everything in the sandbox is gone when its container stops**, and it
stops with no warning, a few seconds after nothing uses it. The next
start is a new container, from the image. What a directory holds
survives that only where the directory is **persisted**: its contents
are kept in the sandbox's database, and put back at every start,
before any tool is served.

```json
{ "path": "/work/my-tool", "overwrite": false }
```

- **`path`:** the directory, as an absolute path. Required.
- **`overwrite`:** replace what is kept of this exact path. Absent,
  `false`.

It answers `path`, as it is kept; `files`; `bytes`, what the files
hold; `stored_bytes`, what it takes in the database; `skipped`, how
many sockets, pipes and devices were left out; and `seconds`.

- **It is a snapshot.** What is kept is the directory as it is at the
  call. Nothing is saved when the container stops. To keep later
  changes, call it again with `overwrite`, as often as the work is
  worth keeping.
- **`overwrite` only ever replaces the very path:**

  | call | the exact path is persisted | it is not |
  |---|---|---|
  | without `overwrite` | refused | kept |
  | with `overwrite` | replaced | refused |

  The replacement is whole or not at all: a failure part way leaves
  what was kept before.
- **No two persisted paths overlap.** A path inside a persisted path,
  or with one inside it, is refused, with or without `overwrite`. Two
  beside each other, as `/work/a` and `/work/b` are, are both kept.
- **Never persisted:** the root; the harness's folder `/.diverge`; and
  anything mounted, such as a volume, which is kept by itself.
- **Links are kept as links**, and a file's mode and owner with it.
- **Persist source and small caches, not build output.** Everything
  persisted is unpacked at every start of the sandbox, and a large
  directory makes every start slow.

### `list_persisted_paths`

It answers `paths`, sorted by `path`, a page at a time:

```json
{ "paths": [
  { "path": "/work/my-tool", "files": 23, "bytes": 184320, "stored_bytes": 41200, "saved": 1796240000, "restored": true }
], "more_before": false, "more_after": false }
```

- **`bytes`** is what the files held, and **`stored_bytes`** what the
  kept copy takes in the database.
- **`restored`** is whether the path is on the disk as it was kept. A
  path that could not be put back at this start is `false`, with
  `error`, why.

It takes `count`, 50 where absent, and `after` and `before`, each a
`path`.

### `delete_persisted_path`

```json
{ "path": "/work/my-tool" }
```

It answers `deleted`, false where the path was not persisted. Only
what is kept is deleted: the directory on the disk is left as it is,
and is gone at the next start. It cannot be undone.

### At a start

- **Every tool call waits** until what is persisted has been put back.
- **A path that could not be put back** is tried again at each call.
  Until it is there, every tool but `list_persisted_paths` and
  `delete_persisted_path` fails, saying which path and why: the disk
  is not as it was kept. Deleting what is kept of it ends that.
- **What the sandbox cannot hold back** is whatever does not come
  through its tools: a command run in its container from outside, or
  a file read there, the moment the container is up. Such a caller may
  find a persisted path not yet there.

## GitHub: `git` and `gh`

The sandbox has [`git`](https://git-scm.com) and the GitHub CLI,
[`gh`](https://cli.github.com), which an agent runs itself, with
`bash`. Both are **signed in already**, as the GitHub accounts the
Developer tool keeps: no token is asked for, and none is to be typed.
There is no tool for either: `gh` is the tool.

- **`gh` is signed in as every account**, and acts as the **active**
  one: `gh repo create`, `gh repo clone`, `gh pr create`, `gh release`.
  `gh auth status` lists the accounts, and says which is active.
- **`gh auth switch --user <login>` changes the active account.** The
  sandbox notices after the command, and **keeps the choice**: it is
  the active account at every later start.
- **`git` pushes and pulls as the active account**, over HTTPS:
  `gh` hands it the token. Clone by `https://github.com/…`, or with
  `gh repo clone`.
- **A commit is made as the active account**: its login as the name,
  and `<id>+<login>@users.noreply.github.com` as the address, which
  GitHub attributes to the account. After a switch, that holds **from
  the next command on**: a `gh auth switch` and a `git commit` in one
  command commit as the account before.
- **It is done at every start** of the sandbox, before any tool is
  served. The accounts are asked of the Developer tool then: one
  added there, with `add_github_account`, is here at the next start.

### Where it does not reach

- **A sandbox made with no `developer_template`** has no accounts, and
  `gh` is signed out.
- **A Developer tool that cannot be asked** leaves `gh` signed out.
  Nothing else in the sandbox waits on it or fails for it.
- **The account kept as the choice, gone from the Developer tool** by
  the next start, is forgotten: that start is as a first one, and the
  first account by login is active.
- **An account signed in by hand**, with `gh auth login`, is `gh`'s
  until the next start, which signs in as the Developer tool's
  accounts and no other.
- **The tokens are in the sandbox's own folder**, which is never
  persisted. Whoever may run a command in the sandbox may read them.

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

A page of the images in the sandbox, the newest first.

```json
{ "images": [
  { "digest": "sha256:9f2c…", "id": "5d1e…", "created": 1796240000,
    "context": "/work/my-tool", "containerfile": "/work/my-tool/Containerfile", "built": 1796240003 },
  { "digest": "sha256:28bd…", "id": "a606…", "created": 1790000000, "names": ["docker.io/library/alpine:latest"] }
], "more_before": false, "more_after": false }
```

- **`count`** is how many to answer at most, 50 where absent.
- **`after`** is the `id` of an image: only those after it are
  listed. `more_after` says there are more: ask again with `after`
  the last `id` answered.
- **`before`** is an `id` too. Alone, it asks for the page that ends
  just before it.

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

## Publishing: `publish_image`

A push puts an image where the daemon can run it. A publish sends it
on from there to `registry.diverge.network`, where anyone can pull it.

```json
{ "digest": "sha256:…", "account": "ronald", "repository": "my-tool", "tags": ["1.0.0", "latest"] }
```

- **`digest`:** the image, by its digest as `push_image` answered it.
  Required.
- **`account`:** the account it is published as: its username, or
  `<issuer>.<id>`. Required. It goes into that account's own
  namespace, which is its username.
- **`repository`:** the repository it goes into, by its name, which is
  there already. Required. The Developer tool's `create_registry_repository`
  makes one.
- **`tags`:** the tags it is given. Absent, none: it is reached by its
  digest alone.
- **`provider`:** which provider it is published from, where it was
  pushed to more than one. Absent, the last.

It answers `image`, the name it is pulled by, and `published`, what
the registry now has of it.

- **The sandbox publishes only what it pushed.** It keeps every push
  it made, and a digest it did not push is refused: an image somebody
  else put in the Store is not this sandbox's to publish.
- **The credential is the Developer tool's to give.** The sandbox asks
  the Developer tool it was made with, which has it of the identity
  tool of its namespace. The sandbox asks no other tool, and keeps the
  credential nowhere.
- **A sandbox made with no `developer_template`** has no account to
  publish as, and this says so.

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
| `bash/` | a running command's own files, and the whole output of a command whose answer was cut |
| `gh/` | `gh`'s own files: the GitHub accounts it is signed in as, with their tokens |
| `git/config` | git's global configuration: `gh` as what signs it in, and who a commit is made as |

What is persisted is not in that folder, nor on the disk at all: it is
in the sandbox's own database, which outlasts the container and is
deleted with the sandbox. So are the directory and the environment
`bash` keeps, and the GitHub account kept as the active one.

Leave it alone: the tools read and write it. `image_cache_size` and
`clear_image_cache` are how its size is read and emptied. The rest of
the filesystem is the agent's to work in.

A project has a `.diverge` folder of its own, inside the project,
which holds its image's `DIVERGE.md`. That is another folder.

## What it needs

Of the daemon: `push` and `publish` over images, on any provider;
`list` over providers; and, where it was made with a `developer_template`, `api`
over that one Developer tool and no other. Nothing else.

The network: a build pulls its base images, and `git` and `gh` reach
GitHub.

128 MiB of memory and 1 GiB of disk, at least, which runs a shell and
git and little more. A build's `RUN` steps run in the sandbox, and
every layer is kept on its disk: whoever makes a sandbox to compile
in, or to build an image in, asks for gigabytes more of each, as
`extra_memory` and `extra_disk`.

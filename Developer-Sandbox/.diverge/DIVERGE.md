---
{
  "type": "tool",
  "name": "developer-sandbox",
  "description": "A container an agent develops Diverge tools and agents in: a shell, git and gh, a project from a scaffold, and its image built.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "A sandbox's name, and the Developer tool it works through.",
    "type": "object",
    "properties": {
      "name": {
        "description": "The sandbox's name: 1 to 24 lowercase letters and digits, with\nsingle dashes between them, as `main` or `api-v2`. An agent\nsees this sandbox's tools as `sandbox-<name>_<tool>`, which is\nhow it tells one sandbox from another.",
        "type": "string",
        "minLength": 1,
        "maxLength": 24,
        "pattern": "^[a-z0-9]+(-[a-z0-9]+)*$"
      },
      "developer_template": {
        "description": "The template id of the Developer tool whose GitHub accounts\nthis sandbox works as: 64 lowercase hexadecimal characters. It\nis the Developer tool of the agent the sandbox is of. Absent,\nthe sandbox has no GitHub accounts.",
        "type": [
          "string",
          "null"
        ],
        "pattern": "^[0-9a-f]{64}$"
      }
    },
    "additionalProperties": false,
    "required": [
      "name"
    ]
  },
  "memory": 134217728,
  "disk": 1073741824,
  "mode": "lazy",
  "scope": "instance",
  "api": true
}
---
# Developer-Sandbox

A container for an agent to develop Diverge tools and agents in. It
has a shell, `git`, `gh`, and [buildah](https://buildah.io) to build
images with, and it starts a project from a scaffold.

## Before you start

**Do not set one up by hand.** An agent that has the
[Developer](https://diverge.network/registry/diverge/developer) tool
deploys its own sandboxes, with `deploy_sandbox`, and deletes them
with `delete_sandbox`. That is the only way one is signed in to
GitHub, and the only way its images are pushed. Give the agent the
Developer tool, as its page says.

## Setting it up

The Developer tool does this. What it makes each sandbox with:

```json
{ "name": "main", "developer_template": "<the Developer tool's template id>" }
```

- **`name`:** the sandbox's name: 1 to 24 lowercase letters and
  digits, with single dashes between them, as `main` or `api-v2`. The
  agent chooses it.
- **`developer_template`:** the agent's Developer tool, whose GitHub
  accounts the sandbox works as. Without it the sandbox has no GitHub
  account, and nothing pushes its images.

The agent also chooses the memory and the disk. A sandbox has 128 MiB
and 1 GiB unless more is asked for, which runs a shell and `git` and
little more: compiling, or building an image, needs gigabytes of
each. Neither is changed afterwards.

## What an agent does with it

An agent sees each tool as `sandbox-<name>_<tool>`: the sandbox named
`main` has `sandbox-main_bash`. Two sandboxes are told apart by their
names, and the Developer tool gives no two of one agent's sandboxes
the same name.

| tool | what it does |
|---|---|
| `bash` | runs a command in the sandbox, and answers its output |
| `deploy_scaffold` | starts a project: an agent or a tool, in Rust, that works as it is |
| `persist_path` | keeps a directory, so that it is put back at every start |
| `list_persisted_paths` | the directories kept, and their sizes |
| `delete_persisted_path` | deletes what is kept of one |
| `build_image` | builds an image from a Containerfile, and answers its digest |
| `list_images` | the images in the sandbox, and what each was built from |
| `image_cache_size` | how much disk the build cache takes |
| `clear_image_cache` | empties the build cache |
| `buildah_version`, `buildah_info` | what buildah says of itself |

- **`bash` is how everything else is done**: files, `git`, `gh`, a
  compiler, any program in the image. A command may run for up to an
  hour.
- **`git` and `gh` are signed in already**, as the GitHub accounts
  the agent's Developer tool keeps. `gh auth status` lists them, and
  `gh auth switch --user <login>` changes which one the sandbox works
  as, from then on.
- **A scaffold is a whole project**: the program, its `Containerfile`,
  its `.diverge/DIVERGE.md`, and the GitHub workflow that releases
  its image to the Diverge registry. Its README says how to make it
  the agent's own.
- **A sandbox pushes nothing itself.** The agent builds an image
  here, and pushes it with the Developer tool's `push_image`, naming
  this sandbox and the digest the build answered.
- **An image is published to the registry by the project's GitHub
  workflow**, not from a sandbox.

## What it is allowed to do

It asks to use the API of the agent's Developer tool, and nothing
else: that is where it has its GitHub accounts from. The Developer
tool reads the images built here over the sandbox's own API; there
is nothing in it for you to call.

It reaches the network: a build pulls its base images, and `git` and
`gh` reach GitHub.

Whoever can run a command in the sandbox can read the sign-ins of the
GitHub accounts it works as.

## What it keeps

**Everything in the sandbox is gone when its container stops**, and
it stops a few seconds after nothing uses it. The next start is a new
container. What survives:

- **A directory kept with `persist_path`**, as it was when that was
  last called. It is a snapshot, not a mount: the agent calls it again
  to keep later changes. Keep source, not build output: everything
  kept is put back at every start, and a large directory makes every
  start slow.
- **Each shell's working directory and exported environment.**
- **Which GitHub account it works as.**

Not kept: files outside a kept directory, the images built, the build
cache, and a process left running.

Deleting the sandbox loses all of it, the kept directories too. It
cannot be undone.

## If it does not work

| what you see | why, and what to do |
|---|---|
| `gh` is signed out | the Developer tool kept no account when the sandbox started. Sign one in with the Developer tool's `add_github_account`, leave the sandbox unused until it stops, and use it again |
| a build is killed, or the sandbox stops during one | the sandbox is too small. Delete it and deploy one with more memory and disk |
| the files are gone | the container stopped, and the directory was not kept. Keep it with `persist_path` after each piece of work |
| every tool fails, naming a path | a kept directory could not be put back, and the answer says why. Deleting what is kept of it, with `delete_persisted_path`, ends that |
| `bash` is refused after waiting | another command is running in the same shell. Wait for it, or use another `channel` |
| the disk is full | built images and the build cache take it. Empty them with `clear_image_cache` |

## Source

[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer)

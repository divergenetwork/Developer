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
      "developer": {
        "description": "The Developer tool that deployed this sandbox: the sandbox works\nas its GitHub accounts, and only it can push the images built\nhere. Absent, the sandbox has neither.",
        "anyOf": [
          {
            "$ref": "#/$defs/Developer"
          },
          {
            "type": "null"
          }
        ]
      }
    },
    "additionalProperties": false,
    "required": [
      "name"
    ],
    "$defs": {
      "Developer": {
        "description": "The Developer tool a sandbox works through. A Developer tool is one\nagent's, so it is named by its template and that agent.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The Developer tool's template id.",
            "type": "string",
            "pattern": "^[0-9a-f]{64}$"
          },
          "agent": {
            "description": "The agent whose tool it is.",
            "$ref": "#/$defs/Agent"
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "agent"
        ]
      },
      "Agent": {
        "description": "An agent, by its template and its number among that template's.",
        "type": "object",
        "properties": {
          "template": {
            "description": "The agent's template id.",
            "type": "string",
            "pattern": "^[0-9a-f]{64}$"
          },
          "index": {
            "description": "The agent's index among the agents of that template.",
            "type": "integer",
            "format": "uint64",
            "minimum": 0
          }
        },
        "additionalProperties": false,
        "required": [
          "template",
          "index"
        ]
      }
    }
  },
  "memory": 134217728,
  "disk": 1073741824,
  "mode": "lazy",
  "scope": "template",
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

The Developer tool does this. The template it makes for each sandbox:

```json
{
  "image": { "digest": "sha256:…", "references": [{ "registry": "registry.diverge.network", "name": "diverge/developer-sandbox" }] },
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {
    "name": "main",
    "developer": { "template": "<the Developer tool's template id>", "agent": { "template": "<the agent's template id>", "index": 0 } }
  },
  "authorizer": { "template": "<the Developer tool's template id>", "agent": { "template": "<the agent's template id>", "index": 0 } }
}
```

- **`name`:** the sandbox's name: 1 to 24 lowercase letters and
  digits, with single dashes between them, as `main` or `api-v2`. The
  agent chooses it.
- **`developer`:** the agent's Developer tool, whose GitHub accounts the
  sandbox works as. Without it the sandbox has no GitHub account, and
  nothing pushes its images.
- **`extra_memory`, `extra_disk`:** the agent chooses both. A sandbox
  has 128 MiB and 1 GiB unless more is asked for, which runs a shell and
  `git` and little more: compiling, or building an image, needs
  gigabytes of each. Neither is changed afterwards.

**Another agent can be given the same sandbox.** Attach its tool template
to that agent, and both work in one container, on the same files. An
agent that reviews what a template is built from can read the source
this way.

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
| `build_image` | builds an image from a Containerfile, pushes it to a provider, and answers its digest |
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
- **A build is an ordinary one, with two differences.** A `RUN` step
  runs under [proot](https://proot-me.github.io), not in a container of
  its own: it shares the sandbox's network, and what `--mount` binds in
  read-only it can still write to. `buildah` run by `bash` builds the
  same way as `build_image`.
- **`build_image` answers once the image is pushed.** The agent names the
  provider in `push_to`, and the Developer tool pushes the image there.
  The digest answered is the one a template names. With `push_to` `null`
  nothing is pushed, and the image is gone when the sandbox stops. Only
  the agent whose sandbox it is can push from it.
- **An image is published to the registry by the project's GitHub
  workflow**, not from a sandbox.

## What it is allowed to do

What its template's `authorizer` allows, which for a sandbox the
Developer tool deployed is that Developer tool. It makes these requests, and
gives a justification with each:

| request | what for |
|---|---|
| `tools/api`, to the agent's Developer tool, for `/api/github-accounts` | to sign `git` and `gh` in, at each start |
| `tools/api`, to the agent's Developer tool, for `/api/pushes` | to have an image it built pushed |

The Developer tool allows its own sandboxes those, and nothing else. With
`"admin"` the sandbox could do anything on your civilization, and so
could whoever runs a command in it. With `"none"` it works, signed out
of GitHub, and pushes nothing.

The Developer tool reads the images built here over the sandbox's own
API. There is nothing in it for you to call.

It reaches the network: a build pulls its base images, and `git` and
`gh` reach GitHub.

## Security

- **Whoever has the sandbox can use its GitHub accounts**, and can read
  their sign-ins: any command in it can. That is every agent it is
  attached to.
- **Every agent it is attached to can change its files**, kept
  directories among them.
- **A build is not walled off from the sandbox.** Build only what you
  would run in it.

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

Not kept: files outside a kept directory, the images built, unless they
were pushed, the build cache, and a process left running.

Detached from every agent, the sandbox stops and keeps the same.
Deleting it loses all of it, the kept directories too, and cannot be
undone.

## If it does not work

| what you see | why, and what to do |
|---|---|
| `gh` is signed out | the Developer tool kept no account when the sandbox started, or the sandbox's `authorizer` did not let it ask. Sign one in with the Developer tool's `add_github_account`, leave the sandbox unused until it stops, and use it again |
| a build is killed, or the sandbox stops during one | the sandbox is too small. Delete it and deploy one with more memory and disk |
| the files are gone | the container stopped, and the directory was not kept. Keep it with `persist_path` after each piece of work |
| every tool fails, naming a path | a kept directory could not be put back, and the answer says why. Deleting what is kept of it, with `delete_persisted_path`, ends that |
| `bash` is refused after waiting | another command is running in the same shell. Wait for it, or use another `channel` |
| the disk is full | built images and the build cache take it. Empty them with `clear_image_cache` |

## Source

[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer)

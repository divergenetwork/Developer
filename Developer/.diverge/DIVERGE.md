---
{
  "type": "tool",
  "name": "developer",
  "description": "A tool for developing Diverge tools and agents: sandboxes to build in, and what was built made, run, asked and read.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a tool of this image is made with.\n\nOne: the `namespace` whose GitHub accounts the tool keeps. The\naccounts themselves are signed in through the tool, and are no\nargument.",
    "type": "object",
    "properties": {
      "namespace": {
        "description": "The namespace whose GitHub accounts this tool keeps: 1 to 64\nletters, digits, `-`, `_` and `.`. The tool lists, adds,\nremoves and serves the accounts of this namespace and of no\nother. Two tools made with the same namespace keep the same\naccounts; two made with different ones share none. A sandbox is\ngiven this tool's template id, and so works as the accounts of\nthis namespace.",
        "type": "string",
        "minLength": 1,
        "maxLength": 64,
        "pattern": "^[A-Za-z0-9._-]+$"
      }
    },
    "additionalProperties": false,
    "required": [
      "namespace"
    ]
  },
  "memory": 134217728,
  "disk": 268435456,
  "mode": "lazy",
  "scope": "instance",
  "api": true
}
---
# Developer

The tool an agent develops Diverge tools and agents with. Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

It does five things:

- **It deploys sandboxes.** A
  [Developer-Sandbox](https://diverge.network/registry/diverge/developer-sandbox)
  is a container to develop in, with bash, git, gh and buildah. An
  agent asks this tool for one, and has it attached at once; it asks
  again to have it deleted.
- **It keeps the images its agents push.** An image built in a sandbox
  is pushed through this tool onto a provider, and is that agent's
  from then, to list, to merge and to delete.
- **It makes what was built, and acts on it.** An agent makes agent
  templates, agents, standalone tool templates and standalone tools
  from its images. It then runs commands in them, asks their APIs,
  messages them, reads their logs and their databases, answers the
  questions they ask, and tracks the memory and the disk they use. See
  [What an agent develops](#what-an-agent-develops).
- **It keeps GitHub accounts**, for one **namespace**: each signed in
  by a person the tool asks. They are what a sandbox clones, pushes and
  makes repositories as: a sandbox this tool deploys has them from
  this tool's [API](#the-api), and runs `gh` and `git` as them.
- **It sets up a release.** It makes a repository at
  `registry.diverge.network`, and names the GitHub repository whose
  workflow may publish to it, as an account the
  [identity tool](#the-identity-tool-it-asks) of its namespace keeps.
  An image is published by that workflow, and not from a sandbox.

**Not yet:** the sandbox's image has not been released, and this tool
names it by its digest. Until a release of this tool that does,
`deploy_sandbox` answers that it has no image to deploy.

**Not run yet:** no tool of [What an agent develops](#what-an-agent-develops)
has been run against a daemon. Each is tested here as far as it can be
without one.

## Arguments

```json
{ "namespace": "my-team" }
```

- **`namespace`:** whose accounts this tool keeps. Required: 1 to 64
  letters, digits, `-`, `_` and `.`.

The tool lists, adds, removes and serves the accounts of its namespace
and of no other. Two tools made with the same namespace keep the same
accounts; two made with different ones share none.

A template's id is made from its arguments, so **the id of this tool's
template names the namespace**: a sandbox is given that id, and nothing
else.

It takes no credential. The accounts it keeps are signed in through
it.

## Tools

| tool | what it does |
|---|---|
| `deploy_sandbox` | makes a sandbox, and attaches it to the agent that asks |
| `list_sandboxes` | the sandboxes the calling agent deployed |
| `delete_sandbox` | detaches one, and deletes it |
| `list_providers` | the providers an image can be pushed to |
| `push_image` | pushes an image to a provider, and keeps it as the calling agent's |
| `list_images` | the images the calling agent owns, each checked against its provider |
| `merge_images` | makes one image of the platforms of several, or splits platforms off one |
| `delete_image` | deletes an image the calling agent owns, or drops platforms from it |
| `create_agent_template` | makes an agent template: what an agent is made from |
| `get_agent_template` | one agent template the calling agent made, with its arguments |
| `list_agent_templates` | the agent templates the calling agent made |
| `delete_agent_template` | deletes one, where it is this tool's to delete |
| `create_standalone_tool_template` | makes a standalone tool template |
| `get_standalone_tool_template` | one standalone tool template the calling agent made, with its arguments |
| `list_standalone_tool_templates` | the standalone tool templates the calling agent made |
| `delete_standalone_tool_template` | deletes one, where it is this tool's to delete |
| `create_agent_instance` | makes an agent from an agent template |
| `get_agent_instance` | one agent the calling agent made, as the daemon has it |
| `list_agent_instances` | the agents the calling agent made |
| `delete_agent_instance` | deletes one, while it is idle |
| `get_agent_instance_self` | the calling agent itself |
| `create_standalone_tool_instance` | makes a standalone tool from a standalone tool template |
| `get_standalone_tool_instance` | one standalone tool the calling agent made, as the daemon has it |
| `list_standalone_tool_instances` | the standalone tools the calling agent made |
| `delete_standalone_tool_instance` | detaches one from every agent, and deletes it |
| `attach_standalone_tool_instance` | attaches one to an agent the calling agent made, or to the calling agent |
| `detach_standalone_tool_instance` | detaches one from such an agent |
| `get_tool_instance_developer` | this Developer tool, as the daemon has it |
| `get_dependency_tool` | one dependency tool that an agent the calling agent made declares |
| `list_dependency_tools` | the dependency tools that the agents the calling agent made declare |
| `exec` | runs one command in the container of something the calling agent owns, and answers its result |
| `api_request` | one HTTP request to the API of a tool the calling agent owns, and its answer |
| `frontend_request` | one HTTP request to such a tool's frontend, and its answer |
| `logs` | reads the log of something the calling agent owns, as the daemon's own `logs` does, without watching |
| `get_image_info` | what any image's `DIVERGE.md` states of it, but for its schema and its text |
| `get_image_readme` | the text of any image's `DIVERGE.md` |
| `get_image_schema` | the schema of the arguments any image takes |
| `message_agent_chat` | sends a chat message to an agent the calling agent made |
| `message_agent_structured_decision` | sends such an agent a structured decision: questions answered with numbers |
| `list_databases` | the Postgres databases of what the calling agent owns, and whether each is made |
| `query_database` | runs SQL in one, and answers the rows or puts them into a new table of another |
| `delete_database` | deletes one, where the daemon lets it be deleted |
| `list_requests` | the pending requests that what the calling agent owns has made of this tool |
| `answer_request` | answers one of them |
| `start_usage_tracker` | starts tracking the memory and the disk that something the calling agent owns is using |
| `stop_usage_tracker` | stops one before its time runs out, and answers its statistics |
| `get_usage_tracker` | one tracker, running or ended, with the statistics of what it kept |
| `list_usage_trackers` | the trackers the calling agent started |
| `list_usage_samples` | the samples of one, in the order they were taken |
| `list_registry_accounts` | the accounts the registry tools may act as |
| `list_registry_repositories` | the repositories an account has at the registry |
| `create_registry_repository` | makes a repository at the registry, in an account's namespace |
| `set_registry_repository_visibility` | makes one private, or public |
| `add_registry_publisher` | names the GitHub repository whose workflow may publish to one |
| `list_github_accounts` | the GitHub accounts the tool keeps |
| `add_github_account` | has a person sign a GitHub account in, and keeps it |
| `remove_github_account` | forgets a GitHub account |

## Sandboxes

A sandbox is **the agent's that deployed it**. The daemon says who
calls, and no agent can say it is another: an agent lists and deletes
its own sandboxes, and neither sees nor reaches any other agent's.
Only an agent calls these three tools: a sandbox is attached to its
agent, and a person or a tool that calls is none to attach to.

### `deploy_sandbox`

```json
{ "name": "main", "extra_memory": 4294967296, "extra_disk": 21474836480 }
```

- **`name`:** the agent's own name for the sandbox: 1 to 64 letters,
  digits, `-`, `_` and `.`. Required. Two agents may each have one of
  the same name.
- **`extra_memory`:** memory beyond the sandbox's own, in bytes.
  Absent, 0.
- **`extra_disk`:** disk beyond the sandbox's own, in bytes. Absent,
  0.

**A sandbox has 128 MiB of memory and 1 GiB of disk** with nothing
more asked for. That runs a shell and git, and little more. Compiling,
and building an image, need gigabytes of each: ask for what the work
needs. Neither is changed afterwards: a sandbox that is too small is
deleted, and deployed again.

It answers `name`; `template` and `index`, which name the sandbox on
the daemon; and `memory` and `disk`, what it has in all, in bytes.

- **It is attached to the agent that asked**, which has its tools at
  once.
- **It works as this tool's GitHub accounts**: it is made with this
  tool's own template id.
- **It has no volume, no mount and no exposure.** What is written in
  it is kept only where its own `persist_path` keeps it.
- **A deployment that fails** is this tool's error, and whatever was
  made of the sandbox is deleted.

### `list_sandboxes`

```json
{ "sandboxes": [
  { "name": "main", "template": "9f2c…", "index": 0, "memory": 4429185024, "disk": 22548578304, "created": 1796240000, "status": "attached" }
], "more_before": false, "more_after": false }
```

Sorted by `name`, a page at a time: `count`, 50 where absent, and
`after` and `before`, each a `name`.

- **`status`** is `attached`, or `deleting`: one that has been detached
  and is not deleted yet. It has `waiting_on`, why not, and is listed
  until it is gone.

### `delete_sandbox`

```json
{ "name": "main" }
```

It detaches the sandbox from the agent at once, and deletes it from
the daemon, with everything in it and everything it persisted. It
cannot be undone. It answers:

```json
{ "detached": true, "deleted": true }
```

- **The daemon deletes no tool that is attached anywhere.** This tool
  detaches a sandbox from the agent it attached it to. Where somebody
  else attached it to another agent too, it is not this tool's to
  detach, and the delete waits:

  ```json
  { "detached": true, "deleted": false, "retrying": "it is still attached to another agent or agent template, … It is tried again every 60 seconds until it is deleted, and is listed as `deleting` until then" }
  ```

- **That is no error**, and needs nothing more done. It is tried again
  every minute, and at once when the daemon says the sandbox changed.
- **Its name is taken until it is gone.**
- **What is owed is kept in the database**, so it is not forgotten
  where this tool's container stops. While something is owed, the
  container is kept from stopping as idle. Stopped anyway, as when the
  daemon restarts, it tries again when the tool is next used.

## Images

An image built in a sandbox is pushed into the daemon's Store on a
**provider**, where Diverge runs it from. This tool is who pushes it.

### `list_providers`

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

### `push_image`

Puts an image into the daemon's Store on a provider, and keeps it as
the calling agent's. An agent or a tool is then made from a template
that names its digest, with no registry.

```json
{ "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
  "source": { "sandbox": "main", "digest": "sha256:9f2c…" } }
```

- **`provider`:** the provider it is pushed to, as `list_providers`
  gives it. Required.
- **`source`:** where it is pushed from. Required.

**From a sandbox**, `{"sandbox": …, "digest": …}`: an image built in a
sandbox the calling agent deployed, by the sandbox's name and the
digest its `build_image` answered.

- **This tool is only a relay.** A provider asks whoever pushes for
  the image's manifest, the layers it lacks and a proof. The sandbox
  writes the image out and answers each, and this tool passes the asks
  on and the answers back. It keeps no byte of the image.
- **Only what the provider lacks moves**, so a push after a small
  change is small.
- A layer passes through this tool a piece at a time, at the
  provider's pace: never more than one piece of it is held here.

**From another provider**, `{"provider": …, "digest": …}`: an image
the calling agent already owns on that provider, as `list_images`
lists it. This is how an image is mirrored.

- **The daemon copies it itself**, provider to provider. No byte of it
  passes through this tool.
- **The daemon picks where it reads the bytes from**, among every
  place that holds that digest. The provider named is where the agent
  owns the image, and cannot be made the one it is read from. They are
  the same bytes: an image is named by its digest.
- An image that is gone from the provider named is the agent's there
  no longer, and is not pushed.

It answers where the image is:

```json
{ "digest": "sha256:9f2c…", "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
  "platforms": ["linux/amd64"], "pushed": true, "bytes": 48211968 }
```

- **`digest`** is the digest the image is held under, which is the
  one a template names. It is the one named unless writing the image
  out changed its manifest.
- **`pushed`** is false where the provider held it already and
  nothing moved. `bytes` is there where something did.
- **The image is the calling agent's on that provider from then**,
  moved or not: `list_images` lists it.

A push that fails says why: the provider keeps no Store or has no
room, the daemon has no record of it, a layer did not arrive whole.
Nothing is kept of a push that failed.

### `list_images`

The images the calling agent **owns**, the newest first, a page at a
time. An agent owns an image on a provider where it pushed it there
through this tool. No agent lists another's.

```json
{ "images": [
  { "seq": 12, "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
    "digest": "sha256:9f2c…", "platforms": ["linux/amd64"], "manifest_platforms": ["linux/amd64"],
    "bytes": 48211968, "pushed": 1796240003, "origin": { "sandbox": "main" }, "state": "accessible" }
], "more_before": false, "more_after": false }
```

- **`provider`** and **`digest`** list only the images on that
  provider, or of that digest.
- **`count`** is how many to answer at most, 50 where absent.
  **`after`** and **`before`** are each a `seq`.

**Every image is asked of its provider as it is listed**, and `state`
says what was found:

| `state` | what it means |
|---|---|
| `accessible` | It is there. `platforms` and `bytes` are what the provider has now, and `manifest_platforms` every platform its manifest names. |
| `pending` | It was pushed within the last minute, and its provider does not list it yet. |
| `inaccessible` | Its provider cannot be asked now: it is down, disabled, keeps no Store, or the daemon has no record of it. `why` says which. It is still the agent's, and is listed with what was last known of it. |

An image that is **gone** from a provider that is there to be asked is
the agent's no longer: it is forgotten then, and is not listed.

### `merge_images`

Makes one image of the platforms of several, on a provider, from
images the calling agent owns. A build makes an image of one
platform, so an image of two is made by merging two.

```json
{ "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
  "images": [{ "digest": "sha256:9f2c…" }, { "digest": "sha256:28bd…" }] }
```

- **`provider`:** where the image is made.
- **`images`:** one entry or more. Each names a `digest` the calling
  agent owns, on that provider or any other.
- **An entry's `platforms`** takes only those platforms of its image.
  Absent, every platform it has. Two entries may not take one
  platform.

**It is also how an image is split.** One entry that takes some of an
image's platforms makes an image of those alone:

```json
{ "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
  "images": [{ "digest": "sha256:c41a…", "platforms": ["linux/arm64"] }] }
```

- **The daemon merges, on the provider.** No byte passes through this
  tool. The images merged stay as they are.
- **An image the provider lacks is brought onto it first**, by the
  daemon, and is an image of its own there from then. It is the
  calling agent's there too: `brought` lists those.

It answers the image made:

```json
{ "digest": "sha256:c41a…", "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
  "created": true, "platforms": ["linux/amd64", "linux/arm64"], "brought": [] }
```

- **`digest`** is the same for the same entries on every provider.
  One entry that takes every platform of its image makes nothing new,
  and `digest` is that image's own.
- **`created`** is false where the provider had that image already.
- The image made is the calling agent's on that provider.

### `delete_image`

Deletes an image the calling agent owns from a provider.

```json
{ "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" }, "digest": "sha256:9f2c…" }
```

A provider's Store is one for every agent, so ending an agent's
ownership is not always removing the image from the provider:

| the image | what happens |
|---|---|
| other agents own it on that provider too | Only the calling agent's ownership ends. The image stays there, for them. |
| the calling agent is its last owner, and this tool brought it there | It is deleted from the provider, and the ownership ends. |
| the calling agent is its last owner, and it was there before this tool pushed it | Only the ownership ends. This tool removes from a provider only what it brought there. |

It answers `deleted`, true, and `removed_from_provider`; where the
image was left, `left_because` says which of the two it was.

- **A provider that says a container is running from the image, or
  that cannot be asked now, is this tool's error.** Nothing is
  deleted, and the image is still the agent's.
- **A template does not keep an image.** One that names the digest
  and runs nothing is not in use: it finds the image elsewhere at its
  next run, or fails then.
- It cannot be undone: the image is pushed again to have it back.

**`platforms`** drops only those platforms, in place:

```json
{ "provider": { "issuer": "https://identity.diverge.network", "subject": "ronald.provider" },
  "digest": "sha256:9f2c…", "platforms": ["linux/arm64"] }
```

- The image keeps its digest, and holds fewer platforms. It answers
  `dropped`, and the `platforms` left.
- It is done only where the whole image could be removed from the
  provider: where other agents own it, or it was there before, it is
  this tool's error and nothing is done.
- Every platform it holds, named, is the whole image.

## What an agent develops

An agent makes an agent or a standalone tool from an image it pushed,
in two steps: a **template**, which says what one is made from, and
then an **instance** of it, the agent or the tool itself. It then acts
on what it made. Only an agent calls these tools.

### Whose a thing is

Every tool here acts on what the calling agent **owns**, and on
nothing else:

- **What it made through this tool** is its own: an agent template, an
  agent, a standalone tool template, a standalone tool.
- **A dependency tool is its own where an agent it made declares it**,
  whenever and by whomever that tool was first started. A dependency
  tool that agents share may so be several agents' at once.
- **A database is its own where it is the database of something it
  owns.**
- **It does not own itself**, nor what its own image declares, nor a
  sandbox, nor anything else on the daemon. Three tools take the
  calling agent itself: `attach_standalone_tool_instance`,
  `detach_standalone_tool_instance` and `get_agent_instance_self`.
- **What is not its own is answered as though it were not there.**

The three `get_image_` tools are the exception: they are for any
image.

### How a thing is named

- **A template** is named by its id, a hash of what it says.
- **An agent or a standalone tool** is named by its `template`, the
  template's id, and its `index`, its number among the things of that
  template.
- **A dependency tool** is named by its `template` and its `owner`,
  the agent whose own it is, by that agent's `template` and `index`.
  `owner` is absent for one that agents share.

`exec`, `logs`, `start_usage_tracker`, the two request tools and the
database tools take any of the three, written as the daemon's own `logs` writes one:

```json
{ "type": "agent", "template": "…", "index": 0 }
{ "type": "standalone_tool", "template": "…", "index": 0 }
{ "type": "dependency_tool", "template": "…", "owner": { "template": "…", "index": 0 } }
```

Every list is paged with `after`, `before` and `count`, and answers
`more_before` and `more_after`.

### Templates

`create_agent_template`, `get_agent_template`, `list_agent_templates`
and `delete_agent_template`, and the same four of
`standalone_tool_template`.

- **A template says** its `image`, by digest; `extra_memory` and
  `extra_disk`, in bytes beyond the image's own; and `arguments`, as
  the image's schema says. A standalone tool template may say what it
  exposes.
- **Making one that is there already makes nothing new.** A template's
  id is a hash of what it says, so the same template is the same id.
  `created` says whether it was new. Either way it is the calling
  agent's from then, and two agents may own the same one.
- **One is deleted from the daemon only by its last owner, and only
  where this tool created it.** Otherwise only the calling agent's
  ownership ends, and the answer says why the template was left.
- **One that things were made from is not deleted while they are
  there.**

### Agents and standalone tools

`create_agent_instance`, `get_agent_instance`, `list_agent_instances`
and `delete_agent_instance`; the same four of
`standalone_tool_instance`; `attach_standalone_tool_instance` and
`detach_standalone_tool_instance`; `get_agent_instance_self` and
`get_tool_instance_developer`.

- **One is made from a template the calling agent owns**, and answers
  its `template`, its `index` and its `name`.
- **Every one has a name**, which no other on the daemon has: the one
  given, or one this tool makes up.
- **A making that died part way is cleaned up at the next list**: what
  was made of it is found by its name and deleted.
- **An agent is not deleted while it is in a run.** A standalone tool
  is detached from every agent first, and then deleted.
- **A standalone tool is attached to an agent the calling agent made,
  or to the calling agent itself**, and to no other; and detached from
  no other.
- **`get_agent_instance_self`** answers the calling agent as
  `get_agent_instance` answers one. **`get_tool_instance_developer`**
  answers this tool, whichever way the agent has it: `kind` is
  `standalone_tool` or `dependency_tool`.
- **A sandbox is not among them.** `list_sandboxes` lists sandboxes.

### Dependency tools

`get_dependency_tool` and `list_dependency_tools`. Nothing here makes
a dependency tool or deletes one: an agent's image declares it, the
daemon makes and runs it, and it goes when no agent declares it.

- **What an agent declares is what its last registration declared.**
  An agent that has never started has declared nothing yet, and so has
  no dependency tools.
- **A list with no `agent` lists each once.** A shared one is not
  repeated for each agent that declares it.
- **A list with an `agent`**, one the calling agent made, lists what
  that agent declares, the shared ones among them.

### `exec`

Runs one command in the container of something the calling agent
owns, named by `in`, and answers its result.

- **The command is `argv`, run as written**, with no shell between. A
  shell is asked for by name: `["sh", "-c", "…"]`.
- **`cwd`** is an absolute path, and **`env`** sets variables.
- **`timeout_seconds`** is the caller's to set. At the limit the
  command is cancelled and what it wrote is answered, with
  `timed_out`. Absent, the call waits for the command.
- **The answer** is `exit_code`, or `signal`, with `stdout` and
  `stderr` as text, each up to 1 MiB; `stdout_truncated` or
  `stderr_truncated` says one was cut.
- **A command that fails is no error of this tool.** One that never
  ran is.

The daemon has no request that restarts a container. A command that
ends the container's own program does: the program is the container's
first process.

### `api_request` and `frontend_request`

One HTTP request to the API, or to the frontend, of a tool the calling
agent owns, named by `tool`: a standalone tool or a dependency tool.

- **The request is written as curl would write it**: `method`, `path`,
  `headers`, and a body as `body`, text, or as `body_base64`.
- **The path is beneath the door it goes through**: `/api`, or
  `/frontend`.
- **`content-length` is set to the body's own length.**
- **The answer** is `status`, `headers`, and the body, as `body` where
  it is text and as `body_base64` where it is not, up to 1 MiB;
  `body_truncated` says it was cut.
- **A status is an answer, whatever it is.**
- **It is plain HTTP.** A WebSocket is not carried, and gRPC cannot
  be: the daemon carries a status, headers and a body, and no
  trailers.
- **The tool's program sees this Developer tool as who asks.**

### `logs`

The daemon's own `logs` request, member for member, without `watch`:
`of`, `logs_index_from`, `logs_index_to`, `created_from`,
`created_to`, `include` or `exclude`, `last` and `count`. `of` is
required. Nothing is cut here: `last` and `count` bound an answer.

### `message_agent_chat` and `message_agent_structured_decision`

One message to an agent the calling agent made. They send, and that is
all: the answer is `delivered`, or why the message was not. What the
agent then says and does is in its log.

### `get_image_info`, `get_image_readme` and `get_image_schema`

One read of an image's `/.diverge/DIVERGE.md`, by `digest`, answered
in three parts because two are long: the schema of its arguments, its
text, and everything else it states. They are for any image.

### Databases

`list_databases`, `query_database` and `delete_database`. Every
container reaches three Postgres databases, by `scope`: `instance`,
its own; `template`, the one every container of its template shares;
and `image`, the one every container of its image shares.

- **A database is named by `of`**, what it is a database of, **and
  `scope`.** One that several things share is the same database,
  whichever of them it is named by, and is listed once.
- **A shared dependency tool has no `instance` database.**
- **A database is there only once its program has opened it.** One
  never opened is listed with `made` false, and is neither queried nor
  deleted.
- **A query runs as the database's owner.** `sql` may be several
  statements, and has no parameters. Every value is answered as text,
  up to `max_rows` rows, 500 where absent, and 1 MiB of values;
  `truncated` says rows were dropped.
- **A query may name a `target`**: another database the calling agent
  owns, and a `table`. The result is then put into a new table of that
  name there, made from the query's own columns and types, and none of
  it is answered. A table of that name already there is an error, and
  nothing is done. This is how data is carried from one version's
  database to the next: the result is put beside the new tables, and a
  second query moves it into them.
- **A column of a type that is the source database's own**, an enum
  say, is cast in the query, as `kind::text`.
- **The daemon deletes what it lets be deleted**: a dependency tool's
  `template` database once no agent declares that tool, and an `image`
  database once no template uses that image. Every other goes with
  what it is of.

### Requests

`list_requests` and `answer_request`. A program asks a question of
accounts and of tools with the daemon's `requests`, and waits for one
answer. Something under development that asks one is answered here, by
the agent that develops it.

- **Only a request made of this tool is heard.** The daemon tells a
  request to whom it was made of. So the maker names this Developer
  tool among whom it asks: `get_tool_instance_developer` says what
  names it. A request made of a person alone is seen in its maker's
  log, and is not this tool's to answer.
- **Only a request whose maker the calling agent owns is its own**, to
  list or to answer.
- **Each call listens anew**, for up to 5 seconds, and answers what
  was pending then: the daemon keeps no list to read.
- **A request has one answer.**

### Usage trackers

`start_usage_tracker`, `stop_usage_tracker`, `get_usage_tracker`,
`list_usage_trackers` and `list_usage_samples`. The daemon answers how
much memory and disk a container is using at the instant it is asked,
and keeps nothing of it. A tracker asks again and again for a while,
keeps each answer, and is read back as statistics: an agent starts
one, runs what it is testing, and reads what that cost.

- **A tracker is of one thing the calling agent owns**, named by `of`,
  and is the agent's that started it.
- **It runs for `duration_seconds`**, at most 3600, and asks every
  `interval_seconds`, from 1 to 60, 5 where absent. Its agent stops it
  sooner.
- **One thing has one running tracker of an agent's.** Starting
  another stops the first. An agent has at most 16 running at once.
- **Asking is no use of the container.** It starts nothing, and keeps
  nothing from being stopped as idle. A container that is not running
  is a sample that says so, with no count: a lazy tool is counted only
  while it is up.
- **The statistics**, of `memory` and of `disk`, in bytes: `samples`,
  `min`, `max` and `max_at`, `mean`, `p50` and `p95`, `first` and
  `last`; `allotted`, what the thing may use, which is what its image
  asks for and what its template adds; and `peak_of_allotted`, the
  most counted as a part of that.
- **What is counted is the provider's measure.** Memory is what the
  provider counts the container as holding. Disk is what the container
  wrote to its own writable layer: not its image, and not a volume. A
  count the provider does not take is `unsupported`.
- **A thing that is gone ends its tracker**, which says why. What was
  kept is still read.
- **A tracker outlives this tool's container.** It is kept in the
  database, and one that was running when the container stopped goes
  on when it next starts, with no samples of the time between. While
  one runs, this tool holds a list open on the daemon, which keeps its
  own container from being stopped as idle.
- **An agent keeps its last 100 ended trackers.**

## The registry

An image is released into a **repository** at
`registry.diverge.network`, in the **namespace** of the account that
owns it, which is that account's username:
`registry.diverge.network/<username>/<name>`. These tools are what a
release needs before its first run. Publishing itself is a GitHub
workflow's.

Each names the **account** it acts as: by its username, as `ronald`
is, or as the identity tool's `list_accounts` names it,
`<issuer>.<id>`. It is an account the identity tool of this tool's
namespace keeps, and no other.

### `list_registry_accounts`

```json
{ "accounts": [
  { "account": "github.12345", "issuer": "github", "id": "12345", "username": "ronald", "added": 1796240000 }
], "more_before": false, "more_after": false }
```

The accounts the tools here may act as: the ones the identity tool of this tool's namespace keeps, asked
of it at each call. Sorted by `account`, a page at a time: `count`, 50
where absent, and `after` and `before`, each an `account`.

- **`account`** names it to those tools, and so does **`username`**,
  which is the namespace it owns at the registry.
- **A null `username`** is an account that has set none, and owns no
  namespace yet: the identity tool's `set_account_username` sets one.
- No token is ever answered.

### `list_registry_repositories`

```json
{ "account": "ronald", "sort_by": "updated", "page": 1 }
```

The repositories of the account's own namespace, read as the account,
so its private ones are among them. A page is ten.

- **`account`:** whose. Required.
- **`sort_by`:** what they are ordered by, the highest first:
  `created`, `updated`, `stars` or `pulls`. Required.
- **`page`:** which page, from 1. Absent, the first.

It answers `namespace`; `repositories`, each as the registry states
one, with its `name`, `is_private`, `type`, `star_count`,
`pull_count`, `latest_diverge_version`, `date_registered` and
`last_updated`; `count`, how many there are in all; `page`; and
`more_before` and `more_after`.

### `create_registry_repository`

```json
{ "account": "ronald", "name": "my-tool", "private": false }
```

- **`account`:** who makes the repository, and owns it. Required.
- **`name`:** the repository's name, in that account's own namespace.
  Required.
- **`private`:** whether only the account may read it. Absent,
  `false`: anyone may pull the image.

It answers `namespace`, `repository`, `private`, and `image`, the name
the image is published and pulled by. A repository of that name that
is there already is the registry's refusal, said as it said it.

### `set_registry_repository_visibility`

```json
{ "account": "ronald", "repository": "my-tool", "private": true }
```

It makes the repository private, for the account alone to read, or
public, for anyone to pull. All three are required: which way it goes
is always said. Nothing else of the repository changes, and it may be
changed back. It answers the repository, as the registry states it
now.

### `add_registry_publisher`

```json
{ "account": "ronald", "repository": "my-tool", "owner_id": 211886437, "repository_id": 1485319858 }
```

A **trusted publisher** is a GitHub repository whose workflow may
publish to the registry repository: GitHub Actions signs its run, the
registry reads who signed, and no secret is kept anywhere.

- **`account`** and **`repository`:** the registry repository, in that
  account's namespace. Both required.
- **`owner_id`** and **`repository_id`:** GitHub's own ids of the
  GitHub repository's owner, a user or an organization, and of the
  repository. Numbers, which never change where a name may. Both
  required. In a sandbox:

  ```text
  gh api repos/<owner>/<repo> --jq '.owner.id, .id'
  ```

- **`environment`:** a GitHub Actions environment. With one, only a
  job of that environment is let in. Absent, a job of any is.

It answers the publisher, with its `id`.

### The identity tool it asks

This tool keeps no account of the registry's. It asks
[Identity-Diverge-Network](https://diverge.network/registry/diverge/identity-diverge-network)
1.0.2, **the one made with this tool's own namespace**, and no other:
an identity tool keeps the accounts of one namespace, and this tool
has no name for another's. It is deployed as a dependency tool: an
agent that uses these tools declares it among its dependencies,
**exactly so**, with this tool's namespace:

```json
{
  "image": {
    "digest": "sha256:81082bcce52afb7c600f35787d576901d1ec6005eb3b2911f98a818cf695d682",
    "references": [{ "registry": "registry.diverge.network", "name": "diverge/identity-diverge-network" }]
  },
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": { "namespace": "my-team" }
}
```

The daemon names a dependency tool by the hash of its template. A
template that differs in anything but its `references`, in an extra
byte of memory, in a mount, or in its namespace, is another tool to
the daemon, and this tool does not find it.

The accounts are signed in there, with the identity tool's own
`add_account`, and given a username with `set_account_username`: an
account with no username owns no namespace at the registry.

## GitHub accounts

### `list_github_accounts`

It answers `accounts`, sorted by `login`, a page at a time:

```json
{ "accounts": [
  { "login": "octocat", "id": 583231, "scopes": ["gist", "read:org", "repo", "workflow"], "added": 1796240000 }
], "more_before": false, "more_after": false }
```

- **`login`** names the account: its name at GitHub, as it was when it
  last signed in here.
- **`id`** is its id at GitHub, which never changes.
- **`scopes`** is what its token may do.
- **`added`** is when it was signed in here, in seconds since 1970.
- No token is ever answered.

It takes three members, each optional: `count`, how many to answer at
most, 50 where absent; `after`, a `login`, for only what is after it;
and `before`, a `login`, which alone asks for the page that ends just
before it. `more_before` and `more_after` say whether there is more
either side.

### `add_github_account`

An account is signed in by a person, at GitHub's own page, with a
code. The tool has no page to show the code on, so it asks: it puts a
**request** to whoever is named, which says the page to open and the
code to enter.

```json
{
  "recipients": { "accounts": [{ "issuer": "https://identity.diverge.network", "subject": "ronald.admin" }] },
  "timeout_seconds": 300
}
```

- **`recipients`:** who is asked. Any of `accounts`, `account_tags`,
  `agents`, `agent_tags`, `standalone_tools`, `standalone_tool_tags`,
  `dependency_tools` and `dependency_tool_tags`, each a list, so more
  than one of each. The request goes to every one named. Absent, it
  goes to everyone the tool may ask.
- **`timeout_seconds`:** how long to wait for the sign-in. Absent, and
  at most, for as long as GitHub's code is good: about fifteen
  minutes.

Both are optional. What happens, in order:

1. The tool asks GitHub for a code.
2. It puts the request. One that would go to nobody ends the call
   there.
3. It waits for the sign-in itself, not for an answer to the request:
   nobody has to answer.
4. When the wait ends, however it ends, the request is withdrawn.
5. GitHub is asked whose the token is, and that account is kept, in
   place of what was kept of it before.

It answers `login`, `id` and `scopes`. A sign-in that is denied, or
that nobody makes in time, is the tool's error, and nothing is kept.

- **Whoever enters the code signs in their own account.** The request
  names none.
- **The sign-in is the GitHub CLI's.** GitHub names the application
  as GitHub CLI on its page, and the token is one `gh` and `git` use
  as it is. It may reach the account's repositories, organizations,
  gists and workflows: `repo`, `read:org`, `gist`, `workflow`.
- **A token does not expire.** It is good until its owner revokes it
  at GitHub.

### `remove_github_account`

```json
{ "login": "octocat" }
```

It answers `removed`, false where no such account was kept. The token
is deleted here and revoked nowhere: at GitHub it is good until its
owner revokes it there. It cannot be undone: the account is signed in
again to have it back.

## The API

For a sandbox, which asks this tool and no other.

```text
GET /api/github-accounts
```

### `GET /api/github-accounts`

```json
{ "namespace": "my-team", "accounts": [
  { "id": 583231, "login": "octocat", "token": "gho_…", "scopes": ["gist", "read:org", "repo", "workflow"] }
] }
```

- **It answers the tool's own namespace**, every account of it, sorted
  by `login`. The request names no namespace.
- **`token` is the account.** Whoever holds it can do what the account
  can, within its `scopes`.
- **The daemon decides who may ask**: whoever it grants `api` over
  this tool. A sandbox asks for exactly that, over the one tool it was
  made with.
- **The public is never answered**, nor a request that names no
  caller: `403`. A failure to read the accounts is `502`. Each is
  `{"error":…}`.

## What it keeps

The accounts, in the **image's** database, each under its namespace:
every Developer tool of this image made with the same namespace keeps,
and reaches, the same accounts. Each is kept with its token, which is
the account. Whoever may call this tool may list and remove every
account of its namespace, and whoever may use its API has their
tokens.

**The images its agents pushed**, in the same database: for each,
the agent that owns it, the provider it is on and its digest, with
what was last known of it; and, apart, which images this tool itself
brought onto a provider.

**What its agents made**, in the same database: for each agent
template, agent, standalone tool template and standalone tool, the
agent that owns it; and, apart, which templates this tool itself
created on the daemon.

**The usage trackers its agents started**, in the same database, each
with its samples.

- **A new release of this tool owns nothing.** The database is the
  image's, so a Developer tool of another digest has another, empty
  one. Images pushed through an older release stay on their providers,
  and what was made through it stays on the daemon, owned by nobody
  here.
- **Two agents, one digest, one provider, at the same instant can
  cross:** a push told the image is there already, just as its other
  owner's deletion removes it. The next `list_images` finds it gone.

## What it needs

128 MiB of memory and 256 MiB of disk, and the network: it reaches
GitHub and the registry.

Of the daemon:

- **To put a request to anyone:** the `request` action over accounts,
  over agents, over standalone tools and over dependency tools.
- **To make and delete sandboxes.** Everything it makes it tags
  `developer-sandbox`, and it asks for leave over what carries that
  tag and nothing else:
  - to make a standalone tool template and a standalone tool;
  - to put that one tag on one of either;
  - over the templates that carry it: `get` and `delete`;
  - over the tools that carry it: `get`, `list`, `attach`, `detach`
    and `delete`.
  - over the tools that carry it also `api`, which is how it has an
    image out of a sandbox.
- **To keep the images its agents push:** over images, on any
  provider, `push`, `get`, `delete` and `merge`; over providers,
  `list` and `get`.
- **To read and change the agents it is attached to**, `get` and
  `edit`: `edit` is what attaching a tool to an agent is.
- **To make what its agents develop, and to act on it.** A grant
  cannot say "what I made", so this tool puts one tag of its own on
  what it acts on, `developer-` and the first sixteen characters of
  its own template's id, and asks for leave over what carries that
  tag:
  - to make an agent template and an agent, beside the standalone
    tool template and the standalone tool it makes already;
  - **to put that one tag on any agent, any standalone tool, any
    template of either, any dependency tool and any database.** This
    is wide. What was just made has no tag to be reached by; and a
    dependency tool, or a database, this tool never made at all. So
    the leave is over any of them, and what stands between a caller
    and what is not its own is this tool's own check of
    [whose a thing is](#whose-a-thing-is), made before every tagging;
  - over the agent templates and the standalone tool templates that
    carry it: `get`, `arguments`, `list` and `delete`;
  - over the agents that carry it: `get`, `list`, `edit`, `delete`,
    `message`, `logs`, `exec` and `usage`;
  - over the standalone tools that carry it: `get`, `list`, `attach`,
    `detach`, `delete`, `exec`, `api`, `frontend`, `logs` and `usage`;
  - over the dependency tools that carry it: `get`, `list`,
    `arguments`, `exec`, `api`, `frontend`, `logs` and `usage`;
  - over the databases that carry it: `get`, `list`, `connect` and
    `delete`.
- **To read itself:** `get` over the standalone tool, or the
  dependency tool, that it is.
- **To read any image's document:** `read` over providers.
- **To use the API of the identity tool of its own namespace:** `api`
  over that one dependency tool, and no other.

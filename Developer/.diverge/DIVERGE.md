---
{
  "type": "tool",
  "name": "developer",
  "description": "A tool for developing Diverge tools and agents: sandboxes to build in, and what was built made, run, asked and read.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "Whose GitHub accounts the tool keeps, where it finds registry\naccounts, and whether what its agent makes may have full power.",
    "type": "object",
    "properties": {
      "namespace": {
        "description": "The namespace whose GitHub accounts this tool keeps: 1 to 64\nletters, digits, `-`, `_` and `.`. Two tools of one namespace\nshare its accounts; two of different ones share none.",
        "type": "string",
        "minLength": 1,
        "maxLength": 64,
        "pattern": "^[A-Za-z0-9._-]+$"
      },
      "identity_diverge_network": {
        "description": "The template id of the Identity-Diverge-Network tool whose\naccounts this tool publishes as at `registry.diverge.network`.\nAbsent, it reaches no registry account.",
        "type": [
          "string",
          "null"
        ],
        "pattern": "^[0-9a-f]{64}$"
      },
      "allow_admin": {
        "description": "Whether the agent may give what it makes the authorizer\n`\"admin\"`, or an authorizer tool that an agent made. Either lets\nan agent's own code do anything on the civilization. Absent,\n`false`.",
        "type": "boolean",
        "default": false
      }
    },
    "additionalProperties": false,
    "required": [
      "namespace"
    ]
  },
  "memory": 100663296,
  "disk": 268435456,
  "mode": "lazy",
  "scope": "instance",
  "authorizer": true,
  "api": true
}
---
# Developer

Lets an agent develop Diverge tools and agents by itself: write and
build one in a sandbox, run it on your civilization, test it, and set up its
release.

It has not been run against a live civilization yet.

## Before you start

- **A provider that runs containers and keeps images.** A sandbox is a
  container, and what an agent builds is pushed into the provider's
  image Store.
- **A person to sign in to GitHub**, once: the agent works at GitHub as
  that account.
- **To release to `registry.diverge.network`, the identity tool**,
  Identity-Diverge-Network, with an account signed in that has a
  username. Without it the agent can do everything but set up a
  release.

## Security

**An agent with this tool runs code of its own writing on your civilization,
as agents and tools.** What that code may do there is what the `authorizer`
of its template allows.

- **`allow_admin`** decides which authorizers the agent may give what it
  makes:

  | authorizer | without `allow_admin` | with it |
  |---|---|---|
  | `"none"`, which allows nothing | yes | yes |
  | an authorizer tool that no agent made, such as one you set up | yes | yes |
  | an authorizer tool an agent made with a Developer tool | no | yes |
  | `"admin"`, which allows everything | no | yes |

  With it on, the agent can give code it wrote full power over your
  civilization. Leave it off unless you would make the agent an
  administrator.
- **This tool's own `authorizer` judges each thing the agent makes.** Give it
  one that looks at what is asked. With `"admin"`, nothing is asked.
- **What an authorizer reads.** Each request says which agent it is for,
  and, where it makes, changes or reaches into something, the agent's own
  reason. A request to make a template also says where its image is from: the
  sandbox it was built in, the folder and the Containerfile. The reason
  is only the agent's word.
- **To review the code, an authorizer needs the sandbox.** Attach the
  sandbox's tool template, which the request names, to the agent that
  reviews: it then works in the same container, on the same files. **The
  image is what runs, and not the folder**: the folder may have changed since
  the build, so a careful reviewer looks at the image, or builds it again.
- **Whoever has a sandbox can use its GitHub accounts**, a reviewer too.

## Setting it up

### 1. Give the agent this tool

Make a tool template, and attach it to the agent, or list it in the `tools`
of an agent template:

```json
{
  "image": {"digest": "sha256:<this image's digest>",
            "references": [{"registry": "registry.diverge.network", "name": "diverge/developer"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"namespace": "my-team"},
  "authorizer": {"template": "<the tool template id of an authorizer tool>"}
}
```

- **`namespace`**, required: a name you choose for a set of GitHub accounts, 1 to
  64 letters, digits, `-`, `_` and `.`. Each agent has a Developer tool of its
  own, and every one made with the same namespace works as the same accounts.
- **`identity_diverge_network`**: the tool template id of your identity tool, to
  release to `registry.diverge.network`: see step 3. Without it the agent
  reaches no registry account.
- **`allow_admin`**: `true` or `false`, and `false` where absent: see
  [Security](#security).
- **`authorizer`**: it must allow the requests under
  [What it is allowed to do](#what-it-is-allowed-to-do).

### 2. Sign a GitHub account in

Have the agent call `add_github_account`. You are sent a request, which
the viewer shows, with a page at GitHub and a code. Open the page, enter the code, and approve. GitHub names
the application as GitHub CLI, and the sign-in reaches your
repositories, organizations, gists and workflows.

The request takes no answer: signing in at GitHub is the answer. It
is withdrawn when you have signed in, or after about fifteen minutes.

### 3. To release: name the identity tool

Make the tool template of Identity-Diverge-Network, as
[its page](https://diverge.network/registry/diverge/identity-diverge-network)
says, sign an account in there and give it a username. The username is
the namespace the agent's repositories go under at the registry. Its
image, version 1.0.8, is
`sha256:a7469a240153dc8ac7006fe4caa0502507da3709b587e018b1aa8fabc278d78f`,
at `registry.diverge.network` as `diverge/identity-diverge-network`.

Then name that template in this tool's arguments:

```json
{"namespace": "my-team", "identity_diverge_network": "<the identity tool's template id>"}
```

The identity tool must be there, on some agent. The agent that develops need not
have it.

## What an agent does with it

An agent sees each tool as `developer_<name>`.

The work goes like this. The agent deploys a sandbox and writes a
project in it, from a scaffold or from a repository it clones. It
builds the image there and pushes it to a provider. It makes a
template of the image, and then an agent of it, or gives an agent a
tool of it. It runs what it made, reads its log, and changes the
code. When it is right, the agent pushes the project to GitHub and
sets up its repository at the registry, and the project's own GitHub
workflow publishes the image.

| sandboxes | |
|---|---|
| `deploy_sandbox` | a sandbox of the agent's own, by a name it chooses, with the memory and disk it asks for |
| `list_sandboxes` | the agent's sandboxes |
| `delete_sandbox` | takes one from the agent and deletes it, with everything in it |

A sandbox is a tool the agent then has, with tools of its own:
`bash`, `build_image` and the rest, as
[its page](https://diverge.network/registry/diverge/developer-sandbox)
says. The agent sees them as `sandbox-<name>_<tool>`, so two sandboxes
are told apart by their names, and no two of one agent's sandboxes
have the same name. A sandbox has 128 MiB of memory and
1 GiB of disk unless more is asked for, and compiling or building an
image needs gigabytes of each.

| images | |
|---|---|
| `list_providers` | the providers an image can be pushed to, and the room each has |
| `push_image` | pushes an image from one provider to another, or from a sandbox that still has it. A sandbox's `build_image` pushes what it builds by itself |
| `list_images` | the images the agent pushed |
| `merge_images` | makes one image for several platforms out of one for each |
| `delete_image` | deletes an image the agent pushed |
| `get_image_info`, `get_image_readme`, `get_image_schema` | what any image says of itself, its page, and the schema of its arguments |

| templates, agents and tools | |
|---|---|
| `create_agent_template`, `get_agent_template`, `list_agent_templates`, `delete_agent_template` | the agent templates the agent made |
| `create_tool_template`, `get_tool_template`, `list_tool_templates`, `delete_tool_template` | the tool templates the agent made |
| `create_agent_instance`, `get_agent_instance`, `list_agent_instances`, `delete_agent_instance` | the agents it made from its agent templates |
| `add_tool` | gives a tool of a template it made to an agent it made, or to itself |
| `remove_tool` | takes one away again, and keeps it with its data |
| `delete_tool` | deletes a tool no agent has any more, with its data |
| `get_tool`, `list_tools` | the tools its agents have, and the ones it gave itself |
| `get_agent_instance_self`, `get_tool_developer` | the agent itself, and this tool, as the civilization has them |

| running what it made | |
|---|---|
| `message_agent_chat`, `message_agent_structured_decision` | messages an agent it made. What the agent then says is in its log |
| `exec` | runs a command in the container of an agent or a tool |
| `api_request`, `frontend_request` | sends a request to a tool's API or to its website |
| `logs` | the log of an agent or a tool |
| `list_databases`, `query_database`, `delete_database` | the Postgres databases of what it made: lists them, runs SQL in one, deletes one |
| `list_requests`, `wait_request`, `answer_request` | the questions that what it made asks of this tool, a wait for the next one (optionally from one maker, up to an hour), and an answer to one. A question that takes no answer is listed, and cannot be answered |
| `start_usage_tracker`, `stop_usage_tracker`, `get_usage_tracker`, `list_usage_trackers`, `list_usage_samples` | measures the memory and disk something uses, for up to an hour |

| GitHub and the registry | |
|---|---|
| `add_github_account` | asks a person to sign a GitHub account in |
| `list_github_accounts`, `remove_github_account` | the accounts kept, and forgetting one |
| `list_registry_accounts` | the accounts of the identity tool, and the namespace each owns at the registry |
| `list_registry_repositories`, `create_registry_repository`, `set_registry_repository_visibility` | a namespace's repositories at the registry |
| `add_registry_publisher` | names the GitHub repository whose workflow may publish to a repository |

- **An agent acts only on what is its own**: what it made through
  this tool, the tools of the agents it made, and the tools it gave
  itself with `add_tool`. Another agent's work is not listed to it.
  Of its own other tools, the ones you gave it, it reaches none.
- **A tool stays until it is deleted.** One taken from its last agent with
  `remove_tool` keeps its data, and is still the agent's to read, to run
  commands in and to delete.
- **To change, delete, message or reach into something, the agent must
  say why.**
- **An image is published by the project's GitHub workflow**, not
  from a sandbox. The scaffolds carry that workflow.

## What it is allowed to do

What its template's `authorizer` allows. It makes these requests, and gives a
justification with each:

| request | what for |
|---|---|
| `providers/list`, `providers/get` | to say where an image can be pushed, and whether one is still there |
| `images/push`, `images/merge`, `images/delete`, `images/get` | to push, join, delete and check the agent's images |
| `images/read` | to say what an image states of itself |
| `agents/templates/create`, `get`, `list`, `delete` | for the agent templates the agent makes |
| `tools/templates/create`, `get`, `list`, `delete` | for the tool templates the agent makes, and one for each sandbox |
| `agents/create`, `get`, `list`, `delete` | for the agents it makes, and to read what the agent itself has |
| `agents/attach`, `agents/detach` | to give and take a sandbox, and the tools of its templates |
| `tools/list`, `tools/delete` | to read the tools its agents have, and to delete one, or a sandbox |
| `agents/message` | to message an agent it made |
| `agents/exec`, `tools/exec` | to run a command in one, or in a tool of its |
| `tools/api`, `tools/frontend` | to ask a tool of its, a sandbox for an image, and the identity tool for its accounts |
| `logs/list` | to read the log of an agent or a tool of its |
| `agents/memory_usage`, `agents/disk_usage`, `tools/memory_usage`, `tools/disk_usage` | to measure what one uses |
| `postgres/compartments/list`, `get`, `connect`, `delete` | to list, query and delete their databases |
| `requests/create` | to ask a person to sign in to GitHub |
| `requests/list`, `requests/respond` | to hear and answer what its agents and tools ask of this tool |

- **What is refused is not asked again by itself**, and the agent is told
  what the authorizer said.
- **With `"none"`** the agent can do nothing but list the GitHub accounts.
- **It asks only about what its agent owns**, by its own records. The
  civilization does not hold it to that: with `"admin"`, only this tool does.

It reaches GitHub and `registry.diverge.network` over the network. Any agent
that has a Developer tool of the same namespace can list and remove
its GitHub accounts, and works as them.

**It is also an authorizer: of the sandboxes it deploys, and of nothing else.**
It lets a sandbox ask it for the GitHub accounts, and to push an image built
there, and refuses everything else. The push is then this tool's own request,
which its own `authorizer` judges. Do not name it the `authorizer` of anything yourself.

## What it keeps

- **The GitHub accounts**, each with its sign-in, until
  `remove_github_account` forgets one. Removing one here does not
  revoke it at GitHub: do that at GitHub, under the applications you
  authorized.
- **Whose each thing is**: the images, templates and agents each
  agent made, the tools it gave, and where each image was built.
- **The measurements** an agent asked for.

A new release of this tool starts empty. Sign the accounts in again.
What agents made through the older release stays on the civilization and on
its providers, and belongs to no agent here: delete it yourself.

**Deleting the agent deletes its sandboxes**, with everything in them. While
another agent has one, a reviewer say, the civilization refuses: detach it
there first.

Delete an agent's sandboxes before you take this tool from it. A
sandbox left behind stays on the agent, signed in to nothing.

## If it does not work

| what you see | why, and what to do |
|---|---|
| `add_github_account` says the request would go to nobody | nobody the agent named exists, or may be asked. Have it name you in `recipients`, and find the request in the viewer |
| the sign-in was not made in time | the code is good for about fifteen minutes. Have the agent call `add_github_account` again |
| a sandbox's `gh` is signed out | no account was signed in when the sandbox started. Sign one in, leave the sandbox unused until it stops, and have the agent use it again |
| a build is killed, or the sandbox stops | the sandbox is too small. Delete it and deploy one with more `extra_memory` and `extra_disk` |
| `list_providers` lists none | no provider the civilization is connected to keeps an image Store. Enable one on a provider |
| `deploy_sandbox` says the agent has a sandbox of that name already | an agent's sandboxes each have a name of their own. Delete that one, with the Developer tool that deployed it, or have the agent choose another name |
| `delete_sandbox` answers `retrying` | the agent is in the middle of a call into the sandbox, or another agent has it. It is deleted by itself once neither is so |
| something is refused | this tool's `authorizer` did not allow it. The answer says why, where the authorizer did |
| a sandbox deletion was refused | allow it, and have the agent call `delete_sandbox` again |
| an authorizer is not let through | the agent named `"admin"`, or an authorizer an agent made, and `allow_admin` is off: see [Security](#security) |
| a registry tool says there is no identity tool | `identity_diverge_network` is not in this tool's arguments, or no agent has a tool of the template it names |
| a tool will not be removed | the agent's own template lists it. Make the agent from another template |
| a registry tool says the account has no username | give the account a username with the identity tool's `set_account_username` |
| `add_tool` says the agent has a tool of that template already | you gave the agent that tool yourself. The agent tests its own build of it on an agent it makes instead |

## Source

[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer)

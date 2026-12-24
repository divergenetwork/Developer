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

Lets an agent develop Diverge tools and agents by itself: write and
build one in a sandbox, run it on your civilization, test it, and set up its
release.

It has not been run against a Diverge 1.0.5 civilization yet.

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

## Setting it up

### 1. Give the agent this tool

```bash
diverge run tools templates create '{
  "image": {"digest": "sha256:<this image's digest>",
            "references": [{"registry": "registry.diverge.network", "name": "diverge/developer"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"namespace": "my-team"}
}'
# {"created":"<tool template id>"}
diverge run agents edit '{"agent":{"name":"<agent>"},"patch":[{"op":"add","path":"/tools/<tool template id>","value":{}}]}'
```

`namespace` is the one argument, and it is required: 1 to 64 letters,
digits, `-`, `_` and `.`. It names a set of GitHub accounts. Each
agent has a Developer tool of its own, and every one made with the
same namespace works as the same accounts.

### 2. Sign a GitHub account in

Have the agent call `add_github_account`. You are sent a request, in
the viewer or in `diverge run requests list`, with a page at GitHub
and a code. Open the page, enter the code, and approve. GitHub names
the application as GitHub CLI, and the sign-in reaches your
repositories, organizations, gists and workflows.

The request takes no answer: signing in at GitHub is the answer. It
is withdrawn when you have signed in, or after about fifteen minutes.

### 3. To release: give the agent the identity tool, of the same namespace

```bash
diverge run tools templates create '{
  "image": {"digest": "sha256:0596aa3fd9d1d62392cb7fa37977d279c59598f3c261a1ca5f4eed52b4567d72",
            "references": [{"registry": "registry.diverge.network", "name": "diverge/identity-diverge-network"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"namespace": "my-team"}
}'
# {"created":"<identity tool template id>"}
diverge run agents edit '{"agent":{"name":"<agent>"},"patch":[{"op":"add","path":"/tools/<identity tool template id>","value":{}}]}'
```

- **Copy the template as it is**, with the same `namespace` as step 1,
  and add nothing. This tool finds its identity tool by that template:
  one that differs is another tool, which it does not find.
- **Sign an account in there, and give it a username**, as the
  identity tool's page says. The username is the namespace the agent's
  repositories go under at the registry.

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
| `delete_sandbox` | deletes one, with everything in it |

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
| `push_image` | pushes an image built in a sandbox onto a provider |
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
| `remove_tool` | takes one away again |
| `get_tool`, `list_tools` | the tools its agents have, and the ones it gave itself |
| `get_agent_instance_self`, `get_tool_developer` | the agent itself, and this tool, as the civilization has them |

| running what it made | |
|---|---|
| `message_agent_chat`, `message_agent_structured_decision` | messages an agent it made, and answers what the agent said |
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
- **A tool is there while an agent has it.** A tool taken from its
  last agent with `remove_tool` is gone at once, with what it kept.
- **An image is published by the project's GitHub workflow**, not
  from a sandbox. The scaffolds carry that workflow.

## What it is allowed to do

- **Make agent templates, agents and tool templates**, and give tools
  of the templates it made to the agents it made and to the agent
  that has it. It gives nothing to any other agent.
- **Act on what it made**: read, message and delete those agents, run
  commands in them and in their tools, use those tools' APIs and
  websites, read their logs, and read, change and delete their
  databases.
- **Put two tags on anything**: `developer-sandbox`, and `developer-`
  followed by the first sixteen characters of its own template's id.
  The tags are how it reaches what it made, and it acts on nothing
  that does not carry one. It may put them on any agent, tool,
  template or database, and puts them only on what the calling agent
  owns.
- **Push, merge and delete images** on any provider, and list the
  providers.
- **Put a request to any account, agent or tool**, which is how it
  asks for the GitHub sign-in.
- **Use the API of the identity tool of its namespace.**
- **Reach GitHub and the registry** over the network.

What that gives the agent: it runs code of its own writing on your
providers, as agents and tools it makes, and it works at GitHub as the
accounts signed in. Any agent that has a Developer tool of the same
namespace can list and remove those accounts, and works as them.

## What it keeps

- **The GitHub accounts**, each with its sign-in, until
  `remove_github_account` forgets one. Removing one here does not
  revoke it at GitHub: do that at GitHub, under the applications you
  authorized.
- **Whose each thing is**: the images, templates and agents each
  agent made, and the tools it gave itself.
- **The measurements** an agent asked for.

A new release of this tool starts empty. Sign the accounts in again.
What agents made through the older release stays on the civilization and on
its providers, and belongs to no agent here: delete it with the
`diverge` CLI.

Delete an agent's sandboxes before you take this tool from it. A
sandbox left behind stays on the agent, signed in to nothing.

## If it does not work

| what you see | why, and what to do |
|---|---|
| `add_github_account` says the request would go to nobody | nobody the agent named exists, or may be asked. Name yourself in `recipients`, and find the request in the viewer or with `diverge run requests list` |
| the sign-in was not made in time | the code is good for about fifteen minutes. Have the agent call `add_github_account` again |
| a sandbox's `gh` is signed out | no account was signed in when the sandbox started. Sign one in, leave the sandbox unused until it stops, and have the agent use it again |
| a build is killed, or the sandbox stops | the sandbox is too small. Delete it and deploy one with more `extra_memory` and `extra_disk` |
| `list_providers` lists none | no provider the civilization is connected to keeps an image Store. Enable one with `diverge provider images enable` |
| `deploy_sandbox` says the agent has a sandbox of that name already | an agent's sandboxes each have a name of their own. Delete that one, with the Developer tool that deployed it, or have the agent choose another name |
| `delete_sandbox` answers `retrying` | the agent is in the middle of a call into the sandbox. It is deleted by itself once that call is answered |
| a registry tool says there is no identity tool | no agent has the identity tool of this namespace, or its template differs from step 3. Make it exactly as step 3 says |
| a registry tool says the account has no username | give the account a username with the identity tool's `set_account_username` |
| `add_tool` says the agent has a tool of that template already | you gave the agent that tool yourself. The agent tests its own build of it on an agent it makes instead |

## Source

[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer)

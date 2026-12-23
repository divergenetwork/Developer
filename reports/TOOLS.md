# The toolset

The tools an agent needs to develop and fully test every repository in
[this folder](README.md), given that it also has
[Puppeteer](https://github.com/divergenetwork/Puppeteer).

**This is a proposal, not what Developer does today.** Each tool below is
marked `exists`, `changed` or `new`. Nothing marked `new` or `changed` is
built. The last section records how the toolset was checked against each
repository, and what was changed because of it.

## What is assumed

The developing agent has three things:

1. **Developer**, a standalone tool attached to it: the tools on this
   page. It is not declared as a dependency: `deploy_sandbox` refuses
   then, and a sandbox reaches Developer as a standalone tool.
2. **A sandbox**, which Developer deploys for it: a container with bash,
   git, gh and buildah, where the source is edited and images are built.
3. **Puppeteer** 1.0.0, declared among its dependencies: its 21 tools,
   unchanged.

Containers reach the internet, as they do on a provider today.

"Fully tested" means every behaviour of every image in a repository is
exercised from a built image running in Diverge, and its result is read
back by the agent. A step may be a person's only where it is a person's
by nature: a credential only they hold, a sign-in to a vendor, a payment.

## Who does what

| Part | What it is for |
|---|---|
| The sandbox | Source, unit tests, builds, and fixtures. It ends at a digest pushed to a provider. |
| Developer | Whatever is **under test**: it deploys it, talks to it, reads it, and deletes it. |
| Puppets | Every agent that is **not** under test and needs no image of its own: the driver that declares a dependency tool and calls it, the agent a message is sent to, the voter, the second agent. |
| Fixtures | What a puppet cannot play: see [Fixtures](#fixtures). |

A puppet replaces the scripted driver agent the first reports asked for.
The developing agent's own model is the script: it has a puppet call a
tool, reads the answer, and decides the next call.

## The tools

### In the sandbox

| Tool | Status | What it does |
|---|---|---|
| `bash` | exists | Runs a command on a numbered channel that keeps its directory and environment. |
| `deploy_scaffold` | exists | Starts a project from a scaffold: a tool or an agent that works as it is. |
| `persist_path`, `list_persisted_paths`, `delete_persisted_path` | exists | Keeps a directory across restarts of the sandbox. |
| `build_image` | exists | Builds an image from a Containerfile, with `build_args`, and answers its digest. |
| `run_in_image` | new | Runs a command in the files of any image, a base image or one built here, with directories of the sandbox mounted. It is how unit tests, a compile check and `--schema` are run: the sandbox has no toolchain, and no Containerfile here has a test stage. It is no container of its own: the command shares the sandbox's network. An image with a toolchain is large, and is asked for with `extra_disk` at `deploy_sandbox`. `timeout_seconds` is required. |
| `list_images` | exists | Lists what was built, a page at a time. |
| `image_cache_size`, `clear_image_cache` | exists | Measures and empties the build cache. |
| `buildah_version`, `buildah_info` | exists | What buildah is there. |

**The sandbox pushes and publishes nothing.** Pushing is Developer's,
below, and an image is published by its repository's GitHub workflow.
The sandbox serves an API to the Developer tool it was made with,
which is how that tool has an image out of it (exists).

**The sandbox's image becomes eager** (changed), so that it runs for as
long as it is attached to its agent. Today it is lazy, and is stopped
once nothing has used it for the civilization's idle time, ten seconds by
default: it loses its clone and its build cache with it. An eager
sandbox holds its memory until it is deleted. `persist_path` is still
what carries work across a restart.

### In Developer: sandboxes, accounts, registry

| Tool | Status |
|---|---|
| `deploy_sandbox`, `list_sandboxes`, `delete_sandbox` | changed. `deploy_sandbox` takes `provider`, so a sandbox image under test is deployed where it was pushed. All three go by a tag that is this Developer's own: rule 6. `deploy_sandbox` has no image to deploy until the sandbox is released. |
| `add_github_account`, `list_github_accounts`, `remove_github_account` | exists |
| `list_registry_accounts`, `list_registry_repositories`, `create_registry_repository`, `set_registry_repository_visibility`, `add_registry_publisher` | exists |
| `delete_registry_repository` | new: deletes a repository a test made at the registry. |
| `whoami` | new: Developer's own `template` and `index`, the calling agent's, and Developer's tags. They are what an image under test is given where it names who to ask or which Developer to use. |

### In Developer: images (all exist)

Developer pushes, and so knows whose each image is: **an agent owns an
image on a provider where it pushed it there through Developer.**

| Tool | What it does |
|---|---|
| `list_providers` | The providers an image can be pushed to, each as the `issuer` and `subject` that `push_image` takes. |
| `push_image` | Pushes an image to a provider and keeps it as the calling agent's. Its `source` is a sandbox the agent deployed, by name and the digest a build answered, or another provider where the agent owns the image. It answers the digest the image is held under: that one, and not `build_image`'s, is what is deployed and what is pinned in another image's source. |
| `list_images` | The calling agent's images, each asked of its provider as it is listed: accessible, pending, or inaccessible with why. One that is gone is forgotten then. |
| `merge_images` | One image of the platforms of several the agent owns. One entry that takes some of an image's platforms splits them off. |
| `delete_image` | Deletes an image the agent owns, or drops platforms from it. It leaves a provider only where the agent is its last owner and Developer brought it there. |

### In Developer: what is under test (all new)

A **target** is one of:
- an agent, `{"agent": {template, index}}`;
- a standalone tool, `{"tool": {template, index}}`;
- a dependency tool, `{"dependency": {"template": <its id>, "owner": "template"}}`
  for a shared one, or with `"owner": {template, index}` for one agent's
  own.

A target is **the caller's own** where any of these is so:
1. the caller deployed it here;
2. its image is one the caller owns: one it pushed through Developer,
   from a sandbox of its own;
3. an agent that is the caller's own declares it as a dependency;
4. something that is the caller's own created it, as the civilization records;
5. it was the caller's own before, by any of these: Developer's tag
   stays on it.

**A puppet of the Puppeteer in use is not the caller's own.** Puppeteer
made it, for whichever agent asked. It is read through Puppeteer. A tool of a released image
that only a puppet declares is not the caller's own either: it is read
through what its tools answer, or made the caller's own by one agent the
caller deployed that declares it too.

A deployment stays until it is deleted, whatever becomes of the
conversation that made it.

| Tool | What it does |
|---|---|
| `describe_providers` | The providers, each as `issuer` and `subject`, with what it offers: whether it exposes tools to the internet, the memory and disk a container may have, the registries it pulls from, and whether a given image digest is in its Store. |
| `read_image_document` | An image's `DIVERGE.md`, by digest and optionally `references` to a public registry: its type, mode, scope, arguments' schema, memory and disk. |
| `dependency_template_id` | The id of a dependency template, computed from the template as it would be declared: image digest, extras, arguments, provider, mounts and exposures, and not the image's references. It is how a dependency tool is named as a target. |
| `deploy_agent` | Makes an agent from an image: `image` (a digest, and optionally `references`, for one that is only in a public registry), `arguments`, `extra_memory`, `extra_disk`, and optionally `provider` and `name`. Answers `template` and `index`. An agent whose image is eager starts at once. |
| `deploy_tool` | Makes a standalone tool from an image, the same way, with optionally `expose`, and attaches it to the agents in `attach_to`: any agent the caller names but itself, a puppet among them. |
| `attach_tool`, `detach_tool` | Attaches a standalone tool that is the caller's own to one more agent the caller names, or detaches it. |
| `list_deployments` | Everything the caller deployed here, and everything those created, found by who the civilization says created it: each with whether its container is up and whether it is in a run. |
| `get_deployment` | Any target that is the caller's own, in full: whether it is up and in a run; the last error in its log; its arguments; its memory and disk in use; the agents attached to it; the permissions it registered with; its exposures, each with its public URL or why it is closed; and, for an agent, the dependency tools the civilization keeps for it, each by its id with the same. |
| `restart_deployment` | Ends the container of a target that is the caller's own, so that its next start is seen. See [Restarts](#restarts) for what it can do today. `timeout_seconds` is required. |
| `delete_deployment` | Deletes a target that is the caller's own: a tool is detached first, and an agent's or a standalone tool's template goes with the last of it, with that template's database. With `created: true`, what it created is deleted first. An agent's own dependency tool goes with it, database and all. The database of a dependency template it declared stays, until `delete_database`. |
| `list_databases` | The databases of targets that are the caller's own: an image's, a template's, a dependency template's, an instance's. |
| `query_database` | Runs one SQL statement in one of them, as its owner, and answers the rows. It is how a row is aged so that a rule about time is seen, how a row is planted, and how what a program kept is read. `timeout_seconds` is required. |
| `delete_database` | Deletes an image's or a dependency template's database, once nothing that uses it is left. |

### In Developer: talking to what is under test (all new)

| Tool | What it does |
|---|---|
| `message_agent` | Sends any agent a chat message: `content`, as blocks, or `text`. With `wait`, true by default, it answers the part of the agent's log that is the message's, from the message said back to the run's end. `timeout_seconds` is required: when it runs out the answer is `timed_out`, true, with what came so far, and the message stays sent. A message that reached no run is answered with why: `no_chat`, `unsupported_modalities`, `dropped`, or the error. A puppet is messaged with `wait` false: it says nothing back until it is read. |
| `ask_structured_decision` | Sends any agent a structured decision: `content` and `questions`. It has `wait` and `timeout_seconds` as `message_agent` has. Waited for, it answers the agent's `answers` and that part of its log, or why none came: `no_structured_decisions` among them. Not waited for, the answer is read later with `read_log`: that is how a decision is put to an agent that asks puppets, which the caller must work while it runs. |
| `read_log` | The log of a target that is the caller's own. `after`, `last` and `types` choose the entries. `wait_for`, with `timeout_seconds`, waits until an entry of a given type, or containing given text, has come: `undeployed` is how a stop is waited for. A log is the civilization's record: starts and stops, errors, what was said, tool calls with their arguments, and the requests the program made of the civilization, each with whether it was allowed. **It is not what the program printed.** |
| `exec` | Runs a command in the container of a target that is the caller's own, and answers its exit status, output and error output. It starts a container that is down. `timeout_seconds` is required. |
| `fetch` | One HTTP request to a tool that is the caller's own. `surface` is `api` or `frontend`, through the civilization, where the tool sees Developer, a tool, as its caller; or `public`, through the internet to the tool's exposure, where it sees the public. `method`, `path` (the program's own, as `/api/ping`, on every surface), `headers`, `body`. It follows no redirect. `timeout_seconds` is required, and a body still open then is answered as far as it came, and the request let go. `upgrade`, true, asks for a WebSocket, and answers whether it was given and the first messages. `answer` is `full`, `shape` (every string as its length, for an answer that carries a credential) or `status`. |

### In Developer: people and requests (all new)

| Tool | What it does |
|---|---|
| `ask_person` | Puts a question, as a Diverge request, to whom `to` names: accounts, a tag of accounts, or a tool. It answers what was written and who answered. It waits for as long as that takes. It is how a key, a sign-in or a step in a vendor's app is asked of a person. Naming a tool is how the `ask_person` of a Developer under test is answered, by the Developer in use. |
| `list_requests` | The requests made **of this Developer tool**: each with who made it, its content, and whether it is pending, answered by Developer, or withdrawn. Developer hears them while it listens: during any call of this group, for `listen_seconds` where `list_requests` is given it, and for as long as an `answer_next_request` waits. One made while it was not listening is heard when it next does. One it heard before and is not told of again, a moment into a new listening, was withdrawn, or answered by another. An image under test puts its request here where it names Developer among whom it asks, in its arguments or in the call that makes it: `whoami` gives the reference. A request made of somebody else is seen in its maker's log, with its content, and not here. |
| `answer_request` | Answers a pending one, as Developer: the maker is told a tool answered. |
| `answer_next_request` | Says now what the next request made of Developer, by a given target, is to be answered with. It answers at once, and Developer goes on listening for that request for `timeout_seconds`, which is required. It is for a request that lives only while a tool call waits on it, which the caller cannot answer in between: the caller says the answer first, and makes the call after. |

## Rules

1. **Messaging, and attaching one of the caller's own tools, reach any
   agent the caller names.** Everything else reaches only a target that
   is the caller's own.
2. **Every wait has a limit the caller states.** `ask_person` is the one
   exception. When a limit runs out, what was sent stays sent: a message,
   a decision. What Developer was itself running is let go: a command, an
   HTTP request, a statement.
3. **Nothing here calls another tool's MCP tools.** A tool under test is
   called by a puppet, with Puppeteer's `call_tool`.
4. **A credential under test is not kept secret.** The civilization logs every
   tool call with its arguments. So a key that is put into a keyring
   through its tool is in that keyring's log, in the puppet's, in
   Puppeteer's, and in the developing agent's own, whoever put it there.
   A person is asked for a key **made for the test**, with a small limit,
   and revokes it after. A token of a plan has no limit of its own: it is
   revoked after. `fetch` answers with `shape` where an answer would
   carry one.
5. **Tests act on what is real.** An image whose source names a real
   service acts on it: the registry, the identity service, a vendor. A
   test uses an account, a namespace and repositories made for tests, and
   deletes what it made. A release from a repository whose source names
   its namespace is a real release.
6. **Developer's tags are its own**: each carries Developer's template
   id, so a Developer under test has no leave over the sandboxes of the
   one in use.
7. **A dependency another image pins is declared exactly as pinned**:
   the same digest, extras and arguments, and no provider, mount or
   exposure it does not have there. A template
   that differs in any of them is another tool. Where there are several
   providers, the image is pushed to each.

## Fixtures

A puppet is an agent of the puppet's image, has no name, and makes only
MCP exchanges. Where the thing under test needs more of its caller, the
caller is a **fixture**: a small image made from a scaffold in the
sandbox, built, pushed and deployed as anything else is.

| What is needed | The fixture |
|---|---|
| A tool that serves only agents of one image, or by what their template's arguments say, as a keyring does | An agent whose own digest is given to that tool as the image, which takes the same arguments the real one does, and which calls the tool's API routes and MCP tools as it is told. |
| An agent that answers a structured decision wrongly | An agent that answers what it is told to, unchecked. A puppet's answers are held to the questions. |
| A tool that serves MCP resources | The scaffold tool, with a resource added. |
| A caller that is a tool | A tool whose arguments name the standalone tool to call, and which asks for leave to connect to it at its own registration. |
| A peer that speaks a protocol wrongly | An agent that declares the tool under test, asks for leave to reach its API as the real peer does, and speaks as it is told to. Where the tool admits only what it has on record, `query_database` plants the record. |
| A named agent | `deploy_agent` with `name`. |

## Restarts

The civilization has no request that ends a container and keeps its record,
and a command run beside a program cannot end it. So `restart_deployment`
does what can be done:

| The target | What it does |
|---|---|
| Lazy, and nothing holds it | Waits for it to stop: `undeployed` in its log. Its next use starts it. |
| Lazy, and it does not stop | Answers what Developer can see of what holds it: whether it, or an agent it serves, is in a run, and the requests it made of the civilization since it started. The caller ends those first: a puppet's run with `end_run`. |
| An eager standalone tool | Detaches it from every agent and every template, waits for it to stop, and attaches it again. |
| A shared dependency tool of an agent the caller deployed | Deletes that agent, which is refused while it is in a run, waits for the tool to stop, and deploys the agent again with the same arguments. The tool is the same one, with its template's database. It stops only where no other agent declares it. The agent comes back under a new index, with a new database of its own. |
| A dependency tool that is one agent's own | The same, but it is no restart: the tool goes with its agent, and the new agent's is a new one, with only its template's and its image's databases kept. |
| An eager agent, and anything that is to stop **while** it is held | Not possible today. See below. |

A puppet is restarted with Puppeteer's `kill_puppet`: its program ends
itself.

## What Diverge must gain

Two things the toolset cannot give by itself. Each is a change to
Diverge.

1. **A request that ends a container's run and keeps its record.** Then
   `restart_deployment` does the same thing to every target. Without it,
   these are not tested: an eager agent's restart; a tool that loses or
   keeps something when it stops with work in progress; a stream that is
   cut and dialled again.
2. **What a program printed, kept where its log is.** Without it, a
   program that fails with a word on its error output is developed
   blind, and a rule about what is never printed is not tested.

## What Developer must be allowed to do

| For | Grant |
|---|---|
| deploying | make agent templates, agents, standalone tool templates and standalone tools |
| knowing whose a thing is | get and list **any** agent, standalone tool and dependency tool, and get their templates: each answers its image and who created it |
| reaching a target that is the caller's own | put Developer's first tag, and no other, on **any** agent, standalone tool, dependency tool and template, and take it off; then, over what carries it: edit, delete, logs, exec and usage of agents; the same with attach, detach, api and frontend of standalone tools; logs, exec, api, frontend, arguments and usage of dependency tools; get, arguments and delete of templates; attach of agent templates |
| `message_agent`, `ask_structured_decision`, `attach_to` | put Developer's second tag on **any** agent; then message and edit over what carries it, and nothing else |
| `describe_providers`, `read_image_document` | list and read providers; get images |
| the three database tools | list, get, connect to and delete **any** Postgres compartment |
| `ask_person` | make requests of accounts and of tools (held today). Listening needs no grant. |

Three of these are wide: a tool that may see anything, tag anything, and
connect to any database. What narrows them is Developer's own rule 1,
and the tag it leaves on what it touched.

## How each kind of thing is tested

**A dependency tool** (Messenger, the Vote tool, a keyring, the identity
tool). Build and push it. `create_puppet` with the tool's template among
`dependencies`. `start_autonomous_run` for an eager puppet, or
`message_agent` with `wait` false for a lazy one, then `list_tools` and
`call_tool` as the puppet. `dependency_template_id` names the tool to
`read_log` and `get_deployment`. Two puppets that declare the same
template share one tool, where its scope is `template`. A tool is held
up while a puppet that declares it is in a run: `end_run` lets it go.

**A tool that messages agents.** The puppet is the agent that is
messaged: what arrives is in its queue, read with `read_messages`.

**An agent.** `deploy_agent`, `message_agent` or
`ask_structured_decision`, and the answer is the log that comes back.

**An agent that asks other agents.** The others are puppets, named in
the arguments of the agent under test by their `template` and `index`.
The decision is put with `wait` false. What it asks arrives in the
puppets' queues: each is read with `read_messages`, which is also what
has the puppet say it back, then answered with `send_text_content` or
`send_structured_decision`, and ended with `end_run`. The agent's own
answer is read with `read_log`.

**A standalone tool.** `deploy_tool` with a puppet in `attach_to`, and
the puppet calls it.

**An API or a frontend.** `fetch`. Where the API serves only a
particular caller, that caller is a fixture.

**The public.** An exposure: `deploy_tool` with `expose`, or the one an
agent under test declares for its dependency tool, on a provider that
offers it. Then `fetch` with `surface` `public`. The URL is in
`get_deployment`.

**A rule about time.** Where the time is in a row, `query_database` ages
the row. Where it is a clock in the program's memory, it is waited out.

**A request the thing under test makes.** It names Developer among whom
it asks, and the request is in `list_requests`.

**A step that is a person's.** `ask_person`, and the test goes on when
they answer.

**The released images.** Once the repository's workflow has published
them: `deploy_agent` and `deploy_tool` with `references`, and
`create_puppet` with `references` in the dependency. A release is built
for every platform and has other digests than the ones tested from the
sandbox: the published digest is read from the workflow's run, with
`gh`, before it is pinned in another image's source.

## What no toolset here does

- **Sign in to a vendor for a person**, or pay for a plan. A rebuilt
  image is a new image, with a new and empty database: the old one stays
  until it is deleted. So a person signs in again after each rebuild of
  the image that holds the sign-in, and of any image whose digest is that
  one's argument.
- **Make a vendor fail on demand**: a spent plan, a limit reached, a
  network that is cut. Those are tested against fixed answers, with
  `run_in_image`. Nor is what an image sends its vendor seen.
- **Be a caller the civilization cannot produce**: a tool or a person calling a
  dependency tool's MCP tools; an account calling a tool, or using its
  frontend in a browser.
- **Reach what the civilization stops first**: a request it refuses before the
  program sees it, a second registration.
- **Make the civilization or a provider fail**: a connection to the civilization
  found dead, a refusal of something the program was granted, a failure
  the source says cannot happen; a provider that is disconnected,
  disabled, without a Store, or full.
- **Read a released tool that only a puppet declares**, beyond what its
  tools answer, or delete its database.
- **Test a relay**, which needs a second civilization.
- **Undo what a test did outside Diverge**: a username taken for good at
  the identity service, an identity signed in on the civilization's host, a
  GitHub repository.
- **Build for another platform** than the sandbox's own. A release goes
  through the repository's GitHub workflow, which `gh workflow run`
  starts from the sandbox.

## How this was checked

Each round, one reader per group of repositories read the source again
and walked through developing and testing every image with only these
tools and Puppeteer's, and one more held every proposed tool to the
civilization's API.

| Round | Result | What changed because of it |
|---|---|---|
| 1 | Messenger passed with conditions; every other repository failed on some step; three tools could not be built as written. | Developer is a standalone tool. `run_in_image` replaces a build stage. `whoami`, `query_database`, `answer_next_request`, `delete_registry_repository`. `fetch` gained `public`, `upgrade`, a time limit and `shape`. `deploy_*` gained `references`, `name`, `expose`. `get_deployment` reaches any own target and answers exposures and permissions. `list_requests` hears only what is made of Developer. Fixtures. Restarts split by what the civilization can do. The grant is by tag. Secrets are said not to be secret. |
| 2 | Messenger, Python-Agent, the three model agents and the Grok Bot passed. Developer, the network tools, Objective-Superintelligence and Puppeteer failed narrowly. Two claims could not be built as written. | A dependency is never given a provider: rule 7. A puppet is said not to be the caller's own, and what was own stays own. `delete_deployment` reaches any own target. `ask_person` may name a tool. Developer listens only while it is asked to. `deploy_sandbox` takes a provider. The restart of an agent's dependency tool. A second tag for messaging. Grants to see anything and who created it. More fixtures, and more said under what no toolset does. |
| 3 | The network tools, Objective-Superintelligence and Puppeteer passed. Developer failed by one behaviour that was neither tested nor listed. Two claims about restarts were wrong. | A provider that cannot take a push is listed as not testable. The restart of an agent's dependency tool says what is kept and what is new. A sandbox is not restarted by its own `bash`. `answer_next_request` answers at once; `list_requests` has `listen_seconds`. |
| 4 | All ten repositories that have source pass, each confirmed against this text, and every tool is buildable as written. Demo and Sorcerer have no source to check. | Nothing. The reports were written from this version. |

After round 4, the image tools were built: `push_image`,
`list_providers`, `list_images`, `merge_images` and `delete_image` are
Developer's, and the sandbox's own `push_image`, `list_providers` and
`publish_image` are gone. That was not checked by the readers above.

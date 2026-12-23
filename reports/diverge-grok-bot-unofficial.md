# diverge-grok-bot-unofficial

**Verdict:** PASS against [`TOOLS.md`](TOOLS.md). An agent with this toolset can build both
images, run their unit tests and test every behaviour that Diverge lets anything reach; Puppeteer
is not needed here. A person signs in to the vendor, makes the Bot, pastes it one instruction and
decides what the vendor's app asks. What is left over is listed in `TOOLS.md`, and named below.

Nothing was run. This is from reading the source on 2026-12-09.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `grok-bot-unofficial-agent` 1.0.2 | agent, eager; chat, text only | `account_name`, `bot_name`, `provider`, `requests`; optional `dependencies` | 256 MiB / 1 GiB |
| `grok-bot-unofficial-tool` 1.0.1 | tool, lazy, `template`; frontend and API | `account_name`, `agent` (the agent gives both) | 2 GiB / 4 GiB |

- The agent pins the tool by digest, `TOOL_DIGEST` in `grok-bot-unofficial-agent/src/register.rs`.
- The agent declares the tool with its API exposed on the provider its `provider` argument names.
  With no such provider the agent is not registered.
- The tool's `agent` argument is the agent's own digest. The tool serves agents of that image only.
  So a rebuild of either image is a new tool, with a new database and a new public URL.
- The tool installs the vendor's app at each start, from the vendor or from a copy in its database.
  Its frontend is a desktop with that app. Its database keeps the Bots, the package and the sign-in.
- The agent's requests go to everyone its `requests` grants reach: accounts, agents or tools.

## To develop it in a sandbox

- **Build context:** the repository's root, for both images.
- **Order:** build the tool, `push_image` it to every provider, put the digest `push_image` answers
  into `TOOL_DIGEST`, then build and push the agent.
- **Unit tests:** 34, in both crates (`convert`, `approvals`, `setup`; `item`, `vendor`, `watch`).
  No Containerfile has a test stage. Run `cargo test --locked --workspace` with `run_in_image`, in
  the Rust image the Containerfiles pin, with the clone mounted.
- **`--schema` and by-hand mode** (`GROK_BOT_TOOL_UNSTAMPED=1`): `run_in_image` in each built
  image. By hand the tool binds every address: set `PORT`, as it shares the sandbox's network.
- **Size:** two Rust release builds and a Debian desktop. Tens of gigabytes of `extra_disk`.

## To test it

The Grok tool is the caller's own: an agent the caller deployed declares it.

**Alone, before the person**

1. `describe_providers`: one that exposes, with 2 GiB and 4 GiB. `read_image_document` for both.
2. `whoami`. Build, push and deploy the fixtures below.
3. `deploy_agent` with a `provider` that does not exist; `get_deployment` shows the refusal.
4. `deploy_agent` with `requests` naming Developer (`standalone_tools`, `{"tools":[…]}`) and
   `accounts`, and the scaffold tool in `dependencies`. `list_deployments`: it is up, unmessaged.
5. `get_deployment`: the tool by its id, its exposure open, its public URL, the permissions.
6. `fetch` `frontend` `/frontend/status` again until `running`, "downloaded"; `setup` lists the Bot.
7. `fetch` `/frontend/`, and `/frontend/vnc` with `upgrade`. `exec` in the tool: `xprop` shows the
   app's window; `--link` holds a link. `fetch` `POST /frontend/links/<id>`: 204, then 404.
8. `fetch` `/api/ping` on `api` and on `public`: 403. `/api/mcp` on `public` with no key, and with
   a wrong one: 401. With the Bot's key: list the tools, call one with another `bot_name`, post a
   bad body to `/api/webhook`.
9. `list_requests` with `listen_seconds`: the setup request and its link. `answer_request`: it is
   made again. `read_log` of the agent shows each `requests/create`.
10. More templates: the same `bot_name` (the request carries `bot_name_taken`); `requests: []`
    (the log shows the request refused); a second `bot_name` (same tool, both in `setup`).
11. The fixture agent: every refusal of the agent's routes.
12. Set a webhook that leads nowhere at `/api/webhook`. After 60 seconds a run of the agent's own
    ends with a fatal `unseen`. `message_agent`: refused, "not signed in". Clear it over MCP.
13. `ask_structured_decision`: `no_structured_decisions`.

**The person**, each asked with `ask_person`, with the link from step 9:

14. Sign in at the desktop.
15. (Alone, between: the same false webhook, `message_agent` is refused with `webhook`; clear it.
    Then `message_agent` with `wait` false: it is held, and the setup request stands again.)
16. Make the Bot, paste its instruction, allow what the app asks. Type one line to the Bot.

**Alone, after**

17. `list_requests`: the setup request is withdrawn. `read_log` of the agent: the held message
    under its key, the Bot's reply, the run's end; then a run of its own with the typed line.
18. `message_agent`: have the Bot call the scaffold tool and read its resource. `read_log` of the
    agent and of that tool. Two messages at once: the second joins the run.
19. `fetch` `public`, a tool call with the Bot's key and no run open: the agent begins a run.
20. `query_database` on the tool's database: the Bot has a webhook, and the app's files are kept.
21. `restart_deployment` of the tool (the shared dependency row). Status says "from the cache", no
    request is made, and `message_agent` is answered with no person.
22. Rebuild the agent, push, `deploy_agent`: a new tool id, an empty database in `list_databases`,
    the Bot in `setup` again.
23. `delete_deployment`, then `delete_database` for every tool database: each holds a sign-in.

## Fixtures it needs

- **The scaffold tool, with a resource added.** It is the agent's `dependencies`: what the Bot
  calls and reads.
- **An agent that takes the same arguments** (`bot_name` above all) and declares the Grok tool as
  the real agent does. With its own digest as `agent` it calls the agent's routes and the tool's
  MCP tools as told: `bot_name`, `timeout`, `content` (400), `busy`, `no_webhook` (409). With
  another digest as `agent` it is refused, 403.

## What a person does

| Step | How often |
|---|---|
| Sign in: choose it in the app, "Open in your browser", finish there, bot check included | once for each pair of digests; again after a rebuild of either image |
| Make a Bot of the template's `bot_name` in the vendor's app | once for a vendor account |
| Copy the instruction and paste it to the Bot | per rebuild of either image, and after a webhook is cleared |
| Allow a command the app asks about; decide an approval | each time the vendor asks; it cannot be made to ask |
| Type one line to the Bot in the app | once per run of the tests |
| Remove the old MCP server and routine from the Bot | per rebuild |

Use a vendor account made for tests: `exec` and `query_database` reach its sign-in.

## What is not tested, and why

- **The agent restarted in place, and the tool stopping while the agent holds its run** (the run
  opened again, a run told its tool's ended): *Restarts*, last row; *What Diverge must gain*, 1.
- **What the tool prints**: the install's lines, every `mcp:` line, the rule that no key is
  written: *What Diverge must gain*, 2. The install is followed at `/frontend/status` instead.
- **The vendor failing**: the release feed unreadable, the package not fetched, a webhook that
  times out, a changed traffic format: *What no toolset here does*, "Make a vendor fail on demand".
- **Refusals the civilization makes first**: the agent's own refusal of a structured decision, arguments
  outside the schema, a second registration: "Reach what the civilization stops first".
- **The tool's MCP tools called by a client, a tool or the public; a person at the desktop**: "Be a
  caller the civilization cannot produce". The person's visit is the test of the second.
- **The civilization or the database not answering** (`Unreached`, a request lost, `store`, `sync`):
  "Make the civilization or a provider fail".
- **The released, multi-platform digests**: "Build for another platform". They are deployed with
  `references` after the workflow, as "The released images" says.

## Found in the repository

- **A stale comment.** The agent's Containerfile says it touches nothing of the proxy's until its
  first run. It is eager, and reaches its tool from its registration (`register.rs:146`).
- **A wrong line in the agent's document.** "The run fails, and says the Bot's name is taken": no
  run fails. The message waits, and the request carries the refusal (`setup.rs:124-147`).
- **Unpinned builds.** Both Containerfiles leave Debian unpinned "until first published", and the
  tool takes `mitmproxy>=11,<13`. Both images are released.
- **No test in a release.** The workflow builds and publishes, and runs no `cargo test`. Nothing
  tests `register`, `run`, `pump`, `api`, `proxy`, `store`, `install` or `state`.
- **A second agent of one template** is refused the Bot's run, `busy`, every three seconds for good,
  silently (`pump.rs:99-105`). A message to it reaches the Bot; the reply goes to the first agent.
- **A Bot's key and webhook are deleted** when its template is attached no more, at the next sync
  (`bots.rs:139-146`). Deleting an agent while another of the account still pings loses its setup.
- **Each rebuild, of the agent alone too, leaves a database with a sign-in in it** until deleted.
- **The app's paths are those of one version** (`state.rs:42-44`), and no version is pinned
  (`install.rs`). A vendor update can move the sign-in, and it is then not kept, silently.
- **The hosts a container must reach are named in no document**, only in `install.rs:102` and
  `traffic.rs:57`.
- **A release is real.** The source names the `ronald` namespace (`register.rs:44`).

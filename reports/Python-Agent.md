# Python-Agent

**Verdict:** PASS. An agent with the toolset in [`TOOLS.md`](TOOLS.md) and Puppeteer can develop
Python-Agent and test every behaviour of it that Diverge can produce. A person does nothing, unless
a branch is to be pushed to GitHub, which needs the account they added once.

Nothing was run. This is from reading the source on 2026-12-09, at version 1.0.1.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `Python-Agent` | agent, lazy | `python` (required), `requirements`, `dependencies` | 256 MiB / 1 GiB |

- An agent with no model. Every turn runs the `python` source against the conversation, the
  tools, the resources and, on a decision's run, the decision. What the source answers is the turn.
- It takes chat and structured decisions, with image, audio and file content in each.
- `dependencies` is answered to the civilization unchanged. It asks for no permission.
- `requirements` are installed with pip from PyPI, and kept as an archive in the image's database,
  under a hash of the set. A set is checked for updates once it is 48 hours old.
- The conversation is one row in the agent's own database, saved whenever it is at rest.
- Nothing has a time limit: not the script, not pip, not a tool call.

## To develop it in a sandbox

- **Build context:** the repository root, with its `Containerfile`.
- **Unit tests:** none. A compile check is `run_in_image` in the Containerfile's Rust image, with
  the clone mounted: `cargo check --locked`.
- **Size:** 339 locked crates, built in release, on `python:3.13-slim-bookworm`. Ask
  `deploy_sandbox` for gigabytes of memory and tens of gigabytes of disk.
- **Network:** crates.io and Docker Hub at build, PyPI when an agent starts.

## To test it

Tools are marked S (sandbox), D (Developer) or P (Puppeteer). Puppeteer is not needed here.

1. S `bash`: clone and edit. S `build_image`. S `list_providers`, then S `push_image` to each.
2. S `run_in_image`, in the built image: `python-agent --schema` equals the document's schema; any
   other argument exits 2. Start the program on a spare `PORT`: POST `/run` first, `409
   unregistered`; `/register` with no `python`, `400 agent`; a good one twice, `409 registered`.
3. D `read_image_document`. D `deploy_agent` with a script that says `hello`. D `message_agent`:
   the message said back, then `hello`. The same printed instead of returned.
4. Scripts that fail, each a new D `deploy_agent` and D `message_agent`, read as a fatal
   notification: it raises; `sys.exit(0)`; prints text that is no JSON; says nothing; answers no
   list; says a `user_text_content`; says a `structured_decisions_response` on a chat run.
5. Memory. Two D `message_agent`; the second answers from `input`. D `query_database` on the
   agent's database: `continuation` holds the prompts and chunks, no `_meta`, no notification.
   D `restart_deployment` waits for `undeployed`; a third message still answers from the first.
   A file the script wrote in `/root` is there next turn, and gone after the restart.
6. Content. D `message_agent` with image, audio and resource blocks: the script reports the types.
7. Requirements. D `deploy_agent` with `requests`; the script imports it. D `query_database` on
   the image's database: one row in `requirements`, generation 1. A second agent, the same set
   in another order and another spelling of a name: no new row. Five agents messaged at once
   with a new set: one row. An uninstallable name: `message_agent` answers the `400` with pip's
   words, and so does the next message.
8. The stale set. D `query_database` sets `updated` back 49 hours; D `restart_deployment`; a
   message. Same list: `updated` is now. An older version's chunks planted under the row:
   generation goes up. Chunks planted under an uninstallable set's row: the agent starts,
   `updated` stays. Chunks deleted: `cache`. Chunks that are no archive: `archive`.
9. Tools. D `deploy_agent` with the fixture among `dependencies`; D `dependency_template_id`
   gives the prefix its tools carry. The script calls a tool and says the answer next turn; calls
   two at once; calls one with arguments that are no object; calls one that refuses; calls a name
   not listed, `unknown_tool`. The script reports `resources`.
10. The queue. The script calls the fixture's waiting tool. D `message_agent` with `wait` false,
    then a second one during the wait. D `read_log`: the second message is said back after the
    tool's answer, and opens another turn. The same during a `time.sleep` in a call-less turn.
11. Decisions. D `ask_structured_decision` with a noul, a choice and a score: the `answers`. With
    a tool call first. Then each refusal, in the log: no answer and no call; two answers; an
    answer and a call; a question unanswered; an id unknown; a wrong type; too few probabilities.
    D `query_database`: `continuation` is unchanged by a decision.
12. The door. D `exec` `python3` POSTs to `127.0.0.1:8080` while a slow run is in progress: `/run`
    `409 busy`; `/enqueue` with no content `400`. With no run: `/enqueue` `409 closed`; `/run`
    autonomous `400`; `/run` with an empty message `400`; `/register` `409`.
13. A broken history. D `query_database` sets `continuation.state` to `'{}'`; D
    `restart_deployment`; D `message_agent` answers the `continuation` error.
14. A hang. A script that loops for ever. D `message_agent` with `timeout_seconds`: `timed_out`.
    D `restart_deployment` answers that the agent is in a run. D `delete_deployment` ends it.
15. The released image: D `deploy_agent` with `references`, and steps 3, 7, 9 and 11 again.
16. D `delete_deployment` each, D `delete_database` for the image's, D `delete_sandbox`.

## Fixtures it needs

One: the scaffold tool, with a resource added and a tool that waits for the seconds it is given.
It is what the script calls in steps 9 to 11, and what makes `resources` not empty.

## What a person does

Nothing.

## What is not tested, and why

| What | Where TOOLS.md lists it |
|---|---|
| pip with no network, or a pip that never ends | What no toolset here does: make a vendor fail on demand. Step 8 reaches the same branch another way |
| A set whose newest version changes by itself | The same: PyPI is not ours to change. Step 8 plants the older set |
| The MCP link to the proxy failing: connect, list, call (`loop/error.rs:13-45`) | What no toolset here does: make the civilization or a provider fail |
| The database not answering; `python3`, pip or tar not starting; the disk failing at registration | The same |
| A stop while a run is in progress, and what of the turn is kept | What Diverge must gain, 1 |
| A hung run ended and the agent kept | Restarts: not possible today. It is deleted |
| A run asked before registration, in Diverge | What no toolset here does: what the civilization stops first. Step 2 tests it outside Diverge |

The program prints nothing, so "What Diverge must gain", 2, costs nothing here.

## Found in the repository

- **`HARNESS.md` is stale.** It gives the agent as `{python, requirements}` and the script three
  names (lines 24, 93, 99), where the source has `dependencies` and `decision`. It says an unknown
  tool on the first turn is a real `500` (line 197). The source says the messages back first, so
  it is a fatal notification (`loop/loop.rs:140-151`).
- **Never run in its image**, by its own notes (`HARNESS.md:7-9, 87-88`): not the lock, not the
  tar pipes, not pip's user install. The first run of steps 7 and 8 may fail for a new reason.
- **No time limit anywhere** (`run/mod.rs:8`, `packages/pip.rs:30`, `packages/lock.rs:14`). A
  script that hangs holds its agent for good. A pip that hangs holds every run of that agent, and
  every agent that waits for the same set's lock.
- **The cache is every script's to write.** The image's database is reached on the container's
  loopback as its owner, with no password, and the script is arbitrary Python. One agent can
  replace the archive another template's agents unpack. The sets are per image digest, no finer.
- **The update check is paid by whoever starts next.** After 48 hours one start runs
  `pip install --upgrade` under the lock, and every other start of that set waits behind it.
- **Arguments that are no JSON object are sent as none** (`loop/loop.rs:268`), silently.
- **A requirement's name goes to pip as it is** (`agent/agent.rs:62-67`). A name that begins with
  `-` is read by pip as an option.
- **A decision's probabilities are not checked**: neither their range nor their sum
  (`loop/decision.rs:145`).
- **`agent/agent.rs:31`** says requirements are installed at registration, once. They are
  prepared behind the registration's answer, and checked again when stale.
- **No unit tests**, though the key, the output check and the decision's fit would take them.

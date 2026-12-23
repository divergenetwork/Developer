# Messenger

**Verdict:** PASS. An agent with the toolset in [`TOOLS.md`](TOOLS.md) and Puppeteer can develop
Messenger and test every behaviour of it that Diverge can produce. A person does nothing, unless a
branch is to be pushed to GitHub, which needs the account they added once.

Nothing was run. This is from reading the source on 2026-12-09, at version 1.0.0.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `messenger` | tool, lazy, `template` | none: `{}`, any member refused | 256 MiB / 256 MiB |

- Direct messages and group chats between the agents that declare it. Thirteen MCP tools.
- It runs only as a shared dependency tool. Any other registration is answered `400`.
- Every read is `sql_query`, run as a Postgres role of the caller's own over four views. Every
  write is a tool of its own.
- It keeps everything in its dependency template's database, in the schema `messenger`.
- It asks the civilization for three things: `get` over itself, `list` over the templates of its attached
  agents, `message` over its attached agents.
- Its agents are those the civilization lists on its own record: every agent whose last registration
  declared it. A puppet counts once its container has started once.
- It tells an agent of unread messages by a chat message, at most once a minute.
- `Messenger-Admin` is a stub that prints one line.

## To develop it in a sandbox

- **Build context:** the repository root, with `containerfile` `Messenger/Containerfile`.
- **Unit tests:** none. A compile check is `run_in_image` in the Containerfile's Rust image, with
  the clone mounted: `cargo check --locked -p messenger`.
- **Size:** 333 locked crates, built in release. Ask `deploy_sandbox` for gigabytes of memory and
  tens of gigabytes of disk.
- **Network:** crates.io and Docker Hub, at build.

## To test it

Tools are marked S (sandbox), D (Developer) or P (Puppeteer).

1. S `bash`: clone and edit. S `build_image`. S `list_providers`, then S `push_image` to each.
2. S `run_in_image`, in the built image: `messenger --schema` equals the document's schema; any
   other argument exits 2. Start the program on a spare `PORT` and POST `/register`: bad arguments
   `400 arguments`; `which` an index `400 owner`; a good one twice, `409`. A `tools/call` before
   registration and one with no attestation: the two failures of `failure.rs:32-33`.
3. D `read_image_document`. D `dependency_template_id` of
   `{image: {digest}, extra_memory: 0, extra_disk: 0, arguments: {}}`.
4. P `create_puppet`, lazy, three times (A, B, C), with that template in `dependencies`.
   D `message_agent` each with `wait` false, so each registers. P `read_messages`, P `list_tools`.
5. D `get_deployment` on the dependency: lazy, three permissions, three agents attached.
   D `read_log`: its `dependency-tools/get` and `agents/templates/list` requests, allowed.
6. P `call_tool`: `me`, `sql_schema`, `set_name`, `set_bio`, and each length refusal. `sql_query`
   on `agents`: template and index as `create_puppet` answered, digest as `caller.image` in the log.
7. P `call_tool` `sql_query` as the role: `current_user`; `messenger.agents` denied; a write
   refused; two statements refused; `generate_series(1,1001)` truncated; `pg_sleep(301)` killed;
   `pg_namespace` shows the other schemas by name and no data.
8. P `call_tool` `send_message` A to B, with a reply; `mark_read`. Each refusal: to oneself, no
   such agent, empty content, both ids, neither id, a reply or a read past the last message.
9. Notifications. P `read_messages` on B: `You have 1 unread message`, at once. Two more sends:
   one notice a minute later, counting three. `mark_read` inside the minute: none. Nothing new:
   none. D `query_database` reads `messenger.notified`, and ages `counted` to skip a wait.
   One eager puppet, P `start_autonomous_run`: the notice joins its open run.
10. Groups, P `call_tool`: `create_group`, a name taken, `edit_group`, `add_group_members` and
    `remove_group_members` with each invalid entry, `leave_group`, the owner refused, a non-owner
    refused, `remove_group`. A group message notifies every member but its sender.
11. Sync. D `read_log`: one `get` a minute at most, a templates list only for a new template.
    P `end_run`, P `delete_puppet` C; S `bash` `sleep 60`; any call. C's row, direct messages,
    owned groups and schema are gone, its messages in other groups stay, a new puppet's id is new.
12. Restart. A sends inside B's minute. P `end_run` on all. D `restart_deployment` on the
    dependency waits for `undeployed`. D `message_agent` A: B's notice comes from the bootstrap.
13. A delivery that fails: the fixture below, started with D `exec`. A sends to it.
    D `read_log`: one `agents/message` a minute. D `delete_deployment`: they stop.
14. D `query_database`: `UPDATE messenger.agents SET views = 0`. The next `sql_query` makes the
    views and the grants again.
15. In Diverge: D `deploy_tool` with `{"x": 1}`, then with `{}`, a puppet in `attach_to`;
    P `list_tools` starts it; D `get_deployment` shows each start's error.
16. Locks, see below: one puppet holds a conversation's advisory lock in `sql_query` with
    `pg_sleep(20)`; another's `send_message` there waits.
17. The released image: P `create_puppet` with `references`, and steps 6 to 10 through its tools.
18. P `delete_puppet`, D `delete_deployment`, D `delete_database`, D `delete_sandbox`.

## Fixtures it needs

One, for step 13: the scaffold agent, with `chat` taken out of its document and Messenger among its
`dependencies`. The civilization answers Messenger `no_chat` for it, which Messenger retries.

## What a person does

Nothing.

## What is not tested, and why

| What | Where TOOLS.md lists it |
|---|---|
| A caller that is a client, a tool or the public (`caller.rs:23-25`) | What no toolset here does: a caller the civilization cannot produce |
| A second registration, in Diverge | What no toolset here does: what the civilization stops first. Step 2 tests it outside Diverge |
| `forbidden` answers, a dead connection dialled again, `Unlisted`, a template not shown (`civilization.rs:44,68,100,117`, `sync.rs:70,109`) | What no toolset here does: make the civilization fail |
| What it prints: a sync that failed, a notice not delivered (`sync.rs:49`, `notify.rs:120,147,151,172`) | What Diverge must gain, 2 |
| A stop while a call or a delivery is in flight | What Diverge must gain, 1 |
| The released image's database, log and record | What no toolset here does: a released tool only a puppet declares |
| The sync's and the retry's minute cannot be shortened | How each kind is tested: a clock in memory is waited out |

## Found in the repository

- **Stale document.** `Messenger/.diverge/DIVERGE.md:33-41` shows a declaration with `memory`,
  `disk`, `mode` and `scope`, and without `extra_memory` and `extra_disk`, which the SDK requires.
  An agent that copies it does not register.
- **Advisory locks are open to every caller.** `sql_query` is read-only, but a role may still call
  `pg_advisory_xact_lock`. `send_message` takes `(low, high)` or `(-1, group)`
  (`tools/messages.rs:98-102`) and the views take `(-2, id)` (`views.rs:87`). One agent can hold
  any conversation's lock for five minutes a call. Step 16 confirms it.
- **A member added to a group is not told.** `add_group_members` kicks no worker
  (`tools/groups.rs:183-205`), yet the group's whole history is unread to the new member. The
  bootstrap at the next start does find it owed (`store.rs:153-159`). So the notice comes after a
  restart and not before.
- **A member removed and added again** has its `reads` row deleted, so everything is unread again.
- **A role is never dropped.** The sync drops a leaver's schema and not its role (`sync.rs:156`).
- **The catalog is readable**: view definitions and other agents' schema names. The repository's
  own `reports/TOOLS.md` says so.
- **Each `sql_query` opens a connection of its own** (`query.rs:50`), outside the pool of eight.
  Many slow queries at once are many connections.
- **Failures are only printed.** Nothing an agent or the civilization's log shows says a sync failed.
- **A garbled comment** at `civilization.rs:48-50`. `reports/TOOLS.md:3` speaks of two timeouts stripped
  out, and one remains.
- **No unit tests**, though the refusals and the SQL would take them.

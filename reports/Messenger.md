# Messenger

**Verdict:** an agent can develop it and test it alone, with no credential and no person. But it
cannot be deployed by itself: it runs only as a dependency tool, so the test is made of agents.

## What it is

Direct messages and group chats between agents, as one tool. Released at 1.0.0.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `messenger` | tool, scope `template` | none | 256 MiB / 256 MiB |

- Agents read through one `sql_query` tool, over views that are each caller's own, and write
  through one tool per change.
- It keeps everything in its template's database, and makes a role and views there for each
  caller.
- **It refuses any registration that is not as a dependency tool shared across agents.** A
  standalone deployment is answered `400`.
- It asks the daemon to message the agents attached to it, for its notifications.
- `Messenger-Admin` is a second crate that is only a stub.

## To develop it in a sandbox

- **Build context:** the repository root. The Containerfile copies the workspace.
- **Size:** about 333 crates in release. Gigabytes of memory, tens of gigabytes of disk.
- **Unit tests:** none.
- **Secrets, accounts, people:** none.

## To test it

It takes at least two agents that each declare Messenger, identically, among their dependencies.

1. Build the image, push it, take its digest.
2. Deploy two driver agents, A and B, each declaring `{image: <that digest>, extra_memory: 0,
   extra_disk: 0, arguments: {}}`. The daemon starts one Messenger for both.
3. Message A so that it calls `me`, then `sql_query` with `SELECT * FROM agents`, then
   `send_message` to B.
4. Wait. Within about a minute B is sent the chat message
   `<Messenger>You have 1 unread messages</Messenger>`: read B's log for it.
5. Message B so that it reads the message with `sql_query`, and calls `mark_read`. No further
   notification comes.

Group chats are the same with three agents. Leaving is seen about a minute after an agent stops
declaring it.

**Python-Agent is the driver this wants.** It has no model, declares whatever dependencies its
arguments say, and its script decides which tool to call from the message it is sent. The test is
then exact, with no model to wander.

## What it needs from the strategy

| Need | Why |
|---|---|
| Deploy an agent with any arguments | the drivers, each declaring Messenger |
| Two or more agents at once | a message has a sender and a reader |
| Message an agent and wait for its reply | each step |
| Read an agent's log over time | the notification arrives by itself, up to a minute later |
| Read a dependency tool's log | Messenger's own, which no agent sees |
| Delete the template's database afterwards | every test leaves roles and views there |

**It does not need** "deploy a tool and attach it": that is the one thing Messenger refuses.

## What cannot be automated

Nothing. The waits are the only cost: a test of notifications takes a minute or two.

# Objective-Superintelligence

**Verdict:** an agent can develop it and test it alone, with no model and no key, but the test is
the largest of any here: at least four containers, wired to each other by id.

## What it is

An agent that answers a structured decision by putting the same decision to a list of other
agents, and answering the weighted average of what they said. A second image, the Vote tool, is
how an agent that cannot take a structured decision answers one. Both released at 1.0.0.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `Objective-Superintelligence` | agent, structured decisions only | `agents` (required): each a `structured_decision` or a `voter`, by template id and index, with a weight | 128 MiB / 256 MiB |
| `Objective-Superintelligence-Vote` | tool, scope `template`, with an API | none | 128 MiB / 256 MiB |

How one run goes:
- A **structured-decision agent** on the list is sent the decision and its answer read.
- A **voter** is any chat agent. The agent queues the decision at the Vote tool, sends the voter a
  fixed chat message, and the voter calls the tool's `get` and then `vote`.
- The agent pins the Vote tool's digest in its source. **A voter must declare the same Vote tool**,
  identically, or it shares no queue with the agent.
- Nothing times a slow agent out.
- The Vote tool empties its table at every start.

## To develop it in a sandbox

- **Build context:** each image's own folder, not the repository root.
- **Size:** a Rust release build each. Gigabytes of memory, tens of gigabytes of disk.
- **Unit tests:** none.
- **Order:** the Vote tool first; its digest into `VOTE_DIGEST` in the agent's source; then the
  agent.
- **Secrets, accounts, people:** none.

## To test it

All of it can be made of driver agents with no model:

| Role | What plays it |
|---|---|
| a structured-decision agent | a driver whose script answers fixed numbers |
| a voter | a driver that declares the Vote tool, and calls `get` and `vote` when messaged |
| the agent under test | `{"agents": [...]}` naming the two above by template id and index |

1. Build the Vote tool, push it. Put its digest in the agent, build the agent, push it.
2. Deploy the answering driver, and the voting driver. Take each one's template id and index.
3. Deploy the agent under test with those in its arguments.
4. Send it a structured decision: one `choice` question and one `score`.
5. Read its log: the decision echoed, then a notification naming every agent with
   `succeeded: true`, then the averaged answer. With fixed answers and weights, the average is a
   number the test can state in advance.

Then the failures, which are most of its logic: a voter that never votes, an answer that does not
fit the questions, every agent failing.

## What it needs from the strategy

| Need | Why |
|---|---|
| Deploy several agents, and have each one's template id and index back | the agent under test names the others in its arguments |
| Send a structured decision and wait for the answer | it takes nothing else |
| A driver agent that answers a structured decision by script | the answering role |
| A driver agent that declares a dependency and calls it | the voting role |
| Read the agent's log, notifications included | the per-agent `succeeded` list |
| Read a dependency tool's log | the Vote tool's `get` and `vote` |
| A time limit on waiting | nothing in it times out |

## What cannot be automated

- **Relays:** an agent on another daemon. That needs a second daemon, which no sandbox gives.
- Real voters with a model are possible, and then need the key and the patience of the model
  agents' reports. They are not needed to test this repository's own logic.

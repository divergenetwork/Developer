# Python-Agent

**Verdict:** the simplest real repository to test, and the one the other tests lean on. An agent
can develop and test it alone.

## What it is

An agent with no model. Its arguments carry Python source, which is run at every turn against the
conversation and the tools, and what the script prints is the agent's reply: text, tool calls,
answers to a structured decision. Released at 1.0.1.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `Python-Agent` | agent | `python` (required), `requirements`, `dependencies` (optional) | 256 MiB / 1 GiB |

- `dependencies` is passed to the daemon unchanged: it declares any dependency tool it is told to.
- `requirements` are installed with pip, and cached in the image's database.
- It asks the daemon for no permission.
- Its own notes say it had been run on a host Python and **never in the image** when they were
  written. A first run in Diverge may fail for a reason nobody has seen.

## To develop it in a sandbox

- **Build context:** the repository root.
- **Size:** about 339 crates in release, on a `python:3.13-slim` runtime. Gigabytes of memory,
  tens of gigabytes of disk.
- **Unit tests:** none.
- **Secrets, accounts, people:** none.

## To test it

1. Build, push, take the digest.
2. Deploy an agent with `{"python": "[{\\"type\\": \\"assistant_text_content\\", \\"text\\": \\"hello\\"}]"}`.
3. Send it a chat message. Its reply is `hello`.

Then, each a separate agent:
- **Requirements:** add `requests == 2.32.3` and import it. This needs PyPI from the agent's
  container. A second agent with the same requirements shows the cache.
- **Tool calls:** declare a tool among `dependencies`, have the script emit a tool call, and echo
  the tool's answer on the next turn.
- **Structured decisions:** send one, and read the numbers in the answer.
- **Memory of the conversation:** send two messages, and have the second answer from the first.

There are no timeouts in it: a script that hangs, or a pip that hangs, hangs the run. A test wants
a time limit of its own.

## What it needs from the strategy

| Need | Why |
|---|---|
| Deploy an agent with any arguments | the source is an argument |
| Message an agent and wait, with a time limit | every test, and its own lack of one |
| Send a structured decision | it answers them |
| Read the agent's log | the reply, and pip's failures |

## Why it matters to every other report

It is the **driver** the other tests need: an agent that declares a given dependency tool, and
calls a given tool when messaged, with no model and no key. Messenger, Objective-Superintelligence,
the three keyrings and the identity tool are all reached only by an agent that declares them.

For that it should be proven first. If it fails in the image, the plan for the others changes.

One thing a driver script needs to know is the name a dependency tool's tools have as the agent
sees them, which the daemon prefixes. That is to be read from a first run, and written down.

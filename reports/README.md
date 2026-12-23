# Developing and testing each repository with Developer and Puppeteer

One report per repository in `B:\Programming`, each answering the same question: can an agent
that has the toolset in [`TOOLS.md`](TOOLS.md) and Puppeteer develop that repository and test
every behaviour of it, and what is left to a person?

Written 2026-12-09, for Diverge 1.0.3, from reading each repository's source. **Nothing was run.**
Since Diverge 1.0.4 there is one kind of tool, which an agent is given: where these reports say a
standalone tool is made and attached, or a dependency tool declared, read that. The toolset is a
proposal: it was written before any of it was built. What was built since is in
[`NEW_TOOLS.md`](NEW_TOOLS.md). It replaces the first set of reports, of 2026-12-08, which
were written before Puppeteer existed and leaned on a scripted driver agent.

## The reports

| Repository | Images | Verdict | A person does | Fixtures |
|---|---|---|---|---|
| [Developer](Developer.md) | 2 tools, 2 scaffolds | Pass | Signs a GitHub account in after each rebuild; signs a registry account in once | 2 |
| [Diverge-Network-Tools](Diverge-Network-Tools.md) | 2 tools | Pass | Signs a test account in after each rebuild of the identity tool; spends a fresh account to see a username set | none |
| [Messenger](Messenger.md) | 1 tool | Pass | Nothing | 1 |
| [Python-Agent](Python-Agent.md) | 1 agent | Pass | Nothing | 1 |
| [Objective-Superintelligence](Objective-Superintelligence.md) | 1 agent, 1 tool | Pass | Nothing | 2 |
| [Puppeteer](Puppeteer.md) | 1 tool, 2 agents | Pass | Nothing | 4 |
| [diverge-openrouter-unofficial](diverge-openrouter-unofficial.md) | 1 agent, 1 tool | Pass | Hands over a key made for the test; pays for the runs | 2 |
| [diverge-cc-unofficial](diverge-cc-unofficial.md) | 1 agent, 1 tool | Pass | Makes a token or a key; pays for the runs | 2 |
| [diverge-codex-unofficial](diverge-codex-unofficial.md) | 1 agent, 1 tool | Pass | Makes a token or a key; pays for the runs | 2 |
| [diverge-grok-bot-unofficial](diverge-grok-bot-unofficial.md) | 1 agent, 1 tool | Pass | Signs in to the vendor, makes the Bot, pastes one instruction, decides what the app asks: after each rebuild of either image | 2 |
| [Demo](Demo.md) | none yet | Nothing to test | | |
| [Sorcerer](Sorcerer.md) | none yet | Nothing to test | | |

"Pass" means every behaviour of every image is reached by tool calls, by a fixture built in the
sandbox, or by a step that is a person's by nature, **or is named in `TOOLS.md` as something no
toolset can reach**. It does not mean everything is tested. Each report lists what is not, and
which part of `TOOLS.md` names it.

## How the toolset was arrived at

`TOOLS.md` was written, then checked, then rewritten, three times over. Each round, one reader
per group of repositories read the source again and walked through developing and testing every
image with only those tools and Puppeteer's, and one more held each proposed tool to the civilization's
API. The rounds, and what each changed, are at the end of `TOOLS.md`.

| Round | Passed | Failed |
|---|---|---|
| 1 | Messenger, with conditions | every other repository; three tools could not be built |
| 2 | Messenger, Python-Agent, the three model agents, the Grok Bot | Developer, the network tools, Objective-Superintelligence, Puppeteer; two claims could not be built |
| 3 | all ten, after one line was added for Developer | none; every tool is buildable as written |

## What the toolset comes to

- **The sandbox** builds and runs unit tests. It gains one tool, `run_in_image`, and becomes eager.
- **Puppets** are every agent that is not under test: they declare the tool under test and call
  it, are the agent a message is sent to, vote, and answer decisions.
- **Developer** gains about twenty tools for what is under test: deploy an agent or a tool from
  a digest, message it, read its log, run a command in it, fetch its API or its public door, run
  SQL in its database, hear and answer the requests it makes, ask a person, and clean up.
- **Fixtures**, small images made from a scaffold, play the callers a puppet cannot: an agent of
  one particular image, a caller that is a tool, an answer that does not fit, a peer that
  misbehaves.

## What is yours to decide

1. **Developer's grants become wide.** To reach a tool that only a puppet declares, Developer
   must be allowed to see anything on the civilization, tag anything, and connect to any database.
   Its own rule, that it acts only on what is the caller's own, is what narrows that.
2. **The sandbox becomes eager**, and holds its memory until it is deleted.
3. **Two changes to Diverge.** A request that ends a container's run and keeps its record, for
   restarts of anything eager or held; and a program's output kept where its log is. Without the
   first, some restart behaviour is untested. Without the second, a failing program is developed
   blind.
4. **A credential under test is not secret.** The civilization logs every tool call's arguments, so a
   key put into a keyring is in several logs. The toolset asks for a key made for the test.
5. **Developer still calls no other tool's MCP tools.** That rule held: a puppet calls instead,
   and a fixture where the caller must be a tool.

## What the reading found in the repositories

Each report ends with what its reader found in the source. None of it was run. The ones that
matter most:

- **diverge-cc-unofficial:** the credential is in Claude Code's environment, and nothing in the
  harness hides it from the commands the model runs. No version of Claude Code is pinned.
- **Messenger:** any attached agent can take a conversation's lock from inside `sql_query` and
  block sending there for five minutes a call. A member added to a group is not told until the
  tool next restarts. Its document shows a declaration the SDK refuses.
- **Python-Agent:** a script can replace the package archive that other agents of the same image
  unpack. Nothing in it is timed. By its own notes it has never run in its image.
- **Developer:** every Developer shares one tag, so one under test may delete the sandboxes of
  the one in use. Its API gives every token of a namespace to any tool granted it.
- **Puppeteer:** a puppet's template is never deleted; puppets outlive their owner; a puppet in a
  run cannot be freed if the tool no longer starts; the notice for one item says "1 message",
  where the documents state only the plural and call it exact.
- **The three keyrings:** keys and tokens are plain text in Postgres, and every rebuild leaves
  the old database, credentials and all, until it is deleted.
- **Diverge-Network-Tools:** both tools act only on the real identity service and registry.
  `add_account` with no recipients asks everyone the tool may ask.
- **Objective-Superintelligence:** no unit test anywhere; nothing is timed, so one agent that
  never ends its run holds a decision for good.
- **diverge-grok-bot-unofficial:** the release workflow runs no tests; the vendor app's version
  is not pinned.

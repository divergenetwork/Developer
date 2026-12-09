# diverge-cc-unofficial

**Verdict:** the same shape as the OpenRouter agent, heavier, and dearer. An agent can build it
and prove it starts. A real run needs a Claude Code token or an Anthropic key from a person, put
in again after every rebuild.

Read [diverge-openrouter-unofficial](diverge-openrouter-unofficial.md) first: the keyring works
the same way, and only the differences are here.

## What it is

A harness that runs Claude Code as a subprocess, with Diverge's tools given to it over MCP. Agent
1.0.1 and keyring 1.0.1, both released, under the `ronald` namespace.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `cc-unofficial-agent` | agent | `model`, `keyring_manager` (required); `tools`, `thinking`, `effort`, `dependencies` (optional) | 512 MiB / 1 GiB |
| `cc-unofficial-keyring` | tool, scope `template`, with an API | `cc_agent_digest` | 128 MiB / 256 MiB |

What differs from the OpenRouter agent:
- **The credentials:** any number of Claude Code OAuth tokens, each made by `claude setup-token`
  on a machine signed in to a Claude plan, and at most one Anthropic API key.
- **The keyring's tools:** `set_anthropic_api_key`, `add_claude_code_oauth_token`,
  `delete_claude_code_oauth_token`, and three that list tokens and runs.
- **Claude Code is not in the image.** The agent installs it with npm when it registers, the
  latest version, unpinned, and caches the install in the image's database.
- **The runtime is Debian**, with node, npm, python and git.

## To develop it in a sandbox

- **Build context:** the repository root.
- **Size:** the full Rust build on the Debian `rust` image, plus a Debian runtime with an apt
  install. The heaviest build of the three. Gigabytes of memory, tens of gigabytes of disk.
- **Unit tests:** none.
- **Order:** keyring, its digest into the agent, agent.

## To test it

As the OpenRouter agent, with these changes:
1. The driver calls `add_claude_code_oauth_token` or `set_anthropic_api_key`.
2. The agent under test is `{"model": "<a Claude model>", "keyring_manager": false}`.
3. Its first run waits while Claude Code is installed from npm, so the wait is minutes, not
   seconds, and its container needs to reach the npm registry.
4. The driver's `list_claude_code_oauth_token_runs` shows the run as `success`.

Because the install is the latest version at the time, **two runs of the same image a week apart
can differ**. A failure may be Claude Code's change, not the repository's.

A fuller test gives the agent a tool, by `dependencies`, and asks it to use it: the scaffold tool
is enough.

## What it needs from the strategy

The same as the OpenRouter agent, and:

| Need | Why |
|---|---|
| A long time limit on the first message | the npm install |
| 512 MiB for the agent under test | its own floor |
| A tool to hand the agent | to see it call one |

## What cannot be automated

- **The credential.** A Claude plan or an Anthropic key is a person's, and paid. The OAuth token
  is made on a signed-in machine, by hand.
- It is put in again after every rebuild of the agent, and passes through the driver's log.
- A model's reply is not exact.

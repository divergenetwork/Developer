# diverge-codex-unofficial

**Verdict:** the same shape as the Claude Code agent. An agent can build it and prove it starts.
A real run needs a Codex token or an OpenAI key from a person, put in again after every rebuild.

Read [diverge-openrouter-unofficial](diverge-openrouter-unofficial.md) first: the keyring works
the same way, and only the differences are here.

## What it is

A harness that drives the Codex CLI's app server, one for each run. Agent 1.0.1 and keyring 1.0.1,
both released, under the `ronald` namespace.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `codex-unofficial-agent` | agent | all nine required: `model`, `keyring_manager`, `effort`, `reasoning_summary`, `verbosity`, `web_search`, `sub_agents`, `image_generation`, `dependencies` | 512 MiB / 1 GiB |
| `codex-unofficial-keyring` | tool, scope `template`, with an API | `codex_agent_digest` | 128 MiB / 256 MiB |

What differs from the OpenRouter agent:
- **The credentials:** Codex access tokens of a ChatGPT plan, and at most one OpenAI API key.
- **The keyring's tools:** `set_codex_api_key`, `add_codex_access_token`,
  `delete_codex_access_token`, and three that list tokens and runs.
- **Codex is in the image, pinned** to one version, installed with npm at build time. So a run is
  the same from one week to the next, which the Claude Code agent's is not.
- **The runtime is Debian**, with node, npm, python and git.
- **Every argument is required.** A test states all nine.

## To develop it in a sandbox

- **Build context:** the repository root.
- **Size:** the full Rust build on the Debian `rust` image, a Debian runtime with an apt install,
  and the Codex download from npm. Gigabytes of memory, tens of gigabytes of disk.
- **Unit tests:** none.
- **Order:** keyring, its digest into the agent, agent.

## To test it

As the OpenRouter agent, with these changes:
1. The driver calls `add_codex_access_token` or `set_codex_api_key`.
2. The agent under test:

   ```json
   { "model": "…", "keyring_manager": false, "effort": "medium", "reasoning_summary": true,
     "verbosity": "medium", "web_search": "disabled", "sub_agents": false,
     "image_generation": false, "dependencies": [] }
   ```
3. The driver's `list_codex_access_token_runs` shows the run as `success`.

`web_search`, `sub_agents` and `image_generation` are each a run of their own to test, and
`image_generation` needs a token of a paid ChatGPT plan, not an API key.

## What it needs from the strategy

The same as the OpenRouter agent, and:

| Need | Why |
|---|---|
| 512 MiB for the agent under test | its own floor |
| A tool to hand the agent | to see it call one |

## What cannot be automated

- **The credential.** A ChatGPT plan or an OpenAI key is a person's, and paid.
- It is put in again after every rebuild of the agent, and passes through the driver's log.
- A model's reply is not exact.

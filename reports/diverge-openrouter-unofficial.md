# diverge-openrouter-unofficial

**Verdict:** an agent can build it and prove it starts. A real run needs an OpenRouter key from a
person, put in again after every rebuild of the agent. It is the lightest of the three model
agents, and the one to prove the pattern with.

## What it is

A chat-completions loop against OpenRouter, with no vendor CLI. Agent 1.0.2 and keyring 1.0.1,
both released, under the `ronald` namespace.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `openrouter-unofficial-agent` | agent | `model`, `keyring_manager` (required); `system_prompt`, sampling and routing options, `dependencies` (optional) | 128 MiB / 1 GiB |
| `openrouter-unofficial-keyring` | tool, scope `template`, with an API | `openrouter_agent_digest` | 128 MiB / 256 MiB |

How the key reaches the agent:
- **No argument is a credential.** The key is kept in the keyring.
- The agent pins the keyring's digest in its source and declares it as a dependency, with its own
  image digest as the keyring's argument. So there is **one keyring for each agent image**.
- The agent asks the keyring's API for the key at each run, and reports how the run went.
- The key is **put in through the keyring's MCP tool**, `set_openrouter_api_key`. The keyring
  serves that to any caller but an agent of the agent image whose template says
  `keyring_manager: false`.
- An agent with an empty keyring cannot run. So the first key is put in by **another agent** that
  declares the same keyring.

## To develop it in a sandbox

- **Build context:** the repository root, for both images.
- **Size:** about 345 crates in release, on Alpine for both. Gigabytes of memory, tens of
  gigabytes of disk.
- **Unit tests:** none.
- **Order:** the keyring first; its digest into `KEYRING_DIGEST` in the agent; then the agent. If
  only the agent changed, it keeps declaring the released keyring, which the provider pulls from
  the registry.

## To test it

1. Build and push the agent. Take its digest.
2. Deploy a **driver agent** that declares the keyring with
   `{"openrouter_agent_digest": <the agent's digest>}`, and whose script calls
   `set_openrouter_api_key` with the key when messaged. Message it.
3. Deploy the agent under test: `{"model": "<vendor/name>", "keyring_manager": false}`.
4. Message it: "reply with the word pong".
5. Read its log for the reply, and have the driver call `list_openrouter_api_key_runs`: the run
   is there as `success`.

Without a key, steps 1 and 3 still show something: the agent registers, declares its keyring, and
refuses the run saying it has no key.

A cheap or free model keeps the cost of step 4 near nothing.

## What it needs from the strategy

| Need | Why |
|---|---|
| Deploy an agent with any arguments | the agent under test, and the driver |
| A driver agent that declares a dependency and calls it | the only way to put the key in |
| The agent's own digest, given to the driver | it is the keyring's argument |
| A secret a person supplies | the OpenRouter key |
| Message an agent and wait | the run |
| Read a dependency tool's log | the keyring's |

## What cannot be automated

- **The key.** A person has it. And **every rebuild of the agent is a new digest, so a new, empty
  keyring**: the key is put in again each time.
- **The key passes through an agent's tool call**, the driver's, and so through that agent's log
  and, if it is written into the driver's script, through its template's arguments. That is how
  the keyring is made to work, for a person's own agent too. A test key should be one with a small
  limit, that is cheap to lose.
- A model's reply is not exact. The test asks for one word and looks for it.

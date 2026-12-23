# diverge-codex-unofficial

**Verdict:** PASS. An agent with the toolset in [TOOLS.md](TOOLS.md) and Puppeteer can develop
both images and test them, with the same fixture as the OpenRouter agent and the plan's limits
left to fixed-answer tests. A person makes a Codex access token of a ChatGPT plan, or an OpenAI
key, and pays for the runs.

Nothing was run. This is from reading the source on 2026-12-09. The keyring works as in the
[openrouter report](diverge-openrouter-unofficial.md): read that first, the differences are here.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `codex-unofficial-agent` 1.0.1 | agent, lazy, chat only (image, audio; no file) | all nine required: `model`, `keyring_manager`, `effort`, `reasoning_summary`, `verbosity`, `web_search`, `sub_agents`, `image_generation`, `dependencies` | 512 MiB / 1 GiB |
| `codex-unofficial-keyring` 1.0.1 | tool, lazy, scope `template`, with an API | `codex_agent_digest` | 128 MiB / 256 MiB |

- The keyring is found as in the openrouter report: `KEYRING_DIGEST` in `src/keyring.rs:42`, and
  the agent's own digest as the keyring's argument. A rebuild of either is a new, empty keyring.
- **The credentials:** any number of Codex access tokens (`at-…`, or an Agent Identity JWT), each
  a ChatGPT plan's, and at most one OpenAI API key. Six tools: `set_codex_api_key`, `add_`,
  `list_` and `delete_codex_access_token(s)`, and two that list runs.
- **A run tries credentials in the keyring's order**, one `codex app-server` each: a token in the
  environment, the key by `account/login/start`. A failure is judged by its kind
  (`src/run/judge.rs`), reported, and the next credential is tried on the same thread.
- **Codex is in the image**, pinned at 0.173.0 in the `Containerfile`. Nothing is installed at
  start. So a third thing is pinned: Codex's version.
- No sign-in flow runs in a container: no browser is needed in Diverge.

## To develop it in a sandbox

- **Build context and order:** as in the openrouter report: keyring, `push_image`, its digest into
  `KEYRING_DIGEST`, agent, `push_image`. Each to every provider (rule 7).
- **Size:** a Rust release build on Debian, a Debian runtime with node, npm, python and git, and
  Codex from npm at build time. Gigabytes of memory, tens of gigabytes of disk at `deploy_sandbox`.
- **Tests:** none in the repository. `run_in_image` with the Rust image runs `cargo check`,
  `--schema` against `.diverge/DIVERGE.md`, and the tests worth adding. `judge()` and
  `config::render()` are pure: every failure kind, and every argument's line of `config.toml`.
  `src/credentials/usage.rs` and `src/appserver/protocol.rs` take recorded notices.

## To test it

Steps 1 to 10, 12, 13, 16 and 17 of the openrouter report apply, with these names and changes.

1. The template's argument is `codex_agent_digest`. A test agent states all nine arguments:
   `{"model": "…", "keyring_manager": false, "effort": "medium", "reasoning_summary": true,
   "verbosity": "medium", "web_search": "disabled", "sub_agents": false,
   "image_generation": false, "dependencies": []}`. `deploy_agent` with one left out is refused.
2. `exec` runs `/usr/local/bin/codex-native --version` (0.173.0), and lists `/usr/share/doc/codex`.
3. Credentials, by `call_tool` as the puppet: add a token twice (one `id`); list (id, last four
   characters, usage); delete (its runs go); runs of an `id` that is gone (an error); set the key.
4. The key alone: `message_agent`, and the key has a run `success`. A made-up token and the real
   key: a notification naming `codex_access_token <id> (…last four)`, then the answer; the token
   has a run `authorization_failure`. With nothing left to try, the last notification is fatal.
5. A real token: after a run, `list_codex_access_tokens` shows `used`, `resets_at`, `reported_at`.
6. Arguments, one agent each. Just after a run, `exec` reads `/root/.codex/config.toml`: the
   model, effort, summary, verbosity, web search, `[agents]`, `[features]`, the excluded
   variables, the one MCP server. In the log: `assistant_reasoning` with `reasoning_summary`; a
   search with `web_search`; entries with `parent_tool_call_id` with `sub_agents`; an image with
   `image_generation`, under a paid plan's token.
7. The model is asked to run `env`: no credential variable is in it.
8. Content: a small PNG block is taken. A short audio block is taken by a model whose catalog
   hears audio, and refused, kind `content`, by one that does not.
9. A message during a run is steered into the running turn, and said back when Codex echoes it.
10. Restart: the next message resumes the thread, from the rollouts in the instance database.
11. The fixture: reports with `usage`; a `usage_limited` report adds the model to `exhausted`, that
    token is left out for that model and still handed out for another; `query_database` moves
    `resets_at` into the past and the token reads unused again.

## Fixtures it needs

- **The keyring caller** of the openrouter report, given `codex_agent_digest` and
  `keyring_manager`. Usage, per-model exhaustion, resets and the order of tokens are reached no
  other way without a spent plan.
- **A tool to call**, from the tool scaffold, with one slow call.

## What a person does

| Step | How often |
|---|---|
| Signs in to GitHub for `add_github_account` | once |
| Makes a Codex access token in their ChatGPT account, and answers `ask_person` with it | once; the agent puts it in again after each rebuild |
| Holds a paid ChatGPT plan, for `image_generation` and for usage figures | once |
| Makes an OpenAI key for the test, with a small limit | once |
| Makes a key at its spend limit, for `usage_limited` on the key | once, where they can |
| Pays for the key's runs | per run |
| Revokes the token and the keys | once, at the end |
| Decides a release: a real one, in the `ronald` namespace (rule 5) | per release |

A plan's token has no limit of its own (rule 4), and it is in four logs. Most steps need only the
key: the token is for steps 5 and 6.

## What is not tested, and why

Each is listed in TOOLS.md, under "What no toolset here does" unless another section is named.

- **A plan at its limit, a model's own limit, and a credential that fails in the middle of a run**
  (the thread resumed on the next app-server, the empty turn): a vendor does not fail on demand.
  Fixed answers with `run_in_image` stand in. Codex is open source, so the answers can be taken
  from the protocol the README names, at the pinned version.
- **What Codex sends OpenAI**: not seen. `config.toml` is the nearest thing, and it is read.
- **What the civilization stops first, and the civilization failing**: as in the openrouter report. A file
  block is among them: the image says it takes none.
- **Codex or the container dying during a run**: "Restarts", and "What Diverge must gain", 1.
- **The arm64 build**: another platform.

## Found in the repository

- **Nothing checks the three things the README says to compare when the pin moves**: the
  app-server protocol, the `config.toml` keys, and how Codex signs in. A new pin is tested only by
  running it. The pure functions above would catch most of it in a build.
- **Every argument is required** (`src/agent/agent.rs:17`, with `deny_unknown_fields`). That is
  strict and good, and it means any new argument breaks every template already made.
- The keyring is dropped from `dependencies` only when wholly equal (`src/main.rs:387`), as in the
  openrouter report.
- Tokens and the key are plain text in Postgres (`codex-unofficial-keyring/src/store.rs:55-59`),
  and are tool arguments, so the civilization's log keeps them. Any agent that declares the keyring with
  the two digests can add, delete or replace them.
- Every rebuild leaves the old keyring's database, with its credentials, until it is deleted.
- `image_generation` works only under a paid plan's token, to a model that takes images in
  (`src/agent/agent.rs:44-48`). With the key the model has no way to make one: a test with the key
  alone passes without having tested it.
- No tests.

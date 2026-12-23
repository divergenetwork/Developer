# diverge-cc-unofficial

**Verdict:** PASS. An agent with the toolset in [TOOLS.md](TOOLS.md) and Puppeteer can develop
both images and test them, with the same fixture as the OpenRouter agent and more left to
fixed-answer tests. A person makes a Claude Code token on their own machine, or an Anthropic key,
and pays for the runs.

Nothing was run. This is from reading the source on 2026-12-09. The keyring works as in the
[openrouter report](diverge-openrouter-unofficial.md): read that first, the differences are here.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `cc-unofficial-agent` 1.0.1 | agent, lazy, chat only (image; no audio, no file) | `model`, `keyring_manager` (required); `tools`, `thinking`, `effort`, `dependencies` | 512 MiB / 1 GiB |
| `cc-unofficial-keyring` 1.0.1 | tool, lazy, scope `template`, with an API | `cc_agent_digest` | 128 MiB / 256 MiB |

- The keyring is found as in the openrouter report: `KEYRING_DIGEST` in `src/keyring.rs:44`, and
  the agent's own digest as the keyring's argument. A rebuild of either is a new, empty keyring.
- **The credentials:** any number of Claude Code OAuth tokens, each made by `claude setup-token`,
  and at most one Anthropic API key. Six tools: `set_anthropic_api_key`,
  `add_`, `list_` and `delete_claude_code_oauth_token(s)`, and two that list runs.
- **A run tries credentials in the keyring's order**: tokens least used first, those exhausted for
  the model left out, the key last. A credential that fails is reported, and the next is tried.
- **Claude Code is not in the image.** The first agent installs the latest from npm at
  registration, unpinned, and keeps it in the image's database. The others unpack it. It is
  checked for a newer version once it is 48 hours old.
- No sign-in flow runs in a container: no browser is needed in Diverge.

## To develop it in a sandbox

- **Build context and order:** as in the openrouter report: keyring, `push_image`, its digest into
  `KEYRING_DIGEST`, agent, `push_image`. Each to every provider (rule 7).
- **Size:** the heaviest of the three: a Rust release build on Debian, and a Debian runtime with
  node, npm, python and git. Gigabytes of memory, tens of gigabytes of disk at `deploy_sandbox`.
- **Tests:** none in the repository. `run_in_image` with the Rust image runs `cargo check`,
  `--schema` against `.diverge/DIVERGE.md`, and the tests worth adding: Claude Code's records
  (`src/response/`, about 7,000 lines read strictly), a refusal for usage, and an unknown record.

## To test it

Steps 1 to 10, 12, 13, 16 and 17 of the openrouter report apply, with these names and changes.

1. The argument is `cc_agent_digest`. A test agent: `{"model": "…", "keyring_manager": false}`.
2. The first `message_agent` needs a `timeout_seconds` of minutes: npm installs Claude Code. Then
   `exec` runs `/var/lib/diverge-cc/claude-code/bin/claude --version`, and `query_database` reads
   the `claude_code` row in the image's database: version, generation, `updated`.
3. The cache, each followed by `restart_deployment` (it waits for `undeployed`) and a message:
   - `query_database` sets `updated` 49 hours back: the row is touched, the generation is the same.
   - also sets `version` to an old one: a new install, a new generation.
   - deletes both tables' rows: a first install again.
   - two agents, empty cache, `message_agent` with `wait` false to both: generation 1, not 2.
4. Credentials, by `call_tool` as the puppet: add a token twice (one `id`); list (id, last four
   characters, usage); delete (its runs go); runs of an `id` that is gone (an error); set the key.
5. A made-up token and the real key: `message_agent` shows a notification naming
   `claude_code_oauth_token <id> (…last four)`, then the answer. The token has a run
   `authorization_failure`, the key a run `success`.
6. A real token: after a run, `list_claude_code_oauth_tokens` shows its `usage`, reported.
7. Only a made-up token: the last notification is fatal. An empty keyring: kind `credentials`.
8. Arguments: `tools.bash` true, asked to run a command, and absent, where it cannot. `thinking`
   and `effort`: `assistant_reasoning` in the log. During a run, `exec` reads Claude Code's
   command line from `/proc`: `--model`, `--tools`, `--thinking`, `--effort`, `--resume`.
9. Content: a small PNG block is taken. Audio is answered `unsupported_modalities`.
10. A message during a run is written to Claude Code and answered in the same run.
11. Restart: the next message resumes the session, laid down again from the instance database.
12. The fixture: reports with `usage`; then `list_…_tokens` shows it; a `usage_limited` report adds
    the model to `exhausted` and that token is left out of the next credentials answer;
    `query_database` moves `resets_at` into the past and the token reads unused again.

## Fixtures it needs

- **The keyring caller** of the openrouter report, given `cc_agent_digest` and `keyring_manager`.
  It matters more here: usage, exhaustion, resets and the order of tokens are reached no other way
  without a spent plan.
- **A tool to call**, from the tool scaffold, with one slow call.

## What a person does

| Step | How often |
|---|---|
| Signs in to GitHub for `add_github_account` | once |
| Runs `claude setup-token` on a machine signed in to a Claude plan, and answers `ask_person` | once; the agent puts it in again after each rebuild |
| Makes an Anthropic key for the test, with a small limit | once |
| Makes a key of an account with no credit, for `usage_limited` on the key | once, where they can |
| Pays: the plan, and the key's runs | the plan once, the key per run |
| Revokes the token and the key | once, at the end |
| Decides a release: a real one, in the `ronald` namespace (rule 5) | per release |

A plan's token has no limit of its own (rule 4), and it is in four logs. Most steps need only the
key: the token is for step 6.

## What is not tested, and why

Each is listed in TOOLS.md, under "What no toolset here does" unless another section is named.

- **A plan at its limit, and a credential that fails after the model spoke** (the resumed session
  and the `Continue.` text): a vendor does not fail on demand. Fixed answers with `run_in_image`
  stand in, and they are the repository's own reading of the records.
- **npm unreachable**, where the cached install is used as it is: a network that is cut.
- **What Claude Code sends Anthropic**: not seen.
- **What the civilization stops first, and the civilization failing**: as in the openrouter report.
- **Claude Code or the container dying during a run**: "Restarts", "What Diverge must gain", 1.
- **The arm64 build**, and installs kept apart by architecture: another platform.
- **The next Claude Code.** The install is the latest: what passed today is not what runs tomorrow.

## Found in the repository

- **No version of Claude Code is pinned.** A test failure may be Claude Code's change. The same
  image is two programs a week apart. `src/agent/tools.rs:41` still speaks of "the pinned build".
- **The credential is in Claude Code's environment** (`src/credentials/mod.rs:49-55`), and nothing
  in the harness hides it from the commands the model runs. With `tools.bash` on, the model may
  print it, into the agent's log. The Codex harness excludes its variables; this one does not.
  Whether Claude Code hides it itself was not checked.
- **Every start unpacks the install.** It is held for one container's life
  (`src/install/mod.rs:56-63`), and a lazy agent stops ten seconds after its run by default.
- **Every rebuild of the agent installs from npm again**, into a new image database. The old one,
  with its archive, stays until it is deleted.
- `Agent` has no `deny_unknown_fields` (`src/agent/agent.rs:25`): a misspelt `tools` or `thinking`
  is silently off.
- The keyring is dropped from `dependencies` only when wholly equal (`src/main.rs:461`), as in the
  openrouter report.
- Tokens and the key are plain text in Postgres, and are tool arguments, so the civilization's log keeps
  them. Any agent that declares the keyring with the two digests can add, delete or replace them.
- No tests, where the strict reading of Claude Code's records is the part most likely to break.

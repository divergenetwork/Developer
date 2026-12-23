# diverge-openrouter-unofficial

**Verdict:** PASS. An agent with the toolset in [TOOLS.md](TOOLS.md) and Puppeteer can develop
both images and test every behaviour, with one fixture and the items listed at the end. A person
signs in to GitHub once, hands over an OpenRouter key made for the test, and pays for the runs.

Nothing was run. This is from reading the source on 2026-12-09.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `openrouter-unofficial-agent` 1.0.2 | agent, lazy, chat only (image, audio, file) | `model`, `keyring_manager` (required); `system_prompt`, `dependencies`, and 17 sampling and routing options | 128 MiB / 1 GiB |
| `openrouter-unofficial-keyring` 1.0.1 | tool, lazy, scope `template`, with an API | `openrouter_agent_digest` | 128 MiB / 256 MiB |

- The agent declares its keyring itself at registration (`src/keyring.rs:58-71`): the digest in
  `KEYRING_DIGEST`, extras 0, no provider, no mount, and one argument, the agent's own image digest.
- So two things are pinned: the keyring's digest in the agent's source, and the agent's digest in
  the keyring's argument. **A rebuild of either image is a new, empty keyring.**
- The keyring serves `set_openrouter_api_key` and `list_openrouter_api_key_runs` to every caller
  but an agent of the agent's image whose template says `keyring_manager: false`. Its API,
  `POST /api/credentials` and `POST /api/reports`, answers only an agent of that image.
- A run asks the keyring for the key at its start, and reports `success`, `authorization_failure`
  (401) or `usage_limited` (402) at its end, once.

## To develop it in a sandbox

- **Size and context:** `deploy_sandbox` with gigabytes of `extra_memory` and tens of gigabytes of
  `extra_disk`: a release build of a few hundred crates each. The context is the repository root.
- **Order:** `build_image` the keyring, `push_image` it to every provider (rule 7), and take the
  digest `push_image` answers. Write it into `KEYRING_DIGEST` with `bash`, uncommitted. Then
  `build_image` and `push_image` the agent. If only the agent changed, the keyring is not rebuilt.
- **Tests:** the repository has none. `run_in_image` with the Rust image runs `cargo check`, each
  program's `--schema` (compared with `.diverge/DIVERGE.md`), and the tests worth adding: what each
  argument serialises to, and `status()` (`src/main.rs:428`), which maps 401 and 402.

## To test it

K is the keyring's pushed digest, A the agent's. The keyring template is `{image K with the
registry reference, extra_memory 0, extra_disk 0, arguments {"openrouter_agent_digest": A}}`.

1. `read_image_document` on K and A: type, mode, scope, schema, memory, disk.
2. `deploy_agent` A with `{model, keyring_manager: false}`. `message_agent`: the run is refused,
   error kind `credentials`. This start also makes the keyring the caller's own.
   `dependency_template_id` on the template equals the id `get_deployment` shows.
3. `ask_structured_decision`: `no_structured_decisions`. `fetch`, surface `api`,
   `POST /api/credentials`: 403, "not an agent".
4. `ask_person` for the key. `create_puppet` (eager) with the template in `dependencies`,
   `start_autonomous_run`, `list_tools` (two tools, prefixed with the id's first 8 characters),
   `call_tool` `…_set_openrouter_api_key`.
5. `message_agent` "reply with the word pong": the log has the reply. `call_tool`
   `…_list_openrouter_api_key_runs`: one run, `success`. `read_log` on the keyring shows each
   `call` and its caller; on the agent, a `command` entry for each API request.
6. Negatives, by `call_tool`: an empty key; `limit` 0 and 1001; `before_index` paging. Set the key
   again: the old key's runs are gone. A second puppet with the same template shares the keyring;
   one with another digest as the argument gets a separate, empty one.
7. A made-up key, then `message_agent`: a fatal notification, and a run `authorization_failure`,
   `partial: false`. Put the real key back.
8. Tool use: `deploy_scaffold` a tool, build and push it, name it in the agent's `dependencies`.
   Ask the agent to call it: `assistant_tool_call` and `tool_response` in its log, `call` in the
   tool's. Also list the keyring itself in `dependencies`: `get_deployment` shows it once.
9. `message_agent` with `wait` false during the tool's slow call, then a second: it joins the run.
10. `keyring_manager: true`: a second `deploy_agent`, asked to call the keyring's list tool. The
    keyring's log names that agent as caller, and has the `command` that read its template.
11. Options: `system_prompt`, `reasoning`, `max_tokens`, `stop`, seen in the reply and the log.
    Image, audio and file blocks in `message_agent`'s `content`, each a few bytes of base64.
12. Restart: `restart_deployment` on the agent waits for `undeployed`; the next message recalls the
    last, and `query_database` reads the conversation row. `end_run`, then `read_log` with
    `wait_for` `undeployed` on the keyring, then a run: the key is still there.
13. A failing store: while a puppet's run holds the keyring up, `query_database` renames the key
    table: the run is refused, kind `keyring`, 503. Rename it back before the keyring stops.
14. The fixture (below): every API answer, and the exact tool list under each `keyring_manager`.
15. With the person: a key with no credit (`usage_limited`); a key revoked mid-run (`partial: true`).
16. The released pair: `deploy_agent` with `references`, a message first (step 2), then
    `create_puppet` with `references` in the dependency, then steps 4 and 5.
17. Clean up: `delete_deployment` each agent and tool, `delete_puppet`, then `list_databases` and
    `delete_database` for every keyring database made: one per agent digest, each holding a key.
    After every rebuild of either image, steps 2 and 4 are done again with the new digests.

## Fixtures it needs

- **A keyring caller.** An agent from `deploy_scaffold` that declares the keyring with its own
  digest as the argument, asks for `api` over its dependency tools, takes `keyring_manager`, and
  makes the API request or MCP exchange a message tells it to. Deployed with `true` and `false`.
  It shows `204`, both `400`s, `404` for a replaced key, `403` for another image, and no tools.
- **A tool to call**, from the tool scaffold, with one slow call.

## What a person does

| Step | How often |
|---|---|
| Signs in to GitHub for `add_github_account` | once |
| Makes an OpenRouter key for the test, with a small limit, and answers `ask_person` with it. It is not secret (rule 4): it is in four logs | once; the agent puts it in again after each rebuild |
| Makes a key with no credit, for `usage_limited`, and revokes a key during a run, for `partial: true` | once per full pass |
| Pays for the runs: a cheap or free model keeps it near nothing. Revokes the test keys at the end | per run; once |
| Decides a release: it is a real one, in the `ronald` namespace the source names (rule 5) | per release |

## What is not tested, and why

Each is listed in TOOLS.md, under "What no toolset here does" unless another section is named.

- **What the agent sends OpenRouter**, option by option: not seen. Serialisation tests with
  `run_in_image` stand in. Nor other vendor failures: an error mid-stream, a network that is cut.
- **What the civilization stops first**: the program's own refusal of a structured decision, of a run of
  its own, of a second run beside one, of a second registration, and the keyring's `409`.
  **The civilization failing**: no keyring found, forbidden, no API, a lost connection, a lost report.
- **A person or a tool calling the keyring's MCP tools**: a caller the civilization cannot produce.
- **The container stopping during a run, and a caller that leaves the stream**: "Restarts", and
  "What Diverge must gain", 1.
- **The arm64 build**: another platform.

## Found in the repository

- `src/main.rs:26-28` still says "the key is not fetched from anywhere, it was registered". It is
  asked of the keyring at every run. Left over from 1.0.0, when the key was an argument.
- The agent drops a listed copy of its keyring only if the whole template is equal, references
  included (`src/main.rs:490`). The same keyring listed with other references has the same id and
  stays, and the civilization refuses a template declared twice. Read, not run.
- `Agent` has no `deny_unknown_fields`, and its schema no `additionalProperties: false`. A misspelt
  optional argument is silently ignored.
- `status()` knows 401 and 402 only: any other refusal of a key is told to nobody. And a
  conversation that fails to save mid-stream ends the run with no report (`src/main.rs:377-380`).
- The key is a tool argument, so the civilization's log keeps it, and it is plain text in Postgres
  (`store.rs:33`). Any agent that declares the keyring with the two published digests can replace
  the key and list its runs (`caller.rs:55-56`). Every rebuild leaves the old database, key and all.
- No tests. `.diverge/DIVERGE.md` is copied by hand from `--schema`, and nothing checks it. Nothing
  checks either, before the agent is released, that `KEYRING_DIGEST` is one the registry holds.

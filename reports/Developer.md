# Developer

**Verdict:** PASS against [`TOOLS.md`](TOOLS.md). An agent with that toolset and Puppeteer can
develop all four images and test every behaviour that `TOOLS.md` does not itself list as untestable.
A person signs a GitHub account in after each rebuild of Developer, signs a registry account in once,
and holds the rights a release needs.

**Out of date in one part.** After this was written, pushing moved: `push_image`, `list_providers`,
`list_images`, `merge_images` and `delete_image` are Developer's, the sandbox serves an API for
them, and the sandbox's `publish_image` and Developer's `/api/registry-credentials` are gone. The
steps below that name those as the sandbox's describe the source as it was.

Nothing was run: this is from reading the source on 2026-12-09. Nothing marked `new` or `changed` in
`TOOLS.md` is built. P1 and P2 are eager puppets in a run (`create_puppet`, `start_autonomous_run`).

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `developer` | tool, lazy, instance; has an API | `namespace` (required) | 128 MiB / 256 MiB |
| `developer-sandbox` | tool, lazy (eager proposed) | `developer_template`, `developer_index` | 128 MiB / 1 GiB |
| `scaffold-tool` | tool, lazy, instance; frontend and API | `greeting` | 256 MiB / 256 MiB |
| `scaffold-agent` | agent, lazy, no model | `greeting`, `dependencies` | 256 MiB / 256 MiB |

- Developer pins two digests: the sandbox image (`Developer/src/sandbox.rs:39`, a placeholder), and
  the identity tool 1.0.2 (`identity.rs:50`), which some agent must declare with its namespace.
- Developer deploys a sandbox only as a standalone tool (`register.rs:31-39`). The sandbox names its
  Developer by template id and index, asks for `api` over that one tool, and carries both scaffolds.
- Developer keeps accounts and sandboxes in its image's database, by namespace (`store.rs:109`). The
  sandbox keeps paths, bash state, pushes and the active account in its own (`persist.rs:113`).

## To develop it in a sandbox

- **Sandbox:** `deploy_sandbox` with gigabytes of `extra_memory` and tens of `extra_disk`. `bash`:
  `gh repo clone`, then `persist_path` on the clone.
- **Build contexts:** the repository root for `developer` and `developer-sandbox`; each scaffold's own.
- **Unit tests:** 33 in Developer, 71 in the sandbox, 4 and 6 in the scaffolds. `run_in_image` on the
  pinned `rust:1.98.0-alpine3.24`, the clone mounted: `apk add build-base bash`, then
  `cargo test --locked`. Some sandbox tests need Linux and real bash. `--schema` is run the same way.
- **Order:** `build_image` the sandbox, `push_image` to each provider, put the pushed digest in
  `sandbox.rs`, then build and push Developer. A scaffold change means a new sandbox image.
- **Release:** `gh workflow run` for the sandbox, read its digest from the run, pin it, then Developer.

## To test it

### scaffold-tool
1. `read_image_document`. `deploy_tool` twice with `name`, `attach_to` P1; once more with `expose`.
   `get_deployment`: no permissions, the exposure's URL.
2. P1 `list_tools`, `call_tool` `hello`, `greetings`, `civilization_version`. The second tool has its own
   greetings. A `greeting` argument changes the words; an unknown argument is the last start error.
3. `fetch` `api`: GET and POST `/api/greetings` (201, greeter "a tool"). `fetch` `frontend`:
   `/frontend` (redirect), `/frontend/`, `/frontend/api/greetings`.
4. `fetch` `public`: 403 on both doors. `exec` with `wget` on the loopback: 403 for no caller.
5. Named caller: a scaffold agent deployed with `name`, `message_agent` `call <tool>_hello {}`.
6. As a dependency: `deploy_agent` with `dependencies`, `dependency_template_id`, `read_log`.
7. `restart_deployment`, `greetings` again, `query_database`, `delete_deployment`.
8. Release: `deploy_scaffold`, `gh repo create`, `create_registry_repository`,
   `add_registry_publisher`, `gh workflow run`, `deploy_tool` with `references`.

### scaffold-agent
1. `deploy_agent` twice: one with `name`, one with `greeting` and `dependencies`. `get_deployment`.
2. `message_agent`: the greeting, both counters (the second agent shows the image's), the tools list.
3. `civilization`; `call <tool> {…}`, with bad arguments, and of no such tool.
4. `later`, then `read_log` `wait_for` "a run of my own".
5. Mid-run: attach a sandbox image; `message_agent` `wait` false with `call …_bash` and a `sleep`,
   then a second message. One run answers both.
6. `ask_structured_decision` with a noul, a choice and a score: even probabilities.
7. `exec` with `wget` on the loopback: `/run` while busy (409), empty (400); `/enqueue` with no run.
8. `restart_deployment`: the counters go on. `delete_deployment`, `delete_database`.

### developer-sandbox
1. `deploy_tool` with `{}`, and with a Developer under test's template and index, `attach_to` P1.
   Bad arguments are the last start error. `get_deployment`: two grants, or three.
2. P1 `bash`: channels, `cd` and `export` kept, exit code, timeout, cut output. Lock timeout: a
   scaffold agent holds channel 0 with a `sleep` while P1 calls it.
3. `deploy_scaffold` both types and its refusal; the three persist tools and each refusal.
4. `build_image` (small, failing, with `mounts` and `build_args`, then a scaffold), `list_images`,
   `image_cache_size`, `clear_image_cache`, `buildah_version`, `buildah_info`, `run_in_image`.
5. `list_providers`, `push_image` twice (`pushed` true, then false), an unknown provider. Then
   `describe_providers`, `deploy_tool` of the digest, and `query_database` for the push told.
6. `restart_deployment` (detach, wait, attach): paths restored, bash state kept, `exec` at once after.
   `query_database` damages a kept path: `restored` false, tools refuse, `delete_persisted_path`.
7. GitHub: signed out with `{}`; with a Developer, `gh auth status`, `gh auth switch`, a commit, a
   restart keeps the choice; `remove_github_account` and a restart forget it.
8. `publish_image`: a digest not pushed, no Developer, no repository, then a real one.

### developer
1. Built with the placeholder first: `deploy_tool`, and P1's `deploy_sandbox` answers "no image".
2. `deploy_tool` twice with one namespace and once with another, `attach_to` P1 and P2. A bad
   namespace is the last start error. `get_deployment`: its grants.
3. `deploy_sandbox` refused: called by a scaffold agent that declares it, and by the tool fixture.
4. P1 `deploy_sandbox` with `provider`, `list_tools`, `list_sandboxes`, a duplicate and a bad name;
   P2 lists none; `delete_sandbox`. `list_deployments` shows the sandbox; `read_log` `types` command.
5. The delete that waits: `attach_tool` the sandbox to P2, P1 `delete_sandbox` (`retrying`),
   `list_sandboxes` (`deleting`), `detach_tool`, gone.
6. Owed at a start: `restart_deployment`, `query_database` plants a `deleting` row and ages a
   `deploying` one past 600 seconds, the next call, both gone.
7. `add_github_account`: a timeout of 0 and of 1; no recipient; then `answer_next_request` and the
   call naming the Developer in use (`whoami`): the text is in `list_requests`, the answer does not
   end the wait, and `listen_seconds` shows it withdrawn. A real sign-in, `list_github_accounts`,
   a second sign-in, `remove_github_account`. The other namespace has none.
8. `fetch` `api` with `answer` `shape`: `/api/github-accounts`; `/api/registry-credentials/…` for
   502, 404 and 200. `fetch` `public`: 403.
9. Registry: `create_puppet` with the identity tool as pinned, `call_tool` `add_account` and
   `set_account_username`; then the five registry tools and each refusal.
10. A Developer under test's new tools: P1 calls each. Its `ask_person` names the Developer in use.
11. `delete_deployment` with `created`, `list_databases`, `delete_database`, `delete_puppet`.

## Fixtures it needs

- **A caller that is a tool:** the scaffold tool, with arguments that name the Developer under test,
  `connect` asked for at its registration, and one tool that calls `deploy_sandbox`.
- **A named agent, and a second caller in flight:** the scaffold agent as it is.

## What a person does

| Step | How often |
|---|---|
| Signs a GitHub test account in at GitHub's device page | each rebuild of Developer; once to deny |
| Signs a test account in at the identity tool, and it takes a username | once for each test namespace |
| Revokes the test token, deletes test GitHub repositories | at the end |
| Holds the rights to run the release workflows and publish as `diverge` | each release |
| Releases the first sandbox and the first Developer | once, before any of this |

## What is not tested, and why

- **Restarts:** Developer stopped while its reaper holds a list open (`reaper.rs`, rule 5); the
  sandbox's container ending while it is attached.
- **What Diverge must gain, 2:** that no token is ever printed.
- **What no toolset here does:**
  - An account as caller (`the account …` in the scaffold tool), and its page in a browser.
  - A second registration; civilization refusals of what was granted (the `Forbidden` arms of
    `sandbox.rs`); a dead connection.
  - A provider that is disconnected, disabled, without a Store or full.
  - GitHub's and the registry's failures, an account signed out at its issuer: unit tests only.
  - The identity tool's own log; the multi-platform digests before they are published.

## Found in the repository

- **One tag for every Developer.** `developer-sandbox` is a constant (`sandbox.rs:57`). A Developer
  under test holds `delete` over the sandboxes of the one in use (`register.rs:81`). Rule 6 ends it.
- **The sandbox's digest is a placeholder** (`sandbox.rs:33-39`), and its template names no provider
  (`sandbox.rs:74`): no build deploys a sandbox yet, and one may land where its image is not.
- **The sandbox is lazy:** it loses its clone after ten idle seconds. `TOOLS.md` makes it eager.
- **The API answers any caller but the public** (`api.rs:65-73`). An image that declares `api` over
  a Developer reads every token of its namespace.
- **Tokens outlive a rebuild.** A new image has a new database; the old one, with its tokens, stays
  until it is deleted. `remove_github_account` revokes nothing.
- **Stale documents:** Developer's says "two things" and lists three, and does not say it must be a
  standalone tool. `reports/README.md` names Python-Agent as the driver, where `TOOLS.md` uses puppets.

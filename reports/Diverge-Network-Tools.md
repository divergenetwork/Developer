# Diverge-Network-Tools

**Verdict:** PASS. An agent with the toolset in [`TOOLS.md`](TOOLS.md) and Puppeteer can develop
both images and test every behaviour that can be reached from outside. A person signs one test
GitHub or Google account in after each rebuild of the identity tool, and gives up one fresh account
each time the setting of a username is to be seen to succeed.

Nothing was run. This is from reading the source on 2026-12-09.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `identity-diverge-network` 1.0.2 | tool, lazy, `template`, with an API | `namespace` (required) | 128 MiB / 256 MiB |
| `registry-diverge-network` 1.0.2 | tool, lazy, `template` | `namespace` (required) | 128 MiB / 256 MiB |

- The identity tool keeps accounts in its template's database: 8 MCP tools and 3 API routes.
- The registry tool has 23 MCP tools over `registry.diverge.network`, and keeps no account.
- The registry tool asks the identity tool's API for a token, through the civilization. It asks one tool
  only: the **dependency** template of the pinned digest, its own namespace, no extras, no provider.
- Pinned by digest: `IDENTITY_DIGEST` in `Registry-Diverge-Network/src/auth.rs:52`. The template id
  for `my-team` is also in a unit test (`auth.rs:242`) and in the registry tool's `DIVERGE.md`.
- The identity tool of a namespace exists once some agent declares it. A standalone identity tool
  has another database, and the registry tool never finds it.

## To develop it in a sandbox

- **Context:** the repository's root for both: `Identity-Diverge-Network/Containerfile` and
  `Registry-Diverge-Network/Containerfile`. Each copies the whole workspace.
- **Size:** a full Rust build. `deploy_sandbox` with `extra_memory` and `extra_disk` in gigabytes.
- **Unit tests:** 20 in the identity tool, 14 in the registry tool. No Containerfile has a test
  stage. `run_in_image` in the pinned `rust:1.98.0-alpine3.24` image, with the clone and a cargo
  cache mounted, after `apk add build-base`: `cargo test --locked -p <crate>`.
- **Order:** identity first. `build_image`, then `push_image` to every provider (rule 7): the digest
  it answers goes into `auth.rs:52`. `dependency_template_id` for `my-team` gives the id for
  `auth.rs:242` and the document. Then the tests, the build and the push of the registry tool.
- **Release:** `gh workflow run` for each. The published identity digest is read from the run with
  `gh` and pinned before the registry tool is released.

## To test it

Use a namespace made for the test, as `devtest-<random>`, and one test account (rule 5).

**Identity tool** (digest Di, template id T from `dependency_template_id`)

1. `read_image_document(Di)`. `create_puppet`, eager, with the template among `dependencies`.
   `start_autonomous_run`. `list_tools`: 8. `get_deployment` on T: the six grants it registered.
2. `call_tool list_accounts`: empty; `count: 0` refused.
3. `add_account`, no person: `recipients: {}` goes to nobody; `timeout_seconds: 0` refused; an
   unknown issuer refused; `timeout_seconds: 5` with `recipients` naming Developer (`whoami`) ends
   "nobody signed in". `list_requests` with `listen_seconds`, in the same turn: the page and the
   code, then withdrawn. `read_log` on T: the request, allowed.
4. An answer ends the request and not the wait: `answer_next_request` for T, then `add_account`
   with a short limit. It still ends "nobody signed in", and `list_requests` says answered.
5. A sign-in: `ask_person` says which test account to use, and answers who they are. `add_account`
   with `recipients.accounts` naming them. The person signs in. `list_accounts` has it.
6. `query_database` on T's database: the row; signed in again, the tokens change and `username` and
   `added` stay. Select no token column.
7. `set_account_username`: a bad name, a taken name, and an account that has one, each refused. The
   success, once, on a fresh account.
8. `add_identity` with one fixed name, twice: the login that makes, then the one that replaces. A
   bad `name` and an account with no username refused. `list_identities`: `on_civilization` true.
   `list_refresh_tokens`, then `delete_refresh_token` twice: true, then false.
9. The API, as a tool: `fetch`, `surface: api`, `GET /api/accounts`; both token routes with
   `answer: shape`; an unknown account and an unknown username, 404.
10. Signed out and renewed: `query_database` ages `access_expires`, or blanks the token. `fetch` of
    the token route then answers 409 or 502, as the issuer says.
11. The public: `deploy_tool(Di, expose: [{door: api}])`, the URL from `get_deployment`, then
    `fetch` with `surface: public`: 403. Bad arguments in `deploy_tool`: the start error in
    `get_deployment`.
12. `exec` in that tool, `wget` on the loopback: `/api/accounts` with no header and with a header
    that is not JSON, 403; a second `POST /register`, 409.
13. `remove_account`: true, then false. `end_run`, `delete_puppet`, `delete_deployment`,
    `delete_database`.

**Registry tool** (digest Dr, built with Di pinned)

1. `create_puppet`, eager, with the identity template exactly as pinned and the registry template,
   one namespace. `start_autonomous_run`. `list_tools`: 31. `get_deployment` on the registry tool:
   `api` over that one identity template, and `publish` over images.
2. As nobody, `call_tool` each of the ten reads on a public repository. Refused: `page: 0`,
   `count: 0`, a name with `/`, a private repository.
3. No identity tool: a second puppet declares Dr with a namespace nothing else uses.
   `create_repository` answers that the civilization has no identity tool to ask.
4. An account the identity tool does not keep: the 404, said. `a/b` as `account`: refused.
5. With the account signed in and named (identity steps 5 and 7): `create_repository`, private;
   `set_repository_visibility`; `add_publisher` (ids from `gh api` in the sandbox),
   `list_publishers`, `remove_publisher`.
6. `publish_image` with Dr and a tag. Then, with `account`: `list_tags`, `get_tag`,
   `list_manifests`, `get_image`, `get_image_readme`, `get_image_schema`. `set_diverge_version`, a
   version and `null`. `delete_tag` given a digest and `delete_manifest` given a tag refused, then
   each done. `publish_image` with no image, and with a digest in no Store, refused.
7. `star_repository`, `has_starred`, `unstar_repository` on the test repository.
8. The credential kept a minute: `remove_account` on the identity tool, then a change within 60
   seconds works, and one after it fails. The minute is waited out.
9. Both logs: `read_log` on the registry tool shows its API request and its publish, allowed.
10. `delete_repository`, or `delete_registry_repository`. Then as identity step 13.
11. The released pair: `create_puppet` with both published digests and `references`. Steps 2, 5
    and 10 again, read through what the tools answer.

## Fixtures it needs

None. A puppet is the agent that declares both tools, and Developer is the tool that calls the API.

## What a person does

- **Signs the test account in**, at GitHub or Google, with the code: once for each rebuild of the
  identity tool, and once more for the released digest. A new digest is a new template, with an
  empty database.
- **Gives a fresh account** for the success of `set_account_username`: once for each time that is
  to be seen. A username is for good.
- **Denies a sign-in** at the issuer, once, for "the sign-in was denied".
- **Says which providers are safe.** `add_identity` signs an identity in on the civilization's host.

## What is not tested, and why

Each is under "What no toolset here does" in `TOOLS.md`.

- **The issuer or a service failing**: most 502 answers, a code that expires unentered, a login
  held or signed in as another subject. *Make a vendor fail on demand.* The unit tests cover what
  is said of each.
- **A token renewed by exactly one of many callers.** What the issuer was sent is not seen.
- **`Forbidden` and `NoApi`** from the civilization, and a dead connection dialled again. *Make the
  civilization or a provider fail.* So is a provider with no Store, or none that uses the registry.
- **An account or an agent calling the API.** *Be a caller the civilization cannot produce.* The program
  admits every caller that is not the public alike (`api.rs:71-79`), so a tool stands for them.
- **The released identity tool's log and database**, where only a puppet declares it. *Read a
  released tool that only a puppet declares.* Its emptied database stays.
- **Undoing** the username, and the identity left on the civilization's host. *Undo what a test did
  outside Diverge.* One fixed identity name keeps that to one.
- **Another platform** than the sandbox's. The release workflow builds both.

## Found in the repository

- **Stale:** the README says the registry tool asks Identity-Diverge-Network 1.0.0. `auth.rs:49`
  and the registry tool's `DIVERGE.md` say 1.0.2.
- **Production only.** `SERVICE` and `REGISTRY` are constants (`identities.rs:97`,
  `registry.rs:9`). The SDK's `DIVERGE_IDENTITY_URL` is not read. Every test acts on the real
  identity service and the real registry.
- **The API admits any caller but the public** (`api.rs:71-79`). Whoever holds `api` over the tool
  holds every account of its namespace. The document says so; the grant must stay narrow.
- **`add_account` with no `recipients` asks everyone** the tool may ask (`sign_in.rs:132`), with
  the code. Whoever enters it adds their own account.
- **A pin in three places.** A new identity digest changes `auth.rs:52`, the id in `auth.rs:242`
  and the registry tool's document. Only the unit test catches one that was missed.
- **A sandbox digest is not the released one.** The registry tool that is tested pins another
  identity digest than the one that is released. Step 11 is what tests the released pair.
- **A declaration with a provider, a mount or extra memory is another tool**, and the registry
  tool answers only that the civilization has no identity tool (`auth.rs:190`).

# Developer

**Verdict:** an agent can develop it and test most of it alone. Two things need a person: signing
a GitHub account in, and signing a registry account in at the identity tool. It also has to be
able to test itself: a Developer under test that deploys a sandbox under test.

## What it is

One workspace, four images, none of them released.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `developer` | tool, with an API | `namespace` (required) | 128 MiB / 256 MiB |
| `developer-sandbox` | tool | `developer_template`, `developer_index` (optional) | 128 MiB / 1 GiB |
| `scaffold-tool` | tool, with a frontend and an API | `greeting` (optional) | 256 MiB / 256 MiB |
| `scaffold-agent` | agent, no model | `greeting`, `dependencies` (optional) | 256 MiB / 256 MiB |

Digests pinned in source: Developer names the sandbox image (still a placeholder) and the
identity tool, 1.0.2.

## To develop it in a sandbox

- **Build context:** the repository root for `developer` and `developer-sandbox`; each scaffold's
  own folder for the scaffolds.
- **Size:** the same full Rust build as everything else, plus `tar` and `zstd` (C code) in the
  sandbox. Gigabytes of memory, tens of gigabytes of disk.
- **Unit tests:** 33 in Developer, 64 in the sandbox, and tests in each scaffold. The sandbox has
  no Rust toolchain, so they run only inside a build stage of a Containerfile, or after the agent
  installs one. Seven of the sandbox's tests need Linux and real bash, which a build stage gives.
- **Order:** sandbox first, its digest into `Developer/src/sandbox.rs`, then Developer.

## To test it

**Scaffolds.** The easy case, and the first thing to prove the whole loop with.
- `scaffold-tool`: deploy it as a standalone tool, attach it, call `hello`, `greetings` and
  `daemon_version`. Its frontend and API need a way to fetch them through the daemon.
- `scaffold-agent`: deploy it, send `call <tool> {…}`, `later`, `daemon`, and a structured
  decision, and read each answer. It has fixed words, so the test is exact.

**The sandbox.** Deploy a sandbox under test, attach it, and call its tools.
- `bash`, the three persist tools and `deploy_scaffold` are plain calls.
- **A build inside a sandbox under test** is the real question: buildah in a container has never
  been run here. It is the first thing to find out.
- Persisted paths and bash state must be seen to come back after a restart, so the test needs to
  make the container stop and start: waiting past the idle time does it for a lazy tool.
- `push_image` needs a provider with a Store. `publish_image` changes the real registry.

**Developer.** Deploy a Developer under test with a namespace of its own, and attach it.
- `deploy_sandbox`, `list_sandboxes`, `delete_sandbox`: need the sandbox image's digest to be the
  one under test, and are a test inside a test.
- The delete that waits: attach the sandbox to a second agent, delete it, see `deleting`, detach
  it from the second agent, see it go.
- The registry tools and `/api/registry-credentials`: need the identity tool declared as a
  dependency by some agent, with the same namespace, and an account signed in there.
- The GitHub tools: `add_github_account` puts a request to a person.

## What it needs from the strategy

| Need | Why |
|---|---|
| Deploy a standalone tool and attach it | every tool here |
| Deploy an agent, message it, wait | the scaffold agent |
| A driver agent that declares a dependency | to bring the identity tool of a namespace into being |
| A second agent | the delete that waits |
| Fetch a frontend and an API through the daemon | the scaffold tool, Developer's API |
| Make a container restart | persisted paths, bash state |
| A person | GitHub sign-in, identity sign-in |

## What cannot be automated

- The GitHub device sign-in and the identity sign-in. After each, everything downstream is.
- Releasing: it is the GitHub workflow's, started by hand.

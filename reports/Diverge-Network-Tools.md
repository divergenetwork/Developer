# Diverge-Network-Tools

**Verdict:** an agent can build both and test what needs no account. Everything that matters
needs one real account signed in by a person, and the registry tool's changes are made to the real
registry.

## What it is

One workspace, two tools, both released at 1.0.2.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `identity-diverge-network` | tool, with an API | `namespace` (required) | 128 MiB / 256 MiB |
| `registry-diverge-network` | tool | `namespace` (required) | 128 MiB / 256 MiB |

- The identity tool keeps GitHub and Google accounts, in its template's database, and signs
  identities in on the daemon's host.
- The registry tool has 23 tools over `registry.diverge.network`, and asks the identity tool of
  its own namespace for a credential.
- The registry tool pins the identity tool's digest, and so does Developer.

## To develop it in a sandbox

- **Build context:** the repository root, for both.
- **Size:** the full Rust build. Gigabytes of memory, tens of gigabytes of disk.
- **Unit tests:** 20 in the identity tool, 14 in the registry tool. Inside a build stage only.
- **Order:** identity first; its digest and its template id into the registry tool's source, test
  and document; then the registry tool. The same digest then goes into Developer.

## To test it

**Identity tool.**
- With no account: `list_accounts` answers none, the API refuses the public, arguments are
  checked. Deploy it as a standalone tool and attach it.
- `add_account` puts a request to a person, with a page and a code. A person signs in.
- With an account: `set_account_username` (once, for good, at the real
  `identity.diverge.network`), `list_identities`, `list_refresh_tokens`, the token API.
- `add_identity` signs an identity in **on the daemon's host**. That is a change to the machine
  the daemon runs on, and wants a daemon it is safe to do that to.
- **Its API as another tool sees it:** the caller is a tool with the `api` grant. Developer, or
  the registry tool, under test is that caller.

**Registry tool.**
- Reads as nobody need nothing: `browse_repositories`, `get_image_readme`, and the rest. Deploy it
  standalone, attach it, call them.
- Everything else needs the identity tool **declared as a dependency by some agent**, with the
  same namespace, and an account there with a username. A tool cannot declare a dependency, so a
  driver agent does: one that declares the identity tool and nothing more.
- `create_repository`, `set_repository_visibility`, `add_publisher`, `delete_repository`,
  `publish_image`, the stars: each is a real change at the real registry. A test wants a namespace
  that is for tests, and private repositories.

## What it needs from the strategy

| Need | Why |
|---|---|
| Deploy a standalone tool and attach it | both tools' own tools |
| A driver agent that declares a dependency | so the identity tool of a namespace exists for the registry tool to ask |
| A step that waits for a person | `add_account` |
| Read a dependency tool's log | the identity tool, when it runs as one |
| A pushed image to publish | `publish_image` |

## What cannot be automated

- The sign-in at GitHub or Google. One sign-in serves until the image is rebuilt: a new digest is
  a new template, and its database is empty.
- A username, once set, is that account's for good. A test account is spent on it.
- Whether `add_identity` is safe to run is a question about the daemon's host, not about the tool.

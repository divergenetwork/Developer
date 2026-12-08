---
{
  "type": "tool",
  "name": "developer",
  "description": "A tool for developing Diverge tools and agents. It keeps the GitHub accounts a sandbox works as.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a tool of this image is made with.\n\nOne: the `namespace` whose GitHub accounts the tool keeps. The\naccounts themselves are signed in through the tool, and are no\nargument.",
    "type": "object",
    "properties": {
      "namespace": {
        "description": "The namespace whose GitHub accounts this tool keeps: 1 to 64\nletters, digits, `-`, `_` and `.`. The tool lists, adds,\nremoves and serves the accounts of this namespace and of no\nother. Two tools made with the same namespace keep the same\naccounts; two made with different ones share none. A sandbox is\ngiven this tool's template id, and so works as the accounts of\nthis namespace.",
        "type": "string",
        "minLength": 1,
        "maxLength": 64,
        "pattern": "^[A-Za-z0-9._-]+$"
      }
    },
    "additionalProperties": false,
    "required": [
      "namespace"
    ]
  },
  "memory": 134217728,
  "disk": 268435456,
  "mode": "lazy",
  "scope": "instance",
  "api": true
}
---
# Developer

The tool an agent develops Diverge tools and agents with. Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

What it does now is keep **GitHub accounts**, for one **namespace**:
each signed in by a person the tool asks. They are what a sandbox
clones, pushes and makes repositories as: a
[Developer-Sandbox](https://diverge.network/registry/diverge/developer-sandbox)
made with this tool's template id has them from this tool's
[API](#the-api), and runs `gh` and `git` as them.

**To come:** a tool here that makes the sandbox. Until then the
sandbox is made by hand, with this tool's template id.

## Arguments

```json
{ "namespace": "my-team" }
```

- **`namespace`:** whose accounts this tool keeps. Required: 1 to 64
  letters, digits, `-`, `_` and `.`.

The tool lists, adds, removes and serves the accounts of its namespace
and of no other. Two tools made with the same namespace keep the same
accounts; two made with different ones share none.

A template's id is made from its arguments, so **the id of this tool's
template names the namespace**: a sandbox is given that id, and nothing
else.

It takes no credential. The accounts it keeps are signed in through
it.

## Tools

| tool | what it does |
|---|---|
| `list_github_accounts` | the GitHub accounts the tool keeps |
| `add_github_account` | has a person sign a GitHub account in, and keeps it |
| `remove_github_account` | forgets a GitHub account |

### `list_github_accounts`

It answers `accounts`, sorted by `login`, a page at a time:

```json
{ "accounts": [
  { "login": "octocat", "id": 583231, "scopes": ["gist", "read:org", "repo", "workflow"], "added": 1796240000 }
], "more_before": false, "more_after": false }
```

- **`login`** names the account: its name at GitHub, as it was when it
  last signed in here.
- **`id`** is its id at GitHub, which never changes.
- **`scopes`** is what its token may do.
- **`added`** is when it was signed in here, in seconds since 1970.
- No token is ever answered.

It takes three members, each optional: `count`, how many to answer at
most, 50 where absent; `after`, a `login`, for only what is after it;
and `before`, a `login`, which alone asks for the page that ends just
before it. `more_before` and `more_after` say whether there is more
either side.

### `add_github_account`

An account is signed in by a person, at GitHub's own page, with a
code. The tool has no page to show the code on, so it asks: it puts a
**request** to whoever is named, which says the page to open and the
code to enter.

```json
{
  "recipients": { "accounts": [{ "issuer": "https://identity.diverge.network", "subject": "ronald.admin" }] },
  "timeout_seconds": 300
}
```

- **`recipients`:** who is asked. Any of `accounts`, `account_tags`,
  `agents`, `agent_tags`, `standalone_tools`, `standalone_tool_tags`,
  `dependency_tools` and `dependency_tool_tags`, each a list, so more
  than one of each. The request goes to every one named. Absent, it
  goes to everyone the tool may ask.
- **`timeout_seconds`:** how long to wait for the sign-in. Absent, and
  at most, for as long as GitHub's code is good: about fifteen
  minutes.

Both are optional. What happens, in order:

1. The tool asks GitHub for a code.
2. It puts the request. One that would go to nobody ends the call
   there.
3. It waits for the sign-in itself, not for an answer to the request:
   nobody has to answer.
4. When the wait ends, however it ends, the request is withdrawn.
5. GitHub is asked whose the token is, and that account is kept, in
   place of what was kept of it before.

It answers `login`, `id` and `scopes`. A sign-in that is denied, or
that nobody makes in time, is the tool's error, and nothing is kept.

- **Whoever enters the code signs in their own account.** The request
  names none.
- **The sign-in is the GitHub CLI's.** GitHub names the application
  as GitHub CLI on its page, and the token is one `gh` and `git` use
  as it is. It may reach the account's repositories, organizations,
  gists and workflows: `repo`, `read:org`, `gist`, `workflow`.
- **A token does not expire.** It is good until its owner revokes it
  at GitHub.

### `remove_github_account`

```json
{ "login": "octocat" }
```

It answers `removed`, false where no such account was kept. The token
is deleted here and revoked nowhere: at GitHub it is good until its
owner revokes it there. It cannot be undone: the account is signed in
again to have it back.

## The API

One path, for a sandbox:

```text
GET /api/github-accounts
```

```json
{ "namespace": "my-team", "accounts": [
  { "id": 583231, "login": "octocat", "token": "gho_…", "scopes": ["gist", "read:org", "repo", "workflow"] }
] }
```

- **It answers the tool's own namespace**, every account of it, sorted
  by `login`. The request names no namespace.
- **`token` is the account.** Whoever holds it can do what the account
  can, within its `scopes`.
- **The daemon decides who may ask**: whoever it grants `api` over
  this tool. A sandbox asks for exactly that, over the one tool it was
  made with.
- **The public is never answered**, nor a request that names no
  caller: `403`. A failure to read the accounts is `502`. Each is
  `{"error":…}`.

## What it keeps

The accounts, in the **image's** database, each under its namespace:
every Developer tool of this image made with the same namespace keeps,
and reaches, the same accounts. Each is kept with its token, which is
the account. Whoever may call this tool may list and remove every
account of its namespace, and whoever may use its API has their
tokens.

## What it needs

128 MiB of memory and 256 MiB of disk, and the network: it reaches
GitHub.

Of the daemon, one thing: to put a request to anyone. That is the
`request` action over accounts, over agents, over standalone tools
and over dependency tools.

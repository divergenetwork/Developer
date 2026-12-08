---
{
  "type": "tool",
  "name": "developer",
  "description": "A tool for developing Diverge tools and agents. It keeps the GitHub accounts a sandbox works as.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a tool of this image is made with.\n\nNone. `{}` is the one value. The GitHub accounts the tool keeps are\nsigned in through it, and are no argument.",
    "type": "object",
    "additionalProperties": false
  },
  "memory": 134217728,
  "disk": 268435456,
  "mode": "lazy",
  "scope": "instance"
}
---
# Developer

The tool an agent develops Diverge tools and agents with. Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

What it does now is keep **GitHub accounts**: each signed in by a
person the tool asks. They are what a sandbox is to clone, push and
make repositories as. Starting a sandbox with them is to come.

## Arguments

None: `{}`. It takes no credential. The accounts it keeps are signed
in through it.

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

## What it keeps

The accounts, in the **image's** database: every Developer tool of
this image on the daemon keeps, and reaches, the same accounts. Each
is kept with its token, which is the account. Whoever may call this
tool may list and remove every account it keeps.

## What it needs

128 MiB of memory and 256 MiB of disk, and the network: it reaches
GitHub.

Of the daemon, one thing: to put a request to anyone. That is the
`request` action over accounts, over agents, over standalone tools
and over dependency tools.

---
{
  "type": "tool",
  "name": "scaffold-tool",
  "description": "A starting point for a Diverge tool: it greets, and keeps its greetings.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a tool of this image is made with.",
    "type": "object",
    "properties": {
      "greeting": {
        "description": "What a greeting begins with. Absent, `Hello`.",
        "type": "string",
        "default": "Hello"
      }
    },
    "additionalProperties": false
  },
  "memory": 268435456,
  "disk": 268435456,
  "mode": "lazy",
  "scope": "instance",
  "frontend": true,
  "api": true
}
---
# Scaffold tool

A tool that greets, and keeps its greetings. It is a starting point:
every part a Diverge tool has is in it, each doing something small.

## Arguments

```json
{ "greeting": "Hello" }
```

- **`greeting`:** what a greeting begins with. Absent, `Hello`.

It takes no credential.

## Tools

| tool | what it does |
|---|---|
| `hello` | greets `name`, or the world, and keeps the greeting |
| `greetings` | the latest greetings kept, the newest first |
| `daemon_version` | the version of the Diverge daemon it runs under |

A greeting is kept with who asked for it: the agent or the account the
daemon says is calling.

## Frontend

A page that lists the greetings and adds one.

## API

- `GET /api/greetings`: the latest greetings, the newest first, as
  `{"greetings":[{"id":…,"said":…,"greeter":…}]}`.
- `POST /api/greetings`, with `{"name":…}` or `{}`: greets, keeps the
  greeting and answers it, `201`.

A request from the public, through a public URL, is refused.

## What it keeps

Its greetings, in its own database. A tool made from the same template
has greetings of its own.

## What it needs

256 MiB of memory and 256 MiB of disk. It asks the daemon for no
permission.

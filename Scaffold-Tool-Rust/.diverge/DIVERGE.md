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

## Setting it up

Make a tool template of it, and attach it to an agent:

```json
{
  "image": {"digest": "<digest>",
            "references": [{"registry": "registry.diverge.network", "name": "<namespace>/scaffold-tool"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"greeting": "Hello"},
  "authorizer": "none"
}
```

- **`greeting`:** what a greeting begins with. Absent, `Hello`.
- **`authorizer`:** `"none"` serves everything but
  `civilization_version`, which asks the civilization. For that one, name
  an authorizer that allows `info`; `"admin"` allows it, and everything
  else on your civilization with it.

It takes no credential. Each agent that has it has a tool of its own.

## Tools

An agent sees each tool as `scaffold-tool_<name>`.

| tool | what it does |
|---|---|
| `hello` | greets `name`, or the world, and keeps the greeting |
| `greetings` | the latest greetings kept, the newest first |
| `civilization_version` | the version of the Diverge civilization it runs under |

A greeting is kept with who asked for it: the agent or the account the
civilization says is calling.

## Frontend

A page that lists the greetings and adds one.

## API

- `GET /api/greetings`: the latest greetings, the newest first, as
  `{"greetings":[{"id":…,"said":…,"greeter":…}]}`.
- `POST /api/greetings`, with `{"name":…}` or `{}`: greets, keeps the
  greeting and answers it, `201`.

A request from the public, through a public URL, is refused.

## What it is allowed to do

What its template's `authorizer` allows. It makes one request, and gives a
justification with it:

| request | what for |
|---|---|
| `info` | to say the civilization's version, when an agent calls `civilization_version` |

## What it keeps

Its greetings, in its own database. Another agent's tool has greetings
of its own. They are deleted with the tool or with the agent. Detached
from its agent, the tool stops and keeps them.

## What it needs

256 MiB of memory and 256 MiB of disk.

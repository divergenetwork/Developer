---
{
  "type": "agent",
  "name": "scaffold-agent",
  "description": "A starting point for a Diverge agent: no model, fixed words, and every thing an agent can do.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments an agent of this image is made with.",
    "type": "object",
    "properties": {
      "greeting": {
        "description": "What the agent's greeting begins with. Absent, `Hello`.",
        "type": "string",
        "default": "Hello"
      }
    },
    "additionalProperties": false
  },
  "memory": 268435456,
  "disk": 268435456,
  "chat": {
    "prompt_modalities": {
      "image": false,
      "audio": false,
      "file": false
    }
  },
  "structured_decisions": {
    "prompt_modalities": {
      "image": false,
      "audio": false,
      "file": false
    },
    "instruction_modalities": {
      "image": false,
      "audio": false,
      "file": false
    },
    "choice_modalities": {
      "image": false,
      "audio": false,
      "file": false
    }
  },
  "mode": "lazy"
}
---
# Scaffold agent

An agent with no model, which answers with fixed words. It is a
starting point: every thing a Diverge agent can do is in it, each done
once.

## Setting it up

Make an agent template of it, and an agent of that:

```json
{
  "type": "agent",
  "image": {"digest": "<digest>",
            "references": [{"registry": "registry.diverge.network", "name": "<namespace>/scaffold-agent"}]},
  "extra_memory": 0,
  "extra_disk": 0,
  "arguments": {"greeting": "Hello"},
  "tools": [],
  "authorizer": "none"
}
```

- **`greeting`:** what the agent's greeting begins with. Absent,
  `Hello`.
- **`tools`:** the tool templates each agent of the template has, by id.
  A tool can also be attached to one agent, and detached again.
- **`authorizer`:** `"none"` serves everything but the word
  `civilization`, which asks the civilization. For that one, name an
  authorizer that allows `info`; `"admin"` allows it, and everything else
  on your civilization with it.

It takes no credential.

## Chat

It takes text, and no image, audio or file. By a message's first word:

| the message | what the agent does |
|---|---|
| `call <tool> {…}` | calls that tool, by the name the agent is served it under, with those arguments |
| `later` | asks for a run of its own, which begins when this one has ended |
| `civilization` | says the civilization's version |
| anything else | greets, says how many messages it and its image have answered, and names the tools it is served |

## Structured decisions

It answers every question evenly, whatever is asked: one half for a
yes or no, and the same probability for every option and every level.

## What it is allowed to do

What its template's `authorizer` allows. It makes one request, and gives a
justification with it:

| request | what for |
|---|---|
| `info` | to say the civilization's version, when a message says `civilization` |

## What it keeps

How many messages it has answered, in its own database, and how many
every agent of the image has answered, in the image's. It keeps no
conversation. Its own count is deleted with the agent.

## What it needs

256 MiB of memory and 256 MiB of disk.

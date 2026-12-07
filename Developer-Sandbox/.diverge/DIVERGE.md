---
{
  "type": "tool",
  "name": "developer-sandbox",
  "description": "A sandbox for developing Diverge tools and agents, with buildah to build their images.",
  "schema": {
    "$schema": "https://json-schema.org/draft/2020-12/schema",
    "title": "Arguments",
    "description": "The arguments a Developer-Sandbox tool is made with.\n\nNone. `{}` is the one value; any member is refused, so a misspelled\nsetting is never silently ignored.",
    "type": "object",
    "additionalProperties": false
  },
  "memory": 268435456,
  "disk": 268435456,
  "mode": "lazy",
  "scope": "instance"
}
---
# Developer-Sandbox

A sandbox for developing Diverge tools and agents. It has
[buildah](https://buildah.io) in it, to build their images, and its
tools run it. Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

## Tools

For now, two, each taking no parameters:

| tool | what it does |
|---|---|
| `buildah_version` | the version of buildah in the sandbox |
| `buildah_info` | what buildah says of itself and of where it runs, as JSON |

A tool's call is never cut short for being quiet: a build may say
nothing for a long while.

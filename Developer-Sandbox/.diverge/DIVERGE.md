---
{
  "type": "tool",
  "name": "developer-sandbox",
  "description": "A sandbox for developing Diverge tools and agents. For now, hello world.",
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

A sandbox for developing Diverge tools and agents. For now, hello world.
The project it starts from, itself a hello world tool, is in the image
at `/project`. Source:
[github.com/divergenetwork/Developer](https://github.com/divergenetwork/Developer).

## Tools

| tool | what it does |
|---|---|
| `hello` | says hello |

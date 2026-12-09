# Sorcerer

**Verdict:** there is nothing to develop against or test yet. When it was read, the repository was
a README, a license and a `.gitignore`, in one commit. Another agent is expected to work in it, so
this may be out of date.

## What it is

By its README: programmatic tool invocation for Diverge. The image is planned as
`registry.diverge.network/diverge/sorcerer`. The `.gitignore` names `target/`, so Rust is meant.

There is no image document, no Containerfile, no source and no workflow.

## What it would likely need

This is a guess from one line of description, not a reading of code.

- **Tools to invoke.** A tool whose purpose is calling other tools is tested by giving it some: the
  scaffold tool is a known one with exact answers.
- **The caller's own tools, perhaps.** If it calls tools on behalf of the agent that calls it, the
  test wants an agent with several tools attached, and a driver that asks Sorcerer to run them.
- Whether it is a standalone tool or a dependency tool decides how it is reached, as it does for
  Messenger.

## What it would need of the toolset

[`TOOLS.md`](../TOOLS.md) was not checked against it: when it was read again, on 2026-12-09,
there was still no source to check it against. From the description, the common parts would
serve: a sandbox to build it in, a puppet that declares it or has it attached and calls it, and
the scaffold tool as the tool with exact answers for it to call.

One thing to look at when it has source: a tool that calls other tools is a caller that is a
tool, which `TOOLS.md` reaches only for a standalone tool, by a fixture. Nothing calls a
dependency tool's MCP tools but an agent.

Starting it would be `deploy_scaffold` with a tool, in a sandbox.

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

## What it needs from the strategy

Nothing that can be named yet beyond the common parts: a sandbox large enough to build it, a way
to deploy it, a driver agent, and a tool or two with exact answers for it to call.

Starting it would be `deploy_scaffold` with a tool, in a sandbox.

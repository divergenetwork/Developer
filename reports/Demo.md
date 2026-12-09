# Demo

**Verdict:** there is nothing to develop against or test yet. The repository is a README, a
license and a `.gitignore`, in one commit.

## What it is

By its README: a tool that lets an agent iterate on, and record, demo videos of Diverge tools and
agents, on its own. The image is planned as `registry.diverge.network/diverge/demo`. The
`.gitignore` names `target/`, so Rust is meant.

There is no image document, no Containerfile, no source and no workflow.

## What it would likely need

This is a guess from the description, not a reading of code.

- **A screen to record.** A browser, or a virtual desktop, inside the container, and a recorder.
  The Grok Bot tool already runs a desktop in a container, and needs 2 GiB and 4 GiB for it.
- **A large image, and a large build.**
- **A way to get a file out.** A video is megabytes. A test has to fetch it, or at least see its
  size and length.
- **Something to record.** A demo of a tool or an agent means deploying that tool or agent too,
  which is the same test deployment every other report asks for.

## What it needs from the strategy

Nothing that can be named yet beyond the common parts: a sandbox large enough to build it, and a
way to deploy it and call it. Getting a large file out of a test container is the one thing it may
add, and is worth keeping in mind when the test tools are shaped.

Starting it would be `deploy_scaffold` with a tool, in a sandbox.

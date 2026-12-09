# Demo

**Verdict:** there is nothing to develop against or test yet. The repository is a README, a
license and a `.gitignore`, in one commit. Read again on 2026-12-09: unchanged.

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

## What it would need of the toolset

[`TOOLS.md`](../TOOLS.md) was not checked against it: there is no source to check it against.
From the description, the common parts would serve: a sandbox to build it in, `deploy_tool` with a
puppet to call it, and `deploy_agent` or a second `deploy_tool` for the thing a demo is of.

**One thing the toolset may lack for it: taking a large file out.** A video is megabytes.
`exec` answers a command's output and `fetch` an HTTP body, and neither is meant for that. If
Demo keeps its videos in a volume or serves them over its API, that decides what is needed, and
it is to be looked at when Demo has source.

Starting it would be `deploy_scaffold` with a tool, in a sandbox.

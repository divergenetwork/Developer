# diverge-grok-bot-unofficial

**Verdict:** an agent can build both images and test up to the point where a person is asked to
sign in. Past that point it cannot go alone, by the nature of the thing: a person signs in to a
paid account in their own browser, and sets the Bot up by hand in the vendor's app. This is the
repository that decides what the strategy must not pretend to do.

## What it is

An agent that relays messages to the user's own Grok Bot, a vendor's hosted bot with a desktop
app, and streams the Bot's replies back. The Bot can call the agent's Diverge tools over a public
endpoint. Tool 1.0.1 and agent 1.0.2, both released, under the `ronald` namespace.

| Image | Type | Arguments | Memory / disk |
|---|---|---|---|
| `grok-bot-unofficial-agent` | agent, **eager**, chat only | `account_name`, `bot_name`, `provider`, `requests` (required); `dependencies` (optional) | 256 MiB / 1 GiB |
| `grok-bot-unofficial-tool` | tool, scope `template`, with a frontend and an API | `account_name`, `agent` (both filled in by the agent) | **2 GiB / 4 GiB** |

How it works:
- The agent pins the tool's digest in its source, and declares it as a dependency **with its API
  exposed to the internet** through the provider named in its arguments.
- The tool runs a virtual desktop **inside its container**, and in it the vendor's app, which it
  downloads and installs **at every fresh start**. There is no web browser in the container.
- A person sees that desktop through the tool's **frontend**, in their own browser.
- The sign-in itself happens **in the person's own browser, on their own computer**. The password
  never enters the container.
- The tool reads the app's traffic to follow the Bot, and keeps the app's files, the sign-in among
  them, in its template's database, so a later container is signed in already.
- The tool serves only agents made from the agent image it was given.

## To develop it in a sandbox

- **Build context:** the repository root, for both.
- **Size:** the full Rust build on the Debian `rust` image, and for the tool a Debian runtime with
  a large apt install: a VNC server, a window manager, the libraries a desktop app needs, a proxy.
  Gigabytes of memory, tens of gigabytes of disk.
- **Unit tests:** about eight, in the agent only. They need no network. Inside a build stage.
- **Order:** the tool first; its digest into `TOOL_DIGEST` in the agent; then the agent.
- **A run by hand:** the tool has a mode with no Diverge around it, for looking at its frontend.
  It is described only in comments.

## To test it

What an agent can do alone:
1. Build both, push both.
2. Deploy the agent on a provider that offers `expose` and can give the tool 2 GiB and 4 GiB. It
   is eager, so it starts at once, and the daemon starts the tool for it.
3. Read the tool's log: the app is downloaded and installed, which takes minutes the first time.
4. Send the agent a message. It is held, and the agent puts a **request** with a link to the
   frontend. That request appearing is the last thing an agent can check.

What a person then does:
5. Opens the frontend, signs in through their own browser, makes a Bot of the name in the
   arguments, and pastes one instruction to the Bot in the app.
6. Approves whatever the app asks about, then and later.

What an agent can check again afterwards:
7. The request is withdrawn, the held message goes through, and the agent's log shows the Bot's
   reply. Given a tool, the Bot can be asked to call it.

**The sign-in survives a restart, and not a rebuild.** A new agent digest or a new tool digest is
a new tool with an empty database, and steps 5 and 6 are done again.

## What it needs from the strategy

| Need | Why |
|---|---|
| Deploy an agent on a **named provider**, and know which providers offer `expose` | the tool's API is exposed |
| An agent under test whose image is `eager` | it starts at deployment, not at its first message |
| A dependency tool of 2 GiB and 4 GiB | the tool, which the daemon starts for the agent |
| Read a dependency tool's log, over minutes | the install, and the app |
| See a request the agent under test put, and its link | the setup |
| A step that waits for a person, for as long as it takes | the sign-in and the Bot |
| Message an agent and wait, long | the Bot answers in its own time |
| Keep a deployment across test runs, where the image has not changed | so the sign-in is done once |

## What cannot be automated

- **The sign-in.** It is a person's, in their browser, to a paid plan. Nothing here does it for
  them, and nothing should: a bot check met there is theirs to meet.
- **The Bot's setup**, typed into the vendor's app.
- **The vendor.** The tool follows the app by details the vendor may change with any update. A
  failure may be the vendor's change, not the repository's.

So the honest shape of a test of this repository is two tests with a person between them. The
strategy should say so, and should make the second one easy to run again without the person,
while the images stay the same.

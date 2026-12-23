# Puppeteer

**Verdict:** an agent with this toolset and the released Puppeteer can develop the three images
and test every behaviour that Diverge lets a test reach. The released Puppeteer is the
instrument, and the newly built one is the thing under test. A person does nothing.

Nothing was run. This is from reading the source on 2026-12-09.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `Puppeteer` | tool, lazy, scope `template`, with an API | none: `{}` | 128 MiB / 256 MiB |
| `Puppeteer-Agent-Eager` | agent, eager, chat and structured decisions, every modality | `puppeteer` (a dependency template), `dependencies` | 128 MiB / 256 MiB |
| `Puppeteer-Agent-Lazy` | agent, lazy, the same | the same | 128 MiB / 256 MiB |

- `Puppeteer-Agent-Library` is no image. It is both puppets, and the protocol they speak.
- **Pinned by digest:** the tool names the two puppet images in `Puppeteer/src/puppet.rs:38,44`.
  It makes every puppet with `provider` none, and with itself as the puppet's `puppeteer`.
- A puppet declares the tool first, then its other dependencies, and asks for one grant: the
  tool's API. It opens a WebSocket at `GET /api/puppet`. So every puppet is also served the 21
  tools, and may own puppets itself.
- The tool makes a puppet only where it is a dependency tool shared by template, declared with
  its image and `{}` and nothing else (`register.rs:61-84`).
- A puppet belongs to the agent that called `create_puppet`, by the caller the civilization attests.
- The tool keeps puppets, queues and what each owner was told in its template's database.

## To develop it in a sandbox

- **Clone:** `deploy_sandbox`, `add_github_account`, then `bash` with `gh repo clone`.
- **Build context:** the repository's root for all three, with `containerfile` naming
  `<folder>/Containerfile`. Every Containerfile copies all four crates.
- **Order:** `build_image` and `push_image` the two puppets. Put the two digests `push_image`
  answers in `puppet.rs` with `bash`. Then `build_image` and `push_image` the tool. With several
  providers, push all three to each: nothing here may name a provider (rule 7).
- **Unit tests:** every module has them. `run_in_image` with the Rust image the Containerfiles
  name, the clone mounted: `apk add build-base`, then `cargo test --workspace --locked`. They
  need no database. One holds each `DIVERGE.md` to `--schema`; one refuses a placeholder digest.
- **Size:** one Rust workspace, three release builds. Ask for `extra_disk` at `deploy_sandbox`.
- **Release:** `gh workflow run` for the two puppets; read each published digest from its run
  with `gh`; pin both; then **release puppeteer**.

## To test it

**The nesting, once.** The developing agent declares the released Puppeteer. It makes an outer
puppet `O1` whose `dependencies` hold the Puppeteer under test (`PUT`), as image and `{}`. `O1`
is then an agent that declares `PUT`: through the released `call_tool`, `O1` calls `PUT`'s 21
tools, and owns the inner puppets `PUT` makes. `PUT`'s notices are chat messages to `O1`, so
they arrive in `O1`'s queue, read with the released `read_messages`. Developer sends the inner
puppets their messages and decisions. `PUT` and the inner puppets are the caller's own (clauses
2 and 4). `O1` is not: it is read through the released Puppeteer.

1. Released `create_puppet` (`eager`, `dependencies`: `PUT`) twice gives `O1` and `O2`.
   `start_autonomous_run` on `O1`. `list_tools` on `O1` shows `PUT`'s 21 tools under a prefix.
2. `call_tool` on `O1`: `create_puppet` `eager` gives `E`, `lazy` gives `L`. Then `list_puppets`
   (mode, memory, `running`, `in_run`, `queued`), `get_puppet_arguments`, a bad `mode`, a bad
   dependency, `after` without `template`. `dependency_template_id` names `PUT`;
   `get_deployment` shows the permissions it registered with.
3. `message_agent` to `E`, `wait` false. `read_messages` on `O1` shows the notice, word for word.
   As `O1`: `read_messages` on `E` (`in_run` true), then each of `send_text_content`,
   `send_reasoning`, `send_refusal`, `send_image_content`, `send_audio_content`,
   `send_notification`, then `end_run`. `read_log` on `E` shows the echo and each chunk in order.
4. A second message while the run is open joins it. One read after `end_run` has `in_run` false
   and is said back nowhere. `count` reads several, first in first out; `count` 0 is refused.
5. `ask_structured_decision` to `E`, `wait` false. As `O1`: `read_messages`, then
   `send_structured_decision` refused for a missing question, a wrong kind, a sum that is not 1;
   then a good one; a second is refused. In a chat run it is refused.
6. `list_tools` and `call_tool` on `E` (it is served `PUT`: `list_puppets` answers none). The
   call and its response are in `E`'s log under one id. Outside a run, `call_tool` and every
   `send_` are refused.
7. `list_resources` and `read_resource`: an inner puppet made with the resource fixture.
8. **Lazy:** `list_tools` on `L` in no run is refused: no stream. After `message_agent` it is
   reached. `start_autonomous_run` on `L` is refused. After `end_run`, `read_log` on `L`,
   `wait_for` `undeployed`.
9. **Eager:** `start_autonomous_run` on `E`; again while in a run is refused.
10. **`kill_puppet`:** in a run without `notification` and in no run with one are refused, and
    the puppet lives. In a run with one, `E`'s log ends the run with a fatal notification, and
    shows it deployed again, cause `restart`. `L` killed stays down until it is next messaged.
11. **Notices:** two messages inside a minute give one notice at once and one a minute later,
    with the whole count. One item reads "1 message". `mute`, then nothing; `unmute` tells it. A
    short `mute` ends by itself. `mute` of 0 and of 86401 are refused. `query_database` ages the
    owner's row where a wait would be long.
12. **Isolation:** as `O2`, `list_puppets` is empty, and `delete_puppet`, `read_messages` and
    `call_tool` on `E` are refused. `E` itself lists none of `O1`'s.
13. **`delete_puppet`:** refused in a run; after `end_run` it goes, with its queue.
14. **Refusals to make a puppet:** an outer puppet that declares `PUT` with `extra_memory` 1;
    `deploy_tool` of `PUT` with `O1` in `attach_to`; a variant image of scope `instance`. Each
    `create_puppet` says why. Arguments of `{"x": 1}` fail the start: `get_deployment` shows it.
15. **The stream's door:** `fetch`, `surface` `api`, `GET /api/puppet`, `upgrade` true, answers
    403: Developer is no agent. The peer fixture, with no record, is refused too.
16. **A wrong peer:** `query_database` plants a `puppets` row for the peer fixture. It then sends
    text that is no protocol, an unknown command's answer, and opens a second stream.
17. **Stops and starts:** `delete_puppet` `E`, `end_run` everything, `restart_deployment` on
    `PUT` (lazy). After it, `list_puppets` still has `L`, a queue keeps its items, and a mute
    holds. A notice owed while it was down is sent when `O1` next begins a run.
18. **The sweep:** `query_database` plants a row with no index, 11 minutes old. The next
    `list_puppets` removes it (`puppets.rs:50`, `tools.rs:130`).
19. **A caller that is a tool:** the tool fixture calls `create_puppet` on a standalone `PUT`.
20. **The released three:** `create_puppet` with `references` in the dependency. A lazy puppet
    image deployed with `deploy_agent`, naming that tool, makes it the caller's own.
21. `delete_deployment` on anything left, with its template; `delete_database` for `PUT`'s.

## Fixtures it needs

- **A tool that serves MCP resources.** The scaffold tool with one resource. Step 7.
- **A peer that speaks the protocol wrongly.** A scaffold agent that takes the puppets'
  arguments, declares `PUT`, asks for its API, and says what it is told. Steps 15 and 16.
- **A caller that is a tool.** A scaffold tool that connects to a standalone `PUT`. Step 19.
- **A variant image:** `PUT` with `"scope": "instance"` in its document. Step 14. No new code.

## What a person does

Nothing.

## What is not tested, and why

- **The tool stopping while a puppet's stream is open:** the puppet dialling again, its hello
  stating the run again with nothing kept twice, commands in flight failing (`link.rs` rules 2,
  4 and 6; `stream.rs:22`). An open stream holds the tool. "Restarts", last row, and "What
  Diverge must gain", item 1: "a stream that is cut and dialled again".
- **An eager puppet's own restart by the civilization,** other than by `kill_puppet`. The same places.
- **A creation that dies half way.** Only its leftover is tested, planted, in step 18. "What
  Diverge must gain", item 1.
- **The civilization refusing what the tool was granted** (`puppet.rs:118,149,159,189,215`), and the
  tool's connection to the civilization found dead (`civilization.rs:52-58`). "What no toolset here does":
  make the civilization fail.
- **A second registration** of the tool or of a puppet. "What no toolset here does": reach what
  the civilization stops first.
- **A tool or a person calling the tools of `PUT` as a dependency tool.** "What no toolset here
  does": a caller the civilization cannot produce. The standalone case is step 19.
- **`start_autonomous_run` losing a race** to a message that arrives first. It is a matter of
  milliseconds. The refusal from a run already open is tested instead.
- **What a puppet's program prints.** "What Diverge must gain", item 2.

## Found in the repository

- **The notice is not "exactly this".** One item reads `has 1 message in its queue`
  (`notices.rs:92`). `README.md`, `DIVERGE.md` and `read_messages`' description state only the
  plural form, and call it exact.
- **A puppet's template is never deleted.** `delete_puppet` deletes the agent
  (`tools.rs:253-263`), and the tool asks for no leave to delete a template. Each new mix of
  mode, extras and dependencies leaves one for good.
- **Puppets outlive their owner.** Nothing removes them when the owning agent is deleted, and
  only the owner may delete them. An eager one then runs for good, and holds the tool up.
- **An owner is a template and an index** (`caller.rs:30-36`). If the civilization ever gives a new
  agent a deleted one's index, the new agent has the old one's puppets, queues and mute.
- **A puppet in a run cannot be freed without the tool.** A tool that no longer starts leaves it
  active, and the civilization deletes no active agent (`puppet.rs:199-202`).
- **Every puppet is served the 21 tools,** since it declares the tool. `README.md` does not say a
  puppet can be had to make puppets of its own.
- **Any mode but `eager` is read back as lazy** (`puppets.rs:113`). A damaged row is not noticed.
- **`list_puppets` asks the civilization once per puppet, one after another** (`tools.rs:215-217`). A
  page of 50 is 50 requests.
- **There was no report here before this one.** The digests in `puppet.rs` are those of 1.0.0.

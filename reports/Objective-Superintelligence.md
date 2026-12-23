# Objective-Superintelligence

**Verdict:** an agent with this toolset and the released Puppeteer can develop both images and
test every behaviour that Diverge lets a test reach. A person does nothing. What is left out is
listed in the last but one section, each item under the part of `TOOLS.md` that names it.

Nothing was run. This is from reading the source on 2026-12-09.

## What it is

| Image | Type, mode, scope | Arguments | Memory / disk |
|---|---|---|---|
| `Objective-Superintelligence` | agent, lazy, structured decisions only (`chat: false`) | `agents`, at least one: each a `structured_decision` or a `voter`, by `template` and `index`, with a `weight` above zero and an optional `relay` | 128 MiB / 256 MiB |
| `Objective-Superintelligence-Vote` | tool, lazy, scope `template`, with an API | none: `{}` | 128 MiB / 256 MiB |

- The agent puts each decision to every listed agent at once, and answers the weighted average of
  the answers that fit. One notification lists every agent with `succeeded`. Nothing is timed.
- A **structured-decision agent** is sent the decision, watched. Its answer is the response that
  carries the id of the echo (`ask.rs:88-91`).
- A **voter** is any chat agent that declares the Vote tool. The agent posts the decision to the
  tool's API (`POST /api`), then sends the voter a fixed chat message, watched. The voter calls
  `get` and `vote`. The vote is the body of that one request. Letting go of it cancels the vote.
- **Pinned by digest:** the agent holds the Vote tool's digest, `VOTE_DIGEST`
  (`Objective-Superintelligence/src/dependency.rs:16`). It declares the tool as image and `{}`,
  with no extras and no provider, and only where some voter has no `relay` (`register.rs:59`).
- A voter must declare the same template, member for member, or it has another tool and another
  queue. The image's `references` are no part of the id. This is rule 7 of `TOOLS.md`.
- The Vote tool serves any agent its own queue, by the caller the civilization attests. It empties its
  table at its first use after every start.

## To develop it in a sandbox

- **Clone:** `deploy_sandbox`, `add_github_account`, then `bash` with `gh repo clone`.
- **Build context:** each image's own folder. They share no workspace and no crate.
- **Order:** `build_image` the Vote tool, `push_image` it, and take the digest `push_image`
  answers. Put it in `VOTE_DIGEST` with `bash`. Then `build_image` and `push_image` the agent.
  With several providers, push both to each.
- **Unit tests:** none in either crate. `run_in_image` with the Rust image the Containerfile
  names runs `cargo check --locked` and `--schema`, to hold `.diverge/DIVERGE.md` to the program.
- **Size:** one Rust release build each, with `ring` compiled from C. Ask for `extra_disk` at
  `deploy_sandbox`.
- **Release:** `gh workflow run` for **release vote**; read the published digest from that run
  with `gh`; pin it; then **release agent**. The registry repositories and their publisher exist.

## To test it

Roles: `S` is a puppet that answers decisions. `V1` and `V2` are puppets that declare the Vote
tool. All are puppets of the Puppeteer in use, so they are read through Puppeteer only.

1. Puppeteer `create_puppet` (`eager`) gives `S`. `create_puppet` (`eager`, `dependencies`: the
   Vote template exactly as pinned) twice gives `V1` and `V2`. Each answers `template`, `index`.
2. `deploy_agent` with `agents`: `S` as `structured_decision`, weight 1, and `V1` as `voter`,
   weight 3. `dependency_template_id` gives the Vote tool's id. `get_deployment` shows that tool
   among the agent's dependencies, and the permissions it registered with.
3. `ask_structured_decision`, `wait` false: one `noul`, one `choice`, one `score`.
4. `S`: `read_messages` (the puppet says the decision back), `send_structured_decision`,
   `end_run`.
5. `V1`: `read_messages` shows the fixed text, word for word. `list_tools`, then `call_tool`
   `get` (id, content, questions, the choice's options in a drawn order), `call_tool` `vote`,
   `end_run`.
6. `read_log` on the agent, `wait_for` the response: the echo first, then the notification with
   both `succeeded: true`, then the averages. A noul of 0.8 and a "no" give 0.2.
7. **A voter that never votes:** `end_run` on `V1` after `get`. The agent answers `S` alone, and
   `V1` is `succeeded: false`. Then `start_autonomous_run` on `V1` and `vote` with the old id:
   the decision has closed.
8. **An agent that never answers:** `end_run` on `S` with nothing sent. Also
   `send_structured_decision` before `read_messages`: no echo comes first, so it does not count.
9. **All failing:** both of the above at once. The log ends with the fatal notification.
10. **No time limit:** leave `S` in its run. `read_log` with a `timeout_seconds` shows no answer.
    `end_run` then lets the run finish.
11. **A wrong-shaped answer:** the fixture below in place of `S`. It is `succeeded: false`.
12. **Overflow:** two agents with weights of 7e28. The fatal notification says so.
13. **Refusals in place of an echo:** name an agent that does not exist, and name a second agent
    of this image as a voter (it takes no chat). Each is `succeeded: false`.
14. **Registration:** `deploy_agent` with no agents, a weight of 0, an empty `relay`. The start
    error is in `get_deployment`. With no voter, no dependency is declared.
15. **Chat:** `message_agent` to the agent answers `no_chat`.
16. **The Vote tool's votes:** as `V1`, a vote that misses a question, names one twice, picks an
    unknown option or a level too high: each is refused and may be made again. A second vote on
    one id is refused. `V2` voting `V1`'s id is refused. `get` on an empty queue answers `null`.
    A decision with an image comes back across several parts.
17. **The Vote tool's API:** `fetch`, `surface` `api`, `POST /api`. A bad body, an empty
    `voter.template` and bad questions answer 400 with their `kind`. A good one answers 200 and
    an empty body until the limit; `fetch` then lets go, and `get` as that voter answers `null`.
18. **The store failing:** `query_database` on the Vote template's database puts a trigger that
    fails a delete. `vote` then errors, and the agent's request ends empty (`vote.rs:123-130`).
    Dropping the table gives 503, kind `store`.
19. **A start empties the table:** `end_run` everything, `restart_deployment` on the Vote tool
    (lazy, nothing holds it), plant a row with `query_database`, use the tool: the row is gone.
20. **The Vote tool as a standalone tool:** `deploy_tool` with a puppet in `attach_to`: `get`
    serves it. The tool fixture below calls `get`: only an agent has a queue.
21. **The released pair:** `deploy_agent` with `references`, and `create_puppet` with
    `references` in the dependency. The agent is the caller's own, so its Vote tool is too.
22. `read_log` on the Vote tool, by its id, for its own record of each call. Then
    `delete_deployment`, `delete_puppet`, `delete_database`.

## Fixtures it needs

- **An agent that answers a structured decision wrongly.** From `deploy_scaffold`: it answers
  what its arguments say, unchecked. Needed for step 11: an answer with a question missing, of
  the wrong kind, or with too few levels.
- **A caller that is a tool.** From `deploy_scaffold`: it connects to a standalone Vote tool and
  calls `get`. Needed for step 20. A puppet attached to it makes it call.

## What a person does

Nothing.

## What is not tested, and why

- **A vote lost when the Vote tool stops with the request open** (`api.rs:36-38`). A waiting
  request holds the tool up. "Restarts", last row, and "What Diverge must gain", item 1.
- **The agent restarted in the middle of a decision.** The same two places.
- **A voter or an agent on another civilization**, and the `relay` grant. "What no toolset here does":
  a relay needs a second civilization.
- **A connection to the civilization found dead, and forgotten** (`civilization.rs:36`, `ask.rs:79-82`,
  `votes.rs:100-125`). "What no toolset here does": make the civilization fail.
- **A second registration, a chat run, an autonomous run** handed to the program (`run.rs:71-72`,
  `register.rs:72`). The civilization stops each first. "What no toolset here does": reach what the
  civilization stops first.
- **A tool or a person calling the Vote tool as a dependency tool.** "What no toolset here does":
  a caller the civilization cannot produce. The standalone case is step 20.
- **That no choice's option is always first.** It is random. A few `get` calls show the order
  changes; nothing proves it is fair.

## Found in the repository

- **No unit test anywhere.** The averaging (`average.rs`), the vote checks (`vote.rs:156`) and
  the multi-part writer (`get.rs:145`) are pure functions with none.
- **Anyone who may reach the API may queue a vote for any voter** (`api.rs:39-41`). That is by
  design, but the body has no size limit (`main.rs:125`) in a container of 128 MiB.
- **Nothing is timed** (`run.rs:27-29`). One agent that never ends its run holds the decision,
  and the Vote tool with it, for good. The caller's own limit is the only one.
- **A vote on its way when the voter's run ends is lost** (`voters.rs:44-51`). The voter is told
  the decision has closed, and its answer is not counted.
- **Two comments disagree about the random number.** `Objective-Superintelligence/src/shuffle.rs:49-53`
  says every new hasher is keyed at random. `Objective-Superintelligence-Vote/src/random.rs:5-9`
  says the keys are drawn once per thread and counted up. The second is the accurate one.
- **`README.md` states both digests by hand**, under "Images". They go stale at the next release
  unless step 4 of its own release list is done.
- **The earlier report here proposed scripted driver agents.** Puppets take that role, except for
  the wrong-shaped answer, which a puppet cannot give (`Puppeteer/src/decision.rs:82-94`).

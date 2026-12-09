# Developing and testing each repository with Developer

One report per repository in `B:\Programming`, each answering the same question: what would
an agent need, from Developer and its sandbox, to develop that repository and test it for real?
This page is the summary: what every report has in common, and what the testing strategy must
therefore be able to do.

Written 2026-12-08, from reading each repository. Nothing here was run. Resource figures are
estimates. Developer and the sandbox have themselves never run in Diverge.

## The reports

| Repository | Images | Can an agent test it end to end alone? |
|---|---|---|
| [Developer](Developer.md) | 2 tools, 2 scaffolds | Mostly. Adding a GitHub account needs a person. |
| [Diverge-Network-Tools](Diverge-Network-Tools.md) | 2 tools | No: a person signs an account in. Registry changes are real. |
| [Messenger](Messenger.md) | 1 tool | Yes, with two driver agents. It cannot be deployed by itself. |
| [Python-Agent](Python-Agent.md) | 1 agent | Yes. It is also the driver the other tests need. |
| [Objective-Superintelligence](Objective-Superintelligence.md) | 1 agent, 1 tool | Yes, with several driver agents, and no model. |
| [diverge-openrouter-unofficial](diverge-openrouter-unofficial.md) | 1 agent, 1 tool | Only with a real key from a person, after every rebuild. |
| [diverge-cc-unofficial](diverge-cc-unofficial.md) | 1 agent, 1 tool | Same, and a paid Claude plan or key. |
| [diverge-codex-unofficial](diverge-codex-unofficial.md) | 1 agent, 1 tool | Same, and a paid OpenAI plan or key. |
| [diverge-grok-bot-unofficial](diverge-grok-bot-unofficial.md) | 1 agent, 1 tool | No: a person signs in through a browser and sets the Bot up by hand. |
| [Demo](Demo.md) | none yet | Nothing to test: a README only. |
| [Sorcerer](Sorcerer.md) | none yet | Nothing to test: a README only. |

## What every repository has in common

1. **A build is a full Rust release build.** Every real repository compiles about 335 to 345
   crates on a `rust` base image, inside the Containerfile. None fits a sandbox's 128 MiB and
   1 GiB. Each needs gigabytes of memory and tens of gigabytes of disk, asked for at
   `deploy_sandbox`.
2. **Almost nothing has tests.** Of the nine other repositories, only the Grok agent has unit
   tests (about eight). Testing means running the image.
3. **Images pin each other by digest.** An agent names its keyring, its vote tool or its Bot tool
   by a digest in its source. Developer names the sandbox and the identity tool the same way. So
   testing a change to the inner image means building it, putting its digest into the outer
   image's source, and building that too.
4. **A rebuilt image is a new image to the daemon.** Its digest is new, so its template is new, so
   its database is empty. Credentials and sign-ins kept there are gone after every rebuild.
5. **Most tools here are dependency tools.** They are reached by an agent that declares them, not
   by attaching them. Messenger refuses to run any other way.

## What the strategy must be able to do

Each line names the repositories that need it. A strategy that lacks any line fails for those.

| # | Capability | Needed by |
|---|---|---|
| 1 | **Keep the sandbox running between calls.** Today it stops ten seconds after its last call, and takes the clone, buildah's layers and every cache with it. No multi-gigabyte build survives that. | all |
| 2 | **Deploy an agent from a pushed image**, with any arguments, on a named provider, and answer its template id and index. | all with an agent |
| 3 | **Message an agent and wait for what it answers**: a chat message, and a structured decision. With a time limit. | all with an agent |
| 4 | **A driver agent with no model**, that declares any dependency tool and calls its tools by script. Python-Agent is exactly this, already released. | Messenger, Objective-Superintelligence, all three keyrings, the network tools, Developer |
| 5 | **Several agents at once, wired to each other** by template id and index. | Messenger, Objective-Superintelligence |
| 6 | **Read the log of anything deployed**, a dependency tool the daemon started for an agent included. | all |
| 7 | **Deploy a standalone tool and attach it to the caller.** | Developer, the sandbox, the scaffolds |
| 8 | **Secrets a person supplies**, kept somewhere, and put in again after every rebuild. | the three model agents |
| 9 | **A step that waits for a person**, said plainly as one: a sign-in, a GUI. | the network tools, Developer, Grok |
| 10 | **Choose the provider**, and know what it offers: `expose`, enough memory and disk. | Grok; all for the image being in that provider's Store |
| 11 | **Clean up everything**: agents, templates, tools, and the databases they left. | all |

## What I recommend

1. **Fix the sandbox's lifetime first.** Nothing else matters if a build cannot finish. The
   simplest way is to make the sandbox image `eager`: the daemon then keeps it running for as long
   as it is attached to its agent. `persist_path` remains what carries work across a restart.
   This is the one change that touches the "sandbox is complete" judgement.
2. **Give Developer test deployments** (capabilities 2, 3, 6, 7, 10, 11): deploy an agent or a
   tool from a digest, message an agent and wait, read logs, delete. They are owned by the calling
   agent and cleaned up exactly as sandboxes are.
3. **Use Python-Agent as the standard driver** (capabilities 4 and 5), and document the recipes:
   "a driver that declares tool X and calls Y". It needs no code in Developer beyond deploying an
   agent with arguments. Developer would pin its released digest, as it pins the identity tool's.
4. **Treat secrets and people as first-class, not as failures** (capabilities 8 and 9). A test of
   a model agent or of a sign-in ends at "a person is asked", through a Diverge request, and
   continues when they have answered.

## What no strategy here can do

- **Sign in to a vendor for a person.** Grok, GitHub, Google, and the model vendors' paid plans.
- **Test relays**, which need a second daemon (Objective-Superintelligence).
- **Keep a secret out of the log** where the image under test takes it through an agent's tool
  call, as all three keyrings do. Test keys should be ones that are cheap to lose.
- **Build both platforms.** A sandbox builds its own. Releases go through each repository's GitHub
  workflow, which an agent can start with `gh workflow run`.

## Open questions for you

1. Is `eager` acceptable for the sandbox, given it then holds its memory for as long as it is
   attached? The alternative is a longer idle time for one tool, which the daemon does not offer.
2. Where do test secrets live: in Developer's database, filled by a person through a request, or
   passed by the calling agent each time?
3. Should the driver be Python-Agent as released, or a small image of Developer's own?
4. May a test deploy any image by digest, or only one a sandbox of that agent pushed?

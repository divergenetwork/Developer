# Scaffold: a Diverge agent, in Rust

An agent for [Diverge](https://github.com/divergenetwork/Diverge) that
works as it is, to start your own from. It has no model: it answers
with fixed words, and does once each thing an agent can do.

| part | what the scaffold does with it | where |
|---|---|---|
| Arguments | `greeting`, checked at registration | `src/arguments.rs` |
| Registration | `POST /register`, once | `src/register.rs` |
| A run | `POST /run`, answered as a stream of chunks; one at a time | `src/run.rs`, `src/claim.rs` |
| Chat | every message said back, then answered | `src/chat.rs` |
| Messages mid-run | `POST /enqueue`, taken as one more turn | `src/run.rs`, `src/queue.rs` |
| Structured decisions | every question answered with probabilities, each decision under its `key`; more taken by `POST /enqueue` mid-run | `src/decision.rs`, `src/queue.rs` |
| A run of its own | asked for with the word `later` | `src/chat.rs` |
| Tools | the ones it is served, listed, and one called | `src/tools.rs` |
| Databases | a count of its own, and one shared by its image | `src/store.rs` |
| The civilization | its version, asked through the proxy | `src/civilization.rs` |
| The image | what it says of itself, and how it is built | `.diverge/DIVERGE.md`, `Containerfile` |
| Releases | the image published to the Diverge registry, by hand, from GitHub | `.github/` |

## What it answers

By a message's first word:

| the message | what the agent does |
|---|---|
| `call <tool> {…}` | calls that tool, and says the call and the tool's response |
| `later` | asks for a run of its own, which begins when this one has ended |
| `civilization` | says the civilization's version |
| anything else | greets, says how many messages it and its image have answered, and names the tools it is served |

A structured decision is answered evenly: one half for a yes or no,
and the same probability for every option and every level.

## Make it yours

1. **Name it.** The name is in five places, and they agree: `name` and
   the binary's `name` in `Cargo.toml`, `NAME` in `src/main.rs`, `name`
   in `.diverge/DIVERGE.md`, the binary's two paths in the
   `Containerfile`, and `IMAGE` in `.github/workflows/release.yml`.
   Lowercase letters and digits joined by `-`: it is also the image's
   name at the registry. Run `cargo check` afterwards, so `Cargo.lock`
   follows.
2. **Say what it takes.** Change `Arguments` in `src/arguments.rs`,
   then put what `cargo run -- --schema` prints into `schema` in
   `.diverge/DIVERGE.md`: a test fails while the two differ. A model's
   API key is a member of the arguments.
3. **Give it a mind.** `answer` in `src/chat.rs` is where a message is
   answered, and `answers` in `src/decision.rs` where a decision is.
   Put the conversation to a model there, say what it says as chunks,
   and call the tools it asks for with `tools::call`.
4. **Keep its conversation.** A run resumes what the last one left:
   keep it in the `Instance` database, beside the count in
   `src/store.rs`.
5. **Say what a message may carry.** `chat` and `structured_decisions`
   in `.diverge/DIVERGE.md` say whether a message may carry an image,
   audio or a file beside text. The civilization refuses what they rule out.
   Leave one of the two out, as `false`, for an agent that does not
   take that kind of request.
6. **Choose its mode.** `"mode": "lazy"` runs the container while
   something holds it. `"eager"` keeps it running for as long as the
   agent exists.

## Release it

The folder is a GitHub repository as it is: push it, and its release
workflow publishes the image to `registry.diverge.network`, built for
`linux/amd64` and `linux/arm64`, with no secret stored anywhere.

Once, before the first release:

1. **Push it to GitHub.**
   ```bash
   git init && git add . && git commit -m "The project"
   gh repo create my-account/scaffold-agent --source . --push --public
   ```
2. **Make the registry repository.** Its namespace is your Diverge
   username, and its name is the project's. The token comes from the
   `diverge` CLI; keep it inside `$(…)` and never print it.
   ```bash
   diverge identity.diverge.network accounts list            # your account's issuer and id
   diverge identity.diverge.network accounts username get github 12345
   curl -sS -X POST https://registry.diverge.network/namespaces/my-username/repositories \
     -H "Authorization: Bearer github:$(diverge identity.diverge.network accounts token github 12345)" \
     -H 'Content-Type: application/json' -d '{"name":"scaffold-agent","is_private":false}'
   ```
3. **Name this GitHub repository as its trusted publisher**, by
   GitHub's own ids.
   ```bash
   gh api repos/my-account/scaffold-agent --jq '{owner_id: .owner.id, repository_id: .id}'
   curl -sS -X POST https://registry.diverge.network/namespaces/my-username/repositories/scaffold-agent/publishers \
     -H "Authorization: Bearer github:$(diverge identity.diverge.network accounts token github 12345)" \
     -H 'Content-Type: application/json' -d '{"kind":"github","owner_id":…,"repository_id":…}'
   ```
4. **Set `NAMESPACE`** in `.github/workflows/release.yml` to your
   Diverge username, and commit. `IMAGE` beside it is the project's
   name.

Then, for every release:

1. Raise `version` in `Cargo.toml`, run `cargo check` so `Cargo.lock`
   follows, and commit both.
2. Run the workflow, by hand: `gh workflow run release.yml`, then
   `gh run watch`.

A release tags the image `<version>` and `latest`, and its summary
gives the digest a template names. It also states, at the registry,
the version of Diverge the image is built for: the version of
`diverge-sdk` in `Cargo.toml`. To support a newer Diverge, raise that
dependency and release again.

The whole account, with what each failure means, is the
`diverge-development` skill of the
[Diverge skills](https://github.com/divergenetwork/Diverge/tree/main/diverge-skills).

## Try it without Diverge

The program is an HTTP server. Run it, and be the proxy yourself:

```bash
cargo build
PORT=18080 ./target/debug/scaffold-agent &

Z=0000000000000000000000000000000000000000000000000000000000000000
curl -sS -X POST http://127.0.0.1:18080/register -H 'Content-Type: application/json' \
  -d "{\"arguments\":{},\"template\":\"$Z\",\"index\":0,\"image\":{\"digest\":\"sha256:$Z\"},\"kind\":\"agent\"}"

curl -sS -N -X POST http://127.0.0.1:18080/run -H 'Content-Type: application/json' \
  -d '{"type":"structured_decisions","key":"d1","content":[{"type":"text","text":"Ship it?"}],"questions":[{"type":"noul","id":"ship","instructions":[]}]}'
```

The second answers two chunks: the decision said back, and the answer
under its `key`.

What needs the proxy is not there on your machine: the tools, the
databases, the civilization, a run of its own. A chat run says each of those
failures as a notification and goes on, slowly where it waits for a
database. Those are tested in Diverge.

`cargo test` checks, among the rest, that `.diverge/DIVERGE.md` is a
document Diverge accepts and that its `schema` is the one the program
prints.

## Conventions it keeps

- **The program listens on `127.0.0.1`, at `PORT` or `8080`.** The
  proxy is its only caller. The proxy is never in the image.
- **Arguments are checked at `/register`, and nowhere else.** What a
  refusal says is what a person reads as the start error.
- **Nothing of the proxy's is touched before it is needed.**
- **What a run is handed is said back first**, under the key it came
  with. A message accepted and never said back is lost to its sender.
- **`/run` answers once the messages are taken**, not once they are
  answered.
- **The stream is chunks, and only chunks.** What goes wrong after it
  began is a notification, fatal where the run cannot go on.
- **One run at a time**, and no message accepted by a run that has
  decided to end.
- **Every request to the civilization says why it is made**, and its
  authorizer judges it: see `src/civilization.rs`. A refusal is final, and
  what the authorizer said is passed on.
- **No request is refused for its length.** The limits the libraries set
  are off: see `serve` in `src/main.rs`.
- **The SDK is one exact version.** It is the version of Diverge the
  image is built for.
- **Base images are pinned by digest**, and the lockfile is committed:
  the build is `--locked`.

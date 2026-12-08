# Scaffold: a Diverge agent, in Rust

An agent for [Diverge](https://github.com/divergenetwork/Diverge) that
works as it is, to start your own from. It has no model: it answers
with fixed words, and does once each thing an agent can do.

| part | what the scaffold does with it | where |
|---|---|---|
| Arguments | `greeting`, and the tools it depends on, checked at registration | `src/arguments.rs` |
| Registration | `POST /register`, once; its dependencies and its permissions | `src/register.rs` |
| A run | `POST /run`, answered as a stream of chunks; one at a time | `src/run.rs`, `src/claim.rs` |
| Chat | every message said back, then answered | `src/chat.rs` |
| Messages mid-run | `POST /enqueue`, taken as one more turn | `src/run.rs`, `src/queue.rs` |
| Structured decisions | every question answered with probabilities | `src/decision.rs` |
| A run of its own | asked for with the word `later` | `src/chat.rs` |
| Tools | the ones it is served, listed, and one called | `src/tools.rs` |
| Databases | a count of its own, and one shared by its image | `src/store.rs` |
| The daemon | its version, asked through the proxy | `src/daemon.rs` |
| The image | what it says of itself, and how it is built | `.diverge/DIVERGE.md`, `Containerfile` |

## What it answers

By a message's first word:

| the message | what the agent does |
|---|---|
| `call <tool> {…}` | calls that tool, and says the call and the tool's response |
| `later` | asks for a run of its own, which begins when this one has ended |
| `daemon` | says the daemon's version |
| anything else | greets, says how many messages it and its image have answered, and names the tools it is served |

A structured decision is answered evenly: one half for a yes or no,
and the same probability for every option and every level.

## Make it yours

1. **Name it.** The name is in four places, and they agree: `name` and
   the binary's `name` in `Cargo.toml`, `NAME` in `src/main.rs`, `name`
   in `.diverge/DIVERGE.md`, and the binary's two paths in the
   `Containerfile`.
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
   audio or a file beside text. The daemon refuses what they rule out.
   Leave one of the two out, as `false`, for an agent that does not
   take that kind of request.
6. **Choose its mode.** `"mode": "lazy"` runs the container while
   something holds it. `"eager"` keeps it running for as long as the
   agent exists.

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

The second answers two chunks: the decision said back, and the answer.

What needs the proxy is not there on your machine: the tools, the
databases, the daemon, a run of its own. A chat run says each of those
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
- **The SDK is one exact version.** It is the version of Diverge the
  image is built for.
- **Base images are pinned by digest**, and the lockfile is committed:
  the build is `--locked`.

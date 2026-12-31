# Scaffold: a Diverge tool, in Rust

A tool for [Diverge](https://github.com/divergenetwork/Diverge) that
works as it is, to start your own from. It greets, and keeps its
greetings: small enough to read in one sitting, and it uses every part
a tool has.

| part | what the scaffold does with it | where |
|---|---|---|
| Arguments | one setting, `greeting`, checked at registration | `src/arguments.rs` |
| Registration | `POST /register`, once | `src/register.rs` |
| MCP tools | `hello`, `greetings`, `civilization_version` | `src/mcp.rs` |
| The caller | who the civilization says is calling, on a tool call and on a request | `src/caller.rs` |
| Database | the greetings, in the tool's own Postgres | `src/store.rs` |
| The civilization | its version, asked through the proxy | `src/civilization.rs` |
| Frontend | a page that lists the greetings and adds one | `src/frontend.rs`, `src/page.html` |
| API | `GET` and `POST /api/greetings` | `src/api.rs` |
| The image | what it says of itself, and how it is built | `.diverge/DIVERGE.md`, `Containerfile` |
| Releases | the image published to the Diverge registry, by hand, from GitHub | `.github/` |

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
   `.diverge/DIVERGE.md`. The two must agree: the program checks the
   arguments against the type, and everyone else reads the schema. A
   test fails while they differ.
3. **Write its tools.** In `src/mcp.rs`: a parameters type, an entry
   in `NAMES` and in `all`, and an arm in `call`.
4. **Describe it.** `description` in `.diverge/DIVERGE.md` is one line,
   and the body beneath it is what a person or an agent reads before
   making one. `memory` and `disk` are what a container of it needs, in
   bytes.
5. **Drop what you do not use.** No page: remove `src/frontend.rs`,
   `src/page.html`, its route in `src/main.rs`, and `"frontend"` from
   `DIVERGE.md`. No API: the same for `src/api.rs` and `"api"`.

## Release it

The folder is a GitHub repository as it is: push it, and its release
workflow publishes the image to `registry.diverge.network`, built for
`linux/amd64` and `linux/arm64`, with no secret stored anywhere.

Once, before the first release:

1. **Push it to GitHub.**
   ```bash
   git init && git add . && git commit -m "The project"
   gh repo create my-account/scaffold-tool --source . --push --public
   ```
2. **Make the registry repository.** Its namespace is your Diverge
   username, and its name is the project's. The token comes from the
   `diverge` CLI; keep it inside `$(…)` and never print it.
   ```bash
   diverge identity.diverge.network accounts list            # your account's issuer and id
   diverge identity.diverge.network accounts username get github 12345
   curl -sS -X POST https://registry.diverge.network/namespaces/my-username/repositories \
     -H "Authorization: Bearer github:$(diverge identity.diverge.network accounts token github 12345)" \
     -H 'Content-Type: application/json' -d '{"name":"scaffold-tool","is_private":false}'
   ```
3. **Name this GitHub repository as its trusted publisher**, by
   GitHub's own ids.
   ```bash
   gh api repos/my-account/scaffold-tool --jq '{owner_id: .owner.id, repository_id: .id}'
   curl -sS -X POST https://registry.diverge.network/namespaces/my-username/repositories/scaffold-tool/publishers \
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
PORT=18080 ./target/debug/scaffold-tool &

Z=0000000000000000000000000000000000000000000000000000000000000000
curl -sS -i -X POST http://127.0.0.1:18080/register -H 'Content-Type: application/json' \
  -d "{\"arguments\":{},\"template\":\"$Z\",\"owner\":{\"agent\":{\"template\":\"$Z\",\"index\":0}},\"image\":{\"digest\":\"sha256:$Z\"},\"kind\":\"tool\"}"
```

`/register` answers `204`, and a second time `409`. Arguments the
schema refuses are `400`, with why. The tools list over `/mcp`.

What needs the proxy is not there on your machine: the database and
the civilization. A call of `civilization_version` fails saying so at once, and a
call of `hello` once the database's connection has timed out. Those
are tested in Diverge.

`cargo test` checks, among the rest, that `.diverge/DIVERGE.md` is a
document Diverge accepts and that its `schema` is the one the program
prints.

## Conventions it keeps

- **The program listens on `127.0.0.1`, at `PORT` or `8080`.** The
  proxy is its only caller. The proxy is never in the image.
- **Arguments are checked at `/register`, and nowhere else.** What a
  refusal says is what a person reads as the start error.
- **Nothing of the proxy's is touched before it is needed.** The
  database and the civilization are reached on first use.
- **No MCP session ends for being idle.** Both of the MCP library's
  session timeouts are off: see `serve` in `src/main.rs`.
- **The caller is the one the civilization attests**, never one a request
  claims.
- **Every request to the civilization says why it is made**, and its
  authorizer judges it: see `src/civilization.rs`. A refusal is final, and
  what the authorizer said is passed on.
- **No request is refused for its length.** The limits the libraries set
  are off: see `serve` in `src/main.rs`.
- **The SDK is one exact version.** It is the version of Diverge the
  image is built for.
- **Base images are pinned by digest**, and the lockfile is committed:
  the build is `--locked`.

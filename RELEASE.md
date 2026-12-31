# Releasing

Each image of this repository is released by hand, from GitHub Actions, to `registry.diverge.network/diverge/…`. A release builds `linux/amd64` and `linux/arm64` on GitHub's own runners, tags the image with its version and with `latest`, and states at the registry the version of Diverge it is built for and the commit it is built from.

Nothing is built or signed on your own machine. You need write access to this repository, to push and to run its workflows, and `git` and `cargo` to prepare a version. The workflows sign in to the registry as this repository, and hold no secret.

## The images

| image | its `version` | workflow |
|---|---|---|
| [`registry.diverge.network/diverge/developer-sandbox`](https://diverge.network/registry/diverge/developer-sandbox) | `Developer-Sandbox/Cargo.toml` | **release developer-sandbox** (`.github/workflows/release-developer-sandbox.yml`) |
| [`registry.diverge.network/diverge/developer`](https://diverge.network/registry/diverge/developer) | `Developer/Cargo.toml` | **release developer** (`.github/workflows/release-developer.yml`) |

`Scaffold-Agent-Rust` and `Scaffold-Tool-Rust` are not workspace members: they are copied into the sandbox's image as the projects it starts from. Their `diverge-sdk`, `version` and `Cargo.lock` are raised with the sandbox's, in their own folders, and they are released inside it.

Some images name another by its digest, so they are released in order: see [Pinned digests](#pinned-digests).

## A version

1. **Raise `version`** in the `Cargo.toml` of each image to be released. A version is never released twice for different code: a change is a new version.
2. **For a new release of Diverge**, set `diverge-sdk` in `Cargo.toml`, `Scaffold-Agent-Rust/Cargo.toml`, `Scaffold-Tool-Rust/Cargo.toml` to that release. It is the version of Diverge the image is stated as built for, and must name one exact version.
3. **Bring each `Cargo.lock` along**, in `.`, `Scaffold-Agent-Rust`, `Scaffold-Tool-Rust`: `cargo update -p diverge-sdk` where the SDK changed, or `cargo check` where only a version did. The build is `--locked`, and fails on a `Cargo.lock` that is behind.
4. **Commit `Cargo.toml` and `Cargo.lock` together, and push** to `main`.
5. **Release each image, in the order [Pinned digests](#pinned-digests) gives**, writing each pinned digest between the two releases.

## Running a release

On GitHub: **Actions**, the image's workflow, **Run workflow**, on `main`. Or, with the GitHub CLI:

```bash
gh workflow run release-developer-sandbox.yml --ref main
gh workflow run release-developer.yml --ref main
```

A release is of the commit it is run on: push first. When it finishes, the registry has the image under its version:

```bash
curl -sS https://registry.diverge.network/namespaces/diverge/repositories/developer-sandbox/tags/<version>
# {"name":"<version>","digest":"sha256:…","diverge_version":"…","github_source":{"repository":"…","commit":"…"},…}
```

The `digest` is the image, every platform of it: what a Diverge template names, and what a pinned digest is set to. The run's summary on GitHub shows it too.

## Pinned digests

An image that names another by its digest is released after it, from a commit that holds the new digest. For each pair:

1. Release the first image, and wait for its run to finish.
2. Read its digest, as above, by the version just released.
3. Write that digest where the second names it, and the first's version in the comment beside it. Commit and push.
4. Release the second image, from that commit.

A first image that is not released again keeps its digest, and nothing is written for it.

### `developer-sandbox`, then `developer`

The tool `developer` gives an agent the sandbox by the sandbox's digest.

Its digest is written in:

- `DIGEST`, in `Developer/src/sandbox.rs`

The page of `developer` also names the digest and version of `identity-diverge-network`, of another repository: write a newer one there, in `Developer/.diverge/DIVERGE.md`, when there is one.

## A newer buildah or proot

The sandbox's image builds both from their own source, with the patches in `Developer-Sandbox/buildah/` and `Developer-Sandbox/proot/`. Each source is named by its commit, in `Developer-Sandbox/Containerfile`. To move to a newer one:

1. Set the commit there, that of the release's tag.
2. Build the image. A patch that no longer applies fails the build: bring it to the new source, and change nothing else.
3. In the built image, build the two scaffolds with `build_image`, an image with a `USER`, a cache mount and a `RUN` that fails, on an Alpine and on a Debian base.
4. Release the sandbox, and then the Developer tool.

## When a release fails

- **At its first job, saying the registry would not take a push**: the registry repository is missing, or does not list this GitHub repository as a publisher. That is set up once, by the namespace's owner.
- **At the build, on `Cargo.lock`**: it is behind `Cargo.toml`. Step 3 of [A version](#a-version), commit, and run again.
- **At its last step**: the image is published and tagged, but the version of Diverge and the source are not stated. The message says why: a version of Diverge not released yet, or a repository or commit GitHub does not show publicly. Fix it, and run the release again.

A version released again takes its tag, and `latest`, and may have a new digest: a digest already written from the first run is written again.

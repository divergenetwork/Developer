#!/bin/sh
# Makes buildah's source build for a container that may mount nothing. Run
# in the root of that source, with `mounts.patch` beside this script.
#
# A Diverge container has no CAP_SYS_ADMIN, and buildah mounts in four
# places where no option keeps it from it:
#
# 1. An overlay over a build's context, so that no step can change it.
# 2. A mount namespace around each `RUN`, for a user who cannot reach
#    buildah's storage.
# 3. A bind mount of what a `RUN --mount=type=bind` or `type=cache` names
#    beneath a stage or the context, so that it cannot be exchanged.
# 4. An overlay over what a step may write to and is not to change: a
#    `type=bind,rw`, a mount from another image, and a volume with `:O`.
#
# For systems other than Linux, buildah has versions of the first three that
# do nothing, or nothing but fail. The first two are used here on Linux as
# they are. The third answers that it made no mount, and the path it was
# asked for is used. The fourth is a copy: `mounts.patch` has the code of it.
set -eu
here=$(dirname "$(readlink -f "$0")")

instead() {
    grep -q '^//go:build !linux$' "$1" || { echo "$1 is not what this patch expects: read it against the new version of buildah" >&2; exit 1; }
    grep -v '^//go:build' "$1" > "$2"
    rm "$1"
}

instead bind/mount_unsupported.go bind/mount.go
instead imagebuildah/build_notlinux.go imagebuildah/build_linux.go
instead internal/volumes/bind_notlinux.go internal/volumes/bind_linux.go
git apply "$here/mounts.patch"

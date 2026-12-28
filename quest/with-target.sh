#!/bin/sh
# Keep a caller-owned target directory intact. Otherwise remove only the
# directory allocated for this command, even when the build or tests fail.
set -eu
if [ -n "${CARGO_TARGET_DIR:-}" ]; then
    exec "$@"
fi
scratch=$(mktemp -d "${TMPDIR:-/tmp}/nfs5-vr-build.XXXXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
export CARGO_TARGET_DIR="$scratch"
export CARGO_INCREMENTAL=0
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
"$@"

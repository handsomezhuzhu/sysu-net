#!/bin/sh
# Cargo wrapper: keep build artefacts on a Linux filesystem even when the
# source tree lives on NTFS/exFAT.
set -e
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}"
exec cargo "$@"

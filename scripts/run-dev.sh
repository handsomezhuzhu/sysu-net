#!/bin/sh
# Start a mock daemon and the Tauri window. No cable or credentials needed.
set -e
cd "$(dirname "$0")/.."

./scripts/cargo.sh build -p sysu-netd -p sysu-net-cli -p sysu-net-gui

BIN="${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}/debug"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}/sysu-net-dev"
mkdir -p "$CONFIG"

pkill -f "$BIN/sysu-netd --mock" 2>/dev/null || true
"$BIN/sysu-netd" --mock --config-dir "$CONFIG" &
DPID=$!
trap 'kill "$DPID" 2>/dev/null || true' EXIT INT TERM
sleep 0.7

"$BIN/sysu-net-gui"

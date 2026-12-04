#!/bin/sh
set -e
cd "$(dirname "$0")/.."
./scripts/cargo.sh build --release -p sysu-netd -p sysu-net-cli -p sysu-net-gui
echo
echo "构建完成："
echo "  ${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}/release/sysu-netd"
echo "  ${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}/release/sysu-net"
echo "  ${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}/release/sysu-net-gui"

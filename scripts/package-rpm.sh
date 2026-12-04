#!/bin/sh
# Build a Fedora/RHEL/openSUSE .rpm package via rpmbuild.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${1:-$(awk -F'"' '/^version *=/{print $2; exit}' "$ROOT/Cargo.toml")}"
TARGET="${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}"
CORE="$ROOT/vendor/sysu-auth/src/sysu-auth"
OUT_DIR="${OUT_DIR:-$ROOT/dist}"

mkdir -p "$OUT_DIR"
TOPDIR="$(mktemp -d)"
trap 'rm -rf "$TOPDIR"' EXIT

mkdir -p "$TOPDIR/BUILD" "$TOPDIR/RPMS" "$TOPDIR/SOURCES" "$TOPDIR/SPECS" "$TOPDIR/SRPMS"

rpmbuild -bb \
    --define "_topdir $TOPDIR" \
    --define "_version $VERSION" \
    --define "_src_dir $ROOT" \
    --define "_target_dir $TARGET" \
    --define "_core_bin $CORE" \
    "$ROOT/packaging/rpm/sysu-net.spec"

RPM_FILE="$(find "$TOPDIR/RPMS" -name '*.rpm' | head -n 1)"
if [ -z "$RPM_FILE" ]; then
    echo "未找到生成的 RPM 包" >&2
    exit 1
fi

DEST="$OUT_DIR/sysu-net-${VERSION}-1.$(uname -m).rpm"
cp "$RPM_FILE" "$DEST"
echo "生成完成：$DEST"

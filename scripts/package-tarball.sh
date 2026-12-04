#!/bin/sh
# Build a self-contained universal Linux .tar.gz bundle with install/uninstall scripts.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${1:-$(awk -F'"' '/^version *=/{print $2; exit}' "$ROOT/Cargo.toml")}"
ARCH="$(uname -m)"
TARGET="${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}"
CORE="$ROOT/vendor/sysu-auth/src/sysu-auth"
OUT_DIR="${OUT_DIR:-$ROOT/dist}"

mkdir -p "$OUT_DIR"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

NAME="sysu-net-v${VERSION}-linux-${ARCH}"
STAGE="$WORK/$NAME"
mkdir -p "$STAGE/bin" "$STAGE/packaging" "$STAGE/icons"

install -m 0755 "$TARGET/release/sysu-netd" "$STAGE/bin/sysu-netd"
install -m 0755 "$CORE" "$STAGE/bin/sysu-auth"
install -m 0755 "$TARGET/release/sysu-net" "$STAGE/bin/sysu-net"
install -m 0755 "$TARGET/release/sysu-net-gui" "$STAGE/bin/sysu-net-gui"

cp -r "$ROOT/packaging/systemd" "$ROOT/packaging/dbus" "$ROOT/packaging/desktop" "$STAGE/packaging/"
for size in 32 128 256 512; do
    cp "$ROOT/crates/sysu-net-gui/icons/icon-${size}.png" "$STAGE/icons/icon-${size}.png"
done
cp "$ROOT/LICENSE" "$ROOT/README.md" "$STAGE/"
cp "$ROOT/scripts/uninstall.sh" "$STAGE/uninstall.sh"

cat > "$STAGE/install.sh" <<'EOF'
#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "请使用 root 权限运行：sudo ./install.sh"
    exit 1
fi

DIR="$(cd "$(dirname "$0")" && pwd)"

echo "==> 创建 sysu-net 系统用户"
getent group sysu-net >/dev/null || groupadd --system sysu-net
if ! id -u sysu-net >/dev/null 2>&1; then
    useradd --system --gid sysu-net --home-dir /var/lib/sysu-net \
        --shell /usr/sbin/nologin sysu-net
fi
install -d -m 0700 -o sysu-net -g sysu-net /var/lib/sysu-net

echo "==> 安装程序"
install -d -m 0755 /usr/libexec/sysu-net
install -m 0755 "$DIR/bin/sysu-netd" /usr/libexec/sysu-net/sysu-netd
install -m 0755 "$DIR/bin/sysu-auth" /usr/libexec/sysu-net/sysu-auth
install -m 0755 "$DIR/bin/sysu-net" /usr/bin/sysu-net
install -m 0755 "$DIR/bin/sysu-net-gui" /usr/bin/sysu-net-gui

echo "==> 安装 systemd / D-Bus / 桌面与托盘入口"
install -Dm644 "$DIR/packaging/systemd/sysu-netd.service" /etc/systemd/system/sysu-netd.service
install -Dm644 "$DIR/packaging/dbus/org.sysu.NetAuth.conf" /usr/share/dbus-1/system.d/org.sysu.NetAuth.conf
install -Dm755 "$DIR/packaging/systemd/sysu-net-sleep" /usr/lib/systemd/system-sleep/sysu-net
install -Dm644 "$DIR/packaging/desktop/sysu-net.desktop" /usr/share/applications/sysu-net.desktop
install -Dm644 "$DIR/packaging/desktop/sysu-net-autostart.desktop" /etc/xdg/autostart/sysu-net.desktop

for size in 32 128 256 512; do
    install -Dm644 "$DIR/icons/icon-${size}.png" \
        "/usr/share/icons/hicolor/${size}x${size}/apps/sysu-net.png"
done

echo "==> 刷新服务"
systemctl daemon-reload
systemctl enable --now sysu-netd.service
systemctl try-reload-or-restart dbus-broker.service 2>/dev/null || \
    systemctl try-reload-or-restart dbus.service 2>/dev/null || true
command -v restorecon >/dev/null 2>&1 && \
    restorecon -R /usr/libexec/sysu-net /usr/bin/sysu-net /usr/bin/sysu-net-gui \
        /etc/systemd/system/sysu-netd.service /usr/share/dbus-1/system.d/org.sysu.NetAuth.conf \
        2>/dev/null || true

echo
echo "安装完成。"
echo "  服务状态: systemctl status sysu-netd"
echo "  命令行:   sysu-net status"
echo "  托盘启动: sysu-net-gui --tray &"
EOF

chmod 0755 "$STAGE/install.sh" "$STAGE/uninstall.sh"
tar -C "$WORK" -czf "$OUT_DIR/${NAME}.tar.gz" "$NAME"
echo "生成完成：$OUT_DIR/${NAME}.tar.gz"

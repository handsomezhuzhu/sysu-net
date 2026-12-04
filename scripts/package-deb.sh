#!/bin/sh
# Build a Debian/Ubuntu .deb package containing sysu-netd, sysu-auth, sysu-net and sysu-net-gui.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${1:-$(awk -F'"' '/^version *=/{print $2; exit}' "$ROOT/Cargo.toml")}"
ARCH="${DEB_ARCH:-$(dpkg --print-architecture 2>/dev/null || echo amd64)}"
TARGET="${CARGO_TARGET_DIR:-$HOME/.cache/sysu-net-target}"
CORE="$ROOT/vendor/sysu-auth/src/sysu-auth"
OUT_DIR="${OUT_DIR:-$ROOT/dist}"

mkdir -p "$OUT_DIR"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

PKG="$WORK/sysu-net_${VERSION}_${ARCH}"
install -d -m 0755 "$PKG/DEBIAN"
install -d -m 0755 "$PKG/usr/libexec/sysu-net" "$PKG/usr/bin"

install -m 0755 "$TARGET/release/sysu-netd" "$PKG/usr/libexec/sysu-net/sysu-netd"
install -m 0755 "$CORE" "$PKG/usr/libexec/sysu-net/sysu-auth"
install -m 0755 "$TARGET/release/sysu-net" "$PKG/usr/bin/sysu-net"
install -m 0755 "$TARGET/release/sysu-net-gui" "$PKG/usr/bin/sysu-net-gui"

install -Dm644 "$ROOT/packaging/systemd/sysu-netd.service" "$PKG/usr/lib/systemd/system/sysu-netd.service"
install -Dm644 "$ROOT/packaging/dbus/org.sysu.NetAuth.conf" "$PKG/usr/share/dbus-1/system.d/org.sysu.NetAuth.conf"
install -Dm755 "$ROOT/packaging/systemd/sysu-net-sleep" "$PKG/usr/lib/systemd/system-sleep/sysu-net"
install -Dm644 "$ROOT/packaging/desktop/sysu-net.desktop" "$PKG/usr/share/applications/sysu-net.desktop"
install -Dm644 "$ROOT/packaging/desktop/sysu-net-autostart.desktop" "$PKG/etc/xdg/autostart/sysu-net.desktop"
install -Dm644 "$ROOT/LICENSE" "$PKG/usr/share/doc/sysu-net/copyright"

for size in 32 128 256 512; do
    install -Dm644 "$ROOT/crates/sysu-net-gui/icons/icon-${size}.png" \
        "$PKG/usr/share/icons/hicolor/${size}x${size}/apps/sysu-net.png"
done

cat > "$PKG/DEBIAN/conffiles" <<'EOF'
/etc/xdg/autostart/sysu-net.desktop
EOF

cat > "$PKG/DEBIAN/control" <<EOF
Package: sysu-net
Version: ${VERSION}
Section: net
Priority: optional
Architecture: ${ARCH}
Maintainer: handsomezhuzhu <2658601135@qq.com>
Depends: libwebkit2gtk-4.1-0, libgtk-3-0t64 | libgtk-3-0, libayatana-appindicator3-1 | libappindicator3-1, dbus, systemd
Recommends: network-manager
Homepage: https://github.com/handsomezhuzhu/sysu-net
Description: SYSU wired campus network (802.1X / Ruijie) client
 Sun Yat-sen University wired 802.1X authentication daemon (sysu-netd),
 CLI (sysu-net) and lightweight Tauri desktop tray client (sysu-net-gui).
EOF

cat > "$PKG/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
    getent group sysu-net >/dev/null || groupadd --system sysu-net
    if ! id -u sysu-net >/dev/null 2>&1; then
        useradd --system --gid sysu-net --home-dir /var/lib/sysu-net \
            --shell /usr/sbin/nologin sysu-net
    fi
    install -d -m 0700 -o sysu-net -g sysu-net /var/lib/sysu-net
    systemctl daemon-reload >/dev/null 2>&1 || true
    systemctl enable sysu-netd.service >/dev/null 2>&1 || true
    systemctl restart sysu-netd.service >/dev/null 2>&1 || true
    systemctl try-reload-or-restart dbus-broker.service >/dev/null 2>&1 || \
        systemctl try-reload-or-restart dbus.service >/dev/null 2>&1 || true
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q /usr/share/icons/hicolor >/dev/null 2>&1 || true
    fi
fi
EOF

cat > "$PKG/DEBIAN/prerm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "remove" ] || [ "$1" = "deconfigure" ]; then
    systemctl disable --now sysu-netd.service >/dev/null 2>&1 || true
fi
EOF

cat > "$PKG/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
systemctl daemon-reload >/dev/null 2>&1 || true
systemctl try-reload-or-restart dbus-broker.service >/dev/null 2>&1 || \
    systemctl try-reload-or-restart dbus.service >/dev/null 2>&1 || true
if [ "$1" = "purge" ]; then
    rm -rf /var/lib/sysu-net
    userdel sysu-net >/dev/null 2>&1 || true
    groupdel sysu-net >/dev/null 2>&1 || true
fi
EOF

chmod 0755 "$PKG/DEBIAN/postinst" "$PKG/DEBIAN/prerm" "$PKG/DEBIAN/postrm"
dpkg-deb --root-owner-group --build "$PKG" "$OUT_DIR/sysu-net_${VERSION}_${ARCH}.deb"
echo "生成完成：$OUT_DIR/sysu-net_${VERSION}_${ARCH}.deb"

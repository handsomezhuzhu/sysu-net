#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "请先用普通用户运行 ./scripts/build.sh，然后执行："
    echo "  sudo ./scripts/install.sh"
    exit 1
fi

cd "$(dirname "$0")/.."

USER_NAME="${SUDO_USER:-$USER}"
USER_HOME="$(getent passwd "$USER_NAME" | cut -d: -f6)"
TARGET="${CARGO_TARGET_DIR:-$USER_HOME/.cache/sysu-net-target}"
CORE="vendor/sysu-auth/src/sysu-auth"

if [ ! -x "$TARGET/release/sysu-netd" ] || [ ! -x "$TARGET/release/sysu-net-gui" ]; then
    echo "找不到 release 构建产物。请先以普通用户运行："
    echo "  ./scripts/build.sh"
    exit 1
fi

if [ ! -x "$CORE" ]; then
    echo "找不到认证核心，请先运行 ./scripts/build.sh"
    exit 1
fi

echo "==> 创建 sysu-net 系统用户"
getent group sysu-net >/dev/null || groupadd --system sysu-net
if ! id -u sysu-net >/dev/null 2>&1; then
    useradd --system --gid sysu-net --home-dir /var/lib/sysu-net \
        --shell /usr/sbin/nologin sysu-net
fi
install -d -m 0700 -o sysu-net -g sysu-net /var/lib/sysu-net

echo "==> 安装程序"
install -d -m 0755 /usr/libexec/sysu-net
install -m 0755 "$TARGET/release/sysu-netd" /usr/libexec/sysu-net/sysu-netd
install -m 0755 "$CORE" /usr/libexec/sysu-net/sysu-auth
install -m 0755 "$TARGET/release/sysu-net" /usr/bin/sysu-net
install -m 0755 "$TARGET/release/sysu-net-gui" /usr/bin/sysu-net-gui

echo "==> 安装 systemd / D-Bus / 桌面入口"
install -Dm644 packaging/systemd/sysu-netd.service /etc/systemd/system/sysu-netd.service
install -Dm644 packaging/dbus/org.sysu.NetAuth.conf /usr/share/dbus-1/system.d/org.sysu.NetAuth.conf
install -Dm755 packaging/systemd/sysu-net-sleep /usr/lib/systemd/system-sleep/sysu-net
install -Dm644 packaging/desktop/sysu-net.desktop /usr/share/applications/sysu-net.desktop
install -Dm644 packaging/desktop/sysu-net-autostart.desktop /etc/xdg/autostart/sysu-net.desktop

for size in 32 128 256 512; do
    install -Dm644 "crates/sysu-net-gui/icons/icon-${size}.png" \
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
echo "  图形界面: 应用菜单里的 “SYSU Net”"

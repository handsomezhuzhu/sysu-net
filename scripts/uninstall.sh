#!/bin/sh
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "请使用：sudo ./scripts/uninstall.sh"
    exit 1
fi

systemctl disable --now sysu-netd.service 2>/dev/null || true

rm -f /etc/systemd/system/sysu-netd.service
rm -f /usr/share/dbus-1/system.d/org.sysu.NetAuth.conf
rm -f /usr/lib/systemd/system-sleep/sysu-net
rm -f /usr/share/applications/sysu-net.desktop
rm -f /etc/xdg/autostart/sysu-net.desktop
rm -f /usr/bin/sysu-net /usr/bin/sysu-net-gui
rm -rf /usr/libexec/sysu-net
for size in 32 128 256 512; do
    rm -f "/usr/share/icons/hicolor/${size}x${size}/apps/sysu-net.png"
done

systemctl daemon-reload
systemctl try-reload-or-restart dbus-broker.service 2>/dev/null || \
    systemctl try-reload-or-restart dbus.service 2>/dev/null || true

if [ "${1:-}" = "--purge" ]; then
    rm -rf /var/lib/sysu-net
    userdel sysu-net 2>/dev/null || true
    groupdel sysu-net 2>/dev/null || true
    echo "已删除配置和系统用户。"
else
    echo "保留 /var/lib/sysu-net（如需彻底删除请加 --purge）。"
fi

echo "卸载完成。"

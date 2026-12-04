%global debug_package %{nil}

Name:           sysu-net
Version:        %{?_version}%{!?_version:0.1.0}
Release:        1%{?dist}
Summary:        SYSU wired campus network (802.1X / Ruijie) client

License:        GPL-3.0-or-later
URL:            https://github.com/handsomezhuzhu/sysu-net

Requires:       webkit2gtk4.1
Requires:       gtk3
Requires:       libappindicator-gtk3
Requires:       dbus
Requires:       systemd
Recommends:     NetworkManager

%description
中山大学有线校园网（802.1X / 锐捷）Linux 客户端。
包含后台守护进程 sysu-netd、认证核心 sysu-auth、命令行 sysu-net 与轻量图形托盘客户端 sysu-net-gui。

%install
rm -rf %{buildroot}
install -d -m 0755 %{buildroot}/usr/libexec/sysu-net
install -d -m 0755 %{buildroot}/usr/bin
install -m 0755 "%{_target_dir}/release/sysu-netd" %{buildroot}/usr/libexec/sysu-net/sysu-netd
install -m 0755 "%{_core_bin}" %{buildroot}/usr/libexec/sysu-net/sysu-auth
install -m 0755 "%{_target_dir}/release/sysu-net" %{buildroot}/usr/bin/sysu-net
install -m 0755 "%{_target_dir}/release/sysu-net-gui" %{buildroot}/usr/bin/sysu-net-gui

install -Dm644 "%{_src_dir}/packaging/systemd/sysu-netd.service" %{buildroot}/usr/lib/systemd/system/sysu-netd.service
install -Dm644 "%{_src_dir}/packaging/dbus/org.sysu.NetAuth.conf" %{buildroot}/usr/share/dbus-1/system.d/org.sysu.NetAuth.conf
install -Dm755 "%{_src_dir}/packaging/systemd/sysu-net-sleep" %{buildroot}/usr/lib/systemd/system-sleep/sysu-net
install -Dm644 "%{_src_dir}/packaging/desktop/sysu-net.desktop" %{buildroot}/usr/share/applications/sysu-net.desktop
install -Dm644 "%{_src_dir}/packaging/desktop/sysu-net-autostart.desktop" %{buildroot}/etc/xdg/autostart/sysu-net.desktop

for size in 32 128 256 512; do
    install -Dm644 "%{_src_dir}/crates/sysu-net-gui/icons/icon-${size}.png" \
        "%{buildroot}/usr/share/icons/hicolor/${size}x${size}/apps/sysu-net.png"
done
install -Dm644 "%{_src_dir}/LICENSE" %{buildroot}/usr/share/licenses/sysu-net/LICENSE

%pre
getent group sysu-net >/dev/null || groupadd --system sysu-net
if ! id -u sysu-net >/dev/null 2>&1; then
    useradd --system --gid sysu-net --home-dir /var/lib/sysu-net \
        --shell /usr/sbin/nologin sysu-net
fi

%post
install -d -m 0700 -o sysu-net -g sysu-net /var/lib/sysu-net
systemctl daemon-reload >/dev/null 2>&1 || true
if [ "$1" -eq 1 ]; then
    systemctl enable --now sysu-netd.service >/dev/null 2>&1 || true
else
    systemctl try-restart sysu-netd.service >/dev/null 2>&1 || true
fi
systemctl try-reload-or-restart dbus-broker.service >/dev/null 2>&1 || \
    systemctl try-reload-or-restart dbus.service >/dev/null 2>&1 || true
command -v restorecon >/dev/null 2>&1 && \
    restorecon -R /usr/libexec/sysu-net /usr/bin/sysu-net /usr/bin/sysu-net-gui \
        /usr/lib/systemd/system/sysu-netd.service \
        /usr/share/dbus-1/system.d/org.sysu.NetAuth.conf >/dev/null 2>&1 || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && \
    gtk-update-icon-cache -q /usr/share/icons/hicolor >/dev/null 2>&1 || true

%preun
if [ "$1" -eq 0 ]; then
    systemctl disable --now sysu-netd.service >/dev/null 2>&1 || true
fi

%postun
systemctl daemon-reload >/dev/null 2>&1 || true
systemctl try-reload-or-restart dbus-broker.service >/dev/null 2>&1 || \
    systemctl try-reload-or-restart dbus.service >/dev/null 2>&1 || true

%files
/usr/share/licenses/sysu-net/LICENSE
/usr/libexec/sysu-net/sysu-netd
/usr/libexec/sysu-net/sysu-auth
/usr/bin/sysu-net
/usr/bin/sysu-net-gui
/usr/lib/systemd/system/sysu-netd.service
/usr/share/dbus-1/system.d/org.sysu.NetAuth.conf
/usr/lib/systemd/system-sleep/sysu-net
/usr/share/applications/sysu-net.desktop
%config(noreplace) /etc/xdg/autostart/sysu-net.desktop
/usr/share/icons/hicolor/*/apps/sysu-net.png

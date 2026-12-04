<p align="center">
  <img src="assets/icon.png" alt="SYSU Net Icon" width="72" />
</p>

<h1 align="center">SYSU Net</h1>

<p align="center">
  中山大学有线校园网（802.1X / 锐捷）Linux 客户端。后台守护进程负责认证、心跳维护和断线重连，轻量桌面窗口与右上角托盘图标只负责展示和操作，关闭窗口不断网。
</p>

<p align="center">
  <img src="assets/screenshot-light.png" alt="SYSU Net 浅色界面" width="320" />
  &nbsp;&nbsp;
  <img src="assets/screenshot-dark.png" alt="SYSU Net 深色界面" width="320" />
</p>

## 特性

- **自动识别有线网卡**：自动优先选择已插网线的接口，支持指定网卡（兼容 USB 网卡 / 扩展坞）。
- **后台常驻与无感恢复**：`systemd` 开机自启、断线自动退避重连、休眠前优雅发送 `EAPOL-Logoff`、唤醒后自动重连、认证通过后自动触发 NetworkManager 获取 IPv4。
- **协议完整**：内置 GPL-3 的 `sysu-auth` C 核心，支持 EAP-MD5、锐捷私有扩展、SAM 直连会话维护、服务端拒绝原因中文解码。
- **极简窗口 + GNOME 托盘**：支持跟随系统 / 浅色 / 深色主题切换；关闭窗口自动收进右上角托盘，登录静默常驻；内置一键网络诊断与实时日志（自动隐藏密码）。
- **CLI 与 GUI 统一接口**：命令行 `sysu-net` 与图形客户端通过系统 D-Bus 共用同一个 `sysu-netd` 守护进程。

---

## 安装方式

直接前往 [Releases](https://github.com/handsomezhuzhu/sysu-net/releases/latest) 页面下载对应发行版的安装包（由 GitHub Actions 自动构建）。

### Debian / Ubuntu / Linux Mint / Pop!_OS（`.deb`）

```bash
# 下载最新 .deb 后安装（自动补齐依赖并启用后台服务）
sudo apt install ./sysu-net_*_amd64.deb
```

### Fedora / RHEL / CentOS Stream / openSUSE（`.rpm`）

```bash
# Fedora / RHEL
sudo dnf install ./sysu-net-*.x86_64.rpm

# openSUSE
sudo zypper install --allow-unsigned-rpm ./sysu-net-*.x86_64.rpm
```

### Arch Linux / Manjaro / EndeavourOS（`.pkg.tar.zst`）

```bash
sudo pacman -U ./sysu-net-*-x86_64.pkg.tar.zst
```

如需系统托盘图标支持（可选）：

```bash
sudo pacman -S libayatana-appindicator
```

### 其他 Linux 发行版（通用 `.tar.gz`）

```bash
tar -xzf sysu-net-v*-linux-x86_64.tar.gz
cd sysu-net-v*-linux-x86_64
sudo ./install.sh
```

> 通用包需要系统已安装 `webkit2gtk-4.1`、`gtk3`、`dbus` 与 `systemd`；如需托盘图标请安装 `libappindicator3` 或 `libayatana-appindicator3`。

### 从源码编译安装

需要 Rust 工具链（`rust-toolchain.toml` 已固定版本）、`gcc`、`make` 以及 WebKitGTK / GTK3 开发库：

```bash
# Debian / Ubuntu
sudo apt install -y build-essential pkg-config libwebkit2gtk-4.1-dev \
  libgtk-3-dev libsoup-3.0-dev librsvg2-dev libdbus-1-dev libayatana-appindicator3-dev

# Fedora
sudo dnf install -y gcc make pkgconf-pkg-config webkit2gtk4.1-devel \
  gtk3-devel libsoup3-devel librsvg2-devel dbus-devel libappindicator-gtk3-devel

# Arch Linux
sudo pacman -S --needed base-devel webkit2gtk-4.1 gtk3 libsoup3 librsvg dbus libayatana-appindicator
```

编译并安装：

```bash
./scripts/build.sh
sudo ./scripts/install.sh
```

---

## 快速使用

安装完成后，`sysu-netd` 服务已自动启用并运行：

1. **图形界面 / 托盘**
   - 从应用菜单打开 **SYSU Net**，或运行 `sysu-net-gui`（`sysu-net-gui --tray` 可直接静默启动到右上角托盘）。
   - 填写校园网 **NetID**（与连接 `SYSU-SECURE` 相同的账号）和密码，点击 **连接** 即可自动保存并开始认证。
   - 点击窗口关闭按钮会收进右上角托盘，不会退出或断网；在托盘菜单点击 **退出** 仅退出界面，后台认证仍保持在线。
   - **GNOME 桌面托盘提示**：GNOME 默认隐藏传统托盘，请启用 AppIndicator 扩展（如 `gnome-shell-extension-appindicator` / `appindicatorsupport@rgcjonas.gmail.com`）。

2. **命令行（`sysu-net`）**

```bash
sysu-net login             # 交互式保存 NetID/密码并连接
sysu-net status            # 查看认证状态、网卡、IP 与在线时长
sysu-net connect           # 开始认证
sysu-net disconnect        # 断开连接（发送 EAPOL-Logoff）
sysu-net ifaces            # 查看有线网卡列表
sysu-net set --iface auto  # 指定网卡（MAC/名称）或恢复自动选择
sysu-net diagnose          # 运行网卡、链路、IP、网关、DNS、外网 TCP 诊断
sysu-net logs -n 50        # 查看后台与认证核心日志（已隐藏密码）
```

---

## 卸载

- **通过包管理器安装的**：
  - Debian / Ubuntu：`sudo apt remove sysu-net`（彻底清除配置用 `sudo apt purge sysu-net`）
  - Fedora：`sudo dnf remove sysu-net`
  - Arch Linux：`sudo pacman -R sysu-net`
- **通过 `install.sh` 安装的**：
  ```bash
  sudo ./scripts/uninstall.sh          # 保留 /var/lib/sysu-net 配置
  sudo ./scripts/uninstall.sh --purge  # 同时删除配置和系统用户
  ```

---

## 本地开发与模拟调试（无需网线）

```bash
./scripts/run-dev.sh
```

该脚本会编译并启动一个 `--mock` 守护进程（配置隔离在 `~/.config/sysu-net-dev`）再打开窗口，无需插网线即可完整测试界面、托盘、多网卡切换、诊断和日志。

编译产物默认输出至 `~/.cache/sysu-net-target`，即使源码位于 NTFS/exFAT 分区也可正常编译。

## 架构与目录

```text
Tauri 2 GUI / Tray (sysu-net-gui)  ──┐
CLI (sysu-net)                     ──┼── D-Bus: org.sysu.NetAuth
                                     ▼
                              sysu-netd (sysu-net 用户 + CAP_NET_RAW)
                                     │ 私有 0700 运行目录 + 0600 临时配置
                                     ▼
                              sysu-auth (EAP-MD5 + 锐捷扩展 + SAM 心跳)
```

```text
crates/sysu-net-common   共享类型、校验与 D-Bus 常量
crates/sysu-net-client   同步 D-Bus 客户端（CLI / GUI 共用）
crates/sysu-netd         后台守护进程、网卡发现、核心托管、诊断
crates/sysu-net-cli      命令行工具 sysu-net
crates/sysu-net-gui      Tauri 2 极简窗口与托盘应用
vendor/sysu-auth         GPL-3 认证核心（C）
packaging/               systemd、D-Bus、桌面与托盘自启、rpm/arch 打包配置
scripts/                 构建、开发、安装、卸载与多发行版打包脚本
.github/workflows/       CI 测试与多发行版 Release 自动构建
```

## 安全与权限说明

- 守护进程以无登录权限的专用 `sysu-net` 用户运行，仅授予 `CAP_NET_RAW`，并启用 `ProtectSystem=strict`、`ProtectHome=yes`、`NoNewPrivileges=yes`。
- 凭据保存在 `/var/lib/sysu-net/config.json`（目录 `0700`，文件 `0600`，属主 `sysu-net`）；运行时生成的临时核心配置在 `sysu-auth` 读取后即由守护进程删除，所有日志均自动脱敏密码。
- 默认 D-Bus 策略面向单用户桌面；如用于多用户共享主机，可将 `packaging/dbus/org.sysu.NetAuth.conf` 中的 `context="default"` 收紧为特定用户组。

## License

GPL-3.0-or-later。`vendor/sysu-auth` 保留上游版权与许可，见其 `LICENSE` 与文件头。

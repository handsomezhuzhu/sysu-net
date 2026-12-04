//! The daemon's in-memory state and its state machine.

use std::collections::VecDeque;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde::Deserialize;
use sysu_net_common::{
    state, validate_credential, ConfigView, DiagnosticItem, Diagnostics, InterfaceInfo, Status,
    VERSION,
};

use crate::config::{ConfigStore, StoredConfig};
use crate::engine::{local_hms, Engine};
use crate::iface;

pub struct DaemonState {
    pub status: Status,
    pub config: StoredConfig,
    pub store: ConfigStore,
    pub ifaces: Vec<InterfaceInfo>,
    pub logs: VecDeque<String>,
    pub diagnostics: Diagnostics,
    pub mock: bool,
    engine: Engine,
    manual_disconnect: bool,
    mock_started: Option<Instant>,
    connected_since: Option<Instant>,
}

#[derive(Debug, Deserialize)]
pub struct PreferencesPatch {
    pub auto_connect: Option<bool>,
    pub notify: Option<bool>,
    pub theme: Option<String>,
    #[serde(default, deserialize_with = "deserialize_optional_nullable")]
    pub iface_id: Option<Option<String>>,
}

fn deserialize_optional_nullable<'de, D>(deserializer: D) -> Result<Option<Option<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Some(Option::<String>::deserialize(deserializer)?))
}

pub struct DiagnoseSnapshot {
    pub iface_name: Option<String>,
    pub mock: bool,
    pub status: Status,
}

impl DaemonState {
    pub fn new(mock: bool, config_dir: Option<PathBuf>) -> Self {
        let store = ConfigStore::new(config_dir);
        let config = store.load();
        let ifaces = if mock { mock_interfaces() } else { iface::list() };
        let has_carrier = ifaces.iter().any(|i| i.carrier);

        let mut status = Status {
            mock,
            username: if !config.username.is_empty() {
                Some(config.username.clone())
            } else {
                None
            },
            version: VERSION.to_string(),
            ..Status::default()
        };

        if !mock && !has_carrier {
            status.state = state::NO_CABLE.to_string();
            status.state_text = status.state_label().to_string();
            status.last_error = Some("没有检测到已插网线的有线网卡".to_string());
        }

        let mut logs = VecDeque::new();
        logs.push_back(format!(
            "[{}] sysu-netd {} 已启动（{}模式）",
            local_hms(),
            VERSION,
            if mock { "模拟" } else { "真实" }
        ));

        Self {
            status,
            config,
            store,
            ifaces,
            logs,
            diagnostics: Diagnostics::empty(),
            mock,
            engine: Engine::new(),
            manual_disconnect: false,
            mock_started: None,
            connected_since: None,
        }
    }

    fn select_interface(&self) -> Option<InterfaceInfo> {
        if let Some(id) = self.config.iface_id.as_deref() {
            self.ifaces.iter().find(|i| i.id == id || i.name == id).cloned()
        } else {
            self.ifaces
                .iter()
                .find(|i| i.carrier)
                .cloned()
                .or_else(|| self.ifaces.first().cloned())
        }
    }

    pub fn tick(&mut self) {
        if self.mock {
            self.ifaces = mock_interfaces();
            self.tick_mock();
            return;
        }

        self.ifaces = iface::list();

        let Some(wired) = self.select_interface() else {
            if self.engine.is_running() {
                self.engine.stop(&mut self.logs);
            }
            self.status.state = state::NO_CABLE.to_string();
            self.status.state_text = "未检测到网线".to_string();
            self.status.iface = None;
            self.status.iface_name = None;
            self.status.ipv4 = None;
            self.status.ipv6 = None;
            self.status.sam_age = None;
            self.status.uptime = 0;
            return;
        };

        if !wired.carrier {
            if self.engine.is_running() {
                self.engine.stop(&mut self.logs);
            }
            self.status.state = state::NO_CABLE.to_string();
            self.status.state_text = "未检测到网线".to_string();
            self.status.iface = Some(wired.id);
            self.status.iface_name = Some(wired.name);
            self.status.ipv4 = None;
            self.status.ipv6 = None;
            self.status.sam_age = None;
            self.status.uptime = 0;
            return;
        }

        // If user switched pinned interface while running, restart on the newly selected NIC.
        if let Some(running_iface) = self.engine.current_iface() {
            if running_iface != wired.name {
                self.log(format!("切换认证网卡：{running_iface} → {}", wired.name));
                self.engine.stop(&mut self.logs);
                if !self.manual_disconnect
                    && !self.config.username.is_empty()
                    && !self.config.password.is_empty()
                {
                    if let Err(err) = self.engine.start(
                        &wired.name,
                        &self.config.username,
                        &self.config.password,
                        &mut self.logs,
                    ) {
                        self.status.state = state::FAILED.to_string();
                        self.status.last_error = Some(err.to_string());
                    } else {
                        self.status.state = state::AUTHENTICATING.to_string();
                        self.status.last_error = None;
                    }
                }
            }
        }

        self.status.iface = Some(wired.id.clone());
        self.status.iface_name = Some(wired.name.clone());

        if self.engine.is_running() || self.engine.has_session() {
            self.engine.tick(
                &mut self.status,
                &self.config.username,
                &self.config.password,
                self.config.auto_connect,
                &mut self.logs,
            );
        }

        if !self.engine.is_running()
            && self.config.auto_connect
            && !self.manual_disconnect
            && !self.config.username.is_empty()
            && !self.config.password.is_empty()
            && self.status.state != state::FAILED
        {
            match self.engine.start(
                &wired.name,
                &self.config.username,
                &self.config.password,
                &mut self.logs,
            ) {
                Ok(()) => {
                    self.status.state = state::AUTHENTICATING.to_string();
                    self.status.last_error = None;
                    self.log("检测到网线，开始自动认证".to_string());
                }
                Err(err) => {
                    self.status.state = state::FAILED.to_string();
                    self.status.last_error = Some(err.to_string());
                    self.log(format!("自动认证启动失败：{err}"));
                }
            }
        } else if self.status.state == state::NO_CABLE {
            self.status.state = state::DISCONNECTED.to_string();
            self.status.last_error = None;
        }

        self.sync_text();
    }

    fn tick_mock(&mut self) {
        let selected = self.select_interface();
        if let Some(wired) = &selected {
            if !wired.carrier && self.status.state != state::ONLINE {
                self.status.state = state::NO_CABLE.to_string();
                self.status.iface = Some(wired.id.clone());
                self.status.iface_name = Some(wired.name.clone());
                self.status.ipv4 = None;
                self.status.ipv6 = None;
                self.status.uptime = 0;
                self.status.sam_age = None;
                self.sync_text();
                return;
            }
        }

        if self.status.state == state::AUTHENTICATING {
            if let Some(started) = self.mock_started {
                if started.elapsed() >= Duration::from_millis(1400) {
                    let iface = selected
                        .clone()
                        .unwrap_or_else(|| mock_interfaces().remove(0));
                    self.status.state = state::ONLINE.to_string();
                    self.status.last_error = None;
                    self.connected_since = Some(Instant::now());
                    self.status.iface = Some(iface.id);
                    self.status.iface_name = Some(iface.name);
                    self.status.ipv4 = Some("172.18.42.108".to_string());
                    self.status.ipv6 = Some("2001:da8:2001::42".to_string());
                    self.log("认证成功".to_string());
                    self.log("直连会话确认已收到匹配 ACK".to_string());
                }
            }
        }

        if self.status.state == state::ONLINE {
            if let Some(since) = self.connected_since {
                let secs = since.elapsed().as_secs();
                self.status.uptime = secs;
                self.status.sam_age = Some(secs % 120);
            }
        } else if self.status.state == state::NO_CABLE {
            if selected.as_ref().map(|i| i.carrier).unwrap_or(false) {
                self.status.state = state::DISCONNECTED.to_string();
                self.status.last_error = None;
            }
        }
        self.sync_text();
    }

    fn sync_text(&mut self) {
        self.status.state_text = self.status.state_label().to_string();
    }

    pub fn connect(&mut self) -> anyhow::Result<()> {
        self.manual_disconnect = false;
        if self.config.username.is_empty() || self.config.password.is_empty() {
            anyhow::bail!("请先填写 NetID 和密码");
        }

        self.status.username = Some(self.config.username.clone());
        self.status.last_error = None;
        self.status.uptime = 0;
        self.status.sam_age = None;

        let Some(wired) = self.select_interface() else {
            self.status.state = state::NO_CABLE.to_string();
            self.sync_text();
            anyhow::bail!("没有检测到有线网卡");
        };
        if !wired.carrier {
            self.status.state = state::NO_CABLE.to_string();
            self.status.iface = Some(wired.id);
            self.status.iface_name = Some(wired.name.clone());
            self.sync_text();
            anyhow::bail!("网线未插好（{} 无链路信号）", wired.name);
        }

        if self.mock {
            self.status.state = state::AUTHENTICATING.to_string();
            self.status.state_text = "认证中".to_string();
            self.status.iface = Some(wired.id);
            self.status.iface_name = Some(wired.name.clone());
            self.mock_started = Some(Instant::now());
            self.connected_since = None;
            self.log(format!("开始模拟认证（网卡 {}）", wired.name));
            self.log("发送 EAPOL-Start，等待交换机握手".to_string());
            return Ok(());
        }

        if self.engine.is_running()
            && self.engine.current_iface() == Some(&wired.name)
            && self.status.state == state::AUTHENTICATING
        {
            return Ok(());
        }

        self.engine.start(
            &wired.name,
            &self.config.username,
            &self.config.password,
            &mut self.logs,
        )?;
        self.status.state = state::AUTHENTICATING.to_string();
        self.status.iface = Some(wired.id);
        self.status.iface_name = Some(wired.name);
        self.sync_text();
        Ok(())
    }

    pub fn disconnect(&mut self) {
        self.manual_disconnect = true;
        self.engine.stop(&mut self.logs);
        self.status.state = state::DISCONNECTED.to_string();
        self.status.state_text = "未连接".to_string();
        self.status.last_error = None;
        self.status.ipv4 = None;
        self.status.ipv6 = None;
        self.status.sam_age = None;
        self.status.uptime = 0;
        self.connected_since = None;
        self.mock_started = None;
        self.log("已断开连接".to_string());
    }

    pub fn shutdown(&mut self) {
        if self.engine.is_running() {
            self.log("收到退出信号，正在优雅下线".to_string());
            self.engine.stop(&mut self.logs);
        }
    }

    pub fn set_credentials(&mut self, username: String, password: String) -> anyhow::Result<()> {
        let username = username.trim().to_string();
        validate_credential("NetID", &username).map_err(anyhow::Error::msg)?;
        if !password.is_empty() {
            validate_credential("密码", &password).map_err(anyhow::Error::msg)?;
        } else if self.config.password.is_empty() {
            anyhow::bail!("请填写密码");
        }

        self.config.username = username;
        if !password.is_empty() {
            self.config.password = password;
        }
        self.store.save(&self.config)?;
        self.status.username = Some(self.config.username.clone());
        if self.status.state == state::FAILED {
            self.status.state = state::DISCONNECTED.to_string();
            self.status.last_error = None;
            self.sync_text();
        }
        self.log("账号配置已保存".to_string());
        Ok(())
    }

    pub fn set_preferences(&mut self, patch: PreferencesPatch) -> anyhow::Result<()> {
        if let Some(v) = patch.auto_connect {
            self.config.auto_connect = v;
        }
        if let Some(v) = patch.notify {
            self.config.notify = v;
        }
        if let Some(v) = patch.theme {
            if matches!(v.as_str(), "system" | "light" | "dark") {
                self.config.theme = v;
            } else {
                anyhow::bail!("无效的主题选项：{v}");
            }
        }
        if let Some(v) = patch.iface_id {
            self.config.iface_id = v.filter(|s| !s.trim().is_empty());
        }
        self.store.save(&self.config)?;
        Ok(())
    }

    pub fn config_view(&self) -> ConfigView {
        self.config.view()
    }

    pub fn logs(&self, lines: usize) -> String {
        let lines = lines.clamp(1, 500);
        let skip = self.logs.len().saturating_sub(lines);
        self.logs
            .iter()
            .skip(skip)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn diagnose_snapshot(&self) -> DiagnoseSnapshot {
        let iface_name = self
            .status
            .iface_name
            .clone()
            .or_else(|| self.select_interface().map(|i| i.name));
        DiagnoseSnapshot {
            iface_name,
            mock: self.mock,
            status: self.status.clone(),
        }
    }

    pub fn record_diagnostics(&mut self, out: Diagnostics) {
        self.diagnostics = out;
    }

    fn log(&mut self, line: String) {
        if self.logs.len() >= 500 {
            self.logs.pop_front();
        }
        self.logs.push_back(format!("[{}] {}", local_hms(), line));
    }
}

pub fn run_diagnostics(snap: &DiagnoseSnapshot) -> Diagnostics {
    let mut items = Vec::new();

    if snap.mock {
        let online = snap.status.state == state::ONLINE;
        items.push(DiagnosticItem {
            name: "有线网卡".into(),
            ok: snap.iface_name.is_some(),
            detail: snap
                .iface_name
                .clone()
                .map(|n| format!("{n}（模拟）"))
                .unwrap_or_else(|| "未发现".into()),
        });
        items.push(DiagnosticItem {
            name: "网线链路".into(),
            ok: snap.status.state != state::NO_CABLE,
            detail: if snap.status.state != state::NO_CABLE {
                "已连接（模拟）".into()
            } else {
                "无信号（模拟）".into()
            },
        });
        items.push(DiagnosticItem {
            name: "IPv4 地址".into(),
            ok: snap.status.ipv4.is_some(),
            detail: snap
                .status
                .ipv4
                .clone()
                .unwrap_or_else(|| "未获取".into()),
        });
        items.push(DiagnosticItem {
            name: "IPv6 地址".into(),
            ok: snap.status.ipv6.is_some(),
            detail: snap
                .status
                .ipv6
                .clone()
                .unwrap_or_else(|| "未获取".into()),
        });
        items.push(DiagnosticItem {
            name: "认证状态".into(),
            ok: online,
            detail: snap.status.state_label().to_string(),
        });
    } else {
        let detail = snap.iface_name.as_deref().map(iface::detail);

        items.push(DiagnosticItem {
            name: "有线网卡".into(),
            ok: snap.iface_name.is_some(),
            detail: snap
                .iface_name
                .clone()
                .unwrap_or_else(|| "未发现".to_string()),
        });
        items.push(DiagnosticItem {
            name: "网线链路".into(),
            ok: detail.as_ref().map(|d| d.carrier).unwrap_or(false),
            detail: match &detail {
                Some(d) if d.carrier => "已连接".into(),
                Some(_) => "无信号".into(),
                None => "无网卡".into(),
            },
        });
        items.push(DiagnosticItem {
            name: "IPv4 地址".into(),
            ok: detail
                .as_ref()
                .and_then(|d| d.ipv4.as_deref())
                .map(iface::is_usable_ipv4)
                .unwrap_or(false),
            detail: detail
                .as_ref()
                .and_then(|d| d.ipv4.clone())
                .unwrap_or_else(|| "未获取".into()),
        });
        items.push(DiagnosticItem {
            name: "IPv6 地址".into(),
            ok: detail.as_ref().and_then(|d| d.ipv6.clone()).is_some(),
            detail: detail
                .as_ref()
                .and_then(|d| d.ipv6.clone())
                .unwrap_or_else(|| "未获取".into()),
        });
        items.push(DiagnosticItem {
            name: "默认网关".into(),
            ok: detail.as_ref().and_then(|d| d.gateway.clone()).is_some(),
            detail: detail
                .as_ref()
                .and_then(|d| d.gateway.clone())
                .unwrap_or_else(|| "未找到".into()),
        });
        items.push(DiagnosticItem {
            name: "认证状态".into(),
            ok: snap.status.state == state::ONLINE,
            detail: snap.status.state_label().to_string(),
        });

        if let (Some(name), Some(gw)) = (
            snap.iface_name.as_deref(),
            detail.as_ref().and_then(|d| d.gateway.clone()),
        ) {
            let ping = std::process::Command::new("ping")
                .args(["-I", name, "-c", "1", "-W", "1", &gw])
                .output();
            let ok = ping.map(|o| o.status.success()).unwrap_or(false);
            items.push(DiagnosticItem {
                name: "网关连通".into(),
                ok,
                detail: if ok {
                    format!("ping {gw} 成功")
                } else {
                    format!("ping {gw} 失败（可能需要先认证）")
                },
            });
        }
    }

    let resolved = "www.sysu.edu.cn:443"
        .to_socket_addrs()
        .ok()
        .and_then(|mut it| it.next());
    let dns = resolved.is_some();
    items.push(DiagnosticItem {
        name: "DNS 解析".into(),
        ok: dns,
        detail: if dns {
            "www.sysu.edu.cn 可解析".into()
        } else {
            "解析失败".into()
        },
    });

    let https = resolved
        .and_then(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok())
        .is_some();
    items.push(DiagnosticItem {
        name: "外网 TCP 443".into(),
        ok: https,
        detail: if https {
            "连接成功".into()
        } else {
            "连接失败".into()
        },
    });

    let mut report = String::new();
    for item in &items {
        report.push_str(if item.ok { "✓ " } else { "✗ " });
        report.push_str(&item.name);
        report.push_str(": ");
        report.push_str(&item.detail);
        report.push('\n');
    }
    report.push_str(&format!("状态: {}\n", snap.status.state_label()));
    if let Some(err) = &snap.status.last_error {
        report.push_str(&format!("最近错误: {err}\n"));
    }

    Diagnostics { items, report }
}

fn mock_interfaces() -> Vec<InterfaceInfo> {
    vec![
        InterfaceInfo {
            id: "02:00:00:00:00:01".to_string(),
            name: "enp3s0".to_string(),
            mac: "02:00:00:00:00:01".to_string(),
            carrier: true,
            wired: true,
        },
        InterfaceInfo {
            id: "00:e0:4c:68:01:a2".to_string(),
            name: "enx00e04c6801a2".to_string(),
            mac: "00:e0:4c:68:01:a2".to_string(),
            carrier: false,
            wired: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_patch_distinguishes_omitted_vs_null_iface() {
        let omitted: PreferencesPatch = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(omitted.iface_id, None);

        let cleared: PreferencesPatch = serde_json::from_str(r#"{"iface_id":null}"#).unwrap();
        assert_eq!(cleared.iface_id, Some(None));

        let pinned: PreferencesPatch =
            serde_json::from_str(r#"{"iface_id":"02:00:00:00:00:01"}"#).unwrap();
        assert_eq!(pinned.iface_id, Some(Some("02:00:00:00:00:01".to_string())));
    }
}

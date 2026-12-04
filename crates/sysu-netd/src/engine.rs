//! Supervises the vendored `sysu-auth` C core as a child process.
//!
//! The core owns the 802.1X + SAM state machine. This module:
//!   * prepares a private `0700` runtime directory (`SYSU_RUN_DIR`),
//!   * writes a `0600` runtime config and deletes it after the core reads it,
//!   * starts/stops the child gracefully (`SIGTERM` so `sysu-auth` sends `EAPOL_LOGOFF`),
//!   * reads the core's structured `status.json` and forwards redacted stderr logs,
//!   * watches the interface for a routable IPv4/IPv6 address.

use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Deserialize;
use sysu_net_common::{redact, state, Status};

use crate::iface;

#[derive(Debug, Clone, Deserialize)]
struct CoreStatus {
    state: String,
    reason: String,
    #[serde(default)]
    maintenance: String,
    #[serde(default)]
    pid: u32,
}

pub struct Engine {
    child: Option<Child>,
    lines: Option<Receiver<String>>,
    run_dir: Option<PathBuf>,
    conf: Option<PathBuf>,
    iface_name: Option<String>,
    started: Option<Instant>,
    authenticated_at: Option<Instant>,
    next_restart: Option<Instant>,
    attempts: u32,
    last_sam: Option<Instant>,
    core_authenticated: bool,
    reject_reason: Option<String>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let mut discard = VecDeque::new();
        self.stop(&mut discard);
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            child: None,
            lines: None,
            run_dir: None,
            conf: None,
            iface_name: None,
            started: None,
            authenticated_at: None,
            next_restart: None,
            attempts: 0,
            last_sam: None,
            core_authenticated: false,
            reject_reason: None,
        }
    }

    pub fn is_running(&self) -> bool {
        self.child.is_some()
    }

    pub fn has_session(&self) -> bool {
        self.iface_name.is_some()
    }

    pub fn current_iface(&self) -> Option<&str> {
        self.iface_name.as_deref()
    }

    pub fn start(
        &mut self,
        iface_name: &str,
        username: &str,
        password: &str,
        logs: &mut VecDeque<String>,
    ) -> Result<()> {
        self.stop(logs);

        let run_dir = ensure_run_dir()?;
        let conf = run_dir.join(format!("sysu-net-{}.conf", std::process::id()));
        write_conf(&conf, iface_name, username, password)?;

        let core = core_bin();
        if !core.exists() {
            let _ = fs::remove_file(&conf);
            anyhow::bail!("找不到认证核心：{}", core.display());
        }

        let mut child = Command::new(&core)
            .arg("--conf-file")
            .arg(&conf)
            .env("SYSU_LOG_STDERR", "1")
            .env("SYSU_RUN_DIR", &run_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("启动认证核心 {}", core.display()))?;

        let stderr = child.stderr.take();
        let (tx, rx) = mpsc::channel();
        if let Some(stderr) = stderr {
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            });
        }

        push_log(logs, format!("核心已启动：{} ({iface_name})", core.display()));
        self.child = Some(child);
        self.lines = Some(rx);
        self.run_dir = Some(run_dir);
        self.conf = Some(conf);
        self.iface_name = Some(iface_name.to_string());
        self.started = Some(Instant::now());
        self.authenticated_at = None;
        self.next_restart = None;
        self.last_sam = None;
        self.core_authenticated = false;
        self.reject_reason = None;
        Ok(())
    }

    pub fn stop(&mut self, logs: &mut VecDeque<String>) {
        if let Some(mut child) = self.child.take() {
            let pid = child.id();
            // Send SIGTERM first so sysu-auth catches it via signalfd and sends EAPOL-Logoff.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
            let mut exited = false;
            for _ in 0..30 {
                match child.try_wait() {
                    Ok(Some(_)) => {
                        exited = true;
                        break;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => break,
                }
            }
            if !exited {
                let _ = child.kill();
                let _ = child.wait();
                push_log(logs, "认证核心超时未退出，已强制终止".to_string());
            } else {
                push_log(logs, "认证核心已优雅退出（已发送下线通知）".to_string());
            }
        }
        self.lines = None;
        if let Some(conf) = self.conf.take() {
            let _ = fs::remove_file(conf);
        }
        self.iface_name = None;
        self.started = None;
        self.authenticated_at = None;
        self.next_restart = None;
        self.last_sam = None;
        self.core_authenticated = false;
        self.reject_reason = None;
    }

    /// Called once per second by the daemon ticker.
    pub fn tick(
        &mut self,
        status: &mut Status,
        username: &str,
        password: &str,
        auto_connect: bool,
        logs: &mut VecDeque<String>,
    ) {
        // Drain child stderr logs.
        if let Some(rx) = &self.lines {
            loop {
                match rx.try_recv() {
                    Ok(line) => {
                        let clean = redact(&line, password);
                        push_log(logs, clean.clone());
                        if is_positive_heartbeat_log(&clean) {
                            self.last_sam = Some(Instant::now());
                        }
                        if clean.contains("认证成功") {
                            self.core_authenticated = true;
                            self.authenticated_at.get_or_insert_with(Instant::now);
                            self.reject_reason = None;
                            status.last_error = None;
                        }
                        if let Some(reason) = clean.split_once("服务端拒绝认证：").map(|(_, r)| r.trim()) {
                            if !reason.is_empty() {
                                self.reject_reason = Some(reason.to_string());
                            }
                        }
                    }
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                }
            }
        }

        let iface_name = match self.iface_name.clone() {
            Some(name) => name,
            None => return,
        };

        // Check if child exited.
        if let Some(child) = &mut self.child {
            match child.try_wait() {
                Ok(Some(exit)) => {
                    self.child = None;
                    self.lines = None;
                    self.started = None;
                    self.authenticated_at = None;
                    self.core_authenticated = false;
                    if let Some(conf) = self.conf.take() {
                        let _ = fs::remove_file(conf);
                    }
                    status.state = state::FAILED.to_string();
                    status.last_error = Some(format!("认证核心退出：{exit}"));
                    status.uptime = 0;
                    status.sam_age = None;
                    push_log(logs, format!("认证核心退出：{exit}"));
                    if auto_connect {
                        self.attempts = self.attempts.saturating_add(1);
                        let delay = Duration::from_secs(3 * 2u64.pow(self.attempts.min(4)));
                        self.next_restart = Some(Instant::now() + delay);
                        push_log(logs, format!("{} 秒后重试", delay.as_secs()));
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    status.last_error = Some(format!("等待认证核心失败：{err}"));
                }
            }
        }

        // Restart after backoff.
        if self.child.is_none() {
            if let Some(at) = self.next_restart {
                if Instant::now() >= at {
                    self.next_restart = None;
                    if auto_connect && !username.is_empty() && !password.is_empty() {
                        match self.start(&iface_name, username, password, logs) {
                            Ok(()) => {
                                status.state = state::AUTHENTICATING.to_string();
                                status.last_error = None;
                            }
                            Err(err) => {
                                status.last_error = Some(err.to_string());
                                self.next_restart =
                                    Some(Instant::now() + Duration::from_secs(30));
                            }
                        }
                    }
                }
            }
            return;
        }

        let child_pid = self.child.as_ref().map(|c| c.id()).unwrap_or(0);
        let core_status = self
            .run_dir
            .as_deref()
            .and_then(|dir| read_core_status(dir, child_pid));

        // Once the core has started and written status.json (or 2s have passed),
        // delete the temporary credential file from disk.
        if self.conf.is_some()
            && (core_status.is_some()
                || self
                    .started
                    .map(|t| t.elapsed() >= Duration::from_secs(2))
                    .unwrap_or(false))
        {
            if let Some(conf) = self.conf.take() {
                let _ = fs::remove_file(conf);
            }
        }

        // Inspect interface addresses.
        let detail = iface::detail(&iface_name);
        status.iface = Some(detail.mac.clone());
        status.iface_name = Some(iface_name);
        status.ipv4 = detail.ipv4.clone();
        status.ipv6 = detail.ipv6.clone();

        let has_usable_ipv4 = detail
            .ipv4
            .as_deref()
            .map(iface::is_usable_ipv4)
            .unwrap_or(false);

        if let Some(cs) = core_status {
            match cs.state.as_str() {
                "authenticated" => {
                    self.core_authenticated = true;
                    let since = *self.authenticated_at.get_or_insert_with(Instant::now);
                    if cs.maintenance == "confirmed" && self.last_sam.is_none() {
                        self.last_sam = Some(Instant::now());
                    }
                    if has_usable_ipv4 {
                        status.state = state::ONLINE.to_string();
                        status.last_error = if cs.maintenance == "backoff" {
                            Some("直连会话维护暂时退避，正在重试".to_string())
                        } else {
                            None
                        };
                        status.uptime = since.elapsed().as_secs();
                        status.sam_age = self.last_sam.map(|t| t.elapsed().as_secs());
                        self.attempts = 0;
                    } else if since.elapsed() > Duration::from_secs(8) {
                        status.state = state::DEGRADED.to_string();
                        status.last_error = Some(
                            "认证已通过，但尚未获取有效 IPv4 地址（请检查 DHCP）".to_string(),
                        );
                        status.uptime = 0;
                        status.sam_age = None;
                    } else {
                        status.state = state::AUTHENTICATING.to_string();
                        status.last_error = Some("认证已通过，正在获取 IPv4 地址…".to_string());
                    }
                }
                "retrying" => {
                    self.core_authenticated = false;
                    self.authenticated_at = None;
                    status.uptime = 0;
                    status.sam_age = None;
                    let (target_state, msg) = describe_retry_reason(&cs.reason);
                    status.state = target_state.to_string();
                    status.last_error = if cs.reason == "rejected" {
                        self.reject_reason
                            .as_ref()
                            .map(|r| format!("服务端拒绝：{r}"))
                            .or_else(|| Some(msg.to_string()))
                    } else {
                        Some(msg.to_string())
                    };
                }
                "authenticating" | "starting" | "waiting" => {
                    self.core_authenticated = false;
                    self.authenticated_at = None;
                    status.state = state::AUTHENTICATING.to_string();
                    status.uptime = 0;
                    status.sam_age = None;
                    if cs.reason != "link_down" {
                        status.last_error = None;
                    }
                }
                _ => {}
            }
        } else if self.core_authenticated {
            // Fallback if status.json hasn't been parsed yet, using observed stderr auth success.
            let since = *self.authenticated_at.get_or_insert_with(Instant::now);
            if has_usable_ipv4 {
                status.state = state::ONLINE.to_string();
                status.last_error = None;
                status.uptime = since.elapsed().as_secs();
                status.sam_age = self.last_sam.map(|t| t.elapsed().as_secs());
                self.attempts = 0;
            } else if since.elapsed() > Duration::from_secs(8) {
                status.state = state::DEGRADED.to_string();
                status.last_error =
                    Some("认证已通过，但尚未获取有效 IPv4 地址（请检查 DHCP）".to_string());
            }
        }
    }
}

fn read_core_status(run_dir: &Path, expected_pid: u32) -> Option<CoreStatus> {
    let text = fs::read_to_string(run_dir.join("status.json")).ok()?;
    let parsed: CoreStatus = serde_json::from_str(&text).ok()?;
    if expected_pid != 0 && parsed.pid != 0 && parsed.pid != expected_pid {
        return None;
    }
    Some(parsed)
}

fn describe_retry_reason(reason: &str) -> (&'static str, &'static str) {
    match reason {
        "rejected" => (state::FAILED, "账号或密码错误，认证被服务端拒绝"),
        "timeout" | "round_timeout" => (state::AUTHENTICATING, "交换机响应超时，正在重试"),
        "server_logoff" => (state::AUTHENTICATING, "服务端要求下线，正在重新认证"),
        "server_reauth" => (state::AUTHENTICATING, "服务端要求重新认证"),
        "maintenance_timeout" => (state::AUTHENTICATING, "会话维护超时，正在重新认证"),
        "heartbeat_send_failed" => (state::AUTHENTICATING, "心跳发送失败，正在重试"),
        "send_failed" => (state::AUTHENTICATING, "发送认证报文失败，正在重试"),
        _ => (state::AUTHENTICATING, "认证未完成，正在重试"),
    }
}

fn is_positive_heartbeat_log(line: &str) -> bool {
    if line.contains("失败") || line.contains("未获回应") {
        return false;
    }
    line.contains("直连会话确认已收到匹配 ACK")
        || line.contains("服务端已确认地址认证")
        || (line.contains("直连发送：") && line.contains("成功=1"))
}

fn ensure_run_dir() -> Result<PathBuf> {
    let dir = if let Ok(runtime) = std::env::var("RUNTIME_DIRECTORY") {
        // systemd may pass colon-separated paths; use the first.
        PathBuf::from(runtime.split(':').next().unwrap_or(&runtime))
    } else if let Ok(xdg_rt) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(xdg_rt).join("sysu-net")
    } else {
        let uid = unsafe { libc::geteuid() };
        std::env::temp_dir().join(format!("sysu-net-{uid}"))
    };

    fs::create_dir_all(&dir).with_context(|| format!("创建运行目录 {}", dir.display()))?;
    let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    Ok(dir)
}

fn write_conf(path: &Path, iface: &str, username: &str, password: &str) -> Result<()> {
    let body = format!(
        "username={username}\npassword={password}\nnic={iface}\n\
         heartbeat=0\nstage-timeout=5\nwait-after-fail=30\nmax-retries=3\ndebug=1\n"
    );
    let mut file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(path)
        .with_context(|| format!("写入 {}", path.display()))?;
    file.write_all(body.as_bytes())?;
    Ok(())
}

fn core_bin() -> PathBuf {
    if let Ok(path) = std::env::var("SYSU_AUTH_BIN") {
        return PathBuf::from(path);
    }
    let installed = Path::new("/usr/libexec/sysu-net/sysu-auth");
    if installed.exists() {
        return installed.to_path_buf();
    }
    PathBuf::from(env!("SYSU_AUTH_BIN"))
}

fn push_log(logs: &mut VecDeque<String>, line: String) {
    if logs.len() >= 500 {
        logs.pop_front();
    }
    logs.push_back(format!("[{}] {}", local_hms(), line));
}

pub fn local_hms() -> String {
    unsafe {
        let mut now: libc::time_t = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if !libc::localtime_r(&mut now, &mut tm).is_null() {
            return format!("{:02}:{:02}:{:02}", tm.tm_hour, tm.tm_min, tm.tm_sec);
        }
    }
    "00:00:00".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_core_status_json() {
        let json = r#"{"state":"authenticated","reason":"accepted","device":"enp3s0","maintenance":"confirmed","since":42,"retry_at":0,"pid":1234,"version":"1.1.0"}"#;
        let parsed: CoreStatus = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.state, "authenticated");
        assert_eq!(parsed.reason, "accepted");
        assert_eq!(parsed.maintenance, "confirmed");
        assert_eq!(parsed.pid, 1234);
    }

    #[test]
    fn maps_retry_reasons() {
        let (st, msg) = describe_retry_reason("rejected");
        assert_eq!(st, state::FAILED);
        assert!(msg.contains("密码"));

        let (st, _) = describe_retry_reason("timeout");
        assert_eq!(st, state::AUTHENTICATING);
    }

    #[test]
    fn heartbeat_log_ignores_failures() {
        assert!(is_positive_heartbeat_log("直连会话确认已收到匹配 ACK"));
        assert!(is_positive_heartbeat_log("服务端已确认地址认证"));
        assert!(is_positive_heartbeat_log(
            "直连发送：地址确认=0，版本=2，事务=3，尝试=1，成功=1"
        ));
        assert!(!is_positive_heartbeat_log("直连心跳发送失败，120 秒后重试"));
        assert!(!is_positive_heartbeat_log("直连会话确认未获回应，15 秒后重试"));
    }
}

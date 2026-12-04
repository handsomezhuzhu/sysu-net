//! Types shared by the daemon, the CLI and the GUI.
//!
//! Everything that crosses the D-Bus boundary is serialised as a JSON string.
//! That keeps the interface stable while the Rust structs evolve.

use serde::{Deserialize, Serialize};

pub const BUS_NAME: &str = "org.sysu.NetAuth";
pub const OBJECT_PATH: &str = "/org/sysu/NetAuth";
pub const INTERFACE: &str = "org.sysu.NetAuth1";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Authentication states. The strings are part of the D-Bus/JSON contract.
pub mod state {
    pub const NO_CABLE: &str = "no_cable";
    pub const DISCONNECTED: &str = "disconnected";
    pub const AUTHENTICATING: &str = "authenticating";
    pub const ONLINE: &str = "online";
    pub const DEGRADED: &str = "degraded";
    pub const FAILED: &str = "failed";
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Status {
    pub state: String,
    pub state_text: String,
    pub iface: Option<String>,
    pub iface_name: Option<String>,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    /// Seconds since the last SAM heartbeat, when known.
    pub sam_age: Option<u64>,
    /// Seconds since the current session became online.
    pub uptime: u64,
    pub last_error: Option<String>,
    pub username: Option<String>,
    pub mock: bool,
    pub version: String,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            state: state::DISCONNECTED.to_string(),
            state_text: "未连接".to_string(),
            iface: None,
            iface_name: None,
            ipv4: None,
            ipv6: None,
            sam_age: None,
            uptime: 0,
            last_error: None,
            username: None,
            mock: false,
            version: VERSION.to_string(),
        }
    }
}

impl Status {
    pub fn state_label(&self) -> &'static str {
        match self.state.as_str() {
            state::NO_CABLE => "未检测到网线",
            state::DISCONNECTED => "未连接",
            state::AUTHENTICATING => "认证中",
            state::ONLINE => "已连接",
            state::DEGRADED => "已认证，网络异常",
            state::FAILED => "认证失败",
            _ => "未知状态",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterfaceInfo {
    /// Stable identifier: the MAC address.
    pub id: String,
    pub name: String,
    pub mac: String,
    pub carrier: bool,
    pub wired: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigView {
    pub username: String,
    pub has_password: bool,
    pub iface_id: Option<String>,
    pub auto_connect: bool,
    pub notify: bool,
    pub theme: String,
}

impl Default for ConfigView {
    fn default() -> Self {
        Self {
            username: String::new(),
            has_password: false,
            iface_id: None,
            auto_connect: true,
            notify: true,
            theme: "system".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostics {
    pub items: Vec<DiagnosticItem>,
    pub report: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagnosticItem {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

impl Diagnostics {
    pub fn empty() -> Self {
        Self {
            items: Vec::new(),
            report: "尚未运行诊断".to_string(),
        }
    }
}

/// Hide a secret in a log line. Used before anything reaches the GUI.
pub fn redact(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "******")
}

/// Format an uptime duration in seconds into concise Chinese text.
pub fn format_duration(seconds: u64) -> String {
    if seconds == 0 {
        return "0 秒".to_string();
    }
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 {
        format!("{h} 小时 {m} 分")
    } else if m > 0 {
        format!("{m} 分 {s} 秒")
    } else {
        format!("{s} 秒")
    }
}

/// Validate a credential string against `sysu-auth`'s config constraints:
/// non-empty, <= 64 bytes, no ASCII control characters or newlines.
pub fn validate_credential(label: &str, value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err(format!("{label}不能为空"));
    }
    if value.len() > 64 {
        return Err(format!("{label}长度不能超过 64 字节"));
    }
    if value.bytes().any(|b| b < 32 || b == 127) {
        return Err(format!("{label}不能包含换行或控制字符"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_hides_secret() {
        assert_eq!(redact("password=abc123 ok", "abc123"), "password=****** ok");
        assert_eq!(redact("nothing here", ""), "nothing here");
    }

    #[test]
    fn format_duration_readable() {
        assert_eq!(format_duration(0), "0 秒");
        assert_eq!(format_duration(45), "45 秒");
        assert_eq!(format_duration(125), "2 分 5 秒");
        assert_eq!(format_duration(3725), "1 小时 2 分");
    }

    #[test]
    fn validate_credential_rules() {
        assert!(validate_credential("NetID", "2024123456").is_ok());
        assert!(validate_credential("NetID", "").is_err());
        assert!(validate_credential("密码", "bad\nline").is_err());
        assert!(validate_credential("密码", &"a".repeat(65)).is_err());
    }
}

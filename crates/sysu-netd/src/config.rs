//! Local configuration. In the packaged build this lives in
//! `/var/lib/sysu-net` and is owned by the daemon user; in development it
//! lives under `$XDG_CONFIG_HOME/sysu-net`.

use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sysu_net_common::ConfigView;

fn default_true() -> bool {
    true
}

fn default_theme() -> String {
    "system".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredConfig {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub iface_id: Option<String>,
    #[serde(default = "default_true")]
    pub auto_connect: bool,
    #[serde(default = "default_true")]
    pub notify: bool,
    #[serde(default = "default_theme")]
    pub theme: String,
}

impl Default for StoredConfig {
    fn default() -> Self {
        Self {
            username: String::new(),
            password: String::new(),
            iface_id: None,
            auto_connect: true,
            notify: true,
            theme: "system".to_string(),
        }
    }
}

impl StoredConfig {
    pub fn view(&self) -> ConfigView {
        ConfigView {
            username: self.username.clone(),
            has_password: !self.password.is_empty(),
            iface_id: self.iface_id.clone(),
            auto_connect: self.auto_connect,
            notify: self.notify,
            theme: self.theme.clone(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl ConfigStore {
    pub fn new(dir: Option<PathBuf>) -> Self {
        let dir = dir.unwrap_or_else(default_dir);
        Self {
            path: dir.join("config.json"),
        }
    }

    pub fn load(&self) -> StoredConfig {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config: &StoredConfig) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
            }
        }

        let tmp = self.path.with_extension("json.tmp");
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
            .with_context(|| format!("writing {}", tmp.display()))?;
        file.write_all(serde_json::to_string_pretty(config)?.as_bytes())?;
        file.sync_all().ok();
        drop(file);
        fs::rename(&tmp, &self.path)
            .with_context(|| format!("renaming {}", self.path.display()))?;
        Ok(())
    }
}

fn default_dir() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        PathBuf::from(xdg).join("sysu-net")
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home).join(".config/sysu-net")
    } else {
        PathBuf::from("/tmp/sysu-net")
    }
}

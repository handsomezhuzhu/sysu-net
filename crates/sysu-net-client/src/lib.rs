//! Small synchronous client for the daemon's D-Bus API.

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;
use zbus::zvariant::Type;
use sysu_net_common::{
    ConfigView, Diagnostics, InterfaceInfo, Status, BUS_NAME, INTERFACE, OBJECT_PATH,
};

#[derive(Clone)]
pub struct Client {
    conn: zbus::Connection,
}

impl Client {
    pub fn session() -> Result<Self> {
        let conn = zbus::block_on(zbus::Connection::session())
            .context("连接会话 D-Bus 失败（sysu-netd 是否在运行？）")?;
        Ok(Self { conn })
    }

    pub fn system() -> Result<Self> {
        let conn = zbus::block_on(zbus::Connection::system())
            .context("连接系统 D-Bus 失败（sysu-netd 是否在运行？）")?;
        Ok(Self { conn })
    }

    /// Prefer the session daemon (development), then the system daemon
    /// (installed package). `SYSU_NET_BUS=system` forces the system bus.
    pub fn auto() -> Result<Self> {
        if std::env::var("SYSU_NET_BUS").as_deref() == Ok("system") {
            return Self::system();
        }
        if let Ok(client) = Self::session() {
            if client.status().is_ok() {
                return Ok(client);
            }
        }
        Self::system()
    }

    fn call<B>(&self, method: &str, body: B) -> Result<zbus::Message>
    where
        B: Serialize + Type,
    {
        zbus::block_on(self.conn.call_method(
            Some(BUS_NAME),
            OBJECT_PATH,
            Some(INTERFACE),
            method,
            &body,
        ))
        .with_context(|| format!("调用 {method} 失败"))
    }

    fn call_string<B>(&self, method: &str, body: B) -> Result<String>
    where
        B: Serialize + Type,
    {
        let reply = self.call(method, body)?;
        let text: String = reply
            .body()
            .deserialize()
            .with_context(|| format!("解析 {method} 返回失败"))?;
        Ok(text)
    }

    fn call_json<T: DeserializeOwned, B>(&self, method: &str, body: B) -> Result<T>
    where
        B: Serialize + Type,
    {
        let text = self.call_string(method, body)?;
        serde_json::from_str(&text).with_context(|| format!("解析 {method} JSON 失败"))
    }

    pub fn status(&self) -> Result<Status> {
        self.call_json("GetStatus", ())
    }

    pub fn config(&self) -> Result<ConfigView> {
        self.call_json("GetConfig", ())
    }

    pub fn interfaces(&self) -> Result<Vec<InterfaceInfo>> {
        self.call_json("ListInterfaces", ())
    }

    pub fn connect(&self) -> Result<()> {
        self.call("Connect", ()).map(|_| ())
    }

    pub fn disconnect(&self) -> Result<()> {
        self.call("Disconnect", ()).map(|_| ())
    }

    pub fn set_credentials(&self, username: &str, password: &str) -> Result<()> {
        self.call("SetCredentials", (username.to_string(), password.to_string())).map(|_| ())
    }

    pub fn set_preferences(&self, json: &str) -> Result<()> {
        self.call("SetPreferences", (json.to_string(),)).map(|_| ())
    }

    pub fn logs(&self, lines: u32) -> Result<String> {
        self.call_string("GetLogs", (lines,))
    }

    pub fn diagnose(&self) -> Result<Diagnostics> {
        self.call_json("Diagnose", ())
    }

    pub fn quit(&self) -> Result<()> {
        self.call("Quit", ()).map(|_| ())
    }

    pub fn ping(&self) -> Result<String> {
        self.call_string("Ping", ())
    }
}

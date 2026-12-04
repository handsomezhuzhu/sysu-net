//! D-Bus service exposed on `org.sysu.NetAuth`.

use std::sync::{Arc, Mutex};

use sysu_net_common::{ConfigView, Diagnostics, InterfaceInfo, BUS_NAME};

use crate::state::{run_diagnostics, DaemonState, PreferencesPatch};

pub struct Control {
    pub state: Arc<Mutex<DaemonState>>,
}

fn failed(err: impl std::fmt::Display) -> zbus::fdo::Error {
    zbus::fdo::Error::Failed(err.to_string())
}

#[zbus::interface(name = "org.sysu.NetAuth1")]
impl Control {
    #[zbus(name = "GetStatus")]
    async fn get_status(&self) -> zbus::fdo::Result<String> {
        let state = self.state.lock().map_err(failed)?;
        serde_json::to_string(&state.status).map_err(failed)
    }

    #[zbus(name = "GetConfig")]
    async fn get_config(&self) -> zbus::fdo::Result<String> {
        let state = self.state.lock().map_err(failed)?;
        let view: ConfigView = state.config_view();
        serde_json::to_string(&view).map_err(failed)
    }

    #[zbus(name = "ListInterfaces")]
    async fn list_interfaces(&self) -> zbus::fdo::Result<String> {
        let state = self.state.lock().map_err(failed)?;
        let list: Vec<InterfaceInfo> = state.ifaces.clone();
        serde_json::to_string(&list).map_err(failed)
    }

    #[zbus(name = "Connect")]
    async fn connect(&self) -> zbus::fdo::Result<()> {
        let mut state = self.state.lock().map_err(failed)?;
        state.connect().map_err(failed)
    }

    #[zbus(name = "Disconnect")]
    async fn disconnect(&self) -> zbus::fdo::Result<()> {
        let mut state = self.state.lock().map_err(failed)?;
        state.disconnect();
        Ok(())
    }

    #[zbus(name = "SetCredentials")]
    async fn set_credentials(&self, username: String, password: String) -> zbus::fdo::Result<()> {
        let mut state = self.state.lock().map_err(failed)?;
        state.set_credentials(username, password).map_err(failed)
    }

    #[zbus(name = "SetPreferences")]
    async fn set_preferences(&self, json: String) -> zbus::fdo::Result<()> {
        let patch: PreferencesPatch = serde_json::from_str(&json).map_err(failed)?;
        let mut state = self.state.lock().map_err(failed)?;
        state.set_preferences(patch).map_err(failed)
    }

    #[zbus(name = "GetLogs")]
    async fn get_logs(&self, lines: u32) -> zbus::fdo::Result<String> {
        let state = self.state.lock().map_err(failed)?;
        Ok(state.logs(lines as usize))
    }

    #[zbus(name = "Diagnose")]
    async fn diagnose(&self) -> zbus::fdo::Result<String> {
        // Take a snapshot under lock, then run network probes without blocking other D-Bus calls.
        let snapshot = {
            let state = self.state.lock().map_err(failed)?;
            state.diagnose_snapshot()
        };
        let out: Diagnostics = run_diagnostics(&snapshot);
        if let Ok(mut state) = self.state.lock() {
            state.record_diagnostics(out.clone());
        }
        serde_json::to_string(&out).map_err(failed)
    }

    #[zbus(name = "Quit")]
    async fn quit(&self) -> zbus::fdo::Result<()> {
        if let Ok(mut state) = self.state.lock() {
            state.shutdown();
        }
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_millis(150));
            std::process::exit(0);
        });
        Ok(())
    }

    #[zbus(name = "Ping")]
    async fn ping(&self) -> zbus::fdo::Result<String> {
        Ok(BUS_NAME.to_string())
    }
}

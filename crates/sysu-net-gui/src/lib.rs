//! Tauri backend: a thin bridge between the web UI and `sysu-netd`,
//! plus a GNOME / AppIndicator system tray icon.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use sysu_net_client::Client;
use sysu_net_common::{ConfigView, Diagnostics, InterfaceInfo, Status};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, WindowEvent};

const REPO_URL: &str = "https://github.com/handsomezhuzhu/sysu-net";
const APP_ICON_PNG: &[u8] = include_bytes!("../icons/icon-128.png");

fn load_app_icon() -> tauri::Result<Image<'static>> {
    Image::from_bytes(APP_ICON_PNG).map(|img| img.to_owned())
}

#[derive(Default)]
struct Backend {
    client: Mutex<Option<Client>>,
}

impl Backend {
    fn with<T>(&self, f: impl Fn(&Client) -> anyhow::Result<T>) -> Result<T, String> {
        let mut guard = self.client.lock().map_err(|e| e.to_string())?;
        if guard.is_none() {
            *guard = Some(Client::auto().map_err(|e| e.to_string())?);
        }
        let first = f(guard.as_ref().expect("client just created"));
        match first {
            Ok(val) => Ok(val),
            Err(_) => {
                *guard = None;
                let fresh = Client::auto().map_err(|e| e.to_string())?;
                let retry = f(&fresh).map_err(|e| e.to_string());
                if retry.is_ok() {
                    *guard = Some(fresh);
                }
                retry
            }
        }
    }
}

#[tauri::command]
fn get_status(backend: tauri::State<'_, Backend>) -> Result<Status, String> {
    backend.with(|client| client.status())
}

#[tauri::command]
fn get_config(backend: tauri::State<'_, Backend>) -> Result<ConfigView, String> {
    backend.with(|client| client.config())
}

#[tauri::command]
fn list_interfaces(backend: tauri::State<'_, Backend>) -> Result<Vec<InterfaceInfo>, String> {
    backend.with(|client| client.interfaces())
}

#[tauri::command]
fn connect(backend: tauri::State<'_, Backend>) -> Result<(), String> {
    backend.with(|client| client.connect())
}

#[tauri::command]
fn disconnect(backend: tauri::State<'_, Backend>) -> Result<(), String> {
    backend.with(|client| client.disconnect())
}

#[tauri::command]
fn save_credentials(
    backend: tauri::State<'_, Backend>,
    username: String,
    password: String,
) -> Result<(), String> {
    backend.with(|client| client.set_credentials(&username, &password))
}

#[tauri::command]
fn set_preferences(
    backend: tauri::State<'_, Backend>,
    patch: serde_json::Value,
) -> Result<(), String> {
    backend.with(|client| client.set_preferences(&patch.to_string()))
}

#[tauri::command]
fn get_logs(backend: tauri::State<'_, Backend>, lines: u32) -> Result<String, String> {
    backend.with(|client| client.logs(lines))
}

#[tauri::command]
async fn diagnose() -> Result<Diagnostics, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let client = Client::auto().map_err(|e| e.to_string())?;
        client.diagnose().map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn open_github() -> Result<(), String> {
    static LAST_OPEN: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let lock = LAST_OPEN.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = lock.lock() {
        if let Some(prev) = *guard {
            if prev.elapsed() < Duration::from_secs(2) {
                return Ok(());
            }
        }
        *guard = Some(Instant::now());
    }

    std::thread::spawn(|| {
        let opened = Command::new("gio")
            .args(["open", REPO_URL])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        if !opened {
            let _ = Command::new("xdg-open")
                .arg(REPO_URL)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    });
    Ok(())
}

/// Ask NetworkManager (using the logged-in desktop user's permission) to run DHCP
/// on the wired interface if it previously timed out into `disconnected` state
/// before 802.1X authentication completed.
#[tauri::command]
async fn request_dhcp(iface: String) -> Result<bool, String> {
    let iface = iface.trim().to_string();
    if iface.is_empty()
        || !iface
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Ok(false);
    }
    tauri::async_runtime::spawn_blocking(move || {
        let out = std::process::Command::new("nmcli")
            .env("LC_ALL", "C")
            .args(["-t", "-f", "DEVICE,STATE", "device", "status"])
            .output();
        let Ok(out) = out else {
            return Ok(false);
        };
        if !out.status.success() {
            return Ok(false);
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let is_disconnected = text.lines().any(|line| {
            let mut parts = line.splitn(2, ':');
            match (parts.next(), parts.next()) {
                (Some(dev), Some(st)) => dev == iface && st.trim() == "disconnected",
                _ => false,
            }
        });
        if !is_disconnected {
            return Ok(false);
        }
        let status = std::process::Command::new("nmcli")
            .args(["device", "connect", &iface])
            .status()
            .map_err(|e| e.to_string())?;
        Ok(status.success())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
        } else {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
        }
    }
}

fn instance_sock_path() -> PathBuf {
    if let Ok(rt) = std::env::var("XDG_RUNTIME_DIR") {
        PathBuf::from(rt).join("sysu-net-gui.sock")
    } else {
        std::env::temp_dir().join("sysu-net-gui.sock")
    }
}

/// If another GUI instance is already running in the tray, tell it to show its
/// window (unless `--tray` was requested) and return `true` so this process exits.
fn notify_existing_instance(start_in_tray: bool) -> bool {
    let path = instance_sock_path();
    let Ok(mut stream) = UnixStream::connect(&path) else {
        return false;
    };
    if !start_in_tray {
        let _ = stream.write_all(b"show\n");
    }
    true
}

fn spawn_instance_listener(app: AppHandle) {
    let path = instance_sock_path();
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else {
        return;
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut buf = [0u8; 32];
            if let Ok(n) = stream.read(&mut buf) {
                if std::str::from_utf8(&buf[..n])
                    .map(|s| s.contains("show"))
                    .unwrap_or(false)
                {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || show_main_window(&handle));
                }
            }
        }
    });
}

fn format_tray_status(s: &Status) -> String {
    let label = s.state_label();
    if s.state == sysu_net_common::state::ONLINE {
        if let Some(ip) = &s.ipv4 {
            return format!("状态：{label} ({ip})");
        }
    }
    format!("状态：{label}")
}

fn setup_tray(app: &mut tauri::App) -> tauri::Result<()> {
    let status_item = MenuItem::with_id(app, "status", "状态：连接服务中…", false, None::<&str>)?;
    let show_item = MenuItem::with_id(app, "show", "打开窗口", true, None::<&str>)?;
    let connect_item = MenuItem::with_id(app, "connect", "连接", true, None::<&str>)?;
    let disconnect_item = MenuItem::with_id(app, "disconnect", "断开", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let quit_item = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[
            &status_item,
            &show_item,
            &connect_item,
            &disconnect_item,
            &sep,
            &quit_item,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("sysu-net-tray")
        .menu(&menu)
        .tooltip("SYSU Net")
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main_window(app),
            "connect" => {
                std::thread::spawn(|| {
                    if let Ok(client) = Client::auto() {
                        let _ = client.connect();
                    }
                });
            }
            "disconnect" => {
                std::thread::spawn(|| {
                    if let Ok(client) = Client::auto() {
                        let _ = client.disconnect();
                    }
                });
            }
            "quit" => {
                let _ = std::fs::remove_file(instance_sock_path());
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main_window(tray.app_handle());
            }
        });

    let icon = load_app_icon()?;
    builder = builder.icon(icon);

    let tray = builder.build(app)?;

    // Keep tray status text & tooltip synced with sysu-netd even when window is hidden.
    let app_handle = app.handle().clone();
    let status_handle = status_item.clone();
    std::thread::spawn(move || {
        let mut client: Option<Client> = None;
        let mut last_text = String::new();
        loop {
            let res = match &client {
                Some(c) => c.status(),
                None => Client::auto().and_then(|c| {
                    let s = c.status()?;
                    client = Some(c);
                    Ok(s)
                }),
            };
            let text = match res {
                Ok(s) => format_tray_status(&s),
                Err(_) => {
                    client = None;
                    "状态：后台服务未连接".to_string()
                }
            };
            if text != last_text {
                last_text = text.clone();
                let item = status_handle.clone();
                let tray_ref = tray.clone();
                let _ = app_handle.run_on_main_thread(move || {
                    let _ = item.set_text(&text);
                    let _ = tray_ref.set_tooltip(Some(format!("SYSU Net · {text}")));
                });
            }
            std::thread::sleep(Duration::from_secs(3));
        }
    });

    Ok(())
}

pub fn run() {
    let start_in_tray = std::env::args().any(|a| a == "--tray" || a == "--minimized");
    if notify_existing_instance(start_in_tray) {
        return;
    }

    tauri::Builder::default()
        .manage(Backend::default())
        .setup(move |app| {
            setup_tray(app)?;
            spawn_instance_listener(app.handle().clone());
            if let Some(window) = app.get_webview_window("main") {
                if let Ok(icon) = load_app_icon() {
                    let _ = window.set_icon(icon);
                }
                if start_in_tray {
                    let _ = window.hide();
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // Hide to the GNOME top-right tray instead of exiting.
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_status,
            get_config,
            list_interfaces,
            connect,
            disconnect,
            save_credentials,
            set_preferences,
            get_logs,
            diagnose,
            request_dhcp,
            open_github,
        ])
        .run(tauri::generate_context!())
        .expect("error while running SYSU Net");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_decodes_cleanly() {
        let icon = load_app_icon().expect("embedded icon-128.png should decode");
        assert_eq!(icon.width(), 128);
        assert_eq!(icon.height(), 128);
    }
}

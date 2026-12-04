mod config;
mod engine;
mod iface;
mod service;
mod state;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use clap::Parser;
use sysu_net_common::{BUS_NAME, OBJECT_PATH};

use crate::service::Control;
use crate::state::DaemonState;

static SHUTDOWN: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_signal(_sig: libc::c_int) {
    SHUTDOWN.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() {
    unsafe {
        libc::signal(libc::SIGTERM, handle_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, handle_signal as *const () as libc::sighandler_t);
    }
}

#[derive(Debug, Parser)]
#[command(name = "sysu-netd", version, about = "SYSU wired 802.1X daemon")]
struct Args {
    /// Simulate authentication without touching the network.
    #[arg(long)]
    mock: bool,

    /// D-Bus to use. `session` is convenient for development; `system` is
    /// what the installed package uses.
    #[arg(long, value_parser = ["session", "system"], default_value = "session")]
    bus: String,

    /// Override the configuration directory (development only).
    #[arg(long)]
    config_dir: Option<PathBuf>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let mock = args.mock;
    let bus = args.bus.clone();

    install_signal_handlers();

    let state = Arc::new(Mutex::new(DaemonState::new(mock, args.config_dir)));

    {
        let state = state.clone();
        std::thread::spawn(move || loop {
            if SHUTDOWN.load(Ordering::SeqCst) {
                if let Ok(mut guard) = state.lock() {
                    guard.shutdown();
                }
                std::process::exit(0);
            }
            std::thread::sleep(Duration::from_millis(250));
            if SHUTDOWN.load(Ordering::SeqCst) {
                if let Ok(mut guard) = state.lock() {
                    guard.shutdown();
                }
                std::process::exit(0);
            }
            static TICK_COUNT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
            if TICK_COUNT.fetch_add(1, Ordering::Relaxed) % 4 == 0 {
                match state.lock() {
                    Ok(mut state) => state.tick(),
                    Err(_) => break,
                }
            }
        });
    }

    let control = Control { state };

    zbus::block_on(async move {
        let builder = match bus.as_str() {
            "system" => zbus::connection::Builder::system(),
            _ => zbus::connection::Builder::session(),
        };

        let connection = builder
            .name(BUS_NAME)
            .serve_at(OBJECT_PATH, control)
            .build()
            .await?;

        eprintln!(
            "sysu-netd {} listening on {} at {}",
            if mock { "(mock)" } else { "(real)" },
            BUS_NAME,
            connection
                .unique_name()
                .map(|n| n.to_string())
                .unwrap_or_default()
        );

        std::future::pending::<()>().await;
        Ok::<(), anyhow::Error>(())
    })?;

    Ok(())
}

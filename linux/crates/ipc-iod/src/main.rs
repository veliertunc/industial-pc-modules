//! ipc-iod — bridge between Linux and the supervisor MCU, plus USB/Ethernet event logging.
//!
//! Tasks:
//!  * `mcu::run`      owns /dev/ipc-mcu, reconnects, parses telemetry/events/responses
//!  * `kicker`        periodically kicks the MCU host watchdog
//!  * `hotplug::run`  polls sysfs for USB attach/detach and Ethernet carrier changes
//!  * `server::run`   JSON-lines API on /run/ipc/iod.sock for ipc-agentd
//!  * `store`         dedicated thread writing events/telemetry into SQLite

mod hotplug;
mod mcu;
mod server;
mod store;

use anyhow::Result;
use clap::Parser;
use ipc_common::notify;
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tracing::info;

#[derive(Parser)]
struct Args {
    #[arg(long, default_value = "/etc/ipc/iod.toml")]
    config: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub serial_port: String,
    pub db_path: PathBuf,
    pub socket_path: PathBuf,
    pub kick_interval_s: u64,
    /// Pushed to the MCU at connect (0 disables the host watchdog).
    pub mcu_wdt_timeout_s: u32,
    pub telemetry_store_s: i64,
    /// Action on a short press of the front button while in S0: "poweroff" | "ignore".
    pub on_button_short: String,
    pub shutdown_on_power_fail: bool,
    pub power_fail_grace_s: u64,
    pub monitor_usb: bool,
    pub monitor_eth: bool,
    pub hotplug_poll_ms: u64,
    /// Extra MCU settings pushed (RAM only, not saved to NVS) after every connect,
    /// e.g. `fan_present = 0`, `vin_low_mv = 17000`, `do_safe = 0`. See docs/protocol.md.
    pub mcu_settings: std::collections::BTreeMap<String, i64>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            serial_port: "/dev/ipc-mcu".into(),
            db_path: ipc_common::DEFAULT_DB.into(),
            socket_path: ipc_common::IOD_SOCKET.into(),
            kick_interval_s: 10,
            mcu_wdt_timeout_s: 120,
            telemetry_store_s: 10,
            on_button_short: "poweroff".into(),
            shutdown_on_power_fail: true,
            power_fail_grace_s: 5,
            monitor_usb: true,
            monitor_eth: true,
            hotplug_poll_ms: 2000,
            mcu_settings: Default::default(),
        }
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    ipc_common::init_logging("ipc-iod");
    let args = Args::parse();
    let cfg: Config = ipc_common::load_config(&args.config)?;
    let store = store::Store::spawn(cfg.db_path.clone())?;
    let mcu = Arc::new(mcu::Mcu::new(cfg.clone(), store.clone()));

    tokio::spawn(mcu::run(mcu.clone()));
    tokio::spawn(kicker(mcu.clone(), cfg.kick_interval_s));
    tokio::spawn(hotplug::run(cfg.clone(), store.clone()));
    let mut srv = tokio::spawn(server::run(cfg.socket_path.clone(), mcu.clone()));

    notify::ready();
    info!(port = %cfg.serial_port, "ipc-iod started");
    store.event("agent", "iod_start", ipc_proto::Severity::Info, serde_json::json!({ "version": env!("CARGO_PKG_VERSION") }));

    let mut wd = tokio::time::interval(Duration::from_secs(10));
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    loop {
        tokio::select! {
            _ = wd.tick() => notify::watchdog(),
            _ = term.recv() => break,
            _ = tokio::signal::ctrl_c() => break,
            res = &mut srv => anyhow::bail!("socket server exited: {res:?}"),
        }
    }
    info!("ipc-iod stopping");
    let _ = std::fs::remove_file(&cfg.socket_path);
    Ok(())
}

/// Kick the MCU host watchdog. If this daemon (or the whole OS) hangs, the MCU resets the module.
async fn kicker(mcu: Arc<mcu::Mcu>, every_s: u64) {
    let mut t = tokio::time::interval(Duration::from_secs(every_s.max(1)));
    loop {
        t.tick().await;
        if mcu.connected().await {
            if let Err(e) = mcu.request(serde_json::json!({ "cmd": "wdt_kick" })).await {
                tracing::debug!("wdt_kick: {e:#}");
            }
        }
    }
}

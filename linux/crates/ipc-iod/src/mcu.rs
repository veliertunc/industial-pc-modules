//! Supervisor MCU link: JSON lines over USB CDC-ACM (/dev/ipc-mcu).

use crate::store::Store;
use crate::Config;
use anyhow::{anyhow, bail, Result};
use ipc_common::now_ms;
use ipc_proto::{IoStatus, McuTelemetry, Severity};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, oneshot, Mutex, RwLock};
use tokio_serial::SerialPortBuilderExt;
use tracing::{info, warn};

pub struct Mcu {
    cfg: Config,
    store: Store,
    tx: mpsc::Sender<String>,
    rx: Mutex<Option<mpsc::Receiver<String>>>,
    pending: Mutex<HashMap<i64, oneshot::Sender<Value>>>,
    next_id: AtomicI64,
    status: RwLock<IoStatus>,
    last_tel_store: AtomicI64,
    power_fail_at: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl Mcu {
    pub fn new(cfg: Config, store: Store) -> Self {
        let (tx, rx) = mpsc::channel(64);
        Self {
            cfg,
            store,
            tx,
            rx: Mutex::new(Some(rx)),
            pending: Mutex::new(HashMap::new()),
            next_id: AtomicI64::new(1),
            status: RwLock::new(IoStatus::default()),
            last_tel_store: AtomicI64::new(0),
            power_fail_at: Mutex::new(None),
        }
    }

    pub async fn connected(&self) -> bool {
        self.status.read().await.connected
    }

    pub async fn status(&self) -> IoStatus {
        self.status.read().await.clone()
    }

    /// Send a command and wait for the matching `{"t":"rsp","id":..}`.
    pub async fn request(&self, mut cmd: Value) -> Result<Value> {
        if !self.connected().await {
            bail!("supervisor MCU not connected");
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        cmd["id"] = json!(id);
        let (otx, orx) = oneshot::channel();
        self.pending.lock().await.insert(id, otx);
        self.tx.send(cmd.to_string()).await.map_err(|_| anyhow!("link closed"))?;
        match tokio::time::timeout(Duration::from_secs(2), orx).await {
            Ok(Ok(rsp)) => {
                if rsp["ok"].as_i64() == Some(1) {
                    Ok(rsp)
                } else {
                    bail!("MCU error: {}", rsp["err"].as_str().unwrap_or("unknown"))
                }
            }
            _ => {
                self.pending.lock().await.remove(&id);
                bail!("MCU request timed out")
            }
        }
    }

    async fn on_line(self: &Arc<Self>, line: &str) {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            warn!("unparseable MCU line: {line}");
            return;
        };
        match v["t"].as_str() {
            Some("tel") => {
                let Ok(t) = serde_json::from_value::<McuTelemetry>(v) else { return };
                let now = now_ms();
                {
                    let mut st = self.status.write().await;
                    st.last_seen_ms = Some(now);
                    st.telemetry = Some(t.clone());
                }
                let last = self.last_tel_store.load(Ordering::Relaxed);
                if now - last >= self.cfg.telemetry_store_s * 1000 {
                    self.last_tel_store.store(now, Ordering::Relaxed);
                    self.store.telemetry(now, t);
                }
            }
            Some("rsp") => {
                if let Some(id) = v["id"].as_i64() {
                    if let Some(tx) = self.pending.lock().await.remove(&id) {
                        let _ = tx.send(v);
                    }
                }
            }
            Some("evt") => self.on_event(&v).await,
            _ => {}
        }
    }

    async fn on_event(self: &Arc<Self>, v: &Value) {
        let kind = v["kind"].as_str().unwrap_or("unknown").to_string();
        let sev = match kind.as_str() {
            "wdt_reset" | "vin_low" | "overtemp" | "do_fault" => Severity::Error,
            "usb_fault" | "btn_long" => Severity::Warning,
            _ => Severity::Info,
        };
        let source = match kind.as_str() {
            "vin_low" | "vin_ok" | "btn_short" | "btn_long" | "pstate" | "wdt_reset" | "boot" => "power",
            _ => "mcu",
        };
        self.store.event(source, &kind, sev, json!({ "ch": v["ch"], "val": v["val"] }));

        match kind.as_str() {
            "btn_short" if self.cfg.on_button_short == "poweroff" => {
                info!("front button: orderly shutdown");
                spawn_systemctl("poweroff");
            }
            "vin_low" if self.cfg.shutdown_on_power_fail => {
                let grace = self.cfg.power_fail_grace_s;
                warn!("input power low: shutting down in {grace}s unless it recovers");
                let me = self.clone();
                let h = tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_secs(grace)).await;
                    me.store.event("power", "power_fail_shutdown", Severity::Error, json!({}));
                    spawn_systemctl("poweroff");
                });
                *self.power_fail_at.lock().await = Some(h);
            }
            "vin_ok" => {
                if let Some(h) = self.power_fail_at.lock().await.take() {
                    h.abort();
                    info!("input power recovered, shutdown cancelled");
                }
            }
            "boot" => {
                // MCU rebooted (DFU or reset): refresh version + config.
                tokio::spawn(after_connect(self.clone()));
            }
            _ => {}
        }
    }
}

fn spawn_systemctl(action: &'static str) {
    tokio::spawn(async move {
        match tokio::process::Command::new("systemctl").arg(action).status().await {
            Ok(s) if s.success() => {}
            Ok(s) => warn!("systemctl {action} exited with {s}"),
            Err(e) => warn!("systemctl {action}: {e}"),
        }
    });
}

async fn after_connect(mcu: Arc<Mcu>) {
    tokio::time::sleep(Duration::from_millis(300)).await;
    match mcu.request(json!({ "cmd": "version" })).await {
        Ok(r) => {
            let mut st = mcu.status.write().await;
            st.fw = r["fw"].as_str().map(String::from);
            st.board = r["board"].as_str().map(String::from);
            info!(fw = ?st.fw, board = ?st.board, "supervisor MCU identified");
        }
        Err(e) => warn!("MCU version query failed: {e:#}"),
    }
    let wdt = mcu.cfg.mcu_wdt_timeout_s;
    if let Err(e) = mcu.request(json!({ "cmd": "cfg_set", "key": "wdt_s", "val": wdt })).await {
        warn!("setting MCU watchdog timeout: {e:#}");
    }
    for (key, val) in &mcu.cfg.mcu_settings {
        match mcu.request(json!({ "cmd": "cfg_set", "key": key, "val": val })).await {
            Ok(_) => info!(%key, val, "MCU setting applied"),
            Err(e) => warn!(%key, "setting MCU {key}: {e:#}"),
        }
    }
}

/// Connection supervisor: open the port, pump lines both ways, reconnect on failure.
pub async fn run(mcu: Arc<Mcu>) {
    let mut rx = mcu.rx.lock().await.take().expect("mcu::run started twice");
    let path = mcu.cfg.serial_port.clone();
    let mut was_connected = false;
    loop {
        match tokio_serial::new(&path, 115_200).open_native_async() {
            Ok(port) => {
                info!("connected to supervisor on {path}");
                mcu.status.write().await.connected = true;
                mcu.store.event("mcu", "link_up", Severity::Info, json!({ "port": path }));
                was_connected = true;
                tokio::spawn(after_connect(mcu.clone()));

                let (r, mut w) = tokio::io::split(port);
                let mut lines = BufReader::new(r).lines();
                loop {
                    tokio::select! {
                        line = lines.next_line() => match line {
                            Ok(Some(l)) => mcu.on_line(l.trim()).await,
                            Ok(None) => break,
                            Err(e) => { warn!("serial read: {e}"); break; }
                        },
                        out = rx.recv() => match out {
                            Some(mut s) => {
                                s.push('\n');
                                if let Err(e) = w.write_all(s.as_bytes()).await { warn!("serial write: {e}"); break; }
                            }
                            None => return,
                        }
                    }
                }
                mcu.status.write().await.connected = false;
                mcu.pending.lock().await.clear();
                mcu.store.event("mcu", "link_down", Severity::Warning, json!({ "port": path }));
            }
            Err(e) => {
                if was_connected {
                    warn!("cannot open {path}: {e}");
                    was_connected = false;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

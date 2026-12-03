//! ipc-sysmond — samples system metrics, persists them, and raises threshold alerts.

mod collect;

use anyhow::Result;
use clap::Parser;
use ipc_common::{db, notify, now_ms};
use ipc_proto::{Event, MetricsSnapshot, Severity};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

#[derive(Parser)]
struct Args {
    #[arg(long, default_value = "/etc/ipc/sysmond.toml")]
    config: PathBuf,
}

#[derive(Deserialize)]
#[serde(default)]
struct Config {
    interval_s: u64,
    db_path: PathBuf,
    metrics_json: PathBuf,
    metrics_retention_h: i64,
    events_retention_d: i64,
    cpu_temp_warn_c: f32,
    cpu_temp_crit_c: f32,
    mem_warn_pct: f32,
    disk_warn_pct: f32,
    /// Minimum interval between repeated log entries for a still-active alert.
    alert_repeat_s: i64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            interval_s: 5,
            db_path: ipc_common::DEFAULT_DB.into(),
            metrics_json: ipc_common::METRICS_JSON.into(),
            metrics_retention_h: 72,
            events_retention_d: 30,
            cpu_temp_warn_c: 90.0,
            cpu_temp_crit_c: 100.0,
            mem_warn_pct: 92.0,
            disk_warn_pct: 90.0,
            alert_repeat_s: 900,
        }
    }
}

/// Tracks active alerts so we log on transitions (and re-log at most every `repeat`).
struct Alerts {
    active: HashMap<String, i64>,
    repeat_ms: i64,
}

impl Alerts {
    fn check(&mut self, conn: &rusqlite::Connection, key: &str, firing: bool, sev: Severity, detail: serde_json::Value) {
        let now = now_ms();
        match (firing, self.active.get(key).copied()) {
            (true, Some(last)) if now - last < self.repeat_ms => {}
            (true, _) => {
                warn!(alert = key, %detail, "alert");
                self.active.insert(key.to_string(), now);
                self.store(conn, key, sev, detail);
            }
            (false, Some(_)) => {
                info!(alert = key, "alert cleared");
                self.active.remove(key);
                self.store(conn, &format!("{key}_cleared"), Severity::Info, detail);
            }
            (false, None) => {}
        }
    }

    fn store(&self, conn: &rusqlite::Connection, kind: &str, severity: Severity, detail: serde_json::Value) {
        let e = Event { id: 0, ts_ms: now_ms(), source: "system".into(), kind: kind.into(), severity, detail };
        if let Err(err) = db::insert_event(conn, &e) {
            error!("storing event: {err:#}");
        }
    }
}

fn evaluate(cfg: &Config, a: &mut Alerts, conn: &rusqlite::Connection, m: &MetricsSnapshot) {
    if let Some(t) = m.max_temp_c() {
        a.check(conn, "temp_critical", t >= cfg.cpu_temp_crit_c, Severity::Error, serde_json::json!({ "max_c": t }));
        a.check(conn, "temp_high", t >= cfg.cpu_temp_warn_c && t < cfg.cpu_temp_crit_c, Severity::Warning,
                serde_json::json!({ "max_c": t }));
    }
    let mem = m.mem_used_pct();
    a.check(conn, "memory_high", mem >= cfg.mem_warn_pct, Severity::Warning, serde_json::json!({ "used_pct": mem }));
    for d in &m.disks {
        let pct = if d.total_b > 0 { 100.0 * d.used_b as f32 / d.total_b as f32 } else { 0.0 };
        a.check(conn, &format!("disk_full:{}", d.mount), pct >= cfg.disk_warn_pct, Severity::Warning,
                serde_json::json!({ "mount": d.mount, "used_pct": pct }));
    }
}

fn main() -> Result<()> {
    ipc_common::init_logging("ipc-sysmond");
    let args = Args::parse();
    let cfg: Config = ipc_common::load_config(&args.config)?;
    let conn = db::open_rw(&cfg.db_path)?;
    let mut col = collect::Collector::default();
    let mut alerts = Alerts { active: HashMap::new(), repeat_ms: cfg.alert_repeat_s * 1000 };

    for sig in [libc::SIGTERM, libc::SIGINT] {
        // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
        unsafe { libc::signal(sig, on_signal as *const () as libc::sighandler_t) };
    }

    col.sample(); // prime CPU/net deltas
    std::thread::sleep(Duration::from_millis(500));
    notify::ready();
    info!(interval_s = cfg.interval_s, "ipc-sysmond started");
    db::insert_event(&conn, &Event {
        id: 0, ts_ms: now_ms(), source: "system".into(), kind: "sysmond_start".into(),
        severity: Severity::Info, detail: serde_json::json!({ "version": env!("CARGO_PKG_VERSION") }),
    })?;

    let mut last_prune: Option<Instant> = None; // Instant - 1h would panic shortly after boot
    while !STOP.load(Ordering::Relaxed) {
        let t0 = Instant::now();
        let m = col.sample();
        if let Ok(js) = serde_json::to_vec(&m) {
            if let Err(e) = ipc_common::write_atomic(&cfg.metrics_json, &js) {
                warn!("writing {}: {e}", cfg.metrics_json.display());
            }
        }
        if let Err(e) = db::insert_metrics(&conn, &m) {
            error!("insert metrics: {e:#}");
        }
        evaluate(&cfg, &mut alerts, &conn, &m);

        if last_prune.is_none_or(|t| t.elapsed() > Duration::from_secs(3600)) {
            last_prune = Some(Instant::now());
            let now = now_ms();
            if let Err(e) = db::prune(&conn, now - cfg.metrics_retention_h * 3_600_000, now - cfg.events_retention_d * 86_400_000) {
                error!("prune: {e:#}");
            }
        }
        notify::watchdog();
        notify::status(&format!("cpu {:.0}% mem {:.0}%", m.cpu_pct, m.mem_used_pct()));
        let el = t0.elapsed();
        let period = Duration::from_secs(cfg.interval_s.max(1));
        if el < period {
            std::thread::sleep(period - el);
        }
    }
    info!("ipc-sysmond stopping");
    Ok(())
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

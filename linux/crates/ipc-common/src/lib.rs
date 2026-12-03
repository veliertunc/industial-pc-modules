//! Linux-side helpers shared by the IPC daemons.

pub mod db;

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const DEFAULT_DB: &str = "/var/lib/ipc/ipc.db";
pub const METRICS_JSON: &str = "/run/ipc/metrics.json";
pub const IOD_SOCKET: &str = "/run/ipc/iod.sock";

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Load a TOML config file; falls back to `Default` when the file does not exist.
pub fn load_config<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match std::fs::read_to_string(path) {
        Ok(s) => toml::from_str(&s).with_context(|| format!("parsing {}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
    }
}

/// Log to journald when available (structured, with SYSLOG_IDENTIFIER), else to stderr.
pub fn init_logging(ident: &str) {
    use tracing_subscriber::prelude::*;
    use tracing_subscriber::EnvFilter;

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let registry = tracing_subscriber::registry().with(filter);
    match tracing_journald::layer() {
        Ok(layer) if std::env::var_os("JOURNAL_STREAM").is_some() || std::env::var_os("INVOCATION_ID").is_some() => {
            registry.with(layer.with_syslog_identifier(ident.to_string())).init()
        }
        _ => registry.with(tracing_subscriber::fmt::layer().with_target(false)).init(),
    }
}

/// systemd notify helpers (no-ops when not started by systemd).
pub mod notify {
    use sd_notify::NotifyState;

    pub fn ready() {
        let _ = sd_notify::notify(false, &[NotifyState::Ready]);
    }
    pub fn watchdog() {
        let _ = sd_notify::notify(false, &[NotifyState::Watchdog]);
    }
    pub fn status(msg: &str) {
        let _ = sd_notify::notify(false, &[NotifyState::Status(msg)]);
    }
}

/// Atomically replace `path` with `data` (write temp + rename).
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

//! SQLite writer thread (rusqlite is blocking; keep it off the async runtime).

use anyhow::Result;
use ipc_common::{db, now_ms};
use ipc_proto::{Event, McuTelemetry, Severity};
use std::path::PathBuf;
use std::sync::mpsc;
use tracing::{error, info, warn};

enum Msg {
    Event(Event),
    Telemetry(i64, McuTelemetry),
}

#[derive(Clone)]
pub struct Store {
    tx: mpsc::Sender<Msg>,
}

impl Store {
    pub fn spawn(path: PathBuf) -> Result<Self> {
        let conn = db::open_rw(&path)?;
        let (tx, rx) = mpsc::channel::<Msg>();
        std::thread::Builder::new().name("db-writer".into()).spawn(move || {
            for msg in rx {
                let r = match &msg {
                    Msg::Event(e) => db::insert_event(&conn, e).map(|_| ()),
                    Msg::Telemetry(ts, t) => db::insert_telemetry(&conn, *ts, t),
                };
                if let Err(e) = r {
                    error!("db write: {e:#}");
                }
            }
        })?;
        Ok(Self { tx })
    }

    /// Persist an event and mirror it to the journal with matching priority.
    pub fn event(&self, source: &str, kind: &str, severity: Severity, detail: serde_json::Value) {
        match severity {
            Severity::Error => error!(source, kind, %detail, "event"),
            Severity::Warning => warn!(source, kind, %detail, "event"),
            Severity::Info => info!(source, kind, %detail, "event"),
        }
        let e = Event { id: 0, ts_ms: now_ms(), source: source.into(), kind: kind.into(), severity, detail };
        let _ = self.tx.send(Msg::Event(e));
    }

    pub fn telemetry(&self, ts_ms: i64, t: McuTelemetry) {
        let _ = self.tx.send(Msg::Telemetry(ts_ms, t));
    }
}

//! SQLite store shared by the daemons (`/var/lib/ipc/ipc.db`, WAL mode).
//! Writers: ipc-sysmond (metrics, system events), ipc-iod (telemetry, IO events).
//! Reader: ipc-agentd.

use anyhow::Result;
use ipc_proto::{Event, McuTelemetry, MetricsSnapshot, Severity};
use rusqlite::{params, Connection, OpenFlags};
use std::path::Path;
use std::time::Duration;

const SCHEMA: &str = r#"
PRAGMA journal_mode=WAL;
PRAGMA synchronous=NORMAL;
CREATE TABLE IF NOT EXISTS metrics   (ts_ms INTEGER PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS telemetry (ts_ms INTEGER PRIMARY KEY, data TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS events (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    ts_ms    INTEGER NOT NULL,
    source   TEXT NOT NULL,
    kind     TEXT NOT NULL,
    severity TEXT NOT NULL,
    detail   TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS events_ts ON events(ts_ms);
"#;

pub fn open_rw(path: &Path) -> Result<Connection> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.execute_batch(SCHEMA)?;
    Ok(c)
}

pub fn open_ro(path: &Path) -> Result<Connection> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    c.busy_timeout(Duration::from_secs(5))?;
    Ok(c)
}

pub fn insert_metrics(c: &Connection, m: &MetricsSnapshot) -> Result<()> {
    c.execute("INSERT OR REPLACE INTO metrics(ts_ms, data) VALUES (?1, ?2)", params![m.ts_ms, serde_json::to_string(m)?])?;
    Ok(())
}

pub fn insert_telemetry(c: &Connection, ts_ms: i64, t: &McuTelemetry) -> Result<()> {
    c.execute("INSERT OR REPLACE INTO telemetry(ts_ms, data) VALUES (?1, ?2)", params![ts_ms, serde_json::to_string(t)?])?;
    Ok(())
}

pub fn insert_event(c: &Connection, e: &Event) -> Result<i64> {
    c.execute(
        "INSERT INTO events(ts_ms, source, kind, severity, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![e.ts_ms, e.source, e.kind, e.severity.as_str(), e.detail.to_string()],
    )?;
    Ok(c.last_insert_rowid())
}

pub fn query_metrics(c: &Connection, since_ms: i64, step: usize) -> Result<Vec<MetricsSnapshot>> {
    let mut st = c.prepare("SELECT data FROM metrics WHERE ts_ms >= ?1 ORDER BY ts_ms ASC")?;
    let rows = st.query_map(params![since_ms], |r| r.get::<_, String>(0))?;
    let step = step.max(1);
    let mut out = Vec::new();
    for (i, row) in rows.enumerate() {
        if i % step == 0 {
            if let Ok(m) = serde_json::from_str(&row?) {
                out.push(m);
            }
        }
    }
    Ok(out)
}

pub fn query_events(c: &Connection, since_ms: i64, source: Option<&str>, limit: usize) -> Result<Vec<Event>> {
    let sql = "SELECT id, ts_ms, source, kind, severity, detail FROM events
               WHERE ts_ms >= ?1 AND (?2 IS NULL OR source = ?2) ORDER BY ts_ms DESC LIMIT ?3";
    let mut st = c.prepare(sql)?;
    let rows = st.query_map(params![since_ms, source, limit as i64], |r| {
        let detail: String = r.get(5)?;
        let sev: String = r.get(4)?;
        Ok(Event {
            id: r.get(0)?,
            ts_ms: r.get(1)?,
            source: r.get(2)?,
            kind: r.get(3)?,
            severity: Severity::parse(&sev),
            detail: serde_json::from_str(&detail).unwrap_or(serde_json::Value::String(detail)),
        })
    })?;
    Ok(rows.filter_map(|r| r.ok()).collect())
}

/// Delete rows older than the retention windows.
pub fn prune(c: &Connection, metrics_before_ms: i64, events_before_ms: i64) -> Result<()> {
    c.execute("DELETE FROM metrics WHERE ts_ms < ?1", params![metrics_before_ms])?;
    c.execute("DELETE FROM telemetry WHERE ts_ms < ?1", params![metrics_before_ms])?;
    c.execute("DELETE FROM events WHERE ts_ms < ?1", params![events_before_ms])?;
    Ok(())
}

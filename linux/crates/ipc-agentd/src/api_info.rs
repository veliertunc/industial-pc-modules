//! /info, /metrics, /metrics/history, /events, /logs, /io/*, /system/reboot

use crate::error::{bad_request, ApiResult};
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::Json;
use ipc_common::{db, now_ms};
use ipc_proto::{
    DeviceInfo, DutyRequest, Event, IoStatus, IodRequest, LogEntry, MetricsSnapshot, SetDoRequest, Severity,
    UsbPowerRequest,
};
use serde::Deserialize;
use serde_json::{json, Value};

fn read_trim(p: &str) -> Option<String> {
    std::fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn os_pretty_name() -> String {
    read_trim("/etc/os-release")
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        })
        .unwrap_or_else(|| "Linux".into())
}

pub async fn info(State(st): State<AppState>) -> ApiResult<Json<DeviceInfo>> {
    let io: Option<IoStatus> =
        st.iod.call(&IodRequest::Status).await.ok().and_then(|v| serde_json::from_value(v).ok());
    let sw = tokio::fs::read(&st.cfg.installed_file)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .and_then(|v| v["version"].as_str().map(String::from));
    Ok(Json(DeviceInfo {
        hostname: read_trim("/proc/sys/kernel/hostname").unwrap_or_default(),
        serial: st.device.serial.clone(),
        variant: st.device.variant.clone(),
        display: st.device.display.clone(),
        os: os_pretty_name(),
        kernel: read_trim("/proc/sys/kernel/osrelease").unwrap_or_default(),
        agent_version: env!("CARGO_PKG_VERSION").into(),
        mcu_fw: io.as_ref().and_then(|s| s.fw.clone()),
        board_id: io.and_then(|s| s.board),
        software_version: sw,
        llm_backends: st.cfg.llm.backends.iter().map(|b| b.name.clone()).collect(),
    }))
}

pub async fn metrics(State(st): State<AppState>) -> ApiResult<Json<MetricsSnapshot>> {
    let raw = tokio::fs::read(&st.cfg.metrics_json).await?;
    Ok(Json(serde_json::from_slice(&raw)?))
}

#[derive(Deserialize)]
pub struct HistoryQuery {
    minutes: Option<i64>,
    step: Option<usize>,
}

pub async fn history(State(st): State<AppState>, Query(q): Query<HistoryQuery>) -> ApiResult<Json<Vec<MetricsSnapshot>>> {
    let minutes = q.minutes.unwrap_or(60).clamp(1, 72 * 60);
    // sysmond samples every ~5 s; keep responses below ~720 points
    let auto_step = ((minutes * 12) as usize).div_ceil(720);
    let step = q.step.unwrap_or(1).max(auto_step);
    let since = now_ms() - minutes * 60_000;
    let path = st.cfg.db_path.clone();
    let v = tokio::task::spawn_blocking(move || db::open_ro(&path).and_then(|c| db::query_metrics(&c, since, step))).await??;
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct EventsQuery {
    since_ms: Option<i64>,
    source: Option<String>,
    limit: Option<usize>,
}

pub async fn events(State(st): State<AppState>, Query(q): Query<EventsQuery>) -> ApiResult<Json<Vec<Event>>> {
    let since = q.since_ms.unwrap_or_else(|| now_ms() - 86_400_000);
    let limit = q.limit.unwrap_or(500).min(5000);
    let path = st.cfg.db_path.clone();
    let src = q.source.filter(|s| !s.is_empty());
    let v = tokio::task::spawn_blocking(move || db::open_ro(&path).and_then(|c| db::query_events(&c, since, src.as_deref(), limit)))
        .await??;
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct LogsQuery {
    unit: Option<String>,
    lines: Option<u32>,
    priority: Option<u8>,
    since_s: Option<i64>,
}

fn valid_unit(u: &str) -> bool {
    !u.is_empty() && u.len() < 128 && u.chars().all(|c| c.is_ascii_alphanumeric() || "@._-:".contains(c))
}

/// journald entries via `journalctl -o json` (stable, no libsystemd linkage needed).
pub async fn journal(Query(q): Query<LogsQuery>) -> ApiResult<Json<Vec<LogEntry>>> {
    let mut args: Vec<String> = vec!["-o".into(), "json".into(), "--no-pager".into(), "-n".into(),
                                     q.lines.unwrap_or(200).min(5000).to_string()];
    if let Some(u) = q.unit.filter(|u| !u.is_empty()) {
        if !valid_unit(&u) {
            return Err(bad_request("invalid unit name"));
        }
        args.extend(["-u".into(), u]);
    }
    if let Some(p) = q.priority {
        args.extend(["-p".into(), p.min(7).to_string()]);
    }
    if let Some(s) = q.since_s {
        args.extend(["--since".into(), format!("@{s}")]);
    }
    let out = tokio::process::Command::new("journalctl").args(&args).output().await?;
    let text = String::from_utf8_lossy(&out.stdout);
    let entries = text
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| {
            let message = match &v["MESSAGE"] {
                Value::String(s) => s.clone(),
                Value::Array(bytes) => {
                    String::from_utf8_lossy(&bytes.iter().filter_map(|b| b.as_u64().map(|x| x as u8)).collect::<Vec<_>>())
                        .to_string()
                }
                _ => String::new(),
            };
            LogEntry {
                ts_ms: v["__REALTIME_TIMESTAMP"].as_str().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0) / 1000,
                unit: v["_SYSTEMD_UNIT"]
                    .as_str()
                    .or_else(|| v["SYSLOG_IDENTIFIER"].as_str())
                    .unwrap_or("kernel")
                    .to_string(),
                priority: v["PRIORITY"].as_str().and_then(|p| p.parse().ok()).unwrap_or(6),
                message,
            }
        })
        .collect();
    Ok(Json(entries))
}

// ---------------------------------------------------------------------------------- IO

pub async fn io_status(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(st.iod.call(&IodRequest::Status).await?))
}

pub async fn set_do(State(st): State<AppState>, Json(r): Json<SetDoRequest>) -> ApiResult<Json<Value>> {
    if r.ch >= 4 {
        return Err(bad_request("ch must be 0..3"));
    }
    st.iod.call(&IodRequest::SetDo { ch: r.ch, value: r.value }).await?;
    st.audit("do_set", Severity::Info, json!({ "ch": r.ch, "value": r.value })).await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn usb_power(State(st): State<AppState>, Json(r): Json<UsbPowerRequest>) -> ApiResult<Json<Value>> {
    if r.port >= 4 {
        return Err(bad_request("port must be 0..3"));
    }
    st.iod.call(&IodRequest::UsbPower { port: r.port, on: r.on }).await?;
    st.audit("usb_power", Severity::Info, json!({ "port": r.port, "on": r.on })).await;
    Ok(Json(json!({ "ok": true })))
}

pub async fn fan(State(st): State<AppState>, Json(r): Json<DutyRequest>) -> ApiResult<Json<Value>> {
    if !(-1..=100).contains(&r.duty) {
        return Err(bad_request("duty must be -1 (auto) or 0..100"));
    }
    st.iod.call(&IodRequest::Fan { duty: r.duty }).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn backlight(State(st): State<AppState>, Json(r): Json<DutyRequest>) -> ApiResult<Json<Value>> {
    if !(0..=100).contains(&r.duty) {
        return Err(bad_request("duty must be 0..100"));
    }
    st.iod.call(&IodRequest::Backlight { duty: r.duty as u8 }).await?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn reboot(State(st): State<AppState>) -> ApiResult<Json<Value>> {
    st.audit("reboot_requested", Severity::Warning, json!({})).await;
    tokio::spawn(async {
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let _ = tokio::process::Command::new("systemctl").arg("reboot").status().await;
    });
    Ok(Json(json!({ "ok": true, "message": "rebooting in 2 s" })))
}

//! Wire types shared by `ipc-sysmond`, `ipc-iod`, `ipc-agentd` and the Tauri host app.
//! Everything is plain serde so the host app can depend on this crate on any OS.

use serde::{Deserialize, Serialize};

pub const API_PREFIX: &str = "/api/v1";
pub const MDNS_SERVICE: &str = "_ipc-agent._tcp.local.";

// ------------------------------------------------------------------------------------------
// System metrics (ipc-sysmond)
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    pub ts_ms: i64,
    pub uptime_s: u64,
    pub cpu_pct: f32,
    pub cpu_per_core: Vec<f32>,
    pub load: [f32; 3],
    pub mem_total_kb: u64,
    pub mem_avail_kb: u64,
    pub swap_total_kb: u64,
    pub swap_free_kb: u64,
    pub temps: Vec<TempSensor>,
    pub disks: Vec<DiskUsage>,
    pub net: Vec<NetIf>,
    pub gpu: Option<GpuStats>,
}

impl MetricsSnapshot {
    pub fn mem_used_pct(&self) -> f32 {
        if self.mem_total_kb == 0 {
            return 0.0;
        }
        100.0 * (1.0 - self.mem_avail_kb as f32 / self.mem_total_kb as f32)
    }
    pub fn max_temp_c(&self) -> Option<f32> {
        self.temps.iter().map(|t| t.celsius).reduce(f32::max)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TempSensor {
    pub chip: String,
    pub label: String,
    pub celsius: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiskUsage {
    pub mount: String,
    pub fs: String,
    pub total_b: u64,
    pub used_b: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NetIf {
    pub name: String,
    pub link_up: bool,
    pub speed_mbps: Option<u32>,
    pub rx_bps: u64,
    pub tx_bps: u64,
    pub rx_total_b: u64,
    pub tx_total_b: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GpuStats {
    pub card: String,
    pub busy_pct: Option<u32>,
    pub vram_used_b: Option<u64>,
    pub vram_total_b: Option<u64>,
    pub gtt_used_b: Option<u64>,
    pub gtt_total_b: Option<u64>,
}

// ------------------------------------------------------------------------------------------
// Supervisor MCU (ipc-iod)
// ------------------------------------------------------------------------------------------

/// Telemetry line from the MCU (`{"t":"tel",...}`), see docs/protocol.md.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct McuTelemetry {
    pub vin_mv: i32,
    pub iin_ma: i32,
    pub t_board_dc: i32,
    pub t_inlet_dc: i32,
    pub fan_rpm: u32,
    pub fan_duty: u32,
    pub bl_duty: u32,
    pub di: u8,
    #[serde(rename = "do")]
    pub dout: u8,
    pub usb_en: u8,
    pub usb_flt: u8,
    pub pstate: String,
    pub wdt_s: u32,
    pub uptime_s: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct IoStatus {
    pub connected: bool,
    pub fw: Option<String>,
    pub board: Option<String>,
    pub last_seen_ms: Option<i64>,
    pub telemetry: Option<McuTelemetry>,
}

/// Requests accepted on `/run/ipc/iod.sock` (one JSON per line).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum IodRequest {
    Status,
    SetDo { ch: u8, value: bool },
    UsbPower { port: u8, on: bool },
    Fan { duty: i32 },
    Backlight { duty: u8 },
    McuCfg { key: String, val: i32, save: bool },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IodResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub data: serde_json::Value,
}

impl IodResponse {
    pub fn ok(data: serde_json::Value) -> Self {
        Self { ok: true, error: None, data }
    }
    pub fn err(e: impl ToString) -> Self {
        Self { ok: false, error: Some(e.to_string()), data: serde_json::Value::Null }
    }
}

// ------------------------------------------------------------------------------------------
// Events & logs
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "warning" => Severity::Warning,
            "error" => Severity::Error,
            _ => Severity::Info,
        }
    }
}

/// A system or IO event persisted in the `events` table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event {
    #[serde(default)]
    pub id: i64,
    pub ts_ms: i64,
    /// "system" | "mcu" | "usb" | "eth" | "power" | "agent"
    pub source: String,
    pub kind: String,
    pub severity: Severity,
    pub detail: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub ts_ms: i64,
    pub unit: String,
    pub priority: u8,
    pub message: String,
}

// ------------------------------------------------------------------------------------------
// Agent API
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub hostname: String,
    pub serial: String,
    pub variant: String,
    pub display: String,
    pub os: String,
    pub kernel: String,
    pub agent_version: String,
    pub mcu_fw: Option<String>,
    pub board_id: Option<String>,
    pub software_version: Option<String>,
    pub llm_backends: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceInfo {
    pub name: String,
    pub description: String,
    pub active_state: String,
    pub sub_state: String,
    pub unit_file_state: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum JobState {
    Pending,
    Running,
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub kind: String,
    pub state: JobState,
    pub progress: u8,
    pub message: String,
    pub log: Vec<String>,
    pub started_ms: i64,
    pub finished_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetDoRequest {
    pub ch: u8,
    pub value: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsbPowerRequest {
    pub port: u8,
    pub on: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DutyRequest {
    pub duty: i32,
}

// ------------------------------------------------------------------------------------------
// Software update bundles
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateManifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub variants: Vec<String>,
    pub payload: Vec<PayloadItem>,
    #[serde(default)]
    pub restart: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PayloadItem {
    pub file: String,
    pub sha256: String,
    /// "deb" | "file" | "script"
    pub kind: String,
    #[serde(default)]
    pub dest: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
}

// ------------------------------------------------------------------------------------------
// LLM
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatRequest {
    /// Backend name from agentd config, e.g. "ollama" or "llamacpp".
    pub backend: String,
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    /// gpt-oss reasoning effort: "low" | "medium" | "high".
    #[serde(default)]
    pub reasoning_effort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmBackendInfo {
    pub name: String,
    pub kind: String,
    pub healthy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullRequest {
    pub model: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_mcu_telemetry() {
        let line = r#"{"t":"tel","vin_mv":24010,"iin_ma":2150,"t_board_dc":452,"t_inlet_dc":318,
            "fan_rpm":2400,"fan_duty":45,"bl_duty":80,"di":5,"do":1,"usb_en":15,"usb_flt":0,
            "pstate":"S0","wdt_s":60,"uptime_s":81234}"#;
        let t: McuTelemetry = serde_json::from_str(line).unwrap();
        assert_eq!(t.dout, 1);
        assert_eq!(t.pstate, "S0");
    }

    #[test]
    fn iod_request_tagging() {
        let r: IodRequest = serde_json::from_str(r#"{"op":"set_do","ch":1,"value":true}"#).unwrap();
        assert!(matches!(r, IodRequest::SetDo { ch: 1, value: true }));
    }
}

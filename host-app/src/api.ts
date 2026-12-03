// Typed wrappers around the Tauri commands (src-tauri/src/lib.rs). All device traffic goes
// Rust -> HTTPS -> ipc-agentd; the webview never sees device tokens.
import { Channel, invoke } from "@tauri-apps/api/core";

export interface DeviceView {
  id: string;
  name: string;
  address: string;
  port: number;
  has_ca: boolean;
  insecure: boolean;
}

export interface Discovered {
  name: string;
  host: string;
  addresses: string[];
  port: number;
}

export interface DeviceInfo {
  hostname: string;
  serial: string;
  variant: string;
  display: string;
  os: string;
  kernel: string;
  agent_version: string;
  mcu_fw: string | null;
  board_id: string | null;
  software_version: string | null;
  llm_backends: string[];
}

export interface TempSensor { chip: string; label: string; celsius: number }
export interface DiskUsage { mount: string; fs: string; total_b: number; used_b: number }
export interface NetIf {
  name: string; link_up: boolean; speed_mbps: number | null;
  rx_bps: number; tx_bps: number; rx_total_b: number; tx_total_b: number;
}
export interface GpuStats {
  card: string; busy_pct: number | null; vram_used_b: number | null; vram_total_b: number | null;
  gtt_used_b: number | null; gtt_total_b: number | null;
}
export interface Metrics {
  ts_ms: number; uptime_s: number; cpu_pct: number; cpu_per_core: number[]; load: [number, number, number];
  mem_total_kb: number; mem_avail_kb: number; swap_total_kb: number; swap_free_kb: number;
  temps: TempSensor[]; disks: DiskUsage[]; net: NetIf[]; gpu: GpuStats | null;
}

export interface McuTelemetry {
  vin_mv: number; iin_ma: number; t_board_dc: number; t_inlet_dc: number; fan_rpm: number; fan_duty: number;
  bl_duty: number; di: number; do: number; usb_en: number; usb_flt: number; pstate: string; wdt_s: number;
  uptime_s: number;
}
export interface IoStatus {
  connected: boolean; fw: string | null; board: string | null; last_seen_ms: number | null;
  telemetry: McuTelemetry | null;
}

export interface EventRow {
  id: number; ts_ms: number; source: string; kind: string; severity: "info" | "warning" | "error"; detail: unknown;
}
export interface LogEntry { ts_ms: number; unit: string; priority: number; message: string }
export interface ServiceInfo {
  name: string; description: string; active_state: string; sub_state: string; unit_file_state: string;
}
export interface Job {
  id: string; kind: string; state: "pending" | "running" | "succeeded" | "failed"; progress: number;
  message: string; log: string[]; started_ms: number; finished_ms: number | null;
}
export interface LlmBackendInfo { name: string; kind: string; healthy: boolean }
export interface ChatMessage { role: "system" | "user" | "assistant"; content: string }
export interface ChatRequest {
  backend: string; model: string; messages: ChatMessage[];
  temperature?: number; max_tokens?: number; reasoning_effort?: "low" | "medium" | "high";
}
export type ChatEvent =
  | { type: "token"; content: string }
  | { type: "reasoning"; content: string }
  | { type: "done"; finish_reason: string | null }
  | { type: "error"; message: string };

export interface SaveDevice {
  id?: string; name: string; address: string; port?: number; token: string; caPem?: string; insecure: boolean;
}

export const api = {
  listDevices: () => invoke<DeviceView[]>("list_devices"),
  saveDevice: (d: SaveDevice) =>
    invoke<DeviceView>("save_device", { ...d, id: d.id ?? null, caPem: d.caPem ?? null, port: d.port ?? null }),
  removeDevice: (id: string) => invoke<void>("remove_device", { id }),
  discover: (timeoutMs = 3000) => invoke<Discovered[]>("discover", { timeoutMs }),

  get: <T>(id: string, path: string) => invoke<T>("api_get", { id, path }),
  post: <T>(id: string, path: string, body?: unknown) => invoke<T>("api_post", { id, path, body: body ?? null }),

  upload: (id: string, kind: "mcu" | "bundle", filePath: string, onProgress: (sent: number, total: number) => void) => {
    const progress = new Channel<{ sent: number; total: number }>();
    progress.onmessage = (p) => onProgress(p.sent, p.total);
    return invoke<Job>("upload_file", { id, kind, filePath, progress });
  },

  chat: (id: string, req: ChatRequest, onEvent: (e: ChatEvent) => void) => {
    const ch = new Channel<ChatEvent>();
    ch.onmessage = onEvent;
    return invoke<void>("llm_chat", { id, req, onEvent: ch });
  },
};

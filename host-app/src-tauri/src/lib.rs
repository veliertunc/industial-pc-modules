//! IPC Fleet Manager — Tauri backend. All device traffic is HTTPS to ipc-agentd (TCP 8443).

mod devices;
mod discovery;

use devices::{base_url, Device, DeviceView, Registry};
use futures_util::StreamExt;
use ipc_proto::{ChatRequest, Job};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{Manager, State};

type CmdResult<T> = Result<T, String>;

fn e2s(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Turn a non-2xx agent response into a readable error ("401: unauthorized").
async fn check(resp: reqwest::Response) -> CmdResult<reqwest::Response> {
    if resp.status().is_success() {
        return Ok(resp);
    }
    let code = resp.status();
    let body = resp.text().await.unwrap_or_default();
    let msg = serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v["error"].as_str().map(String::from))
        .unwrap_or(body);
    Err(format!("{}: {}", code.as_u16(), msg))
}

fn ctx(reg: &Registry, id: &str) -> CmdResult<(Device, reqwest::Client)> {
    let d = reg.get(id).map_err(e2s)?;
    let c = reg.client(&d).map_err(|e| format!("{e:#}"))?;
    Ok((d, c))
}

// ------------------------------------------------------------------------- device registry

#[tauri::command]
fn list_devices(reg: State<'_, Registry>) -> Vec<DeviceView> {
    reg.list()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn save_device(
    reg: State<'_, Registry>,
    id: Option<String>,
    name: String,
    address: String,
    port: Option<u16>,
    token: String,
    ca_pem: Option<String>,
    insecure: bool,
) -> CmdResult<DeviceView> {
    if address.trim().is_empty() {
        return Err("address is required".into());
    }
    reg.upsert(Device {
        id: id.unwrap_or_default(),
        name: if name.trim().is_empty() { address.clone() } else { name },
        address: address.trim().to_string(),
        port: port.unwrap_or(8443),
        token: token.trim().to_string(),
        ca_pem: ca_pem.filter(|p| !p.trim().is_empty()),
        insecure,
    })
    .map_err(|e| format!("{e:#}"))
}

#[tauri::command]
fn remove_device(reg: State<'_, Registry>, id: String) -> CmdResult<()> {
    reg.remove(&id).map_err(e2s)
}

/// Read a PEM certificate chosen in the file dialog (CA for TLS verification).
#[tauri::command]
async fn read_pem(path: String) -> CmdResult<String> {
    let meta = tokio::fs::metadata(&path).await.map_err(e2s)?;
    if meta.len() > 64 * 1024 {
        return Err("file too large for a PEM certificate".into());
    }
    let s = tokio::fs::read_to_string(&path).await.map_err(e2s)?;
    if !s.contains("-----BEGIN CERTIFICATE-----") {
        return Err("not a PEM certificate".into());
    }
    Ok(s)
}

#[tauri::command]
async fn discover(timeout_ms: Option<u64>) -> CmdResult<Vec<discovery::Discovered>> {
    let t = Duration::from_millis(timeout_ms.unwrap_or(3000).min(15000));
    tauri::async_runtime::spawn_blocking(move || discovery::browse(t))
        .await
        .map_err(e2s)?
        .map_err(e2s)
}

// ------------------------------------------------------------------------- generic API access

/// GET `<agent>/api/v1<path>` and return the JSON body.
#[tauri::command]
async fn api_get(reg: State<'_, Registry>, id: String, path: String) -> CmdResult<Value> {
    let (d, c) = ctx(&reg, &id)?;
    let r = c.get(format!("{}{}", base_url(&d), path)).timeout(Duration::from_secs(30)).send().await.map_err(e2s)?;
    check(r).await?.json().await.map_err(e2s)
}

/// POST JSON to `<agent>/api/v1<path>`.
#[tauri::command]
async fn api_post(reg: State<'_, Registry>, id: String, path: String, body: Option<Value>) -> CmdResult<Value> {
    let (d, c) = ctx(&reg, &id)?;
    let r = c
        .post(format!("{}{}", base_url(&d), path))
        .json(&body.unwrap_or(Value::Null))
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .map_err(e2s)?;
    check(r).await?.json().await.map_err(e2s)
}

// ------------------------------------------------------------------------- uploads

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct UploadProgress {
    sent: u64,
    total: u64,
}

/// Upload a firmware image or software bundle from a local file; returns the created job.
/// `kind`: "mcu" -> /firmware/mcu, "bundle" -> /software/bundle
#[tauri::command]
async fn upload_file(
    reg: State<'_, Registry>,
    id: String,
    kind: String,
    file_path: String,
    progress: Channel<UploadProgress>,
) -> CmdResult<Job> {
    let endpoint = match kind.as_str() {
        "mcu" => "/firmware/mcu",
        "bundle" => "/software/bundle",
        _ => return Err("kind must be mcu or bundle".into()),
    };
    let (d, c) = ctx(&reg, &id)?;
    let data = tokio::fs::read(&file_path).await.map_err(|e| format!("{file_path}: {e}"))?;
    let sha = hex::encode(Sha256::digest(&data));
    let total = data.len() as u64;

    // Stream in 256 KiB chunks so the UI can show upload progress.
    let chunks: Vec<Vec<u8>> = data.chunks(256 * 1024).map(|c| c.to_vec()).collect();
    let mut sent = 0u64;
    let stream = futures_util::stream::iter(chunks.into_iter().map(move |chunk| {
        sent += chunk.len() as u64;
        let _ = progress.send(UploadProgress { sent, total });
        Ok::<_, std::io::Error>(chunk)
    }));
    let r = c
        .post(format!("{}{}", base_url(&d), endpoint))
        .header("x-sha256", &sha)
        .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
        .header(reqwest::header::CONTENT_LENGTH, total)
        .body(reqwest::Body::wrap_stream(stream))
        .timeout(Duration::from_secs(3600))
        .send()
        .await
        .map_err(e2s)?;
    check(r).await?.json().await.map_err(e2s)
}

// ------------------------------------------------------------------------- LLM chat streaming

#[derive(Serialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ChatEvent {
    Token { content: String },
    Reasoning { content: String },
    Done { finish_reason: Option<String> },
    Error { message: String },
}

/// Stream a chat completion from the device's local LLM via the agent. Tokens are pushed to the
/// frontend through a Tauri channel as they arrive (OpenAI SSE chunks).
#[tauri::command]
async fn llm_chat(reg: State<'_, Registry>, id: String, req: ChatRequest, on_event: Channel<ChatEvent>) -> CmdResult<()> {
    let (d, c) = ctx(&reg, &id)?;
    let resp = c
        .post(format!("{}/llm/chat", base_url(&d)))
        .json(&req)
        .timeout(Duration::from_secs(1800))
        .send()
        .await
        .map_err(e2s)?;
    let resp = check(resp).await?;
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut finish: Option<String> = None;
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                let _ = on_event.send(ChatEvent::Error { message: e.to_string() });
                return Err(e.to_string());
            }
        };
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                let _ = on_event.send(ChatEvent::Done { finish_reason: finish.take() });
                return Ok(());
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            if let Some(err) = v["error"]["message"].as_str() {
                let _ = on_event.send(ChatEvent::Error { message: err.to_string() });
                continue;
            }
            let delta = &v["choices"][0]["delta"];
            for key in ["reasoning_content", "reasoning"] {
                if let Some(r) = delta[key].as_str().filter(|s| !s.is_empty()) {
                    let _ = on_event.send(ChatEvent::Reasoning { content: r.to_string() });
                }
            }
            if let Some(t) = delta["content"].as_str().filter(|s| !s.is_empty()) {
                let _ = on_event.send(ChatEvent::Token { content: t.to_string() });
            }
            if let Some(f) = v["choices"][0]["finish_reason"].as_str() {
                finish = Some(f.to_string());
            }
        }
    }
    let _ = on_event.send(ChatEvent::Done { finish_reason: finish });
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            app.manage(Registry::load(dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_devices,
            save_device,
            remove_device,
            read_pem,
            discover,
            api_get,
            api_post,
            upload_file,
            llm_chat
        ])
        .run(tauri::generate_context!())
        .expect("error while running IPC Fleet Manager");
}

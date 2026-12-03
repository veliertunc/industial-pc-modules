//! LLM gateway: OpenAI-compatible chat streaming proxy to Ollama / llama.cpp, model list,
//! health checks and Ollama model pulls as jobs.

use crate::config::LlmBackend;
use crate::error::{bad_request, ApiError, ApiResult};
use crate::state::AppState;
use anyhow::{anyhow, bail};
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::Json;
use futures_util::StreamExt;
use ipc_proto::{ChatRequest, Job, LlmBackendInfo, PullRequest, Severity};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

fn backend<'a>(st: &'a AppState, name: &str) -> Result<&'a LlmBackend, ApiError> {
    st.cfg.llm.backends.iter().find(|b| b.name == name).ok_or_else(|| bad_request(format!("unknown backend {name}")))
}

pub async fn backends(State(st): State<AppState>) -> Json<Vec<LlmBackendInfo>> {
    let mut out = vec![];
    for b in &st.cfg.llm.backends {
        let healthy = st
            .http
            .get(format!("{}/models", b.base_url))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false);
        out.push(LlmBackendInfo { name: b.name.clone(), kind: b.kind.clone(), healthy });
    }
    Json(out)
}

#[derive(Deserialize)]
pub struct ModelsQuery {
    backend: String,
}

pub async fn models(State(st): State<AppState>, Query(q): Query<ModelsQuery>) -> ApiResult<Json<Value>> {
    let b = backend(&st, &q.backend)?;
    let v: Value = st
        .http
        .get(format!("{}/models", b.base_url))
        .timeout(Duration::from_secs(10))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(Json(v))
}

/// Streams `text/event-stream` chunks straight from the backend (OpenAI chat.completion.chunk).
/// gpt-oss reasoning arrives as `delta.reasoning_content` (llama.cpp) or `delta.reasoning`
/// (Ollama); the host app renders both.
pub async fn chat(State(st): State<AppState>, Json(req): Json<ChatRequest>) -> ApiResult<Response> {
    let b = backend(&st, &req.backend)?;
    if req.messages.is_empty() {
        return Err(bad_request("messages must not be empty"));
    }
    let mut body = json!({
        "model": req.model,
        "messages": req.messages,
        "stream": true,
    });
    if let Some(t) = req.temperature {
        body["temperature"] = json!(t);
    }
    if let Some(m) = req.max_tokens {
        body["max_tokens"] = json!(m);
    }
    if let Some(e) = &req.reasoning_effort {
        if !["low", "medium", "high"].contains(&e.as_str()) {
            return Err(bad_request("reasoning_effort must be low|medium|high"));
        }
        body["reasoning_effort"] = json!(e);
    }
    let upstream = st.http.post(format!("{}/chat/completions", b.base_url)).json(&body).send().await?;
    if !upstream.status().is_success() {
        let code = upstream.status().as_u16();
        let text = upstream.text().await.unwrap_or_default();
        return Err(ApiError(StatusCode::BAD_GATEWAY, format!("backend returned {code}: {text}")));
    }
    tracing::info!(backend = %b.name, model = %req.model, msgs = req.messages.len(), "chat stream");
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .body(Body::from_stream(upstream.bytes_stream()))?)
}

fn valid_model(m: &str) -> bool {
    !m.is_empty() && m.len() < 200 && m.chars().all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c))
}

pub async fn pull(State(st): State<AppState>, Json(req): Json<PullRequest>) -> ApiResult<Json<Job>> {
    if !valid_model(&req.model) {
        return Err(bad_request("invalid model name"));
    }
    st.audit("model_pull", Severity::Info, json!({ "model": req.model })).await;
    let (http, url, model) = (st.http.clone(), format!("{}/api/pull", st.cfg.llm.ollama_url), req.model.clone());
    let job = st.jobs.spawn("model_pull", move |h| async move {
        h.progress(1, format!("pulling {model}"));
        let resp = http.post(&url).json(&json!({ "model": model, "stream": true })).send().await?.error_for_status()?;
        let mut stream = resp.bytes_stream();
        let mut buf: Vec<u8> = Vec::new();
        let mut last_status = String::new();
        while let Some(chunk) = stream.next().await {
            buf.extend_from_slice(&chunk?);
            while let Some(pos) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=pos).collect();
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                if let Some(err) = v["error"].as_str() {
                    bail!("ollama: {err}");
                }
                let status = v["status"].as_str().unwrap_or("").to_string();
                match (v["completed"].as_u64(), v["total"].as_u64()) {
                    (Some(c), Some(t)) if t > 0 => {
                        let pct = (c * 98 / t) as u8 + 1;
                        h.progress(pct, format!("{status} {:.1}/{:.1} GB", c as f64 / 1e9, t as f64 / 1e9));
                    }
                    _ if status != last_status => h.log(status.clone()),
                    _ => {}
                }
                if status == "success" {
                    return Ok(format!("{model} ready"));
                }
                last_status = status;
            }
        }
        Err(anyhow!("pull stream ended without success"))
    });
    Ok(Json(job))
}

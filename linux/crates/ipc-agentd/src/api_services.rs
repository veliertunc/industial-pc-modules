//! systemd service control for the managed unit allow-list.

use crate::error::{bad_request, not_found, ApiResult};
use crate::state::AppState;
use anyhow::bail;
use axum::extract::{Path, State};
use axum::Json;
use ipc_proto::{ServiceInfo, Severity};
use serde_json::json;

const ACTIONS: &[&str] = &["start", "stop", "restart", "enable", "disable"];

pub async fn show(name: &str) -> anyhow::Result<ServiceInfo> {
    let out = tokio::process::Command::new("systemctl")
        .args(["show", name, "--no-pager", "--property=Id,Description,ActiveState,SubState,UnitFileState,LoadState"])
        .output()
        .await?;
    if !out.status.success() {
        bail!("systemctl show {name} failed");
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let get = |k: &str| {
        text.lines().find_map(|l| l.strip_prefix(&format!("{k}="))).unwrap_or("").to_string()
    };
    let loaded = get("LoadState");
    Ok(ServiceInfo {
        name: name.to_string(),
        description: get("Description"),
        active_state: if loaded == "not-found" { "not-installed".into() } else { get("ActiveState") },
        sub_state: get("SubState"),
        unit_file_state: get("UnitFileState"),
    })
}

pub async fn list(State(st): State<AppState>) -> ApiResult<Json<Vec<ServiceInfo>>> {
    let mut out = Vec::with_capacity(st.cfg.managed_services.len());
    for s in &st.cfg.managed_services {
        out.push(show(s).await?);
    }
    Ok(Json(out))
}

pub async fn action(
    State(st): State<AppState>,
    Path((name, action)): Path<(String, String)>,
) -> ApiResult<Json<ServiceInfo>> {
    if !st.cfg.managed_services.iter().any(|s| s == &name) {
        return Err(not_found(format!("{name} is not a managed service")));
    }
    if !ACTIONS.contains(&action.as_str()) {
        return Err(bad_request(format!("action must be one of {ACTIONS:?}")));
    }
    if name == "ipc-agentd.service" && matches!(action.as_str(), "stop" | "disable") {
        return Err(bad_request("refusing to stop/disable the agent you are talking to"));
    }
    st.audit("service_action", Severity::Info, json!({ "service": name, "action": action })).await;

    if name == "ipc-agentd.service" && action == "restart" {
        // Reply first, then restart ourselves.
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            let _ = tokio::process::Command::new("systemctl").args(["restart", "ipc-agentd.service"]).status().await;
        });
        return Ok(Json(show(&name).await?));
    }
    let o = tokio::process::Command::new("systemctl").args([action.as_str(), name.as_str()]).output().await?;
    if !o.status.success() {
        return Err(bad_request(String::from_utf8_lossy(&o.stderr).trim().to_string()));
    }
    Ok(Json(show(&name).await?))
}

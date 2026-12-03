//! ipc-agentd — HTTPS management API used by the Tauri host app (see docs/protocol.md).

mod api_info;
mod api_llm;
mod api_services;
mod api_updates;
mod config;
mod error;
mod jobs;
mod state;

use anyhow::{Context, Result};
use axum::extract::{Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use clap::Parser;
use ipc_common::notify;
use state::AppState;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;
use tracing::{info, warn};

#[derive(Parser)]
struct Args {
    #[arg(long, default_value = "/etc/ipc/agentd.toml")]
    config: PathBuf,
}

async fn require_token(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let ok = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|t| st.token_ok(t.trim()))
        .unwrap_or(false);
    if ok {
        next.run(req).await
    } else {
        warn!(path = %req.uri().path(), "unauthorized request");
        (StatusCode::UNAUTHORIZED, Json(serde_json::json!({ "error": "unauthorized" }))).into_response()
    }
}

fn router(state: AppState) -> Router {
    use api_info as i;
    use api_llm as l;
    use api_services as s;
    use api_updates as u;
    let api = Router::new()
        .route("/info", get(i::info))
        .route("/metrics", get(i::metrics))
        .route("/metrics/history", get(i::history))
        .route("/events", get(i::events))
        .route("/logs", get(i::journal))
        .route("/io", get(i::io_status))
        .route("/io/do", post(i::set_do))
        .route("/io/usb", post(i::usb_power))
        .route("/io/fan", post(i::fan))
        .route("/io/backlight", post(i::backlight))
        .route("/system/reboot", post(i::reboot))
        .route("/services", get(s::list))
        .route("/services/:name/:action", post(s::action))
        .route("/firmware/mcu", post(u::mcu_firmware))
        .route("/software/bundle", post(u::bundle))
        .route("/software/apt-upgrade", post(u::apt_upgrade))
        .route("/jobs", get(u::jobs))
        .route("/jobs/:id", get(u::job))
        .route("/llm/backends", get(l::backends))
        .route("/llm/models", get(l::models))
        .route("/llm/chat", post(l::chat))
        .route("/llm/pull", post(l::pull))
        .route_layer(middleware::from_fn_with_state(state.clone(), require_token));
    Router::new()
        .nest(ipc_proto::API_PREFIX, api)
        .route("/healthz", get(|| async { "ok" }))
        .with_state(state)
}

#[tokio::main]
async fn main() -> Result<()> {
    ipc_common::init_logging("ipc-agentd");
    let _ = rustls::crypto::ring::default_provider().install_default();
    let args = Args::parse();
    let cfg: config::Config = ipc_common::load_config(&args.config)?;
    let device: config::DeviceFile = ipc_common::load_config(&cfg.device_file)?;
    let addr: SocketAddr = cfg.listen.parse().context("listen address")?;
    let tls = cfg.tls;
    let (cert, key) = (cfg.tls_cert.clone(), cfg.tls_key.clone());
    let state = AppState::new(cfg, device)?;
    let app = router(state);

    let handle = axum_server::Handle::new();
    let h2 = handle.clone();
    tokio::spawn(async move {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
        tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
        info!("shutting down");
        h2.graceful_shutdown(Some(Duration::from_secs(5)));
    });
    tokio::spawn(async {
        let mut t = tokio::time::interval(Duration::from_secs(10));
        loop {
            t.tick().await;
            notify::watchdog();
        }
    });
    notify::ready();

    if tls {
        let rc = axum_server::tls_rustls::RustlsConfig::from_pem_file(&cert, &key)
            .await
            .with_context(|| format!("loading TLS cert {} / key {}", cert.display(), key.display()))?;
        info!(%addr, "ipc-agentd listening (HTTPS)");
        axum_server::bind_rustls(addr, rc).handle(handle).serve(app.into_make_service()).await?;
    } else {
        warn!(%addr, "ipc-agentd listening WITHOUT TLS (development mode)");
        axum_server::bind(addr).handle(handle).serve(app.into_make_service()).await?;
    }
    Ok(())
}

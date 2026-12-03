use crate::config::{Config, DeviceFile};
use crate::jobs::Jobs;
use anyhow::{anyhow, bail, Result};
use ipc_common::{db, now_ms};
use ipc_proto::{Event, IodRequest, IodResponse, Severity};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

#[derive(Clone)]
pub struct AppState {
    pub cfg: Arc<Config>,
    pub device: Arc<DeviceFile>,
    pub jobs: Jobs,
    pub http: reqwest::Client,
    pub iod: IodClient,
}

impl AppState {
    pub fn new(cfg: Config, device: DeviceFile) -> Result<Self> {
        let http = reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).build()?;
        Ok(Self {
            iod: IodClient { path: cfg.iod_socket.clone() },
            cfg: Arc::new(cfg),
            device: Arc::new(device),
            jobs: Jobs::default(),
            http,
        })
    }

    /// Constant-time comparison of SHA-256(token) against the hashes file (re-read each call so
    /// tokens can be rotated without restarting the agent).
    pub fn token_ok(&self, token: &str) -> bool {
        let digest = hex::encode(Sha256::digest(token.as_bytes()));
        let Ok(file) = std::fs::read_to_string(&self.cfg.token_hashes_file) else { return false };
        file.lines()
            .map(str::trim)
            .filter(|l| l.len() == 64 && !l.starts_with('#'))
            .fold(false, |acc, h| acc | ct_eq(h.as_bytes(), digest.as_bytes()))
    }

    /// Write an audit event (source "agent") without blocking the runtime.
    pub async fn audit(&self, kind: &str, severity: Severity, detail: serde_json::Value) {
        tracing::info!(kind, %detail, "audit");
        let path = self.cfg.db_path.clone();
        let e = Event { id: 0, ts_ms: now_ms(), source: "agent".into(), kind: kind.into(), severity, detail };
        let _ = tokio::task::spawn_blocking(move || db::open_rw(&path).and_then(|c| db::insert_event(&c, &e))).await;
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(Clone)]
pub struct IodClient {
    path: PathBuf,
}

impl IodClient {
    pub async fn call(&self, req: &IodRequest) -> Result<serde_json::Value> {
        let stream = UnixStream::connect(&self.path).await.map_err(|e| anyhow!("ipc-iod unavailable: {e}"))?;
        let (r, mut w) = stream.into_split();
        let mut line = serde_json::to_vec(req)?;
        line.push(b'\n');
        w.write_all(&line).await?;
        let mut lines = BufReader::new(r).lines();
        let resp = tokio::time::timeout(Duration::from_secs(5), lines.next_line())
            .await
            .map_err(|_| anyhow!("ipc-iod timeout"))??
            .ok_or_else(|| anyhow!("ipc-iod closed connection"))?;
        let rsp: IodResponse = serde_json::from_str(&resp)?;
        if rsp.ok {
            Ok(rsp.data)
        } else {
            bail!(rsp.error.unwrap_or_else(|| "iod error".into()))
        }
    }
}

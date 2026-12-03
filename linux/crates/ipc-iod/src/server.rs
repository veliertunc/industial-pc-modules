//! JSON-lines API on a Unix socket for ipc-agentd (and local tooling: `socat - UNIX:/run/ipc/iod.sock`).

use crate::mcu::Mcu;
use anyhow::Result;
use ipc_proto::{IodRequest, IodResponse};
use serde_json::json;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tracing::{debug, warn};

pub async fn run(path: PathBuf, mcu: Arc<Mcu>) -> Result<()> {
    let _ = std::fs::remove_file(&path);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let listener = UnixListener::bind(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o660))?;
    loop {
        let (stream, _) = listener.accept().await?;
        let mcu = mcu.clone();
        tokio::spawn(async move {
            if let Err(e) = serve(stream, mcu).await {
                debug!("iod client: {e:#}");
            }
        });
    }
}

async fn serve(stream: UnixStream, mcu: Arc<Mcu>) -> Result<()> {
    let (r, mut w) = stream.into_split();
    let mut lines = BufReader::new(r).lines();
    while let Some(line) = lines.next_line().await? {
        let rsp = match serde_json::from_str::<IodRequest>(&line) {
            Ok(req) => handle(req, &mcu).await,
            Err(e) => IodResponse::err(format!("bad request: {e}")),
        };
        let mut out = serde_json::to_vec(&rsp)?;
        out.push(b'\n');
        w.write_all(&out).await?;
    }
    Ok(())
}

async fn handle(req: IodRequest, mcu: &Mcu) -> IodResponse {
    let cmd = match &req {
        IodRequest::Status => return IodResponse::ok(serde_json::to_value(mcu.status().await).unwrap_or_default()),
        IodRequest::SetDo { ch, value } => json!({ "cmd": "set_do", "ch": ch, "val": *value as i32 }),
        IodRequest::UsbPower { port, on } => json!({ "cmd": "usb_power", "port": port, "val": *on as i32 }),
        IodRequest::Fan { duty } => json!({ "cmd": "fan", "duty": duty }),
        IodRequest::Backlight { duty } => json!({ "cmd": "backlight", "duty": duty }),
        IodRequest::McuCfg { key, val, .. } => json!({ "cmd": "cfg_set", "key": key, "val": val }),
    };
    let mut res = mcu.request(cmd).await;
    if let (Ok(_), IodRequest::McuCfg { save: true, .. }) = (&res, &req) {
        res = mcu.request(json!({ "cmd": "cfg_save" })).await;
    }
    match res {
        Ok(_) => IodResponse::ok(serde_json::Value::Null),
        Err(e) => {
            warn!(?req, "iod request failed: {e:#}");
            IodResponse::err(e)
        }
    }
}

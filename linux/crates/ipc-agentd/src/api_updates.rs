//! MCU firmware DFU (MCUboot/SMP), signed software bundles, apt upgrades, job queries.

use crate::error::{bad_request, not_found, ApiResult};
use crate::jobs::JobHandle;
use crate::state::AppState;
use anyhow::{anyhow, bail, Context, Result};
use axum::body::Body;
use axum::extract::{Path as UrlPath, State};
use axum::http::HeaderMap;
use axum::Json;
use base64::Engine;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use futures_util::StreamExt;
use ipc_proto::{IoStatus, IodRequest, Job, Severity, UpdateManifest};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

// ----------------------------------------------------------------------------- uploads

async fn save_upload(body: Body, dir: &Path, prefix: &str, max_bytes: u64) -> Result<(PathBuf, String, u64)> {
    tokio::fs::create_dir_all(dir).await?;
    let path = dir.join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    let mut f = tokio::fs::File::create(&path).await?;
    let mut hasher = Sha256::new();
    let mut n = 0u64;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        n += chunk.len() as u64;
        if n > max_bytes {
            drop(f);
            let _ = tokio::fs::remove_file(&path).await;
            bail!("upload exceeds {max_bytes} bytes");
        }
        hasher.update(&chunk);
        f.write_all(&chunk).await?;
    }
    f.flush().await?;
    f.sync_all().await?;
    Ok((path, hex::encode(hasher.finalize()), n))
}

fn check_sha_header(headers: &HeaderMap, actual: &str) -> Result<()> {
    if let Some(exp) = headers.get("x-sha256").and_then(|v| v.to_str().ok()) {
        if !exp.eq_ignore_ascii_case(actual) {
            bail!("SHA-256 mismatch: expected {exp}, got {actual}");
        }
    }
    Ok(())
}

// ----------------------------------------------------------------------------- MCUboot

const IMAGE_MAGIC: u32 = 0x96f3_b83d;
const TLV_INFO_MAGIC: u16 = 0x6907;
const TLV_SHA256: u16 = 0x10;

#[derive(Debug)]
pub struct McubootImage {
    pub version: String,
    pub hash: String,
}

/// Parse an MCUboot image: header version and the SHA-256 TLV (used by `image test <hash>`).
pub fn parse_mcuboot(data: &[u8]) -> Result<McubootImage> {
    let u16le = |o: usize| -> Result<u16> {
        Ok(u16::from_le_bytes(data.get(o..o + 2).ok_or_else(|| anyhow!("truncated image"))?.try_into()?))
    };
    let u32le = |o: usize| -> Result<u32> {
        Ok(u32::from_le_bytes(data.get(o..o + 4).ok_or_else(|| anyhow!("truncated image"))?.try_into()?))
    };
    if data.len() < 32 || u32le(0)? != IMAGE_MAGIC {
        bail!("not an MCUboot image (bad magic) - upload zephyr.signed.bin");
    }
    let hdr_size = u16le(8)? as usize;
    let protect_tlv_size = u16le(10)? as usize;
    let img_size = u32le(12)? as usize;
    let version = format!("{}.{}.{}", data[20], data[21], u16le(22)?);
    let build = u32le(24)?;

    let mut off = hdr_size + img_size + protect_tlv_size;
    if u16le(off)? != TLV_INFO_MAGIC {
        bail!("TLV info not found - is the image signed?");
    }
    let end = off + u16le(off + 2)? as usize;
    off += 4;
    while off + 4 <= end {
        let (t, l) = (u16le(off)?, u16le(off + 2)? as usize);
        if t == TLV_SHA256 && l == 32 {
            let hash = hex::encode(data.get(off + 4..off + 36).ok_or_else(|| anyhow!("truncated TLV"))?);
            let version = if build > 0 { format!("{version}+{build}") } else { version };
            return Ok(McubootImage { version, hash });
        }
        off += 4 + l;
    }
    bail!("SHA-256 TLV missing")
}

pub async fn mcu_firmware(State(st): State<AppState>, headers: HeaderMap, body: Body) -> ApiResult<Json<Job>> {
    if st.jobs.running("mcu_firmware") {
        return Err(bad_request("an MCU firmware update is already running"));
    }
    let (path, sha, n) = save_upload(body, &st.cfg.upload_dir, "mcu", 1024 * 1024).await?;
    check_sha_header(&headers, &sha).map_err(|e| bad_request(e.to_string()))?;
    let img = match parse_mcuboot(&tokio::fs::read(&path).await?) {
        Ok(i) => i,
        Err(e) => {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(bad_request(e.to_string()));
        }
    };
    st.audit("mcu_firmware_upload", Severity::Info, json!({ "bytes": n, "sha256": sha, "version": img.version })).await;

    let st2 = st.clone();
    let job = st.jobs.spawn("mcu_firmware", move |h| async move {
        let r = flash_mcu(&st2, &h, &path, &img).await;
        let _ = tokio::fs::remove_file(&path).await;
        let sev = if r.is_ok() { Severity::Info } else { Severity::Error };
        st2.audit("mcu_firmware_result", sev, json!({ "version": img.version, "ok": r.is_ok() })).await;
        r
    });
    Ok(Json(job))
}

async fn flash_mcu(st: &AppState, h: &JobHandle, path: &Path, img: &McubootImage) -> Result<String> {
    let fw = &st.cfg.firmware;
    let args = |extra: &[&str]| -> Vec<String> {
        fw.conn_args.iter().cloned().chain(extra.iter().map(|s| s.to_string())).collect()
    };
    h.progress(5, format!("image {} (hash {}…)", img.version, &img.hash[..12]));
    h.progress(10, "uploading to secondary slot");
    let file = path.to_string_lossy().to_string();
    h.run(&fw.tool, &args(&["image", "upload", &file]), &[]).await.context("upload")?;
    h.progress(70, "marking image for test boot");
    h.run(&fw.tool, &args(&["image", "test", &img.hash]), &[]).await.context("image test")?;
    h.progress(75, "resetting supervisor");
    // The MCU resets immediately; the SMP tool may report a read error, which is expected.
    let _ = h.run(&fw.tool, &args(&["reset"]), &[]).await;

    h.progress(80, "waiting for supervisor to boot new image");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(fw.reboot_wait_s);
    tokio::time::sleep(Duration::from_secs(5)).await;
    while tokio::time::Instant::now() < deadline {
        if let Ok(v) = st.iod.call(&IodRequest::Status).await {
            if let Ok(s) = serde_json::from_value::<IoStatus>(v) {
                if s.connected {
                    if let Some(running) = s.fw {
                        let want = img.version.split('+').next().unwrap_or("");
                        if running == want {
                            return Ok(format!("supervisor running {running}"));
                        }
                        h.log(format!("supervisor reports {running}, expected {want}; waiting"));
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    bail!("supervisor did not come back with the new image (MCUboot may have reverted)")
}

// ----------------------------------------------------------------------------- bundles

pub async fn bundle(State(st): State<AppState>, headers: HeaderMap, body: Body) -> ApiResult<Json<Job>> {
    if st.jobs.running("software_bundle") || st.jobs.running("apt_upgrade") {
        return Err(bad_request("a software update is already running"));
    }
    let max = st.cfg.max_upload_mb * 1024 * 1024;
    let (path, sha, n) = save_upload(body, &st.cfg.upload_dir, "bundle", max).await?;
    check_sha_header(&headers, &sha).map_err(|e| bad_request(e.to_string()))?;
    st.audit("bundle_upload", Severity::Info, json!({ "bytes": n, "sha256": sha })).await;
    let st2 = st.clone();
    let job = st.jobs.spawn("software_bundle", move |h| async move {
        let work = path.with_extension("d");
        let r = install_bundle(&st2, &h, &path, &work).await;
        let _ = tokio::fs::remove_file(&path).await;
        let _ = tokio::fs::remove_dir_all(&work).await;
        st2.audit("bundle_result", if r.is_ok() { Severity::Info } else { Severity::Error },
                  json!({ "ok": r.is_ok(), "message": r.as_ref().map(|s| s.clone()).unwrap_or_else(|e| format!("{e:#}")) }))
            .await;
        r
    });
    Ok(Json(job))
}

fn safe_name(f: &str) -> bool {
    !f.is_empty() && !f.contains('/') && !f.contains("..") && !f.starts_with('.')
}

async fn install_bundle(st: &AppState, h: &JobHandle, archive: &Path, work: &Path) -> Result<String> {
    h.progress(5, "extracting bundle");
    let (a, w) = (archive.to_path_buf(), work.to_path_buf());
    tokio::task::spawn_blocking(move || -> Result<()> {
        std::fs::create_dir_all(&w)?;
        let gz = flate2::read::GzDecoder::new(std::fs::File::open(&a)?);
        tar::Archive::new(gz).unpack(&w)?; // tar::unpack refuses entries escaping `w`
        Ok(())
    })
    .await??;

    h.progress(15, "verifying signature");
    let manifest_bytes = tokio::fs::read(work.join("manifest.json")).await.context("manifest.json missing")?;
    let sig_b64 = tokio::fs::read_to_string(work.join("manifest.sig")).await.context("manifest.sig missing")?;
    let sig_bytes: [u8; 64] = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())?
        .try_into()
        .map_err(|_| anyhow!("signature must be 64 bytes"))?;
    let pk_b64 = tokio::fs::read_to_string(&st.cfg.update_pubkey).await.context("update public key missing")?;
    let pk: [u8; 32] = base64::engine::general_purpose::STANDARD
        .decode(pk_b64.trim())?
        .try_into()
        .map_err(|_| anyhow!("public key must be 32 bytes"))?;
    VerifyingKey::from_bytes(&pk)?
        .verify(&manifest_bytes, &Signature::from_bytes(&sig_bytes))
        .map_err(|_| anyhow!("bundle signature INVALID - rejected"))?;
    let m: UpdateManifest = serde_json::from_slice(&manifest_bytes)?;
    h.log(format!("bundle {} {} (signature OK)", m.name, m.version));

    if !m.variants.is_empty() && !m.variants.iter().any(|v| v == &st.device.variant) {
        bail!("bundle targets {:?}, this device is {}", m.variants, st.device.variant);
    }

    h.progress(25, "verifying payload hashes");
    for p in &m.payload {
        if !safe_name(&p.file) {
            bail!("illegal payload file name {}", p.file);
        }
        let data = tokio::fs::read(work.join(&p.file)).await.with_context(|| format!("missing {}", p.file))?;
        let got = hex::encode(Sha256::digest(&data));
        if !got.eq_ignore_ascii_case(&p.sha256) {
            bail!("hash mismatch for {}", p.file);
        }
    }

    let total = m.payload.len().max(1);
    for (i, p) in m.payload.iter().enumerate() {
        let pct = 30 + (60 * i / total) as u8;
        let file = work.join(&p.file);
        match p.kind.as_str() {
            "deb" => {
                h.progress(pct, format!("installing {}", p.file));
                h.run("apt-get", &["install".into(), "-y".into(), "--allow-downgrades".into(),
                                   "-o".into(), "Dpkg::Options::=--force-confold".into(),
                                   file.to_string_lossy().into()],
                      &[("DEBIAN_FRONTEND", "noninteractive")]).await?;
            }
            "file" => {
                let dest = p.dest.as_deref().ok_or_else(|| anyhow!("file payload {} needs dest", p.file))?;
                if !dest.starts_with('/') || dest.contains("..") {
                    bail!("illegal dest {dest}");
                }
                h.progress(pct, format!("installing {dest}"));
                if let Some(parent) = Path::new(dest).parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                tokio::fs::copy(&file, dest).await?;
                if let Some(mode) = &p.mode {
                    use std::os::unix::fs::PermissionsExt;
                    let m = u32::from_str_radix(mode.trim_start_matches("0o"), 8)?;
                    tokio::fs::set_permissions(dest, std::fs::Permissions::from_mode(m)).await?;
                }
            }
            "script" => {
                h.progress(pct, format!("running {}", p.file));
                let wd = work.to_string_lossy().to_string();
                h.run("bash", &[file.to_string_lossy().into()], &[("IPC_BUNDLE_DIR", wd.as_str())]).await?;
            }
            other => bail!("unknown payload kind {other}"),
        }
    }

    h.progress(92, "recording installed version");
    let rec = json!({ "name": m.name, "version": m.version, "installed_ms": ipc_common::now_ms() });
    tokio::fs::write(&st.cfg.installed_file, serde_json::to_vec_pretty(&rec)?).await?;

    let mut restart_self = false;
    for svc in &m.restart {
        if svc == "ipc-agentd.service" {
            restart_self = true;
            continue;
        }
        h.progress(95, format!("restarting {svc}"));
        h.run("systemctl", &["restart".into(), svc.clone()], &[]).await?;
    }
    if restart_self {
        tokio::spawn(async {
            tokio::time::sleep(Duration::from_secs(3)).await;
            let _ = tokio::process::Command::new("systemctl").args(["restart", "ipc-agentd.service"]).status().await;
        });
        return Ok(format!("installed {} {}; agent restarting", m.name, m.version));
    }
    Ok(format!("installed {} {}", m.name, m.version))
}

pub async fn apt_upgrade(State(st): State<AppState>) -> ApiResult<Json<Job>> {
    if st.jobs.running("apt_upgrade") || st.jobs.running("software_bundle") {
        return Err(bad_request("a software update is already running"));
    }
    st.audit("apt_upgrade", Severity::Info, json!({})).await;
    let job = st.jobs.spawn("apt_upgrade", |h| async move {
        let env = [("DEBIAN_FRONTEND", "noninteractive")];
        h.progress(5, "apt-get update");
        h.run("apt-get", &["update".into()], &env).await?;
        h.progress(30, "apt-get upgrade");
        h.run("apt-get", &["-y".into(), "-o".into(), "Dpkg::Options::=--force-confold".into(), "upgrade".into()], &env).await?;
        let reboot = Path::new("/var/run/reboot-required").exists();
        Ok(if reboot { "upgrade complete - reboot required".into() } else { "upgrade complete".into() })
    });
    Ok(Json(job))
}

pub async fn jobs(State(st): State<AppState>) -> Json<Vec<Job>> {
    Json(st.jobs.list())
}

pub async fn job(State(st): State<AppState>, UrlPath(id): UrlPath<String>) -> ApiResult<Json<Job>> {
    st.jobs.get(&id).map(Json).ok_or_else(|| not_found("no such job"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_mcuboot() {
        assert!(parse_mcuboot(&[0u8; 64]).is_err());
    }

    #[test]
    fn parses_minimal_image() {
        let mut img = vec![0u8; 32];
        img[0..4].copy_from_slice(&IMAGE_MAGIC.to_le_bytes());
        img[8..10].copy_from_slice(&32u16.to_le_bytes()); // hdr_size
        img[12..16].copy_from_slice(&4u32.to_le_bytes()); // img_size
        img[20] = 1;
        img[21] = 2;
        img[22..24].copy_from_slice(&3u16.to_le_bytes());
        img.extend_from_slice(&[0xAA; 4]); // body
        img.extend_from_slice(&TLV_INFO_MAGIC.to_le_bytes());
        img.extend_from_slice(&(4u16 + 36).to_le_bytes());
        img.extend_from_slice(&TLV_SHA256.to_le_bytes());
        img.extend_from_slice(&32u16.to_le_bytes());
        img.extend_from_slice(&[0x11; 32]);
        let p = parse_mcuboot(&img).unwrap();
        assert_eq!(p.version, "1.2.3");
        assert_eq!(p.hash, "11".repeat(32));
    }
}

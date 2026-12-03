//! Persistent device registry (devices.json in the app config dir) and per-device HTTP clients.

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Hostname or IP of the device's mgmt0 interface.
    pub address: String,
    pub port: u16,
    pub token: String,
    /// PEM of the fleet CA that signed the device certificate.
    #[serde(default)]
    pub ca_pem: Option<String>,
    /// Lab only: skip certificate verification.
    #[serde(default)]
    pub insecure: bool,
}

/// What the UI sees (never the token).
#[derive(Debug, Clone, Serialize)]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub has_ca: bool,
    pub insecure: bool,
}

impl From<&Device> for DeviceView {
    fn from(d: &Device) -> Self {
        Self {
            id: d.id.clone(),
            name: d.name.clone(),
            address: d.address.clone(),
            port: d.port,
            has_ca: d.ca_pem.is_some(),
            insecure: d.insecure,
        }
    }
}

pub struct Registry {
    path: PathBuf,
    devices: Mutex<Vec<Device>>,
    clients: Mutex<HashMap<String, reqwest::Client>>,
}

impl Registry {
    pub fn load(dir: PathBuf) -> Self {
        let path = dir.join("devices.json");
        let devices = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self { path, devices: Mutex::new(devices), clients: Mutex::new(HashMap::new()) }
    }

    fn save(&self, devs: &[Device]) -> Result<()> {
        if let Some(p) = self.path.parent() {
            std::fs::create_dir_all(p)?;
        }
        std::fs::write(&self.path, serde_json::to_vec_pretty(devs)?)?;
        Ok(())
    }

    pub fn list(&self) -> Vec<DeviceView> {
        self.devices.lock().unwrap().iter().map(DeviceView::from).collect()
    }

    pub fn get(&self, id: &str) -> Result<Device> {
        self.devices.lock().unwrap().iter().find(|d| d.id == id).cloned().ok_or_else(|| anyhow!("unknown device {id}"))
    }

    pub fn upsert(&self, mut d: Device) -> Result<DeviceView> {
        if d.id.is_empty() {
            d.id = uuid::Uuid::new_v4().to_string();
        }
        if let Some(pem) = &d.ca_pem {
            reqwest::Certificate::from_pem(pem.as_bytes()).context("CA certificate is not valid PEM")?;
        }
        let mut devs = self.devices.lock().unwrap();
        if let Some(existing) = devs.iter_mut().find(|x| x.id == d.id) {
            if d.token.is_empty() {
                d.token = existing.token.clone(); // keep token when editing other fields
            }
            *existing = d.clone();
        } else {
            devs.push(d.clone());
        }
        self.save(&devs)?;
        self.clients.lock().unwrap().remove(&d.id);
        Ok(DeviceView::from(&d))
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut devs = self.devices.lock().unwrap();
        devs.retain(|d| d.id != id);
        self.save(&devs)?;
        self.clients.lock().unwrap().remove(id);
        Ok(())
    }

    /// HTTP client for a device: trusts only the fleet CA (or nothing, in insecure mode).
    pub fn client(&self, d: &Device) -> Result<reqwest::Client> {
        if let Some(c) = self.clients.lock().unwrap().get(&d.id) {
            return Ok(c.clone());
        }
        let mut b = reqwest::Client::builder()
            .use_rustls_tls()
            .connect_timeout(Duration::from_secs(5))
            .default_headers({
                let mut h = reqwest::header::HeaderMap::new();
                let v = format!("Bearer {}", d.token);
                h.insert(reqwest::header::AUTHORIZATION, v.parse().context("token contains invalid characters")?);
                h
            });
        if d.insecure {
            b = b.danger_accept_invalid_certs(true);
        } else if let Some(pem) = &d.ca_pem {
            b = b.tls_built_in_root_certs(false).add_root_certificate(reqwest::Certificate::from_pem(pem.as_bytes())?);
        }
        let c = b.build()?;
        self.clients.lock().unwrap().insert(d.id.clone(), c.clone());
        Ok(c)
    }
}

pub fn base_url(d: &Device) -> String {
    let host = if d.address.contains(':') && !d.address.starts_with('[') {
        format!("[{}]", d.address) // IPv6 literal
    } else {
        d.address.clone()
    };
    format!("https://{host}:{}{}", d.port, ipc_proto::API_PREFIX)
}

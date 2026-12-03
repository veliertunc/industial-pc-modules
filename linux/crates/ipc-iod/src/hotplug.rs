//! USB attach/detach and Ethernet carrier monitoring by polling sysfs (no udev dependency).

use crate::store::Store;
use crate::Config;
use ipc_proto::Severity;
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::Duration;

fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

#[derive(Clone, PartialEq)]
struct UsbDev {
    id: String,
    product: String,
    manufacturer: String,
    speed: String,
}

fn scan_usb() -> HashMap<String, UsbDev> {
    let mut out = HashMap::new();
    let Ok(rd) = fs::read_dir("/sys/bus/usb/devices") else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // skip root hubs ("usbN") and interfaces ("1-2:1.0")
        if name.starts_with("usb") || name.contains(':') {
            continue;
        }
        let p = e.path();
        let (Some(v), Some(pid)) = (read(p.join("idVendor")), read(p.join("idProduct"))) else { continue };
        out.insert(name, UsbDev {
            id: format!("{v}:{pid}"),
            product: read(p.join("product")).unwrap_or_default(),
            manufacturer: read(p.join("manufacturer")).unwrap_or_default(),
            speed: read(p.join("speed")).unwrap_or_default(),
        });
    }
    out
}

#[derive(Clone, PartialEq)]
struct Link {
    up: bool,
    speed: Option<i64>,
}

fn scan_eth() -> HashMap<String, Link> {
    let mut out = HashMap::new();
    let Ok(rd) = fs::read_dir("/sys/class/net") else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let p = e.path();
        if !p.join("device").exists() {
            continue; // virtual interface
        }
        let up = read(p.join("carrier")).as_deref() == Some("1");
        let speed = if up { read(p.join("speed")).and_then(|s| s.parse().ok()).filter(|s: &i64| *s > 0) } else { None };
        out.insert(name, Link { up, speed });
    }
    out
}

pub async fn run(cfg: Config, store: Store) {
    let mut usb = scan_usb();
    let mut eth = scan_eth();
    store.event("usb", "inventory", Severity::Info, json!(usb.iter().map(|(k, d)| json!({
        "port": k, "id": d.id, "product": d.product })).collect::<Vec<_>>()));
    for (name, l) in &eth {
        store.event("eth", if l.up { "link_up" } else { "link_down" }, Severity::Info,
                    json!({ "iface": name, "speed_mbps": l.speed, "initial": true }));
    }

    let mut t = tokio::time::interval(Duration::from_millis(cfg.hotplug_poll_ms.max(250)));
    loop {
        t.tick().await;
        if cfg.monitor_usb {
            let cur = tokio::task::spawn_blocking(scan_usb).await.unwrap_or_default();
            for (k, d) in &cur {
                if usb.get(k) != Some(d) {
                    store.event("usb", "attach", Severity::Info, json!({
                        "port": k, "id": d.id, "product": d.product, "manufacturer": d.manufacturer, "speed_mbps": d.speed }));
                }
            }
            for (k, d) in &usb {
                if !cur.contains_key(k) {
                    store.event("usb", "detach", Severity::Info, json!({ "port": k, "id": d.id, "product": d.product }));
                }
            }
            usb = cur;
        }
        if cfg.monitor_eth {
            let cur = tokio::task::spawn_blocking(scan_eth).await.unwrap_or_default();
            for (k, l) in &cur {
                if eth.get(k).map(|p| p.up) != Some(l.up) {
                    let sev = if l.up { Severity::Info } else { Severity::Warning };
                    store.event("eth", if l.up { "link_up" } else { "link_down" }, sev,
                                json!({ "iface": k, "speed_mbps": l.speed }));
                } else if l.up && eth.get(k).and_then(|p| p.speed) != l.speed {
                    store.event("eth", "speed_change", Severity::Info, json!({ "iface": k, "speed_mbps": l.speed }));
                }
            }
            eth = cur;
        }
    }
}

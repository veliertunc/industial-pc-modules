//! mDNS discovery of `_ipc-agent._tcp` services announced by Avahi on each device.

use mdns_sd::{ServiceDaemon, ServiceEvent};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Serialize)]
pub struct Discovered {
    pub name: String,
    pub host: String,
    pub addresses: Vec<String>,
    pub port: u16,
}

pub fn browse(timeout: Duration) -> anyhow::Result<Vec<Discovered>> {
    let mdns = ServiceDaemon::new()?;
    let rx = mdns.browse(ipc_proto::MDNS_SERVICE)?;
    let deadline = Instant::now() + timeout;
    let mut out: Vec<Discovered> = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let mut addresses: Vec<String> = info.get_addresses().iter().map(|a| a.to_string()).collect();
                addresses.sort();
                let name = info.get_fullname().trim_end_matches(ipc_proto::MDNS_SERVICE).trim_end_matches('.').to_string();
                if !out.iter().any(|d| d.name == name) {
                    out.push(Discovered {
                        name,
                        host: info.get_hostname().trim_end_matches('.').to_string(),
                        addresses,
                        port: info.get_port(),
                    });
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = mdns.shutdown();
    Ok(out)
}

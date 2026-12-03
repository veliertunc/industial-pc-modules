//! procfs / sysfs collectors. Deliberately dependency-free so behaviour is stable across
//! kernels and distributions.

use ipc_proto::{DiskUsage, GpuStats, MetricsSnapshot, NetIf, TempSensor};
use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
struct CpuTimes {
    idle: u64,
    total: u64,
}

#[derive(Default)]
pub struct Collector {
    prev_cpu: Vec<CpuTimes>,
    prev_net: HashMap<String, (u64, u64)>,
    prev_at: Option<Instant>,
}

fn read(p: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(p).ok().map(|s| s.trim().to_string())
}

fn read_u64(p: impl AsRef<Path>) -> Option<u64> {
    read(p)?.parse().ok()
}

impl Collector {
    pub fn sample(&mut self) -> MetricsSnapshot {
        let now = Instant::now();
        let dt = self.prev_at.map(|t| now.duration_since(t).as_secs_f64()).unwrap_or(0.0);
        self.prev_at = Some(now);

        let mut m = MetricsSnapshot { ts_ms: ipc_common::now_ms(), ..Default::default() };
        self.cpu(&mut m);
        load(&mut m);
        mem(&mut m);
        m.uptime_s = read("/proc/uptime")
            .and_then(|s| s.split_whitespace().next().and_then(|v| v.parse::<f64>().ok()))
            .unwrap_or(0.0) as u64;
        m.temps = temps();
        m.disks = disks();
        m.net = self.net(dt);
        m.gpu = gpu();
        m
    }

    fn cpu(&mut self, m: &mut MetricsSnapshot) {
        let Some(stat) = read("/proc/stat") else { return };
        let cur: Vec<CpuTimes> = stat
            .lines()
            .filter(|l| l.starts_with("cpu"))
            .map(|l| {
                let v: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
                // user nice system idle iowait irq softirq steal
                let idle = v.get(3).copied().unwrap_or(0) + v.get(4).copied().unwrap_or(0);
                let total = v.iter().take(8).sum();
                CpuTimes { idle, total }
            })
            .collect();
        if self.prev_cpu.len() == cur.len() {
            let pct = |a: CpuTimes, b: CpuTimes| {
                let dt = b.total.saturating_sub(a.total);
                if dt == 0 {
                    0.0
                } else {
                    100.0 * (1.0 - b.idle.saturating_sub(a.idle) as f32 / dt as f32)
                }
            };
            m.cpu_pct = pct(self.prev_cpu[0], cur[0]);
            m.cpu_per_core = self.prev_cpu.iter().zip(cur.iter()).skip(1).map(|(a, b)| pct(*a, *b)).collect();
        }
        self.prev_cpu = cur;
    }

    fn net(&mut self, dt: f64) -> Vec<NetIf> {
        let Some(dev) = read("/proc/net/dev") else { return vec![] };
        let mut out = Vec::new();
        for line in dev.lines().skip(2) {
            let Some((name, rest)) = line.split_once(':') else { continue };
            let name = name.trim().to_string();
            if name == "lo" || name.starts_with("veth") || name.starts_with("docker") {
                continue;
            }
            let v: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            let (rx, tx) = (v.first().copied().unwrap_or(0), v.get(8).copied().unwrap_or(0));
            let (rx_bps, tx_bps) = match self.prev_net.get(&name) {
                Some((prx, ptx)) if dt > 0.0 => (
                    (rx.saturating_sub(*prx) as f64 * 8.0 / dt) as u64,
                    (tx.saturating_sub(*ptx) as f64 * 8.0 / dt) as u64,
                ),
                _ => (0, 0),
            };
            self.prev_net.insert(name.clone(), (rx, tx));
            let base = format!("/sys/class/net/{name}");
            let link_up = read(format!("{base}/carrier")).as_deref() == Some("1");
            let speed_mbps = read(format!("{base}/speed")).and_then(|s| s.parse::<i64>().ok()).filter(|s| *s > 0).map(|s| s as u32);
            out.push(NetIf { name, link_up, speed_mbps, rx_bps, tx_bps, rx_total_b: rx, tx_total_b: tx });
        }
        out
    }
}

fn load(m: &mut MetricsSnapshot) {
    if let Some(s) = read("/proc/loadavg") {
        let v: Vec<f32> = s.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
        if v.len() == 3 {
            m.load = [v[0], v[1], v[2]];
        }
    }
}

fn mem(m: &mut MetricsSnapshot) {
    let Some(s) = read("/proc/meminfo") else { return };
    for line in s.lines() {
        let mut it = line.split_whitespace();
        let (Some(k), Some(v)) = (it.next(), it.next().and_then(|v| v.parse::<u64>().ok())) else { continue };
        match k {
            "MemTotal:" => m.mem_total_kb = v,
            "MemAvailable:" => m.mem_avail_kb = v,
            "SwapTotal:" => m.swap_total_kb = v,
            "SwapFree:" => m.swap_free_kb = v,
            _ => {}
        }
    }
}

fn temps() -> Vec<TempSensor> {
    let mut out = Vec::new();
    let Ok(dirs) = fs::read_dir("/sys/class/hwmon") else { return out };
    for d in dirs.flatten() {
        let p = d.path();
        let chip = read(p.join("name")).unwrap_or_else(|| "hwmon".into());
        let Ok(files) = fs::read_dir(&p) else { continue };
        for f in files.flatten() {
            let fname = f.file_name().to_string_lossy().to_string();
            if let Some(idx) = fname.strip_prefix("temp").and_then(|s| s.strip_suffix("_input")) {
                if let Some(milli) = read(f.path()).and_then(|s| s.parse::<i64>().ok()) {
                    let label = read(p.join(format!("temp{idx}_label"))).unwrap_or_else(|| format!("temp{idx}"));
                    out.push(TempSensor { chip: chip.clone(), label, celsius: milli as f32 / 1000.0 });
                }
            }
        }
    }
    out.sort_by(|a, b| (&a.chip, &a.label).cmp(&(&b.chip, &b.label)));
    out
}

fn statvfs(path: &str) -> Option<(u64, u64)> {
    let c = CString::new(path).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid NUL-terminated path and s is a properly sized out-parameter.
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let frsize = s.f_frsize as u64;
    let total = s.f_blocks as u64 * frsize;
    let free = s.f_bfree as u64 * frsize;
    Some((total, total.saturating_sub(free)))
}

fn disks() -> Vec<DiskUsage> {
    const REAL_FS: &[&str] = &["ext4", "ext3", "xfs", "btrfs", "vfat", "f2fs", "zfs"];
    let mut out = Vec::new();
    let Some(mounts) = read("/proc/mounts") else { return out };
    let mut seen = std::collections::HashSet::new();
    for line in mounts.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        // Skip read-only mounts (squashfs images, ro bind mounts): they always look 100 % full.
        let read_only = f.get(3).is_some_and(|o| o.split(',').any(|x| x == "ro"));
        if f.len() < 3 || read_only || !REAL_FS.contains(&f[2]) || !seen.insert(f[0].to_string()) {
            continue;
        }
        let mount = f[1].replace("\\040", " ");
        if let Some((total_b, used_b)) = statvfs(&mount) {
            out.push(DiskUsage { mount, fs: f[2].to_string(), total_b, used_b });
        }
    }
    out
}

/// amdgpu exposes utilisation and VRAM/GTT in sysfs (APUs such as Strix Halo use GTT for
/// most of the unified memory). Intel/NVIDIA fields stay None.
fn gpu() -> Option<GpuStats> {
    let dirs = fs::read_dir("/sys/class/drm").ok()?;
    for d in dirs.flatten() {
        let name = d.file_name().to_string_lossy().to_string();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let dev = d.path().join("device");
        let busy = read_u64(dev.join("gpu_busy_percent"));
        let vram_used = read_u64(dev.join("mem_info_vram_used"));
        if busy.is_none() && vram_used.is_none() {
            continue;
        }
        return Some(GpuStats {
            card: name,
            busy_pct: busy.map(|v| v as u32),
            vram_used_b: vram_used,
            vram_total_b: read_u64(dev.join("mem_info_vram_total")),
            gtt_used_b: read_u64(dev.join("mem_info_gtt_used")),
            gtt_total_b: read_u64(dev.join("mem_info_gtt_total")),
        });
    }
    None
}

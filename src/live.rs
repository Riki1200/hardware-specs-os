use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::time::Instant;

pub const HISTORY: usize = 90;

#[derive(Default, Clone, Copy)]
struct CpuTimes {
    idle: u64,
    total: u64,
}

pub struct Disk {
    pub mount: String,
    pub source: String,
    pub size: f64,
    pub used: f64,
}

#[derive(Default)]
pub struct Traffic {
    pub rx_rate: f64,
    pub tx_rate: f64,
    pub rx_history: Vec<f32>,
    pub tx_history: Vec<f32>,
    rx_bytes: u64,
    tx_bytes: u64,
}

#[derive(Default)]
pub struct Live {
    previous_cpu: Vec<CpuTimes>,
    previous_sample: Option<Instant>,
    pub cpu: f32,
    pub cores: Vec<f32>,
    pub cpu_history: Vec<f32>,
    pub memory_history: Vec<f32>,
    pub memory_total: f64,
    pub memory_used: f64,
    pub swap_total: f64,
    pub swap_used: f64,
    pub cpu_temperature: Option<f32>,
    pub gpu_temperature: Option<f32>,
    pub frequencies_mhz: Vec<f32>,
    pub uptime_seconds: u64,
    pub load: [f32; 3],
    pub hostname: String,
    pub kernel: String,
    pub os: String,
    pub arch: String,
    pub desktop: String,
    pub disks: Vec<Disk>,
    pub traffic: HashMap<String, Traffic>,
}

impl Live {
    pub fn new() -> Live {
        let os = fs::read_to_string("/etc/os-release")
            .unwrap_or_default()
            .lines()
            .find_map(|l| l.strip_prefix("PRETTY_NAME="))
            .map_or_else(|| "Linux".to_string(), |s| s.trim_matches('"').to_string());
        let mut live = Live {
            hostname: read_trimmed("/proc/sys/kernel/hostname"),
            kernel: read_trimmed("/proc/sys/kernel/osrelease"),
            os,
            arch: std::env::consts::ARCH.into(),
            desktop: std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
            disks: mounted_disks(),
            ..Live::default()
        };
        live.sample();
        live
    }

    pub fn memory_fraction(&self) -> f32 {
        (self.memory_used / self.memory_total.max(1.0)) as f32
    }

    pub fn root_disk(&self) -> Option<&Disk> {
        self.disks.iter().find(|d| d.mount == "/").or(self.disks.first())
    }

    pub fn refresh_disks(&mut self) {
        self.disks = mounted_disks();
    }

    pub fn sample(&mut self) {
        let now = Instant::now();
        let elapsed = self.previous_sample.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        self.previous_sample = Some(now);
        self.sample_cpu();
        self.sample_memory();
        self.sample_traffic(elapsed);
        self.frequencies_mhz = fs::read_to_string("/proc/cpuinfo")
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("cpu MHz"))
            .filter_map(|l| l.split(':').nth(1)?.trim().parse().ok())
            .collect();
        (self.cpu_temperature, self.gpu_temperature) = temperatures();
        self.uptime_seconds =
            read_trimmed("/proc/uptime").split_whitespace().next().and_then(|s| s.parse::<f64>().ok()).map_or(0, |s| s as u64);
        let load = read_trimmed("/proc/loadavg");
        let mut values = load.split_whitespace().filter_map(|x| x.parse::<f32>().ok());
        self.load = [(); 3].map(|()| values.next().unwrap_or(0.0));
    }

    fn sample_cpu(&mut self) {
        let stat = fs::read_to_string("/proc/stat").unwrap_or_default();
        let times: Vec<CpuTimes> = stat
            .lines()
            .take_while(|l| l.starts_with("cpu"))
            .map(|l| {
                let n: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
                let idle = n.get(3).copied().unwrap_or(0) + n.get(4).copied().unwrap_or(0);
                CpuTimes { idle, total: n.iter().take(8).sum() }
            })
            .collect();
        if self.previous_cpu.len() == times.len() {
            let usage: Vec<f32> = times
                .iter()
                .zip(&self.previous_cpu)
                .map(|(now, before)| {
                    let total = now.total.saturating_sub(before.total) as f32;
                    let idle = now.idle.saturating_sub(before.idle) as f32;
                    if total > 0.0 { (1.0 - idle / total).clamp(0.0, 1.0) } else { 0.0 }
                })
                .collect();
            if let Some((total, cores)) = usage.split_first() {
                self.cpu = *total;
                self.cores = cores.to_vec();
            }
            push(&mut self.cpu_history, self.cpu);
        }
        self.previous_cpu = times;
    }

    fn sample_memory(&mut self) {
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let bytes = |key: &str| -> f64 {
            meminfo
                .lines()
                .find(|l| l.starts_with(key))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(0.0)
                * 1024.0
        };
        self.memory_total = bytes("MemTotal:");
        self.memory_used = self.memory_total - bytes("MemAvailable:");
        self.swap_total = bytes("SwapTotal:");
        self.swap_used = self.swap_total - bytes("SwapFree:");
        if self.memory_total > 0.0 {
            let fraction = self.memory_fraction();
            push(&mut self.memory_history, fraction);
        }
    }

    fn sample_traffic(&mut self, elapsed: f64) {
        let Ok(entries) = fs::read_dir("/sys/class/net") else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.join("device").exists() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let counter = |file: &str| read_trimmed(path.join("statistics").join(file)).parse::<u64>().unwrap_or(0);
            let (rx, tx) = (counter("rx_bytes"), counter("tx_bytes"));
            let traffic = self.traffic.entry(name).or_default();
            if elapsed > 0.0 && traffic.rx_bytes > 0 {
                traffic.rx_rate = rx.saturating_sub(traffic.rx_bytes) as f64 / elapsed;
                traffic.tx_rate = tx.saturating_sub(traffic.tx_bytes) as f64 / elapsed;
                push(&mut traffic.rx_history, traffic.rx_rate as f32);
                push(&mut traffic.tx_history, traffic.tx_rate as f32);
            }
            traffic.rx_bytes = rx;
            traffic.tx_bytes = tx;
        }
    }
}

fn read_trimmed(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

fn push(history: &mut Vec<f32>, value: f32) {
    if history.len() >= HISTORY {
        history.remove(0);
    }
    history.push(value);
}

fn temperatures() -> (Option<f32>, Option<f32>) {
    let mut cpu = None;
    let mut gpu: Option<f32> = None;
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return (None, None);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let celsius = read_trimmed(path.join("temp1_input")).parse::<f32>().ok().map(|m| m / 1000.0);
        match read_trimmed(path.join("name")).as_str() {
            "k10temp" | "coretemp" | "zenpower" | "cpu_thermal" if cpu.is_none() => cpu = celsius,
            "amdgpu" | "nouveau" | "radeon" | "i915" | "xe" => {
                if let Some(t) = celsius {
                    gpu = Some(gpu.map_or(t, |g| g.max(t)));
                }
            }
            _ => {}
        }
    }
    (cpu, gpu)
}

fn mounted_disks() -> Vec<Disk> {
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut seen = HashSet::new();
    mounts
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [source, mount, ..] = fields[..] else {
                return None;
            };
            if !source.starts_with("/dev/") || source.starts_with("/dev/loop") || !seen.insert(source) {
                return None;
            }
            let mount = mount.replace("\\040", " ");
            let (size, used) = usage(&mount)?;
            (size > 0.0).then(|| Disk { mount, source: source.into(), size, used })
        })
        .collect()
}

fn usage(path: &str) -> Option<(f64, f64)> {
    let path = CString::new(path).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }
    let fragment = stats.f_frsize as f64;
    let total = stats.f_blocks as f64 * fragment;
    let used = stats.f_blocks.saturating_sub(stats.f_bfree) as f64 * fragment;
    Some((total, used))
}

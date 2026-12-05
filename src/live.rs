use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::monitor::{self, Battery, Chip, CoreKind, Gpu, Kind, Process};

pub const HISTORY: usize = 90;
pub const LONG_HISTORY: usize = 180;
pub const LONG_STEP: Duration = Duration::from_secs(10);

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
pub struct DiskIo {
    pub name: String,
    pub read_rate: f64,
    pub write_rate: f64,
    pub read_total: u64,
    pub written_total: u64,
    pub read_history: Vec<f32>,
    pub write_history: Vec<f32>,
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
    pub memory_free: f64,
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
    pub chips: Vec<Chip>,
    pub sensor_history: HashMap<String, Vec<f32>>,
    pub long_history: HashMap<String, Vec<f32>>,
    pub core_kinds: Vec<Option<CoreKind>>,
    last_long: Option<Instant>,
    pub batteries: Vec<Battery>,
    pub on_ac: Option<bool>,
    pub gpus: Vec<Gpu>,
    pub gpu_history: HashMap<String, Vec<f32>>,
    pub disk_io: Vec<DiskIo>,
    pub processes: Vec<Process>,
    pub track_processes: bool,
    previous_ticks: HashMap<u32, u64>,
    previous_process_sample: Option<Instant>,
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

    pub fn memory_cache(&self) -> f64 {
        (self.memory_total - self.memory_used - self.memory_free).max(0.0)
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
        self.sample_cpu(&read_trimmed("/proc/stat"));
        self.sample_memory(&read_trimmed("/proc/meminfo"));
        self.sample_traffic(Path::new("/sys/class/net"), elapsed);
        self.frequencies_mhz = parse_frequencies(&read_trimmed("/proc/cpuinfo"));
        (self.cpu_temperature, self.gpu_temperature) = temperatures(Path::new("/sys/class/hwmon"));
        self.uptime_seconds = parse_uptime(&read_trimmed("/proc/uptime"));
        self.load = parse_load(&read_trimmed("/proc/loadavg"));
        self.sample_sensors(monitor::read_chips(Path::new("/sys/class/hwmon")), now);
        (self.batteries, self.on_ac) = monitor::read_batteries(Path::new("/sys/class/power_supply"));
        let mut gpus = monitor::read_gpus(Path::new("/sys/class/drm"));
        for gpu in crate::nvidia::read_gpus() {
            if !gpus.iter().any(|g| g.slot == gpu.slot) {
                gpus.push(gpu);
            }
        }
        self.sample_gpus(gpus);
        self.sample_disk_io(&read_trimmed("/proc/diskstats"), elapsed);
        if self.track_processes {
            self.sample_processes(now);
        } else {
            self.previous_process_sample = None;
        }
    }

    fn sample_sensors(&mut self, chips: Vec<Chip>, now: Instant) {
        let long = self.last_long.is_none_or(|t| now.duration_since(t) >= LONG_STEP);
        if long {
            self.last_long = Some(now);
        }
        for reading in chips.iter().flat_map(|c| &c.readings) {
            if matches!(reading.kind, Kind::Temperature | Kind::Fan | Kind::Power) {
                push(self.sensor_history.entry(reading.key.clone()).or_default(), reading.value as f32);
                if long {
                    push_limited(self.long_history.entry(reading.key.clone()).or_default(), reading.value as f32, LONG_HISTORY);
                }
            }
        }
        self.chips = chips;
    }

    fn sample_gpus(&mut self, gpus: Vec<Gpu>) {
        for gpu in &gpus {
            if let Some(busy) = gpu.busy {
                push(self.gpu_history.entry(gpu.slot.clone()).or_default(), busy as f32);
            }
        }
        self.gpus = gpus;
    }

    fn sample_disk_io(&mut self, diskstats: &str, elapsed: f64) {
        let counters = monitor::parse_diskstats(diskstats);
        let mut next = Vec::with_capacity(counters.len());
        for counter in counters {
            let mut io = match self.disk_io.iter().position(|d| d.name == counter.name) {
                Some(i) => self.disk_io.swap_remove(i),
                None => DiskIo { name: counter.name.clone(), ..DiskIo::default() },
            };
            if elapsed > 0.0 && (io.read_total > 0 || io.written_total > 0) {
                io.read_rate = counter.read.saturating_sub(io.read_total) as f64 / elapsed;
                io.write_rate = counter.written.saturating_sub(io.written_total) as f64 / elapsed;
                push(&mut io.read_history, io.read_rate as f32);
                push(&mut io.write_history, io.write_rate as f32);
            }
            io.read_total = counter.read;
            io.written_total = counter.written;
            next.push(io);
        }
        self.disk_io = next;
    }

    fn sample_processes(&mut self, now: Instant) {
        let samples = monitor::read_processes(Path::new("/proc"));
        let elapsed = self.previous_process_sample.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as f64;
        self.processes = monitor::process_usage(&samples, &self.previous_ticks, elapsed, ticks, page, self.cores.len());
        self.previous_ticks = samples.iter().map(|s| (s.pid, s.ticks)).collect();
        self.previous_process_sample = Some(now);
    }

    fn sample_cpu(&mut self, stat: &str) {
        let times = parse_cpu_times(stat);
        if self.previous_cpu.len() == times.len() {
            let usage = cpu_usage(&times, &self.previous_cpu);
            if let Some((total, cores)) = usage.split_first() {
                self.cpu = *total;
                self.cores = cores.to_vec();
            }
            if self.core_kinds.len() != self.cores.len() {
                self.core_kinds = monitor::core_kinds(Path::new("/sys/devices"), Path::new("/sys/devices/system/cpu"), self.cores.len());
            }
            push(&mut self.cpu_history, self.cpu);
        }
        self.previous_cpu = times;
    }

    fn sample_memory(&mut self, meminfo: &str) {
        let memory = parse_meminfo(meminfo);
        self.memory_total = memory.total;
        self.memory_used = memory.used;
        self.memory_free = memory.free;
        self.swap_total = memory.swap_total;
        self.swap_used = memory.swap_used;
        if self.memory_total > 0.0 {
            let fraction = self.memory_fraction();
            push(&mut self.memory_history, fraction);
        }
    }

    fn sample_traffic(&mut self, net: &Path, elapsed: f64) {
        let Ok(entries) = fs::read_dir(net) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.join("device").exists() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let counter = |file: &str| read_trimmed(path.join("statistics").join(file)).parse::<u64>().unwrap_or(0);
            self.traffic.entry(name).or_default().update(counter("rx_bytes"), counter("tx_bytes"), elapsed);
        }
    }
}

impl Traffic {
    fn update(&mut self, rx: u64, tx: u64, elapsed: f64) {
        if elapsed > 0.0 && self.rx_bytes > 0 {
            self.rx_rate = rx.saturating_sub(self.rx_bytes) as f64 / elapsed;
            self.tx_rate = tx.saturating_sub(self.tx_bytes) as f64 / elapsed;
            push(&mut self.rx_history, self.rx_rate as f32);
            push(&mut self.tx_history, self.tx_rate as f32);
        }
        self.rx_bytes = rx;
        self.tx_bytes = tx;
    }
}

#[derive(Debug, PartialEq)]
struct MemoryInfo {
    total: f64,
    used: f64,
    free: f64,
    swap_total: f64,
    swap_used: f64,
}

fn parse_cpu_times(stat: &str) -> Vec<CpuTimes> {
    stat.lines()
        .take_while(|l| l.starts_with("cpu"))
        .map(|l| {
            let n: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            let idle = n.get(3).copied().unwrap_or(0) + n.get(4).copied().unwrap_or(0);
            CpuTimes { idle, total: n.iter().take(8).sum() }
        })
        .collect()
}

fn cpu_usage(now: &[CpuTimes], before: &[CpuTimes]) -> Vec<f32> {
    now.iter()
        .zip(before)
        .map(|(now, before)| {
            let total = now.total.saturating_sub(before.total) as f32;
            let idle = now.idle.saturating_sub(before.idle) as f32;
            if total > 0.0 { (1.0 - idle / total).clamp(0.0, 1.0) } else { 0.0 }
        })
        .collect()
}

fn parse_meminfo(meminfo: &str) -> MemoryInfo {
    let bytes = |key: &str| -> f64 {
        meminfo
            .lines()
            .find(|l| l.starts_with(key))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
            * 1024.0
    };
    let total = bytes("MemTotal:");
    let swap_total = bytes("SwapTotal:");
    MemoryInfo {
        total,
        used: total - bytes("MemAvailable:"),
        free: bytes("MemFree:"),
        swap_total,
        swap_used: swap_total - bytes("SwapFree:"),
    }
}

fn parse_frequencies(cpuinfo: &str) -> Vec<f32> {
    cpuinfo.lines().filter(|l| l.starts_with("cpu MHz")).filter_map(|l| l.split(':').nth(1)?.trim().parse().ok()).collect()
}

fn parse_uptime(text: &str) -> u64 {
    text.split_whitespace().next().and_then(|s| s.parse::<f64>().ok()).map_or(0, |s| s as u64)
}

fn parse_load(text: &str) -> [f32; 3] {
    let mut values = text.split_whitespace().filter_map(|x| x.parse::<f32>().ok());
    [(); 3].map(|()| values.next().unwrap_or(0.0))
}

fn read_trimmed(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

fn push(history: &mut Vec<f32>, value: f32) {
    push_limited(history, value, HISTORY);
}

fn push_limited(history: &mut Vec<f32>, value: f32, limit: usize) {
    if history.len() >= limit {
        history.drain(..=history.len() - limit);
    }
    history.push(value);
}

fn temperatures(hwmon: &Path) -> (Option<f32>, Option<f32>) {
    let mut cpu = None;
    let mut gpu: Option<f32> = None;
    let Ok(entries) = fs::read_dir(hwmon) else {
        return (None, None);
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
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
    disk_mounts(&read_trimmed("/proc/self/mounts"))
        .into_iter()
        .filter_map(|(source, mount)| {
            let (size, used) = usage(&mount)?;
            (size > 0.0).then_some(Disk { mount, source, size, used })
        })
        .collect()
}

fn disk_mounts(mounts: &str) -> Vec<(String, String)> {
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
            Some((source.to_string(), mount.replace("\\040", " ")))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    const STAT_BEFORE: &str = "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0 0 0\nintr 12345\n";
    const STAT_AFTER: &str = "cpu  200 0 200 1000 0 0 0 0 0 0\ncpu0 150 0 150 400 0 0 0 0 0 0\ncpu1 50 0 50 600 0 0 0 0 0 0\nintr 12399\n";

    #[test]
    fn computes_cpu_usage_between_samples() {
        let before = parse_cpu_times(STAT_BEFORE);
        let after = parse_cpu_times(STAT_AFTER);
        assert_eq!(before.len(), 3);
        assert_eq!((after[0].idle, after[0].total), (1000, 1400));
        assert_eq!(cpu_usage(&after, &before), [0.5, 1.0, 0.0]);
        assert_eq!(cpu_usage(&before, &before), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn samples_cpu_history_from_the_second_reading() {
        let mut live = Live::default();
        live.sample_cpu(STAT_BEFORE);
        assert!(live.cpu_history.is_empty());
        live.sample_cpu(STAT_AFTER);
        assert_eq!((live.cpu, live.cores.as_slice(), live.cpu_history.as_slice()), (0.5, &[1.0, 0.0][..], &[0.5][..]));
    }

    #[test]
    fn parses_memory_and_swap() {
        let meminfo = "MemTotal:       32000000 kB\nMemFree:         1000000 kB\nMemAvailable:   16000000 kB\nSwapTotal:       8000000 kB\nSwapFree:        6000000 kB\n";
        let memory = parse_meminfo(meminfo);
        assert_eq!(
            memory,
            MemoryInfo {
                total: 32_768_000_000.0,
                used: 16_384_000_000.0,
                free: 1_024_000_000.0,
                swap_total: 8_192_000_000.0,
                swap_used: 2_048_000_000.0
            }
        );

        let mut live = Live::default();
        live.sample_memory(meminfo);
        assert_eq!(live.memory_fraction(), 0.5);
        assert_eq!(live.memory_cache(), 32_768_000_000.0 - 16_384_000_000.0 - 1_024_000_000.0);
        assert_eq!(live.memory_history, [0.5]);
        live.sample_memory("");
        assert_eq!(live.memory_history, [0.5]);
        assert_eq!(live.memory_fraction(), 0.0);
    }

    #[test]
    fn parses_frequencies_uptime_and_load() {
        assert_eq!(parse_frequencies("processor\t: 0\ncpu MHz\t\t: 3400.123\nprocessor\t: 1\ncpu MHz\t\t: 600.000\n"), [3400.123, 600.0]);
        assert!(parse_frequencies("").is_empty());
        assert_eq!(parse_uptime("44351.27 520000.10"), 44351);
        assert_eq!(parse_uptime(""), 0);
        assert_eq!(parse_load("1.43 1.02 1.04 2/1500 9999"), [1.43, 1.02, 1.04]);
        assert_eq!(parse_load("0.5"), [0.5, 0.0, 0.0]);
    }

    #[test]
    fn keeps_a_bounded_history() {
        let mut history = Vec::new();
        for i in 0..HISTORY + 10 {
            push(&mut history, i as f32);
        }
        assert_eq!(history.len(), HISTORY);
        assert_eq!(history.first(), Some(&10.0));
        assert_eq!(history.last(), Some(&((HISTORY + 9) as f32)));
    }

    #[test]
    fn measures_network_traffic_rates() {
        let mut traffic = Traffic::default();
        traffic.update(1_000, 500, 0.0);
        assert!(traffic.rx_history.is_empty());
        traffic.update(3_000, 1_500, 2.0);
        assert_eq!((traffic.rx_rate, traffic.tx_rate), (1_000.0, 500.0));
        traffic.update(100, 100, 1.0);
        assert_eq!((traffic.rx_rate, traffic.tx_rate), (0.0, 0.0));
        assert_eq!(traffic.rx_history, [1_000.0, 0.0]);

        let dir = TempDir::new();
        dir.dir("enp1s0/device");
        dir.file("enp1s0/statistics/rx_bytes", "4096").file("enp1s0/statistics/tx_bytes", "2048");
        dir.file("lo/statistics/rx_bytes", "999");
        let mut live = Live::default();
        live.sample_traffic(dir.path(), 0.0);
        dir.file("enp1s0/statistics/rx_bytes", "8192");
        live.sample_traffic(dir.path(), 1.0);
        assert_eq!(live.traffic.len(), 1);
        assert_eq!(live.traffic["enp1s0"].rx_rate, 4096.0);
        assert_eq!(live.traffic["enp1s0"].tx_rate, 0.0);
    }

    #[test]
    fn reads_cpu_and_gpu_temperatures() {
        let dir = TempDir::new();
        dir.files("hwmon0", &[("name", "nvme"), ("temp1_input", "41850")])
            .files("hwmon1", &[("name", "k10temp"), ("temp1_input", "53125")])
            .files("hwmon2", &[("name", "amdgpu"), ("temp1_input", "47000")])
            .files("hwmon3", &[("name", "amdgpu"), ("temp1_input", "61000")])
            .files("hwmon4", &[("name", "coretemp"), ("temp1_input", "99000")]);
        assert_eq!(temperatures(dir.path()), (Some(53.125), Some(61.0)));
        assert_eq!(temperatures(&dir.join("missing")), (None, None));
    }

    #[test]
    fn lists_each_mounted_disk_once() {
        let mounts = "/dev/nvme0n1p3 / btrfs rw 0 0\n/dev/nvme0n1p3 /home btrfs rw 0 0\n/dev/loop0 /snap/core squashfs ro 0 0\ntmpfs /tmp tmpfs rw 0 0\n/dev/sdb1 /media/My\\040Disk vfat rw 0 0\n";
        assert_eq!(
            disk_mounts(mounts),
            [("/dev/nvme0n1p3".to_string(), "/".to_string()), ("/dev/sdb1".to_string(), "/media/My Disk".to_string())]
        );
    }

    #[test]
    fn measures_file_system_usage() {
        let (size, used) = usage("/").expect("statvfs on /");
        assert!(size > 0.0 && used <= size);
        assert!(usage("/definitely/not/a/mount/point").is_none());
        assert!(usage("bad\0path").is_none());
    }

    #[test]
    fn picks_the_root_disk() {
        let disk = |mount: &str| Disk { mount: mount.into(), source: "/dev/sda1".into(), size: 1.0, used: 0.0 };
        let mut live = Live::default();
        assert!(live.root_disk().is_none());
        live.disks = vec![disk("/boot"), disk("/")];
        assert_eq!(live.root_disk().map(|d| d.mount.as_str()), Some("/"));
        live.disks = vec![disk("/data")];
        assert_eq!(live.root_disk().map(|d| d.mount.as_str()), Some("/data"));
    }
}

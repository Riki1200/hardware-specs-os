use std::collections::HashSet;
use std::fs;
use std::path::Path;

use super::{Boot, CpuTimes, Host, InterfaceCounters, MemoryInfo, ProcessUnits, Processor};
use crate::live::Disk;
use crate::model::Node;
use crate::monitor::{self, Battery, Chip, CoreKind, DiskCounters, Gpu, ProcessSample};

pub use super::unix::local_time;

fn read_trimmed(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

pub fn host() -> Host {
    let os = fs::read_to_string("/etc/os-release")
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME="))
        .map_or_else(|| "Linux".to_string(), |s| s.trim_matches('"').to_string());
    Host {
        hostname: read_trimmed("/proc/sys/kernel/hostname"),
        kernel: read_trimmed("/proc/sys/kernel/osrelease"),
        os,
        desktop: std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default(),
    }
}

pub fn cpu_times() -> Vec<CpuTimes> {
    parse_cpu_times(&read_trimmed("/proc/stat"))
}

pub fn memory() -> MemoryInfo {
    parse_meminfo(&read_trimmed("/proc/meminfo"))
}

pub fn frequencies() -> Vec<f32> {
    parse_frequencies(&read_trimmed("/proc/cpuinfo"))
}

pub fn uptime() -> u64 {
    parse_uptime(&read_trimmed("/proc/uptime"))
}

pub fn load() -> [f32; 3] {
    parse_load(&read_trimmed("/proc/loadavg"))
}

pub fn interfaces() -> Vec<InterfaceCounters> {
    interfaces_in(Path::new("/sys/class/net"))
}

pub fn mounted_disks() -> Vec<Disk> {
    disk_mounts(&read_trimmed("/proc/self/mounts"))
        .into_iter()
        .filter_map(|(source, mount)| {
            let (size, used) = super::unix::usage(&mount)?;
            (size > 0.0).then_some(Disk { mount, source, size, used })
        })
        .collect()
}

pub fn disk_counters() -> Vec<DiskCounters> {
    monitor::parse_diskstats(&read_trimmed("/proc/diskstats"))
}

pub fn processes() -> Vec<ProcessSample> {
    monitor::read_processes(Path::new("/proc"))
}

pub fn process_units() -> ProcessUnits {
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    ProcessUnits { ticks_per_second: ticks, page_size: super::unix::page_size() }
}

pub fn chips() -> Vec<Chip> {
    monitor::read_chips(Path::new("/sys/class/hwmon"))
}

pub fn temperatures(_chips: &[Chip]) -> (Option<f32>, Option<f32>) {
    temperatures_in(Path::new("/sys/class/hwmon"))
}

pub fn batteries() -> (Vec<Battery>, Option<bool>) {
    monitor::read_batteries(Path::new("/sys/class/power_supply"))
}

pub fn gpus() -> Vec<Gpu> {
    monitor::read_gpus(Path::new("/sys/class/drm"))
}

pub fn core_kinds(count: usize) -> Vec<Option<CoreKind>> {
    monitor::core_kinds(Path::new("/sys/devices"), Path::new("/sys/devices/system/cpu"), count)
}

pub fn processor() -> Option<Processor> {
    None
}

pub fn devices() -> Vec<Node> {
    Vec::new()
}

pub fn smbios_table() -> Option<Vec<u8>> {
    None
}

pub fn boot() -> Boot {
    Boot { uefi: Some(Path::new("/sys/firmware/efi").exists()), secure: secure_boot_in(Path::new("/sys/firmware/efi/efivars")) }
}

fn secure_boot_in(efivars: &Path) -> Option<bool> {
    let entry = fs::read_dir(efivars).ok()?.flatten().find(|e| e.file_name().to_string_lossy().starts_with("SecureBoot-"))?;
    fs::read(entry.path()).ok()?.get(4).map(|&b| b == 1)
}

fn interfaces_in(net: &Path) -> Vec<InterfaceCounters> {
    let Ok(entries) = fs::read_dir(net) else {
        return Vec::new();
    };
    let mut counters: Vec<InterfaceCounters> = entries
        .flatten()
        .filter(|entry| entry.path().join("device").exists())
        .map(|entry| {
            let path = entry.path();
            let counter = |file: &str| read_trimmed(path.join("statistics").join(file)).parse::<u64>().unwrap_or(0);
            InterfaceCounters { name: entry.file_name().to_string_lossy().into_owned(), rx: counter("rx_bytes"), tx: counter("tx_bytes") }
        })
        .collect();
    counters.sort_by(|a, b| a.name.cmp(&b.name));
    counters
}

pub fn parse_cpu_times(stat: &str) -> Vec<CpuTimes> {
    stat.lines()
        .take_while(|l| l.starts_with("cpu"))
        .map(|l| {
            let n: Vec<u64> = l.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
            let idle = n.get(3).copied().unwrap_or(0) + n.get(4).copied().unwrap_or(0);
            CpuTimes { idle, total: n.iter().take(8).sum() }
        })
        .collect()
}

pub fn parse_meminfo(meminfo: &str) -> MemoryInfo {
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

fn temperatures_in(hwmon: &Path) -> (Option<f32>, Option<f32>) {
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

pub fn attach_console() {}

pub fn drive_logs() -> Vec<(String, Vec<u8>)> {
    Vec::new()
}

pub fn memory_banks() -> Vec<Node> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    pub const STAT_BEFORE: &str =
        "cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0 0 0\nintr 12345\n";

    #[test]
    fn parses_cpu_times() {
        let times = parse_cpu_times(STAT_BEFORE);
        assert_eq!(times.len(), 3);
        assert_eq!((times[0].idle, times[0].total), (800, 1000));
    }

    #[test]
    fn parses_memory_and_swap() {
        let meminfo = "MemTotal:       32000000 kB\nMemFree:         1000000 kB\nMemAvailable:   16000000 kB\nSwapTotal:       8000000 kB\nSwapFree:        6000000 kB\n";
        assert_eq!(
            parse_meminfo(meminfo),
            MemoryInfo {
                total: 32_768_000_000.0,
                used: 16_384_000_000.0,
                free: 1_024_000_000.0,
                swap_total: 8_192_000_000.0,
                swap_used: 2_048_000_000.0
            }
        );
        assert_eq!(parse_meminfo(""), MemoryInfo::default());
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
    fn reads_interface_counters_of_physical_devices() {
        let dir = TempDir::new();
        dir.dir("enp1s0/device");
        dir.file("enp1s0/statistics/rx_bytes", "4096").file("enp1s0/statistics/tx_bytes", "2048");
        dir.file("lo/statistics/rx_bytes", "999");
        assert_eq!(interfaces_in(dir.path()), [InterfaceCounters { name: "enp1s0".into(), rx: 4096, tx: 2048 }]);
    }

    #[test]
    fn reads_cpu_and_gpu_temperatures() {
        let dir = TempDir::new();
        dir.files("hwmon0", &[("name", "nvme"), ("temp1_input", "41850")])
            .files("hwmon1", &[("name", "k10temp"), ("temp1_input", "53125")])
            .files("hwmon2", &[("name", "amdgpu"), ("temp1_input", "47000")])
            .files("hwmon3", &[("name", "amdgpu"), ("temp1_input", "61000")])
            .files("hwmon4", &[("name", "coretemp"), ("temp1_input", "99000")]);
        assert_eq!(temperatures_in(dir.path()), (Some(53.125), Some(61.0)));
        assert_eq!(temperatures_in(&dir.join("missing")), (None, None));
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
    fn reads_secure_boot_state() {
        let dir = TempDir::new();
        assert_eq!(secure_boot_in(dir.path()), None);
        dir.file("SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c", [6, 0, 0, 0, 1]);
        assert_eq!(secure_boot_in(dir.path()), Some(true));
        dir.file("SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c", [6, 0, 0, 0, 0]);
        assert_eq!(secure_boot_in(dir.path()), Some(false));
    }
}

use std::collections::HashMap;
use std::fs;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Temperature,
    Fan,
    Voltage,
    Power,
    Current,
}

impl Kind {
    const fn of(prefix: &str) -> Option<Kind> {
        match prefix.as_bytes() {
            b"temp" => Some(Kind::Temperature),
            b"fan" => Some(Kind::Fan),
            b"in" => Some(Kind::Voltage),
            b"power" => Some(Kind::Power),
            b"curr" => Some(Kind::Current),
            _ => None,
        }
    }

    const fn scale(self) -> f64 {
        match self {
            Kind::Temperature | Kind::Voltage | Kind::Current => 1_000.0,
            Kind::Fan => 1.0,
            Kind::Power => 1_000_000.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChipKind {
    Processor,
    Graphics,
    Storage,
    Memory,
    Network,
    Board,
    Battery,
    Other,
}

impl ChipKind {
    pub fn of(name: &str) -> ChipKind {
        let name = name.to_ascii_lowercase();
        let starts = |prefixes: &[&str]| prefixes.iter().any(|p| name.starts_with(p));
        if starts(&["k10temp", "coretemp", "zenpower", "cpu_thermal", "cpu-thermal", "via_cputemp"]) {
            ChipKind::Processor
        } else if starts(&["amdgpu", "radeon", "nouveau", "i915", "xe", "nvidia"]) {
            ChipKind::Graphics
        } else if starts(&["nvme", "drivetemp", "sata"]) {
            ChipKind::Storage
        } else if starts(&["spd5118", "jc42", "ee1004"]) {
            ChipKind::Memory
        } else if starts(&["iwlwifi", "mt7", "ath", "r8169", "igc", "e1000", "rtw", "bnxt", "mlx"]) {
            ChipKind::Network
        } else if starts(&["nct", "it8", "asus", "gigabyte", "dell", "thinkpad", "acpitz", "pch", "f71", "w83", "msi"]) {
            ChipKind::Board
        } else if name.contains("battery") || starts(&["bat", "hidpp"]) {
            ChipKind::Battery
        } else {
            ChipKind::Other
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub key: String,
    pub label: String,
    pub kind: Kind,
    pub value: f64,
    pub limit: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chip {
    pub id: String,
    pub name: String,
    pub kind: ChipKind,
    pub device: Option<String>,
    pub readings: Vec<Reading>,
}

pub fn read_chips(hwmon: &Path) -> Vec<Chip> {
    let Ok(entries) = fs::read_dir(hwmon) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort_by_key(|p| natural_key(&p.file_name().unwrap_or_default().to_string_lossy()));
    paths
        .into_iter()
        .filter_map(|path| {
            let dir = path.file_name()?.to_string_lossy().into_owned();
            let name = read(path.join("name")).unwrap_or_else(|| dir.clone());
            let device = fs::canonicalize(path.join("device")).ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
            let readings = readings(&path, &dir);
            (!readings.is_empty()).then(|| Chip { id: dir, kind: ChipKind::of(&name), name, device, readings })
        })
        .collect()
}

fn readings(path: &Path, dir: &str) -> Vec<Reading> {
    let Ok(entries) = fs::read_dir(path) else {
        return Vec::new();
    };
    let mut found: Vec<(Kind, u32, String)> = Vec::new();
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let Some((channel, suffix)) = file.split_once('_') else {
            continue;
        };
        if suffix != "input" && suffix != "average" {
            continue;
        }
        let split = channel.find(|c: char| c.is_ascii_digit()).unwrap_or(channel.len());
        let (prefix, number) = channel.split_at(split);
        let (Some(kind), Ok(number)) = (Kind::of(prefix), number.parse::<u32>()) else {
            continue;
        };
        if !found.iter().any(|(_, _, c)| c == channel) {
            found.push((kind, number, channel.to_string()));
        }
    }
    found.sort();
    found
        .into_iter()
        .filter_map(|(kind, _, channel)| {
            let raw = read(path.join(format!("{channel}_input"))).or_else(|| read(path.join(format!("{channel}_average"))))?;
            let value = raw.parse::<f64>().ok()? / kind.scale();
            let limit_files: &[&str] = match kind {
                Kind::Temperature => &["crit", "max"],
                Kind::Fan | Kind::Voltage | Kind::Current => &["max"],
                Kind::Power => &["cap", "max"],
            };
            let limit = limit_files
                .iter()
                .find_map(|suffix| read(path.join(format!("{channel}_{suffix}")))?.parse::<f64>().ok())
                .map(|v| v / kind.scale())
                .filter(|v| *v > 0.0);
            let label = read(path.join(format!("{channel}_label"))).unwrap_or_else(|| channel.clone());
            Some(Reading { key: format!("{dir}/{channel}"), label, kind, value, limit })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Battery {
    pub name: String,
    pub model: Option<String>,
    pub vendor: Option<String>,
    pub status: Option<String>,
    pub technology: Option<String>,
    pub percent: Option<f64>,
    pub energy_now: Option<f64>,
    pub energy_full: Option<f64>,
    pub energy_design: Option<f64>,
    pub power: Option<f64>,
    pub cycles: Option<u64>,
    pub system: bool,
}

impl Battery {
    pub fn health(&self) -> Option<f64> {
        let (full, design) = (self.energy_full?, self.energy_design?);
        (design > 0.0).then(|| (full / design).min(1.2))
    }
}

pub fn read_batteries(power_supply: &Path) -> (Vec<Battery>, Option<bool>) {
    let Ok(entries) = fs::read_dir(power_supply) else {
        return (Vec::new(), None);
    };
    let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    let mut batteries = Vec::new();
    let mut ac = None;
    for path in paths {
        let value = |file: &str| read(path.join(file));
        let number = |file: &str| value(file).and_then(|v| v.parse::<f64>().ok());
        match value("type").as_deref() {
            Some("Mains") => ac = Some(ac.unwrap_or(false) || value("online").as_deref() == Some("1")),
            Some("Battery") => {
                let volts = number("voltage_min_design").or_else(|| number("voltage_now")).map(|v| v / 1e6);
                let energy = |kind: &str| {
                    number(&format!("energy_{kind}")).map(|v| v / 1e6).or_else(|| Some(number(&format!("charge_{kind}"))? / 1e6 * volts?))
                };
                let power = number("power_now").map(|v| v / 1e6).or_else(|| {
                    let (current, voltage) = (number("current_now")?, number("voltage_now")?);
                    Some(current / 1e6 * voltage / 1e6)
                });
                batteries.push(Battery {
                    name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
                    model: value("model_name").filter(|v| !v.is_empty()),
                    vendor: value("manufacturer").filter(|v| !v.is_empty()),
                    status: value("status"),
                    technology: value("technology").filter(|t| t != "Unknown"),
                    percent: number("capacity").or_else(|| value("capacity_level").as_deref().and_then(level_percent)),
                    energy_now: energy("now"),
                    energy_full: energy("full"),
                    energy_design: energy("full_design"),
                    power: power.filter(|p| *p > 0.0),
                    cycles: value("cycle_count").and_then(|v| v.parse().ok()).filter(|c| *c > 0),
                    system: value("scope").as_deref() != Some("Device"),
                });
            }
            _ => {}
        }
    }
    (batteries, ac)
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Gpu {
    pub slot: String,
    pub busy: Option<f64>,
    pub vram_used: Option<f64>,
    pub vram_total: Option<f64>,
    pub core_mhz: Option<f64>,
    pub memory_mhz: Option<f64>,
    pub temperature: Option<f64>,
    pub power: Option<f64>,
}

pub fn read_gpus(drm: &Path) -> Vec<Gpu> {
    let Ok(entries) = fs::read_dir(drm) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().strip_prefix("card").is_some_and(|r| r.parse::<u32>().is_ok())))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let device = path.join("device");
            let slot = fs::canonicalize(&device).ok()?.file_name()?.to_string_lossy().into_owned();
            let number = |file: &str| read(device.join(file))?.parse::<f64>().ok();
            let gpu = Gpu {
                slot,
                busy: number("gpu_busy_percent").map(|v| v / 100.0),
                vram_used: number("mem_info_vram_used"),
                vram_total: number("mem_info_vram_total").filter(|v| *v > 0.0),
                core_mhz: read(device.join("pp_dpm_sclk")).as_deref().and_then(active_clock),
                memory_mhz: read(device.join("pp_dpm_mclk")).as_deref().and_then(active_clock),
                temperature: None,
                power: None,
            };
            (gpu.busy.is_some() || gpu.vram_total.is_some()).then_some(gpu)
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoreKind {
    Performance,
    Efficiency,
}

pub fn core_kinds(devices: &Path, cpus: &Path, count: usize) -> Vec<Option<CoreKind>> {
    let mut kinds = vec![None; count];
    let mut hybrid = false;
    for (dir, kind) in [("cpu_core", CoreKind::Performance), ("cpu_atom", CoreKind::Efficiency)] {
        for cpu in fs::read_to_string(devices.join(dir).join("cpus")).map(|s| cpu_list(&s)).unwrap_or_default() {
            if let Some(slot) = kinds.get_mut(cpu) {
                *slot = Some(kind);
                hybrid = true;
            }
        }
    }
    if hybrid {
        return kinds;
    }
    let capacities: Vec<Option<u32>> =
        (0..count).map(|i| fs::read_to_string(cpus.join(format!("cpu{i}/cpu_capacity"))).ok()?.trim().parse().ok()).collect();
    let max = capacities.iter().flatten().copied().max();
    if capacities.iter().flatten().any(|&c| Some(c) != max) {
        return capacities.iter().map(|c| c.map(|c| if Some(c) == max { CoreKind::Performance } else { CoreKind::Efficiency })).collect();
    }
    kinds
}

pub fn core_counts(kinds: &[Option<CoreKind>]) -> Option<(usize, usize)> {
    let count = |kind| kinds.iter().filter(|k| **k == Some(kind)).count();
    let (performance, efficiency) = (count(CoreKind::Performance), count(CoreKind::Efficiency));
    (performance > 0 && efficiency > 0).then_some((performance, efficiency))
}

fn cpu_list(text: &str) -> Vec<usize> {
    text.trim()
        .split(',')
        .filter(|p| !p.is_empty())
        .flat_map(|part| match part.split_once('-') {
            Some((a, b)) => match (a.parse::<usize>(), b.parse::<usize>()) {
                (Ok(a), Ok(b)) => (a..=b).collect(),
                _ => Vec::new(),
            },
            None => part.parse().into_iter().collect(),
        })
        .collect()
}

fn level_percent(level: &str) -> Option<f64> {
    match level {
        "Full" => Some(100.0),
        "High" => Some(80.0),
        "Normal" => Some(55.0),
        "Low" => Some(20.0),
        "Critical" => Some(5.0),
        _ => None,
    }
}

fn active_clock(table: &str) -> Option<f64> {
    let line = table.lines().find(|l| l.trim_end().ends_with('*'))?;
    let value = line.split_whitespace().find(|w| w.to_ascii_lowercase().ends_with("mhz"))?;
    value[..value.len() - 3].parse().ok()
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiskCounters {
    pub name: String,
    pub read: u64,
    pub written: u64,
}

pub fn parse_diskstats(text: &str) -> Vec<DiskCounters> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let name = *fields.get(2)?;
            if !is_whole_disk(name) {
                return None;
            }
            let sectors = |i: usize| fields.get(i).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) * 512;
            Some(DiskCounters { name: name.to_string(), read: sectors(5), written: sectors(9) })
        })
        .collect()
}

pub fn is_whole_disk(name: &str) -> bool {
    let tail_digits = |prefix: &str| name.strip_prefix(prefix).is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit()));
    let letters = |prefix: &str| name.strip_prefix(prefix).is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_lowercase()));
    if let Some(rest) = name.strip_prefix("nvme") {
        let mut parts = rest.split('n');
        let controller = parts.next().is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()));
        let namespace = parts.next().is_some_and(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()));
        return controller && namespace && parts.next().is_none();
    }
    letters("sd") || letters("vd") || letters("hd") || letters("xvd") || tail_digits("mmcblk")
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcessSample {
    pub pid: u32,
    pub name: String,
    pub ticks: u64,
    pub resident_pages: u64,
}

pub fn parse_stat(pid: u32, stat: &str, statm: &str) -> Option<ProcessSample> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let name = stat.get(open + 1..close)?.to_string();
    let fields: Vec<&str> = stat.get(close + 1..)?.split_whitespace().collect();
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    let pages: Vec<u64> = statm.split_whitespace().take(3).filter_map(|v| v.parse().ok()).collect();
    let resident_pages = match pages[..] {
        [_, resident, shared] => resident.saturating_sub(shared),
        [_, resident] => resident,
        _ => 0,
    };
    Some(ProcessSample { pid, name, ticks: utime + stime, resident_pages })
}

pub fn read_processes(proc: &Path) -> Vec<ProcessSample> {
    let Ok(entries) = fs::read_dir(proc) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_string_lossy().parse().ok()?;
            let stat = fs::read_to_string(entry.path().join("stat")).ok()?;
            let statm = fs::read_to_string(entry.path().join("statm")).unwrap_or_default();
            parse_stat(pid, &stat, &statm)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub cpu: f64,
    pub memory: f64,
}

pub fn process_usage(
    samples: &[ProcessSample],
    previous: &HashMap<u32, u64>,
    elapsed: f64,
    ticks_per_second: f64,
    page_size: f64,
    cpus: usize,
) -> Vec<Process> {
    let budget = (elapsed * ticks_per_second * cpus.max(1) as f64).max(f64::MIN_POSITIVE);
    samples
        .iter()
        .map(|s| {
            let delta = previous.get(&s.pid).map_or(0, |before| s.ticks.saturating_sub(*before));
            let cpu = if elapsed > 0.0 { (delta as f64 / budget).min(1.0) } else { 0.0 };
            Process { pid: s.pid, name: s.name.clone(), cpu, memory: s.resident_pages as f64 * page_size }
        })
        .collect()
}

fn read(path: impl AsRef<Path>) -> Option<String> {
    fs::read_to_string(path).ok().map(|s| s.trim().to_string())
}

fn natural_key(name: &str) -> (String, u64) {
    let split = name.find(|c: char| c.is_ascii_digit()).unwrap_or(name.len());
    (name[..split].to_string(), name[split..].parse().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn reads_hwmon_chips_with_scaled_values_and_limits() {
        let sys = TempDir::new();
        sys.files("hwmon/hwmon1", &[("name", "nvme"), ("temp1_input", "41850"), ("temp1_label", "Composite"), ("temp1_crit", "84850")]);
        sys.files(
            "hwmon/hwmon10",
            &[
                ("name", "amdgpu"),
                ("fan1_input", "1200"),
                ("fan1_max", "3300"),
                ("in0_input", "850"),
                ("in0_label", "vddgfx"),
                ("power1_average", "45000000"),
                ("power1_cap", "203000000"),
                ("temp2_input", "52000"),
                ("pwm1_max", "255"),
            ],
        );
        sys.files("hwmon/hwmon2", &[("name", "empty"), ("pwm1", "100")]);
        sys.dir("devices/pci0000:00/0000:03:00.0");
        sys.link("hwmon/hwmon10/device", "../../devices/pci0000:00/0000:03:00.0");

        let chips = read_chips(&sys.join("hwmon"));
        assert_eq!(chips.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["hwmon1", "hwmon10"]);
        let nvme = &chips[0];
        assert_eq!(nvme.kind, ChipKind::Storage);
        assert_eq!(
            nvme.readings,
            [Reading { key: "hwmon1/temp1".into(), label: "Composite".into(), kind: Kind::Temperature, value: 41.85, limit: Some(84.85) }]
        );
        let gpu = &chips[1];
        assert_eq!(gpu.kind, ChipKind::Graphics);
        assert_eq!(gpu.device.as_deref(), Some("0000:03:00.0"));
        let summary: Vec<(Kind, &str, f64, Option<f64>)> =
            gpu.readings.iter().map(|r| (r.kind, r.label.as_str(), r.value, r.limit)).collect();
        assert_eq!(
            summary,
            [
                (Kind::Temperature, "temp2", 52.0, None),
                (Kind::Fan, "fan1", 1200.0, Some(3300.0)),
                (Kind::Voltage, "vddgfx", 0.85, None),
                (Kind::Power, "power1", 45.0, Some(203.0)),
            ]
        );
        assert!(read_chips(&sys.join("missing")).is_empty());
    }

    #[test]
    fn classifies_sensor_chips() {
        let cases = [
            ("k10temp", ChipKind::Processor),
            ("coretemp", ChipKind::Processor),
            ("amdgpu", ChipKind::Graphics),
            ("nvme", ChipKind::Storage),
            ("spd5118", ChipKind::Memory),
            ("iwlwifi_1", ChipKind::Network),
            ("gigabyte_wmi", ChipKind::Board),
            ("nct6798", ChipKind::Board),
            ("hidpp_battery_0", ChipKind::Battery),
            ("mystery", ChipKind::Other),
        ];
        for (name, kind) in cases {
            assert_eq!(ChipKind::of(name), kind, "{name}");
        }
    }

    #[test]
    fn reads_batteries_and_adapters() {
        let sys = TempDir::new();
        sys.files(
            "ps/BAT0",
            &[
                ("type", "Battery"),
                ("status", "Discharging"),
                ("capacity", "80"),
                ("energy_now", "40000000"),
                ("energy_full", "50000000"),
                ("energy_full_design", "62500000"),
                ("power_now", "9500000"),
                ("cycle_count", "312"),
                ("model_name", "5B10W13930"),
                ("technology", "Li-poly"),
            ],
        );
        sys.files(
            "ps/BAT1",
            &[
                ("type", "Battery"),
                ("charge_full", "4000000"),
                ("charge_full_design", "5000000"),
                ("voltage_min_design", "11000000"),
                ("current_now", "1000000"),
                ("voltage_now", "12000000"),
                ("cycle_count", "0"),
            ],
        );
        sys.files("ps/hidpp_battery_0", &[("type", "Battery"), ("scope", "Device"), ("capacity_level", "Full"), ("technology", "Unknown")]);
        sys.files("ps/AC", &[("type", "Mains"), ("online", "1")]);

        let (batteries, ac) = read_batteries(&sys.join("ps"));
        assert_eq!(ac, Some(true));
        assert_eq!(batteries.len(), 3);
        let first = &batteries[0];
        assert_eq!((first.percent, first.cycles, first.power), (Some(80.0), Some(312), Some(9.5)));
        assert_eq!(first.health(), Some(0.8));
        assert!(first.system);
        let second = &batteries[1];
        assert_eq!(second.energy_full, Some(44.0));
        assert_eq!(second.health(), Some(0.8));
        assert_eq!(second.power, Some(12.0));
        assert_eq!(second.cycles, None);
        let mouse = &batteries[2];
        assert!(!mouse.system);
        assert_eq!((mouse.percent, mouse.technology.clone(), mouse.health()), (Some(100.0), None, None));
        assert_eq!(level_percent("Unknown"), None);
    }

    #[test]
    fn reads_gpu_load_memory_and_clocks() {
        let sys = TempDir::new();
        sys.files(
            "devices/0000:03:00.0",
            &[
                ("gpu_busy_percent", "37"),
                ("mem_info_vram_used", "1073741824"),
                ("mem_info_vram_total", "17179869184"),
                ("pp_dpm_sclk", "0: 500Mhz\n1: 2321Mhz *\n2: 2575Mhz\n"),
                ("pp_dpm_mclk", "0: 96Mhz\n3: 1000Mhz *\n"),
            ],
        );
        sys.dir("devices/0000:00:02.0");
        sys.link("drm/card1/device", "../../devices/0000:03:00.0");
        sys.link("drm/card0/device", "../../devices/0000:00:02.0");
        sys.dir("drm/card1-DP-1");
        let gpus = read_gpus(&sys.join("drm"));
        assert_eq!(
            gpus,
            [Gpu {
                slot: "0000:03:00.0".into(),
                busy: Some(0.37),
                vram_used: Some(1_073_741_824.0),
                vram_total: Some(17_179_869_184.0),
                core_mhz: Some(2321.0),
                memory_mhz: Some(1000.0),
                temperature: None,
                power: None,
            }]
        );
        assert_eq!(active_clock("0: 400Mhz\n"), None);
    }

    #[test]
    fn parses_disk_counters_for_whole_disks() {
        let text = " 259 0 nvme0n1 547687 30420 86197624 593411 4201563 90693 503139730 23918260 0\n\
                     259 1 nvme0n1p1 361 962 8934 99 2 0 2 2 0\n\
                     8 0 sda 10 0 20 0 5 0 40 0 0\n\
                     8 1 sda1 1 0 2 0 1 0 4 0 0\n\
                     251 0 zram0 1 0 2 0 3 0 4 0 0\n\
                     7 0 loop0 1 0 2 0 3 0 4 0 0\n\
                     179 0 mmcblk0 1 0 8 0 1 0 16 0 0\n\
                     179 1 mmcblk0p1 1 0 8 0 1 0 16 0 0\n";
        let disks = parse_diskstats(text);
        assert_eq!(disks.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["nvme0n1", "sda", "mmcblk0"]);
        assert_eq!((disks[0].read, disks[0].written), (86_197_624 * 512, 503_139_730 * 512));
        assert_eq!((disks[1].read, disks[1].written), (20 * 512, 40 * 512));
        assert!(!is_whole_disk("nvme0"));
        assert!(!is_whole_disk("nvme0n1p2"));
        assert!(is_whole_disk("vda"));
    }

    #[test]
    fn computes_process_cpu_and_memory() {
        let stat = "1234 (Web Content (x)) S 1 2 3 4 5 6 7 8 9 10 150 50 0 0 20 0 30";
        let sample = parse_stat(1234, stat, "50000 2600 100 1 0 300 0").expect("parsed");
        assert_eq!(sample, ProcessSample { pid: 1234, name: "Web Content (x)".into(), ticks: 200, resident_pages: 2500 });
        assert_eq!(parse_stat(1, "garbage", ""), None);

        let previous = HashMap::from([(1234, 100)]);
        let usage = process_usage(std::slice::from_ref(&sample), &previous, 1.0, 100.0, 4096.0, 4);
        assert_eq!(usage[0].cpu, 0.25);
        assert_eq!(usage[0].memory, 2500.0 * 4096.0);
        assert_eq!(process_usage(&[sample], &HashMap::new(), 1.0, 100.0, 4096.0, 4)[0].cpu, 0.0);

        let procfs = TempDir::new();
        procfs.file("42/stat", "42 (bash) S 1 1 1 0 -1 0 0 0 0 0 7 3 0 0 20 0 1").file("42/statm", "100 20");
        procfs.file("self/stat", "x");
        procfs.file("43/statm", "1 1");
        let processes = read_processes(procfs.path());
        assert_eq!(processes, [ProcessSample { pid: 42, name: "bash".into(), ticks: 10, resident_pages: 20 }]);
    }

    #[test]
    fn reads_hybrid_core_kinds() {
        let sys = TempDir::new();
        sys.file("devices/cpu_core/cpus", "0-3,8\n").file("devices/cpu_atom/cpus", "4-7\n");
        let p = Some(CoreKind::Performance);
        let e = Some(CoreKind::Efficiency);
        let kinds = core_kinds(&sys.join("devices"), &sys.join("cpu"), 9);
        assert_eq!(kinds, vec![p, p, p, p, e, e, e, e, p]);
        assert_eq!(core_counts(&kinds), Some((5, 4)));
    }

    #[test]
    fn reads_big_little_capacities() {
        let sys = TempDir::new();
        for (i, capacity) in ["446", "446", "1024", "1024"].iter().enumerate() {
            sys.file(&format!("cpu/cpu{i}/cpu_capacity"), capacity);
        }
        let kinds = core_kinds(&sys.join("devices"), &sys.join("cpu"), 4);
        assert_eq!(core_counts(&kinds), Some((2, 2)));
        assert_eq!(kinds[0], Some(CoreKind::Efficiency));
        let uniform = TempDir::new();
        uniform.file("cpu/cpu0/cpu_capacity", "1024").file("cpu/cpu1/cpu_capacity", "1024");
        assert_eq!(core_kinds(&uniform.join("devices"), &uniform.join("cpu"), 2), vec![None, None]);
        assert_eq!(core_counts(&[None, None]), None);
    }
}

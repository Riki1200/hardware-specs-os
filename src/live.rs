use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::monitor::{self, Battery, Chip, CoreKind, DiskCounters, Gpu, Kind, Process};
use crate::platform::{self, CpuTimes, InterfaceCounters, MemoryInfo};

pub const HISTORY: usize = 90;
pub const LONG_HISTORY: usize = 180;
pub const LONG_STEP: Duration = Duration::from_secs(10);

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
        let host = platform::host();
        let mut live = Live {
            hostname: host.hostname,
            kernel: host.kernel,
            os: host.os,
            arch: std::env::consts::ARCH.into(),
            desktop: host.desktop,
            disks: platform::mounted_disks(),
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
        self.disks = platform::mounted_disks();
    }

    pub fn sample(&mut self) {
        let now = Instant::now();
        let elapsed = self.previous_sample.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        self.previous_sample = Some(now);
        self.sample_cpu(platform::cpu_times());
        self.sample_memory(platform::memory());
        self.sample_traffic(platform::interfaces(), elapsed);
        self.frequencies_mhz = platform::frequencies();
        self.uptime_seconds = platform::uptime();
        self.load = platform::load();
        let chips = platform::chips();
        (self.cpu_temperature, self.gpu_temperature) = platform::temperatures(&chips);
        self.sample_sensors(chips, now);
        (self.batteries, self.on_ac) = platform::batteries();
        let mut gpus = platform::gpus();
        for gpu in crate::nvidia::read_gpus() {
            if !gpus.iter().any(|g| g.slot == gpu.slot) {
                gpus.push(gpu);
            }
        }
        if self.gpu_temperature.is_none() {
            self.gpu_temperature = gpus.iter().filter_map(|g| g.temperature).map(|t| t as f32).reduce(f32::max);
        }
        self.sample_gpus(gpus);
        self.sample_disk_io(platform::disk_counters(), elapsed);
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

    fn sample_disk_io(&mut self, counters: Vec<DiskCounters>, elapsed: f64) {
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
        let samples = platform::processes();
        let elapsed = self.previous_process_sample.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        let units = platform::process_units();
        self.processes =
            monitor::process_usage(&samples, &self.previous_ticks, elapsed, units.ticks_per_second, units.page_size, self.cores.len());
        self.previous_ticks = samples.iter().map(|s| (s.pid, s.ticks)).collect();
        self.previous_process_sample = Some(now);
    }

    fn sample_cpu(&mut self, times: Vec<CpuTimes>) {
        if self.previous_cpu.len() == times.len() {
            let usage = cpu_usage(&times, &self.previous_cpu);
            if let Some((total, cores)) = usage.split_first() {
                self.cpu = *total;
                self.cores = cores.to_vec();
            }
            if self.core_kinds.len() != self.cores.len() {
                self.core_kinds = platform::core_kinds(self.cores.len());
            }
            push(&mut self.cpu_history, self.cpu);
        }
        self.previous_cpu = times;
    }

    fn sample_memory(&mut self, memory: MemoryInfo) {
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

    fn sample_traffic(&mut self, counters: Vec<InterfaceCounters>, elapsed: f64) {
        for counter in counters {
            self.traffic.entry(counter.name).or_default().update(counter.rx, counter.tx, elapsed);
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

fn push(history: &mut Vec<f32>, value: f32) {
    push_limited(history, value, HISTORY);
}

fn push_limited(history: &mut Vec<f32>, value: f32, limit: usize) {
    if history.len() >= limit {
        history.drain(..=history.len() - limit);
    }
    history.push(value);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(values: &[(u64, u64)]) -> Vec<CpuTimes> {
        values.iter().map(|&(idle, total)| CpuTimes { idle, total }).collect()
    }

    #[test]
    fn computes_cpu_usage_between_samples() {
        let before = times(&[(800, 1000), (400, 500), (400, 500)]);
        let after = times(&[(1000, 1400), (400, 700), (600, 700)]);
        assert_eq!(cpu_usage(&after, &before), [0.5, 1.0, 0.0]);
        assert_eq!(cpu_usage(&before, &before), [0.0, 0.0, 0.0]);
    }

    #[test]
    fn samples_cpu_history_from_the_second_reading() {
        let mut live = Live::default();
        live.sample_cpu(times(&[(800, 1000), (400, 500), (400, 500)]));
        assert!(live.cpu_history.is_empty());
        live.sample_cpu(times(&[(1000, 1400), (400, 700), (600, 700)]));
        assert_eq!((live.cpu, live.cores.as_slice(), live.cpu_history.as_slice()), (0.5, &[1.0, 0.0][..], &[0.5][..]));
    }

    #[test]
    fn tracks_memory_usage() {
        let memory = MemoryInfo { total: 32e9, used: 16e9, free: 1e9, swap_total: 8e9, swap_used: 2e9 };
        let mut live = Live::default();
        live.sample_memory(memory);
        assert_eq!(live.memory_fraction(), 0.5);
        assert_eq!(live.memory_cache(), 15e9);
        assert_eq!(live.memory_history, [0.5]);
        live.sample_memory(MemoryInfo::default());
        assert_eq!(live.memory_history, [0.5]);
        assert_eq!(live.memory_fraction(), 0.0);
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

        let counter = |rx| vec![InterfaceCounters { name: "enp1s0".into(), rx, tx: 2048 }];
        let mut live = Live::default();
        live.sample_traffic(counter(4096), 0.0);
        live.sample_traffic(counter(8192), 1.0);
        assert_eq!(live.traffic.len(), 1);
        assert_eq!(live.traffic["enp1s0"].rx_rate, 4096.0);
        assert_eq!(live.traffic["enp1s0"].tx_rate, 0.0);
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

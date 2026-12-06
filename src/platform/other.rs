use super::{Boot, CpuTimes, Host, InterfaceCounters, MemoryInfo, ProcessUnits, Processor};
use crate::live::Disk;
use crate::model::Node;
use crate::monitor::{Battery, Chip, CoreKind, DiskCounters, Gpu, ProcessSample};

#[cfg(unix)]
pub use super::unix::local_time;

#[cfg(not(unix))]
pub fn local_time(_seconds: i64) -> Option<(i32, u32, u32, u32, u32)> {
    None
}

pub fn host() -> Host {
    Host { os: std::env::consts::OS.to_string(), ..Host::default() }
}

pub fn cpu_times() -> Vec<CpuTimes> {
    Vec::new()
}

pub fn memory() -> MemoryInfo {
    MemoryInfo::default()
}

pub fn frequencies() -> Vec<f32> {
    Vec::new()
}

pub fn uptime() -> u64 {
    0
}

pub fn load() -> [f32; 3] {
    [0.0; 3]
}

pub fn interfaces() -> Vec<InterfaceCounters> {
    Vec::new()
}

pub fn mounted_disks() -> Vec<Disk> {
    Vec::new()
}

pub fn disk_counters() -> Vec<DiskCounters> {
    Vec::new()
}

pub fn processes() -> Vec<ProcessSample> {
    Vec::new()
}

pub fn process_units() -> ProcessUnits {
    ProcessUnits { ticks_per_second: 100.0, page_size: 4096.0 }
}

pub fn chips() -> Vec<Chip> {
    Vec::new()
}

pub fn temperatures(_chips: &[Chip]) -> (Option<f32>, Option<f32>) {
    (None, None)
}

pub fn batteries() -> (Vec<Battery>, Option<bool>) {
    (Vec::new(), None)
}

pub fn gpus() -> Vec<Gpu> {
    Vec::new()
}

pub fn core_kinds(count: usize) -> Vec<Option<CoreKind>> {
    vec![None; count]
}

pub fn processor() -> Option<Processor> {
    Some(Processor { threads: std::thread::available_parallelism().map_or(1, usize::from), ..Processor::default() })
}

pub fn devices() -> Vec<Node> {
    Vec::new()
}

pub fn smbios_table() -> Option<Vec<u8>> {
    None
}

pub fn boot() -> Boot {
    Boot::default()
}

pub fn attach_console() {}

pub fn drive_logs() -> Vec<(String, Vec<u8>)> {
    Vec::new()
}

pub fn memory_banks() -> Vec<crate::model::Node> {
    Vec::new()
}

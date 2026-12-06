#![allow(deprecated)]

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_void};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{Boot, Cache, CpuTimes, Host, InterfaceCounters, MemoryInfo, ProcessUnits, Processor};
use crate::live::Disk;
use crate::model::Node;
use crate::monitor::{Battery, Chip, CoreKind, DiskCounters, Gpu, ProcessSample};

pub use super::unix::local_time;

const BATTERY_REFRESH: Duration = Duration::from_secs(30);
const PROFILER_TYPES: [&str; 5] = ["SPDisplaysDataType", "SPStorageDataType", "SPNetworkDataType", "SPAudioDataType", "SPUSBDataType"];

fn sysctl_raw(name: &str) -> Option<Vec<u8>> {
    let name = CString::new(name).ok()?;
    let mut size = 0usize;
    if unsafe { libc::sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut size, std::ptr::null_mut(), 0) } != 0 || size == 0 {
        return None;
    }
    let mut buffer = vec![0u8; size];
    if unsafe { libc::sysctlbyname(name.as_ptr(), buffer.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    buffer.truncate(size);
    Some(buffer)
}

fn sysctl_string(name: &str) -> Option<String> {
    let bytes = sysctl_raw(name)?;
    let text = CStr::from_bytes_until_nul(&bytes).ok()?.to_string_lossy().trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn sysctl_number(name: &str) -> Option<u64> {
    let bytes = sysctl_raw(name)?;
    match bytes.len() {
        4 => Some(u64::from(u32::from_ne_bytes(bytes.try_into().ok()?))),
        8 => Some(u64::from_ne_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

fn sysctl_value<T: Copy>(name: &str) -> Option<T> {
    let bytes = sysctl_raw(name)?;
    (bytes.len() >= size_of::<T>()).then(|| unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<T>()) })
}

fn output(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

pub fn host() -> Host {
    let version = sysctl_string("kern.osproductversion");
    Host {
        hostname: sysctl_string("kern.hostname").unwrap_or_default(),
        kernel: sysctl_string("kern.osrelease").unwrap_or_default(),
        os: version.map_or_else(|| "macOS".to_string(), |v| format!("macOS {v}")),
        desktop: "Aqua".to_string(),
    }
}

pub fn cpu_times() -> Vec<CpuTimes> {
    let mut count: libc::natural_t = 0;
    let mut info: libc::processor_info_array_t = std::ptr::null_mut();
    let mut info_count: libc::mach_msg_type_number_t = 0;
    let status =
        unsafe { libc::host_processor_info(libc::mach_host_self(), libc::PROCESSOR_CPU_LOAD_INFO, &mut count, &mut info, &mut info_count) };
    if status != libc::KERN_SUCCESS || info.is_null() {
        return Vec::new();
    }
    let states = libc::CPU_STATE_MAX as usize;
    let ticks = unsafe { std::slice::from_raw_parts(info, count as usize * states) };
    let cores: Vec<CpuTimes> = ticks
        .chunks_exact(states)
        .map(|cpu| {
            let value = |state: i32| u64::from(cpu[state as usize] as u32);
            let idle = value(libc::CPU_STATE_IDLE);
            CpuTimes { idle, total: idle + value(libc::CPU_STATE_USER) + value(libc::CPU_STATE_SYSTEM) + value(libc::CPU_STATE_NICE) }
        })
        .collect();
    unsafe {
        libc::vm_deallocate(libc::mach_task_self(), info as libc::vm_address_t, (info_count as usize * size_of::<libc::integer_t>()) as _);
    }
    let total = cores.iter().fold(CpuTimes::default(), |sum, c| CpuTimes { idle: sum.idle + c.idle, total: sum.total + c.total });
    std::iter::once(total).chain(cores).collect()
}

pub fn memory() -> MemoryInfo {
    let total = sysctl_number("hw.memsize").unwrap_or(0) as f64;
    let page = super::unix::page_size();
    let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
    let mut count = libc::HOST_VM_INFO64_COUNT;
    let status = unsafe { libc::host_statistics64(libc::mach_host_self(), libc::HOST_VM_INFO64, (&raw mut stats).cast(), &mut count) };
    let (used, free) = if status == libc::KERN_SUCCESS {
        let pages = |n: u32| f64::from(n) * page;
        (pages(stats.active_count) + pages(stats.wire_count) + pages(stats.compressor_page_count), pages(stats.free_count))
    } else {
        (0.0, 0.0)
    };
    let swap: Option<libc::xsw_usage> = sysctl_value("vm.swapusage");
    MemoryInfo {
        total,
        used: used.min(total),
        free,
        swap_total: swap.map_or(0.0, |s| s.xsu_total as f64),
        swap_used: swap.map_or(0.0, |s| s.xsu_used as f64),
    }
}

pub fn frequencies() -> Vec<f32> {
    let threads = sysctl_number("hw.logicalcpu").unwrap_or(0) as usize;
    sysctl_number("hw.cpufrequency").map(|hz| vec![hz as f32 / 1e6; threads]).unwrap_or_default()
}

pub fn uptime() -> u64 {
    let boot: Option<libc::timeval> = sysctl_value("kern.boottime");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    boot.map_or(0, |b| now.saturating_sub(b.tv_sec as u64))
}

pub fn load() -> [f32; 3] {
    let mut values = [0f64; 3];
    if unsafe { libc::getloadavg(values.as_mut_ptr(), 3) } != 3 {
        return [0.0; 3];
    }
    values.map(|v| v as f32)
}

pub fn interfaces() -> Vec<InterfaceCounters> {
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    if unsafe { libc::getifaddrs(&mut list) } != 0 {
        return Vec::new();
    }
    let mut counters = Vec::new();
    let mut cursor = list;
    while let Some(entry) = unsafe { cursor.as_ref() } {
        cursor = entry.ifa_next;
        if entry.ifa_addr.is_null() || entry.ifa_data.is_null() || entry.ifa_name.is_null() {
            continue;
        }
        if i32::from(unsafe { (*entry.ifa_addr).sa_family }) != libc::AF_LINK {
            continue;
        }
        let name = unsafe { CStr::from_ptr(entry.ifa_name) }.to_string_lossy().into_owned();
        if !name.starts_with("en") {
            continue;
        }
        let data = unsafe { &*entry.ifa_data.cast::<libc::if_data>() };
        let (rx, tx) = widen(&name, data.ifi_ibytes, data.ifi_obytes);
        counters.push(InterfaceCounters { name, rx, tx });
    }
    unsafe { libc::freeifaddrs(list) };
    counters.sort_by(|a, b| a.name.cmp(&b.name));
    counters
}

fn widen(name: &str, rx: u32, tx: u32) -> (u64, u64) {
    type Totals = HashMap<String, ([u32; 2], [u64; 2])>;
    static TOTALS: Mutex<Option<Totals>> = Mutex::new(None);
    let mut totals = TOTALS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = totals.get_or_insert_with(HashMap::new).entry(name.to_string()).or_insert(([rx, tx], [u64::from(rx), u64::from(tx)]));
    for (i, now) in [rx, tx].into_iter().enumerate() {
        entry.1[i] += u64::from(now.wrapping_sub(entry.0[i]));
        entry.0[i] = now;
    }
    (entry.1[0], entry.1[1])
}

fn c_text(chars: &[libc::c_char]) -> String {
    let bytes: Vec<u8> = chars.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn mounted_disks() -> Vec<Disk> {
    let mut mounts: *mut libc::statfs = std::ptr::null_mut();
    let count = unsafe { libc::getmntinfo(&mut mounts, libc::MNT_NOWAIT) };
    if count <= 0 || mounts.is_null() {
        return Vec::new();
    }
    let entries = unsafe { std::slice::from_raw_parts(mounts, count as usize) };
    entries
        .iter()
        .filter(|m| m.f_flags & libc::MNT_LOCAL as u32 != 0)
        .filter_map(|m| {
            let mount = c_text(&m.f_mntonname);
            let hidden = mount.starts_with("/System/Volumes/") && mount != "/System/Volumes/Data";
            let size = m.f_blocks as f64 * f64::from(m.f_bsize);
            let used = (m.f_blocks.saturating_sub(m.f_bfree)) as f64 * f64::from(m.f_bsize);
            (!hidden && size > 0.0).then(|| Disk { mount, source: c_text(&m.f_mntfromname), size, used })
        })
        .collect()
}

pub fn disk_counters() -> Vec<DiskCounters> {
    super::macos_iokit::disk_counters()
}

fn timebase() -> f64 {
    let mut info = libc::mach_timebase_info { numer: 0, denom: 0 };
    if unsafe { libc::mach_timebase_info(&mut info) } != 0 || info.denom == 0 {
        return 1.0;
    }
    f64::from(info.numer) / f64::from(info.denom)
}

pub fn processes() -> Vec<ProcessSample> {
    let capacity = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) }.max(0) as usize + 64;
    let mut pids = vec![0 as libc::c_int; capacity];
    let filled = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), (capacity * size_of::<libc::c_int>()) as libc::c_int) };
    pids.truncate(filled.max(0) as usize);
    let scale = timebase();
    let page = super::unix::page_size();
    pids.into_iter()
        .filter(|&pid| pid > 0)
        .filter_map(|pid| {
            let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
            let size = size_of::<libc::proc_taskinfo>() as libc::c_int;
            if unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTASKINFO, 0, (&raw mut info).cast::<c_void>(), size) } != size {
                return None;
            }
            let mut name = [0u8; 256];
            let length = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), name.len() as u32) }.max(0) as usize;
            let name = String::from_utf8_lossy(&name[..length.min(name.len())]).into_owned();
            let nanos = (info.pti_total_user + info.pti_total_system) as f64 * scale;
            Some(ProcessSample {
                pid: pid as u32,
                name: if name.is_empty() { pid.to_string() } else { name },
                ticks: nanos as u64,
                resident_pages: (info.pti_resident_size as f64 / page) as u64,
            })
        })
        .collect()
}

pub fn process_units() -> ProcessUnits {
    ProcessUnits { ticks_per_second: 1e9, page_size: super::unix::page_size() }
}

pub fn chips() -> Vec<Chip> {
    super::macos_iokit::chips()
}

pub fn temperatures(chips: &[Chip]) -> (Option<f32>, Option<f32>) {
    super::macos_iokit::temperatures(chips)
}

pub fn batteries() -> (Vec<Battery>, Option<bool>) {
    type Cached = Option<(Instant, (Vec<Battery>, Option<bool>))>;
    static CACHE: Mutex<Cached> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((time, value)) = cache.as_ref()
        && time.elapsed() < BATTERY_REFRESH
    {
        return value.clone();
    }
    let value = output("pmset", &["-g", "batt"]).map(|t| super::profiler::parse_pmset(&t)).unwrap_or_default();
    *cache = Some((Instant::now(), value.clone()));
    value
}

pub fn gpus() -> Vec<Gpu> {
    Vec::new()
}

pub fn core_kinds(count: usize) -> Vec<Option<CoreKind>> {
    let levels = sysctl_number("hw.nperflevels").unwrap_or(1);
    if levels < 2 {
        return vec![None; count];
    }
    let performance = sysctl_number("hw.perflevel0.logicalcpu").unwrap_or(0) as usize;
    let efficiency = sysctl_number("hw.perflevel1.logicalcpu").unwrap_or(0) as usize;
    if performance + efficiency != count {
        return vec![None; count];
    }
    std::iter::repeat_n(Some(CoreKind::Efficiency), efficiency)
        .chain(std::iter::repeat_n(Some(CoreKind::Performance), performance))
        .collect()
}

pub fn processor() -> Option<Processor> {
    let cores = sysctl_number("hw.physicalcpu").unwrap_or(0) as usize;
    let cache = |name: &str, level: u8, kind: &'static str, instances: usize| {
        sysctl_number(name).filter(|&s| s > 0).map(|size| Cache { level, kind, size, instances })
    };
    let caches = [
        cache("hw.l1dcachesize", 1, "Data", cores),
        cache("hw.l1icachesize", 1, "Instruction", cores),
        cache("hw.l2cachesize", 2, "Unified", 1),
        cache("hw.l3cachesize", 3, "Unified", 1),
    ];
    Some(Processor {
        name: sysctl_string("machdep.cpu.brand_string"),
        vendor: cfg!(target_arch = "aarch64").then(|| "Apple".to_string()),
        cores,
        threads: sysctl_number("hw.logicalcpu").unwrap_or(0) as usize,
        mhz: sysctl_number("hw.cpufrequency").map(|hz| hz as f64 / 1e6),
        max_mhz: sysctl_number("hw.cpufrequency_max").map(|hz| hz as f64 / 1e6),
        caches: caches.into_iter().flatten().collect(),
    })
}

pub fn devices() -> Vec<Node> {
    let mut args = vec!["-json", "-detailLevel", "mini"];
    args.extend(PROFILER_TYPES);
    let mut nodes: Vec<Node> = machine_node().into_iter().collect();
    if let Some(value) = output("system_profiler", &args).and_then(|t| serde_json::from_str(&t).ok()) {
        nodes.extend(super::profiler::nodes(&value));
    }
    nodes
}

fn machine_node() -> Option<Node> {
    let model = sysctl_string("hw.model")?;
    let mut node = Node::new(crate::model::Class::Generic, "machine");
    node.description = Some("Mac model".into());
    node.vendor = Some("Apple".into());
    node.product = Some(model);
    node.serial = output("ioreg", &["-rd1", "-c", "IOPlatformExpertDevice"])
        .and_then(|t| t.lines().find(|l| l.contains("IOPlatformSerialNumber")).and_then(|l| l.split('"').nth(3)).map(str::to_string));
    Some(node)
}

pub fn memory_banks() -> Vec<Node> {
    output("system_profiler", &["-json", "SPMemoryDataType"])
        .and_then(|t| serde_json::from_str(&t).ok())
        .map(|v| super::profiler::memory_banks(&v))
        .unwrap_or_default()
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

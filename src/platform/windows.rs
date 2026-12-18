use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DICS_FLAG_GLOBAL, DIGCF_ALLCLASSES, DIGCF_PRESENT, DIREG_DEV, SP_DEVINFO_DATA, SPDRP_CLASS, SPDRP_DEVICEDESC, SPDRP_FRIENDLYNAME,
    SPDRP_LOCATION_INFORMATION, SPDRP_MFG, SPDRP_SERVICE, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDeviceRegistryPropertyW, SetupDiOpenDevRegKey,
};
use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, GetLastError, INVALID_HANDLE_VALUE, SYSTEMTIME};
use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, GetCompressedFileSizeW, GetDiskFreeSpaceExW, GetDriveTypeW, GetFileInformationByHandle,
    GetLogicalDriveStringsW, GetVolumeInformationW, INVALID_FILE_SIZE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA, PdhAddEnglishCounterW, PdhCollectQueryData,
    PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows_sys::Win32::System::Power::{CallNtPowerInformation, GetSystemPowerStatus, ProcessorInformation, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW, RegQueryValueExW,
};
use windows_sys::Win32::System::SystemInformation::{
    GetFirmwareType, GetLogicalProcessorInformationEx, GetSystemFirmwareTable, GetSystemInfo, GetTickCount64, GlobalMemoryStatusEx,
    MEMORYSTATUSEX, RelationCache, RelationProcessorCore, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

use super::{Boot, Cache, CpuTimes, Host, InterfaceCounters, MemoryInfo, ProcessUnits, Processor};
use crate::live::Disk;
use crate::model::{Class, Node};
use crate::monitor::{Battery, Chip, ChipKind, CoreKind, DiskCounters, Gpu, Kind, ProcessSample, Reading};

const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const CENTRAL_PROCESSOR: &str = r"HARDWARE\DESCRIPTION\System\CentralProcessor\0";
const SECURE_BOOT: &str = r"SYSTEM\CurrentControlSet\Control\SecureBoot\State";
const SMBIOS_PROVIDER: u32 = u32::from_be_bytes(*b"RSMB");
const SMBIOS_HEADER: usize = 8;
const PROCESSOR_PERFORMANCE: i32 = 8;
const UNIX_EPOCH_SECONDS: i64 = 11_644_473_600;
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_WIRELESS: u32 = 71;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
const FIRMWARE_BIOS: i32 = 1;
const FIRMWARE_UEFI: i32 = 2;
const NO_BATTERY: u8 = 128;
const CHARGING: u8 = 8;
const UNKNOWN: u8 = 255;
const THERMAL_COUNTER: &str = r"\Thermal Zone Information(*)\Temperature";
const KELVIN: f64 = 273.15;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: i32, buffer: *mut c_void, length: u32, returned: *mut u32) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPerformance {
    idle: i64,
    kernel: i64,
    user: i64,
    dpc: i64,
    interrupt: i64,
    interrupts: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorPower {
    number: u32,
    max_mhz: u32,
    current_mhz: u32,
    limit_mhz: u32,
    max_idle: u32,
    current_idle: u32,
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn from_wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end]).trim().to_string()
}

fn registry_string(key: &str, value: &str) -> Option<String> {
    registry_string_in(HKEY_LOCAL_MACHINE, key, value)
}

fn registry_string_in(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (key, value) = (wide(key), wide(value));
    let mut size = 0u32;
    if unsafe { RegGetValueW(root, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size) } != 0 {
        return None;
    }
    let mut buffer = vec![0u16; size as usize / 2 + 1];
    let status =
        unsafe { RegGetValueW(root, key.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, null_mut(), buffer.as_mut_ptr().cast(), &mut size) };
    let text = from_wide(&buffer);
    (status == 0 && !text.is_empty()).then_some(text)
}

fn registry_dword(key: &str, value: &str) -> Option<u32> {
    registry_dword_in(HKEY_LOCAL_MACHINE, key, value)
}

fn registry_dword_in(root: HKEY, key: &str, value: &str) -> Option<u32> {
    let (key, value) = (wide(key), wide(value));
    let mut data = 0u32;
    let mut size = size_of::<u32>() as u32;
    let status =
        unsafe { RegGetValueW(root, key.as_ptr(), value.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&raw mut data).cast(), &mut size) };
    (status == 0).then_some(data)
}

fn registry_subkeys(root: HKEY, key: &str) -> Vec<String> {
    let key = wide(key);
    let mut handle: HKEY = null_mut();
    if unsafe { RegOpenKeyExW(root, key.as_ptr(), 0, KEY_READ, &mut handle) } != 0 {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut name = [0u16; 256];
    for index in 0.. {
        let mut length = name.len() as u32;
        let status =
            unsafe { RegEnumKeyExW(handle, index, name.as_mut_ptr(), &mut length, null_mut(), null_mut(), null_mut(), null_mut()) };
        if status != 0 {
            break;
        }
        names.push(String::from_utf16_lossy(&name[..length as usize]));
    }
    unsafe { RegCloseKey(handle) };
    names
}

fn wide_path(path: &std::path::Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub fn disk_space(path: &str) -> Option<(f64, f64)> {
    let path = wide(path);
    let (mut available, mut total, mut free) = (0u64, 0u64, 0u64);
    if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, &mut total, &mut free) } == 0 || total == 0 {
        return None;
    }
    Some((total as f64, total.saturating_sub(free) as f64))
}

pub fn compressed_size(path: &std::path::Path) -> Option<u64> {
    let name = wide_path(path);
    let mut high = 0u32;
    let low = unsafe { GetCompressedFileSizeW(name.as_ptr(), &mut high) };
    if low == INVALID_FILE_SIZE && unsafe { GetLastError() } != 0 {
        return None;
    }
    Some((u64::from(high) << 32) | u64::from(low))
}

pub fn link_count(path: &std::path::Path) -> Option<u32> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    let file = std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    (unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } != 0).then_some(info.nNumberOfLinks)
}

const SHELL_FOLDERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";

pub fn known_folders() -> Vec<(String, std::path::PathBuf)> {
    [
        ("DESKTOP", "Desktop"),
        ("DOCUMENTS", "Personal"),
        ("DOWNLOAD", "{374DE290-123F-4565-9164-39C4925E467B}"),
        ("MUSIC", "My Music"),
        ("PICTURES", "My Pictures"),
        ("VIDEOS", "My Video"),
    ]
    .into_iter()
    .filter_map(|(key, value)| Some((key.to_string(), registry_string_in(HKEY_CURRENT_USER, SHELL_FOLDERS, value)?.into())))
    .collect()
}

const UNINSTALL: [(bool, &str); 3] = [
    (false, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    (false, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    (true, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
];

pub fn installed_apps() -> Vec<(String, u64, Option<std::path::PathBuf>)> {
    let mut apps = Vec::new();
    for (user, key) in UNINSTALL {
        let root = if user { HKEY_CURRENT_USER } else { HKEY_LOCAL_MACHINE };
        for sub in registry_subkeys(root, key) {
            let path = format!(r"{key}\{sub}");
            let Some(name) = registry_string_in(root, &path, "DisplayName") else {
                continue;
            };
            let release = registry_string_in(root, &path, "ReleaseType").unwrap_or_default();
            if registry_dword_in(root, &path, "SystemComponent") == Some(1)
                || registry_string_in(root, &path, "ParentKeyName").is_some()
                || release.contains("Update")
                || release == "Hotfix"
            {
                continue;
            }
            let bytes = u64::from(registry_dword_in(root, &path, "EstimatedSize").unwrap_or(0)) * 1024;
            let location = registry_string_in(root, &path, "InstallLocation").map(std::path::PathBuf::from);
            apps.push((name, bytes, location));
        }
    }
    apps
}

const LXSS: &str = r"Software\Microsoft\Windows\CurrentVersion\Lxss";

pub fn wsl_distros() -> Vec<(String, std::path::PathBuf)> {
    registry_subkeys(HKEY_CURRENT_USER, LXSS)
        .into_iter()
        .filter_map(|id| {
            let key = format!(r"{LXSS}\{id}");
            let name = registry_string_in(HKEY_CURRENT_USER, &key, "DistributionName")?;
            let base = registry_string_in(HKEY_CURRENT_USER, &key, "BasePath")?;
            Some((name, std::path::PathBuf::from(base.trim_start_matches(r"\\?\"))))
        })
        .collect()
}

pub fn steam_path() -> Option<std::path::PathBuf> {
    registry_string_in(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").map(std::path::PathBuf::from)
}

fn filetime(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub fn local_time(seconds: i64) -> Option<(i32, u32, u32, u32, u32)> {
    let ticks = u64::try_from(seconds.checked_add(UNIX_EPOCH_SECONDS)?).ok()?.checked_mul(10_000_000)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    if unsafe { FileTimeToSystemTime(&file, &mut utc) } == 0 || unsafe { SystemTimeToTzSpecificLocalTime(null(), &utc, &mut local) } == 0 {
        return None;
    }
    Some((i32::from(local.wYear), u32::from(local.wMonth), u32::from(local.wDay), u32::from(local.wHour), u32::from(local.wMinute)))
}

pub fn host() -> Host {
    let build = registry_string(CURRENT_VERSION, "CurrentBuildNumber").unwrap_or_default();
    let mut product = registry_string(CURRENT_VERSION, "ProductName").unwrap_or_else(|| "Windows".into());
    if build.parse::<u32>().is_ok_and(|b| b >= 22_000) {
        product = product.replace("Windows 10", "Windows 11");
    }
    let os = match registry_string(CURRENT_VERSION, "DisplayVersion") {
        Some(release) => format!("{product} {release}"),
        None => product,
    };
    Host {
        hostname: std::env::var("COMPUTERNAME").unwrap_or_default(),
        kernel: if build.is_empty() { String::new() } else { format!("NT 10.0.{build}") },
        os,
        desktop: "Windows Shell".into(),
    }
}

pub fn cpu_times() -> Vec<CpuTimes> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut buffer = vec![ProcessorPerformance::default(); threads.max(64)];
    let mut returned = 0u32;
    let length = (buffer.len() * size_of::<ProcessorPerformance>()) as u32;
    if unsafe { NtQuerySystemInformation(PROCESSOR_PERFORMANCE, buffer.as_mut_ptr().cast(), length, &mut returned) } < 0 {
        return Vec::new();
    }
    buffer.truncate(returned as usize / size_of::<ProcessorPerformance>());
    let cores: Vec<CpuTimes> = buffer
        .iter()
        .map(|p| {
            let idle = p.idle.max(0) as u64;
            CpuTimes { idle, total: (p.kernel.max(0) + p.user.max(0)) as u64 }
        })
        .collect();
    let total = cores.iter().fold(CpuTimes::default(), |sum, c| CpuTimes { idle: sum.idle + c.idle, total: sum.total + c.total });
    std::iter::once(total).chain(cores).collect()
}

pub fn memory() -> MemoryInfo {
    let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return MemoryInfo::default();
    }
    let total = status.ullTotalPhys as f64;
    let available = status.ullAvailPhys as f64;
    let committed = (status.ullTotalPageFile - status.ullAvailPageFile) as f64;
    let swap_total = (status.ullTotalPageFile as f64 - total).max(0.0);
    let used = total - available;
    MemoryInfo { total, used, free: available, swap_total, swap_used: (committed - used).clamp(0.0, swap_total) }
}

pub fn frequencies() -> Vec<f32> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut buffer = vec![ProcessorPower::default(); threads];
    let length = (buffer.len() * size_of::<ProcessorPower>()) as u32;
    if unsafe { CallNtPowerInformation(ProcessorInformation, null(), 0, buffer.as_mut_ptr().cast(), length) } != 0 {
        return Vec::new();
    }
    buffer.iter().map(|p| p.current_mhz as f32).collect()
}

pub fn uptime() -> u64 {
    (unsafe { GetTickCount64() }) / 1000
}

pub fn load() -> [f32; 3] {
    [0.0; 3]
}

pub fn interfaces() -> Vec<InterfaceCounters> {
    let mut table: *mut MIB_IF_TABLE2 = null_mut();
    if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
        return Vec::new();
    }
    let rows = unsafe { std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize) };
    let mut counters: Vec<InterfaceCounters> = rows
        .iter()
        .filter(|row| matches!(row.Type, IF_TYPE_ETHERNET | IF_TYPE_WIRELESS) && row.InterfaceAndOperStatusFlags._bitfield & 1 != 0)
        .map(|row| InterfaceCounters { name: from_wide(&row.Alias), rx: row.InOctets, tx: row.OutOctets })
        .collect();
    unsafe { FreeMibTable(table.cast()) };
    counters.sort_by(|a, b| a.name.cmp(&b.name));
    counters.dedup_by(|a, b| a.name == b.name);
    counters
}

struct Volume {
    mount: String,
    label: String,
    filesystem: Option<String>,
    size: f64,
    free: f64,
}

fn volumes() -> Vec<Volume> {
    let mut buffer = [0u16; 512];
    let length = unsafe { GetLogicalDriveStringsW(buffer.len() as u32, buffer.as_mut_ptr()) } as usize;
    buffer[..length.min(buffer.len())]
        .split(|&c| c == 0)
        .filter(|root| !root.is_empty())
        .filter_map(|root| {
            let path: Vec<u16> = root.iter().copied().chain([0]).collect();
            if !matches!(unsafe { GetDriveTypeW(path.as_ptr()) }, DRIVE_FIXED | DRIVE_REMOVABLE) {
                return None;
            }
            let (mut available, mut total, mut free) = (0u64, 0u64, 0u64);
            if unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut available, &mut total, &mut free) } == 0 || total == 0 {
                return None;
            }
            let mut label = [0u16; 261];
            let mut system = [0u16; 261];
            let named = unsafe {
                GetVolumeInformationW(
                    path.as_ptr(),
                    label.as_mut_ptr(),
                    label.len() as u32,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                    system.as_mut_ptr(),
                    system.len() as u32,
                )
            } != 0;
            Some(Volume {
                mount: String::from_utf16_lossy(root),
                label: if named { from_wide(&label) } else { String::new() },
                filesystem: Some(from_wide(&system)).filter(|f| named && !f.is_empty()),
                size: total as f64,
                free: free as f64,
            })
        })
        .collect()
}

fn volume_list() -> Vec<super::windows_storage::VolumeInfo> {
    volumes().into_iter().map(|v| (v.mount, v.label, v.filesystem)).collect()
}

pub fn mounted_disks() -> Vec<Disk> {
    volumes()
        .into_iter()
        .map(|v| {
            let source = if v.label.is_empty() { v.mount.clone() } else { v.label };
            Disk { mount: v.mount, source, size: v.size, used: v.size - v.free }
        })
        .collect()
}

pub fn disk_counters() -> Vec<DiskCounters> {
    super::windows_storage::counters().into_iter().map(|(name, read, written)| DiskCounters { name, read, written }).collect()
}

pub fn drive_logs() -> Vec<(String, Vec<u8>)> {
    super::windows_storage::nvme_logs()
}

fn page_size() -> f64 {
    let mut info: SYSTEM_INFO = unsafe { std::mem::zeroed() };
    unsafe { GetSystemInfo(&mut info) };
    f64::from(info.dwPageSize.max(1))
}

pub fn processes() -> Vec<ProcessSample> {
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return Vec::new();
    }
    let page = page_size();
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
    let mut samples = Vec::new();
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        if entry.th32ProcessID != 0 {
            let name = from_wide(&entry.szExeFile);
            let name = name.strip_suffix(".exe").map(str::to_string).unwrap_or(name);
            let (ticks, resident) = process_usage(entry.th32ProcessID);
            samples.push(ProcessSample { pid: entry.th32ProcessID, name, ticks, resident_pages: (resident as f64 / page) as u64 });
        }
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe { CloseHandle(snapshot) };
    samples
}

fn process_usage(pid: u32) -> (u64, u64) {
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return (0, 0);
    }
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (zero, zero, zero, zero);
    let ticks = if unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) } != 0 {
        filetime(kernel) + filetime(user)
    } else {
        0
    };
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let resident =
        if unsafe { K32GetProcessMemoryInfo(handle, &mut counters, counters.cb) } != 0 { counters.WorkingSetSize as u64 } else { 0 };
    unsafe { CloseHandle(handle) };
    (ticks, resident)
}

pub fn process_units() -> ProcessUnits {
    ProcessUnits { ticks_per_second: 1e7, page_size: page_size() }
}

struct Thermal {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

unsafe impl Send for Thermal {}

fn thermal() -> Option<&'static Mutex<Thermal>> {
    static THERMAL: OnceLock<Option<Mutex<Thermal>>> = OnceLock::new();
    THERMAL
        .get_or_init(|| {
            let mut query: PDH_HQUERY = null_mut();
            let mut counter: PDH_HCOUNTER = null_mut();
            let path = wide(THERMAL_COUNTER);
            if unsafe { PdhOpenQueryW(null(), 0, &mut query) } != 0 {
                return None;
            }
            if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } != 0 {
                return None;
            }
            Some(Mutex::new(Thermal { query, counter }))
        })
        .as_ref()
}

fn thermal_zones() -> Vec<(String, f64)> {
    let Some(thermal) = thermal() else {
        return Vec::new();
    };
    let thermal = thermal.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if unsafe { PdhCollectQueryData(thermal.query) } != 0 {
        return Vec::new();
    }
    let (mut size, mut count) = (0u32, 0u32);
    let status = unsafe { PdhGetFormattedCounterArrayW(thermal.counter, PDH_FMT_DOUBLE, &mut size, &mut count, null_mut()) };
    if status != PDH_MORE_DATA || size == 0 {
        return Vec::new();
    }
    let slots = (size as usize).div_ceil(size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>());
    let mut items: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = (0..slots).map(|_| PDH_FMT_COUNTERVALUE_ITEM_W::default()).collect();
    if unsafe { PdhGetFormattedCounterArrayW(thermal.counter, PDH_FMT_DOUBLE, &mut size, &mut count, items.as_mut_ptr()) } != 0 {
        return Vec::new();
    }
    items
        .iter()
        .take(count as usize)
        .filter(|item| item.FmtValue.CStatus == 0 && !item.szName.is_null())
        .filter_map(|item| {
            let kelvin = unsafe { item.FmtValue.Anonymous.doubleValue };
            let celsius = kelvin - KELVIN;
            let length = (0..).take_while(|&i| unsafe { *item.szName.add(i) } != 0).count();
            let name = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(item.szName, length) });
            (celsius > 0.0 && celsius < 150.0).then(|| (name.trim_start_matches(r"\_TZ.").to_string(), celsius))
        })
        .collect()
}

pub fn chips() -> Vec<Chip> {
    let zones = thermal_zones();
    if zones.is_empty() {
        return Vec::new();
    }
    let readings = zones
        .into_iter()
        .map(|(name, celsius)| Reading { key: format!("acpitz/{name}"), label: name, kind: Kind::Temperature, value: celsius, limit: None })
        .collect();
    vec![Chip { id: "acpitz".into(), name: "acpitz".into(), kind: ChipKind::Board, device: None, readings }]
}

pub fn temperatures(chips: &[Chip]) -> (Option<f32>, Option<f32>) {
    let hottest = chips.iter().flat_map(|c| &c.readings).map(|r| r.value as f32).reduce(f32::max);
    (hottest, None)
}

pub fn batteries() -> (Vec<Battery>, Option<bool>) {
    let mut status: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return (Vec::new(), None);
    }
    let on_ac = match status.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    if status.BatteryFlag == NO_BATTERY || status.BatteryFlag == UNKNOWN {
        return (Vec::new(), on_ac);
    }
    let charging = status.BatteryFlag & CHARGING != 0;
    let full = status.BatteryLifePercent == 100;
    let state = match (charging, on_ac) {
        (true, _) => "Charging",
        (false, Some(true)) if full => "Full",
        (false, Some(true)) => "Not charging",
        _ => "Discharging",
    };
    let battery = Battery {
        name: "BAT0".into(),
        status: Some(state.into()),
        percent: (status.BatteryLifePercent != UNKNOWN).then(|| f64::from(status.BatteryLifePercent) / 100.0),
        system: true,
        ..Battery::default()
    };
    (vec![battery], on_ac)
}

pub fn gpus() -> Vec<Gpu> {
    Vec::new()
}

fn processor_records(relation: i32) -> Vec<Vec<u8>> {
    let mut length = 0u32;
    unsafe { GetLogicalProcessorInformationEx(relation, null_mut(), &mut length) };
    if length == 0 {
        return Vec::new();
    }
    let mut buffer = vec![0u8; length as usize];
    if unsafe { GetLogicalProcessorInformationEx(relation, buffer.as_mut_ptr().cast(), &mut length) } == 0 {
        return Vec::new();
    }
    let mut records = Vec::new();
    let mut offset = 0usize;
    while offset + 8 <= length as usize {
        let size = u32::from_le_bytes(buffer[offset + 4..offset + 8].try_into().unwrap_or_default()) as usize;
        if size == 0 || offset + size > buffer.len() {
            break;
        }
        records.push(buffer[offset..offset + size].to_vec());
        offset += size;
    }
    records
}

fn core_masks() -> Vec<(u8, u64)> {
    processor_records(RelationProcessorCore)
        .iter()
        .filter(|r| r.len() >= 48 && u16::from_le_bytes([r[40], r[41]]) == 0)
        .map(|r| (r[9], u64::from_le_bytes(r[32..40].try_into().unwrap_or_default())))
        .collect()
}

pub fn core_kinds(count: usize) -> Vec<Option<CoreKind>> {
    let cores = core_masks();
    let highest = cores.iter().map(|(class, _)| *class).max().unwrap_or(0);
    if cores.iter().all(|(class, _)| *class == highest) {
        return vec![None; count];
    }
    let mut kinds = vec![None; count];
    for (class, mask) in cores {
        let kind = if class == highest { CoreKind::Performance } else { CoreKind::Efficiency };
        for (cpu, slot) in kinds.iter_mut().enumerate().take(64) {
            if mask & (1 << cpu) != 0 {
                *slot = Some(kind);
            }
        }
    }
    kinds
}

fn caches() -> Vec<Cache> {
    let mut groups: BTreeMap<(u8, u32), (u64, usize)> = BTreeMap::new();
    for record in processor_records(RelationCache).iter().filter(|r| r.len() >= 20) {
        let level = record[8];
        let size = u64::from(u32::from_le_bytes(record[12..16].try_into().unwrap_or_default()));
        let kind = u32::from_le_bytes(record[16..20].try_into().unwrap_or_default());
        let entry = groups.entry((level, kind)).or_insert((size, 0));
        entry.1 += 1;
    }
    groups
        .into_iter()
        .map(|((level, kind), (size, instances))| Cache {
            level,
            kind: match kind {
                1 => "Instruction",
                2 => "Data",
                _ => "Unified",
            },
            size,
            instances,
        })
        .collect()
}

pub fn processor() -> Option<Processor> {
    let masks = core_masks();
    let threads = masks.iter().map(|(_, mask)| mask.count_ones() as usize).sum::<usize>();
    let mhz = registry_dword(CENTRAL_PROCESSOR, "~MHz").map(f64::from);
    let max_mhz = frequencies_max();
    Some(Processor {
        name: registry_string(CENTRAL_PROCESSOR, "ProcessorNameString"),
        vendor: registry_string(CENTRAL_PROCESSOR, "VendorIdentifier"),
        cores: masks.len(),
        threads: if threads == 0 { std::thread::available_parallelism().map_or(1, usize::from) } else { threads },
        mhz,
        max_mhz,
        caches: caches(),
    })
}

fn frequencies_max() -> Option<f64> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let mut buffer = vec![ProcessorPower::default(); threads];
    let length = (buffer.len() * size_of::<ProcessorPower>()) as u32;
    if unsafe { CallNtPowerInformation(ProcessorInformation, null(), 0, buffer.as_mut_ptr().cast(), length) } != 0 {
        return None;
    }
    buffer.iter().map(|p| f64::from(p.max_mhz)).reduce(f64::max).filter(|&m| m > 0.0)
}

pub fn smbios_table() -> Option<Vec<u8>> {
    let size = unsafe { GetSystemFirmwareTable(SMBIOS_PROVIDER, 0, null_mut(), 0) };
    if size as usize <= SMBIOS_HEADER {
        return None;
    }
    let mut buffer = vec![0u8; size as usize];
    let written = unsafe { GetSystemFirmwareTable(SMBIOS_PROVIDER, 0, buffer.as_mut_ptr().cast(), size) } as usize;
    let length = u32::from_le_bytes(buffer.get(4..8)?.try_into().ok()?) as usize;
    let end = (SMBIOS_HEADER + length).min(written);
    (end > SMBIOS_HEADER).then(|| buffer[SMBIOS_HEADER..end].to_vec())
}

pub fn boot() -> Boot {
    let mut firmware = 0;
    let uefi = (unsafe { GetFirmwareType(&mut firmware) } != 0).then_some(firmware).and_then(|f| match f {
        FIRMWARE_UEFI => Some(true),
        FIRMWARE_BIOS => Some(false),
        _ => None,
    });
    Boot { uefi, secure: registry_dword(SECURE_BOOT, "UEFISecureBootEnabled").map(|v| v == 1) }
}

fn class_of(setup_class: &str) -> Option<(Class, &'static str)> {
    Some(match setup_class {
        "Display" => (Class::Display, "Graphics"),
        "Monitor" => (Class::Monitor, "Monitor"),
        "Net" => (Class::Network, "Network interface"),
        "SCSIAdapter" | "HDC" => (Class::Storage, "Storage controller"),
        "MEDIA" => (Class::Multimedia, "Audio device"),
        "Camera" | "Image" => (Class::Multimedia, "Camera"),
        "USB" => (Class::Bus, "USB controller"),
        "Keyboard" => (Class::Input, "Keyboard"),
        "Mouse" => (Class::Input, "Pointing device"),
        "Bluetooth" => (Class::Communication, "Bluetooth"),
        "Battery" => (Class::Power, "Battery"),
        "Printer" => (Class::Printer, "Printer"),
        _ => return None,
    })
}

struct DeviceSet(isize);

impl Drop for DeviceSet {
    fn drop(&mut self) {
        unsafe { SetupDiDestroyDeviceInfoList(self.0 as _) };
    }
}

fn device_property(set: &DeviceSet, data: &SP_DEVINFO_DATA, property: u32) -> Option<String> {
    let mut buffer = [0u16; 512];
    let ok = unsafe {
        SetupDiGetDeviceRegistryPropertyW(
            set.0,
            data,
            property,
            null_mut(),
            buffer.as_mut_ptr().cast(),
            (buffer.len() * 2) as u32,
            null_mut(),
        )
    };
    let text = from_wide(&buffer);
    (ok != 0 && !text.is_empty()).then_some(text)
}

fn monitor_edid(set: &DeviceSet, data: &SP_DEVINFO_DATA) -> Option<Vec<u8>> {
    let key: HKEY = unsafe { SetupDiOpenDevRegKey(set.0, data, DICS_FLAG_GLOBAL, 0, DIREG_DEV, KEY_READ) };
    if key.is_null() || std::ptr::eq(key, INVALID_HANDLE_VALUE) {
        return None;
    }
    let name = wide("EDID");
    let mut buffer = vec![0u8; 1024];
    let mut size = buffer.len() as u32;
    let status = unsafe { RegQueryValueExW(key, name.as_ptr(), null(), null_mut(), buffer.as_mut_ptr(), &mut size) };
    unsafe { RegCloseKey(key) };
    buffer.truncate(size as usize);
    (status == 0 && !buffer.is_empty()).then_some(buffer)
}

fn pci_ids(instance: &str) -> Option<String> {
    let upper = instance.to_uppercase();
    let vendor = upper.split("VEN_").nth(1)?.get(..4)?;
    let device = upper.split("DEV_").nth(1)?.get(..4)?;
    Some(format!("{vendor}:{device}").to_lowercase())
}

pub fn devices() -> Vec<Node> {
    let handle = unsafe { SetupDiGetClassDevsW(null(), null(), null_mut(), DIGCF_ALLCLASSES | DIGCF_PRESENT) };
    if handle == -1 || handle == 0 {
        return Vec::new();
    }
    let set = DeviceSet(handle);
    let mut nodes: Vec<Node> = Vec::new();
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    for index in 0.. {
        let mut data: SP_DEVINFO_DATA = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<SP_DEVINFO_DATA>() as u32;
        if unsafe { SetupDiEnumDeviceInfo(set.0, index, &mut data) } == 0 {
            break;
        }
        let Some((class, description)) = device_property(&set, &data, SPDRP_CLASS).as_deref().and_then(class_of) else {
            continue;
        };
        let mut instance = [0u16; 512];
        unsafe { SetupDiGetDeviceInstanceIdW(set.0, &data, instance.as_mut_ptr(), instance.len() as u32, null_mut()) };
        let instance = from_wide(&instance);
        if instance.starts_with("ROOT\\") || instance.starts_with("SWD\\") {
            continue;
        }
        let number = counts.entry(class.as_str()).or_default();
        let mut node = Node::new(class, format!("{}:{number}", class.as_str()));
        *number += 1;
        node.description = Some(description.into());
        node.product = device_property(&set, &data, SPDRP_FRIENDLYNAME).or_else(|| device_property(&set, &data, SPDRP_DEVICEDESC));
        node.vendor = device_property(&set, &data, SPDRP_MFG).filter(|m| !m.starts_with('('));
        node.businfo = device_property(&set, &data, SPDRP_LOCATION_INFORMATION);
        if let Some(driver) = device_property(&set, &data, SPDRP_SERVICE) {
            node.set("driver", driver);
        }
        if let Some(ids) = pci_ids(&instance) {
            node.set("pci_id", ids);
        }
        node.set("instance", instance);
        if class == Class::Monitor
            && let Some(edid) = monitor_edid(&set, &data).as_deref().and_then(crate::scan::edid::Edid::parse)
        {
            edid.describe(&mut node);
        }
        nodes.push(node);
    }
    let volumes = volume_list();
    nodes.extend(super::windows_storage::disk_nodes(&volumes));
    nodes
}

pub fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
    let handle = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

pub fn memory_banks() -> Vec<Node> {
    Vec::new()
}

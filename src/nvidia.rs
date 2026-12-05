use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::sync::OnceLock;

use crate::monitor::Gpu;

const SUCCESS: c_int = 0;
const TEMPERATURE_GPU: c_uint = 0;
const CLOCK_GRAPHICS: c_uint = 0;
const CLOCK_MEMORY: c_uint = 2;

type Device = *mut c_void;

#[repr(C)]
#[derive(Default)]
struct Utilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
#[derive(Default)]
struct Memory {
    total: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
struct PciInfo {
    bus_id_legacy: [c_char; 16],
    domain: c_uint,
    bus: c_uint,
    device: c_uint,
    pci_device_id: c_uint,
    pci_subsystem_id: c_uint,
    bus_id: [c_char; 32],
}

struct Api {
    count: unsafe extern "C" fn(*mut c_uint) -> c_int,
    handle: unsafe extern "C" fn(c_uint, *mut Device) -> c_int,
    pci: unsafe extern "C" fn(Device, *mut PciInfo) -> c_int,
    utilization: unsafe extern "C" fn(Device, *mut Utilization) -> c_int,
    memory: unsafe extern "C" fn(Device, *mut Memory) -> c_int,
    clock: unsafe extern "C" fn(Device, c_uint, *mut c_uint) -> c_int,
    temperature: unsafe extern "C" fn(Device, c_uint, *mut c_uint) -> c_int,
    power: unsafe extern "C" fn(Device, *mut c_uint) -> c_int,
}

#[cfg(unix)]
fn open() -> *mut c_void {
    unsafe { libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) }
}

#[cfg(unix)]
unsafe fn lookup(library: *mut c_void, name: &CStr) -> *mut c_void {
    unsafe { libc::dlsym(library, name.as_ptr()) }
}

#[cfg(windows)]
fn open() -> *mut c_void {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let system = std::env::var("SystemRoot").map(|r| format!("{r}\\System32\\nvml.dll")).unwrap_or_default();
    let program = std::env::var("ProgramFiles").map(|p| format!("{p}\\NVIDIA Corporation\\NVSMI\\nvml.dll")).unwrap_or_default();
    ["nvml.dll", system.as_str(), program.as_str()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|p| unsafe { windows_sys::Win32::System::LibraryLoader::LoadLibraryW(wide(p).as_ptr()) })
        .find(|h| !h.is_null())
        .unwrap_or(std::ptr::null_mut())
}

#[cfg(windows)]
unsafe fn lookup(library: *mut c_void, name: &CStr) -> *mut c_void {
    unsafe { windows_sys::Win32::System::LibraryLoader::GetProcAddress(library, name.as_ptr().cast()) }
        .map_or(std::ptr::null_mut(), |f| f as *mut c_void)
}

unsafe fn symbol<T: Copy>(library: *mut c_void, name: &CStr) -> Option<T> {
    let pointer = unsafe { lookup(library, name) };
    (!pointer.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, T>(&pointer) })
}

fn load() -> Option<Api> {
    let library = open();
    if library.is_null() {
        return None;
    }
    unsafe {
        let init: unsafe extern "C" fn() -> c_int = symbol(library, c"nvmlInit_v2")?;
        if init() != SUCCESS {
            return None;
        }
        Some(Api {
            count: symbol(library, c"nvmlDeviceGetCount_v2")?,
            handle: symbol(library, c"nvmlDeviceGetHandleByIndex_v2")?,
            pci: symbol(library, c"nvmlDeviceGetPciInfo_v3")?,
            utilization: symbol(library, c"nvmlDeviceGetUtilizationRates")?,
            memory: symbol(library, c"nvmlDeviceGetMemoryInfo")?,
            clock: symbol(library, c"nvmlDeviceGetClockInfo")?,
            temperature: symbol(library, c"nvmlDeviceGetTemperature")?,
            power: symbol(library, c"nvmlDeviceGetPowerUsage")?,
        })
    }
}

fn api() -> Option<&'static Api> {
    static API: OnceLock<Option<Api>> = OnceLock::new();
    API.get_or_init(load).as_ref()
}

pub fn slot(domain: u32, bus: u32, device: u32) -> String {
    format!("{domain:04x}:{bus:02x}:{device:02x}.0")
}

pub fn read_gpus() -> Vec<Gpu> {
    let Some(api) = api() else {
        return Vec::new();
    };
    let mut count = 0;
    if unsafe { (api.count)(&mut count) } != SUCCESS {
        return Vec::new();
    }
    (0..count).filter_map(|index| unsafe { read_gpu(api, index) }).collect()
}

unsafe fn read_gpu(api: &Api, index: c_uint) -> Option<Gpu> {
    let mut device: Device = std::ptr::null_mut();
    if unsafe { (api.handle)(index, &mut device) } != SUCCESS {
        return None;
    }
    let mut pci = PciInfo { bus_id_legacy: [0; 16], domain: 0, bus: 0, device: 0, pci_device_id: 0, pci_subsystem_id: 0, bus_id: [0; 32] };
    if unsafe { (api.pci)(device, &mut pci) } != SUCCESS {
        return None;
    }
    let mut utilization = Utilization::default();
    let busy = (unsafe { (api.utilization)(device, &mut utilization) } == SUCCESS).then(|| f64::from(utilization.gpu) / 100.0);
    let mut memory = Memory::default();
    let has_memory = unsafe { (api.memory)(device, &mut memory) } == SUCCESS && memory.total > 0;
    let value = |f: &dyn Fn(&mut c_uint) -> c_int| {
        let mut v = 0;
        (f(&mut v) == SUCCESS).then_some(f64::from(v))
    };
    let core_mhz = value(&|v| unsafe { (api.clock)(device, CLOCK_GRAPHICS, v) });
    let memory_mhz = value(&|v| unsafe { (api.clock)(device, CLOCK_MEMORY, v) });
    let temperature = value(&|v| unsafe { (api.temperature)(device, TEMPERATURE_GPU, v) });
    let power = value(&|v| unsafe { (api.power)(device, v) }).map(|mw| mw / 1000.0);
    Some(Gpu {
        slot: slot(pci.domain, pci.bus, pci.device),
        busy,
        vram_used: has_memory.then_some(memory.used as f64),
        vram_total: has_memory.then_some(memory.total as f64),
        core_mhz,
        memory_mhz,
        temperature,
        power,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_pci_slots_like_sysfs() {
        assert_eq!(slot(0, 1, 0), "0000:01:00.0");
        assert_eq!(slot(0x10, 0xa3, 0x1f), "0010:a3:1f.0");
        assert_eq!(size_of::<PciInfo>(), 16 + 5 * 4 + 32);
    }

    #[test]
    fn returns_nothing_without_the_driver() {
        if api().is_none() {
            assert!(read_gpus().is_empty());
        }
    }
}

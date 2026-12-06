#![allow(deprecated)]

use std::collections::BTreeMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::{Mutex, OnceLock};

use crate::monitor::{Chip, ChipKind, DiskCounters, Kind, Reading};

type Port = u32;
type Object = u32;
type CFTypeRef = *const c_void;

const SMC_SELECTOR: u32 = 2;
const READ_BYTES: u8 = 5;
const READ_INDEX: u8 = 8;
const READ_INFO: u8 = 9;
const UTF8: u32 = 0x0800_0100;
const SINT64: i32 = 4;
const MAX_KEYS: u32 = 4096;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main: Port, matching: *mut c_void) -> Object;
    fn IOServiceGetMatchingServices(main: Port, matching: *mut c_void, iterator: *mut Object) -> i32;
    fn IOIteratorNext(iterator: Object) -> Object;
    fn IOObjectRelease(object: Object) -> i32;
    fn IOServiceOpen(service: Object, task: Port, kind: u32, connect: *mut Object) -> i32;
    fn IOConnectCallStructMethod(
        connection: Object,
        selector: u32,
        input: *const c_void,
        input_size: usize,
        output: *mut c_void,
        output_size: *mut usize,
    ) -> i32;
    fn IORegistryEntryCreateCFProperty(entry: Object, key: CFTypeRef, allocator: CFTypeRef, options: u32) -> CFTypeRef;
    fn IORegistryEntryGetChildEntry(entry: Object, plane: *const c_char, child: *mut Object) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(allocator: CFTypeRef, text: *const c_char, encoding: u32) -> CFTypeRef;
    fn CFStringGetCString(string: CFTypeRef, buffer: *mut c_char, size: isize, encoding: u32) -> bool;
    fn CFDictionaryGetValue(dictionary: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFNumberGetValue(number: CFTypeRef, kind: i32, value: *mut c_void) -> bool;
    fn CFRelease(object: CFTypeRef);
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Version {
    major: u8,
    minor: u8,
    build: u8,
    reserved: u8,
    release: u16,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Limits {
    version: u16,
    length: u16,
    cpu: u32,
    gpu: u32,
    memory: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyInfo {
    size: u32,
    kind: u32,
    attributes: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct KeyData {
    key: u32,
    version: Version,
    limits: Limits,
    info: KeyInfo,
    result: u8,
    status: u8,
    command: u8,
    index: u32,
    bytes: [u8; 32],
}

const _: () = assert!(size_of::<KeyData>() == 80);

struct Smc {
    connection: Object,
    sensors: Vec<(u32, KeyInfo)>,
}

fn fourcc(text: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*text)
}

fn key_text(key: u32) -> String {
    String::from_utf8_lossy(&key.to_be_bytes()).into_owned()
}

impl Smc {
    fn call(&self, input: &KeyData) -> Option<KeyData> {
        let mut output = KeyData::default();
        let mut size = size_of::<KeyData>();
        let status = unsafe {
            IOConnectCallStructMethod(
                self.connection,
                SMC_SELECTOR,
                (input as *const KeyData).cast(),
                size_of::<KeyData>(),
                (&raw mut output).cast(),
                &mut size,
            )
        };
        (status == 0 && output.result == 0).then_some(output)
    }

    fn info(&self, key: u32) -> Option<KeyInfo> {
        self.call(&KeyData { key, command: READ_INFO, ..KeyData::default() }).map(|o| o.info)
    }

    fn read(&self, key: u32, info: KeyInfo) -> Option<[u8; 32]> {
        self.call(&KeyData { key, info, command: READ_BYTES, ..KeyData::default() }).map(|o| o.bytes)
    }

    fn key_at(&self, index: u32) -> Option<u32> {
        self.call(&KeyData { command: READ_INDEX, index, ..KeyData::default() }).map(|o| o.key)
    }

    fn open() -> Option<Smc> {
        let service = unsafe { IOServiceGetMatchingService(0, IOServiceMatching(c"AppleSMC".as_ptr())) };
        if service == 0 {
            return None;
        }
        let mut connection = 0;
        let status = unsafe { IOServiceOpen(service, libc::mach_task_self(), 0, &mut connection) };
        unsafe { IOObjectRelease(service) };
        if status != 0 {
            return None;
        }
        let mut smc = Smc { connection, sensors: Vec::new() };
        let count = smc
            .info(fourcc(b"#KEY"))
            .and_then(|info| smc.read(fourcc(b"#KEY"), info))
            .map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
        smc.sensors = (0..count.min(MAX_KEYS))
            .filter_map(|index| smc.key_at(index))
            .filter(|&key| {
                let text = key.to_be_bytes();
                text[0] == b'T' || (text[0] == b'F' && text[1].is_ascii_digit() && &text[2..] == b"Ac")
            })
            .filter_map(|key| Some((key, smc.info(key)?)))
            .filter(|(_, info)| matches!(&info.kind.to_be_bytes(), b"flt " | b"sp78" | b"fpe2" | b"ui8 " | b"ui16"))
            .collect();
        Some(smc)
    }
}

fn decode(info: KeyInfo, bytes: &[u8; 32]) -> Option<f64> {
    Some(match &info.kind.to_be_bytes() {
        b"flt " => f64::from(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
        b"sp78" => f64::from(i16::from_be_bytes([bytes[0], bytes[1]])) / 256.0,
        b"fpe2" => f64::from(u16::from_be_bytes([bytes[0], bytes[1]])) / 4.0,
        b"ui8 " => f64::from(bytes[0]),
        b"ui16" => f64::from(u16::from_be_bytes([bytes[0], bytes[1]])),
        _ => return None,
    })
}

fn group(key: &str) -> (ChipKind, &'static str) {
    match key.as_bytes().get(1) {
        Some(b'C' | b'p' | b'e' | b'c') => (ChipKind::Processor, "CPU"),
        Some(b'G' | b'g') => (ChipKind::Graphics, "GPU"),
        Some(b'B' | b'b') => (ChipKind::Battery, "Battery"),
        Some(b'H' | b'N' | b'S') => (ChipKind::Storage, "Storage"),
        Some(b'M' | b'm') => (ChipKind::Memory, "Memory"),
        Some(b'W') => (ChipKind::Network, "Wireless"),
        _ => (ChipKind::Board, "Board"),
    }
}

fn smc() -> Option<&'static Mutex<Smc>> {
    static SMC: OnceLock<Option<Mutex<Smc>>> = OnceLock::new();
    SMC.get_or_init(|| Smc::open().map(Mutex::new)).as_ref()
}

pub fn chips() -> Vec<Chip> {
    let Some(smc) = smc() else {
        return Vec::new();
    };
    let smc = smc.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut chips: BTreeMap<&'static str, Chip> = BTreeMap::new();
    for &(key, info) in &smc.sensors {
        let Some(value) = smc.read(key, info).and_then(|b| decode(info, &b)) else {
            continue;
        };
        let name = key_text(key);
        let fan = name.starts_with('F');
        if (fan && !(0.0..20_000.0).contains(&value)) || (!fan && !(1.0..130.0).contains(&value)) {
            continue;
        }
        let (kind, label) = if fan { (ChipKind::Board, "Fans") } else { group(&name) };
        let chip = chips.entry(label).or_insert_with(|| Chip {
            id: format!("smc-{}", label.to_lowercase()),
            name: label.to_string(),
            kind,
            device: None,
            readings: Vec::new(),
        });
        let reading_label = if fan { format!("Fan {}", &name[1..2]) } else { format!("{label} {name}") };
        chip.readings.push(Reading {
            key: format!("smc/{name}"),
            label: reading_label,
            kind: if fan { Kind::Fan } else { Kind::Temperature },
            value,
            limit: None,
        });
    }
    chips.into_values().collect()
}

pub fn temperatures(chips: &[Chip]) -> (Option<f32>, Option<f32>) {
    let hottest = |kind: ChipKind| {
        chips
            .iter()
            .filter(|c| c.kind == kind)
            .flat_map(|c| &c.readings)
            .filter(|r| r.kind == Kind::Temperature)
            .map(|r| r.value as f32)
            .reduce(f32::max)
    };
    (hottest(ChipKind::Processor), hottest(ChipKind::Graphics))
}

fn cf_string(text: &CStr) -> CFTypeRef {
    unsafe { CFStringCreateWithCString(std::ptr::null(), text.as_ptr(), UTF8) }
}

fn property(entry: Object, key: &CStr) -> CFTypeRef {
    let name = cf_string(key);
    let value = unsafe { IORegistryEntryCreateCFProperty(entry, name, std::ptr::null(), 0) };
    unsafe { CFRelease(name) };
    value
}

fn number(dictionary: CFTypeRef, key: &CStr) -> Option<u64> {
    let name = cf_string(key);
    let value = unsafe { CFDictionaryGetValue(dictionary, name) };
    unsafe { CFRelease(name) };
    let mut result = 0i64;
    (!value.is_null() && unsafe { CFNumberGetValue(value, SINT64, (&raw mut result).cast()) }).then_some(result.max(0) as u64)
}

fn bsd_name(driver: Object) -> Option<String> {
    let mut media = 0;
    if unsafe { IORegistryEntryGetChildEntry(driver, c"IOService".as_ptr(), &mut media) } != 0 {
        return None;
    }
    let value = property(media, c"BSD Name");
    unsafe { IOObjectRelease(media) };
    if value.is_null() {
        return None;
    }
    let mut buffer = [0 as c_char; 64];
    let ok = unsafe { CFStringGetCString(value, buffer.as_mut_ptr(), buffer.len() as isize, UTF8) };
    unsafe { CFRelease(value) };
    ok.then(|| unsafe { CStr::from_ptr(buffer.as_ptr()) }.to_string_lossy().into_owned())
}

pub fn disk_counters() -> Vec<DiskCounters> {
    let mut iterator = 0;
    if unsafe { IOServiceGetMatchingServices(0, IOServiceMatching(c"IOBlockStorageDriver".as_ptr()), &mut iterator) } != 0 {
        return Vec::new();
    }
    let mut counters = Vec::new();
    loop {
        let driver = unsafe { IOIteratorNext(iterator) };
        if driver == 0 {
            break;
        }
        let statistics = property(driver, c"Statistics");
        if !statistics.is_null() {
            if let (Some(name), Some(read), Some(written)) =
                (bsd_name(driver), number(statistics, c"Bytes (Read)"), number(statistics, c"Bytes (Write)"))
            {
                counters.push(DiskCounters { name, read, written });
            }
            unsafe { CFRelease(statistics) };
        }
        unsafe { IOObjectRelease(driver) };
    }
    unsafe { IOObjectRelease(iterator) };
    counters.sort_by(|a, b| a.name.cmp(&b.name));
    counters
}

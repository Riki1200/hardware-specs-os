mod cpu;
mod devices;
mod edid;
mod ids;
mod net;
mod smbios;
mod util;

use std::fmt;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Instant;

use crate::format;
use crate::model::{Class, Node, Units};
use smbios::{MemoryDevice, Structure};
use util::{exists, read, read_hex, read_num, subdirs};

pub const SMBIOS_TABLE: &str = "/sys/firmware/dmi/tables/DMI";
const SMBIOS_ENTRY_POINT: &str = "/sys/firmware/dmi/tables/smbios_entry_point";
const DMI_DIR: &str = "/sys/class/dmi/id";
const PKEXEC_DISMISSED: i32 = 126;
const PKEXEC_NOT_AUTHORIZED: i32 = 127;

pub struct Scan {
    pub root: Node,
    pub smbios: bool,
    pub count: usize,
    pub millis: u128,
}

#[derive(Debug)]
pub enum SmbiosError {
    Launch(std::io::Error),
    Cancelled,
    Failed(String),
}

impl fmt::Display for SmbiosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SmbiosError::Launch(e) => write!(f, "could not run pkexec: {e}"),
            SmbiosError::Cancelled => f.write_str("authentication was cancelled or denied"),
            SmbiosError::Failed(reason) => write!(f, "could not read the SMBIOS table: {reason}"),
        }
    }
}

impl std::error::Error for SmbiosError {}

pub fn read_smbios() -> Option<Vec<u8>> {
    fs::read(SMBIOS_TABLE).ok().filter(|t| !t.is_empty())
}

pub fn read_smbios_elevated() -> Result<Vec<u8>, SmbiosError> {
    let exe = std::env::current_exe().map_err(SmbiosError::Launch)?;
    let output = Command::new("pkexec").arg(exe).arg("--dump-smbios").output().map_err(SmbiosError::Launch)?;
    match output.status.code() {
        Some(0) if !output.stdout.is_empty() => Ok(output.stdout),
        Some(PKEXEC_DISMISSED | PKEXEC_NOT_AUTHORIZED) => Err(SmbiosError::Cancelled),
        _ => Err(SmbiosError::Failed(String::from_utf8_lossy(&output.stderr).trim().to_string())),
    }
}

pub fn scan(smbios: Option<&[u8]>) -> Scan {
    let start = Instant::now();
    let table = smbios.map(smbios::parse).unwrap_or_default();
    let cpus = cpu::scan();

    let mut system = system_node(&table, &cpus, smbios.is_some());
    let mut board = board_node(&table);
    if let Some(firmware) = firmware_node(&table) {
        board.children.push(firmware);
    }
    let sockets: Vec<&Structure> = table.iter().filter(|s| s.kind == smbios::PROCESSOR).collect();
    for (i, mut cpu) in cpus.nodes.into_iter().enumerate() {
        if let Some(socket) = sockets.get(i) {
            apply_socket(&mut cpu, socket);
        }
        board.children.push(cpu);
    }
    board.children.push(memory_node(&table));

    let context = devices::Context::new();
    devices::scan(&context, &mut board, &mut system);
    system.children.insert(0, board);

    let count = system.number(0);
    Scan { root: system, smbios: smbios.is_some(), count, millis: start.elapsed().as_millis() }
}

fn dmi(file: &str) -> Option<String> {
    read(format!("{DMI_DIR}/{file}"))
}

fn first(table: &[Structure], kind: u8) -> Option<&Structure> {
    table.iter().find(|s| s.kind == kind)
}

fn system_node(table: &[Structure], cpus: &cpu::CpuScan, has_smbios: bool) -> Node {
    let info = first(table, smbios::SYSTEM);
    let model = read("/proc/device-tree/model");
    let hostname = read("/proc/sys/kernel/hostname").unwrap_or_else(|| "computer".into());
    let mut node = Node::new(Class::System, hostname);
    let chassis = read_num::<u8>(format!("{DMI_DIR}/chassis_type"))
        .or_else(|| first(table, smbios::CHASSIS).and_then(|s| s.byte(5)).map(|b| b & 0x7f));
    let fallback = if model.is_some() { "Embedded board" } else { "Computer" };
    node.description = Some(chassis.and_then(chassis_name).unwrap_or(fallback).into());
    node.product = dmi("product_name").or_else(|| info.and_then(|s| s.string(5))).or(model);
    node.vendor = dmi("sys_vendor").or_else(|| info.and_then(|s| s.string(4)));
    node.version = dmi("product_version").or_else(|| info.and_then(|s| s.string(6)));
    node.serial = info.and_then(|s| s.string(7)).or_else(|| dmi("product_serial")).or_else(|| read("/proc/device-tree/serial-number"));
    node.width = Some(if cfg!(target_pointer_width = "64") { 64 } else { 32 });
    if let Some(name) = chassis.and_then(chassis_name) {
        node.set("chassis", name);
    }
    if let Some(family) = dmi("product_family").or_else(|| info.and_then(|s| s.string(0x1A))) {
        node.set("family", family);
    }
    if let Some(sku) = dmi("product_sku").or_else(|| info.and_then(|s| s.string(0x19))) {
        node.set("sku", sku);
    }
    if let Some(uuid) = info.and_then(|s| s.uuid(8)).or_else(|| dmi("product_uuid")) {
        node.set("uuid", uuid);
    }
    if let Some(compatible) = read("/proc/device-tree/compatible") {
        node.set("compatible", compatible.replace('\0', ", "));
    }
    if cpus.flags.contains("hypervisor") || exists("/sys/hypervisor/type") {
        let hypervisor = read("/sys/hypervisor/type").or_else(|| node.vendor.clone()).unwrap_or_else(|| "unknown".into());
        node.set("hypervisor", hypervisor);
        node.description = Some("Virtual machine".into());
    }
    if exists("/sys/firmware/efi") {
        node.set("boot", "UEFI");
        node.cap("uefi", "UEFI boot");
    } else {
        node.set("boot", "legacy BIOS");
    }
    if let Some(enabled) = secure_boot() {
        node.set("secureboot", if enabled { "enabled" } else { "disabled" });
    }
    if cpus.logical > 1 {
        node.cap("smp", "Symmetric Multi-Processing");
    }
    if has_smbios && let Some((major, minor)) = smbios_version() {
        node.cap(&format!("smbios-{major}.{minor}"), &format!("SMBIOS version {major}.{minor}"));
    }
    node
}

fn smbios_version() -> Option<(u8, u8)> {
    let entry = fs::read(SMBIOS_ENTRY_POINT).ok()?;
    if entry.starts_with(b"_SM3_") {
        Some((*entry.get(7)?, *entry.get(8)?))
    } else if entry.starts_with(b"_SM_") {
        Some((*entry.get(6)?, *entry.get(7)?))
    } else {
        None
    }
}

fn board_node(table: &[Structure]) -> Node {
    let info = first(table, smbios::BASEBOARD);
    let mut node = Node::new(Class::Bus, "core");
    node.description = Some("Motherboard".into());
    node.product = dmi("board_name").or_else(|| info.and_then(|s| s.string(5))).or_else(|| read("/proc/device-tree/model"));
    node.vendor = dmi("board_vendor").or_else(|| info.and_then(|s| s.string(4)));
    node.version = dmi("board_version").or_else(|| info.and_then(|s| s.string(6)));
    node.serial = info.and_then(|s| s.string(7)).or_else(|| dmi("board_serial"));
    if let Some(asset) = info.and_then(|s| s.string(8)) {
        node.set("asset", asset);
    }
    node
}

fn firmware_node(table: &[Structure]) -> Option<Node> {
    let info = first(table, smbios::BIOS);
    let uefi = exists("/sys/firmware/efi");
    let mut node = Node::new(Class::Memory, "firmware");
    node.description = Some(if uefi { "UEFI firmware" } else { "BIOS" }.into());
    node.vendor = dmi("bios_vendor").or_else(|| info.and_then(|s| s.string(4)));
    node.version = dmi("bios_version").or_else(|| info.and_then(|s| s.string(5)));
    if node.vendor.is_none() && node.version.is_none() {
        return None;
    }
    if let Some(date) = dmi("bios_date").or_else(|| info.and_then(|s| s.string(8))) {
        node.set("date", date);
    }
    if let Some(release) = dmi("bios_release") {
        node.set("release", release);
    }
    if let Some(ec) = dmi("ec_firmware_release") {
        node.set("ec", ec);
    }
    if let Some(bits) = read("/sys/firmware/efi/fw_platform_size") {
        node.set("efi_bits", bits);
    }
    if let Some(bios) = info {
        if let Some(segment) = bios.word(6).filter(|&s| s != 0) {
            node.size = Some(f64::from(0x10000 - u32::from(segment)) * 16.0);
        }
        node.capacity = smbios::bios_rom_size(bios).map(|v| v as f64);
        node.units = Units::Bytes;
        for (key, description) in smbios::bios_capabilities(bios) {
            node.cap(key, description);
        }
    }
    Some(node)
}

fn apply_socket(cpu: &mut Node, socket: &Structure) {
    if let Some(slot) = socket.string(4) {
        cpu.set("socket", slot);
    }
    if let Some(clock) = socket.word(0x12).filter(|&c| c > 0) {
        cpu.clock = Some(f64::from(clock) * 1e6);
    }
    if let Some(voltage) = socket.byte(0x11).filter(|v| v & 0x80 != 0) {
        cpu.set("voltage", format!("{:.1} V", f64::from(voltage & 0x7f) / 10.0));
    }
    if cpu.serial.is_none() {
        cpu.serial = socket.string(0x20);
    }
}

fn memory_node(table: &[Structure]) -> Node {
    let mut node = Node::new(Class::Memory, "memory");
    node.description = Some("System memory".into());
    node.units = Units::Bytes;

    let banks: Vec<MemoryDevice> = table.iter().filter(|s| s.kind == smbios::MEMORY_DEVICE).map(MemoryDevice::from_structure).collect();
    if banks.is_empty() {
        node.size = online_memory().or_else(memory_total);
    } else {
        node.children = banks.into_iter().enumerate().map(|(i, bank)| bank_node(i, bank)).collect();
        let installed: f64 = node.children.iter().filter_map(|b| b.size).sum();
        node.size = Some(installed);
        node.set("slots", node.children.len().to_string());
        node.set("used_slots", node.children.iter().filter(|c| c.size.is_some()).count().to_string());
    }
    if let Some(array) = table.iter().find(|s| s.kind == smbios::MEMORY_ARRAY && s.byte(5) == Some(3)) {
        let capacity = match array.dword(7) {
            Some(0x8000_0000) => array.qword(0x0F),
            Some(kib) => Some(u64::from(kib) * 1024),
            None => None,
        };
        if let Some(capacity) = capacity.filter(|&c| c > 0) {
            node.capacity = Some(capacity as f64);
        }
        if let Some(ecc) = array.byte(6).and_then(smbios::ecc_type) {
            node.set("ecc", ecc);
        }
    }
    if let Some(total) = memory_total() {
        node.set("usable", format::bytes(total));
    }
    node
}

fn bank_node(index: usize, bank: MemoryDevice) -> Node {
    let mut node = Node::new(Class::Memory, format!("bank:{index}"));
    node.units = Units::Bytes;
    match bank.size {
        Some(size) => {
            let kind = [bank.kind, bank.form].into_iter().flatten().collect::<Vec<_>>().join(" ");
            let speed = bank.configured_speed.or(bank.speed).map(|s| format!(" {s} MT/s")).unwrap_or_default();
            node.description = Some(format!("{kind}{speed}").trim().to_string());
            node.size = Some(size as f64);
            node.vendor = bank.vendor.map(|v| jedec_vendor(&v));
            node.product = bank.part;
            node.serial = bank.serial;
        }
        None => {
            node.description = Some("Empty slot".into());
            node.set("state", "empty");
        }
    }
    for (key, value) in [("slot", bank.locator), ("bank", bank.bank)] {
        if let Some(value) = value {
            node.set(key, value);
        }
    }
    if let Some(kind) = bank.kind {
        node.set("type", kind);
    }
    if let Some(form) = bank.form {
        node.set("form_factor", form);
    }
    if let Some(speed) = bank.speed {
        node.set("speed", format!("{speed} MT/s"));
    }
    if let Some(speed) = bank.configured_speed {
        node.set("configured_speed", format!("{speed} MT/s"));
        node.clock = Some(f64::from(speed) * 1e6);
    }
    if let Some(rank) = bank.rank {
        node.set("rank", rank.to_string());
    }
    if let Some(voltage) = bank.voltage {
        node.set("voltage", format!("{:.2} V", f64::from(voltage) / 1000.0));
    }
    if let Some(width) = bank.data_width {
        node.width = Some(u64::from(width));
        if bank.total_width.is_some_and(|total| total > width) {
            node.cap("ecc", "Error-correcting code");
        }
    }
    node
}

fn online_memory() -> Option<f64> {
    let block = f64::from(read_hex("/sys/devices/system/memory/block_size_bytes")?);
    let online = subdirs(Path::new("/sys/devices/system/memory"))
        .iter()
        .filter(|(name, path)| name.starts_with("memory") && read(path.join("online")).as_deref() == Some("1"))
        .count();
    (online > 0).then_some(block * online as f64)
}

pub fn memory_total() -> Option<f64> {
    let meminfo = fs::read_to_string("/proc/meminfo").ok()?;
    let line = meminfo.lines().find(|l| l.starts_with("MemTotal:"))?;
    let kib: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * 1024.0)
}

fn secure_boot() -> Option<bool> {
    let entry =
        fs::read_dir("/sys/firmware/efi/efivars").ok()?.flatten().find(|e| e.file_name().to_string_lossy().starts_with("SecureBoot-"))?;
    fs::read(entry.path()).ok()?.get(4).map(|&b| b == 1)
}

fn chassis_name(code: u8) -> Option<&'static str> {
    Some(match code {
        3 => "Desktop",
        4 => "Low-profile desktop",
        5 => "Pizza box",
        6 => "Mini tower",
        7 => "Tower",
        8 => "Portable",
        9 => "Laptop",
        10 => "Notebook",
        11 => "Handheld",
        13 => "All-in-one",
        14 => "Sub-notebook",
        17 => "Server",
        23 => "Rack-mount server",
        24 => "Sealed-case PC",
        30 => "Tablet",
        31 => "Convertible",
        32 => "Detachable",
        33 => "IoT gateway",
        34 => "Embedded PC",
        35 => "Mini PC",
        36 => "Stick PC",
        _ => return None,
    })
}

fn jedec_vendor(raw: &str) -> String {
    let code = raw.trim().trim_start_matches("0x").to_uppercase();
    let name = match code.as_str() {
        "80AD" | "AD80" | "00AD" => "SK hynix",
        "80CE" | "CE80" | "00CE" => "Samsung",
        "802C" | "2C80" | "002C" => "Micron",
        "859B" | "9B85" => "Crucial",
        "04CB" | "CB04" => "A-DATA",
        "04CD" | "CD04" => "G.Skill",
        "0198" | "9801" => "Kingston",
        "029E" | "9E02" => "Corsair",
        "04EF" | "EF04" => "Team Group",
        "0A9F" => "Lexar",
        _ => return raw.trim().to_string(),
    };
    name.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translates_jedec_codes() {
        assert_eq!(jedec_vendor("80AD"), "SK hynix");
        assert_eq!(jedec_vendor("Kingston"), "Kingston");
    }

    #[test]
    fn scans_without_smbios() {
        let scan = scan(None);
        assert!(!scan.smbios);
        assert_eq!(scan.root.class, Class::System);
        assert_eq!(scan.count, scan.root.flatten().len());
        assert!(scan.root.flatten().iter().any(|n| n.class == Class::Processor));
    }
}

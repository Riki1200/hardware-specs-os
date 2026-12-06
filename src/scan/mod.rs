pub mod ata;
mod cpu;
#[cfg(target_os = "linux")]
mod devices;
pub mod edid;
mod ids;
#[cfg(target_os = "linux")]
mod net;
pub mod nvme;
mod smbios;
mod util;

use std::fmt;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::Instant;

use crate::format;
use crate::model::{Class, Node, Units};
use crate::platform;
use smbios::{MemoryDevice, Structure};
use util::{exists, read, read_hex, read_num, subdirs};

pub const SMBIOS_TABLE: &str = "/sys/firmware/dmi/tables/DMI";
const SMBIOS_ENTRY_POINT: &str = "/sys/firmware/dmi/tables/smbios_entry_point";
const NVME_CLASS: &str = "/sys/class/nvme";
const BLOCK_CLASS: &str = "/sys/block";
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
    Sandboxed,
    Failed(String),
}

impl fmt::Display for SmbiosError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SmbiosError::Launch(e) => write!(f, "could not run pkexec: {e}"),
            SmbiosError::Cancelled => f.write_str("authentication was cancelled or denied"),
            SmbiosError::Sandboxed => f.write_str("running inside a sandbox that cannot ask for administrator rights"),
            SmbiosError::Failed(reason) => write!(f, "the privileged reader failed: {reason}"),
        }
    }
}

impl std::error::Error for SmbiosError {}

pub fn read_smbios() -> Option<Vec<u8>> {
    fs::read(SMBIOS_TABLE).ok().filter(|t| !t.is_empty()).or_else(platform::smbios_table)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sandbox {
    None,
    Flatpak,
    Locked,
}

fn sandbox(flatpak_info: bool, status: &str) -> Sandbox {
    let locked = status.lines().any(|l| l.strip_prefix("NoNewPrivs:").is_some_and(|v| v.trim() == "1"));
    match (flatpak_info, locked) {
        (true, _) => Sandbox::Flatpak,
        (false, true) => Sandbox::Locked,
        (false, false) => Sandbox::None,
    }
}

fn elevated(option: &str) -> Result<Output, SmbiosError> {
    let exe = std::env::current_exe().map_err(SmbiosError::Launch)?;
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mode = sandbox(Path::new("/.flatpak-info").exists(), &status);
    let mut command = match mode {
        Sandbox::None => Command::new("pkexec"),
        Sandbox::Flatpak if !exe.starts_with("/app") => {
            let mut command = Command::new("flatpak-spawn");
            command.args(["--host", "pkexec"]);
            command
        }
        Sandbox::Flatpak | Sandbox::Locked => return Err(SmbiosError::Sandboxed),
    };
    let output = command.arg(exe).arg(option).output().map_err(|e| match mode {
        Sandbox::None => SmbiosError::Launch(e),
        _ => SmbiosError::Sandboxed,
    })?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    match output.status.code() {
        Some(0) => Ok(output),
        Some(PKEXEC_DISMISSED | PKEXEC_NOT_AUTHORIZED) => Err(SmbiosError::Cancelled),
        _ if mode == Sandbox::Flatpak && (stderr.contains("org.freedesktop.Flatpak") || stderr.contains("setuid")) => {
            Err(SmbiosError::Sandboxed)
        }
        _ => Err(SmbiosError::Failed(stderr.trim().to_string())),
    }
}

pub fn read_smbios_elevated() -> Result<Vec<u8>, SmbiosError> {
    let output = elevated("--dump-smbios")?;
    if output.stdout.is_empty() {
        return Err(SmbiosError::Failed(String::from_utf8_lossy(&output.stderr).trim().to_string()));
    }
    Ok(output.stdout)
}

pub fn drive_logs() -> Vec<(String, Vec<u8>)> {
    let nvme = nvme::controllers(Path::new(NVME_CLASS)).into_iter().filter_map(|name| Some((name.clone(), nvme::read_log(&name).ok()?)));
    let ata = ata::drives(Path::new(BLOCK_CLASS)).into_iter().filter_map(|name| Some((name.clone(), ata::read_data(&name).ok()?)));
    nvme.chain(ata).chain(platform::drive_logs()).collect()
}

pub fn read_health() -> Vec<(String, nvme::Health)> {
    nvme::decode(&nvme::encode(&drive_logs()))
}

pub fn read_health_elevated() -> Result<Vec<(String, nvme::Health)>, SmbiosError> {
    let output = elevated("--dump-drive-health")?;
    Ok(nvme::decode(&String::from_utf8_lossy(&output.stdout)))
}

pub fn has_smart_drives() -> bool {
    !nvme::controllers(Path::new(NVME_CLASS)).is_empty() || !ata::drives(Path::new(BLOCK_CLASS)).is_empty()
}

pub fn is_ata(drive: &str) -> bool {
    ata::drives(Path::new(BLOCK_CLASS)).iter().any(|d| d == drive)
}

pub fn scan(smbios: Option<&[u8]>) -> Scan {
    let start = Instant::now();
    let table = smbios.map(smbios::parse).unwrap_or_default();
    let cpus = platform::processor().map_or_else(cpu::scan, cpu::from_platform);
    let boot = platform::boot();

    let mut system = system_node(&table, &cpus, boot, smbios.is_some());
    let mut board = board_node(&table);
    if let Some(firmware) = firmware_node(&table, boot) {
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

    #[cfg(target_os = "linux")]
    devices::scan(&devices::Context::new(), &mut board, &mut system);
    board.children.extend(platform::devices());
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

fn system_node(table: &[Structure], cpus: &cpu::CpuScan, boot: platform::Boot, has_smbios: bool) -> Node {
    let info = first(table, smbios::SYSTEM);
    let model = read("/proc/device-tree/model");
    let hostname = Some(platform::host().hostname).filter(|h| !h.is_empty()).unwrap_or_else(|| "computer".into());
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
    match boot.uefi {
        Some(true) => {
            node.set("boot", "UEFI");
            node.cap("uefi", "UEFI boot");
        }
        Some(false) => node.set("boot", "legacy BIOS"),
        None => {}
    }
    if let Some(enabled) = boot.secure {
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

fn firmware_node(table: &[Structure], boot: platform::Boot) -> Option<Node> {
    let info = first(table, smbios::BIOS);
    let uefi = boot.uefi == Some(true);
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
    let platform_banks = if banks.is_empty() { platform::memory_banks() } else { Vec::new() };
    if banks.is_empty() && platform_banks.is_empty() {
        node.size = online_memory().or_else(memory_total);
    } else {
        node.children = if platform_banks.is_empty() {
            banks.into_iter().enumerate().map(|(i, bank)| bank_node(i, bank)).collect()
        } else {
            platform_banks
        };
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
    Some(platform::memory().total).filter(|&t| t > 0.0)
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
    fn detects_sandboxes_that_block_pkexec() {
        let free = "Name:\tapp\nNoNewPrivs:\t0\nSeccomp:\t0\n";
        let locked = "Name:\tapp\nNoNewPrivs:\t1\nSeccomp:\t2\n";
        assert_eq!(sandbox(false, free), Sandbox::None);
        assert_eq!(sandbox(false, ""), Sandbox::None);
        assert_eq!(sandbox(false, locked), Sandbox::Locked);
        assert_eq!(sandbox(true, locked), Sandbox::Flatpak);
    }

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

    fn table(parts: &[Vec<u8>]) -> Vec<Structure> {
        smbios::parse(&parts.concat())
    }

    fn module(locator: &str, size_mib: u16, total_width: u16) -> Vec<u8> {
        smbios::build(
            smbios::MEMORY_DEVICE,
            0x28,
            &[
                (0x08, &total_width.to_le_bytes()),
                (0x0A, &64u16.to_le_bytes()),
                (0x0C, &size_mib.to_le_bytes()),
                (0x0E, &[0x09]),
                (0x10, &[1]),
                (0x11, &[2]),
                (0x12, &[0x22]),
                (0x15, &6000u16.to_le_bytes()),
                (0x17, &[3]),
                (0x1A, &[4]),
                (0x1B, &[2]),
                (0x20, &5600u16.to_le_bytes()),
                (0x26, &1250u16.to_le_bytes()),
            ],
            &[locator, "BANK 0", "80AD", "HMCG88AGBUA081N"],
        )
    }

    #[test]
    fn builds_memory_slots_from_smbios() {
        let array = smbios::build(
            smbios::MEMORY_ARRAY,
            0x17,
            &[(0x05, &[3]), (0x06, &[0x06]), (0x07, &0x8000_0000u32.to_le_bytes()), (0x0F, &(192u64 << 30).to_le_bytes())],
            &[],
        );
        let structures = table(&[module("DIMM_A1", 0, 64), module("DIMM_A2", 16384, 72), array]);
        let memory = memory_node(&structures);
        assert_eq!(memory.children.len(), 2);
        assert_eq!(memory.size, Some((16u64 << 30) as f64));
        assert_eq!(memory.capacity, Some((192u64 << 30) as f64));
        assert_eq!(memory.config("slots"), Some("2"));
        assert_eq!(memory.config("used_slots"), Some("1"));
        assert_eq!(memory.config("ecc"), Some("multi-bit ECC"));

        let empty = &memory.children[0];
        assert_eq!(empty.description.as_deref(), Some("Empty slot"));
        assert_eq!(empty.config("state"), Some("empty"));
        assert_eq!(empty.config("slot"), Some("DIMM_A1"));

        let bank = &memory.children[1];
        assert!(bank.is_bank());
        assert_eq!(bank.description.as_deref(), Some("DDR5 DIMM 5600 MT/s"));
        assert_eq!(bank.vendor.as_deref(), Some("SK hynix"));
        assert_eq!(bank.product.as_deref(), Some("HMCG88AGBUA081N"));
        assert_eq!(bank.config("speed"), Some("6000 MT/s"));
        assert_eq!(bank.config("configured_speed"), Some("5600 MT/s"));
        assert_eq!(bank.config("rank"), Some("2"));
        assert_eq!(bank.config("voltage"), Some("1.25 V"));
        assert_eq!(bank.clock, Some(5600e6));
        assert_eq!(bank.width, Some(64));
        assert!(bank.caps.iter().any(|(k, _)| k == "ecc"));
    }

    #[test]
    fn falls_back_to_the_kernel_without_smbios() {
        let memory = memory_node(&[]);
        assert!(memory.children.is_empty());
        assert!(memory.size.is_some_and(|s| s > 0.0));
        assert_eq!(memory.config("slots"), None);
        assert!(memory_total().is_some_and(|t| t > 0.0));
    }

    #[test]
    fn applies_processor_socket_details() {
        let socket = smbios::build(
            smbios::PROCESSOR,
            0x28,
            &[(0x04, &[1]), (0x11, &[0x80 | 11]), (0x12, &100u16.to_le_bytes()), (0x20, &[2])],
            &["AM5", "CPU-SERIAL-1"],
        );
        let structures = table(&[socket]);
        let mut cpu = Node::new(Class::Processor, "cpu");
        apply_socket(&mut cpu, &structures[0]);
        assert_eq!(cpu.config("socket"), Some("AM5"));
        assert_eq!(cpu.config("voltage"), Some("1.1 V"));
        assert_eq!(cpu.clock, Some(100e6));
        assert_eq!(cpu.serial.as_deref(), Some("CPU-SERIAL-1"));
    }

    #[test]
    fn names_chassis_types() {
        assert_eq!(chassis_name(3), Some("Desktop"));
        assert_eq!(chassis_name(10), Some("Notebook"));
        assert_eq!(chassis_name(35), Some("Mini PC"));
        assert_eq!(chassis_name(2), None);
    }
}

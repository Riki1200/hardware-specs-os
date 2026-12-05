use std::collections::HashMap;
use std::fs;
use std::path::Path;

use super::edid::Edid;
use super::ids::ids;
use super::net;
use super::util::{exists, link_name, read, read_hex, read_num, subdirs, udev_block_properties, uevent};
use crate::format;
use crate::model::{AUDIO_JACK, Class, Node, Units};

const MAX_DEPTH: usize = 48;
const SKIP: &[&str] = &[
    "power",
    "driver",
    "subsystem",
    "firmware_node",
    "of_node",
    "msi_irqs",
    "queue",
    "mq",
    "queues",
    "statistics",
    "holders",
    "slaves",
    "trace",
    "integrity",
    "iommu",
    "iommu_group",
    "wakeup",
];
const EFI_SYSTEM_PARTITION: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";

pub struct Context {
    mounts: HashMap<String, Vec<Mount>>,
    addresses: HashMap<String, Vec<String>>,
    devicetree: bool,
}

struct Mount {
    point: String,
    fstype: String,
    options: String,
}

impl Context {
    pub fn new() -> Context {
        let mounts = parse_mounts(&fs::read_to_string("/proc/self/mounts").unwrap_or_default());
        Context { mounts, addresses: net::addresses(), devicetree: exists("/proc/device-tree") }
    }
}

fn parse_mounts(text: &str) -> HashMap<String, Vec<Mount>> {
    let mut mounts: HashMap<String, Vec<Mount>> = HashMap::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if let [source, point, fstype, options, ..] = fields[..]
            && source.starts_with("/dev/")
        {
            mounts.entry(source.to_string()).or_default().push(Mount {
                point: point.replace("\\040", " "),
                fstype: fstype.to_string(),
                options: options.to_string(),
            });
        }
    }
    mounts
}

pub fn scan(context: &Context, board: &mut Node, system: &mut Node) {
    for (name, path) in subdirs(Path::new("/sys/devices")) {
        if name == "system" || name == "virtual" || exists(path.join("perf_event_mux_interval_ms")) {
            continue;
        }
        let parent = if name.starts_with("pci") { &mut *board } else { &mut *system };
        walk(&path, parent, context, 0);
    }
    for (name, path) in subdirs(Path::new("/sys/devices/virtual/input")) {
        if name.starts_with("input")
            && let Some(node) = input(&path, system)
        {
            push_input(system, node);
        }
    }
}

fn walk(dir: &Path, parent: &mut Node, context: &Context, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for (name, path) in subdirs(dir) {
        if SKIP.contains(&name.as_str()) {
            continue;
        }
        match classify(&path, &name, parent, context) {
            Some(node) if node.is_evdev() => push_input(parent, node),
            Some(mut node) => {
                walk(&path, &mut node, context, depth + 1);
                parent.children.push(node);
            }
            None => walk(&path, parent, context, depth + 1),
        }
    }
}

fn push_input(parent: &mut Node, node: Node) {
    let same = |a: &Option<String>, b: &Option<String>| match (a, b) {
        (Some(a), Some(b)) => a == b || b.ends_with(a.as_str()) || a.ends_with(b.as_str()),
        _ => false,
    };
    if same(&parent.product, &node.product) {
        parent.logicalname.extend(node.logicalname);
    } else if let Some(sibling) = parent.children.iter_mut().find(|c| c.is_evdev() && same(&c.product, &node.product)) {
        sibling.logicalname.extend(node.logicalname);
    } else {
        parent.children.push(node);
    }
}

fn classify(path: &Path, name: &str, parent: &mut Node, context: &Context) -> Option<Node> {
    if !exists(path.join("uevent")) {
        return None;
    }
    match link_name(path.join("subsystem"))?.as_str() {
        "pci" => Some(pci(path, name)),
        "usb" if uevent(path).get("DEVTYPE").is_some_and(|t| t == "usb_device") => Some(usb(path, name)),
        "input" if name.starts_with("input") => input(path, parent),
        "block" => block(path, name, parent, context),
        "nvme" => {
            merge_nvme(path, name, parent);
            None
        }
        "net" => {
            merge_network(path, name, parent, context);
            None
        }
        "drm" if name.contains('-') => monitor(path, name),
        "sound" if name.starts_with("card") => {
            parent.logicalname.push(name.to_string());
            if let Some(id) = read(path.join("id")) {
                parent.set("soundcard", id);
            }
            None
        }
        "bluetooth" if !name.contains(':') => {
            parent.class = Class::Communication;
            parent.description = Some("Bluetooth wireless interface".into());
            parent.logicalname.push(name.to_string());
            parent.cap("bluetooth", "Bluetooth wireless radio");
            None
        }
        "power_supply" => power_supply(path, name),
        "mmc" => Some(mmc(path, name)),
        "pnp" => pnp(path, name),
        "pcmcia" => Some(pcmcia(path, name)),
        "virtio" => Some(virtio(path, name)),
        "thunderbolt" if exists(path.join("device_name")) => Some(thunderbolt(path, name)),
        "platform" | "i2c" | "spi" | "amba" | "sdio" if context.devicetree => devicetree(path, name),
        _ => None,
    }
}

fn driver(path: &Path) -> Option<String> {
    link_name(path.join("driver"))
}

fn set_driver(node: &mut Node, path: &Path) {
    if let Some(driver) = driver(path) {
        if let Some(version) = read(format!("/sys/module/{}/version", driver.replace('-', "_"))) {
            node.set("driverversion", version);
        }
        node.set("driver", driver);
    }
}

fn pci_class(base: u8) -> Class {
    match base {
        0x01 => Class::Storage,
        0x02 | 0x0d => Class::Network,
        0x03 => Class::Display,
        0x04 => Class::Multimedia,
        0x05 => Class::Memory,
        0x06 => Class::Bridge,
        0x07 | 0x0f => Class::Communication,
        0x09 => Class::Input,
        0x0b => Class::Processor,
        0x0c => Class::Bus,
        _ => Class::Generic,
    }
}

fn pci(path: &Path, name: &str) -> Node {
    let ids = ids();
    let vendor = read_hex(path.join("vendor")).unwrap_or(0) as u16;
    let device = read_hex(path.join("device")).unwrap_or(0) as u16;
    let code = read_hex(path.join("class")).unwrap_or(0);
    let [_, base, sub, interface] = code.to_be_bytes();
    let class = pci_class(base);
    let mut node = Node::new(class, class.as_str());
    node.businfo = Some(format!("pci@{name}"));
    node.vendor = Some(ids.pci_vendor(vendor).unwrap_or_else(|| format!("Vendor {vendor:04x}")));
    node.product = Some(ids.pci_device(vendor, device).unwrap_or_else(|| format!("Device {vendor:04x}:{device:04x}")));
    if let Some((description, programming)) = ids.pci_class(base, sub, interface) {
        node.description = Some(description);
        if let Some(p) = programming {
            node.cap(&p.to_lowercase().replace(' ', "_"), &p);
        }
    }
    node.version = read(path.join("revision")).map(|r| r.trim_start_matches("0x").to_string());
    node.set("pciid", format!("{vendor:04x}:{device:04x}"));

    let sub_vendor = read_hex(path.join("subsystem_vendor")).unwrap_or(0) as u16;
    let sub_device = read_hex(path.join("subsystem_device")).unwrap_or(0) as u16;
    if sub_vendor != 0 && sub_vendor != 0xffff {
        let vendor_name = ids.pci_vendor(sub_vendor);
        let subsystem = match ids.pci_subsystem(vendor, device, sub_vendor, sub_device) {
            Some(model) => Some(format!("{} {model}", vendor_name.unwrap_or_default()).trim().to_string()),
            None => vendor_name.map(|v| format!("{v} [{sub_device:04x}]")),
        };
        if let Some(subsystem) = subsystem {
            node.set("subsystem", subsystem);
        }
    }
    set_driver(&mut node, path);
    if let Some(irq) = read(path.join("irq")).filter(|i| i != "0") {
        node.set("irq", irq);
    }
    pcie_link(&mut node, path);
    if exists(path.join("msi_irqs")) {
        node.cap("msi", "Message Signalled Interrupts");
    }
    if read(path.join("boot_vga")).as_deref() == Some("1") {
        node.set("boot_vga", "yes");
    }
    if let Some(vram) = read_num::<f64>(path.join("mem_info_vram_total")) {
        node.size = Some(vram);
        node.units = Units::Bytes;
        if let Some(gtt) = read_num::<f64>(path.join("mem_info_gtt_total")) {
            node.set("gtt", format::bytes(gtt));
        }
        if let Some(vendor) = read(path.join("mem_info_vram_vendor")) {
            node.set("vram_vendor", vendor);
        }
    }
    node
}

fn pcie_link(node: &mut Node, path: &Path) {
    let (Some(speed), Some(width)) = (read(path.join("current_link_speed")), read(path.join("current_link_width"))) else {
        return;
    };
    if speed == "Unknown" || width == "0" {
        return;
    }
    let current = format!("{} x{width}", speed.replace(" PCIe", ""));
    node.set("pcie", &current);
    if let (Some(max_speed), Some(max_width)) = (read(path.join("max_link_speed")), read(path.join("max_link_width"))) {
        let max = format!("{} x{max_width}", max_speed.replace(" PCIe", ""));
        if max != current {
            node.set("pcie_max", max);
        }
    }
    node.cap("pciexpress", "PCI Express");
}

fn usb(path: &Path, name: &str) -> Node {
    let ids = ids();
    let vendor = read_hex(path.join("idVendor")).unwrap_or(0) as u16;
    let product = read_hex(path.join("idProduct")).unwrap_or(0) as u16;
    let device_class = read_hex(path.join("bDeviceClass")).unwrap_or(0) as u8;
    let root_hub = name.starts_with("usb");

    let mut interface_classes = Vec::new();
    let mut drivers: Vec<String> = Vec::new();
    for (interface, interface_path) in subdirs(path) {
        if !interface.contains(':') {
            continue;
        }
        if let Some(class) = read_hex(interface_path.join("bInterfaceClass")) {
            interface_classes.push(class as u8);
        }
        if let Some(driver) = driver(&interface_path).filter(|d| !drivers.contains(d)) {
            drivers.push(driver);
        }
    }
    let effective = if matches!(device_class, 0x00 | 0xef) {
        [0x01, 0x0e, 0x08, 0xe0, 0x02, 0x07, 0x03, 0x09]
            .into_iter()
            .find(|c| interface_classes.contains(c))
            .or(interface_classes.first().copied())
            .unwrap_or(0xff)
    } else {
        device_class
    };
    let (class, description) = match effective {
        0x09 if root_hub => (Class::Bus, "USB root hub"),
        0x09 => (Class::Bus, "USB hub"),
        0x01 => (Class::Multimedia, "USB audio device"),
        0x0e => (Class::Multimedia, "USB camera"),
        0x06 => (Class::Multimedia, "USB imaging device"),
        0x10 => (Class::Multimedia, "USB audio/video device"),
        0x08 => (Class::Storage, "USB mass storage"),
        0xe0 => (Class::Communication, "Bluetooth wireless interface"),
        0x02 | 0x0a => (Class::Communication, "USB communications device"),
        0x07 => (Class::Printer, "USB printer"),
        0x03 => (Class::Input, "Human interface device"),
        0x0b => (Class::Generic, "Smart card reader"),
        _ => (Class::Generic, "USB device"),
    };
    let mut node = Node::new(class, if root_hub { "usbhost" } else { "usb" });
    node.description = Some(description.into());
    node.product = read(path.join("product")).or_else(|| ids.usb_product(vendor, product));
    node.vendor = read(path.join("manufacturer")).or_else(|| ids.usb_vendor(vendor));
    if node.vendor.as_deref().is_some_and(|v| v.starts_with("Linux ")) {
        node.vendor = Some("Linux Foundation".into());
    }
    if let Some(model) = ids.usb_product(vendor, product).filter(|m| Some(m) != node.product.as_ref()) {
        node.set("model", model);
    }
    node.serial = read(path.join("serial")).filter(|s| !root_hub && s.len() > 2);
    node.version = read(path.join("bcdDevice")).map(|bcd| {
        let digits = bcd.trim_start_matches('0');
        match digits.len() {
            0..=2 => format!("0.{digits:0>2}"),
            n => format!("{}.{}", &digits[..n - 2], &digits[n - 2..]),
        }
    });
    let bus = read(path.join("busnum")).unwrap_or_default();
    node.businfo = Some(match read(path.join("devpath")).filter(|_| !root_hub) {
        Some(devpath) => format!("usb@{bus}:{devpath}"),
        None => format!("usb@{bus}"),
    });
    node.set("usbid", format!("{vendor:04x}:{product:04x}"));
    if let Some(speed) = read(path.join("speed")) {
        node.set("speed", format!("{speed} Mbit/s"));
    }
    if let Some(power) = read(path.join("bMaxPower")).filter(|p| p != "0mA") {
        node.set("maxpower", power);
    }
    if let Some(ports) = read(path.join("maxchild")).filter(|p| p != "0") {
        node.set("slots", ports);
    }
    if !drivers.is_empty() {
        node.set("driver", drivers.join(", "));
    }
    if let Some(version) = read(path.join("version")) {
        let version = version.trim();
        node.cap(&format!("usb-{version}"), &format!("USB {}", version.trim_end_matches('0').trim_end_matches('.')));
    }
    if read(path.join("removable")).as_deref() == Some("removable") {
        node.cap("removable", "Removable");
    }
    node
}

fn input(path: &Path, parent: &Node) -> Option<Node> {
    let mut node = Node::new(Class::Input, "input");
    node.product = read(path.join("name"));
    node.product.as_ref()?;
    let mut handlers = Vec::new();
    for (handler, _) in subdirs(path) {
        if ["event", "mouse", "js"].iter().any(|p| handler.starts_with(p)) {
            node.logicalname.push(format!("/dev/input/{handler}"));
            handlers.push(handler);
        }
    }
    let bus = match read_hex(path.join("id/bustype")).unwrap_or(0) {
        0x01 => "PCI",
        0x03 => "USB",
        0x05 => "Bluetooth",
        0x06 => "Virtual",
        0x10 => "ISA",
        0x11 => "PS/2",
        0x18 => "I2C",
        0x19 => "Host",
        0x1c => "SPI",
        _ => "",
    };
    if !bus.is_empty() {
        node.set("bus", bus);
    }
    let product = node.product.as_deref().unwrap_or_default().to_lowercase();
    let description = if parent.class == Class::Multimedia {
        AUDIO_JACK
    } else if handlers.iter().any(|h| h.starts_with("js")) {
        "Game controller"
    } else if handlers.iter().any(|h| h.starts_with("mouse")) {
        "Mouse"
    } else if product.contains("keyboard") {
        "Keyboard"
    } else if product.contains("button") {
        "Button"
    } else {
        "Input device"
    };
    node.description = Some(description.into());
    Some(node)
}

fn merge_nvme(path: &Path, name: &str, parent: &mut Node) {
    if let Some(model) = read(path.join("model")) {
        parent.product = Some(model);
    }
    if let Some(serial) = read(path.join("serial")) {
        parent.serial = Some(serial);
    }
    if let Some(firmware) = read(path.join("firmware_rev")) {
        parent.version = Some(firmware);
    }
    parent.description = Some("NVMe device".into());
    parent.logicalname.push(format!("/dev/{name}"));
    for key in ["state", "transport"] {
        if let Some(value) = read(path.join(key)) {
            parent.set(key, value);
        }
    }
}

fn block(path: &Path, name: &str, parent: &Node, context: &Context) -> Option<Node> {
    if ["loop", "ram", "zram", "dm-", "md", "nbd"].iter().any(|p| name.starts_with(p)) {
        return None;
    }
    let sectors = read_num::<f64>(path.join("size")).unwrap_or(0.0);
    let udev = read(path.join("dev")).map(|d| udev_block_properties(&d)).unwrap_or_default();
    let mut node = match uevent(path).get("DEVTYPE").map(String::as_str) {
        Some("disk") => disk(path, name, parent, &udev),
        Some("partition") => partition(path, name, context, &udev),
        _ => return None,
    };
    node.logicalname.insert(0, format!("/dev/{name}"));
    if sectors > 0.0 {
        node.size = Some(sectors * 512.0);
        node.units = Units::Bytes;
    }
    Some(node)
}

fn udev_value(udev: &HashMap<String, String>, key: &str) -> Option<String> {
    udev.get(key).filter(|v| !v.is_empty()).cloned()
}

fn disk(path: &Path, name: &str, parent: &Node, udev: &HashMap<String, String>) -> Node {
    let mut node = Node::new(Class::Disk, "disk");
    let device = path.join("device");
    let vendor = read(device.join("vendor"));
    let integrated = name.starts_with("nvme") || name.starts_with("mmcblk");
    let description = if name.starts_with("nvme") {
        "NVMe disk"
    } else if name.starts_with("sr") {
        "Optical drive"
    } else if name.starts_with("mmcblk") {
        "SD/MMC card"
    } else if name.starts_with("vd") {
        "Virtio disk"
    } else if name.starts_with("xvd") {
        "Xen virtual disk"
    } else if parent.is_usb() {
        "USB disk"
    } else if vendor.as_deref() == Some("ATA") {
        "ATA disk"
    } else {
        "SCSI disk"
    };
    node.description = Some(description.into());
    if !integrated {
        node.product = read(device.join("model")).or_else(|| udev_value(udev, "ID_MODEL").map(|m| m.replace('_', " ")));
        node.vendor = vendor.filter(|v| v != "ATA");
        node.version = read(device.join("rev"));
        node.serial = udev_value(udev, "ID_SERIAL_SHORT");
    }
    match read(path.join("queue/rotational")).as_deref() {
        Some("1") if !name.starts_with("sr") => node.set("media", "HDD"),
        Some("0") => node.set("media", "SSD"),
        _ => {}
    }
    if read(path.join("removable")).as_deref() == Some("1") {
        node.cap("removable", "Removable media");
        if read_num::<f64>(path.join("size")).unwrap_or(0.0) == 0.0 {
            node.set("state", "no media");
        }
    }
    if let Some(table) = udev_value(udev, "ID_PART_TABLE_TYPE") {
        node.cap(&format!("partitioned:{table}"), &format!("{} partition table", table.to_uppercase()));
        node.set("partition_table", table.to_uppercase());
    }
    if let Some(guid) = udev_value(udev, "ID_PART_TABLE_UUID") {
        node.set("guid", guid);
    }
    if let Some(wwid) = read(path.join("wwid")) {
        node.set("wwid", wwid);
    }
    if let Some(sector) = read(path.join("queue/logical_block_size")) {
        node.set("logicalsectorsize", sector);
    }
    node
}

fn partition(path: &Path, name: &str, context: &Context, udev: &HashMap<String, String>) -> Node {
    let number = read(path.join("partition")).unwrap_or_default();
    let mut node = Node::new(Class::Volume, format!("volume:{number}"));
    let fstype = udev_value(udev, "ID_FS_TYPE");
    let part_type = udev_value(udev, "ID_PART_ENTRY_TYPE").unwrap_or_default().to_lowercase();
    let description = if part_type == EFI_SYSTEM_PARTITION {
        "EFI system partition".to_string()
    } else {
        match fstype.as_deref() {
            Some("btrfs") => "Btrfs volume".into(),
            Some(ext @ ("ext2" | "ext3" | "ext4")) => format!("{} volume", ext.to_uppercase()),
            Some("xfs") => "XFS volume".into(),
            Some("vfat") => "FAT volume".into(),
            Some("exfat") => "exFAT volume".into(),
            Some("ntfs") => "NTFS volume".into(),
            Some("swap") => "Swap space".into(),
            Some("crypto_LUKS") => "Encrypted volume".into(),
            Some("LVM2_member") => "LVM physical volume".into(),
            Some("zfs_member") => "ZFS volume".into(),
            Some("linux_raid_member") => "RAID member".into(),
            Some("iso9660") => "ISO 9660 image".into(),
            Some(other) => format!("{other} volume"),
            None => "Partition".into(),
        }
    };
    node.description = Some(description);
    node.version = udev_value(udev, "ID_FS_VERSION");
    if let Some(fstype) = &fstype {
        node.set("filesystem", fstype);
        if fstype == "crypto_LUKS" {
            node.cap("encrypted", "Encrypted volume");
        }
    }
    if let Some(label) = udev_value(udev, "ID_FS_LABEL") {
        node.set("label", label);
    }
    if let Some(entry) = udev_value(udev, "ID_PART_ENTRY_NAME") {
        node.set("name", entry.replace("\\x20", " "));
    }
    if let Some(uuid) = udev_value(udev, "ID_FS_UUID") {
        node.set("uuid", uuid);
    }
    if let Some(mounts) = context.mounts.get(&format!("/dev/{name}"))
        && let Some(first) = mounts.first()
    {
        let points: Vec<&str> = mounts.iter().map(|m| m.point.as_str()).collect();
        node.set("mountpoint", points.join(", "));
        node.set("mount.fstype", &first.fstype);
        node.set("mount.options", &first.options);
        node.cap("mounted", "Mounted");
    }
    node
}

fn mmc(path: &Path, name: &str) -> Node {
    let kind = read(path.join("type")).unwrap_or_default();
    let class = if kind == "SDIO" { Class::Generic } else { Class::Storage };
    let mut node = Node::new(class, "mmc");
    node.description = Some(match kind.as_str() {
        "SD" => "SD card".into(),
        "MMC" => "eMMC storage".into(),
        "SDIO" => "SDIO device".into(),
        other => format!("{other} card"),
    });
    node.product = read(path.join("name"));
    node.serial = read(path.join("serial"));
    node.businfo = Some(format!("mmc@{name}"));
    for key in ["date", "manfid"] {
        if let Some(value) = read(path.join(key)) {
            node.set(key, value);
        }
    }
    set_driver(&mut node, path);
    node
}

fn merge_network(path: &Path, name: &str, parent: &mut Node, context: &Context) {
    if parent.class == Class::System || parent.businfo.is_none() {
        return;
    }
    parent.logicalname.push(name.to_string());
    if let Some(mac) = read(path.join("address")).filter(|a| a != "00:00:00:00:00:00") {
        parent.serial = Some(mac);
    }
    let wireless = exists(path.join("wireless")) || exists(path.join("phy80211"));
    if parent.class != Class::Communication {
        parent.class = Class::Network;
        parent.description = Some(if wireless { "Wireless interface" } else { "Ethernet interface" }.into());
    }
    if wireless {
        parent.set("wireless", "IEEE 802.11");
        parent.cap("wireless", "Wireless-LAN");
    } else {
        parent.cap("ethernet", "Ethernet");
        parent.cap("physical", "Physical interface");
    }
    if let Some(speed) = read_num::<i64>(path.join("speed")).filter(|&s| s > 0) {
        parent.size = Some(speed as f64 * 1e6);
        parent.units = Units::BitsPerSecond;
    }
    let link = read(path.join("carrier")).as_deref() == Some("1");
    parent.set("link", if link { "yes" } else { "no" });
    if let Some(duplex) = read(path.join("duplex")).filter(|_| link) {
        parent.set("duplex", format!("{duplex} duplex"));
    }
    if let Some(mtu) = read(path.join("mtu")) {
        parent.set("mtu", mtu);
    }
    if let Some(addresses) = context.addresses.get(name) {
        parent.set("ip", addresses.join(", "));
    }
    if let Some(info) = net::driver_info(name) {
        for (key, value) in [("driver", info.driver), ("driverversion", info.version), ("firmware", info.firmware)] {
            if let Some(value) = value {
                parent.set(key, value);
            }
        }
    }
}

fn monitor(path: &Path, name: &str) -> Option<Node> {
    if read(path.join("status")).as_deref() != Some("connected") {
        return None;
    }
    let connector = name.split_once('-').map_or(name, |(_, c)| c);
    let mut node = Node::new(Class::Monitor, "monitor");
    node.description = Some("Monitor".into());
    node.logicalname.push(connector.to_string());
    node.set("connector", connector);
    match Edid::parse(&fs::read(path.join("edid")).unwrap_or_default()) {
        Some(edid) => describe_monitor(&mut node, &edid),
        None => node.product = Some(format!("Monitor on {connector}")),
    }
    let modes = fs::read_to_string(path.join("modes")).unwrap_or_default();
    let mut unique: Vec<&str> = Vec::new();
    for mode in modes.lines() {
        if !unique.contains(&mode) {
            unique.push(mode);
        }
    }
    if let Some(largest) = unique.first() {
        node.set("modes", unique.len().to_string());
        node.set("max_mode", *largest);
    }
    Some(node)
}

fn describe_monitor(node: &mut Node, edid: &Edid) {
    let code = &edid.vendor_code;
    node.vendor = Some(ids().pnp_vendor(code).unwrap_or_else(|| code.clone()));
    node.product = Some(edid.name.clone().unwrap_or_else(|| format!("{code}{:04X}", edid.product_code)));
    node.serial = edid.serial.clone().or_else(|| (edid.serial_number != 0).then(|| edid.serial_number.to_string()));
    if let Some(mode) = &edid.preferred {
        node.set("resolution", format!("{} × {}", mode.width, mode.height));
        node.set("refresh", format!("{:.2} Hz", mode.refresh));
    }
    if let Some(diagonal) = edid.diagonal_inches() {
        node.set("diagonal", format!("{diagonal:.1}\""));
        node.set("physical", format!("{} × {} cm", edid.width_cm, edid.height_cm));
    }
    if let Some(year) = edid.year {
        node.set("year", year.to_string());
    }
    if let Some(week) = edid.week {
        node.set("week", week.to_string());
    }
    node.set("edid", &edid.version);
    node.set("pnpid", format!("{code}{:04X}", edid.product_code));
}

fn power_supply(path: &Path, name: &str) -> Option<Node> {
    let peripheral = read(path.join("scope")).as_deref() == Some("Device");
    let mut node = match read(path.join("type"))?.as_str() {
        "Battery" => {
            let mut node = Node::new(Class::Power, "battery");
            node.description = Some(if peripheral { "Device battery" } else { "Battery" }.into());
            node
        }
        "UPS" => {
            let mut node = Node::new(Class::Power, "ups");
            node.description = Some("UPS".into());
            node
        }
        "Mains" => {
            let mut node = Node::new(Class::Power, "ac");
            node.description = Some("AC adapter".into());
            node.product = Some(name.to_string());
            let online = read(path.join("online")).as_deref() == Some("1");
            node.set("online", if online { "connected" } else { "disconnected" });
            return Some(node);
        }
        _ => return None,
    };
    node.product = read(path.join("model_name")).or_else(|| Some(name.to_string()));
    node.vendor = read(path.join("manufacturer"));
    node.serial = read(path.join("serial_number"));
    if let Some(capacity) = read(path.join("capacity")) {
        node.set("charge", format!("{capacity} %"));
    } else if let Some(level) = read(path.join("capacity_level")) {
        node.set("charge", level.to_lowercase());
    }
    if let Some(status) = read(path.join("status")) {
        node.set("status", status.to_lowercase());
    }
    if let Some(technology) = read(path.join("technology")) {
        node.set("technology", technology);
    }
    if let Some(cycles) = read(path.join("cycle_count")).filter(|c| c != "0") {
        node.set("cycles", cycles);
    }
    let energy =
        [("energy_full_design", "energy_full", Units::MilliwattHours), ("charge_full_design", "charge_full", Units::MilliampHours)];
    if let Some((design, full, units)) = energy.into_iter().find(|(design, ..)| exists(path.join(design))) {
        node.capacity = read_num::<f64>(path.join(design)).map(|v| (v / 1000.0).round());
        node.size = read_num::<f64>(path.join(full)).map(|v| (v / 1000.0).round());
        node.units = units;
    }
    if let (Some(full), Some(design)) = (node.size, node.capacity.filter(|&d| d > 0.0)) {
        node.set("health", format!("{:.0} %", full / design * 100.0));
    }
    Some(node)
}

fn pnp(path: &Path, name: &str) -> Option<Node> {
    let driver = driver(path)?;
    let id = read(path.join("id"))?.lines().next()?.to_string();
    let (class, description) = match id.get(..6).unwrap_or(&id) {
        "PNP050" => (Class::Communication, "Serial port"),
        "PNP040" => (Class::Communication, "Parallel port"),
        "PNP030" => (Class::Input, "PS/2 keyboard controller"),
        "PNP0F1" => (Class::Input, "PS/2 mouse port"),
        "PNP0B0" => (Class::Generic, "Real-time clock"),
        "PNP070" => (Class::Storage, "Floppy controller"),
        "PNP080" => (Class::Multimedia, "System speaker"),
        "PNP010" => (Class::Generic, "System timer"),
        "PNPB02" => (Class::Multimedia, "ISA sound card"),
        _ => (Class::Generic, "PnP device"),
    };
    let mut node = Node::new(class, format!("pnp{name}"));
    node.product = Some(format!("{description} ({id})"));
    node.description = Some(description.into());
    node.businfo = Some(format!("pnp@{name}"));
    node.set("driver", driver);
    node.cap("pnp", "Plug-and-Play");
    Some(node)
}

fn pcmcia(path: &Path, name: &str) -> Node {
    let mut node = Node::new(Class::Generic, "pcmcia");
    node.description = Some("PCMCIA/CardBus card".into());
    let ids: Vec<String> = (1..=4).filter_map(|i| read(path.join(format!("prod_id{i}")))).collect();
    node.vendor = ids.first().cloned();
    node.product = if ids.len() > 1 { Some(ids[1..].join(" ")) } else { ids.first().cloned() };
    node.businfo = Some(format!("pcmcia@{name}"));
    set_driver(&mut node, path);
    node
}

fn virtio(path: &Path, name: &str) -> Node {
    let (class, description) = match read_hex(path.join("device")).unwrap_or(0) {
        1 => (Class::Network, "Virtio network"),
        2 => (Class::Storage, "Virtio block"),
        3 => (Class::Communication, "Virtio console"),
        4 => (Class::Generic, "Virtio RNG"),
        5 => (Class::Memory, "Virtio memory balloon"),
        8 => (Class::Storage, "Virtio SCSI"),
        9 => (Class::Storage, "9P filesystem"),
        16 => (Class::Display, "Virtio GPU"),
        18 => (Class::Input, "Virtio input"),
        19 => (Class::Communication, "Virtio socket"),
        25 => (Class::Multimedia, "Virtio sound"),
        26 => (Class::Storage, "Virtiofs"),
        _ => (Class::Generic, "Virtio device"),
    };
    let mut node = Node::new(class, "virtio");
    node.description = Some(description.into());
    node.product = Some(description.into());
    node.vendor = Some("Virtual I/O".into());
    node.businfo = Some(format!("virtio@{name}"));
    set_driver(&mut node, path);
    node
}

fn thunderbolt(path: &Path, name: &str) -> Node {
    let mut node = Node::new(Class::Bus, "thunderbolt");
    node.description = Some("Thunderbolt/USB4 device".into());
    node.product = read(path.join("device_name"));
    node.vendor = read(path.join("vendor_name"));
    node.serial = read(path.join("unique_id"));
    node.businfo = Some(format!("thunderbolt@{name}"));
    if let Some(generation) = read(path.join("generation")) {
        node.set("generation", generation);
    }
    node
}

fn devicetree(path: &Path, name: &str) -> Option<Node> {
    let driver = driver(path)?;
    let raw = fs::read(path.join("of_node/compatible")).ok()?;
    let compatible: Vec<String> = String::from_utf8_lossy(&raw).split('\0').filter(|s| !s.is_empty()).map(str::to_string).collect();
    let first = compatible.first()?.clone();
    let function = name.rsplit('.').next().unwrap_or_default();
    let haystack = format!("{first} {driver} {function}").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| haystack.contains(w));
    let class = if has(&["gpu", "display", "hdmi", "vop"]) {
        Class::Display
    } else if has(&["eth", "gmac", "wlan", "wifi"]) {
        Class::Network
    } else if has(&["sdhci", "mmc", "sata", "nvme", "ufs"]) {
        Class::Storage
    } else if has(&["usb", "xhci", "ehci", "dwc"]) {
        Class::Bus
    } else if has(&["audio", "sound", "i2s", "codec"]) {
        Class::Multimedia
    } else if has(&["pcie"]) {
        Class::Bridge
    } else {
        Class::Generic
    };
    let mut node = Node::new(class, "devicetree");
    let (vendor, model) = first.split_once(',').unwrap_or(("", &first));
    node.vendor = (!vendor.is_empty()).then(|| vendor.to_string());
    node.product = Some(model.to_string());
    node.description = Some(name.rsplit('.').next().unwrap_or(name).to_string());
    node.businfo = Some(format!("devicetree@{name}"));
    node.set("driver", driver);
    node.set("compatible", compatible.join(", "));
    Some(node)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn context(mounts: &str, addresses: &[(&str, &str)]) -> Context {
        Context {
            mounts: parse_mounts(mounts),
            addresses: addresses.iter().map(|(name, ip)| ((*name).to_string(), vec![(*ip).to_string()])).collect(),
            devicetree: false,
        }
    }

    fn usb_node(name: &str, bus_class: &str) -> Node {
        let mut node = Node::new(Class::Bus, "usb");
        node.businfo = Some(format!("usb@{name}"));
        node.description = Some(bus_class.into());
        node
    }

    #[test]
    fn parses_mount_table() {
        let mounts = parse_mounts(
            "/dev/nvme0n1p3 / btrfs rw,relatime 0 0\n\
             /dev/nvme0n1p3 /home btrfs rw 0 0\n\
             /dev/sdb1 /media/My\\040Disk vfat ro 0 0\n\
             proc /proc proc rw 0 0\n",
        );
        assert_eq!(mounts.len(), 2);
        let root: Vec<&str> = mounts["/dev/nvme0n1p3"].iter().map(|m| m.point.as_str()).collect();
        assert_eq!(root, ["/", "/home"]);
        let usb = &mounts["/dev/sdb1"][0];
        assert_eq!((usb.point.as_str(), usb.fstype.as_str(), usb.options.as_str()), ("/media/My Disk", "vfat", "ro"));
    }

    #[test]
    fn classifies_usb_devices_by_interface() {
        let dir = TempDir::new();
        dir.files(
            "1-4",
            &[
                ("idVendor", "046d"),
                ("idProduct", "c53f"),
                ("bDeviceClass", "00"),
                ("bcdDevice", "0210"),
                ("product", "USB Receiver"),
                ("manufacturer", "Logitech"),
                ("busnum", "1"),
                ("devpath", "4"),
                ("speed", "12"),
                ("bMaxPower", "98mA"),
                ("version", " 2.00"),
                ("removable", "removable"),
            ],
        )
        .file("1-4/1-4:1.0/bInterfaceClass", "03")
        .link("1-4/1-4:1.0/driver", "../../../bus/usb/drivers/usbhid")
        .file("1-4/1-4:1.1/bInterfaceClass", "03");

        let node = usb(&dir.join("1-4"), "1-4");
        assert_eq!(node.class, Class::Input);
        assert_eq!(node.description.as_deref(), Some("Human interface device"));
        assert_eq!(node.product.as_deref(), Some("USB Receiver"));
        assert_eq!(node.vendor.as_deref(), Some("Logitech"));
        assert_eq!(node.version.as_deref(), Some("2.10"));
        assert_eq!(node.businfo.as_deref(), Some("usb@1:4"));
        assert_eq!(node.config("usbid"), Some("046d:c53f"));
        assert_eq!(node.config("speed"), Some("12 Mbit/s"));
        assert_eq!(node.config("maxpower"), Some("98mA"));
        assert_eq!(node.config("driver"), Some("usbhid"));
        assert!(node.caps.iter().any(|(k, _)| k == "usb-2.00"));
        assert!(node.caps.iter().any(|(k, _)| k == "removable"));
    }

    #[test]
    fn prefers_audio_over_hid_interfaces_and_names_root_hubs() {
        let dir = TempDir::new();
        dir.files("1-2", &[("idVendor", "1234"), ("idProduct", "0001"), ("bDeviceClass", "00")])
            .file("1-2/1-2:1.0/bInterfaceClass", "03")
            .file("1-2/1-2:1.1/bInterfaceClass", "01");
        let headset = usb(&dir.join("1-2"), "1-2");
        assert_eq!((headset.class, headset.description.as_deref()), (Class::Multimedia, Some("USB audio device")));

        dir.files(
            "usb1",
            &[
                ("idVendor", "1d6b"),
                ("idProduct", "0002"),
                ("bDeviceClass", "09"),
                ("manufacturer", "Linux 6.1 xhci-hcd"),
                ("busnum", "1"),
                ("maxchild", "12"),
                ("serial", "0000:00:14.0"),
            ],
        );
        let hub = usb(&dir.join("usb1"), "usb1");
        assert_eq!(hub.id, "usbhost");
        assert_eq!((hub.class, hub.description.as_deref()), (Class::Bus, Some("USB root hub")));
        assert_eq!(hub.vendor.as_deref(), Some("Linux Foundation"));
        assert_eq!(hub.serial, None);
        assert_eq!(hub.businfo.as_deref(), Some("usb@1"));
        assert_eq!(hub.config("slots"), Some("12"));
    }

    #[test]
    fn describes_input_devices() {
        let dir = TempDir::new();
        let keyboard = Node::new(Class::Input, "usb");
        let cases = [
            ("mouse", "Logitech G305", &["event4", "mouse1"][..], &keyboard, "Mouse"),
            ("pad", "Xbox Wireless Controller", &["event7", "js0"][..], &keyboard, "Game controller"),
            ("kbd", "Keychron K2 Keyboard", &["event3"][..], &keyboard, "Keyboard"),
            ("power", "Power Button", &["event0"][..], &keyboard, "Button"),
            ("other", "Some Sensor", &["event9"][..], &keyboard, "Input device"),
        ];
        for (dir_name, name, handlers, parent, expected) in cases {
            dir.file(&format!("{dir_name}/name"), name).file(&format!("{dir_name}/id/bustype"), "0003");
            for handler in handlers {
                dir.dir(&format!("{dir_name}/{handler}"));
            }
            let node = input(&dir.join(dir_name), parent).expect("input node");
            assert_eq!(node.description.as_deref(), Some(expected), "{name}");
            assert_eq!(node.config("bus"), Some("USB"));
            assert!(node.logicalname.iter().all(|l| l.starts_with("/dev/input/")));
        }

        let audio = Node::new(Class::Multimedia, "multimedia");
        dir.file("jack/name", "HDA Intel PCH Headphone");
        let jack = input(&dir.join("jack"), &audio).expect("jack node");
        assert!(jack.is_audio_jack());

        assert!(input(&dir.join("missing"), &keyboard).is_none());
    }

    #[test]
    fn merges_duplicate_input_devices() {
        let mut parent = Node::new(Class::Input, "usb");
        parent.product = Some("Logitech G305".into());
        let mut same = Node::new(Class::Input, "input");
        same.product = Some("G305".into());
        same.logicalname = vec!["/dev/input/event4".into()];
        push_input(&mut parent, same);
        assert!(parent.children.is_empty());
        assert_eq!(parent.logicalname, ["/dev/input/event4"]);

        for event in ["event5", "event6"] {
            let mut keys = Node::new(Class::Input, "input");
            keys.product = Some("Keychron K2".into());
            keys.logicalname = vec![format!("/dev/input/{event}")];
            push_input(&mut parent, keys);
        }
        assert_eq!(parent.children.len(), 1);
        assert_eq!(parent.children[0].logicalname, ["/dev/input/event5", "/dev/input/event6"]);
    }

    #[test]
    fn describes_disks() {
        let dir = TempDir::new();
        let controller = Node::new(Class::Storage, "storage");
        dir.file("nvme0n1/queue/rotational", "0").file("nvme0n1/queue/logical_block_size", "512");
        let mut udev = HashMap::new();
        udev.insert("ID_PART_TABLE_TYPE".to_string(), "gpt".to_string());
        let nvme = disk(&dir.join("nvme0n1"), "nvme0n1", &controller, &udev);
        assert_eq!(nvme.description.as_deref(), Some("NVMe disk"));
        assert_eq!(nvme.product, None);
        assert_eq!(nvme.config("media"), Some("SSD"));
        assert_eq!(nvme.config("partition_table"), Some("GPT"));
        assert_eq!(nvme.config("logicalsectorsize"), Some("512"));

        dir.files("sda/device", &[("vendor", "ATA"), ("model", "WDC WD10EZEX"), ("rev", "1A01")]).file("sda/queue/rotational", "1");
        let ata = disk(&dir.join("sda"), "sda", &controller, &HashMap::new());
        assert_eq!(ata.description.as_deref(), Some("ATA disk"));
        assert_eq!(ata.vendor, None);
        assert_eq!(ata.product.as_deref(), Some("WDC WD10EZEX"));
        assert_eq!(ata.config("media"), Some("HDD"));

        let usb_parent = usb_node("1-3", "USB mass storage");
        dir.files("sdb", &[("removable", "1"), ("size", "0")]).file("sdb/device/vendor", "Generic");
        let reader = disk(&dir.join("sdb"), "sdb", &usb_parent, &HashMap::new());
        assert_eq!(reader.description.as_deref(), Some("USB disk"));
        assert_eq!(reader.config("state"), Some("no media"));

        for (name, expected) in [
            ("sr0", "Optical drive"),
            ("mmcblk0", "SD/MMC card"),
            ("vda", "Virtio disk"),
            ("xvda", "Xen virtual disk"),
            ("sdc", "SCSI disk"),
        ] {
            let node = disk(&dir.join(name), name, &controller, &HashMap::new());
            assert_eq!(node.description.as_deref(), Some(expected), "{name}");
        }
    }

    #[test]
    fn describes_partitions_and_mount_points() {
        let dir = TempDir::new();
        let ctx = context("/dev/sda1 /boot/efi vfat rw 0 0\n/dev/sda2 / ext4 rw,noatime 0 0\n", &[]);
        let udev = |entries: &[(&str, &str)]| -> HashMap<String, String> {
            entries.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
        };
        dir.file("sda1/partition", "1").file("sda2/partition", "2").file("sda3/partition", "3");

        let efi = partition(
            &dir.join("sda1"),
            "sda1",
            &ctx,
            &udev(&[("ID_FS_TYPE", "vfat"), ("ID_PART_ENTRY_TYPE", "C12A7328-F81F-11D2-BA4B-00A0C93EC93B")]),
        );
        assert_eq!(efi.id, "volume:1");
        assert_eq!(efi.description.as_deref(), Some("EFI system partition"));
        assert_eq!(efi.config("mountpoint"), Some("/boot/efi"));

        let root = partition(
            &dir.join("sda2"),
            "sda2",
            &ctx,
            &udev(&[("ID_FS_TYPE", "ext4"), ("ID_FS_LABEL", "root"), ("ID_PART_ENTRY_NAME", "Linux\\x20root"), ("ID_FS_VERSION", "1.0")]),
        );
        assert_eq!(root.description.as_deref(), Some("EXT4 volume"));
        assert_eq!(root.config("filesystem"), Some("ext4"));
        assert_eq!(root.config("label"), Some("root"));
        assert_eq!(root.config("name"), Some("Linux root"));
        assert_eq!(root.config("mount.options"), Some("rw,noatime"));
        assert_eq!(root.version.as_deref(), Some("1.0"));
        assert!(root.caps.iter().any(|(k, _)| k == "mounted"));

        let cases = [
            (Some("crypto_LUKS"), "Encrypted volume"),
            (Some("swap"), "Swap space"),
            (Some("btrfs"), "Btrfs volume"),
            (Some("f2fs"), "f2fs volume"),
            (None, "Partition"),
        ];
        for (fstype, expected) in cases {
            let properties = fstype.map(|f| udev(&[("ID_FS_TYPE", f)])).unwrap_or_default();
            let node = partition(&dir.join("sda3"), "sda3", &ctx, &properties);
            assert_eq!(node.description.as_deref(), Some(expected));
            assert_eq!(node.config("mountpoint"), None);
            assert_eq!(node.caps.iter().any(|(k, _)| k == "encrypted"), fstype == Some("crypto_LUKS"));
        }
    }

    #[test]
    fn merges_network_interfaces_into_their_device() {
        let dir = TempDir::new();
        dir.files("eth", &[("address", "10:ff:e0:00:00:01"), ("carrier", "1"), ("duplex", "full"), ("speed", "1000"), ("mtu", "1500")]);
        let ctx = context("", &[("hsotest0", "192.168.1.10")]);
        let mut nic = Node::new(Class::Network, "network");
        nic.businfo = Some("pci@0000:09:00.0".into());
        merge_network(&dir.join("eth"), "hsotest0", &mut nic, &ctx);
        assert_eq!(nic.description.as_deref(), Some("Ethernet interface"));
        assert_eq!(nic.logicalname, ["hsotest0"]);
        assert_eq!(nic.serial.as_deref(), Some("10:ff:e0:00:00:01"));
        assert_eq!(nic.size, Some(1e9));
        assert_eq!(nic.units, Units::BitsPerSecond);
        assert_eq!(nic.config("link"), Some("yes"));
        assert_eq!(nic.config("duplex"), Some("full duplex"));
        assert_eq!(nic.config("ip"), Some("192.168.1.10"));

        dir.files("wifi", &[("address", "00:00:00:00:00:00"), ("carrier", "0"), ("duplex", "half")]).dir("wifi/wireless");
        let mut card = Node::new(Class::Generic, "generic");
        card.businfo = Some("pci@0000:0a:00.0".into());
        merge_network(&dir.join("wifi"), "hsotest1", &mut card, &ctx);
        assert_eq!((card.class, card.description.as_deref()), (Class::Network, Some("Wireless interface")));
        assert_eq!(card.serial, None);
        assert_eq!(card.config("link"), Some("no"));
        assert_eq!(card.config("duplex"), None);
        assert_eq!(card.config("wireless"), Some("IEEE 802.11"));

        let mut system = Node::new(Class::System, "computer");
        merge_network(&dir.join("eth"), "hsotest2", &mut system, &ctx);
        assert!(system.logicalname.is_empty());
    }

    #[test]
    fn reads_batteries_and_power_adapters() {
        let dir = TempDir::new();
        dir.files(
            "BAT0",
            &[
                ("type", "Battery"),
                ("model_name", "5B10W13930"),
                ("manufacturer", "SMP"),
                ("capacity", "87"),
                ("status", "Discharging"),
                ("technology", "Li-poly"),
                ("cycle_count", "212"),
                ("energy_full_design", "57000000"),
                ("energy_full", "45600000"),
            ],
        );
        let battery = power_supply(&dir.join("BAT0"), "BAT0").expect("battery");
        assert_eq!(battery.description.as_deref(), Some("Battery"));
        assert_eq!(battery.config("charge"), Some("87 %"));
        assert_eq!(battery.config("status"), Some("discharging"));
        assert_eq!(battery.config("cycles"), Some("212"));
        assert_eq!((battery.capacity, battery.size, battery.units), (Some(57000.0), Some(45600.0), Units::MilliwattHours));
        assert_eq!(battery.config("health"), Some("80 %"));

        dir.files("mouse", &[("type", "Battery"), ("scope", "Device"), ("capacity_level", "Normal")]);
        let mouse = power_supply(&dir.join("mouse"), "hidpp_battery_0").expect("device battery");
        assert_eq!(mouse.description.as_deref(), Some("Device battery"));
        assert_eq!(mouse.product.as_deref(), Some("hidpp_battery_0"));
        assert_eq!(mouse.config("charge"), Some("normal"));

        dir.files("AC", &[("type", "Mains"), ("online", "1")]);
        let ac = power_supply(&dir.join("AC"), "AC").expect("adapter");
        assert_eq!((ac.description.as_deref(), ac.config("online")), (Some("AC adapter"), Some("connected")));

        dir.file("USB/type", "USB");
        assert!(power_supply(&dir.join("USB"), "USB").is_none());
    }

    #[test]
    fn reads_pci_devices_and_pcie_links() {
        let dir = TempDir::new();
        dir.files(
            "0000:09:00.0",
            &[
                ("vendor", "0x10ec"),
                ("device", "0x8168"),
                ("class", "0x020000"),
                ("revision", "0x15"),
                ("irq", "38"),
                ("current_link_speed", "2.5 GT/s PCIe"),
                ("current_link_width", "1"),
                ("max_link_speed", "5.0 GT/s PCIe"),
                ("max_link_width", "1"),
            ],
        )
        .link("0000:09:00.0/driver", "../../../bus/pci/drivers/r8169");
        let nic = pci(&dir.join("0000:09:00.0"), "0000:09:00.0");
        assert_eq!(nic.class, Class::Network);
        assert_eq!(nic.businfo.as_deref(), Some("pci@0000:09:00.0"));
        assert!(nic.vendor.as_deref().is_some_and(|v| v.contains("Realtek")));
        assert_eq!(nic.version.as_deref(), Some("15"));
        assert_eq!(nic.config("pciid"), Some("10ec:8168"));
        assert_eq!(nic.config("driver"), Some("r8169"));
        assert_eq!(nic.config("irq"), Some("38"));
        assert_eq!(nic.config("pcie"), Some("2.5 GT/s x1"));
        assert_eq!(nic.config("pcie_max"), Some("5.0 GT/s x1"));

        dir.files(
            "0000:03:00.0",
            &[("vendor", "0x1e5c"), ("device", "0x1234"), ("class", "0x030000"), ("boot_vga", "1"), ("mem_info_vram_total", "17163091968")],
        );
        let gpu = pci(&dir.join("0000:03:00.0"), "0000:03:00.0");
        assert_eq!(gpu.class, Class::Display);
        let vendor = ids().pci_vendor(0x1e5c).unwrap_or_else(|| "Vendor 1e5c".into());
        let product = ids().pci_device(0x1e5c, 0x1234).unwrap_or_else(|| "Device 1e5c:1234".into());
        assert_eq!(gpu.vendor, Some(vendor));
        assert_eq!(gpu.product, Some(product));
        assert_eq!(gpu.config("boot_vga"), Some("yes"));
        assert_eq!((gpu.size, gpu.units), (Some(17_163_091_968.0), Units::Bytes));
        assert_eq!(gpu.config("pcie"), None);
    }

    #[test]
    fn maps_pci_base_classes() {
        let cases = [
            (0x01, Class::Storage),
            (0x02, Class::Network),
            (0x03, Class::Display),
            (0x04, Class::Multimedia),
            (0x06, Class::Bridge),
            (0x0c, Class::Bus),
            (0x0d, Class::Network),
            (0x12, Class::Generic),
        ];
        for (base, class) in cases {
            assert_eq!(pci_class(base), class, "{base:#04x}");
        }
    }

    #[test]
    fn reads_connected_monitors_only() {
        let dir = TempDir::new();
        dir.file("card1-DP-2/status", "disconnected");
        assert!(monitor(&dir.join("card1-DP-2"), "card1-DP-2").is_none());

        dir.file("card1-HDMI-A-1/status", "connected").file("card1-HDMI-A-1/modes", "1920x1080\n1920x1080\n1280x720\n");
        let screen = monitor(&dir.join("card1-HDMI-A-1"), "card1-HDMI-A-1").expect("monitor");
        assert_eq!(screen.product.as_deref(), Some("Monitor on HDMI-A-1"));
        assert_eq!(screen.config("connector"), Some("HDMI-A-1"));
        assert_eq!(screen.config("modes"), Some("2"));
        assert_eq!(screen.config("max_mode"), Some("1920x1080"));
    }

    #[test]
    fn reads_legacy_virtual_and_embedded_buses() {
        let dir = TempDir::new();
        dir.file("00:01/id", "PNP0501\nPNP0500").link("00:01/driver", "../../bus/pnp/drivers/serial");
        let serial = pnp(&dir.join("00:01"), "00:01").expect("pnp device");
        assert_eq!((serial.class, serial.description.as_deref()), (Class::Communication, Some("Serial port")));
        assert_eq!(serial.product.as_deref(), Some("Serial port (PNP0501)"));
        dir.file("00:02/id", "PNP0b00");
        assert!(pnp(&dir.join("00:02"), "00:02").is_none());

        for (id, class, expected) in [
            ("0x0001", Class::Network, "Virtio network"),
            ("0x0010", Class::Display, "Virtio GPU"),
            ("0x0063", Class::Generic, "Virtio device"),
        ] {
            dir.file("virtio0/device", id);
            let node = virtio(&dir.join("virtio0"), "virtio0");
            assert_eq!((node.class, node.description.as_deref()), (class, Some(expected)));
            assert_eq!(node.vendor.as_deref(), Some("Virtual I/O"));
        }

        for (kind, class, expected) in
            [("SD", Class::Storage, "SD card"), ("MMC", Class::Storage, "eMMC storage"), ("SDIO", Class::Generic, "SDIO device")]
        {
            dir.file("mmc0:0001/type", kind);
            let node = mmc(&dir.join("mmc0:0001"), "mmc0:0001");
            assert_eq!((node.class, node.description.as_deref()), (class, Some(expected)));
        }

        dir.files("0-1", &[("device_name", "TB4 Dock"), ("vendor_name", "CalDigit"), ("generation", "4")]);
        let dock = thunderbolt(&dir.join("0-1"), "0-1");
        assert_eq!(
            (dock.product.as_deref(), dock.vendor.as_deref(), dock.config("generation")),
            (Some("TB4 Dock"), Some("CalDigit"), Some("4"))
        );

        dir.file("fe300000.ethernet/of_node/compatible", "rockchip,rk3588-gmac\0snps,dwmac-4.20a\0")
            .link("fe300000.ethernet/driver", "../../bus/platform/drivers/rk_gmac-dwmac");
        let gmac = devicetree(&dir.join("fe300000.ethernet"), "fe300000.ethernet").expect("devicetree node");
        assert_eq!(gmac.class, Class::Network);
        assert_eq!((gmac.vendor.as_deref(), gmac.product.as_deref()), (Some("rockchip"), Some("rk3588-gmac")));
        assert_eq!(gmac.config("compatible"), Some("rockchip,rk3588-gmac, snps,dwmac-4.20a"));

        dir.file("fdab0000.npu/of_node/compatible", "rockchip,rk3588-rknpu\\0")
            .link("fdab0000.npu/driver", "../../bus/platform/drivers/RKNPU");
        assert_eq!(devicetree(&dir.join("fdab0000.npu"), "fdab0000.npu").expect("npu").class, Class::Generic);
        dir.file("fdab1000.unbound/of_node/compatible", "vendor,thing\\0");
        assert!(devicetree(&dir.join("fdab1000.unbound"), "fdab1000.unbound").is_none());
    }

    #[test]
    fn walks_a_device_tree_and_merges_children() {
        let dir = TempDir::new();
        let nic = "pci0000:00/0000:00:01.0";
        dir.file(&format!("{nic}/uevent"), "")
            .link(&format!("{nic}/subsystem"), "../../../bus/pci")
            .files(nic, &[("vendor", "0x10ec"), ("device", "0x8168"), ("class", "0x020000")])
            .file(&format!("{nic}/net/hsotest3/uevent"), "INTERFACE=hsotest3")
            .link(&format!("{nic}/net/hsotest3/subsystem"), "../../../../../class/net")
            .files(&format!("{nic}/net/hsotest3"), &[("address", "aa:bb:cc:dd:ee:ff"), ("carrier", "1")])
            .file(&format!("{nic}/power/uevent"), "")
            .link(&format!("{nic}/power/subsystem"), "../../../../bus/pci")
            .dir("pci0000:00/0000:00:02.0/unclassified");

        let mut board = Node::new(Class::Bus, "core");
        walk(&dir.join("pci0000:00"), &mut board, &context("", &[]), 0);
        assert_eq!(board.children.len(), 1);
        let card = &board.children[0];
        assert_eq!(card.class, Class::Network);
        assert_eq!(card.logicalname, ["hsotest3"]);
        assert_eq!(card.serial.as_deref(), Some("aa:bb:cc:dd:ee:ff"));
        assert!(card.children.is_empty());
    }
}

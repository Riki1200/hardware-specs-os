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
        let mut mounts: HashMap<String, Vec<Mount>> = HashMap::new();
        for line in fs::read_to_string("/proc/self/mounts").unwrap_or_default().lines() {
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
        Context { mounts, addresses: net::addresses(), devicetree: exists("/proc/device-tree") }
    }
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
    let haystack = format!("{first} {driver}").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| haystack.contains(w));
    let class = if has(&["gpu", "display", "hdmi", "vop"]) {
        Class::Display
    } else if has(&["eth", "wlan", "wifi"]) {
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

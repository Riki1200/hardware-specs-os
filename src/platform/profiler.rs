use serde_json::Value;

use crate::model::{Class, Node, Units};
use crate::monitor::Battery;

const VENDOR_KEYS: [&str; 5] = ["spdisplays_vendor", "manufacturer", "coreaudio_device_manufacturer", "vendor_id", "vendor"];

fn text(value: &Value, key: &str) -> Option<String> {
    let text = match value.get(key)? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

fn items(value: &Value) -> &[Value] {
    value.get("_items").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn vendor(value: &Value) -> Option<String> {
    VENDOR_KEYS.iter().find_map(|k| text(value, k)).map(|v| v.trim_start_matches("sppci_vendor_").to_string())
}

fn base(class: Class, id: String, value: &Value, description: &str) -> Node {
    let mut node = Node::new(class, id);
    node.description = Some(description.into());
    node.product = text(value, "sppci_model").or_else(|| text(value, "_name"));
    node.vendor = vendor(value);
    node.serial = text(value, "serial_num").or_else(|| text(value, "spdisplays_display-serial-number"));
    node
}

fn display(index: usize, value: &Value) -> Node {
    let mut node = base(Class::Display, format!("display:{index}"), value, "Graphics");
    if let Some(cores) = text(value, "sppci_cores") {
        node.set("cores", cores);
    }
    if let Some(vram) = text(value, "spdisplays_vram").or_else(|| text(value, "spdisplays_vram_shared")) {
        node.set("vram", vram);
    }
    let screens = value.get("spdisplays_ndrvs").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    node.children = screens
        .iter()
        .enumerate()
        .map(|(i, screen)| {
            let mut monitor = base(Class::Monitor, format!("monitor:{index}.{i}"), screen, "Monitor");
            if let Some(resolution) = text(screen, "_spdisplays_resolution").or_else(|| text(screen, "_spdisplays_pixels")) {
                monitor.set("resolution", resolution);
            }
            if let Some(kind) = text(screen, "spdisplays_display_type") {
                monitor.set("type", kind);
            }
            monitor
        })
        .collect();
    node
}

fn volume(value: &Value, index: usize) -> Node {
    let mut node = Node::new(Class::Volume, format!("volume:{index}"));
    node.description = Some("Volume".into());
    node.product = text(value, "_name");
    node.units = Units::Bytes;
    node.size = value.get("size_in_bytes").and_then(Value::as_f64);
    if let Some(mount) = text(value, "mount_point") {
        node.logicalname.push(mount);
    }
    if let Some(format) = text(value, "file_system") {
        node.set("filesystem", format);
    }
    if let Some(free) = value.get("free_space_in_bytes").and_then(Value::as_f64) {
        node.set("free", crate::format::bytes(free));
    }
    node
}

fn storage(volumes: &[Value]) -> Vec<Node> {
    let mut disks: Vec<Node> = Vec::new();
    for (index, value) in volumes.iter().enumerate() {
        let drive = value.get("physical_drive").unwrap_or(&Value::Null);
        let name = text(drive, "device_name").unwrap_or_else(|| "Disk".into());
        let position = disks.iter().position(|d| d.product.as_deref() == Some(name.as_str())).unwrap_or_else(|| {
            let mut disk = Node::new(Class::Disk, format!("disk:{}", disks.len()));
            disk.description = Some(if text(drive, "medium_type").as_deref() == Some("ssd") { "SSD" } else { "Disk" }.into());
            disk.product = Some(name.clone());
            disk.units = Units::Bytes;
            if let Some(protocol) = text(drive, "protocol") {
                disk.set("protocol", protocol);
            }
            if text(drive, "is_internal_disk").as_deref() == Some("yes") {
                disk.cap("internal", "Internal drive");
            }
            disks.push(disk);
            disks.len() - 1
        });
        disks[position].children.push(volume(value, index));
    }
    for disk in &mut disks {
        disk.size = Some(disk.children.iter().filter_map(|v| v.size).sum());
    }
    disks
}

fn network(index: usize, value: &Value) -> Node {
    let mut node = base(Class::Network, format!("network:{index}"), value, "Network interface");
    node.description = text(value, "hardware").or_else(|| text(value, "type")).or(node.description);
    if let Some(interface) = text(value, "interface") {
        node.logicalname.push(interface);
    }
    if let Some(mac) = value.get("Ethernet").and_then(|e| text(e, "MAC Address")) {
        node.serial = Some(mac);
    }
    if let Some(address) = value.get("ip_address").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str) {
        node.set("ip", address);
    }
    node
}

fn usb(id: String, value: &Value) -> Node {
    let mut node = base(Class::Bus, id.clone(), value, "USB device");
    node.class = if items(value).is_empty() { Class::Generic } else { Class::Bus };
    if let Some(speed) = text(value, "device_speed") {
        node.set("speed", speed.replace('_', " "));
    }
    if let Some(product) = text(value, "product_id") {
        node.set("product_id", product);
    }
    node.children = items(value).iter().enumerate().map(|(i, child)| usb(format!("{id}.{i}"), child)).collect();
    node
}

pub fn nodes(root: &Value) -> Vec<Node> {
    let section = |key: &str| root.get(key).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let mut nodes: Vec<Node> = section("SPDisplaysDataType").iter().enumerate().map(|(i, v)| display(i, v)).collect();
    nodes.extend(storage(section("SPStorageDataType")));
    nodes.extend(section("SPNetworkDataType").iter().enumerate().map(|(i, v)| network(i, v)));
    let audio = section("SPAudioDataType").iter().flat_map(items);
    nodes.extend(audio.enumerate().map(|(i, v)| base(Class::Multimedia, format!("audio:{i}"), v, "Audio device")));
    nodes.extend(section("SPUSBDataType").iter().enumerate().map(|(i, v)| usb(format!("usb:{i}"), v)));
    nodes
}

pub fn parse_pmset(text: &str) -> (Vec<Battery>, Option<bool>) {
    let on_ac = text.lines().next().map(|l| l.contains("AC Power"));
    let batteries = text
        .lines()
        .filter(|l| l.contains("InternalBattery"))
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').nth(1).unwrap_or(line).split(';').map(str::trim).collect();
            let percent = fields.first().and_then(|f| f.trim_end_matches('%').parse::<f64>().ok()).map(|p| p / 100.0);
            let status = fields.get(1).map(|s| {
                let mut chars = s.chars();
                chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
            });
            Battery { name: "InternalBattery".into(), vendor: Some("Apple".into()), percent, status, system: true, ..Battery::default() }
        })
        .collect();
    (batteries, on_ac)
}

fn size_bytes(text: &str) -> Option<f64> {
    let mut parts = text.split_whitespace();
    let value: f64 = parts.next()?.parse().ok()?;
    let scale = match parts.next()? {
        "TB" => 1u64 << 40,
        "GB" => 1 << 30,
        "MB" => 1 << 20,
        _ => return None,
    };
    Some(value * scale as f64)
}

fn speed(text: &str) -> Option<String> {
    text.split_whitespace().next().filter(|n| n.parse::<u32>().is_ok()).map(|n| format!("{n} MT/s"))
}

fn bank(index: usize, value: &Value, fallback_size: Option<&str>) -> Node {
    let mut node = Node::new(Class::Memory, format!("bank:{index}"));
    node.units = Units::Bytes;
    let size = text(value, "dimm_size").or_else(|| fallback_size.map(str::to_string));
    let kind = text(value, "dimm_type");
    let rate = text(value, "dimm_speed").as_deref().and_then(speed);
    match size.as_deref().and_then(size_bytes) {
        Some(bytes) => {
            node.size = Some(bytes);
            let description = [kind.clone(), rate.clone()].into_iter().flatten().collect::<Vec<_>>().join(" ");
            node.description = Some(if description.is_empty() { "Memory".into() } else { description });
            node.vendor = text(value, "dimm_manufacturer");
            node.product = text(value, "dimm_part_number").filter(|p| p != "-");
            node.serial = text(value, "dimm_serial_number").filter(|s| s != "-");
        }
        None => {
            node.description = Some("Empty slot".into());
            node.set("state", "empty");
        }
    }
    if let Some(slot) = text(value, "_name").filter(|n| n != "Memory") {
        node.set("slot", slot);
    }
    if let Some(kind) = kind {
        node.set("type", kind);
    }
    if let Some(rate) = rate {
        node.set("speed", &rate);
        node.set("configured_speed", rate);
    }
    node
}

pub fn memory_banks(root: &Value) -> Vec<Node> {
    let section = root.get("SPMemoryDataType").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let slots: Vec<&Value> = section.iter().flat_map(items).collect();
    if !slots.is_empty() {
        return slots.iter().enumerate().map(|(i, v)| bank(i, v, None)).collect();
    }
    section.iter().enumerate().map(|(i, v)| bank(i, v, text(v, "SPMemoryDataType").as_deref())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_nodes_from_system_profiler() {
        let json = serde_json::json!({
            "SPDisplaysDataType": [{
                "_name": "kHW_AppleM1Item", "sppci_model": "Apple M1", "spdisplays_vendor": "sppci_vendor_Apple", "sppci_cores": "8",
                "spdisplays_ndrvs": [{"_name": "Color LCD", "_spdisplays_resolution": "2560 x 1600 Retina"}]
            }],
            "SPStorageDataType": [
                {"_name": "Macintosh HD", "mount_point": "/", "size_in_bytes": 494_384_795_648u64, "file_system": "APFS",
                 "physical_drive": {"device_name": "APPLE SSD AP0512Q", "medium_type": "ssd", "protocol": "Apple Fabric", "is_internal_disk": "yes"}},
                {"_name": "Data", "mount_point": "/System/Volumes/Data", "size_in_bytes": 1000,
                 "physical_drive": {"device_name": "APPLE SSD AP0512Q", "medium_type": "ssd"}}
            ],
            "SPNetworkDataType": [{"_name": "Wi-Fi", "interface": "en0", "hardware": "AirPort", "ip_address": ["192.168.1.5"]}],
            "SPAudioDataType": [{"_items": [{"_name": "MacBook Air Speakers", "coreaudio_device_manufacturer": "Apple Inc."}]}],
            "SPUSBDataType": [{"_name": "USB31Bus", "_items": [{"_name": "Keyboard", "manufacturer": "Logitech", "device_speed": "full_speed"}]}]
        });
        let nodes = nodes(&json);
        let gpu = &nodes[0];
        assert_eq!((gpu.class, gpu.product.as_deref(), gpu.vendor.as_deref()), (Class::Display, Some("Apple M1"), Some("Apple")));
        assert_eq!(gpu.children[0].product.as_deref(), Some("Color LCD"));
        let disk = nodes.iter().find(|n| n.class == Class::Disk).expect("disk");
        assert_eq!((disk.children.len(), disk.description.as_deref()), (2, Some("SSD")));
        assert_eq!(disk.size, Some(494_384_796_648.0));
        let wifi = nodes.iter().find(|n| n.class == Class::Network).expect("network");
        assert_eq!((wifi.description.as_deref(), wifi.logicalname.as_slice()), (Some("AirPort"), &["en0".to_string()][..]));
        assert!(nodes.iter().any(|n| n.class == Class::Multimedia && n.vendor.as_deref() == Some("Apple Inc.")));
        let bus = nodes.iter().find(|n| n.id == "usb:0").expect("usb");
        assert_eq!((bus.class, bus.children[0].class, bus.children[0].vendor.as_deref()), (Class::Bus, Class::Generic, Some("Logitech")));
    }

    #[test]
    fn reads_pmset_battery() {
        let text = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=4653155)\t85%; discharging; 4:12 remaining present: true\n";
        let (batteries, on_ac) = parse_pmset(text);
        assert_eq!(on_ac, Some(false));
        assert_eq!((batteries[0].percent, batteries[0].status.as_deref()), (Some(0.85), Some("Discharging")));
        assert_eq!(parse_pmset("Now drawing from 'AC Power'\n"), (Vec::new(), Some(true)));
    }

    #[test]
    fn reads_memory_on_apple_silicon_and_intel() {
        let unified = serde_json::json!({"SPMemoryDataType": [
            {"_name": "Memory", "SPMemoryDataType": "16 GB", "dimm_manufacturer": "Hynix", "dimm_type": "LPDDR5"}
        ]});
        let banks = memory_banks(&unified);
        assert_eq!(
            (banks.len(), banks[0].size, banks[0].description.as_deref()),
            (1, Some(16.0 * 1024.0 * 1024.0 * 1024.0), Some("LPDDR5"))
        );
        let slots = serde_json::json!({"SPMemoryDataType": [{"_name": "Memory Slots", "_items": [
            {"_name": "BANK 0/ChannelA-DIMM0", "dimm_size": "8 GB", "dimm_speed": "2667 MHz", "dimm_type": "DDR4", "dimm_manufacturer": "0x80CE"},
            {"_name": "BANK 1/ChannelB-DIMM0", "dimm_size": "empty", "dimm_type": "empty"}
        ]}]});
        let banks = memory_banks(&slots);
        assert_eq!(banks[0].config("configured_speed"), Some("2667 MT/s"));
        assert_eq!(banks[0].config("slot"), Some("BANK 0/ChannelA-DIMM0"));
        assert_eq!(banks[1].config("state"), Some("empty"));
    }
}

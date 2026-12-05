use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::model::{Class, Node};

const FILE_NAME: &str = "baseline.txt";
const HEADER: &str = "# saved ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Baseline {
    pub saved: String,
    pub devices: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Changes {
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }
}

pub fn fingerprint(root: &Node) -> Vec<String> {
    let mut devices: Vec<String> = root
        .flatten()
        .into_iter()
        .filter(|n| n.idx != 0 && !n.is_evdev() && n.class != Class::Volume)
        .map(|n| {
            let title = n.product.as_deref().or(n.description.as_deref()).unwrap_or(&n.id);
            let mut parts = vec![n.class.as_str().to_string(), title.to_string()];
            parts.extend(n.vendor.clone());
            if matches!(n.class, Class::Memory | Class::Disk) {
                parts.extend(n.size.map(crate::format::bytes));
            }
            parts.extend(n.serial.clone().filter(|_| n.class != Class::Network));
            parts.join(" · ")
        })
        .collect();
    devices.sort();
    devices
}

pub fn compare(before: &[String], after: &[String]) -> Changes {
    let mut counts: BTreeMap<&str, i64> = BTreeMap::new();
    for device in before {
        *counts.entry(device).or_default() -= 1;
    }
    for device in after {
        *counts.entry(device).or_default() += 1;
    }
    let mut changes = Changes::default();
    for (device, count) in counts {
        let list = if count > 0 { &mut changes.added } else { &mut changes.removed };
        for _ in 0..count.unsigned_abs() {
            list.push(device.to_string());
        }
    }
    changes
}

pub fn parse(text: &str) -> Option<Baseline> {
    let mut lines = text.lines();
    let saved = lines.next()?.strip_prefix(HEADER)?.to_string();
    Some(Baseline { saved, devices: lines.filter(|l| !l.trim().is_empty()).map(str::to_string).collect() })
}

pub fn serialize(baseline: &Baseline) -> String {
    let mut text = format!("{HEADER}{}\n", baseline.saved);
    for device in &baseline.devices {
        text.push_str(device);
        text.push('\n');
    }
    text
}

pub fn load() -> Option<Baseline> {
    load_from(&path()?)
}

pub fn save(baseline: &Baseline) -> io::Result<()> {
    let path = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration directory"))?;
    save_to(&path, baseline)
}

fn load_from(path: &Path) -> Option<Baseline> {
    parse(&fs::read_to_string(path).ok()?)
}

fn save_to(path: &Path, baseline: &Baseline) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serialize(baseline))
}

fn path() -> Option<PathBuf> {
    crate::settings::config_dir().map(|dir| dir.join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn machine(extra_disk: bool) -> Node {
        let mut root = Node::new(Class::System, "computer");
        let mut cpu = Node::new(Class::Processor, "cpu");
        cpu.product = Some("Ryzen 5".into());
        cpu.vendor = Some("AMD".into());
        let mut disk = Node::new(Class::Disk, "disk");
        disk.description = Some("NVMe disk".into());
        disk.size = Some(1_000_000_000_000.0);
        disk.serial = Some("S123".into());
        let mut volume = Node::new(Class::Volume, "volume");
        volume.description = Some("EXT4 volume".into());
        disk.children = vec![volume];
        let mut input = Node::new(Class::Input, "input");
        input.product = Some("event7".into());
        root.children = vec![cpu, disk, input];
        if extra_disk {
            let mut usb = Node::new(Class::Disk, "disk");
            usb.description = Some("SCSI disk".into());
            usb.size = Some(64_000_000_000.0);
            root.children.push(usb);
        }
        root.number(0);
        root
    }

    #[test]
    fn fingerprints_stable_devices() {
        let devices = fingerprint(&machine(false));
        assert_eq!(devices, ["disk · NVMe disk · 931.3 GiB · S123", "processor · Ryzen 5 · AMD"]);
    }

    #[test]
    fn reports_added_and_removed_devices() {
        let before = fingerprint(&machine(false));
        let after = fingerprint(&machine(true));
        let changes = compare(&before, &after);
        assert_eq!(changes.added, ["disk · SCSI disk · 59.6 GiB"]);
        assert!(changes.removed.is_empty());
        assert_eq!(compare(&after, &before).removed, ["disk · SCSI disk · 59.6 GiB"]);
        assert!(compare(&before, &before).is_empty());
        let twice = vec!["a".to_string(), "a".to_string()];
        assert_eq!(compare(&twice, &["a".to_string()]).removed, ["a"]);
    }

    #[test]
    fn saves_and_loads_the_baseline() {
        let dir = TempDir::new();
        let path = dir.join("config/baseline.txt");
        let baseline = Baseline { saved: "2026-12-05 10:30".into(), devices: fingerprint(&machine(true)) };
        save_to(&path, &baseline).expect("saved");
        assert_eq!(load_from(&path), Some(baseline));
        assert_eq!(parse("no header"), None);
        assert_eq!(load_from(&dir.join("missing")), None);
    }
}

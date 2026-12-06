use std::collections::HashMap;

use cpui::{Color, IconName, t};

use super::baseline::{Baseline, compare, fingerprint};
use super::insights;
use super::page::Page;
use super::theme;
use crate::live::Live;
use crate::model::{Class, Node};
use crate::monitor::Kind;
use crate::scan::nvme::{Health, Status};

const DEFAULT_LIMIT: f64 = 95.0;
const WARNING_MARGIN: f64 = 10.0;
const MEMORY_FULL: f64 = 0.92;
const DISK_FULL: f64 = 0.95;
const DISK_CRITICAL: f64 = 0.98;
const MIN_DISK: f64 = 1024.0 * 1024.0 * 1024.0;
const WORN_BATTERY: f64 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Info,
    Warning,
    Danger,
}

impl Level {
    pub const fn color(self) -> Color {
        match self {
            Level::Info => theme::INTERCONNECT,
            Level::Warning => theme::WARM,
            Level::Danger => theme::HOT,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Issue {
    Hot { sensor: String, value: f64, limit: f64 },
    Drive { name: String, status: Status, life: Option<f32> },
    Battery { name: String, health: f64 },
    Changes { added: usize, removed: usize },
    SlowLink { device: String, current: String, max: String },
    SlowMemory { configured: u32, rated: u32 },
    MemoryFull { fraction: f64 },
    DiskFull { mount: String, fraction: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alert {
    pub key: String,
    pub level: Level,
    pub issue: Issue,
}

pub struct Inputs<'a> {
    pub live: &'a Live,
    pub root: Option<&'a Node>,
    pub health: &'a HashMap<String, Health>,
    pub baseline: Option<&'a Baseline>,
}

pub fn collect(inputs: &Inputs<'_>) -> Vec<Alert> {
    let mut alerts = Vec::new();
    let live = inputs.live;
    for chip in &live.chips {
        for reading in chip.readings.iter().filter(|r| r.kind == Kind::Temperature && r.value > 0.0 && r.value < 150.0) {
            let limit = reading.limit.filter(|l| *l > 0.0).unwrap_or(DEFAULT_LIMIT);
            let level = if reading.value >= limit {
                Level::Danger
            } else if reading.value >= limit - WARNING_MARGIN {
                Level::Warning
            } else {
                continue;
            };
            let sensor = format!("{} · {}", chip.name, crate::i18n::sensor_label(&reading.label));
            alerts.push(Alert {
                key: format!("hot:{}:{}", chip.name, reading.label),
                level,
                issue: Issue::Hot { sensor, value: reading.value, limit },
            });
        }
    }
    let mut drives: Vec<_> = inputs.health.iter().collect();
    drives.sort_by(|a, b| a.0.cmp(b.0));
    for (name, health) in drives {
        let level = match health.status() {
            Status::Good => continue,
            Status::Worn => Level::Warning,
            Status::Failing => Level::Danger,
        };
        alerts.push(Alert {
            key: format!("drive:{name}"),
            level,
            issue: Issue::Drive { name: name.clone(), status: health.status(), life: health.life_left() },
        });
    }
    for battery in &live.batteries {
        if let Some(health) = battery.health().filter(|h| *h < WORN_BATTERY) {
            let name = battery.model.clone().unwrap_or_else(|| battery.name.clone());
            alerts.push(Alert { key: format!("battery:{}", battery.name), level: Level::Warning, issue: Issue::Battery { name, health } });
        }
    }
    if live.memory_total > 0.0 && f64::from(live.memory_fraction()) >= MEMORY_FULL {
        alerts.push(Alert {
            key: "memory-full".into(),
            level: Level::Warning,
            issue: Issue::MemoryFull { fraction: f64::from(live.memory_fraction()) },
        });
    }
    for disk in live.disks.iter().filter(|d| d.size >= MIN_DISK) {
        let fraction = disk.used / disk.size;
        if fraction >= DISK_FULL {
            let level = if fraction >= DISK_CRITICAL { Level::Danger } else { Level::Warning };
            alerts.push(Alert {
                key: format!("disk-full:{}", disk.mount),
                level,
                issue: Issue::DiskFull { mount: disk.mount.clone(), fraction },
            });
        }
    }
    if let Some(root) = inputs.root {
        if let Some(baseline) = inputs.baseline {
            let changes = compare(&baseline.devices, &fingerprint(root));
            if !changes.is_empty() {
                alerts.push(Alert {
                    key: format!("changes:{}:{}", changes.added.len(), changes.removed.len()),
                    level: Level::Info,
                    issue: Issue::Changes { added: changes.added.len(), removed: changes.removed.len() },
                });
            }
        }
        for link in insights::slow_links(root) {
            alerts.push(Alert {
                key: format!("link:{}", link.idx),
                level: Level::Info,
                issue: Issue::SlowLink { device: link.device, current: link.current, max: link.max },
            });
        }
        let nodes = root.flatten();
        let banks: Vec<&Node> = nodes.iter().copied().filter(|n| n.is_bank()).collect();
        if let Some(speed) = insights::memory_speed(&banks).filter(insights::MemorySpeed::below_rated) {
            alerts.push(Alert {
                key: "slow-memory".into(),
                level: Level::Info,
                issue: Issue::SlowMemory { configured: speed.configured, rated: speed.rated },
            });
        }
    }
    alerts.sort_by_key(|a| std::cmp::Reverse(a.level));
    alerts
}

impl Alert {
    pub const fn page(&self) -> Page {
        match self.issue {
            Issue::Hot { .. } | Issue::Battery { .. } => Page::Sensors,
            Issue::Drive { .. } | Issue::DiskFull { .. } => Page::Storage,
            Issue::Changes { .. } => Page::System,
            Issue::SlowLink { .. } => Page::Devices,
            Issue::SlowMemory { .. } | Issue::MemoryFull { .. } => Page::Memory,
        }
    }

    pub const fn icon(&self) -> IconName {
        match self.issue {
            Issue::Hot { .. } => IconName::Flame,
            Issue::Drive { .. } | Issue::DiskFull { .. } => IconName::HardDrive,
            Issue::Battery { .. } => IconName::BatteryLow,
            Issue::Changes { .. } => IconName::History,
            Issue::SlowLink { .. } => IconName::Zap,
            Issue::SlowMemory { .. } | Issue::MemoryFull { .. } => IconName::Layers,
        }
    }

    pub fn title(&self) -> String {
        match &self.issue {
            Issue::Hot { sensor, .. } => t!("alert-hot", sensor = sensor.as_str()).to_string(),
            Issue::Drive { name, status, .. } => {
                let key = if *status == Status::Failing { "alert-drive-failing" } else { "alert-drive-worn" };
                t!(key, name = name.as_str()).to_string()
            }
            Issue::Battery { name, .. } => t!("alert-battery", name = name.as_str()).to_string(),
            Issue::Changes { .. } => t!("alert-changes").to_string(),
            Issue::SlowLink { device, .. } => t!("alert-link", device = device.as_str()).to_string(),
            Issue::SlowMemory { .. } => t!("memory-below-rated.title").to_string(),
            Issue::MemoryFull { .. } => t!("alert-memory-full").to_string(),
            Issue::DiskFull { mount, .. } => t!("alert-disk-full", mount = mount.as_str()).to_string(),
        }
    }

    pub fn detail(&self) -> String {
        let percent = |f: f64| format!("{:.0}%", f * 100.0);
        match &self.issue {
            Issue::Hot { value, limit, .. } => {
                t!("alert-hot.detail", value = format!("{value:.0} °C"), limit = format!("{limit:.0} °C")).to_string()
            }
            Issue::Drive { life, .. } => match life {
                Some(life) => t!("alert-drive-life", life = format!("{:.0}%", life * 100.0)).to_string(),
                None => t!("alert-drive-unknown").to_string(),
            },
            Issue::Battery { health, .. } => t!("alert-battery.detail", health = percent(*health)).to_string(),
            Issue::Changes { added, removed } => t!("alert-changes.detail", added = *added, removed = *removed).to_string(),
            Issue::SlowLink { current, max, .. } => t!("alert-link.detail", current = current.as_str(), max = max.as_str()).to_string(),
            Issue::SlowMemory { configured, rated } => t!("memory-below-rated", configured = *configured, rated = *rated).to_string(),
            Issue::MemoryFull { fraction } => t!("alert-memory-full.detail", percent = percent(*fraction)).to_string(),
            Issue::DiskFull { fraction, .. } => t!("alert-disk-full.detail", percent = percent(*fraction)).to_string(),
        }
    }

    pub fn notifies(&self) -> bool {
        self.level >= Level::Warning
    }
}

pub fn slow_link_node(root: &Node, alert: &Alert) -> Option<usize> {
    let Issue::SlowLink { device, .. } = &alert.issue else {
        return None;
    };
    root.flatten().into_iter().find(|n| n.class != Class::Bridge && n.title() == device).map(|n| n.idx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::Disk;
    use crate::monitor::{Chip, ChipKind, Reading};

    fn reading(label: &str, value: f64, limit: Option<f64>) -> Reading {
        Reading { key: format!("hwmon0/{label}"), label: label.into(), kind: Kind::Temperature, value, limit }
    }

    fn live() -> Live {
        let mut live = Live::default();
        live.memory_total = 16e9;
        live.memory_used = 4e9;
        live
    }

    #[test]
    fn warns_about_temperatures_near_their_limit() {
        let mut live = live();
        live.chips = vec![Chip {
            id: "hwmon0".into(),
            name: "k10temp".into(),
            kind: ChipKind::Processor,
            device: None,
            readings: vec![reading("cool", 50.0, Some(95.0)), reading("warm", 88.0, Some(95.0)), reading("hot", 101.0, None)],
        }];
        let health = HashMap::new();
        let alerts = collect(&Inputs { live: &live, root: None, health: &health, baseline: None });
        let levels: Vec<(Level, &str)> = alerts
            .iter()
            .map(|a| match &a.issue {
                Issue::Hot { sensor, .. } => (a.level, sensor.as_str()),
                _ => panic!("unexpected {a:?}"),
            })
            .collect();
        assert_eq!(levels, vec![(Level::Danger, "k10temp · hot"), (Level::Warning, "k10temp · warm")]);
        assert!(alerts.iter().all(Alert::notifies));
        assert_eq!(alerts[0].page(), Page::Sensors);
    }

    #[test]
    fn warns_about_full_memory_and_disks() {
        let mut live = live();
        live.memory_used = 15.5e9;
        live.disks = vec![
            Disk { mount: "/".into(), source: "/dev/nvme0n1p2".into(), size: 500e9, used: 495e9 },
            Disk { mount: "/home".into(), source: "/dev/sda1".into(), size: 1e12, used: 1e11 },
            Disk { mount: "/boot/efi".into(), source: "/dev/nvme0n1p1".into(), size: 5e8, used: 5e8 },
        ];
        let health = HashMap::new();
        let alerts = collect(&Inputs { live: &live, root: None, health: &health, baseline: None });
        let keys: Vec<&str> = alerts.iter().map(|a| a.key.as_str()).collect();
        assert_eq!(keys, vec!["disk-full:/", "memory-full"]);
        assert_eq!(alerts[0].level, Level::Danger);
    }

    #[test]
    fn reports_changes_and_slow_links_as_information() {
        let live = live();
        let mut root = Node::new(Class::System, "computer");
        let mut gpu = Node::new(Class::Display, "display");
        gpu.product = Some("Radeon".into());
        gpu.set("pcie", "16.0 GT/s x4");
        gpu.set("pcie_max", "16.0 GT/s x16");
        root.children = vec![gpu];
        root.number(0);
        let baseline = Baseline { saved: "yesterday".into(), devices: vec!["display · Old card".into()] };
        let health = HashMap::new();
        let alerts = collect(&Inputs { live: &live, root: Some(&root), health: &health, baseline: Some(&baseline) });
        assert_eq!(alerts.len(), 2);
        assert!(alerts.iter().all(|a| a.level == Level::Info && !a.notifies()));
        assert!(matches!(alerts[0].issue, Issue::Changes { added: 1, removed: 1 }));
        assert_eq!(slow_link_node(&root, &alerts[1]), Some(1));
    }
}

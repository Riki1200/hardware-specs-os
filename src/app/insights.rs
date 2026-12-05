use std::collections::BTreeSet;

use crate::model::{Class, Node};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemorySpeed {
    pub configured: u32,
    pub rated: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlowLink {
    pub idx: usize,
    pub device: String,
    pub current: String,
    pub max: String,
}

pub fn memory_channels(banks: &[&Node]) -> Option<usize> {
    let mut channels = BTreeSet::new();
    for bank in banks.iter().filter(|b| b.size.is_some()) {
        let names = [bank.config("bank"), bank.config("slot")];
        channels.insert(names.into_iter().flatten().find_map(channel_of)?);
    }
    (!channels.is_empty()).then_some(channels.len())
}

fn channel_of(name: &str) -> Option<String> {
    let upper = name.to_ascii_uppercase();
    if let Some(i) = upper.find("CHANNEL") {
        let rest = upper[i + "CHANNEL".len()..].trim_start_matches([' ', '-', '_']);
        let channel: String = rest.chars().take_while(char::is_ascii_alphanumeric).collect();
        let prefix = upper[..i].split_whitespace().find(|w| w.starts_with('P') && w[1..].chars().all(|c| c.is_ascii_digit()));
        return (!channel.is_empty()).then(|| format!("{}{channel}", prefix.unwrap_or_default()));
    }
    let token = upper.rsplit(['_', ' ', '-']).find(|t| !t.is_empty() && *t != "DIMM")?;
    let mut chars = token.chars();
    let letter = chars.next().filter(char::is_ascii_alphabetic)?;
    let rest: String = chars.collect();
    (!rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())).then(|| letter.to_string())
}

pub const fn channel_key(channels: usize) -> &'static str {
    match channels {
        1 => "memory-channel-single",
        2 => "memory-channel-dual",
        3 => "memory-channel-triple",
        4 => "memory-channel-quad",
        _ => "memory-channel-many",
    }
}

pub fn memory_speed(banks: &[&Node]) -> Option<MemorySpeed> {
    let rate = |bank: &Node, key: &str| bank.config(key)?.trim_end_matches(" MT/s").parse::<u32>().ok();
    banks
        .iter()
        .filter(|b| b.size.is_some())
        .filter_map(|b| Some(MemorySpeed { configured: rate(b, "configured_speed")?, rated: rate(b, "speed")? }))
        .min_by_key(|s| s.configured)
}

impl MemorySpeed {
    pub fn below_rated(&self) -> bool {
        f64::from(self.configured) < f64::from(self.rated) * 0.95
    }
}

pub fn slow_links(root: &Node) -> Vec<SlowLink> {
    root.flatten()
        .into_iter()
        .filter(|n| matches!(n.class, Class::Display | Class::Storage | Class::Network))
        .filter_map(|n| {
            let (current, max) = (n.config("pcie")?, n.config("pcie_max")?);
            (lanes(current)? < lanes(max)?).then(|| SlowLink {
                idx: n.idx,
                device: n.title().to_string(),
                current: current.to_string(),
                max: max.to_string(),
            })
        })
        .collect()
}

fn lanes(link: &str) -> Option<u32> {
    link.rsplit_once(" x")?.1.parse().ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    Machine,
    Processor,
    Memory,
    Graphics,
    Storage,
    Network,
}

impl Fact {
    pub const ALL: [Fact; 6] = [Fact::Machine, Fact::Processor, Fact::Memory, Fact::Graphics, Fact::Storage, Fact::Network];

    pub const fn id(self) -> &'static str {
        match self {
            Fact::Machine => "compare-machine",
            Fact::Processor => "page-processor",
            Fact::Memory => "page-memory",
            Fact::Graphics => "page-graphics",
            Fact::Storage => "page-storage",
            Fact::Network => "page-network",
        }
    }
}

pub fn fact(root: &Node, fact: Fact) -> String {
    let nodes = root.flatten();
    let titles = |class: Class| {
        let mut titles: Vec<&str> = Vec::new();
        for node in nodes.iter().filter(|n| n.class == class) {
            if !titles.contains(&node.title()) {
                titles.push(node.title());
            }
        }
        titles.join(", ")
    };
    match fact {
        Fact::Machine => [root.vendor.as_deref(), root.product.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" "),
        Fact::Processor => titles(Class::Processor),
        Fact::Memory => nodes
            .iter()
            .find(|n| n.class == Class::Memory && n.id == "memory")
            .and_then(|m| m.size)
            .map(crate::format::bytes)
            .unwrap_or_default(),
        Fact::Graphics => titles(Class::Display),
        Fact::Storage => {
            let disks: Vec<&&Node> = nodes.iter().filter(|n| n.class == Class::Disk && n.size.is_some_and(|s| s > 0.0)).collect();
            let total: f64 = disks.iter().filter_map(|d| d.size).sum();
            if disks.is_empty() { String::new() } else { format!("{} × {}", disks.len(), crate::format::bytes(total)) }
        }
        Fact::Network => titles(Class::Network),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank(slot: &str, bank: Option<&str>, size: Option<f64>) -> Node {
        let mut node = Node::new(Class::Memory, "bank:0");
        node.size = size;
        node.set("slot", slot);
        if let Some(bank) = bank {
            node.set("bank", bank);
        }
        node
    }

    #[test]
    fn detects_channels_from_common_locators() {
        type Slots<'a> = &'a [(&'a str, Option<&'a str>)];
        let cases: [(Slots<'_>, Option<usize>); 6] = [
            (&[("DIMM 0", Some("P0 CHANNEL A")), ("DIMM 0", Some("P0 CHANNEL B"))], Some(2)),
            (&[("ChannelA-DIMM0", Some("BANK 0")), ("ChannelA-DIMM1", Some("BANK 1"))], Some(1)),
            (&[("DIMM_A1", None), ("DIMM_B1", None), ("DIMM_C1", None), ("DIMM_D1", None)], Some(4)),
            (&[("A2", None), ("B2", None)], Some(2)),
            (&[("DIMM 1", Some("BANK 0")), ("DIMM 2", Some("BANK 1"))], None),
            (&[], None),
        ];
        for (slots, expected) in cases {
            let nodes: Vec<Node> = slots.iter().map(|(s, b)| bank(s, *b, Some(8e9))).collect();
            let refs: Vec<&Node> = nodes.iter().collect();
            assert_eq!(memory_channels(&refs), expected, "{slots:?}");
        }
    }

    #[test]
    fn ignores_empty_slots_when_counting_channels() {
        let nodes = [bank("DIMM_A1", None, Some(8e9)), bank("DIMM_B1", None, None)];
        let refs: Vec<&Node> = nodes.iter().collect();
        assert_eq!(memory_channels(&refs), Some(1));
        assert_eq!(channel_key(1), "memory-channel-single");
        assert_eq!(channel_key(6), "memory-channel-many");
    }

    #[test]
    fn notices_memory_below_its_rated_speed() {
        let mut fast = bank("A1", None, Some(8e9));
        fast.set("speed", "3600 MT/s");
        fast.set("configured_speed", "2133 MT/s");
        let refs = [&fast];
        let speed = memory_speed(&refs).expect("speed");
        assert_eq!(speed, MemorySpeed { configured: 2133, rated: 3600 });
        assert!(speed.below_rated());
        assert!(!MemorySpeed { configured: 5600, rated: 5600 }.below_rated());
    }

    #[test]
    fn reports_links_with_fewer_lanes_than_possible() {
        let mut root = Node::new(Class::System, "computer");
        let mut gpu = Node::new(Class::Display, "display");
        gpu.product = Some("Radeon".into());
        gpu.set("pcie", "16.0 GT/s x8");
        gpu.set("pcie_max", "16.0 GT/s x16");
        let mut idle = Node::new(Class::Display, "display");
        idle.set("pcie", "2.5 GT/s x16");
        idle.set("pcie_max", "16.0 GT/s x16");
        root.children = vec![gpu, idle];
        root.number(0);
        let links = slow_links(&root);
        assert_eq!(links.len(), 1);
        assert_eq!((links[0].device.as_str(), links[0].current.as_str()), ("Radeon", "16.0 GT/s x8"));
    }

    #[test]
    fn summarizes_a_machine() {
        let mut root = Node::new(Class::System, "computer");
        root.vendor = Some("Gigabyte".into());
        root.product = Some("B550".into());
        let mut cpu = Node::new(Class::Processor, "cpu");
        cpu.product = Some("Ryzen 7".into());
        let mut memory = Node::new(Class::Memory, "memory");
        memory.size = Some(32.0 * 1024.0 * 1024.0 * 1024.0);
        let mut disk = Node::new(Class::Disk, "disk");
        disk.size = Some(1e12);
        root.children = vec![cpu.clone(), cpu, memory, disk];
        assert_eq!(fact(&root, Fact::Machine), "Gigabyte B550");
        assert_eq!(fact(&root, Fact::Processor), "Ryzen 7");
        assert_eq!(fact(&root, Fact::Memory), crate::format::bytes(32.0 * 1024.0 * 1024.0 * 1024.0));
        assert!(fact(&root, Fact::Storage).starts_with("1 × "));
        assert_eq!(fact(&root, Fact::Graphics), "");
    }
}

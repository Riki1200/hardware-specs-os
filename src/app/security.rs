use crate::model::Node;

pub const PREFIX: &str = "vuln.";

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Status {
    Vulnerable,
    Mitigated,
    Unknown,
    NotAffected,
}

impl Status {
    pub fn of(text: &str) -> Status {
        let text = text.trim();
        if text.starts_with("Not affected") {
            Status::NotAffected
        } else if text.starts_with("Vulnerable") {
            Status::Vulnerable
        } else if text.starts_with("Mitigation") {
            Status::Mitigated
        } else {
            Status::Unknown
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Status::Vulnerable => "vuln-vulnerable",
            Status::Mitigated => "vuln-mitigated",
            Status::Unknown => "vuln-unknown",
            Status::NotAffected => "vuln-not-affected",
        }
    }
}

pub struct Vulnerability {
    pub name: String,
    pub status: Status,
    pub detail: String,
}

impl Vulnerability {
    pub fn needs_microcode(&self) -> bool {
        self.status == Status::Vulnerable && self.detail.to_lowercase().contains("microcode")
    }
}

pub fn of(node: &Node) -> Vec<Vulnerability> {
    let mut list: Vec<Vulnerability> = node
        .config
        .iter()
        .filter_map(|(key, value)| {
            let key = key.strip_prefix(PREFIX)?;
            Some(Vulnerability { name: name(key), status: Status::of(value), detail: value.clone() })
        })
        .collect();
    list.sort_by(|a, b| a.status.cmp(&b.status).then_with(|| a.name.cmp(&b.name)));
    list
}

const NAMES: &[(&str, &str)] = &[
    ("spectre_v1", "Spectre v1"),
    ("spectre_v2", "Spectre v2"),
    ("spec_store_bypass", "Spectre v4 (Speculative Store Bypass)"),
    ("meltdown", "Meltdown"),
    ("l1tf", "L1TF (Foreshadow)"),
    ("mds", "MDS (ZombieLoad)"),
    ("tsx_async_abort", "TAA (TSX Asynchronous Abort)"),
    ("itlb_multihit", "iTLB Multihit"),
    ("srbds", "SRBDS (CrossTalk)"),
    ("mmio_stale_data", "MMIO Stale Data"),
    ("retbleed", "Retbleed"),
    ("spec_rstack_overflow", "SRSO (Inception)"),
    ("gather_data_sampling", "GDS (Downfall)"),
    ("reg_file_data_sampling", "RFDS"),
    ("indirect_target_selection", "ITS (Indirect Target Selection)"),
    ("tsa", "TSA (Transient Scheduler Attacks)"),
    ("vmscape", "VMScape"),
    ("ghostwrite", "GhostWrite"),
    ("old_microcode", "Old microcode"),
];

pub fn name(key: &str) -> String {
    match NAMES.iter().find(|(k, _)| *k == key) {
        Some((_, name)) => (*name).to_string(),
        None => {
            let spaced = key.replace('_', " ");
            let mut chars = spaced.chars();
            chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Class;

    #[test]
    fn classifies_kernel_reports() {
        assert_eq!(Status::of("Not affected"), Status::NotAffected);
        assert_eq!(Status::of("Mitigation: IBPB on VMEXIT"), Status::Mitigated);
        assert_eq!(Status::of("Vulnerable: No microcode"), Status::Vulnerable);
        assert_eq!(Status::of("Unknown: Dependent on hypervisor status"), Status::Unknown);
    }

    #[test]
    fn lists_vulnerabilities_worst_first() {
        let mut cpu = Node::new(Class::Processor, "cpu");
        cpu.set("bugs", "spectre_v1");
        cpu.set("vuln.meltdown", "Not affected");
        cpu.set("vuln.spectre_v1", "Mitigation: usercopy barriers");
        cpu.set("vuln.tsa", "Vulnerable: No microcode");
        cpu.set("vuln.new_thing", "Vulnerable");
        let list = of(&cpu);
        let names: Vec<&str> = list.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["New thing", "TSA (Transient Scheduler Attacks)", "Spectre v1", "Meltdown"]);
        assert!(list[1].needs_microcode());
        assert!(!list[0].needs_microcode());
    }
}

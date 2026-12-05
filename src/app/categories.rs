use std::collections::BTreeMap;

use cpui::{Color, IconName};

use super::page::Page;
use super::theme;
use crate::model::{Class, Node};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Category {
    Compute,
    Memory,
    Graphics,
    Storage,
    Network,
    Audio,
    Peripherals,
    Power,
    Connectivity,
    Interconnect,
    Platform,
}

impl Category {
    pub fn of(node: &Node) -> Category {
        match node.class {
            Class::Processor => Category::Compute,
            Class::Memory if node.is_cache() => Category::Compute,
            Class::Memory if node.is_firmware() => Category::Platform,
            Class::Memory => Category::Memory,
            Class::Display | Class::Monitor => Category::Graphics,
            Class::Storage | Class::Disk | Class::Volume => Category::Storage,
            Class::Network => Category::Network,
            Class::Multimedia => Category::Audio,
            Class::Input if node.is_audio_jack() => Category::Audio,
            Class::Input | Class::Printer => Category::Peripherals,
            Class::Generic if is_game_controller(node) => Category::Peripherals,
            Class::Power => Category::Power,
            Class::Communication => Category::Connectivity,
            Class::Bus if node.id == "core" => Category::Platform,
            Class::Bus | Class::Bridge => Category::Interconnect,
            Class::System | Class::Generic => Category::Platform,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Category::Compute => "cat-compute",
            Category::Memory => "cat-memory",
            Category::Graphics => "cat-graphics",
            Category::Storage => "cat-storage",
            Category::Network => "cat-network",
            Category::Audio => "cat-audio",
            Category::Peripherals => "cat-peripherals",
            Category::Power => "cat-power",
            Category::Connectivity => "cat-connectivity",
            Category::Interconnect => "cat-interconnect",
            Category::Platform => "cat-platform",
        }
    }

    pub const fn color(self) -> Color {
        match self {
            Category::Compute => theme::CPU,
            Category::Memory => theme::MEMORY,
            Category::Graphics => theme::GRAPHICS,
            Category::Storage => theme::STORAGE,
            Category::Network => theme::NETWORK,
            Category::Audio => theme::AUDIO,
            Category::Peripherals => theme::PERIPHERAL,
            Category::Power => theme::POWER,
            Category::Connectivity => theme::CONNECTIVITY,
            Category::Interconnect => theme::INTERCONNECT,
            Category::Platform => theme::PLATFORM,
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            Category::Compute => IconName::Cpu,
            Category::Memory => IconName::Layers,
            Category::Graphics => IconName::Monitor,
            Category::Storage => IconName::HardDrive,
            Category::Network => IconName::Wifi,
            Category::Audio => IconName::Headphones,
            Category::Peripherals => IconName::Keyboard,
            Category::Power => IconName::Battery,
            Category::Connectivity => IconName::Bluetooth,
            Category::Interconnect => IconName::Diagram,
            Category::Platform => IconName::Server,
        }
    }

    pub const fn page(self) -> Page {
        match self {
            Category::Compute => Page::Processor,
            Category::Memory => Page::Memory,
            Category::Graphics => Page::Graphics,
            Category::Storage => Page::Storage,
            Category::Network => Page::Network,
            Category::Audio => Page::Audio,
            Category::Peripherals | Category::Power | Category::Connectivity => Page::Peripherals,
            Category::Interconnect => Page::Devices,
            Category::Platform => Page::System,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Bus {
    Pci,
    Usb,
    Bluetooth,
    Legacy,
    Platform,
    Onboard,
}

impl Bus {
    pub const fn id(self) -> &'static str {
        match self {
            Bus::Pci => "bus-pci",
            Bus::Usb => "bus-usb",
            Bus::Bluetooth => "bus-bluetooth",
            Bus::Legacy => "bus-legacy",
            Bus::Platform => "bus-platform",
            Bus::Onboard => "bus-onboard",
        }
    }

    pub const fn color(self) -> Color {
        match self {
            Bus::Pci => theme::CPU,
            Bus::Usb => theme::PERIPHERAL,
            Bus::Bluetooth => theme::CONNECTIVITY,
            Bus::Legacy => theme::AUDIO,
            Bus::Platform => theme::STORAGE,
            Bus::Onboard => theme::INTERCONNECT,
        }
    }

    fn own(node: &Node) -> Option<Bus> {
        if let Some(info) = &node.businfo {
            let prefix = info.split('@').next().unwrap_or_default();
            return Some(match prefix {
                "pci" => Bus::Pci,
                "usb" => Bus::Usb,
                "pnp" | "isa" | "serio" | "parallel" => Bus::Legacy,
                _ => Bus::Platform,
            });
        }
        node.config("bus").map(|bus| match bus {
            "USB" => Bus::Usb,
            "Bluetooth" => Bus::Bluetooth,
            "ISA" | "i8042" | "PS/2" | "RS-232" | "Parport" => Bus::Legacy,
            _ => Bus::Platform,
        })
    }
}

pub fn buses(root: &Node) -> Vec<(&Node, Bus)> {
    fn visit<'a>(node: &'a Node, inherited: Bus, out: &mut Vec<(&'a Node, Bus)>) {
        let bus = Bus::own(node).unwrap_or(inherited);
        out.push((node, bus));
        for child in &node.children {
            visit(child, bus, out);
        }
    }
    let mut out = Vec::new();
    visit(root, Bus::Onboard, &mut out);
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum FlagGroup {
    Vector,
    Crypto,
    Security,
    Virtualization,
    Power,
    Memory,
    Monitoring,
    Core,
}

const VIRTUALIZATION: &[&str] = &[
    "vmx",
    "svm",
    "svm_lock",
    "hypervisor",
    "ept*",
    "vpid",
    "npt",
    "nrip_save",
    "lbrv",
    "tsc_scale",
    "vmcb_clean",
    "flushbyasid",
    "decodeassists",
    "pausefilter",
    "pfthreshold",
    "avic",
    "x2avic",
    "v_*",
    "vgif",
    "vnmi",
    "vmmcall",
    "flexpriority",
    "tpr_shadow",
    "vmsave_vmload",
];
const CRYPTO: &[&str] =
    &["aes", "vaes", "pclmulqdq", "vpclmulqdq", "sha*", "sm3", "sm4", "pmull", "crc32", "rdrand", "rdseed", "rng", "padlock*"];
const SECURITY: &[&str] = &[
    "nx",
    "smep",
    "smap",
    "umip",
    "pku",
    "ospke",
    "ibrs*",
    "ibpb*",
    "stibp*",
    "ssbd",
    "virt_ssbd",
    "md_clear",
    "flush_l1d",
    "sme",
    "sev*",
    "user_shstk",
    "shstk",
    "ibt",
    "tme",
    "sgx*",
    "skinit",
    "spec_ctrl*",
    "arch_capabilities",
    "retpoline*",
    "rsba",
    "srbds_ctrl",
    "bti",
    "paca",
    "pacg",
    "mte",
    "cpuid_fault",
    "pti",
    "tsx_ctrl",
];
const VECTOR: &[&str] = &[
    "sse*",
    "ssse3",
    "pni",
    "avx*",
    "mmx*",
    "3dnow*",
    "fma*",
    "f16c",
    "gfni",
    "xop",
    "misalignsse",
    "amx*",
    "asimd*",
    "neon",
    "sve*",
    "fphp",
    "vsx",
    "altivec",
    "fxsr*",
    "xsave*",
    "xgetbv1",
    "bf16",
    "i8mm",
    "dotprod",
];
const POWER: &[&str] = &[
    "est",
    "eist",
    "tm",
    "tm2",
    "acpi",
    "aperfmperf",
    "cpb",
    "hw_pstate",
    "cppc",
    "hwp*",
    "constant_tsc",
    "nonstop_tsc",
    "tsc",
    "tsc_adjust",
    "tsc_deadline_timer",
    "tsc_known_freq",
    "rapl",
    "arat",
    "ida",
    "pln",
    "pts",
    "epb",
    "monitor",
    "mwait*",
    "dts",
    "therm*",
    "art",
];
const MEMORY: &[&str] = &[
    "pae", "pse", "pse36", "pge", "pat", "mtrr", "lm", "pdpe1gb", "la57", "invpcid*", "pcid", "clflush*", "clwb", "clzero", "cx8", "cx16",
    "erms", "fsrm", "fzrm", "fsrs", "fsrc", "rep_good", "movdir*", "wbnoinvd", "tce", "invlpgb",
];
const MONITORING: &[&str] = &[
    "perfctr*",
    "ibs",
    "pebs",
    "bts",
    "ds_cpl",
    "dtes64",
    "cqm*",
    "cat_l*",
    "cdp_l*",
    "mba",
    "rdt_a",
    "perfmon*",
    "amd_lbr*",
    "lbr*",
    "arch_lbr",
    "irperf",
    "arch_perfmon",
    "pdcm",
    "bpext",
    "proc_feedback",
    "intel_pt",
    "pt",
    "mca",
    "mce",
    "smca",
    "overflow_recov",
    "succor",
    "bus_lock_detect",
    "split_lock_detect",
    "rdpru",
];

impl FlagGroup {
    pub const ALL: [FlagGroup; 8] = [
        FlagGroup::Vector,
        FlagGroup::Crypto,
        FlagGroup::Security,
        FlagGroup::Virtualization,
        FlagGroup::Power,
        FlagGroup::Memory,
        FlagGroup::Monitoring,
        FlagGroup::Core,
    ];

    pub fn of(flag: &str) -> FlagGroup {
        let flag = flag.to_ascii_lowercase();
        let any = |list: &[&str]| {
            list.iter().any(|pattern| match pattern.strip_suffix('*') {
                Some(prefix) => flag.starts_with(prefix),
                None => flag == *pattern,
            })
        };
        if any(VIRTUALIZATION) {
            FlagGroup::Virtualization
        } else if any(CRYPTO) {
            FlagGroup::Crypto
        } else if any(SECURITY) {
            FlagGroup::Security
        } else if any(VECTOR) {
            FlagGroup::Vector
        } else if any(POWER) {
            FlagGroup::Power
        } else if any(MEMORY) {
            FlagGroup::Memory
        } else if any(MONITORING) {
            FlagGroup::Monitoring
        } else {
            FlagGroup::Core
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            FlagGroup::Vector => "flags-vector",
            FlagGroup::Crypto => "flags-crypto",
            FlagGroup::Security => "flags-security",
            FlagGroup::Virtualization => "flags-virtualization",
            FlagGroup::Power => "flags-power",
            FlagGroup::Memory => "flags-memory",
            FlagGroup::Monitoring => "flags-monitoring",
            FlagGroup::Core => "flags-core",
        }
    }

    pub const fn color(self) -> Color {
        match self {
            FlagGroup::Vector => theme::CPU,
            FlagGroup::Crypto => theme::STORAGE,
            FlagGroup::Security => theme::HOT,
            FlagGroup::Virtualization => theme::MEMORY,
            FlagGroup::Power => theme::AUDIO,
            FlagGroup::Memory => theme::NETWORK,
            FlagGroup::Monitoring => theme::PERIPHERAL,
            FlagGroup::Core => theme::INTERCONNECT,
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            FlagGroup::Vector => IconName::Zap,
            FlagGroup::Crypto => IconName::Key,
            FlagGroup::Security => IconName::Shield,
            FlagGroup::Virtualization => IconName::Layers,
            FlagGroup::Power => IconName::Power,
            FlagGroup::Memory => IconName::Database,
            FlagGroup::Monitoring => IconName::Eye,
            FlagGroup::Core => IconName::Cpu,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Peripheral {
    Keyboards,
    Pointing,
    GameControllers,
    Wireless,
    Power,
    Hubs,
    Controls,
    Printers,
    Other,
}

impl Peripheral {
    pub fn of(node: &Node) -> Peripheral {
        let description = node.description.as_deref().unwrap_or_default();
        let text = [node.product.as_deref(), node.config("model"), Some(description)].into_iter().flatten().collect::<Vec<_>>().join(" ");
        let text = text.to_lowercase();
        match node.class {
            Class::Power => Peripheral::Power,
            Class::Printer => Peripheral::Printers,
            Class::Communication if text.contains("bluetooth") || node.config("driver") == Some("btusb") => Peripheral::Wireless,
            Class::Communication => Peripheral::Controls,
            Class::Bus => Peripheral::Hubs,
            _ if node.id == "thunderbolt" => Peripheral::Controls,
            _ if is_game_controller(node) => Peripheral::GameControllers,
            _ if description == "Keyboard" || text.contains("keyboard") => Peripheral::Keyboards,
            _ if matches!(description, "Mouse" | "Touchpad" | "Tablet" | "Touchscreen") || text.contains("mouse") => Peripheral::Pointing,
            _ if node.config("bus") == Some("Bluetooth") || text.contains("receiver") || text.contains("wireless") => Peripheral::Wireless,
            _ if description == "Button" || matches!(node.config("bus"), Some("Host" | "ISA")) => Peripheral::Controls,
            _ => Peripheral::Other,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Peripheral::Keyboards => "per-keyboards",
            Peripheral::Pointing => "per-pointing",
            Peripheral::GameControllers => "per-game",
            Peripheral::Wireless => "per-wireless",
            Peripheral::Power => "per-power",
            Peripheral::Hubs => "per-hubs",
            Peripheral::Controls => "per-controls",
            Peripheral::Printers => "per-printers",
            Peripheral::Other => "per-other",
        }
    }

    pub const fn color(self) -> Color {
        match self {
            Peripheral::Keyboards => theme::CPU,
            Peripheral::Pointing => theme::PERIPHERAL,
            Peripheral::GameControllers => theme::GRAPHICS,
            Peripheral::Wireless => theme::CONNECTIVITY,
            Peripheral::Power => theme::POWER,
            Peripheral::Hubs => theme::INTERCONNECT,
            Peripheral::Controls => theme::AUDIO,
            Peripheral::Printers => theme::NETWORK,
            Peripheral::Other => theme::PLATFORM,
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            Peripheral::Keyboards => IconName::Keyboard,
            Peripheral::Pointing => IconName::Mouse,
            Peripheral::GameControllers => IconName::PlaySquare,
            Peripheral::Wireless => IconName::Bluetooth,
            Peripheral::Power => IconName::Battery,
            Peripheral::Hubs => IconName::Usb,
            Peripheral::Controls => IconName::Power,
            Peripheral::Printers => IconName::Printer,
            Peripheral::Other => IconName::Cube,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum DiskKind {
    Nvme,
    Ssd,
    Hdd,
    Removable,
    Optical,
    Other,
}

impl DiskKind {
    pub fn of(node: &Node) -> DiskKind {
        let description = node.description.as_deref().unwrap_or_default().to_lowercase();
        let removable = node.caps.iter().any(|(k, _)| k == "removable") || node.is_usb();
        if description.contains("optical") || node.id.starts_with("cdrom") {
            DiskKind::Optical
        } else if description.contains("nvme") {
            DiskKind::Nvme
        } else if removable {
            DiskKind::Removable
        } else {
            match node.config("media") {
                Some("SSD") => DiskKind::Ssd,
                Some("HDD") => DiskKind::Hdd,
                _ => DiskKind::Other,
            }
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            DiskKind::Nvme => "disk-nvme",
            DiskKind::Ssd => "disk-ssd",
            DiskKind::Hdd => "disk-hdd",
            DiskKind::Removable => "disk-removable",
            DiskKind::Optical => "disk-optical",
            DiskKind::Other => "disk-other",
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            DiskKind::Nvme | DiskKind::Ssd => IconName::Zap,
            DiskKind::Hdd | DiskKind::Other => IconName::HardDrive,
            DiskKind::Removable => IconName::Usb,
            DiskKind::Optical => IconName::Circle,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum AudioKind {
    Onboard,
    Display,
    Usb,
}

impl AudioKind {
    pub fn of(node: &Node) -> AudioKind {
        let text = [node.product.as_deref(), node.description.as_deref(), node.config("soundcard")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if node.is_usb() {
            AudioKind::Usb
        } else if text.contains("hdmi") || text.contains("displayport") || text.contains("/dp") {
            AudioKind::Display
        } else {
            AudioKind::Onboard
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            AudioKind::Onboard => "audio-onboard",
            AudioKind::Display => "audio-display",
            AudioKind::Usb => "audio-usb",
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            AudioKind::Onboard => IconName::Headphones,
            AudioKind::Display => IconName::Monitor,
            AudioKind::Usb => IconName::Usb,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum NetworkKind {
    Ethernet,
    Wireless,
    Other,
}

impl NetworkKind {
    pub fn of(node: &Node) -> NetworkKind {
        let description = node.description.as_deref().unwrap_or_default().to_lowercase();
        if node.config("wireless").is_some() || description.contains("wireless") {
            NetworkKind::Wireless
        } else if description.contains("ethernet") {
            NetworkKind::Ethernet
        } else {
            NetworkKind::Other
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            NetworkKind::Ethernet => "net-ethernet",
            NetworkKind::Wireless => "net-wireless",
            NetworkKind::Other => "net-other",
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            NetworkKind::Ethernet => IconName::Globe,
            NetworkKind::Wireless => IconName::Wifi,
            NetworkKind::Other => IconName::Link,
        }
    }
}

pub fn is_game_controller(node: &Node) -> bool {
    node.description.as_deref() == Some("Game controller")
        || matches!(node.config("driver"), Some("xpad" | "hid-playstation" | "hid-nintendo" | "hid-steam" | "joydev"))
}

pub fn group_by<'a, K: Ord + Copy>(nodes: impl IntoIterator<Item = &'a Node>, key: impl Fn(&Node) -> K) -> Vec<(K, Vec<&'a Node>)> {
    group_by_key(nodes, |node| key(node))
}

pub fn group_by_key<T, K: Ord + Copy>(items: impl IntoIterator<Item = T>, key: impl Fn(&T) -> K) -> Vec<(K, Vec<T>)> {
    let mut groups: BTreeMap<K, Vec<T>> = BTreeMap::new();
    for item in items {
        groups.entry(key(&item)).or_default().push(item);
    }
    groups.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(class: Class, id: &str, description: &str) -> Node {
        Node { description: Some(description.into()), ..Node::new(class, id) }
    }

    #[test]
    fn sorts_devices_into_categories() {
        let mut jack = node(Class::Input, "input", crate::model::AUDIO_JACK);
        jack.product = Some("HDA Front Headphone".into());
        let mut pad = node(Class::Generic, "usb", "USB device");
        pad.set("driver", "xpad");
        let cases = [
            (Node::new(Class::Processor, "cpu"), Category::Compute),
            (Node::new(Class::Memory, "cache:0"), Category::Compute),
            (Node::new(Class::Memory, "firmware"), Category::Platform),
            (Node::new(Class::Memory, "bank:0"), Category::Memory),
            (Node::new(Class::Monitor, "monitor"), Category::Graphics),
            (Node::new(Class::Volume, "volume"), Category::Storage),
            (jack, Category::Audio),
            (node(Class::Input, "input", "Mouse"), Category::Peripherals),
            (pad, Category::Peripherals),
            (Node::new(Class::Generic, "generic"), Category::Platform),
            (Node::new(Class::Bus, "core"), Category::Platform),
            (Node::new(Class::Bridge, "pci"), Category::Interconnect),
            (Node::new(Class::Communication, "usb"), Category::Connectivity),
            (Node::new(Class::Power, "battery"), Category::Power),
        ];
        for (node, expected) in cases {
            assert_eq!(Category::of(&node), expected, "{} {:?}", node.id, node.class);
            assert!(expected.id().starts_with("cat-"));
        }
    }

    #[test]
    fn inherits_the_bus_from_the_parent_device() {
        let mut root = Node::new(Class::System, "computer");
        let mut audio = Node::new(Class::Multimedia, "multimedia");
        audio.businfo = Some("pci@0000:13:00.6".into());
        audio.children = vec![node(Class::Input, "input", crate::model::AUDIO_JACK)];
        let mut usb = Node::new(Class::Input, "usb");
        usb.businfo = Some("usb@1:5".into());
        usb.children = vec![node(Class::Input, "input", "Keyboard")];
        let mut speaker = node(Class::Input, "input", "Input device");
        speaker.set("bus", "ISA");
        let mut remote = node(Class::Input, "input", "Input device");
        remote.set("bus", "Bluetooth");
        let mut button = node(Class::Input, "input", "Button");
        button.set("bus", "Host");
        let mut serial = Node::new(Class::Communication, "pnp00:00");
        serial.businfo = Some("pnp@00:00".into());
        root.children = vec![audio, usb, speaker, remote, button, serial, Node::new(Class::Memory, "memory")];
        let found: Vec<Bus> = buses(&root).into_iter().map(|(_, bus)| bus).collect();
        assert_eq!(
            found,
            [Bus::Onboard, Bus::Pci, Bus::Pci, Bus::Usb, Bus::Usb, Bus::Legacy, Bus::Bluetooth, Bus::Platform, Bus::Legacy, Bus::Onboard]
        );
    }

    #[test]
    fn groups_cpu_flags_by_purpose() {
        let cases = [
            ("avx512f", FlagGroup::Vector),
            ("sse4_2", FlagGroup::Vector),
            ("xsaveopt", FlagGroup::Vector),
            ("aes", FlagGroup::Crypto),
            ("sha_ni", FlagGroup::Crypto),
            ("rdrand", FlagGroup::Crypto),
            ("smep", FlagGroup::Security),
            ("ibrs_enhanced", FlagGroup::Security),
            ("svm", FlagGroup::Virtualization),
            ("vmx", FlagGroup::Virtualization),
            ("v_spec_ctrl", FlagGroup::Virtualization),
            ("constant_tsc", FlagGroup::Power),
            ("cpb", FlagGroup::Power),
            ("pdpe1gb", FlagGroup::Memory),
            ("clflushopt", FlagGroup::Memory),
            ("perfctr_core", FlagGroup::Monitoring),
            ("cqm_llc", FlagGroup::Monitoring),
            ("fpu", FlagGroup::Core),
            ("ht", FlagGroup::Core),
            ("AVX2", FlagGroup::Vector),
        ];
        for (flag, expected) in cases {
            assert_eq!(FlagGroup::of(flag), expected, "{flag}");
        }
    }

    #[test]
    fn classifies_peripherals() {
        let mut keyboard_hid = node(Class::Input, "usb", "Human interface device");
        keyboard_hid.set("model", "Aluminium Keyboard (ANSI)");
        let mut receiver = node(Class::Input, "usb", "Human interface device");
        receiver.product = Some("USB Receiver".into());
        let mut bluetooth = node(Class::Communication, "usb", "Bluetooth wireless interface");
        bluetooth.set("driver", "btusb");
        let mut pad = node(Class::Generic, "usb", "USB device");
        pad.set("driver", "xpad");
        let mut speaker = node(Class::Input, "input", "Input device");
        speaker.set("bus", "ISA");
        let cases = [
            (keyboard_hid, Peripheral::Keyboards),
            (node(Class::Input, "input", "Keyboard"), Peripheral::Keyboards),
            (node(Class::Input, "input", "Mouse"), Peripheral::Pointing),
            (node(Class::Input, "input", "Game controller"), Peripheral::GameControllers),
            (pad, Peripheral::GameControllers),
            (receiver, Peripheral::Wireless),
            (bluetooth, Peripheral::Wireless),
            (node(Class::Power, "battery", "Device battery"), Peripheral::Power),
            (node(Class::Bus, "usb", "USB hub"), Peripheral::Hubs),
            (node(Class::Input, "input", "Button"), Peripheral::Controls),
            (speaker, Peripheral::Controls),
            (node(Class::Communication, "pnp00:00", "Serial port"), Peripheral::Controls),
            (node(Class::Printer, "usb", "Printer"), Peripheral::Printers),
            (node(Class::Generic, "usb", "USB device"), Peripheral::Other),
        ];
        for (node, expected) in cases {
            assert_eq!(Peripheral::of(&node), expected, "{:?}", node.description);
        }
    }

    #[test]
    fn classifies_disks_audio_and_network_adapters() {
        let mut ssd = node(Class::Disk, "disk", "ATA disk");
        ssd.set("media", "SSD");
        let mut hdd = node(Class::Disk, "disk", "ATA disk");
        hdd.set("media", "HDD");
        let mut stick = node(Class::Disk, "disk", "SCSI disk");
        stick.cap("removable", "Removable");
        assert_eq!(DiskKind::of(&node(Class::Disk, "disk", "NVMe disk")), DiskKind::Nvme);
        assert_eq!(DiskKind::of(&ssd), DiskKind::Ssd);
        assert_eq!(DiskKind::of(&hdd), DiskKind::Hdd);
        assert_eq!(DiskKind::of(&stick), DiskKind::Removable);
        assert_eq!(DiskKind::of(&node(Class::Disk, "cdrom", "DVD writer")), DiskKind::Optical);
        assert_eq!(DiskKind::of(&node(Class::Disk, "disk", "Disk")), DiskKind::Other);

        let mut hdmi = node(Class::Multimedia, "multimedia", "Audio device");
        hdmi.product = Some("Navi 21/23 HDMI/DP Audio Controller".into());
        let mut usb = node(Class::Multimedia, "usb", "USB audio device");
        usb.businfo = Some("usb@1:3".into());
        assert_eq!(AudioKind::of(&hdmi), AudioKind::Display);
        assert_eq!(AudioKind::of(&usb), AudioKind::Usb);
        assert_eq!(AudioKind::of(&node(Class::Multimedia, "multimedia", "Audio device")), AudioKind::Onboard);

        let mut wifi = node(Class::Network, "network", "Wireless interface");
        wifi.set("wireless", "IEEE 802.11");
        assert_eq!(NetworkKind::of(&wifi), NetworkKind::Wireless);
        assert_eq!(NetworkKind::of(&node(Class::Network, "network", "Ethernet interface")), NetworkKind::Ethernet);
        assert_eq!(NetworkKind::of(&node(Class::Network, "network", "Network interface")), NetworkKind::Other);
    }

    #[test]
    fn groups_nodes_in_key_order() {
        let nodes = [node(Class::Input, "a", "Mouse"), node(Class::Input, "b", "Keyboard"), node(Class::Input, "c", "Mouse")];
        let groups = group_by(&nodes, Peripheral::of);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, Peripheral::Keyboards);
        assert_eq!(groups[1].1.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), ["a", "c"]);
    }
}

use cpui::{Color, IconName};

use super::theme;
use crate::model::{Class, Node};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Overview,
    Processor,
    Memory,
    Graphics,
    Storage,
    Network,
    Audio,
    Peripherals,
    Sensors,
    Activity,
    Benchmark,
    System,
    Devices,
}

impl Page {
    pub const ALL: [Page; 13] = [
        Page::Overview,
        Page::Processor,
        Page::Memory,
        Page::Graphics,
        Page::Storage,
        Page::Network,
        Page::Audio,
        Page::Peripherals,
        Page::Sensors,
        Page::Activity,
        Page::Benchmark,
        Page::System,
        Page::Devices,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Page::Overview => "page-overview",
            Page::Processor => "page-processor",
            Page::Memory => "page-memory",
            Page::Graphics => "page-graphics",
            Page::Storage => "page-storage",
            Page::Network => "page-network",
            Page::Audio => "page-audio",
            Page::Peripherals => "page-peripherals",
            Page::Sensors => "page-sensors",
            Page::Activity => "page-activity",
            Page::Benchmark => "page-benchmark",
            Page::System => "page-system",
            Page::Devices => "page-devices",
        }
    }

    pub const fn icon(self) -> IconName {
        match self {
            Page::Overview => IconName::Home,
            Page::Processor => IconName::Cpu,
            Page::Memory => IconName::Layers,
            Page::Graphics => IconName::Monitor,
            Page::Storage => IconName::HardDrive,
            Page::Network => IconName::Wifi,
            Page::Audio => IconName::Headphones,
            Page::Peripherals => IconName::Usb,
            Page::Sensors => IconName::Flame,
            Page::Activity => IconName::Timer,
            Page::Benchmark => IconName::Rocket,
            Page::System => IconName::Server,
            Page::Devices => IconName::ListTree,
        }
    }

    pub const fn color(self) -> Color {
        match self {
            Page::Overview | Page::System | Page::Devices => theme::SYSTEM,
            Page::Processor => theme::CPU,
            Page::Memory => theme::MEMORY,
            Page::Graphics => theme::GRAPHICS,
            Page::Storage => theme::STORAGE,
            Page::Network => theme::NETWORK,
            Page::Audio => theme::AUDIO,
            Page::Peripherals => theme::PERIPHERAL,
            Page::Sensors => theme::PLATFORM,
            Page::Activity => theme::CONNECTIVITY,
            Page::Benchmark => theme::ACCENT,
        }
    }

    pub const fn section(self) -> Option<&'static str> {
        match self {
            Page::Processor => Some("nav-components"),
            Page::Sensors => Some("nav-monitoring"),
            Page::System => Some("nav-system"),
            _ => None,
        }
    }

    pub const fn searchable(self) -> bool {
        !matches!(self, Page::Overview | Page::Benchmark)
    }

    pub const fn counted(self) -> bool {
        !matches!(self, Page::Overview | Page::Sensors | Page::Activity | Page::Benchmark)
    }

    pub fn includes(self, node: &Node) -> bool {
        match self {
            Page::Overview | Page::Devices | Page::Sensors | Page::Activity | Page::Benchmark => false,
            Page::Processor => node.class == Class::Processor || node.is_cache(),
            Page::Memory => node.class == Class::Memory && !node.is_cache() && !node.is_firmware(),
            Page::Graphics => matches!(node.class, Class::Display | Class::Monitor),
            Page::Storage => matches!(node.class, Class::Storage | Class::Disk | Class::Volume),
            Page::Network => node.class == Class::Network,
            Page::Audio => node.class == Class::Multimedia,
            Page::Peripherals => {
                let usb_device =
                    node.is_usb() && node.id != "usbhost" && !matches!(node.class, Class::Storage | Class::Multimedia | Class::Network);
                (node.is_evdev() && !node.is_audio_jack())
                    || usb_device
                    || matches!(node.class, Class::Communication | Class::Power | Class::Printer)
                    || node.id == "thunderbolt"
            }
            Page::System => (node.idx == 0 && node.class == Class::System) || node.id == "core" || node.is_firmware(),
        }
    }

    pub fn count(self, nodes: &[&Node]) -> usize {
        match self {
            Page::Devices => nodes.len(),
            Page::Processor => nodes.iter().filter(|n| n.class == Class::Processor).count(),
            Page::Memory => nodes.iter().filter(|n| n.is_bank() && n.size.is_some()).count().max(1),
            Page::Storage => nodes.iter().filter(|n| n.class == Class::Disk).count(),
            _ => nodes.iter().filter(|n| self.includes(n)).count(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_jacks_belong_to_audio_controllers() {
        let mut jack = Node::new(Class::Input, "input");
        jack.description = Some(crate::model::AUDIO_JACK.into());
        assert!(!Page::Peripherals.includes(&jack));
        let mut mouse = Node::new(Class::Input, "input");
        mouse.description = Some("Mouse".into());
        assert!(Page::Peripherals.includes(&mouse));
    }

    #[test]
    fn caches_are_part_of_the_processor() {
        let cache = Node::new(Class::Memory, "cache:0");
        assert!(Page::Processor.includes(&cache));
        assert!(!Page::Memory.includes(&cache));
    }
}

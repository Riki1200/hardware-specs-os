use cpui::{BaseColor, Color, IconName, Theme};

use crate::model::Class;

pub const ACCENT: Color = Color::hex(0x7c3aed);
pub const CPU: Color = Color::hex(0x3b82f6);
pub const MEMORY: Color = Color::hex(0xa855f7);
pub const GRAPHICS: Color = Color::hex(0xf43f5e);
pub const STORAGE: Color = Color::hex(0x10b981);
pub const NETWORK: Color = Color::hex(0x06b6d4);
pub const AUDIO: Color = Color::hex(0xeab308);
pub const PERIPHERAL: Color = Color::hex(0xd946ef);
pub const SYSTEM: Color = Color::hex(0x8b5cf6);
pub const POWER: Color = Color::hex(0x84cc16);
pub const CONNECTIVITY: Color = Color::hex(0x6366f1);
pub const INTERCONNECT: Color = Color::hex(0x64748b);
pub const PLATFORM: Color = Color::hex(0xf97316);
pub const HOT: Color = Color::hex(0xef4444);
pub const WARM: Color = Color::hex(0xf59e0b);
pub const COOL: Color = Color::hex(0x22c55e);
pub const DOWNLOAD: Color = Color::hex(0x06b6d4);
pub const UPLOAD: Color = Color::hex(0xf472b6);
pub const GOLD: Color = Color::hex(0xd4a017);

pub fn themes() -> (Theme, Theme) {
    let tune = |theme: Theme| theme.with_base_color(BaseColor::Zinc).with_accent(ACCENT).with_radius(8.0);
    (tune(Theme::light()), tune(Theme::dark()))
}

pub fn load_color(fraction: f32) -> Color {
    if fraction < 0.6 { COOL.mix(WARM, fraction / 0.6) } else { WARM.mix(HOT, ((fraction - 0.6) / 0.4).min(1.0)) }
}

pub fn class_icon(class: Class) -> IconName {
    match class {
        Class::System => IconName::Laptop,
        Class::Bus => IconName::Diagram,
        Class::Memory => IconName::Layers,
        Class::Processor => IconName::Cpu,
        Class::Bridge => IconName::Link,
        Class::Display | Class::Monitor => IconName::Monitor,
        Class::Multimedia => IconName::Headphones,
        Class::Storage => IconName::Database,
        Class::Disk | Class::Volume => IconName::HardDrive,
        Class::Network => IconName::Wifi,
        Class::Input => IconName::Keyboard,
        Class::Power => IconName::Battery,
        Class::Communication => IconName::Bluetooth,
        Class::Printer => IconName::Printer,
        Class::Generic => IconName::Cube,
    }
}

pub fn class_color(class: Class) -> Color {
    match class {
        Class::Processor => CPU,
        Class::Memory => MEMORY,
        Class::Display | Class::Monitor => GRAPHICS,
        Class::Storage | Class::Disk | Class::Volume => STORAGE,
        Class::Network => NETWORK,
        Class::Multimedia => AUDIO,
        Class::Input | Class::Bus | Class::Power | Class::Communication | Class::Printer => PERIPHERAL,
        Class::System | Class::Bridge | Class::Generic => SYSTEM,
    }
}

pub fn filesystem_color(filesystem: Option<&str>) -> Color {
    match filesystem {
        Some("btrfs") => Color::hex(0x10b981),
        Some("ext2" | "ext3" | "ext4") => Color::hex(0x3b82f6),
        Some("xfs") => Color::hex(0x6366f1),
        Some("vfat" | "exfat") => Color::hex(0xf59e0b),
        Some("ntfs") => Color::hex(0x0ea5e9),
        Some("swap") => Color::hex(0xef4444),
        Some("crypto_LUKS") => Color::hex(0xa855f7),
        Some(_) => Color::hex(0x14b8a6),
        None => Color::hex(0x71717a),
    }
}

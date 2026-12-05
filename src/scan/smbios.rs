use super::util::is_placeholder;

pub const BIOS: u8 = 0;
pub const SYSTEM: u8 = 1;
pub const BASEBOARD: u8 = 2;
pub const CHASSIS: u8 = 3;
pub const PROCESSOR: u8 = 4;
pub const MEMORY_ARRAY: u8 = 16;
pub const MEMORY_DEVICE: u8 = 17;
const END_OF_TABLE: u8 = 127;

pub struct Structure {
    pub kind: u8,
    data: Vec<u8>,
    strings: Vec<String>,
}

pub fn parse(table: &[u8]) -> Vec<Structure> {
    let mut structures = Vec::new();
    let mut offset = 0;
    while offset + 4 <= table.len() {
        let kind = table[offset];
        let len = usize::from(table[offset + 1]);
        if len < 4 || offset + len > table.len() {
            break;
        }
        let data = table[offset..offset + len].to_vec();
        let (strings, next) = read_strings(table, offset + len);
        structures.push(Structure { kind, data, strings });
        if kind == END_OF_TABLE {
            break;
        }
        offset = next;
    }
    structures
}

fn read_strings(table: &[u8], start: usize) -> (Vec<String>, usize) {
    let mut strings = Vec::new();
    let mut pos = start;
    if table.get(pos..pos + 2) == Some(&[0, 0]) {
        return (strings, pos + 2);
    }
    while pos < table.len() {
        let end = table[pos..].iter().position(|&b| b == 0).map_or(table.len(), |p| pos + p);
        strings.push(String::from_utf8_lossy(&table[pos..end]).trim().to_string());
        pos = end + 1;
        if pos >= table.len() || table[pos] == 0 {
            return (strings, pos + 1);
        }
    }
    (strings, pos)
}

impl Structure {
    pub fn byte(&self, offset: usize) -> Option<u8> {
        self.data.get(offset).copied()
    }

    pub fn word(&self, offset: usize) -> Option<u16> {
        let b = self.data.get(offset..offset + 2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn dword(&self, offset: usize) -> Option<u32> {
        let b = self.data.get(offset..offset + 4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn qword(&self, offset: usize) -> Option<u64> {
        let b = self.data.get(offset..offset + 8)?;
        Some(u64::from_le_bytes(b.try_into().ok()?))
    }

    pub fn string(&self, offset: usize) -> Option<String> {
        let index = usize::from(self.byte(offset)?).checked_sub(1)?;
        self.strings.get(index).filter(|s| !is_placeholder(s)).cloned()
    }

    pub fn uuid(&self, offset: usize) -> Option<String> {
        let b = self.data.get(offset..offset + 16)?;
        if b.iter().all(|&x| x == 0) || b.iter().all(|&x| x == 0xff) {
            return None;
        }
        let order = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15];
        let hex: Vec<String> = order.iter().map(|&i| format!("{:02x}", b[i])).collect();
        Some(format!(
            "{}-{}-{}-{}-{}",
            hex[0..4].concat(),
            hex[4..6].concat(),
            hex[6..8].concat(),
            hex[8..10].concat(),
            hex[10..16].concat()
        ))
    }
}

pub struct MemoryDevice {
    pub size: Option<u64>,
    pub locator: Option<String>,
    pub bank: Option<String>,
    pub form: Option<&'static str>,
    pub kind: Option<&'static str>,
    pub speed: Option<u32>,
    pub configured_speed: Option<u32>,
    pub vendor: Option<String>,
    pub serial: Option<String>,
    pub part: Option<String>,
    pub rank: Option<u8>,
    pub voltage: Option<u16>,
    pub data_width: Option<u16>,
    pub total_width: Option<u16>,
}

impl MemoryDevice {
    pub fn from_structure(s: &Structure) -> MemoryDevice {
        let size = s.word(0x0C).and_then(|raw| match raw {
            0 | 0xFFFF => None,
            0x7FFF => s.dword(0x1C).map(|mb| u64::from(mb & 0x7FFF_FFFF) << 20),
            r if r & 0x8000 != 0 => Some(u64::from(r & 0x7FFF) << 10),
            r => Some(u64::from(r) << 20),
        });
        let speed = |offset: usize, extended: usize| {
            s.word(offset).and_then(|v| match v {
                0 => None,
                0xFFFF => s.dword(extended),
                v => Some(u32::from(v)),
            })
        };
        let width = |offset: usize| s.word(offset).filter(|&w| w != 0 && w != 0xFFFF);
        MemoryDevice {
            size,
            locator: s.string(0x10),
            bank: s.string(0x11),
            form: s.byte(0x0E).and_then(form_factor),
            kind: s.byte(0x12).and_then(memory_type),
            speed: speed(0x15, 0x54),
            configured_speed: speed(0x20, 0x58),
            vendor: s.string(0x17),
            serial: s.string(0x18),
            part: s.string(0x1A).map(|p| p.trim().to_string()),
            rank: s.byte(0x1B).map(|r| r & 0x0F).filter(|&r| r > 0),
            voltage: s.word(0x26).filter(|&v| v > 0),
            data_width: width(0x0A),
            total_width: width(0x08),
        }
    }
}

fn form_factor(code: u8) -> Option<&'static str> {
    Some(match code {
        0x03 => "SIMM",
        0x04 => "SIP",
        0x05 => "Chip",
        0x06 => "DIP",
        0x07 => "ZIP",
        0x08 => "Proprietary card",
        0x09 => "DIMM",
        0x0A => "TSOP",
        0x0B => "Row of chips",
        0x0C => "RIMM",
        0x0D => "SODIMM",
        0x0E => "SRIMM",
        0x0F => "FB-DIMM",
        0x10 => "Die",
        0x11 => "CAMM",
        _ => return None,
    })
}

fn memory_type(code: u8) -> Option<&'static str> {
    Some(match code {
        0x07 => "RAM",
        0x0F => "SDRAM",
        0x11 => "RDRAM",
        0x12 => "DDR",
        0x13 => "DDR2",
        0x14 => "DDR2 FB-DIMM",
        0x18 => "DDR3",
        0x19 => "FBD2",
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x20 => "HBM",
        0x21 => "HBM2",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        0x24 => "HBM3",
        _ => return None,
    })
}

pub fn ecc_type(code: u8) -> Option<&'static str> {
    Some(match code {
        0x03 => "none",
        0x04 => "parity",
        0x05 => "single-bit ECC",
        0x06 => "multi-bit ECC",
        0x07 => "CRC",
        _ => return None,
    })
}

pub fn bios_capabilities(s: &Structure) -> Vec<(&'static str, &'static str)> {
    const CHARACTERISTICS: &[(u32, &str, &str)] = &[
        (4, "isa", "ISA bus"),
        (7, "pci", "PCI bus"),
        (9, "pnp", "Plug-and-Play"),
        (10, "apm", "Advanced Power Management"),
        (11, "upgrade", "BIOS EEPROM can be upgraded"),
        (12, "shadowing", "BIOS shadowing"),
        (15, "cdboot", "Booting from CD-ROM"),
        (16, "bootselect", "Selectable boot path"),
        (17, "socketedrom", "BIOS ROM is socketed"),
        (19, "edd", "Enhanced Disk Drive extensions"),
    ];
    const EXTENSION_1: &[(u8, &str, &str)] = &[(0x01, "acpi", "ACPI"), (0x02, "usb", "USB legacy emulation")];
    const EXTENSION_2: &[(u8, &str, &str)] = &[
        (0x01, "biosbootspecification", "BIOS boot specification"),
        (0x02, "netboot", "Function-key initiated network service boot"),
        (0x08, "uefi", "UEFI specification is supported"),
        (0x10, "virtualmachine", "This is a virtual machine"),
    ];
    let mut caps = Vec::new();
    if let Some(bits) = s.qword(0x0A) {
        caps.extend(CHARACTERISTICS.iter().filter(|(bit, ..)| bits & (1 << bit) != 0).map(|(_, k, d)| (*k, *d)));
    }
    for (offset, table) in [(0x12, EXTENSION_1), (0x13, EXTENSION_2)] {
        if let Some(byte) = s.byte(offset) {
            caps.extend(table.iter().filter(|(mask, ..)| byte & mask != 0).map(|(_, k, d)| (*k, *d)));
        }
    }
    caps
}

pub fn bios_rom_size(s: &Structure) -> Option<u64> {
    match s.byte(0x09)? {
        0xFF => {
            let extended = s.word(0x18)?;
            let n = u64::from(extended & 0x3FFF);
            Some(if extended & 0xC000 == 0 { n << 20 } else { n << 30 })
        }
        n => Some((u64::from(n) + 1) << 16),
    }
}

#[cfg(test)]
pub fn build(kind: u8, len: u8, fields: &[(usize, &[u8])], strings: &[&str]) -> Vec<u8> {
    let mut bytes = vec![0u8; usize::from(len)];
    bytes[0] = kind;
    bytes[1] = len;
    for (offset, value) in fields {
        bytes[*offset..*offset + value.len()].copy_from_slice(value);
    }
    for text in strings {
        bytes.extend_from_slice(text.as_bytes());
        bytes.push(0);
    }
    if strings.is_empty() {
        bytes.push(0);
    }
    bytes.push(0);
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Vec<u8> {
        let mut d = vec![0u8; 0x5C];
        d[0] = MEMORY_DEVICE;
        d[1] = 0x5C;
        d[0x08..0x0A].copy_from_slice(&64u16.to_le_bytes());
        d[0x0A..0x0C].copy_from_slice(&64u16.to_le_bytes());
        d[0x0C..0x0E].copy_from_slice(&16384u16.to_le_bytes());
        d[0x0E] = 0x09;
        d[0x10] = 1;
        d[0x11] = 2;
        d[0x12] = 0x22;
        d[0x15..0x17].copy_from_slice(&6000u16.to_le_bytes());
        d[0x17] = 3;
        d[0x18] = 4;
        d[0x1A] = 5;
        d[0x1B] = 1;
        d[0x20..0x22].copy_from_slice(&6000u16.to_le_bytes());
        d[0x26..0x28].copy_from_slice(&1350u16.to_le_bytes());
        for s in ["DIMM 1", "P0 CHANNEL A", "Kingston", "1234ABCD", "KF560C36-16"] {
            d.extend_from_slice(s.as_bytes());
            d.push(0);
        }
        d.push(0);
        d.extend_from_slice(&[END_OF_TABLE, 4, 0xFF, 0xFF, 0, 0]);
        d
    }

    #[test]
    fn decodes_memory_device() {
        let structures = parse(&table());
        assert_eq!(structures.len(), 2);
        assert_eq!(structures[1].kind, END_OF_TABLE);
        let m = MemoryDevice::from_structure(&structures[0]);
        assert_eq!(m.size, Some(16 << 30));
        assert_eq!(m.kind, Some("DDR5"));
        assert_eq!(m.form, Some("DIMM"));
        assert_eq!(m.speed, Some(6000));
        assert_eq!(m.locator.as_deref(), Some("DIMM 1"));
        assert_eq!(m.vendor.as_deref(), Some("Kingston"));
        assert_eq!(m.part.as_deref(), Some("KF560C36-16"));
        assert_eq!(m.rank, Some(1));
        assert_eq!(m.voltage, Some(1350));
    }

    #[test]
    fn handles_empty_slots_and_truncated_tables() {
        let mut t = table();
        t[0x0C] = 0;
        t[0x0D] = 0;
        assert_eq!(MemoryDevice::from_structure(&parse(&t)[0]).size, None);
        for len in 0..t.len() {
            let _ = parse(&t[..len]).iter().map(MemoryDevice::from_structure).count();
        }
    }

    #[test]
    fn decodes_bios_capabilities_and_rom_size() {
        let characteristics: u64 = (1 << 7) | (1 << 11) | (1 << 15) | (1 << 16);
        let bios = build(
            BIOS,
            0x1A,
            &[
                (0x04, &[1]),
                (0x05, &[2]),
                (0x09, &[0xFF]),
                (0x0A, &characteristics.to_le_bytes()),
                (0x12, &[0x03]),
                (0x13, &[0x09]),
                (0x18, &32u16.to_le_bytes()),
            ],
            &["American Megatrends", "F12"],
        );
        let structures = parse(&bios);
        let caps: Vec<&str> = bios_capabilities(&structures[0]).into_iter().map(|(k, _)| k).collect();
        assert_eq!(caps, ["pci", "upgrade", "cdboot", "bootselect", "acpi", "usb", "biosbootspecification", "uefi"]);
        assert_eq!(bios_rom_size(&structures[0]), Some(32 << 20));
        assert_eq!(structures[0].string(4).as_deref(), Some("American Megatrends"));

        let small = build(BIOS, 0x12, &[(0x09, &[0x0F])], &[]);
        assert_eq!(bios_rom_size(&parse(&small)[0]), Some(1 << 20));
        assert!(bios_capabilities(&parse(&build(BIOS, 0x0A, &[], &[]))[0]).is_empty());
    }

    #[test]
    fn names_ecc_types_and_reads_uuids() {
        assert_eq!(ecc_type(0x03), Some("none"));
        assert_eq!(ecc_type(0x06), Some("multi-bit ECC"));
        assert_eq!(ecc_type(0x02), None);

        let uuid = [0x33u8, 0x22, 0x11, 0x00, 0x55, 0x44, 0x77, 0x66, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff];
        let system = parse(&build(SYSTEM, 0x1B, &[(0x08, &uuid), (0x04, &[1])], &["To Be Filled By O.E.M."]));
        assert_eq!(system[0].uuid(8).as_deref(), Some("00112233-4455-6677-8899-aabbccddeeff"));
        assert_eq!(system[0].string(4), None);
        let blank = parse(&build(SYSTEM, 0x1B, &[(0x08, &[0xff; 16])], &[]));
        assert_eq!(blank[0].uuid(8), None);
        assert_eq!(blank[0].string(4), None);
    }

    #[test]
    fn decodes_extended_sizes_and_speeds() {
        let large = build(
            MEMORY_DEVICE,
            0x5C,
            &[
                (0x0C, &0x7FFFu16.to_le_bytes()),
                (0x1C, &(256u32 * 1024).to_le_bytes()),
                (0x15, &0xFFFFu16.to_le_bytes()),
                (0x54, &8800u32.to_le_bytes()),
            ],
            &[],
        );
        let module = MemoryDevice::from_structure(&parse(&large)[0]);
        assert_eq!(module.size, Some(256 << 30));
        assert_eq!(module.speed, Some(8800));

        let kib = build(MEMORY_DEVICE, 0x28, &[(0x0C, &(0x8000u16 | 512).to_le_bytes())], &[]);
        assert_eq!(MemoryDevice::from_structure(&parse(&kib)[0]).size, Some(512 << 10));
    }
}

use super::ids::ids;
use crate::model::Node;

const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];
const MONITOR_NAME: u8 = 0xFC;
const MONITOR_SERIAL: u8 = 0xFF;

#[derive(Debug, PartialEq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub refresh: f32,
}

#[derive(Debug)]
pub struct Edid {
    pub vendor_code: String,
    pub product_code: u16,
    pub serial_number: u32,
    pub name: Option<String>,
    pub serial: Option<String>,
    pub year: Option<u16>,
    pub week: Option<u8>,
    pub width_cm: u8,
    pub height_cm: u8,
    pub version: String,
    pub preferred: Option<Mode>,
}

impl Edid {
    pub fn parse(b: &[u8]) -> Option<Edid> {
        if b.len() < 128 || b[0..8] != HEADER {
            return None;
        }
        let id = u16::from_be_bytes([b[8], b[9]]);
        let letter = |shift: u16| char::from(((id >> shift) & 0x1F) as u8 + b'A' - 1);
        let vendor_code = [letter(10), letter(5), letter(0)].iter().collect();

        let mut name = None;
        let mut serial = None;
        for descriptor in b[54..126].as_chunks::<18>().0 {
            if descriptor[0] != 0 || descriptor[1] != 0 {
                continue;
            }
            let text = String::from_utf8_lossy(&descriptor[5..18]);
            let text = text.split('\n').next().unwrap_or_default().trim().to_string();
            if text.is_empty() {
                continue;
            }
            match descriptor[3] {
                MONITOR_NAME => name = Some(text),
                MONITOR_SERIAL => serial = Some(text),
                _ => {}
            }
        }

        Some(Edid {
            vendor_code,
            product_code: u16::from_le_bytes([b[10], b[11]]),
            serial_number: u32::from_le_bytes([b[12], b[13], b[14], b[15]]),
            name,
            serial,
            year: (b[17] > 0).then(|| 1990 + u16::from(b[17])),
            week: (1..=54).contains(&b[16]).then_some(b[16]),
            width_cm: b[21],
            height_cm: b[22],
            version: format!("{}.{}", b[18], b[19]),
            preferred: preferred_mode(&b[54..72]),
        })
    }

    pub fn describe(&self, node: &mut Node) {
        let code = &self.vendor_code;
        node.vendor = Some(ids().pnp_vendor(code).unwrap_or_else(|| code.clone()));
        node.product = Some(self.name.clone().unwrap_or_else(|| format!("{code}{:04X}", self.product_code)));
        node.serial = self.serial.clone().or_else(|| (self.serial_number != 0).then(|| self.serial_number.to_string()));
        if let Some(mode) = &self.preferred {
            node.set("resolution", format!("{} × {}", mode.width, mode.height));
            node.set("refresh", format!("{:.2} Hz", mode.refresh));
        }
        if let Some(diagonal) = self.diagonal_inches() {
            node.set("diagonal", format!("{diagonal:.1}\""));
            node.set("physical", format!("{} × {} cm", self.width_cm, self.height_cm));
        }
        if let Some(year) = self.year {
            node.set("year", year.to_string());
        }
        if let Some(week) = self.week {
            node.set("week", week.to_string());
        }
        node.set("edid", &self.version);
        node.set("pnpid", format!("{code}{:04X}", self.product_code));
    }

    pub fn diagonal_inches(&self) -> Option<f32> {
        (self.width_cm > 0 && self.height_cm > 0)
            .then(|| (f32::from(self.width_cm).powi(2) + f32::from(self.height_cm).powi(2)).sqrt() / 2.54)
    }
}

fn preferred_mode(d: &[u8]) -> Option<Mode> {
    let clock = u32::from(u16::from_le_bytes([d[0], d[1]])) * 10_000;
    if clock == 0 {
        return None;
    }
    let h_active = u32::from(d[2]) | (u32::from(d[4] >> 4) << 8);
    let h_blank = u32::from(d[3]) | (u32::from(d[4] & 0x0F) << 8);
    let v_active = u32::from(d[5]) | (u32::from(d[7] >> 4) << 8);
    let v_blank = u32::from(d[6]) | (u32::from(d[7] & 0x0F) << 8);
    let total = ((h_active + h_blank) * (v_active + v_blank)).max(1);
    Some(Mode { width: h_active, height: v_active, refresh: clock as f32 / total as f32 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[0..8].copy_from_slice(&HEADER);
        b[8..10].copy_from_slice(&[0x05, 0xE3]);
        b[10..12].copy_from_slice(&0xB502u16.to_le_bytes());
        b[16] = 1;
        b[17] = 35;
        b[18] = 1;
        b[19] = 3;
        b[21] = 60;
        b[22] = 34;
        let timing = [0x02, 0x3A, 0x80, 0x18, 0x71, 0x38, 0x2D, 0x40];
        b[54..62].copy_from_slice(&timing);
        b[72..77].copy_from_slice(&[0, 0, 0, MONITOR_NAME, 0]);
        b[77..90].copy_from_slice(b"27G50F\n      ");
        b
    }

    #[test]
    fn decodes_identity_and_preferred_mode() {
        let edid = Edid::parse(&sample()).expect("valid EDID");
        assert_eq!(edid.vendor_code, "AOC");
        assert_eq!(edid.product_code, 0xB502);
        assert_eq!(edid.name.as_deref(), Some("27G50F"));
        assert_eq!(edid.year, Some(2025));
        assert_eq!(edid.version, "1.3");
        let mode = edid.preferred.as_ref().expect("preferred mode");
        assert_eq!((mode.width, mode.height), (1920, 1080));
        assert!((mode.refresh - 60.0).abs() < 0.1);
        assert!(edid.diagonal_inches().is_some_and(|d| (d - 27.2).abs() < 0.1));
    }

    #[test]
    fn rejects_invalid_data() {
        assert!(Edid::parse(&[0; 64]).is_none());
        assert!(Edid::parse(&[0; 128]).is_none());
    }
}

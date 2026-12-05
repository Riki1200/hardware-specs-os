use std::collections::HashMap;
use std::sync::OnceLock;

static PCI_EMBEDDED: &[u8] = include_bytes!("../../data/pci.ids");
static USB_EMBEDDED: &[u8] = include_bytes!("../../data/usb.ids");

const PCI_PATHS: &[&str] = &["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids", "/usr/share/pci.ids"];
const USB_PATHS: &[&str] = &["/usr/share/hwdata/usb.ids", "/usr/share/misc/usb.ids", "/usr/share/usb.ids"];
const PNP_PATHS: &[&str] = &["/usr/share/hwdata/pnp.ids", "/usr/share/misc/pnp.ids"];

const FALLBACK_PNP: &[(&str, &str)] = &[
    ("ACR", "Acer"),
    ("AOC", "AOC"),
    ("APP", "Apple"),
    ("AUO", "AU Optronics"),
    ("AUS", "ASUS"),
    ("BNQ", "BenQ"),
    ("BOE", "BOE"),
    ("CMN", "Chimei Innolux"),
    ("DEL", "Dell"),
    ("ENC", "EIZO"),
    ("GBT", "Gigabyte"),
    ("GSM", "LG Electronics"),
    ("HKC", "HKC"),
    ("HPN", "HP"),
    ("HWP", "HP"),
    ("IVM", "Iiyama"),
    ("KOA", "Koorui"),
    ("LEN", "Lenovo"),
    ("LGD", "LG Display"),
    ("MEI", "Panasonic"),
    ("MSI", "MSI"),
    ("NEC", "NEC"),
    ("PHL", "Philips"),
    ("SAM", "Samsung"),
    ("SDC", "Samsung Display"),
    ("SEC", "Samsung"),
    ("SHP", "Sharp"),
    ("SNY", "Sony"),
    ("VSC", "ViewSonic"),
    ("XMI", "Xiaomi"),
];

#[derive(Default)]
struct Device {
    name: String,
    subsystems: HashMap<(u16, u16), String>,
}

#[derive(Default)]
struct Vendor {
    name: String,
    devices: HashMap<u16, Device>,
}

#[derive(Default)]
struct SubClass {
    name: String,
    interfaces: HashMap<u8, String>,
}

#[derive(Default)]
struct DeviceClass {
    name: String,
    subclasses: HashMap<u8, SubClass>,
}

#[derive(Default)]
pub struct Ids {
    pci: HashMap<u16, Vendor>,
    classes: HashMap<u8, DeviceClass>,
    usb: HashMap<u16, Vendor>,
    pnp: HashMap<String, String>,
}

pub fn ids() -> &'static Ids {
    static IDS: OnceLock<Ids> = OnceLock::new();
    IDS.get_or_init(|| {
        let mut ids = Ids::default();
        parse(&load(PCI_PATHS, PCI_EMBEDDED), &mut ids.pci, Some(&mut ids.classes));
        parse(&load(USB_PATHS, USB_EMBEDDED), &mut ids.usb, None);
        ids.pnp = load_pnp();
        ids
    })
}

fn load(paths: &[&str], embedded: &[u8]) -> String {
    let bytes = paths.iter().find_map(|p| std::fs::read(p).ok());
    String::from_utf8_lossy(bytes.as_deref().unwrap_or(embedded)).into_owned()
}

fn hex<T: TryFrom<u32>>(s: &str) -> Option<T> {
    u32::from_str_radix(s.trim(), 16).ok().and_then(|v| T::try_from(v).ok())
}

fn parse(text: &str, vendors: &mut HashMap<u16, Vendor>, mut classes: Option<&mut HashMap<u8, DeviceClass>>) {
    let mut vendor: Option<u16> = None;
    let mut device: Option<u16> = None;
    let mut class: Option<u8> = None;
    let mut subclass: Option<u8> = None;
    let mut in_classes = false;
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let depth = line.bytes().take_while(|&b| b == b'\t').count();
        let Some((id, name)) = line[depth..].split_once("  ") else {
            continue;
        };
        let name = name.trim().to_string();
        match (depth, in_classes) {
            (0, _) => {
                if let Some(code) = id.strip_prefix("C ") {
                    let Some(classes) = classes.as_deref_mut() else {
                        break;
                    };
                    in_classes = true;
                    class = hex(code);
                    if let Some(c) = class {
                        classes.entry(c).or_default().name = name;
                    }
                } else if in_classes || id.len() != 4 {
                    if !in_classes {
                        break;
                    }
                } else {
                    vendor = hex(id);
                    device = None;
                    if let Some(v) = vendor {
                        vendors.entry(v).or_default().name = name;
                    }
                }
            }
            (1, true) => {
                subclass = hex(id);
                if let (Some(c), Some(s), Some(classes)) = (class, subclass, classes.as_deref_mut()) {
                    classes.entry(c).or_default().subclasses.entry(s).or_default().name = name;
                }
            }
            (1, false) => {
                device = hex(id);
                if let (Some(v), Some(d)) = (vendor, device) {
                    vendors.entry(v).or_default().devices.entry(d).or_default().name = name;
                }
            }
            (2, true) => {
                if let (Some(c), Some(s), Some(p), Some(classes)) = (class, subclass, hex::<u8>(id), classes.as_deref_mut()) {
                    let sub = classes.entry(c).or_default().subclasses.entry(s).or_default();
                    sub.interfaces.insert(p, name);
                }
            }
            (2, false) => {
                let mut parts = id.split_whitespace();
                let sub_vendor = parts.next().and_then(hex::<u16>);
                let sub_device = parts.next().and_then(hex::<u16>);
                if let (Some(v), Some(d), Some(sv), Some(sd)) = (vendor, device, sub_vendor, sub_device) {
                    let entry = vendors.entry(v).or_default().devices.entry(d).or_default();
                    entry.subsystems.insert((sv, sd), name);
                }
            }
            _ => {}
        }
    }
}

fn load_pnp() -> HashMap<String, String> {
    let mut map: HashMap<String, String> = FALLBACK_PNP.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect();
    if let Some(text) = PNP_PATHS.iter().find_map(|p| std::fs::read_to_string(p).ok()) {
        for (code, name) in text.lines().filter_map(|l| l.split_once('\t')) {
            map.insert(code.trim().to_string(), name.trim().to_string());
        }
    }
    map
}

impl Ids {
    pub fn pci_vendor(&self, vendor: u16) -> Option<String> {
        self.pci.get(&vendor).map(|v| v.name.clone())
    }

    pub fn pci_device(&self, vendor: u16, device: u16) -> Option<String> {
        self.pci.get(&vendor)?.devices.get(&device).map(|d| d.name.clone())
    }

    pub fn pci_subsystem(&self, vendor: u16, device: u16, sub_vendor: u16, sub_device: u16) -> Option<String> {
        let device = self.pci.get(&vendor)?.devices.get(&device)?;
        device.subsystems.get(&(sub_vendor, sub_device)).cloned()
    }

    pub fn pci_class(&self, class: u8, subclass: u8, interface: u8) -> Option<(String, Option<String>)> {
        let class = self.classes.get(&class)?;
        Some(match class.subclasses.get(&subclass) {
            Some(sub) => (sub.name.clone(), sub.interfaces.get(&interface).cloned()),
            None => (class.name.clone(), None),
        })
    }

    pub fn usb_vendor(&self, vendor: u16) -> Option<String> {
        self.usb.get(&vendor).map(|v| v.name.clone())
    }

    pub fn usb_product(&self, vendor: u16, product: u16) -> Option<String> {
        self.usb.get(&vendor)?.devices.get(&product).map(|d| d.name.clone())
    }

    pub fn pnp_vendor(&self, code: &str) -> Option<String> {
        self.pnp.get(code).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "\
# comment
1002  Advanced Micro Devices, Inc. [AMD/ATI]
\t73bf  Navi 21 [Radeon RX 6800/6800 XT / 6900 XT]
\t\t148c 2407  Radeon RX 6800 XT Red Dragon
C 03  Display controller
\t00  VGA compatible controller
\t\t00  VGA controller
";

    #[test]
    fn parses_vendors_devices_subsystems_and_classes() {
        let mut ids = Ids::default();
        parse(SAMPLE, &mut ids.pci, Some(&mut ids.classes));
        assert_eq!(ids.pci_vendor(0x1002).as_deref(), Some("Advanced Micro Devices, Inc. [AMD/ATI]"));
        assert_eq!(ids.pci_device(0x1002, 0x73bf).as_deref(), Some("Navi 21 [Radeon RX 6800/6800 XT / 6900 XT]"));
        assert_eq!(ids.pci_subsystem(0x1002, 0x73bf, 0x148c, 0x2407).as_deref(), Some("Radeon RX 6800 XT Red Dragon"));
        let (name, interface) = ids.pci_class(0x03, 0x00, 0x00).unwrap_or_default();
        assert_eq!(name, "VGA compatible controller");
        assert_eq!(interface.as_deref(), Some("VGA controller"));
    }

    #[test]
    fn embedded_databases_are_complete() {
        let ids = ids();
        assert!(ids.pci_vendor(0x8086).is_some());
        assert!(ids.usb_vendor(0x046d).is_some());
    }
}

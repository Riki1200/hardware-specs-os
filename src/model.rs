use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Class {
    System,
    Bus,
    Memory,
    Processor,
    Bridge,
    Display,
    Monitor,
    Multimedia,
    Storage,
    Disk,
    Volume,
    Network,
    Input,
    Power,
    Communication,
    Printer,
    #[default]
    Generic,
}

impl Class {
    pub const fn as_str(self) -> &'static str {
        match self {
            Class::System => "system",
            Class::Bus => "bus",
            Class::Memory => "memory",
            Class::Processor => "processor",
            Class::Bridge => "bridge",
            Class::Display => "display",
            Class::Monitor => "monitor",
            Class::Multimedia => "multimedia",
            Class::Storage => "storage",
            Class::Disk => "disk",
            Class::Volume => "volume",
            Class::Network => "network",
            Class::Input => "input",
            Class::Power => "power",
            Class::Communication => "communication",
            Class::Printer => "printer",
            Class::Generic => "generic",
        }
    }

    pub const ALL: [Class; 17] = [
        Class::System,
        Class::Bus,
        Class::Memory,
        Class::Processor,
        Class::Bridge,
        Class::Display,
        Class::Monitor,
        Class::Multimedia,
        Class::Storage,
        Class::Disk,
        Class::Volume,
        Class::Network,
        Class::Input,
        Class::Power,
        Class::Communication,
        Class::Printer,
        Class::Generic,
    ];

    pub fn parse(value: &str) -> Class {
        Class::ALL.into_iter().find(|c| c.as_str() == value).unwrap_or(Class::Generic)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Units {
    #[default]
    None,
    Bytes,
    Hertz,
    BitsPerSecond,
    MilliwattHours,
    MilliampHours,
}

impl Units {
    pub const fn as_str(self) -> Option<&'static str> {
        match self {
            Units::None => None,
            Units::Bytes => Some("bytes"),
            Units::Hertz => Some("Hz"),
            Units::BitsPerSecond => Some("bit/s"),
            Units::MilliwattHours => Some("mWh"),
            Units::MilliampHours => Some("mAh"),
        }
    }

    fn parse(value: &str) -> Units {
        [Units::Bytes, Units::Hertz, Units::BitsPerSecond, Units::MilliwattHours, Units::MilliampHours]
            .into_iter()
            .find(|u| u.as_str() == Some(value))
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, Default)]
pub struct Node {
    pub idx: usize,
    pub id: String,
    pub class: Class,
    pub description: Option<String>,
    pub product: Option<String>,
    pub vendor: Option<String>,
    pub version: Option<String>,
    pub serial: Option<String>,
    pub businfo: Option<String>,
    pub logicalname: Vec<String>,
    pub size: Option<f64>,
    pub capacity: Option<f64>,
    pub units: Units,
    pub width: Option<u64>,
    pub clock: Option<f64>,
    pub config: Vec<(String, String)>,
    pub caps: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(class: Class, id: impl Into<String>) -> Node {
        Node { class, id: id.into(), ..Node::default() }
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.config.iter_mut().find(|(k, _)| k == key) {
            Some(entry) => entry.1 = value,
            None => self.config.push((key.to_string(), value)),
        }
    }

    pub fn cap(&mut self, key: &str, description: &str) {
        if !self.caps.iter().any(|(k, _)| k == key) {
            self.caps.push((key.to_string(), description.to_string()));
        }
    }

    pub fn config(&self, key: &str) -> Option<&str> {
        self.config.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn title(&self) -> &str {
        self.product.as_deref().or(self.description.as_deref()).unwrap_or(&self.id)
    }

    pub fn display_name(&self) -> String {
        friendly_name(self.title())
    }

    pub fn is_usb(&self) -> bool {
        self.businfo.as_deref().is_some_and(|b| b.starts_with("usb@"))
    }

    pub fn is_cache(&self) -> bool {
        self.class == Class::Memory && self.id.starts_with("cache")
    }

    pub fn is_bank(&self) -> bool {
        self.class == Class::Memory && self.id.starts_with("bank")
    }

    pub fn is_firmware(&self) -> bool {
        self.id == "firmware"
    }

    pub fn is_evdev(&self) -> bool {
        self.class == Class::Input && self.id == "input"
    }

    pub fn is_audio_jack(&self) -> bool {
        self.is_evdev() && self.description.as_deref() == Some(AUDIO_JACK)
    }

    pub fn number(&mut self, start: usize) -> usize {
        self.idx = start;
        let mut next = start + 1;
        for child in &mut self.children {
            next = child.number(next);
        }
        next
    }

    pub fn walk<'a>(&'a self, out: &mut Vec<&'a Node>) {
        out.push(self);
        for child in &self.children {
            child.walk(out);
        }
    }

    pub fn flatten(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        self.walk(&mut out);
        out
    }

    pub fn find(&self, idx: usize) -> Option<&Node> {
        if self.idx == idx {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(idx))
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.to_lowercase();
        [
            Some(self.id.as_str()),
            Some(self.class.as_str()),
            self.product.as_deref(),
            self.vendor.as_deref(),
            self.description.as_deref(),
            self.businfo.as_deref(),
        ]
        .into_iter()
        .flatten()
        .chain(self.logicalname.iter().map(String::as_str))
        .any(|s| s.to_lowercase().contains(&query))
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        o.insert("id".into(), json!(self.id));
        o.insert("class".into(), json!(self.class.as_str()));
        let fields = [
            ("description", &self.description),
            ("product", &self.product),
            ("vendor", &self.vendor),
            ("version", &self.version),
            ("serial", &self.serial),
            ("businfo", &self.businfo),
        ];
        for (key, value) in fields {
            if let Some(value) = value {
                o.insert(key.into(), json!(value));
            }
        }
        match self.logicalname.as_slice() {
            [] => {}
            [one] => {
                o.insert("logicalname".into(), json!(one));
            }
            many => {
                o.insert("logicalname".into(), json!(many));
            }
        }
        if let Some(units) = self.units.as_str() {
            o.insert("units".into(), json!(units));
        }
        for (key, value) in [("size", self.size), ("capacity", self.capacity), ("clock", self.clock)] {
            if let Some(v) = value {
                o.insert(key.into(), if v.fract() == 0.0 { json!(v as u64) } else { json!(v) });
            }
        }
        if let Some(width) = self.width {
            o.insert("width".into(), json!(width));
        }
        if !self.config.is_empty() {
            let config = self.config.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            o.insert("configuration".into(), Value::Object(config));
        }
        if !self.caps.is_empty() {
            let caps = self.caps.iter().map(|(k, v)| (k.clone(), if v.is_empty() { json!(true) } else { json!(v) })).collect();
            o.insert("capabilities".into(), Value::Object(caps));
        }
        if !self.children.is_empty() {
            o.insert("children".into(), Value::Array(self.children.iter().map(Node::to_json).collect()));
        }
        Value::Object(o)
    }

    pub fn from_json(value: &Value) -> Option<Node> {
        let o = value.as_object()?;
        let text = |key: &str| match o.get(key)? {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        };
        let number = |key: &str| o.get(key)?.as_f64();
        let pairs = |key: &str| -> Vec<(String, String)> {
            o.get(key).and_then(Value::as_object).map_or_else(Vec::new, |m| {
                m.iter()
                    .map(|(k, v)| {
                        let v = match v {
                            Value::String(s) => s.clone(),
                            Value::Bool(_) => String::new(),
                            other => other.to_string(),
                        };
                        (k.clone(), v)
                    })
                    .collect()
            })
        };
        let mut node = Node::new(Class::parse(&text("class").unwrap_or_default()), text("id").unwrap_or_default());
        node.description = text("description");
        node.product = text("product");
        node.vendor = text("vendor");
        node.version = text("version");
        node.serial = text("serial");
        node.businfo = text("businfo");
        node.logicalname = match o.get("logicalname") {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            _ => Vec::new(),
        };
        node.units = text("units").map(|u| Units::parse(&u)).unwrap_or_default();
        node.size = number("size");
        node.capacity = number("capacity");
        node.clock = number("clock");
        node.width = o.get("width").and_then(Value::as_u64);
        node.config = pairs("configuration");
        node.caps = pairs("capabilities");
        node.children =
            o.get("children").and_then(Value::as_array).map_or_else(Vec::new, |c| c.iter().filter_map(Node::from_json).collect());
        Some(node)
    }

    pub fn parse_export(text: &str) -> Option<Node> {
        let value: Value = serde_json::from_str(text).ok()?;
        let mut root = match &value {
            Value::Array(items) if items.len() == 1 => Node::from_json(&items[0])?,
            Value::Array(items) => {
                let mut root = Node::new(Class::System, "computer");
                root.children = items.iter().filter_map(Node::from_json).collect();
                root
            }
            other => Node::from_json(other)?,
        };
        root.number(0);
        Some(root)
    }
}

pub const AUDIO_JACK: &str = "Audio jack";

const BRANDS: &[&str] = &["Radeon", "GeForce", "Quadro", "Graphics", "Arc ", "Iris", "RTX", "GTX", "FirePro", "Tesla"];

pub fn friendly_name(name: &str) -> String {
    let mut text = name.trim().to_string();
    if let (Some(open), Some(close)) = (text.find('['), text.rfind(']'))
        && open < close
    {
        let prefix = text[..open].trim();
        let inner = text[open + 1..close].trim();
        let marketing = prefix.split_whitespace().count() <= 2 || BRANDS.iter().any(|b| inner.contains(b));
        let has_letters = inner.chars().any(char::is_alphabetic);
        text = if marketing && has_letters { inner.to_string() } else { format!("{prefix} {}", text[close + 1..].trim()) };
    }
    let mut text = text.replace("PCI Express ", "").replace(" PCI Express", "");
    for noise in ["(R)", "(r)", "(TM)", "(tm)"] {
        text = text.replace(noise, "");
    }
    for cut in [" CPU @ ", " @ ", " with Radeon"] {
        if let Some(at) = text.find(cut) {
            text.truncate(at);
        }
    }
    let mut words: Vec<&str> = text.split_whitespace().collect();
    while words.len() > 2 && words.last().is_some_and(|w| ["Processor", "CPU"].contains(w) || w.ends_with("-Core")) {
        words.pop();
    }
    let text = words.join(" ");
    let mut spaced = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        if c == '(' && i > 0 && !text[..i].ends_with(' ') {
            spaced.push(' ');
        }
        spaced.push(c);
    }
    spaced.split_whitespace().map(collapse_variants).collect::<Vec<_>>().join(" ")
}

fn collapse_variants(token: &str) -> &str {
    let Some((first, _)) = token.split_once('/') else {
        return token;
    };
    let chip = first.starts_with(|c: char| c.is_ascii_alphabetic()) && first.chars().any(|c| c.is_ascii_digit());
    let simple = token.split('/').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '*'));
    if chip && simple { first.trim_end_matches('*') } else { token }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Node {
        let mut root = Node::new(Class::System, "host");
        let mut core = Node::new(Class::Bus, "core");
        core.children.push(Node::new(Class::Processor, "cpu"));
        root.children.push(core);
        root.children.push(Node::new(Class::Input, "input"));
        root
    }

    #[test]
    fn shortens_product_names() {
        let cases = [
            ("RTL8111/8168/8211/8411 PCI Express Gigabit Ethernet Controller", "RTL8111 Gigabit Ethernet Controller"),
            ("Wi-Fi 6E(802.11ax) AX210/AX1675* 2x2 [Typhoon Peak]", "Wi-Fi 6E (802.11ax) AX210 2x2"),
            ("Navi 21 [Radeon RX 6800/6800 XT / 6900 XT]", "Radeon RX 6800/6800 XT / 6900 XT"),
            ("Granite Ridge [Radeon 610M]", "Radeon 610M"),
            ("Alder Lake-S GT1 [UHD Graphics 730]", "UHD Graphics 730"),
            ("Raphael [Radeon Graphics]", "Radeon Graphics"),
            ("600 Series Chipset SATA Controller", "600 Series Chipset SATA Controller"),
            ("AMD Ryzen 5 9600X 6-Core Processor", "AMD Ryzen 5 9600X"),
            ("Intel(R) Core(TM) i7-8700 CPU @ 3.20GHz", "Intel Core i7-8700"),
            ("AMD Ryzen 7 5800H with Radeon Graphics", "AMD Ryzen 7 5800H"),
            ("Intel(R) Celeron(R) CPU N3050 @ 1.60GHz", "Intel Celeron CPU N3050"),
            ("I/O Hub [0000]", "I/O Hub"),
        ];
        for (name, expected) in cases {
            assert_eq!(friendly_name(name), expected, "{name}");
        }
    }

    #[test]
    fn numbers_in_preorder() {
        let mut root = tree();
        assert_eq!(root.number(0), 4);
        let ids: Vec<_> = root.flatten().iter().map(|n| (n.idx, n.id.clone())).collect();
        assert_eq!(ids, [(0, "host".into()), (1, "core".into()), (2, "cpu".into()), (3, "input".into())]);
        assert_eq!(root.find(2).map(|n| n.class), Some(Class::Processor));
    }

    #[test]
    fn set_replaces_existing_values() {
        let mut node = Node::new(Class::Generic, "x");
        node.set("driver", "a");
        node.set("driver", "b");
        assert_eq!(node.config("driver"), Some("b"));
        assert_eq!(node.config.len(), 1);
    }

    #[test]
    fn json_follows_lshw_schema() {
        let mut node = Node::new(Class::Disk, "disk");
        node.size = Some(512.0);
        node.units = Units::Bytes;
        node.logicalname = vec!["/dev/sda".into()];
        node.cap("removable", "");
        let json = node.to_json();
        assert_eq!(json["class"], "disk");
        assert_eq!(json["size"], 512);
        assert_eq!(json["units"], "bytes");
        assert_eq!(json["logicalname"], "/dev/sda");
        assert_eq!(json["capabilities"]["removable"], true);
    }

    #[test]
    fn reads_its_own_export_back() {
        let mut root = tree();
        let mut disk = Node::new(Class::Disk, "disk");
        disk.size = Some(512e9);
        disk.units = Units::Bytes;
        disk.product = Some("Samsung SSD".into());
        disk.logicalname = vec!["/dev/sda".into(), "/dev/sda1".into()];
        disk.set("driver", "nvme");
        disk.cap("removable", "");
        root.children.push(disk);
        root.number(0);
        let text = serde_json::to_string(&root.to_json()).expect("json");
        let back = Node::parse_export(&text).expect("parsed");
        assert_eq!(back.to_json(), root.to_json());
        let wrapped = format!("[{text}]");
        assert_eq!(Node::parse_export(&wrapped).map(|n| n.flatten().len()), Some(5));
        assert!(Node::parse_export("not json").is_none());
        assert_eq!(Class::parse("nonsense"), Class::Generic);
    }
}

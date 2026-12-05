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
}

pub const AUDIO_JACK: &str = "Audio jack";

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
}

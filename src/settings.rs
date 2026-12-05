use std::fs;
use std::io;
use std::path::PathBuf;

use cpui::Appearance;

use crate::i18n::{DEFAULT_LANGUAGE, LANGUAGES};

const FILE_NAME: &str = "settings.conf";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceView {
    #[default]
    Tree,
    Graph,
    Categories,
}

impl DeviceView {
    const fn name(self) -> &'static str {
        match self {
            DeviceView::Tree => "tree",
            DeviceView::Graph => "graph",
            DeviceView::Categories => "categories",
        }
    }

    fn parse(value: &str) -> Option<DeviceView> {
        [DeviceView::Tree, DeviceView::Graph, DeviceView::Categories].into_iter().find(|v| v.name() == value)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub language: String,
    pub appearance: Appearance,
    pub device_view: DeviceView,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { language: DEFAULT_LANGUAGE.to_string(), appearance: Appearance::Dark, device_view: DeviceView::Tree }
    }
}

impl Settings {
    pub fn load() -> Settings {
        path().and_then(|p| fs::read_to_string(p).ok()).map(|text| Settings::parse(&text)).unwrap_or_default()
    }

    pub fn save(&self) -> io::Result<()> {
        let path = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration directory"))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(path, self.serialize())
    }

    fn parse(text: &str) -> Settings {
        let mut settings = Settings::default();
        for (key, value) in text.lines().filter_map(|l| l.split_once('=')) {
            let value = value.trim();
            match key.trim() {
                "language" if LANGUAGES.iter().any(|(tag, _)| *tag == value) => settings.language = value.to_string(),
                "appearance" => settings.appearance = parse_appearance(value).unwrap_or(settings.appearance),
                "device_view" => settings.device_view = DeviceView::parse(value).unwrap_or(settings.device_view),
                _ => {}
            }
        }
        settings
    }

    fn serialize(&self) -> String {
        format!(
            "language = {}\nappearance = {}\ndevice_view = {}\n",
            self.language,
            appearance_name(self.appearance),
            self.device_view.name()
        )
    }
}

pub fn config_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(base.join(env!("CARGO_PKG_NAME")))
}

fn path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(FILE_NAME))
}

fn parse_appearance(value: &str) -> Option<Appearance> {
    match value {
        "system" => Some(Appearance::System),
        "light" => Some(Appearance::Light),
        "dark" => Some(Appearance::Dark),
        _ => None,
    }
}

fn appearance_name(appearance: Appearance) -> &'static str {
    match appearance {
        Appearance::System => "system",
        Appearance::Light => "light",
        Appearance::Dark => "dark",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for device_view in [DeviceView::Tree, DeviceView::Graph, DeviceView::Categories] {
            let settings = Settings { language: "es-ES".into(), appearance: Appearance::Light, device_view };
            assert_eq!(Settings::parse(&settings.serialize()), settings);
        }
    }

    #[test]
    fn ignores_unknown_values() {
        let settings = Settings::parse("language = xx-XX\nappearance = neon\ndevice_view = map\nother = 1\n");
        assert_eq!(settings, Settings::default());
    }
}

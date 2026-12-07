use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use cpui::Appearance;

use crate::i18n::{DEFAULT_LANGUAGE, LANGUAGES};

const FILE_NAME: &str = "settings.conf";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DeviceView {
    #[default]
    Tree,
    Map,
    Categories,
}

impl DeviceView {
    const fn name(self) -> &'static str {
        match self {
            DeviceView::Tree => "tree",
            DeviceView::Map => "map",
            DeviceView::Categories => "categories",
        }
    }

    fn parse(value: &str) -> Option<DeviceView> {
        match value {
            "graph" => Some(DeviceView::Map),
            _ => [DeviceView::Tree, DeviceView::Map, DeviceView::Categories].into_iter().find(|v| v.name() == value),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Refresh {
    #[default]
    Realtime,
    Balanced,
    Saver,
}

impl Refresh {
    pub const ALL: [Refresh; 3] = [Refresh::Realtime, Refresh::Balanced, Refresh::Saver];

    pub const fn name(self) -> &'static str {
        match self {
            Refresh::Realtime => "realtime",
            Refresh::Balanced => "balanced",
            Refresh::Saver => "saver",
        }
    }

    pub const fn interval(self) -> Duration {
        match self {
            Refresh::Realtime => Duration::from_secs(1),
            Refresh::Balanced => Duration::from_secs(2),
            Refresh::Saver => Duration::from_secs(5),
        }
    }

    fn parse(value: &str) -> Option<Refresh> {
        Refresh::ALL.into_iter().find(|r| r.name() == value)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub language: String,
    pub appearance: Appearance,
    pub device_view: DeviceView,
    pub refresh: Refresh,
    pub alerts: bool,
    pub compact_sidebar: bool,
    pub expert: bool,
    pub pinned: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            language: DEFAULT_LANGUAGE.to_string(),
            appearance: Appearance::Dark,
            device_view: DeviceView::Tree,
            refresh: Refresh::Realtime,
            alerts: true,
            compact_sidebar: false,
            expert: false,
            pinned: Vec::new(),
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        path().and_then(|p| fs::read_to_string(p).ok()).map(|text| Settings::parse(&text)).unwrap_or_default()
    }

    pub fn toggle_pin(&mut self, key: &str) {
        match self.pinned.iter().position(|p| p == key) {
            Some(i) => drop(self.pinned.remove(i)),
            None => self.pinned.push(key.to_string()),
        }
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
                "refresh" => settings.refresh = Refresh::parse(value).unwrap_or(settings.refresh),
                "alerts" => settings.alerts = value != "off",
                "compact_sidebar" => settings.compact_sidebar = value == "on",
                "expert" => settings.expert = value == "on",
                "pinned" => settings.pinned = value.split(',').map(str::trim).filter(|v| !v.is_empty()).map(String::from).collect(),
                _ => {}
            }
        }
        settings
    }

    fn serialize(&self) -> String {
        let switch = |on: bool| if on { "on" } else { "off" };
        format!(
            "language = {}\nappearance = {}\ndevice_view = {}\nrefresh = {}\nalerts = {}\ncompact_sidebar = {}\nexpert = {}\npinned = {}\n",
            self.language,
            appearance_name(self.appearance),
            self.device_view.name(),
            self.refresh.name(),
            switch(self.alerts),
            switch(self.compact_sidebar),
            switch(self.expert),
            self.pinned.join(",")
        )
    }
}

pub fn config_dir() -> Option<PathBuf> {
    crate::platform::config_base().map(|base| base.join(env!("CARGO_PKG_NAME")))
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
        for device_view in [DeviceView::Tree, DeviceView::Map, DeviceView::Categories] {
            for refresh in Refresh::ALL {
                let settings = Settings {
                    language: "es-ES".into(),
                    appearance: Appearance::Light,
                    device_view,
                    refresh,
                    alerts: false,
                    compact_sidebar: true,
                    expert: true,
                    pinned: vec!["hwmon4/temp1".into(), "hwmon2/fan1".into()],
                };
                assert_eq!(Settings::parse(&settings.serialize()), settings);
            }
        }
        assert_eq!(Settings::parse(&Settings::default().serialize()), Settings::default());
    }

    #[test]
    fn ignores_unknown_values() {
        let settings = Settings::parse("language = xx-XX\nappearance = neon\ndevice_view = radar\nrefresh = warp\nother = 1\n");
        assert_eq!(settings, Settings::default());
        assert_eq!(Settings::parse("device_view = graph\n").device_view, DeviceView::Map);
    }

    #[test]
    fn toggles_pins_and_orders_refresh_rates() {
        let mut settings = Settings::default();
        settings.toggle_pin("a");
        settings.toggle_pin("b");
        settings.toggle_pin("a");
        assert_eq!(settings.pinned, vec!["b".to_string()]);
        assert!(Refresh::ALL.windows(2).all(|w| w[0].interval() < w[1].interval()));
    }
}

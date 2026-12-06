use cpui::i18n::Translations;
use cpui::t;

pub const DEFAULT_LANGUAGE: &str = "en-US";

pub const LANGUAGES: [(&str, &str); 6] = [
    ("en-US", "English"),
    ("es-ES", "Español"),
    ("pt-BR", "Português"),
    ("fr-FR", "Français"),
    ("de-DE", "Deutsch"),
    ("zh-CN", "简体中文"),
];

pub fn translations() -> Translations {
    Translations::new()
        .add("en-US", include_str!("../locales/en-US.ftl"))
        .add("es-ES", include_str!("../locales/es-ES.ftl"))
        .add("pt-BR", include_str!("../locales/pt-BR.ftl"))
        .add("fr-FR", include_str!("../locales/fr-FR.ftl"))
        .add("de-DE", include_str!("../locales/de-DE.ftl"))
        .add("zh-CN", include_str!("../locales/zh-CN.ftl"))
}

pub fn install(language: &str) {
    translations().install();
    if !cpui::i18n::set_language(language) {
        cpui::i18n::set_language(DEFAULT_LANGUAGE);
    }
}

pub fn current_language() -> String {
    cpui::i18n::language().unwrap_or_else(|| DEFAULT_LANGUAGE.to_string())
}

pub fn text(id: &str) -> String {
    t!(id).to_string()
}

fn lookup(id: &str) -> Option<String> {
    let text = t!(id).to_string();
    (text != id).then_some(text)
}

fn slug(text: &str) -> String {
    let mut slug = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_string()
}

fn translated(prefix: &str, text: &str) -> String {
    lookup(&format!("{prefix}-{}", slug(text))).unwrap_or_else(|| text.to_string())
}

pub fn description(text: &str) -> String {
    translated("d", text)
}

pub fn help(id: &str) -> Option<String> {
    lookup(&format!("{id}.help"))
}

pub fn config_help(key: &str) -> Option<String> {
    lookup(&format!("cfg-{}.help", slug(key)))
}

pub fn chip_name(name: &str) -> String {
    translated("chip", name)
}

pub fn config_label(key: &str) -> String {
    translated("cfg", key)
}

pub fn value(text: &str) -> String {
    translated("v", text)
}

pub fn sensor_label(label: &str) -> String {
    let lower = label.trim().to_ascii_lowercase();
    let numbered = |prefix: &str| lower.strip_prefix(prefix).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if let Some(n) = numbered("tccd") {
        return t!("sensor-ccd", n = n).to_string();
    }
    if let Some(n) = numbered("fan") {
        return t!("sensor-fan", n = n).to_string();
    }
    lookup(&format!("sensor-{}", slug(label))).unwrap_or_else(|| label.to_string())
}

pub fn known_value(text: &str) -> Option<String> {
    lookup(&format!("v-{}", slug(text)))
}

pub fn class_name(class: crate::model::Class) -> String {
    translated("class", class.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_are_complete_and_valid() {
        assert_eq!(translations().check(), Vec::<String>::new());
    }

    #[test]
    fn names_common_sensors() {
        let _guard = crate::testing::language_lock();
        install(DEFAULT_LANGUAGE);
        assert_eq!(sensor_label("Tctl"), "Processor");
        assert_eq!(sensor_label("Tccd1"), "Core chiplet 1");
        assert_eq!(sensor_label("fan2"), "Fan 2");
        assert_eq!(sensor_label("junction"), "Hotspot");
        assert_eq!(sensor_label("Package id 0"), "Processor package");
        assert_eq!(sensor_label("Core 3"), "Core 3");
        assert_eq!(sensor_label("fanX"), "fanX");
    }

    #[test]
    fn slugs_are_valid_message_ids() {
        assert_eq!(slug("L1 data cache"), "l1-data-cache");
        assert_eq!(slug("mount.fstype"), "mount-fstype");
        assert_eq!(slug("USB audio/video device"), "usb-audio-video-device");
        assert_eq!(slug("  Swap space "), "swap-space");
    }
}

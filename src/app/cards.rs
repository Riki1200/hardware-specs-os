use std::cell::Cell;

use cpui::{Color, Element, IconName, Sizing, Style, Ui, t};

use super::categories::Peripheral;
use super::layout::Responsive;
use super::security::{self, Status};
use super::theme::{self, class_color, class_icon};
use super::widgets::icon_chip;
use crate::format;
use crate::i18n;
use crate::model::{Class, Node, Units};

const CARD_MIN_WIDTH: f32 = 440.0;
const LABEL_WIDTH: f32 = 170.0;
const STACK_BELOW: f32 = 380.0;

thread_local! {
    static EXPERT: Cell<bool> = const { Cell::new(false) };
}

pub fn set_expert(expert: bool) {
    EXPERT.with(|e| e.set(expert));
}

pub fn expert() -> bool {
    EXPERT.with(Cell::get)
}

struct Row {
    label: String,
    value: String,
    help: Option<String>,
}

impl Row {
    fn field(id: &str, value: String) -> Row {
        Row { label: i18n::text(id), value, help: i18n::help(id) }
    }

    fn config(key: &str, value: &str) -> Row {
        let value = match key {
            "pcie" | "pcie_max" => format::pcie_link(value),
            "date" => format::iso_date(value),
            "link" => Some(i18n::text(if value == "yes" { "link-up" } else { "link-down" })),
            _ => None,
        }
        .or_else(|| i18n::known_value(value).map(sentence_case))
        .unwrap_or_else(|| value.to_string());
        Row { label: i18n::config_label(key), value, help: i18n::config_help(key) }
    }
}

pub fn sentence_case(text: String) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) if first.is_lowercase() => first.to_uppercase().chain(chars).collect(),
        _ => text,
    }
}

pub fn node_icon(node: &Node) -> IconName {
    if node.class == Class::Power && node.product.as_deref().is_some_and(|p| p.to_lowercase().contains("mouse")) {
        return Peripheral::Pointing.icon();
    }
    if matches!(node.class, Class::Input | Class::Generic) {
        let kind = Peripheral::of(node);
        if matches!(kind, Peripheral::Keyboards | Peripheral::Pointing | Peripheral::GameControllers) {
            return kind.icon();
        }
    }
    class_icon(node.class)
}

pub fn node_name(node: &Node) -> String {
    match node.product {
        Some(_) => node.display_name(),
        None => node.description.as_deref().map(i18n::description).unwrap_or_else(|| node.id.clone()),
    }
}

pub fn node_text(node: &Node) -> String {
    let mut lines = vec![node_name(node)];
    let mut kind = vec![i18n::class_name(node.class)];
    kind.extend(node.vendor.clone());
    lines.push(kind.join(" · "));
    let Rows { main, technical, tagged } = rows(node, true);
    let pairs = highlight_items(node).into_iter().chain(main.into_iter().chain(technical).map(|r| (r.label, r.value)));
    lines.extend(pairs.map(|(label, value)| format!("{label}: {value}")));
    lines.extend(tagged.into_iter().map(|(label, tags)| format!("{label}: {}", tags.join(" "))));
    if !node.caps.is_empty() {
        let caps: Vec<&str> = node.caps.iter().map(|(key, _)| key.as_str()).collect();
        lines.push(format!("{}: {}", t!("card-capabilities", count = caps.len()), caps.join(" ")));
    }
    lines.join("\n")
}

pub fn copy_device(ui: &mut Ui<'_>, node: &Node) {
    ui.copy_text(node_text(node));
    ui.toast(t!("toast-copied-device", name = node_name(node)));
}

pub fn copy_menu(ui: &mut Ui<'_>, target: &cpui::Response, node: &Node) {
    ui.context_menu(target).children(|ui| {
        if ui.menu_item(t!("action-copy-name")).icon(IconName::Copy).clicked() {
            ui.copy_text(node_name(node));
            ui.toast(t!("toast-copied-device", name = node_name(node)));
        }
        if ui.menu_item(t!("action-copy-device")).icon(IconName::Clipboard).clicked() {
            copy_device(ui, node);
        }
    });
}

pub fn jack_label(name: &str) -> String {
    let name = name.trim();
    let short = match name.find("HDMI/DP") {
        Some(at) => &name[at..],
        None => ["HD-Audio Generic ", "HDA Intel PCH ", "HDA Intel ", "HDA NVidia ", "HDA ATI HDMI ", "HDA ATI "]
            .iter()
            .find_map(|prefix| name.strip_prefix(prefix))
            .unwrap_or(name),
    };
    match short.split_once(",pcm=") {
        Some((kind, number)) => format!("{kind} {number}"),
        None => short.to_string(),
    }
}

pub fn empty_state(ui: &mut Ui<'_>, icon: IconName) {
    ui.empty(t!("empty-title")).icon(icon).description(t!("empty-description"));
}

pub fn device_grid(ui: &mut Ui<'_>, nodes: &[&Node], icon: IconName) {
    if nodes.is_empty() {
        empty_state(ui, icon);
        return;
    }
    ui.fit_grid(CARD_MIN_WIDTH).w_fill().gap(16).children(|ui| {
        for node in nodes {
            ui.key(node.idx, |ui| device_card(ui, node, false, |_| {}));
        }
    });
}

pub fn device_card(ui: &mut Ui<'_>, node: &Node, detailed: bool, extra: impl FnOnce(&mut Ui<'_>)) {
    let color = class_color(node.class);
    ui.card().hover(|s| s.border(1, color.alpha(0.45))).children(|ui| {
        header(ui, node, color);
        highlights(ui, node, color);
        extra(ui);
        properties(ui, node, detailed);
        vulnerabilities(ui, node);
        attached_inputs(ui, node);
        capabilities(ui, node, detailed);
    });
}

fn header(ui: &mut Ui<'_>, node: &Node, color: Color) {
    ui.row().w_fill().gap(14).items_center().children(|ui| {
        icon_chip(ui, node_icon(node), color, 20.0);
        ui.column().w_fill().gap(2).children(|ui| {
            ui.text(node_name(node)).font_semibold().line_clamp(2).selectable().w_fill();
            if let Some(vendor) = &node.vendor {
                ui.text(vendor).text_sm().muted().truncate().selectable().w_fill();
            }
        });
        let badge = if node.is_firmware() { i18n::config_label("firmware") } else { i18n::class_name(node.class) };
        tone(ui.badge(badge), node.class);
        let label = i18n::text("action-copy-device");
        if ui.button(&label).icon(IconName::Copy).ghost().small().icon_only().tooltip(&label).clicked() {
            copy_device(ui, node);
        }
    });
}

fn tone(badge: Element<'_, '_, cpui::Badge>, class: Class) {
    match class {
        Class::Display | Class::Monitor => drop(badge.danger()),
        Class::Storage | Class::Disk | Class::Volume => drop(badge.success()),
        Class::Multimedia | Class::Power => drop(badge.warning()),
        _ => drop(badge.primary()),
    }
}

fn highlight_items(node: &Node) -> Vec<(String, String)> {
    let mut items: Vec<(String, String)> = Vec::new();
    if node.class == Class::System {
        return items;
    }
    let frequency = node.units == Units::Hertz;
    if let Some(size) = node.size {
        let label = match (node.units, node.class) {
            (Units::Hertz, _) => "stat-frequency",
            (Units::BitsPerSecond, _) => "stat-speed",
            (Units::Bytes, Class::Display) => "stat-video-memory",
            _ => "stat-size",
        };
        items.push((i18n::text(label), format::with_units(size, node.units)));
    }
    if let Some(capacity) = node.capacity {
        let label = if frequency { "stat-max-frequency" } else { "stat-capacity" };
        items.push((i18n::text(label), format::with_units(capacity, node.units)));
    }
    if let Some(clock) = node.clock {
        items.push((i18n::text("stat-clock"), format::hertz(clock)));
    }
    if let Some(width) = node.width {
        items.push((i18n::text("stat-width"), t!("bits", count = width).to_string()));
    }
    items
}

fn highlights(ui: &mut Ui<'_>, node: &Node, color: Color) {
    let items = highlight_items(node);
    if items.is_empty() {
        return;
    }
    ui.fit_grid(110.0).w_fill().gap(10).children(|ui| {
        for (label, value) in items {
            ui.column().w_fill().p(10).gap(2).rounded(8).bg(color.alpha(0.08)).children(|ui| {
                ui.text(label).text_sm().muted().selectable();
                ui.text(value).font_bold().text_color(color).selectable();
            });
        }
    });
}

const TECHNICAL: &[&str] = &[
    "irq",
    "pciid",
    "pci_id",
    "usbid",
    "product_id",
    "subsystem",
    "driverversion",
    "pnpid",
    "guid",
    "wwid",
    "uuid",
    "modes",
    "max_mode",
    "edid",
    "compatible",
    "logicalsectorsize",
    "efi_bits",
    "microcode",
    "family",
    "model",
    "stepping",
    "cpufreq",
    "governor",
    "minfreq",
    "instance",
    "protocol",
    "gtt",
    "mtu",
    "soundcard",
];
const TAGGED: &[&str] = &["bugs"];

struct Rows {
    main: Vec<Row>,
    technical: Vec<Row>,
    tagged: Vec<(String, Vec<String>)>,
}

fn rows(node: &Node, detailed: bool) -> Rows {
    let mut main: Vec<Row> = Vec::new();
    let mut technical: Vec<Row> = Vec::new();
    let mut tagged: Vec<(String, Vec<String>)> = Vec::new();
    if let Some(full) = node.product.as_deref().filter(|p| *p != node.display_name()) {
        main.push(Row::field("field-full-name", full.to_string()));
    }
    if node.product.is_some()
        && let Some(description) = &node.description
    {
        main.push(Row::field("field-description", i18n::description(description)));
    }
    let hardware_bus =
        node.businfo.as_deref().is_some_and(|b| b.starts_with("pci@") || b.starts_with("usb@")) || node.class == Class::Processor;
    if let Some(version) = &node.version {
        let row = Row::field("field-version", version.clone());
        if hardware_bus { technical.push(row) } else { main.push(row) }
    }
    if let Some(serial) = &node.serial {
        let id = if node.class == Class::Network { "field-mac" } else { "field-serial" };
        main.push(Row::field(id, serial.clone()));
    }
    if let Some(bus) = &node.businfo {
        technical.push(Row::field("field-bus", bus.clone()));
    }
    if !node.logicalname.is_empty() {
        let row = Row::field("field-logical-name", node.logicalname.join(", "));
        if node.class == Class::Network { main.push(row) } else { technical.push(row) }
    }
    if detailed {
        technical.push(Row::field("field-id", node.id.clone()));
    }
    let has_vulnerabilities = node.config.iter().any(|(k, _)| k.starts_with(security::PREFIX));
    for (key, value) in &node.config {
        if key.starts_with(security::PREFIX) || (key == "bugs" && has_vulnerabilities) {
            continue;
        }
        if key == "week" && node.config("year").is_some() {
            continue;
        }
        if key == "year"
            && let Some(week) = node.config("week")
        {
            let value = t!("manufactured-week", week = week, year = value.as_str()).to_string();
            main.push(Row { label: i18n::text("field-manufactured"), value, help: None });
            continue;
        }
        if TAGGED.contains(&key.as_str()) {
            tagged.push((i18n::config_label(key), value.split_whitespace().map(str::to_string).collect()));
        } else if TECHNICAL.contains(&key.as_str()) {
            technical.push(Row::config(key, value));
        } else {
            main.push(Row::config(key, value));
        }
    }
    Rows { main, technical, tagged }
}

fn properties(ui: &mut Ui<'_>, node: &Node, detailed: bool) {
    let Rows { main, technical, tagged } = rows(node, detailed);
    property_rows(ui, &main);
    if expert() {
        for (label, tags) in tagged {
            ui.column().w_fill().gap(6).children(|ui| {
                ui.text(label).text_sm().muted().selectable();
                ui.flow().w_fill().gap(6).children(|ui| {
                    for tag in tags {
                        drop(ui.badge(tag).warning());
                    }
                });
            });
        }
        if !technical.is_empty() {
            ui.collapsible(t!("card-technical", count = technical.len())).default_open(detailed).children(|ui| {
                property_rows(ui, &technical);
            });
        }
    }
}

fn property_rows(ui: &mut Ui<'_>, rows: &[Row]) {
    if rows.is_empty() {
        return;
    }
    let muted = ui.theme().muted_foreground;
    let stacked = ui.available_width() < STACK_BELOW;
    let style = if stacked { Style::column().gap(2) } else { Style::row().gap(12).items_start() };
    let label_width = if stacked { Sizing::FILL } else { Sizing::from(LABEL_WIDTH) };
    ui.column().w_fill().gap(0).children(|ui| {
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.container(style.w_fill().py(7)).children(|ui| {
                ui.row().w(label_width).gap(5).items_center().children(|ui| {
                    ui.text(&row.label).text_sm().muted().selectable();
                    if let Some(help) = &row.help {
                        ui.icon(IconName::Info).size(12).text_color(muted.alpha(0.7)).tooltip(help);
                    }
                });
                ui.text(&row.value).text_sm().selectable().w_fill();
            });
        }
    });
}

fn vulnerabilities(ui: &mut Ui<'_>, node: &Node) {
    let list = security::of(node);
    if list.is_empty() {
        return;
    }
    let count = |status: Status| list.iter().filter(|v| v.status == status).count();
    let (vulnerable, mitigated, safe) = (count(Status::Vulnerable), count(Status::Mitigated), count(Status::NotAffected));
    let color = if vulnerable > 0 { theme::HOT } else { theme::STORAGE };
    let show_all = expert();
    ui.column().w_fill().gap(8).p(12).rounded(8).bg(color.alpha(0.07)).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.icon(IconName::Shield).size(16).text_color(color);
            ui.text(t!("vuln-title")).font_semibold().w_fill();
            if vulnerable > 0 {
                drop(ui.badge(t!("vuln-count-vulnerable", count = vulnerable)).danger());
            }
            if mitigated > 0 {
                drop(ui.badge(t!("vuln-count-mitigated", count = mitigated)).success());
            }
            if safe > 0 {
                ui.badge(t!("vuln-count-safe", count = safe));
            }
        });
        ui.text(t!("vuln-description")).text_sm().muted().selectable();
        ui.column().w_fill().gap(4).children(|ui| {
            for item in list.iter().filter(|v| show_all || v.status != Status::NotAffected) {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(&item.name).text_sm().selectable().w_fill().tooltip(&item.detail);
                    let badge = ui.badge(i18n::text(item.status.id())).tooltip(&item.detail);
                    match item.status {
                        Status::Vulnerable => drop(badge.danger()),
                        Status::Mitigated => drop(badge.success()),
                        Status::Unknown => drop(badge.warning()),
                        Status::NotAffected => drop(badge),
                    }
                });
            }
        });
        if list.iter().any(security::Vulnerability::needs_microcode) {
            ui.row().w_fill().gap(8).items_start().children(|ui| {
                ui.icon(IconName::Lightbulb).size(14).text_color(theme::WARM);
                ui.text(t!("vuln-microcode")).text_sm().selectable().w_fill();
            });
        }
    });
}

fn attached_inputs(ui: &mut Ui<'_>, node: &Node) {
    let inputs: Vec<&Node> = node.children.iter().filter(|c| c.is_evdev()).collect();
    if inputs.is_empty() || node.class == Class::System {
        return;
    }
    ui.column().w_fill().gap(8).children(|ui| {
        ui.text(t!("card-inputs", count = inputs.len())).text_sm().font_medium();
        ui.flow().w_fill().gap(6).children(|ui| {
            for input in inputs {
                let label = input.product.as_deref().map_or_else(|| input.id.clone(), jack_label);
                ui.badge(label).icon(if input.is_audio_jack() { IconName::Headphones } else { IconName::Keyboard });
            }
        });
    });
}

fn capabilities(ui: &mut Ui<'_>, node: &Node, detailed: bool) {
    if node.caps.is_empty() || !expert() || (node.class == Class::Processor && !detailed) {
        return;
    }
    ui.collapsible(t!("card-capabilities", count = node.caps.len())).default_open(detailed).children(|ui| {
        ui.flow().w_fill().gap(6).children(|ui| {
            for (key, description) in &node.caps {
                let badge = ui.badge(key);
                if !description.is_empty() && description != key {
                    badge.tooltip(description);
                }
            }
        });
    });
}

pub fn stat_tile(ui: &mut Ui<'_>, label: String, value: String, color: Color) {
    let t = ui.theme();
    let tile = ui.column().w_fill().p(16).gap(4).rounded(t.radius_lg).bg(t.surface).border(1, t.border);
    tile.hover(|s| s.border(1, color.alpha(0.5)).bg(color.alpha(0.04))).children(|ui| {
        ui.text(label).text_sm().muted().truncate().selectable();
        ui.text(value).font_bold().text_size(20).text_color(color).truncate().selectable();
    });
}

pub fn mini_stats(ui: &mut Ui<'_>, items: Vec<(String, String)>, color: Color) {
    if items.is_empty() {
        return;
    }
    ui.fit_grid(140.0).w_fill().gap(8).children(|ui| {
        for (label, value) in items {
            ui.column().w_fill().p(10).gap(2).rounded(8).bg(color.alpha(0.08)).children(|ui| {
                ui.text(label).text_sm().muted().truncate().selectable();
                ui.text(value).font_bold().text_color(color).truncate().selectable();
            });
        }
    });
}

pub fn section_title(ui: &mut Ui<'_>, text: impl std::fmt::Display) {
    ui.text(text).font_semibold().text_size(17).selectable();
}

pub fn temperature_color(celsius: f32, max: f32) -> Color {
    theme::load_color(celsius / max)
}

#[cfg(test)]
mod tests {
    use super::{jack_label, sentence_case};

    #[test]
    fn capitalizes_plain_values() {
        assert_eq!(sentence_case("full duplex".into()), "Full duplex");
        assert_eq!(sentence_case("habilitado".into()), "Habilitado");
        assert_eq!(sentence_case("UEFI".into()), "UEFI");
    }

    #[test]
    fn shortens_audio_jacks() {
        assert_eq!(jack_label("HD-Audio Generic HDMI/DP,pcm=3"), "HDMI/DP 3");
        assert_eq!(jack_label("HDA ATI HDMI HDMI/DP,pcm=7"), "HDMI/DP 7");
        assert_eq!(jack_label("HD-Audio Generic Rear Mic"), "Rear Mic");
        assert_eq!(jack_label("HDA Intel PCH Headphone"), "Headphone");
        assert_eq!(jack_label("Front Headphone"), "Front Headphone");
    }
}

use cpui::{Color, Element, IconName, Ui, t};

use super::theme::{self, class_color, class_icon};
use super::widgets::icon_chip;
use crate::format;
use crate::i18n;
use crate::model::{Class, Node, Units};

const CARD_MIN_WIDTH: f32 = 440.0;
const LABEL_WIDTH: f32 = 170.0;

pub fn empty_state(ui: &mut Ui<'_>, icon: IconName) {
    ui.empty(t!("empty-title")).icon(icon).description(t!("empty-description"));
}

pub fn device_grid(ui: &mut Ui<'_>, nodes: &[&Node], icon: IconName) {
    if nodes.is_empty() {
        empty_state(ui, icon);
        return;
    }
    ui.grid(CARD_MIN_WIDTH).w_fill().gap(16).children(|ui| {
        for node in nodes {
            ui.key(node.idx, |ui| device_card(ui, node, false, |_| {}));
        }
    });
}

pub fn device_card(ui: &mut Ui<'_>, node: &Node, detailed: bool, extra: impl FnOnce(&mut Ui<'_>)) {
    let color = class_color(node.class);
    ui.card().children(|ui| {
        header(ui, node, color);
        highlights(ui, node, color);
        extra(ui);
        properties(ui, node, detailed);
        attached_inputs(ui, node);
        capabilities(ui, node, detailed);
    });
}

fn header(ui: &mut Ui<'_>, node: &Node, color: Color) {
    ui.row().w_fill().gap(14).items_center().children(|ui| {
        icon_chip(ui, class_icon(node.class), color, 20.0);
        ui.column().w_fill().gap(2).children(|ui| {
            let title = match &node.product {
                Some(_) => node.display_name(),
                None => node.description.as_deref().map(i18n::description).unwrap_or_else(|| node.id.clone()),
            };
            ui.text(title).font_semibold().line_clamp(2).w_fill();
            if let Some(vendor) = &node.vendor {
                ui.text(vendor).text_sm().muted().truncate().w_fill();
            }
        });
        let badge = if node.is_firmware() { i18n::config_label("firmware") } else { i18n::class_name(node.class) };
        tone(ui.badge(badge), node.class);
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

fn highlights(ui: &mut Ui<'_>, node: &Node, color: Color) {
    let frequency = node.units == Units::Hertz;
    let mut items: Vec<(String, String)> = Vec::new();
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
    if items.is_empty() {
        return;
    }
    ui.grid(110).w_fill().gap(10).children(|ui| {
        for (label, value) in items {
            ui.column().w_fill().p(10).gap(2).rounded(8).bg(color.alpha(0.08)).children(|ui| {
                ui.text(label).text_sm().muted();
                ui.text(value).font_bold().text_color(color);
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
];
const TAGGED: &[&str] = &["bugs"];

fn properties(ui: &mut Ui<'_>, node: &Node, detailed: bool) {
    let mut main: Vec<(String, String)> = Vec::new();
    let mut technical: Vec<(String, String)> = Vec::new();
    let mut tagged: Vec<(String, Vec<String>)> = Vec::new();
    let full = node.product.as_deref().filter(|p| *p != node.display_name());
    if let Some(full) = full {
        main.push((i18n::text("field-full-name"), full.to_string()));
    }
    if node.product.is_some()
        && let Some(description) = &node.description
    {
        main.push((i18n::text("field-description"), i18n::description(description)));
    }
    let hardware_bus = node.businfo.as_deref().is_some_and(|b| b.starts_with("pci@") || b.starts_with("usb@"));
    if let Some(version) = &node.version {
        let row = (i18n::text("field-version"), version.clone());
        if hardware_bus { technical.push(row) } else { main.push(row) }
    }
    if let Some(serial) = &node.serial {
        let label = if node.class == Class::Network { "field-mac" } else { "field-serial" };
        main.push((i18n::text(label), serial.clone()));
    }
    if let Some(bus) = &node.businfo {
        technical.push((i18n::text("field-bus"), bus.clone()));
    }
    if !node.logicalname.is_empty() {
        let row = (i18n::text("field-logical-name"), node.logicalname.join(", "));
        if node.class == Class::Network { main.push(row) } else { technical.push(row) }
    }
    if detailed {
        technical.push((i18n::text("field-id"), node.id.clone()));
    }
    for (key, value) in &node.config {
        let label = i18n::config_label(key);
        if TAGGED.contains(&key.as_str()) {
            tagged.push((label, value.split_whitespace().map(str::to_string).collect()));
        } else if TECHNICAL.contains(&key.as_str()) {
            technical.push((label, i18n::value(value)));
        } else {
            main.push((label, i18n::value(value)));
        }
    }
    property_rows(ui, &main);
    for (label, tags) in tagged {
        ui.column().w_fill().gap(6).children(|ui| {
            ui.text(label).text_sm().muted();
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

fn property_rows(ui: &mut Ui<'_>, rows: &[(String, String)]) {
    if rows.is_empty() {
        return;
    }
    ui.column().w_fill().gap(0).children(|ui| {
        for (i, (label, value)) in rows.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.row().w_fill().gap(12).py(7).items_start().children(|ui| {
                ui.text(label).text_sm().muted().w(LABEL_WIDTH);
                ui.text(value).text_sm().selectable().w_fill();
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
                let label = input.product.as_deref().unwrap_or(&input.id);
                ui.badge(label).icon(if input.is_audio_jack() { IconName::Headphones } else { IconName::Keyboard });
            }
        });
    });
}

fn capabilities(ui: &mut Ui<'_>, node: &Node, detailed: bool) {
    if node.caps.is_empty() || (node.class == Class::Processor && !detailed) {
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
    ui.column().w_fill().p(16).gap(4).rounded(t.radius_lg).bg(t.surface).border(1, t.border).children(|ui| {
        ui.text(label).text_sm().muted().truncate();
        ui.text(value).font_bold().text_size(20).text_color(color).truncate();
    });
}

pub fn mini_stats(ui: &mut Ui<'_>, items: Vec<(String, String)>, color: Color) {
    if items.is_empty() {
        return;
    }
    ui.grid(120).w_fill().gap(8).children(|ui| {
        for (label, value) in items {
            ui.column().w_fill().p(10).gap(2).rounded(8).bg(color.alpha(0.08)).children(|ui| {
                ui.text(label).text_sm().muted().truncate();
                ui.text(value).font_bold().text_color(color).truncate();
            });
        }
    });
}

pub fn section_title(ui: &mut Ui<'_>, text: impl std::fmt::Display) {
    ui.text(text).font_semibold().text_size(17);
}

pub fn temperature_color(celsius: f32, max: f32) -> Color {
    theme::load_color(celsius / max)
}

use std::collections::{BTreeMap, HashMap};

use cpui::{CursorIcon, IconName, Ui, t};

use super::HwApp;
use super::cards::{device_grid, empty_state, stat_tile};
use super::categories::{AudioKind, Bus, Category, Peripheral, buses, group_by};
use super::charts::{Breakdown, Slice, breakdown, count, group_header};
use super::page::Page;
use super::theme::{self, class_icon};
use super::widgets::icon_chip;
use crate::i18n;
use crate::model::{Class, Node};
use crate::scan::Scan;

const GROUP_MIN_WIDTH: f32 = 420.0;
const CHART_MIN_WIDTH: f32 = 440.0;

pub fn category_slices(groups: &[(Category, Vec<&Node>)]) -> Vec<Slice> {
    groups.iter().map(|(category, nodes)| Slice::new(i18n::text(category.id()), nodes.len() as f64, category.color())).collect()
}

pub fn bus_slices(root: &Node, include: &dyn Fn(&Node) -> bool) -> Vec<Slice> {
    let mut counts: BTreeMap<Bus, usize> = BTreeMap::new();
    for (node, bus) in buses(root) {
        if include(node) {
            *counts.entry(bus).or_default() += 1;
        }
    }
    counts.into_iter().map(|(bus, n)| Slice::new(i18n::text(bus.id()), n as f64, bus.color())).collect()
}

pub fn listed(node: &Node, show_bridges: bool) -> bool {
    node.idx != 0 && (show_bridges || node.class != Class::Bridge)
}

impl HwApp {
    pub(super) fn audio(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes = self.filtered(scan, Page::Audio);
        if nodes.is_empty() {
            empty_state(ui, Page::Audio.icon());
            return;
        }
        let jacks: usize = nodes.iter().map(|n| n.children.iter().filter(|c| c.is_audio_jack()).count()).sum();
        let groups = group_by(nodes.iter().copied(), AudioKind::of);
        ui.grid(180).w_fill().gap(16).children(|ui| {
            stat_tile(ui, i18n::text("audio-controllers"), nodes.len().to_string(), theme::AUDIO);
            stat_tile(ui, i18n::text("audio-jacks"), jacks.to_string(), theme::AUDIO);
            for (kind, members) in &groups {
                stat_tile(ui, i18n::text(kind.id()), members.len().to_string(), theme::AUDIO);
            }
        });
        for (kind, members) in groups {
            group_header(ui, kind.icon(), theme::AUDIO, i18n::text(kind.id()), members.len());
            device_grid(ui, &members, kind.icon());
        }
    }

    pub(super) fn peripherals(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes = self.filtered(scan, Page::Peripherals);
        if nodes.is_empty() {
            empty_state(ui, Page::Peripherals.icon());
            return;
        }
        let groups = group_by(nodes.iter().copied(), Peripheral::of);
        let slices: Vec<Slice> =
            groups.iter().map(|(kind, members)| Slice::new(i18n::text(kind.id()), members.len() as f64, kind.color())).collect();
        let included: Vec<usize> = nodes.iter().map(|n| n.idx).collect();
        let connections = bus_slices(&scan.root, &|n| included.contains(&n.idx));
        let total = nodes.len().to_string();
        ui.grid(CHART_MIN_WIDTH).w_fill().gap(16).children(|ui| {
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("chart-by-type"),
                    icon: IconName::Modules,
                    color: theme::PERIPHERAL,
                    slices: &slices,
                    center: total.clone(),
                    caption: i18n::text("chart-devices"),
                    format: &count,
                    interactive: false,
                },
            );
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("chart-by-bus"),
                    icon: IconName::Usb,
                    color: theme::CONNECTIVITY,
                    slices: &connections,
                    center: total,
                    caption: i18n::text("chart-devices"),
                    format: &count,
                    interactive: false,
                },
            );
        });
        for (kind, members) in groups {
            group_header(ui, kind.icon(), kind.color(), i18n::text(kind.id()), members.len());
            device_grid(ui, &members, kind.icon());
        }
    }

    pub(super) fn device_categories(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let query = self.query.trim().to_string();
        let show_bridges = self.show_bridges;
        let nodes: Vec<&Node> =
            scan.root.flatten().into_iter().filter(|n| listed(n, show_bridges) && (query.is_empty() || n.matches(&query))).collect();
        if nodes.is_empty() {
            empty_state(ui, Page::Devices.icon());
            return;
        }
        let groups = group_by(nodes.iter().copied(), Category::of);
        if self.category_filter.is_some_and(|c| !groups.iter().any(|(g, _)| *g == c)) {
            self.category_filter = None;
        }
        let slices = category_slices(&groups);
        let included: Vec<usize> = nodes.iter().map(|n| n.idx).collect();
        let connections = bus_slices(&scan.root, &|n| included.contains(&n.idx));
        let bus_of: HashMap<usize, Bus> = buses(&scan.root).into_iter().map(|(n, b)| (n.idx, b)).collect();
        let total = nodes.len().to_string();
        let mut picked = None;
        ui.grid(CHART_MIN_WIDTH).w_fill().gap(16).children(|ui| {
            picked = breakdown(
                ui,
                Breakdown {
                    title: i18n::text("chart-by-category"),
                    icon: IconName::Modules,
                    color: theme::SYSTEM,
                    slices: &slices,
                    center: total.clone(),
                    caption: i18n::text("chart-devices"),
                    format: &count,
                    interactive: true,
                },
            );
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("chart-by-bus"),
                    icon: IconName::Diagram,
                    color: theme::INTERCONNECT,
                    slices: &connections,
                    center: total,
                    caption: i18n::text("chart-devices"),
                    format: &count,
                    interactive: false,
                },
            );
        });
        if let Some(i) = picked {
            let category = groups[i].0;
            self.category_filter = if self.category_filter == Some(category) { None } else { Some(category) };
        }

        ui.flow().w_fill().gap(8).children(|ui| {
            let all = ui.button(t!("devices-all-categories")).small();
            let all = if self.category_filter.is_none() { all.primary() } else { all.outline() };
            if all.clicked() {
                self.category_filter = None;
            }
            for (category, members) in &groups {
                let label = format!("{} · {}", i18n::text(category.id()), members.len());
                let button = ui.button(label).small().icon(category.icon());
                let button = if self.category_filter == Some(*category) { button.primary() } else { button.outline() };
                if button.clicked() {
                    self.category_filter = if self.category_filter == Some(*category) { None } else { Some(*category) };
                }
            }
        });

        let mut clicked = None;
        let selected = self.selected;
        ui.grid(GROUP_MIN_WIDTH).w_fill().gap(16).children(|ui| {
            for (category, members) in &groups {
                if self.category_filter.is_some_and(|c| c != *category) {
                    continue;
                }
                ui.card().gap(6).children(|ui| {
                    group_header(ui, category.icon(), category.color(), i18n::text(category.id()), members.len());
                    for node in members {
                        let bus = bus_of.get(&node.idx).copied().unwrap_or(Bus::Onboard);
                        if ui.key(node.idx, |ui| device_row(ui, node, *category, bus, selected == Some(node.idx))) {
                            clicked = Some(node.idx);
                        }
                    }
                });
            }
        });
        if clicked.is_some() {
            self.selected = clicked;
        }
    }
}

fn device_row(ui: &mut Ui<'_>, node: &Node, category: Category, bus: Bus, selected: bool) -> bool {
    let color = category.color();
    let background = if selected { color.alpha(0.16) } else { color.alpha(0.0) };
    let border = if selected { color.alpha(0.6) } else { color.alpha(0.0) };
    let title =
        node.product.clone().unwrap_or_else(|| node.description.as_deref().map(i18n::description).unwrap_or_else(|| node.id.clone()));
    let mut detail = vec![i18n::class_name(node.class)];
    detail.extend(node.vendor.clone());
    let (_, response) = ui
        .row()
        .w_fill()
        .gap(12)
        .items_center()
        .px(10)
        .py(7)
        .rounded(8)
        .bg(background)
        .border(1, border)
        .hover(|s| s.bg(color.alpha(0.08)))
        .children_with_response(|ui| {
            icon_chip(ui, class_icon(node.class), color, 13.0);
            ui.column().w_fill().gap(1).children(|ui| {
                ui.text(title).font_medium().truncate().w_fill();
                ui.text(detail.join(" · ")).text_sm().muted().truncate().w_fill();
            });
            ui.badge(i18n::text(bus.id()));
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    response.clicked()
}

use std::collections::{BTreeMap, HashMap};

use cpui::{CursorIcon, FileDialog, IconName, Ui, t};

use super::HwApp;
use super::baseline::{compare, fingerprint};
use super::cards::{device_card, device_grid, empty_state, stat_tile};
use super::categories::{AudioKind, Bus, Category, Peripheral, buses, group_by};
use super::charts::{Breakdown, Slice, breakdown, count, group_header};
use super::insights;
use super::layout::Responsive;
use super::map::{MapView, device_map};
use super::page::Page;
use super::theme;
use super::widgets::icon_chip;
use crate::i18n;
use crate::model::{Class, Node};
use crate::scan::Scan;

pub const COMPARE_DIALOG: &str = "compare";
const GROUP_MIN_WIDTH: f32 = 420.0;
const CHART_MIN_WIDTH: f32 = 440.0;
const CHANGES_SHOWN: usize = 12;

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

pub fn usb_tree(root: &Node) -> Node {
    fn prune(node: &Node) -> Node {
        let mut copy = node.clone();
        copy.children = node.children.iter().filter(|c| !c.is_evdev()).map(prune).collect();
        copy
    }
    let mut tree = Node::new(Class::Bus, "usb");
    tree.idx = usize::MAX;
    tree.product = Some("USB".into());
    let hosts: Vec<Node> = root.flatten().into_iter().filter(|n| n.id == "usbhost").map(prune).collect();
    let used = hosts.iter().any(|h| !h.children.is_empty());
    tree.children = hosts.into_iter().filter(|h| !used || !h.children.is_empty()).collect();
    tree
}

pub fn usb_devices(tree: &Node) -> usize {
    tree.flatten().into_iter().filter(|n| n.is_usb() && n.class != Class::Bus).count()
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
        ui.fit_grid(180.0).w_fill().gap(16).children(|ui| {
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

    pub(super) fn peripherals(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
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
        ui.fit_grid(CHART_MIN_WIDTH).w_fill().gap(16).children(|ui| {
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
        if self.query.trim().is_empty() {
            self.usb_map(ui, scan);
        }
        for (kind, members) in groups {
            group_header(ui, kind.icon(), kind.color(), i18n::text(kind.id()), members.len());
            device_grid(ui, &members, kind.icon());
        }
    }

    fn usb_map(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let tree = usb_tree(&scan.root);
        if tree.children.is_empty() {
            return;
        }
        group_header(ui, IconName::Usb, theme::PERIPHERAL, t!("usb-map"), usb_devices(&tree));
        ui.text(t!("usb-map.description")).text_sm().muted().selectable();
        device_map(ui, MapView { root: &tree, query: "", show_bridges: true, root_header: false }, &mut self.usb_map, &mut self.selected);
        match self.selected.and_then(|i| tree.find(i)).filter(|n| n.idx != tree.idx) {
            Some(node) => {
                ui.fit_grid(440.0).w_fill().gap(16).children(|ui| device_card(ui, node, true, |_| {}));
            }
            None => {
                let muted = ui.theme().muted_foreground;
                ui.row().gap(8).items_center().children(|ui| {
                    ui.icon(IconName::Info).size(14).text_color(muted);
                    ui.text(t!("usb-select.description")).text_sm().muted().selectable();
                });
            }
        }
    }

    pub(super) fn system(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        self.changes_card(ui, scan);
        self.compare_card(ui, scan);
        self.listing(ui, scan, Page::System);
    }

    fn changes_card(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let mut save = false;
        ui.card().children(|ui| {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                icon_chip(ui, IconName::History, theme::SYSTEM, 14.0);
                ui.heading(t!("changes-title")).selectable();
                ui.spacer();
                let label = if self.baseline.is_some() { "changes-update" } else { "changes-save" };
                let button = ui.button(t!(label)).icon(IconName::Save).small();
                let button = if self.baseline.is_some() { button.outline() } else { button.primary() };
                save = button.tooltip(t!("changes-save.tooltip")).clicked();
            });
            let Some(baseline) = &self.baseline else {
                ui.text(t!("changes-empty")).text_sm().muted().selectable();
                return;
            };
            let changes = compare(&baseline.devices, &fingerprint(&scan.root));
            ui.text(t!("changes-since", date = baseline.saved.as_str(), count = baseline.devices.len())).text_sm().muted().selectable();
            if changes.is_empty() {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.icon(IconName::ShieldCheck).size(16).text_color(theme::COOL);
                    ui.text(t!("changes-none")).text_sm().font_medium().selectable();
                });
                return;
            }
            difference_lists(ui, [("changes-added", &changes.added), ("changes-removed", &changes.removed)]);
        });
        if save {
            self.save_baseline(ui, scan);
        }
    }

    fn compare_card(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        if let Some([path]) = ui.file_dialog_result(COMPARE_DIALOG) {
            let path = path.clone();
            match std::fs::read_to_string(&path).ok().and_then(|text| Node::parse_export(&text)) {
                Some(root) => {
                    let name = path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    self.comparison = Some(super::Comparison { name, root });
                }
                None => drop(ui.toast(t!("toast-compare-failed")).description(path.display().to_string()).danger()),
            }
        }
        let mut close = false;
        ui.card().children(|ui| {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                icon_chip(ui, IconName::Compare, theme::CONNECTIVITY, 14.0);
                ui.heading(t!("compare-title")).selectable();
                ui.spacer();
                if self.comparison.is_some() && ui.button(t!("compare-close")).icon(IconName::Close).small().ghost().clicked() {
                    close = true;
                }
                let open = ui.button(t!("compare-open")).icon(IconName::FileOpen).small().outline();
                if open.tooltip(t!("compare-open.tooltip")).clicked() {
                    open_compare_dialog(ui);
                }
            });
            let Some(comparison) = &self.comparison else {
                ui.text(t!("compare-empty")).text_sm().muted().selectable();
                return;
            };
            let t = ui.theme();
            ui.column().w_fill().gap(0).rounded(8).border(1, t.border).children(|ui| {
                ui.row().w_fill().gap(12).px(12).py(8).bg(t.muted).children(|ui| {
                    ui.text("").w(140);
                    ui.text(t!("compare-this", name = self.live.hostname.as_str())).text_sm().font_semibold().w_fill().selectable();
                    ui.text(comparison.name.as_str()).text_sm().font_semibold().w_fill().selectable();
                });
                for fact in insights::Fact::ALL {
                    let here = insights::fact(&scan.root, fact);
                    let there = insights::fact(&comparison.root, fact);
                    if here.is_empty() && there.is_empty() {
                        continue;
                    }
                    let differs = here != there;
                    ui.row().w_fill().gap(12).px(12).py(8).items_start().children(|ui| {
                        ui.text(i18n::text(fact.id())).text_sm().muted().w(140).selectable();
                        for value in [here, there] {
                            let text = if value.is_empty() { "—".to_string() } else { value };
                            ui.text(text).text_sm().when(differs, |s| s.font_semibold()).w_fill().selectable();
                        }
                    });
                }
            });
            let changes = compare(&fingerprint(&comparison.root), &fingerprint(&scan.root));
            if changes.is_empty() {
                ui.text(t!("compare-same")).text_sm().font_medium().selectable();
            } else {
                difference_lists(ui, [("compare-only-here", &changes.added), ("compare-only-there", &changes.removed)]);
            }
        });
        if close {
            self.comparison = None;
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
        ui.fit_grid(CHART_MIN_WIDTH).w_fill().gap(16).children(|ui| {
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
        ui.fit_grid(GROUP_MIN_WIDTH).w_fill().gap(16).children(|ui| {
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
    let title = super::cards::node_name(node);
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
            icon_chip(ui, super::cards::node_icon(node), color, 13.0);
            ui.column().w_fill().gap(1).children(|ui| {
                ui.text(title).font_medium().truncate().w_fill();
                ui.text(detail.join(" · ")).text_sm().muted().truncate().w_fill();
            });
            ui.badge(i18n::text(bus.id()));
        });
    if response.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    super::cards::copy_menu(ui, &response, node);
    response.clicked()
}

pub fn open_compare_dialog(ui: &mut Ui<'_>) {
    let mut dialog = FileDialog::open_file().filter("JSON", &["json"]);
    if let Some(dir) = super::export::download_dir() {
        dialog = dialog.directory(dir);
    }
    ui.show_file_dialog(COMPARE_DIALOG, dialog);
}

fn difference_lists(ui: &mut Ui<'_>, lists: [(&str, &Vec<String>); 2]) {
    ui.fit_grid(380.0).w_fill().gap(12).children(|ui| {
        for ((key, items), (icon, color)) in
            lists.into_iter().zip([(IconName::PlusCircle, theme::COOL), (IconName::MinusCircle, theme::HOT)])
        {
            if items.is_empty() {
                continue;
            }
            ui.column().w_fill().gap(6).p(12).rounded(8).bg(color.alpha(0.07)).children(|ui| {
                ui.row().gap(8).items_center().children(|ui| {
                    ui.icon(icon).size(16).text_color(color);
                    ui.text(t!(key, count = items.len())).font_semibold().selectable();
                });
                for item in items.iter().take(CHANGES_SHOWN) {
                    ui.text(item).text_sm().truncate().w_fill().selectable();
                }
                if items.len() > CHANGES_SHOWN {
                    ui.text(t!("changes-more", count = items.len() - CHANGES_SHOWN)).text_sm().muted().selectable();
                }
            });
        }
    });
}

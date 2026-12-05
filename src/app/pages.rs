use cpui::{IconName, Style, TreeUi, Ui, t};

use super::HwApp;
use super::cards::{device_card, device_grid, empty_state, section_title, stat_tile, temperature_color};
use super::graph::{self, ZOOM_STEP, graph_view};
use super::page::Page;
use super::theme::{self, class_icon, filesystem_color};
use super::widgets::{Segment, Series, Slot, bar, core_bars, dot, memory_slot, ring, segmented_bar, sparkline};
use crate::format;
use crate::i18n;
use crate::live::HISTORY;
use crate::model::{Class, Node};
use crate::scan::Scan;
use crate::settings::DeviceView;

const TREE_WIDTH: f32 = 440.0;
const DETAIL_WIDTH: f32 = 400.0;

impl HwApp {
    fn filtered<'a>(&self, scan: &'a Scan, page: Page) -> Vec<&'a Node> {
        let query = self.query.trim();
        scan.root.flatten().into_iter().filter(|n| page.includes(n) && (query.is_empty() || n.matches(query))).collect()
    }

    pub(super) fn listing(&self, ui: &mut Ui<'_>, scan: &Scan, page: Page) {
        device_grid(ui, &self.filtered(scan, page), page.icon());
    }

    pub(super) fn processor(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let live = &self.live;
        ui.card().children(|ui| {
            ui.row().w_fill().justify_between().items_center().children(|ui| {
                ui.heading(t!("cpu-per-thread", count = live.cores.len()));
                ui.text(t!("cpu-per-thread.legend")).text_sm().muted();
            });
            core_bars(ui, &live.cores, &live.frequencies_mhz);
        });
        ui.grid(380).w_fill().gap(16).children(|ui| {
            ui.card().children(|ui| {
                ui.row().w_fill().items_center().gap(20).children(|ui| {
                    ring(ui, "cpu-total", live.cpu, format!("{:.0}%", live.cpu * 100.0), i18n::text("gauge-total"), theme::CPU);
                    if let Some(celsius) = live.cpu_temperature {
                        ring(
                            ui,
                            "cpu-temp-detail",
                            celsius / 100.0,
                            format!("{celsius:.0} °C"),
                            i18n::text("gauge-cpu-temp"),
                            temperature_color(celsius, 95.0),
                        );
                    }
                });
            });
            ui.card().children(|ui| {
                ui.heading(t!("chart-history"));
                sparkline(ui, &[Series { values: &live.cpu_history, color: theme::CPU }], HISTORY, Some(1.0), 120.0);
                let max = live.frequencies_mhz.iter().copied().fold(0.0, f32::max);
                let average = live.frequencies_mhz.iter().sum::<f32>() / live.frequencies_mhz.len().max(1) as f32;
                let text = t!("cpu-frequency", average = format!("{:.2}", average / 1000.0), max = format!("{:.2}", max / 1000.0));
                ui.text(text).text_sm().muted();
            });
        });
        device_grid(ui, &self.filtered(scan, Page::Processor), Page::Processor.icon());
    }

    pub(super) fn memory(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes = scan.root.flatten();
        let system = nodes.iter().find(|n| n.class == Class::Memory && n.id == "memory");
        let banks: Vec<&&Node> = nodes.iter().filter(|n| n.is_bank()).collect();
        let populated: Vec<&&&Node> = banks.iter().filter(|b| b.size.is_some()).collect();
        let live = &self.live;

        ui.grid(180).w_fill().gap(16).children(|ui| {
            let installed = system.and_then(|m| m.size).unwrap_or(live.memory_total);
            stat_tile(ui, i18n::text("memory-installed"), format::bytes(installed), theme::MEMORY);
            stat_tile(ui, i18n::text("memory-usable"), format::bytes(live.memory_total), theme::MEMORY);
            if !banks.is_empty() {
                stat_tile(ui, i18n::text("memory-slots"), format!("{} / {}", populated.len(), banks.len()), theme::MEMORY);
            }
            if let Some(capacity) = system.and_then(|m| m.capacity) {
                stat_tile(ui, i18n::text("memory-max"), format::bytes(capacity), theme::MEMORY);
            }
            if let Some(bank) = populated.first()
                && let Some(speed) = bank.config("configured_speed").or(bank.config("speed"))
            {
                let rate = speed.trim_end_matches(" MT/s");
                let value = bank.config("type").map_or_else(|| speed.to_string(), |kind| format!("{kind}-{rate}"));
                stat_tile(ui, i18n::text("memory-speed"), value, theme::MEMORY);
            }
        });

        if !banks.is_empty() {
            ui.card().children(|ui| {
                ui.heading(t!("memory-modules"));
                for bank in &banks {
                    let name = bank.config("slot").unwrap_or(&bank.id).to_string();
                    let detail =
                        [bank.vendor.as_deref(), bank.product.as_deref(), bank.description.as_deref().filter(|_| bank.size.is_some())]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join(" · ");
                    let slot = Slot { name, size: bank.size.map(format::bytes), detail };
                    ui.key(bank.idx, |ui| memory_slot(ui, slot, theme::MEMORY, i18n::text("memory-empty")));
                }
            });
        }

        ui.card().children(|ui| {
            ui.row().w_fill().items_center().gap(28).children(|ui| {
                let used = live.memory_fraction();
                ring(ui, "memory-detail", used, format!("{:.0}%", used * 100.0), i18n::text("gauge-ram"), theme::MEMORY);
                ui.column().w_fill().gap(12).children(|ui| {
                    usage_row(ui, &i18n::text("gauge-ram"), live.memory_used, live.memory_total, theme::MEMORY);
                    usage_row(ui, &i18n::text("memory-swap"), live.swap_used, live.swap_total, theme::SYSTEM);
                    sparkline(ui, &[Series { values: &live.memory_history, color: theme::MEMORY }], HISTORY, Some(1.0), 70.0);
                });
            });
        });
        let cards: Vec<&Node> = self.filtered(scan, Page::Memory).into_iter().filter(|n| n.size.is_some()).collect();
        device_grid(ui, &cards, Page::Memory.icon());
    }

    pub(super) fn graphics(&self, ui: &mut Ui<'_>, scan: &Scan) {
        if let Some(celsius) = self.live.gpu_temperature {
            ui.card().children(|ui| {
                ui.row().w_fill().items_center().gap(24).children(|ui| {
                    ring(
                        ui,
                        "gpu-temp-detail",
                        celsius / 110.0,
                        format!("{celsius:.0} °C"),
                        i18n::text("gauge-gpu-temp"),
                        temperature_color(celsius, 100.0),
                    );
                    ui.column().w_fill().gap(4).children(|ui| {
                        ui.heading(t!("gpu-temperature"));
                        ui.text(t!("gpu-temperature.detail")).muted().text_sm();
                    });
                });
            });
        }
        device_grid(ui, &self.filtered(scan, Page::Graphics), Page::Graphics.icon());
    }

    pub(super) fn storage(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes = self.filtered(scan, Page::Storage);
        let disks: Vec<&Node> = nodes.iter().copied().filter(|n| n.class == Class::Disk).collect();
        if disks.is_empty() && nodes.is_empty() {
            empty_state(ui, Page::Storage.icon());
            return;
        }
        if !disks.is_empty() {
            section_title(ui, t!("storage-drives"));
            ui.grid(520).w_fill().gap(16).children(|ui| {
                for disk in &disks {
                    let controller = find_parent(&scan.root, disk.idx).filter(|p| p.class == Class::Storage);
                    ui.key(disk.idx, |ui| self.disk_card(ui, disk, controller));
                }
            });
        }
        let controllers: Vec<&Node> = nodes.into_iter().filter(|n| n.class == Class::Storage).collect();
        if !controllers.is_empty() {
            section_title(ui, t!("storage-controllers"));
            device_grid(ui, &controllers, Page::Storage.icon());
        }
    }

    fn disk_card(&self, ui: &mut Ui<'_>, disk: &Node, controller: Option<&Node>) {
        let size = disk.size.unwrap_or(0.0);
        let volumes: Vec<&Node> = disk.children.iter().filter(|c| c.class == Class::Volume).collect();
        ui.card().children(|ui| {
            ui.row().w_fill().gap(14).items_center().children(|ui| {
                super::widgets::icon_chip(ui, class_icon(Class::Disk), theme::STORAGE, 20.0);
                ui.column().w_fill().gap(2).children(|ui| {
                    let title = disk.product.as_deref().or(controller.and_then(|c| c.product.as_deref())).unwrap_or(disk.title());
                    ui.text(title).font_semibold().truncate().w_fill();
                    let mut detail = vec![disk.logicalname.first().cloned().unwrap_or_default()];
                    detail.extend(disk.description.as_deref().map(i18n::description));
                    detail.extend(disk.config("media").map(i18n::value));
                    ui.text(detail.join(" · ")).text_sm().muted().truncate().w_fill();
                });
                ui.text(format::bytes(size)).font_bold().text_color(theme::STORAGE);
            });
            if size > 0.0 && !volumes.is_empty() {
                let mut segments: Vec<Segment> = volumes
                    .iter()
                    .map(|v| Segment { fraction: (v.size.unwrap_or(0.0) / size) as f32, color: filesystem_color(v.config("filesystem")) })
                    .collect();
                let allocated: f32 = segments.iter().map(|s| s.fraction).sum();
                if allocated < 0.995 {
                    segments.push(Segment { fraction: 1.0 - allocated, color: ui.theme().muted.alpha(0.0) });
                }
                segmented_bar(ui, segments);
            }
            ui.column().w_fill().gap(10).children(|ui| {
                for volume in volumes {
                    self.volume_row(ui, volume);
                }
            });
        });
    }

    fn volume_row(&self, ui: &mut Ui<'_>, volume: &Node) {
        let device = volume.logicalname.first().cloned().unwrap_or_default();
        let filesystem = volume.config("filesystem");
        ui.column().w_fill().gap(6).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                dot(ui, filesystem_color(filesystem));
                ui.text(&device).font_medium().mono().text_sm();
                ui.text(volume.description.as_deref().map(i18n::description).unwrap_or_default()).text_sm().muted().truncate().w_fill();
                if let Some(label) = volume.config("label") {
                    ui.badge(label);
                }
                ui.text(volume.size.map(format::bytes).unwrap_or_default()).text_sm().mono();
            });
            if let Some(mount) = volume.config("mountpoint") {
                let usage = self.live.disks.iter().find(|d| d.source == device);
                let muted = ui.theme().muted_foreground;
                ui.row().w_fill().gap(8).items_center().pl(18).children(|ui| {
                    ui.icon(IconName::FolderOpen).size(13).text_color(muted);
                    ui.text(mount).text_sm().muted().truncate().w_fill();
                    if let Some(usage) = usage {
                        let free = format::bytes(usage.size - usage.used);
                        ui.text(t!("volume-free", free = free)).text_sm().muted();
                    }
                });
                if let Some(usage) = usage {
                    let used = (usage.used / usage.size) as f32;
                    ui.row().w_fill().pl(18).children(|ui| {
                        bar(ui, &device, used, if used > 0.9 { theme::HOT } else { filesystem_color(filesystem) });
                    });
                }
            }
        });
    }

    pub(super) fn network(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let adapters = self.filtered(scan, Page::Network);
        if adapters.is_empty() {
            empty_state(ui, Page::Network.icon());
            return;
        }
        ui.grid(460).w_fill().gap(16).children(|ui| {
            for adapter in adapters {
                let traffic = adapter.logicalname.iter().find_map(|name| self.live.traffic.get(name));
                ui.key(adapter.idx, |ui| {
                    device_card(ui, adapter, false, |ui| {
                        let Some(traffic) = traffic else {
                            return;
                        };
                        ui.column().w_fill().gap(8).children(|ui| {
                            ui.row().w_fill().gap(16).items_center().children(|ui| {
                                dot(ui, theme::DOWNLOAD);
                                ui.text(t!("traffic-down", rate = format::rate(traffic.rx_rate))).text_sm().font_medium();
                                dot(ui, theme::UPLOAD);
                                ui.text(t!("traffic-up", rate = format::rate(traffic.tx_rate))).text_sm().font_medium();
                            });
                            let series = [
                                Series { values: &traffic.rx_history, color: theme::DOWNLOAD },
                                Series { values: &traffic.tx_history, color: theme::UPLOAD },
                            ];
                            sparkline(ui, &series, HISTORY, None, 80.0);
                        });
                    });
                });
            }
        });
    }

    pub(super) fn devices(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        self.devices_toolbar(ui, scan);
        let graph_mode = self.settings.device_view == DeviceView::Graph;
        ui.row().w_fill().gap(20).items_start().children(|ui| {
            if graph_mode {
                ui.column().w_fill().children(|ui| {
                    graph_view(ui, &scan.root, &mut self.graph, &mut self.selected, &self.query, self.show_bridges);
                });
                ui.column().w(DETAIL_WIDTH).gap(16).children(|ui| self.device_detail(ui, scan));
            } else {
                self.device_tree(ui, scan);
                ui.column().w_fill().gap(16).children(|ui| self.device_detail(ui, scan));
            }
        });
    }

    fn devices_toolbar(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            let mut view = Some(self.settings.device_view);
            let changed = ui.toggle_group(&mut view).children(|group| {
                group.item(DeviceView::Tree, t!("view-tree")).icon(IconName::ListTree);
                group.item(DeviceView::Graph, t!("view-graph")).icon(IconName::Diagram);
            });
            if changed && let Some(view) = view {
                self.settings.device_view = view;
                self.save_settings(ui);
            }
            ui.checkbox(&mut self.show_bridges, t!("tree-show-bridges"));
            if self.settings.device_view != DeviceView::Graph {
                return;
            }
            ui.spacer();
            ui.text(t!("graph-hint")).text_sm().muted();
            let zoom = self.graph.zoom();
            if ui.button(t!("graph-zoom-out")).icon(IconName::ZoomOut).outline().icon_only().tooltip(t!("graph-zoom-out")).clicked() {
                self.graph.zoom_by(1.0 / ZOOM_STEP);
            }
            ui.text(format!("{:.0}%", zoom * 100.0)).text_sm().mono().muted();
            if ui.button(t!("graph-zoom-in")).icon(IconName::ZoomIn).outline().icon_only().tooltip(t!("graph-zoom-in")).clicked() {
                self.graph.zoom_by(ZOOM_STEP);
            }
            if ui.button(t!("graph-fit")).icon(IconName::Expand).outline().icon_only().tooltip(t!("graph-fit")).clicked() {
                self.graph.fit();
            }
            let locate = ui.button(t!("graph-locate")).icon(IconName::Locate).outline().icon_only().disabled(self.selected.is_none());
            if locate.tooltip(t!("graph-locate")).clicked() {
                self.graph.locate();
            }
            if ui.button(t!("graph-expand-all")).icon(IconName::ExpandAll).outline().icon_only().tooltip(t!("graph-expand-all")).clicked() {
                self.graph.expand_all(&scan.root);
            }
            if ui
                .button(t!("graph-collapse-all"))
                .icon(IconName::CollapseAll)
                .outline()
                .icon_only()
                .tooltip(t!("graph-collapse-all"))
                .clicked()
            {
                self.graph.collapse_all(&scan.root);
            }
        });
    }

    fn device_tree(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let t = ui.theme();
        let query = self.query.trim().to_string();
        let show_bridges = self.show_bridges;
        let panel = Style::column().w(TREE_WIDTH).h(graph::HEIGHT).p(8).rounded(t.radius_lg).bg(t.surface).border(1, t.border);
        ui.container(panel).children(|ui| {
            ui.scroll().fill().children(|ui| {
                ui.tree(&mut self.selected).children(|tree| {
                    if query.is_empty() {
                        tree_node(tree, &scan.root, 0, show_bridges);
                    } else {
                        for node in scan.root.flatten().into_iter().filter(|n| n.matches(&query)) {
                            tree.item(node.idx, tree_label(node)).icon(class_icon(node.class)).show();
                        }
                    }
                });
            });
        });
    }

    fn device_detail(&self, ui: &mut Ui<'_>, scan: &Scan) {
        match self.selected.and_then(|i| scan.root.find(i)) {
            Some(node) => device_card(ui, node, true, |_| {}),
            None => {
                ui.empty(t!("tree-select")).icon(IconName::ListTree).description(t!("tree-select.description"));
            }
        }
    }
}

fn usage_row(ui: &mut Ui<'_>, name: &str, used: f64, total: f64, color: cpui::Color) {
    ui.column().w_fill().gap(6).children(|ui| {
        ui.row().w_fill().justify_between().children(|ui| {
            ui.text(name).font_medium();
            ui.text(format!("{} / {}", format::bytes(used), format::bytes(total))).text_sm().mono().muted();
        });
        bar(ui, name, (used / total.max(1.0)) as f32, color);
    });
}

fn tree_label(node: &Node) -> String {
    node.product.clone().unwrap_or_else(|| node.description.as_deref().map(i18n::description).unwrap_or_else(|| node.id.clone()))
}

fn tree_node(tree: &mut TreeUi<'_, '_, usize>, node: &Node, depth: usize, show_bridges: bool) {
    if node.class == Class::Bridge && !show_bridges {
        for child in &node.children {
            tree_node(tree, child, depth, show_bridges);
        }
        return;
    }
    let item = tree.item(node.idx, tree_label(node)).icon(class_icon(node.class));
    if node.children.is_empty() {
        item.show();
    } else {
        item.default_open(depth < 2).children(|tree| {
            for child in &node.children {
                tree_node(tree, child, depth + 1, show_bridges);
            }
        });
    }
}

fn find_parent(root: &Node, idx: usize) -> Option<&Node> {
    if root.children.iter().any(|c| c.idx == idx) {
        return Some(root);
    }
    root.children.iter().find_map(|c| find_parent(c, idx))
}

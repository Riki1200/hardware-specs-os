use cpui::{CursorIcon, IconName, Style, Ui, t};

use super::HwApp;
use super::cards::{section_title, temperature_color};
use super::categories::{Category, group_by};
use super::charts::{Breakdown, breakdown, count};
use super::layout::Responsive;
use super::page::Page;
use super::sections::{bus_slices, category_slices, listed};
use super::theme;
use super::widgets::{Series, icon_chip, ring, sparkline};
use crate::format;
use crate::i18n;
use crate::live::HISTORY;
use crate::model::{Class, Node};
use crate::scan::Scan;
use crate::settings::DeviceView;

struct Tile {
    page: Page,
    value: String,
    detail: String,
}

impl HwApp {
    pub(super) fn overview(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes = scan.root.flatten();
        self.hero(ui, scan);
        if !self.alerts.is_empty() {
            let mut opened = None;
            ui.card().children(|ui| {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    icon_chip(ui, IconName::Bell, theme::WARM, 14.0);
                    ui.heading(t!("alerts-title")).selectable();
                    ui.badge(self.alerts.len().to_string());
                });
                opened = self.alert_list(ui, 4);
            });
            if let Some(index) = opened {
                self.open_alert(index, Some(scan));
            }
        }
        self.pinned(ui, &scan.root);
        let name = |class: Class| nodes.iter().find(|n| n.class == class).map(|n| n.display_name());
        self.gauges(ui, name(Class::Processor), name(Class::Display));
        self.history(ui);
        self.composition(ui, scan);
        section_title(ui, t!("overview-components"));
        let tiles = self.tiles(&nodes);
        let mut target = None;
        let t = ui.theme();
        ui.fit_grid(300.0).w_fill().gap(16).children(|ui| {
            for tile in tiles {
                let color = tile.page.color();
                let (_, response) = ui
                    .row()
                    .w_fill()
                    .p(18)
                    .gap(14)
                    .items_center()
                    .rounded(t.radius_lg)
                    .bg(t.surface)
                    .border(1, t.border)
                    .hover(|s| s.border(1, color).bg(color.alpha(0.06)))
                    .children_with_response(|ui| {
                        icon_chip(ui, tile.page.icon(), color, 22.0);
                        ui.column().w_fill().gap(3).children(|ui| {
                            ui.text(t!(tile.page.id())).text_sm().muted();
                            ui.text(&tile.value).font_semibold().line_clamp(2).w_fill();
                            if !tile.detail.is_empty() {
                                ui.text(&tile.detail).text_sm().muted().line_clamp(2).w_fill();
                            }
                        });
                        ui.icon(IconName::ChevronRight).size(16).text_color(t.muted_foreground);
                    });
                if response.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if response.clicked() {
                    target = Some(tile.page);
                }
            }
        });
        if let Some(page) = target {
            self.page = page;
            self.query.clear();
        }
    }

    fn composition(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes: Vec<&Node> = scan.root.flatten().into_iter().filter(|n| listed(n, false)).collect();
        let groups = group_by(nodes.iter().copied(), Category::of);
        let categories = category_slices(&groups);
        let connections = bus_slices(&scan.root, &|n| listed(n, false));
        let total = nodes.len().to_string();
        section_title(ui, t!("overview-composition"));
        let mut picked = None;
        ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
            picked = breakdown(
                ui,
                Breakdown {
                    title: i18n::text("chart-by-category"),
                    icon: IconName::Modules,
                    color: theme::SYSTEM,
                    slices: &categories,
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
            self.page = category.page();
            self.query.clear();
            if self.page == Page::Devices {
                self.settings.device_view = DeviceView::Categories;
                self.category_filter = Some(category);
            }
        }
    }

    fn hero(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let live = &self.live;
        let t = ui.theme();
        let style = Style::row()
            .w_fill()
            .p(24)
            .gap(20)
            .items_center()
            .rounded(t.radius_lg)
            .bg(t.accent.alpha(0.12))
            .border(1, t.accent.alpha(0.35));
        ui.container(style).children(|ui| {
            icon_chip(ui, IconName::Laptop, t.accent, 34.0);
            ui.column().w_fill().gap(6).children(|ui| {
                let model: Vec<&str> = [scan.root.vendor.as_deref(), scan.root.product.as_deref()].into_iter().flatten().collect();
                let name = if model.is_empty() { live.hostname.clone() } else { model.join(" ") };
                ui.text(name).font_bold().text_size(22).selectable();
                let seconds = live.uptime_seconds;
                let uptime = t!("uptime", days = seconds / 86_400, hours = seconds / 3_600 % 24, minutes = seconds / 60 % 60);
                ui.text(format!("{} · {}{} · {uptime}", live.os, crate::platform::KERNEL_PREFIX, live.kernel)).muted().selectable();
                ui.flow().gap(6).children(|ui| {
                    ui.badge(&live.arch).icon(IconName::Cpu);
                    if let Some(description) = &scan.root.description {
                        ui.badge(i18n::description(description)).icon(IconName::Laptop);
                    }
                    if let Some(boot) = scan.root.config("boot") {
                        ui.badge(i18n::value(boot)).icon(IconName::Power);
                    }
                    if !live.desktop.is_empty() {
                        ui.badge(&live.desktop).icon(IconName::Monitor);
                    }
                    let [one, five, fifteen] = live.load;
                    ui.badge(t!("load", one = format!("{one:.2}"), five = format!("{five:.2}"), fifteen = format!("{fifteen:.2}")))
                        .icon(IconName::Zap);
                });
            });
        });
    }

    fn gauges(&self, ui: &mut Ui<'_>, cpu_name: Option<String>, gpu_name: Option<String>) {
        let live = &self.live;
        ui.fit_grid(170.0).w_fill().gap(16).children(|ui| {
            let gauge = |ui: &mut Ui<'_>, draw: &dyn Fn(&mut Ui<'_>), caption: String| {
                ui.card().items_center().children(|ui| {
                    draw(ui);
                    ui.text(caption).text_sm().muted().truncate().selectable();
                });
            };
            let cpu = live.cpu;
            gauge(
                ui,
                &|ui| ring(ui, "cpu", cpu, format!("{:.0}%", cpu * 100.0), i18n::text("gauge-cpu"), theme::CPU),
                t!("threads", count = live.cores.len()).to_string(),
            );
            let memory = live.memory_fraction();
            gauge(
                ui,
                &|ui| ring(ui, "memory", memory, format!("{:.0}%", memory * 100.0), i18n::text("gauge-ram"), theme::MEMORY),
                format!("{} / {}", format::bytes(live.memory_used), format::bytes(live.memory_total)),
            );
            if let Some(celsius) = live.cpu_temperature {
                gauge(
                    ui,
                    &|ui| {
                        ring(
                            ui,
                            "cpu-temp",
                            celsius / 100.0,
                            format!("{celsius:.0}°"),
                            i18n::text("gauge-cpu-temp"),
                            temperature_color(celsius, 95.0),
                        )
                    },
                    cpu_name.clone().unwrap_or_else(|| i18n::text("gauge-cpu-temp.caption")),
                );
            }
            if let Some(celsius) = live.gpu_temperature {
                gauge(
                    ui,
                    &|ui| {
                        ring(
                            ui,
                            "gpu-temp",
                            celsius / 110.0,
                            format!("{celsius:.0}°"),
                            i18n::text("gauge-gpu-temp"),
                            temperature_color(celsius, 100.0),
                        )
                    },
                    gpu_name.clone().unwrap_or_else(|| i18n::text("gauge-gpu-temp.caption")),
                );
            }
            if let Some(disk) = live.root_disk() {
                let used = (disk.used / disk.size) as f32;
                let color = if used > 0.9 { theme::HOT } else { theme::STORAGE };
                gauge(
                    ui,
                    &|ui| ring(ui, "disk", used, format!("{:.0}%", used * 100.0), i18n::text("gauge-disk"), color),
                    t!("disk-free", free = format::bytes(disk.size - disk.used)).to_string(),
                );
            }
        });
    }

    fn history(&self, ui: &mut Ui<'_>) {
        let live = &self.live;
        ui.fit_grid(340.0).w_fill().gap(16).children(|ui| {
            ui.card().children(|ui| {
                ui.row().w_fill().justify_between().children(|ui| {
                    ui.heading(t!("chart-cpu")).selectable();
                    ui.text(format!("{:.0}%", live.cpu * 100.0)).font_semibold().text_color(theme::CPU).selectable();
                });
                sparkline(ui, &[Series { values: &live.cpu_history, color: theme::CPU }], HISTORY, Some(1.0), 110.0);
                ui.text(t!("chart-window", seconds = HISTORY)).text_sm().muted().selectable();
            });
            ui.card().children(|ui| {
                ui.row().w_fill().justify_between().children(|ui| {
                    ui.heading(t!("chart-memory")).selectable();
                    ui.text(format::bytes(live.memory_used)).font_semibold().text_color(theme::MEMORY).selectable();
                });
                sparkline(ui, &[Series { values: &live.memory_history, color: theme::MEMORY }], HISTORY, Some(1.0), 110.0);
                let swap = t!("swap", used = format::bytes(live.swap_used), total = format::bytes(live.swap_total));
                ui.text(swap).text_sm().muted().selectable();
            });
        });
    }

    fn tiles(&self, nodes: &[&Node]) -> Vec<Tile> {
        let titles = |class: Class| -> Vec<String> { nodes.iter().filter(|n| n.class == class).map(|n| n.display_name()).collect() };
        let joined = |items: &[String]| match items {
            [] | [_] => String::new(),
            [_, rest @ ..] => t!("more-items", count = rest.len(), items = rest.join(", ")).to_string(),
        };
        let processor = nodes.iter().find(|n| n.class == Class::Processor);
        let cpu_detail = processor.map_or_else(String::new, |cpu| {
            let cores = cpu.config("cores").and_then(|c| c.parse::<u64>().ok()).unwrap_or(0);
            let clock = cpu.capacity.or(cpu.size).map(format::hertz).unwrap_or_default();
            t!("cpu-summary", cores = cores, threads = self.live.cores.len(), clock = clock).to_string()
        });
        let memory = nodes.iter().find(|n| n.class == Class::Memory && n.id == "memory");
        let banks: Vec<&&Node> = nodes.iter().filter(|n| n.is_bank() && n.size.is_some()).collect();
        let memory_detail = match banks.first() {
            Some(bank) => t!("memory-summary", modules = banks.len(), kind = bank.description.clone().unwrap_or_default()).to_string(),
            None => i18n::description("System memory"),
        };
        let graphics = titles(Class::Display);
        let disks: Vec<String> = nodes
            .iter()
            .filter(|n| n.class == Class::Storage && n.children.iter().any(|c| c.class == Class::Disk))
            .map(|n| n.display_name())
            .collect();
        let networks = titles(Class::Network);
        let monitors = titles(Class::Monitor);
        let first = |items: &[String]| items.first().cloned().unwrap_or_else(|| "—".into());
        let mut tiles = vec![
            Tile { page: Page::Processor, value: processor.map_or_else(|| "—".into(), |n| n.display_name()), detail: cpu_detail },
            Tile {
                page: Page::Memory,
                value: memory.and_then(|m| m.size).map_or_else(|| format::bytes(self.live.memory_total), format::bytes),
                detail: memory_detail,
            },
            Tile { page: Page::Graphics, value: first(&graphics), detail: joined(&graphics) },
            Tile { page: Page::Storage, value: first(&disks), detail: joined(&disks) },
            Tile { page: Page::Network, value: first(&networks), detail: joined(&networks) },
        ];
        if !monitors.is_empty() {
            tiles.push(Tile { page: Page::Graphics, value: first(&monitors), detail: i18n::description("Monitor") });
        }
        tiles
    }
}

use cpui::{IconName, Sizing, Style, TreeUi, Ui, t};

use super::HwApp;
use super::cards::{device_card, device_grid, empty_state, mini_stats, section_title, stat_tile, temperature_color};
use super::categories::{DiskKind, FlagGroup, NetworkKind, group_by};
use super::charts::{Breakdown, Slice, breakdown, count, group_header};
use super::flags::{self, Family};
use super::insights;
use super::layout::{self, Responsive};
use super::map::{MapView, device_map};
use super::page::Page;
use super::theme::{self, class_icon, filesystem_color};
use super::widgets::{Segment, Series, Slot, bar, core_bars, core_color, dot, icon_chip, memory_slot, ring, segmented_bar, sparkline};
use crate::format;
use crate::i18n;
use crate::live::HISTORY;
use crate::model::{Class, Node};
use crate::monitor::{self, Chip, ChipKind, CoreKind, Gpu, Kind};
use crate::scan::nvme::{self, Health, Status};
use crate::scan::{self, Scan};
use crate::settings::DeviceView;

const TREE_WIDTH: f32 = 440.0;
const DETAIL_WIDTH: f32 = 400.0;
const DEVICES_CHROME: f32 = 250.0;
const MIN_PANEL_HEIGHT: f32 = 420.0;
const FAMILY_WIDTH: f32 = 90.0;
const CACHE_NAME: f32 = 150.0;

impl HwApp {
    pub(super) fn filtered<'a>(&self, scan: &'a Scan, page: Page) -> Vec<&'a Node> {
        let query = self.query.trim();
        scan.root.flatten().into_iter().filter(|n| page.includes(n) && (query.is_empty() || n.matches(query))).collect()
    }

    pub(super) fn listing(&self, ui: &mut Ui<'_>, scan: &Scan, page: Page) {
        device_grid(ui, &self.filtered(scan, page), page.icon());
    }

    pub(super) fn processor(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let live = &self.live;
        ui.card().children(|ui| {
            ui.row().w_fill().justify_between().items_center().children(|ui| {
                ui.heading(t!("cpu-per-thread", count = live.cores.len())).selectable();
                ui.row().gap(12).items_center().children(|ui| {
                    if let Some((performance, efficiency)) = monitor::core_counts(&live.core_kinds) {
                        for (kind, count, key) in
                            [(CoreKind::Performance, performance, "cpu-performance"), (CoreKind::Efficiency, efficiency, "cpu-efficiency")]
                        {
                            ui.row().gap(6).items_center().children(|ui| {
                                ui.container(Style::default().w(10).h(10).rounded(3).bg(core_color(kind)));
                                ui.text(t!(key, count = count)).text_sm().selectable();
                            });
                        }
                    }
                    ui.text(t!("cpu-per-thread.legend")).text_sm().muted().selectable();
                });
            });
            core_bars(ui, &live.cores, &live.frequencies_mhz, &live.core_kinds);
        });
        ui.fit_grid(380.0).w_fill().gap(16).children(|ui| {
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
                ui.heading(t!("chart-history")).selectable();
                sparkline(ui, &[Series { values: &live.cpu_history, color: theme::CPU }], HISTORY, Some(1.0), 120.0);
                let max = live.frequencies_mhz.iter().copied().fold(0.0, f32::max);
                let average = live.frequencies_mhz.iter().sum::<f32>() / live.frequencies_mhz.len().max(1) as f32;
                let text = t!("cpu-frequency", average = format!("{:.2}", average / 1000.0), max = format!("{:.2}", max / 1000.0));
                ui.text(text).text_sm().muted().selectable();
            });
        });
        let nodes = self.filtered(scan, Page::Processor);
        let (caches, processors): (Vec<&Node>, Vec<&Node>) = nodes.into_iter().partition(|n| n.is_cache());
        if processors.is_empty() && caches.is_empty() {
            empty_state(ui, Page::Processor.icon());
        }
        ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
            for cpu in &processors {
                ui.key(cpu.idx, |ui| device_card(ui, cpu, false, |_| {}));
            }
            if !caches.is_empty() {
                cache_table(ui, &caches);
            }
        });
        if let Some(cpu) = scan.root.flatten().into_iter().find(|n| n.class == Class::Processor && !n.caps.is_empty())
            && flag_groups(ui, cpu, self.query.trim())
        {
            self.settings.expert = true;
            self.save_settings(ui);
        }
    }

    pub(super) fn memory(&self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes = scan.root.flatten();
        let system = nodes.iter().find(|n| n.class == Class::Memory && n.id == "memory");
        let banks: Vec<&&Node> = nodes.iter().filter(|n| n.is_bank()).collect();
        let populated: Vec<&&&Node> = banks.iter().filter(|b| b.size.is_some()).collect();
        let live = &self.live;

        ui.fit_grid(145.0).w_fill().gap(16).children(|ui| {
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
            let bank_refs: Vec<&Node> = banks.iter().map(|b| **b).collect();
            if let Some(channels) = insights::memory_channels(&bank_refs) {
                stat_tile(ui, i18n::text("memory-channels"), i18n::text(insights::channel_key(channels)), theme::MEMORY);
            }
        });
        let bank_refs: Vec<&Node> = banks.iter().map(|b| **b).collect();
        if let Some(speed) = insights::memory_speed(&bank_refs).filter(insights::MemorySpeed::below_rated) {
            ui.alert(t!("memory-below-rated", configured = speed.configured, rated = speed.rated))
                .title(t!("memory-below-rated.title"))
                .warning();
        }
        if insights::memory_channels(&bank_refs) == Some(1) && populated.len() > 1 {
            ui.alert(t!("memory-single-channel")).title(t!("memory-single-channel.title"));
        }

        if !banks.is_empty() {
            ui.card().children(|ui| {
                ui.heading(t!("memory-modules")).selectable();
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

        ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
            let slices = [
                Slice::new(i18n::text("memory-used"), live.memory_used, theme::MEMORY),
                Slice::new(i18n::text("memory-cache"), live.memory_cache(), theme::CPU),
                Slice::new(i18n::text("memory-free"), live.memory_free, theme::INTERCONNECT),
            ];
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("memory-composition"),
                    icon: IconName::Layers,
                    color: theme::MEMORY,
                    slices: &slices,
                    center: format!("{:.0}%", live.memory_fraction() * 100.0),
                    caption: i18n::text("chart-in-use"),
                    format: &|v| format::bytes(v),
                    interactive: false,
                },
            );
            ui.card().children(|ui| {
                ui.heading(t!("chart-memory")).selectable();
                usage_row(ui, &i18n::text("gauge-ram"), live.memory_used, live.memory_total, theme::MEMORY);
                usage_row(ui, &i18n::text("memory-swap"), live.swap_used, live.swap_total, theme::SYSTEM);
                sparkline(ui, &[Series { values: &live.memory_history, color: theme::MEMORY }], HISTORY, Some(1.0), 90.0);
            });
        });
        let cards: Vec<&Node> = self
            .filtered(scan, Page::Memory)
            .into_iter()
            .filter(|n| n.size.is_some() && (super::cards::expert() || !self.query.is_empty() || !n.is_bank() && n.id != "memory"))
            .collect();
        if !cards.is_empty() || !self.query.is_empty() {
            device_grid(ui, &cards, Page::Memory.icon());
        }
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
                        ui.heading(t!("gpu-temperature")).selectable();
                        ui.text(t!("gpu-temperature.detail")).muted().text_sm().selectable();
                    });
                });
            });
        }
        let nodes = self.filtered(scan, Page::Graphics);
        if nodes.is_empty() {
            empty_state(ui, Page::Graphics.icon());
            return;
        }
        let gpus: Vec<&Node> = nodes.iter().copied().filter(|n| n.class == Class::Display).collect();
        let monitors: Vec<&Node> = nodes.into_iter().filter(|n| n.class == Class::Monitor).collect();
        if !gpus.is_empty() {
            group_header(ui, IconName::Cpu, theme::GRAPHICS, t!("graphics-gpus"), gpus.len());
            ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
                for gpu in &gpus {
                    let slot = gpu.businfo.as_deref().and_then(|b| b.strip_prefix("pci@")).unwrap_or_default();
                    let stats = self.live.gpus.iter().find(|g| g.slot == slot);
                    let chip = self.live.chips.iter().find(|c| c.kind == ChipKind::Graphics && c.device.as_deref() == Some(slot));
                    let history = self.live.gpu_history.get(slot);
                    ui.key(gpu.idx, |ui| device_card(ui, gpu, false, |ui| gpu_live(ui, stats, chip, history)));
                }
            });
        }
        if !monitors.is_empty() {
            group_header(ui, IconName::Monitor, theme::GRAPHICS, t!("graphics-monitors"), monitors.len());
            device_grid(ui, &monitors, IconName::Monitor);
        }
    }

    pub(super) fn storage(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let nodes = self.filtered(scan, Page::Storage);
        let disks: Vec<&Node> = nodes.iter().copied().filter(|n| n.class == Class::Disk).collect();
        if disks.is_empty() && nodes.is_empty() {
            empty_state(ui, Page::Storage.icon());
            return;
        }
        if !disks.is_empty() {
            self.storage_summary(ui, &disks);
            if self.query.trim().is_empty() {
                self.storage_usage(ui);
            }
            let mut wants_health = false;
            for (kind, members) in group_by(disks.iter().copied(), DiskKind::of) {
                group_header(ui, kind.icon(), theme::STORAGE, i18n::text(kind.id()), members.len());
                ui.fit_grid(520.0).w_fill().gap(16).children(|ui| {
                    for disk in members {
                        let controller = find_parent(&scan.root, disk.idx).filter(|p| p.class == Class::Storage);
                        wants_health |= ui.key(disk.idx, |ui| self.disk_card(ui, disk, controller));
                    }
                });
            }
            if wants_health {
                self.start_health(ui);
            }
        }
        let controllers: Vec<&Node> = nodes.into_iter().filter(|n| n.class == Class::Storage).collect();
        if !controllers.is_empty() {
            group_header(ui, IconName::Database, theme::STORAGE, t!("storage-controllers"), controllers.len());
            device_grid(ui, &controllers, Page::Storage.icon());
        }
    }

    fn storage_summary(&self, ui: &mut Ui<'_>, disks: &[&Node]) {
        let filesystems = filesystem_slices(disks);
        let capacity: f64 = disks.iter().filter_map(|d| d.size).sum();
        let mut seen = Vec::new();
        let (mut used, mut size) = (0.0, 0.0);
        for disk in &self.live.disks {
            if !seen.contains(&&disk.source) {
                seen.push(&disk.source);
                used += disk.used;
                size += disk.size;
            }
        }
        let space = [
            Slice::new(i18n::text("storage-used"), used, theme::STORAGE),
            Slice::new(i18n::text("storage-free"), (size - used).max(0.0), theme::INTERCONNECT),
        ];
        ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("storage-by-filesystem"),
                    icon: IconName::HardDrive,
                    color: theme::STORAGE,
                    slices: &filesystems,
                    center: format::bytes(capacity),
                    caption: i18n::text("storage-total"),
                    format: &|v| format::bytes(v),
                    interactive: false,
                },
            );
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("storage-space"),
                    icon: IconName::FolderOpen,
                    color: theme::STORAGE,
                    slices: &space,
                    center: super::charts::percent(used, size),
                    caption: i18n::text("chart-in-use"),
                    format: &|v| format::bytes(v),
                    interactive: false,
                },
            );
        });
    }

    fn disk_card(&self, ui: &mut Ui<'_>, disk: &Node, controller: Option<&Node>) -> bool {
        let size = disk.size.unwrap_or(0.0);
        let volumes: Vec<&Node> = disk.children.iter().filter(|c| c.class == Class::Volume).collect();
        let device = disk.logicalname.first().map(String::as_str).unwrap_or_default();
        let io = self.live.disk_io.iter().find(|d| device.strip_prefix("/dev/").unwrap_or(device) == d.name);
        let drive = nvme::drive_of(device)
            .filter(|d| self.health.contains_key(d) || (crate::platform::privileged_reads() && (d.starts_with("nvme") || scan::is_ata(d))));
        let mut wants_health = false;
        ui.card().children(|ui| {
            ui.row().w_fill().gap(14).items_center().children(|ui| {
                icon_chip(ui, class_icon(Class::Disk), theme::STORAGE, 20.0);
                ui.column().w_fill().gap(2).children(|ui| {
                    let title = disk.product.as_deref().or(controller.and_then(|c| c.product.as_deref())).unwrap_or(disk.title());
                    ui.text(title).font_semibold().truncate().w_fill().selectable();
                    let mut detail = vec![disk.logicalname.first().cloned().unwrap_or_default()];
                    detail.extend(disk.description.as_deref().map(i18n::description));
                    detail.extend(disk.config("media").map(i18n::value));
                    ui.text(detail.join(" · ")).text_sm().muted().truncate().w_fill().selectable();
                });
                ui.text(format::bytes(size)).font_bold().text_color(theme::STORAGE).selectable();
            });
            if let Some(io) = io {
                ui.row().w_fill().gap(16).items_center().children(|ui| {
                    dot(ui, theme::DOWNLOAD);
                    ui.text(t!("activity-read", rate = format::rate(io.read_rate))).text_sm().font_medium().selectable();
                    dot(ui, theme::UPLOAD);
                    ui.text(t!("activity-write", rate = format::rate(io.write_rate))).text_sm().font_medium().selectable();
                });
            }
            if let Some(name) = &drive {
                match self.health.get(name) {
                    Some(health) => health_block(ui, health),
                    None => wants_health = self.health_prompt(ui),
                }
            }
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
        wants_health
    }

    fn health_prompt(&self, ui: &mut Ui<'_>) -> bool {
        let mut clicked = false;
        ui.row().w_fill().gap(10).items_center().p(10).rounded(8).bg(theme::STORAGE.alpha(0.06)).children(|ui| {
            ui.icon(IconName::Shield).size(16).text_color(theme::STORAGE);
            let message = if self.health_checked { "health-unavailable" } else { "health-prompt" };
            ui.text(t!(message)).text_sm().muted().w_fill().selectable();
            let pending = self.health_pending.is_some();
            let button = ui.button(t!("health-read")).icon(IconName::Key).small().outline().loading(pending).disabled(pending);
            clicked = button.tooltip(t!("health-read.tooltip")).clicked();
        });
        clicked
    }

    fn volume_row(&self, ui: &mut Ui<'_>, volume: &Node) {
        let device = volume.logicalname.first().cloned().unwrap_or_default();
        let filesystem = volume.config("filesystem");
        ui.column().w_fill().gap(6).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                dot(ui, filesystem_color(filesystem));
                ui.text(&device).font_medium().mono().text_sm().selectable();
                ui.text(volume.description.as_deref().map(i18n::description).unwrap_or_default())
                    .text_sm()
                    .muted()
                    .truncate()
                    .w_fill()
                    .selectable();
                if let Some(label) = volume.config("label") {
                    ui.badge(label);
                }
                ui.text(volume.size.map(format::bytes).unwrap_or_default()).text_sm().mono().selectable();
            });
            if let Some(mount) = volume.config("mountpoint") {
                let usage = self.live.disks.iter().find(|d| d.source == device);
                let muted = ui.theme().muted_foreground;
                ui.row().w_fill().gap(8).items_center().pl(18).children(|ui| {
                    ui.icon(IconName::FolderOpen).size(13).text_color(muted);
                    ui.text(mount_summary(mount)).text_sm().muted().truncate().w_fill().selectable();
                    if let Some(usage) = usage {
                        let free = format::bytes(usage.size - usage.used);
                        ui.text(t!("volume-free", free = free)).text_sm().muted().selectable();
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
        let connected = adapters.iter().filter(|a| a.config("link") == Some("yes")).count();
        let addresses: usize = adapters.iter().filter_map(|a| a.config("ip")).map(|ip| ip.split(", ").count()).sum();
        let (down, up) = adapters
            .iter()
            .filter_map(|a| a.logicalname.iter().find_map(|name| self.live.traffic.get(name)))
            .fold((0.0, 0.0), |(d, u), t| (d + t.rx_rate, u + t.tx_rate));
        ui.fit_grid(180.0).w_fill().gap(16).children(|ui| {
            stat_tile(ui, i18n::text("net-adapters"), adapters.len().to_string(), theme::NETWORK);
            stat_tile(ui, i18n::text("net-connected"), format!("{connected} / {}", adapters.len()), theme::NETWORK);
            stat_tile(ui, i18n::text("net-addresses"), addresses.to_string(), theme::NETWORK);
            stat_tile(ui, i18n::text("net-download"), format::rate(down), theme::DOWNLOAD);
            stat_tile(ui, i18n::text("net-upload"), format::rate(up), theme::UPLOAD);
        });
        for (kind, members) in group_by(adapters.iter().copied(), NetworkKind::of) {
            group_header(ui, kind.icon(), theme::NETWORK, i18n::text(kind.id()), members.len());
            self.adapter_grid(ui, &members);
        }
    }

    fn adapter_grid(&self, ui: &mut Ui<'_>, adapters: &[&Node]) {
        ui.fit_grid(460.0).w_fill().gap(16).children(|ui| {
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
                                ui.text(t!("traffic-down", rate = format::rate(traffic.rx_rate))).text_sm().font_medium().selectable();
                                dot(ui, theme::UPLOAD);
                                ui.text(t!("traffic-up", rate = format::rate(traffic.tx_rate))).text_sm().font_medium().selectable();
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
        let height = (ui.window_size().1 - DEVICES_CHROME).max(MIN_PANEL_HEIGHT);
        let wide = ui.side_by_side();
        let (panel_height, detail_width, tree_width) = if wide {
            (height, Sizing::from(DETAIL_WIDTH), Sizing::from(TREE_WIDTH))
        } else {
            (MIN_PANEL_HEIGHT, Sizing::FILL, Sizing::FILL)
        };
        let style = if wide { Style::row().items_start() } else { Style::column() };
        ui.container(style.w_fill().gap(20)).children(|ui| match self.settings.device_view {
            DeviceView::Map => {
                if wide {
                    ui.scroll().w_fill().h(height).children(|ui| {
                        ui.column().w_fill().pr(10).children(|ui| {
                            device_map(
                                ui,
                                MapView { root: &scan.root, query: &self.query, show_bridges: self.show_bridges, root_header: true },
                                &mut self.map,
                                &mut self.selected,
                            );
                        });
                    });
                    self.detail_panel(ui, scan, detail_width, height);
                } else {
                    if self.selected.is_some() {
                        self.detail_panel(ui, scan, detail_width, panel_height);
                    }
                    device_map(
                        ui,
                        MapView { root: &scan.root, query: &self.query, show_bridges: self.show_bridges, root_header: true },
                        &mut self.map,
                        &mut self.selected,
                    );
                }
            }
            DeviceView::Categories => {
                if wide {
                    ui.scroll().w_fill().h(height).children(|ui| {
                        ui.column().w_fill().gap(16).pr(10).children(|ui| self.device_categories(ui, scan));
                    });
                    self.detail_panel(ui, scan, detail_width, height);
                } else {
                    if self.selected.is_some() {
                        self.detail_panel(ui, scan, detail_width, panel_height);
                    }
                    ui.column().w_fill().gap(16).children(|ui| self.device_categories(ui, scan));
                }
            }
            DeviceView::Tree => {
                self.device_tree(ui, scan, tree_width, panel_height);
                self.detail_panel(ui, scan, Sizing::FILL, panel_height);
            }
        });
    }

    fn devices_toolbar(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let narrow = layout::narrow_window(ui);
        ui.container(Style::row().flex_wrap().w_fill().gap(12).items_center()).children(|ui| {
            let mut view = Some(self.settings.device_view);
            let changed = ui.toggle_group(&mut view).children(|group| {
                group.item(DeviceView::Tree, t!("view-tree")).icon(IconName::ListTree);
                group.item(DeviceView::Map, t!("view-map")).icon(IconName::Diagram);
                group.item(DeviceView::Categories, t!("view-categories")).icon(IconName::Modules);
            });
            if changed && let Some(view) = view {
                self.settings.device_view = view;
                self.save_settings(ui);
            }
            ui.checkbox(&mut self.show_bridges, t!("tree-show-bridges"));
            if self.settings.device_view != DeviceView::Map {
                return;
            }
            if !narrow {
                ui.spacer();
                ui.text(t!("map-hint")).text_sm().muted().selectable();
            }
            if ui.button(t!("map-expand-all")).icon(IconName::ExpandAll).outline().icon_only().tooltip(t!("map-expand-all")).clicked() {
                self.map.expand_all();
            }
            if ui.button(t!("map-collapse-all")).icon(IconName::CollapseAll).outline().icon_only().tooltip(t!("map-collapse-all")).clicked()
            {
                self.map.collapse_all(&scan.root, self.show_bridges);
            }
        });
    }

    fn detail_panel(&self, ui: &mut Ui<'_>, scan: &Scan, width: Sizing, height: f32) {
        ui.key(("detail", self.selected), |ui| {
            ui.scroll().w(width).h(height).children(|ui| {
                ui.column().w_fill().gap(16).pr(10).children(|ui| self.device_detail(ui, scan));
            });
        });
    }

    fn device_tree(&mut self, ui: &mut Ui<'_>, scan: &Scan, width: Sizing, height: f32) {
        let t = ui.theme();
        let query = self.query.trim().to_string();
        let show_bridges = self.show_bridges;
        let panel = Style::column().w(width).h(height).p(8).rounded(t.radius_lg).bg(t.surface).border(1, t.border);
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

fn gpu_live(ui: &mut Ui<'_>, stats: Option<&Gpu>, chip: Option<&Chip>, history: Option<&Vec<f32>>) {
    let reading = |kind: Kind| chip.and_then(|c| c.readings.iter().filter(|r| r.kind == kind).max_by(|a, b| a.value.total_cmp(&b.value)));
    let mut items: Vec<(String, String)> = Vec::new();
    if let Some(busy) = stats.and_then(|s| s.busy) {
        items.push((i18n::text("gpu-load"), format!("{:.0}%", busy * 100.0)));
    }
    if let Some(stats) = stats
        && let (Some(used), Some(total)) = (stats.vram_used, stats.vram_total)
    {
        items.push((i18n::text("gpu-vram"), format::fraction_bytes(used, total)));
    }
    if let Some(mhz) = stats.and_then(|s| s.core_mhz) {
        items.push((i18n::text("gpu-core-clock"), format!("{mhz:.0} MHz")));
    }
    if let Some(mhz) = stats.and_then(|s| s.memory_mhz) {
        items.push((i18n::text("gpu-memory-clock"), format!("{mhz:.0} MHz")));
    }
    if let Some(power) = reading(Kind::Power).map(|r| r.value).or(stats.and_then(|s| s.power)) {
        items.push((i18n::text("gpu-power"), format!("{power:.0} W")));
    }
    if let Some(temperature) = reading(Kind::Temperature).map(|r| r.value).or(stats.and_then(|s| s.temperature)) {
        items.push((i18n::text("gpu-temperature-short"), format!("{temperature:.0} °C")));
    }
    if let Some(fan) = reading(Kind::Fan) {
        items.push((i18n::text("gpu-fan"), format!("{:.0} RPM", fan.value)));
    }
    if items.is_empty() {
        return;
    }
    ui.column().w_fill().gap(8).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            dot(ui, theme::GRAPHICS);
            ui.text(t!("gpu-live")).text_sm().font_medium().selectable();
        });
        mini_stats(ui, items, theme::GRAPHICS);
        if let Some(history) = history.filter(|h| h.len() > 1) {
            sparkline(ui, &[Series { values: history, color: theme::GRAPHICS }], HISTORY, Some(1.0), 60.0);
        }
    });
}

fn health_block(ui: &mut Ui<'_>, health: &Health) {
    let (status, color, icon) = match health.status() {
        Status::Good => ("health-good", theme::COOL, IconName::ShieldCheck),
        Status::Worn => ("health-worn", theme::WARM, IconName::Warning),
        Status::Failing => ("health-failing", theme::HOT, IconName::Error),
    };
    ui.column().w_fill().gap(10).p(12).rounded(8).bg(color.alpha(0.07)).border(1, color.alpha(0.3)).children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            ui.icon(icon).size(18).text_color(color);
            ui.text(t!("health-title")).font_semibold().w_fill().selectable();
            let badge = ui.badge(i18n::text(status));
            match health.status() {
                Status::Good => drop(badge.success()),
                Status::Worn => drop(badge.warning()),
                Status::Failing => drop(badge.danger()),
            }
        });
        if let Some(life) = health.life_left() {
            ui.row().w_fill().justify_between().children(|ui| {
                ui.text(t!("health-life")).text_sm().muted().selectable();
                ui.text(format!("{:.0}%", life * 100.0)).text_sm().font_semibold().selectable();
            });
            bar(ui, "health-life", life, color);
        }
        let mut items = Vec::new();
        if let Some(celsius) = health.temperature {
            items.push((i18n::text("health-temperature"), format!("{celsius:.0} °C")));
        }
        items.push((i18n::text("health-hours"), format::duration_hours(health.power_on_hours)));
        if health.written_bytes > 0.0 {
            items.push((i18n::text("health-written"), format::bytes(health.written_bytes)));
        }
        if health.read_bytes > 0.0 {
            items.push((i18n::text("health-read"), format::bytes(health.read_bytes)));
        }
        items.push((i18n::text("health-cycles"), health.power_cycles.to_string()));
        items.push((i18n::text("health-unsafe"), health.unsafe_shutdowns.to_string()));
        items.push((i18n::text("health-errors"), health.media_errors.to_string()));
        if let Some(reallocated) = health.reallocated {
            items.push((i18n::text("health-reallocated"), reallocated.to_string()));
        }
        if let Some(spare) = health.spare {
            items.push((i18n::text("health-spare"), format!("{spare}%")));
        }
        mini_stats(ui, items, color);
    });
}

fn flag_groups(ui: &mut Ui<'_>, cpu: &Node, query: &str) -> bool {
    let expert = super::cards::expert() || !query.is_empty();
    let mut show_all = false;
    let query = query.to_lowercase();
    let matching = cpu.caps.iter().filter(|(key, description)| {
        query.is_empty() || key.to_lowercase().contains(&query) || description.to_lowercase().contains(&query)
    });
    let mut groups: Vec<(FlagGroup, Vec<&(String, String)>)> = FlagGroup::ALL.iter().map(|g| (*g, Vec::new())).collect();
    for flag in matching {
        let group = FlagGroup::of(&flag.0);
        if let Some((_, members)) = groups.iter_mut().find(|(g, _)| *g == group) {
            members.push(flag);
        }
    }
    groups.retain(|(_, members)| !members.is_empty());
    if groups.is_empty() {
        return false;
    }
    for (_, members) in &mut groups {
        flags::sort(members);
    }
    let names: Vec<&str> = cpu.caps.iter().map(|(key, _)| key.as_str()).collect();
    let total: usize = groups.iter().map(|(_, m)| m.len()).sum();
    let slices: Vec<Slice> = groups.iter().map(|(g, m)| Slice::new(i18n::text(g.id()), m.len() as f64, g.color())).collect();
    section_title(ui, t!("flags-title"));
    ui.fit_grid(420.0).w_fill().gap(16).children(|ui| {
        essentials(ui, &names);
        breakdown(
            ui,
            Breakdown {
                title: i18n::text("flags-overview"),
                icon: IconName::Modules,
                color: theme::CPU,
                slices: &slices,
                center: total.to_string(),
                caption: i18n::text("flags-caption"),
                format: &count,
                interactive: false,
            },
        );
    });
    ui.card().children(|ui| {
        if !expert {
            ui.fit_grid(330.0).w_fill().gap(10).children(|ui| {
                for (group, members) in &groups {
                    ui.row().w_fill().gap(10).items_start().p(10).rounded(8).bg(group.color().alpha(0.06)).children(|ui| {
                        icon_chip(ui, group.icon(), group.color(), 14.0);
                        ui.column().w_fill().gap(2).children(|ui| {
                            ui.row().w_fill().gap(6).items_center().children(|ui| {
                                ui.text(i18n::text(group.id())).font_semibold().w_fill().selectable();
                                ui.badge(members.len().to_string());
                            });
                            ui.text(i18n::text(&format!("{}.description", group.id()))).text_sm().muted().selectable();
                            if *group == FlagGroup::Vector
                                && let Some(best) = flags::best_vector(&names)
                            {
                                ui.text(t!("flags-best", name = best)).text_sm().font_medium().text_color(group.color()).selectable();
                            }
                        });
                    });
                }
            });
        }
        for (i, (group, members)) in groups.iter().enumerate().filter(|_| expert) {
            if i > 0 {
                ui.separator();
            }
            ui.column().w_fill().gap(10).py(4).children(|ui| {
                ui.row().w_fill().gap(10).items_center().children(|ui| {
                    icon_chip(ui, group.icon(), group.color(), 14.0);
                    ui.column().w_fill().gap(1).children(|ui| {
                        ui.text(i18n::text(group.id())).font_semibold().selectable();
                        ui.text(i18n::text(&format!("{}.description", group.id()))).text_sm().muted().selectable();
                    });
                    ui.badge(members.len().to_string());
                });
                if *group == FlagGroup::Vector {
                    for family in Family::ALL {
                        let family_members: Vec<&&(String, String)> = members.iter().filter(|(k, _)| Family::of(k) == family).collect();
                        if family_members.is_empty() {
                            continue;
                        }
                        ui.row().w_fill().gap(12).items_start().children(|ui| {
                            ui.text(i18n::text(family.id())).text_sm().font_medium().text_color(group.color()).w(FAMILY_WIDTH).selectable();
                            ui.flow().w_fill().gap(6).children(|ui| {
                                for flag in family_members {
                                    flag_badge(ui, flag, family);
                                }
                            });
                        });
                    }
                } else {
                    ui.flow().w_fill().gap(6).children(|ui| {
                        for flag in members {
                            flag_badge(ui, flag, Family::of(&flag.0));
                        }
                    });
                }
            });
        }
        if !expert {
            ui.separator();
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                ui.text(t!("flags-simple-hint")).text_sm().muted().w_fill().selectable();
                show_all = ui.button(t!("flags-show-all")).small().outline().clicked();
            });
        }
    });
    show_all
}

fn mount_summary(mounts: &str) -> String {
    let list: Vec<&str> = mounts.split(", ").filter(|m| !m.is_empty()).collect();
    match list.iter().min_by_key(|m| (m.len(), **m)) {
        Some(main) if list.len() > 1 => format!("{main}  +{}", list.len() - 1),
        Some(main) => (*main).to_string(),
        None => String::new(),
    }
}

fn flag_badge(ui: &mut Ui<'_>, (key, description): &(String, String), family: Family) {
    let tooltip = if description.is_empty() || description == key { key.clone() } else { format!("{key} — {description}") };
    ui.badge(flags::label(key, family)).tooltip(tooltip);
}

fn essentials(ui: &mut Ui<'_>, names: &[&str]) {
    ui.card().children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            icon_chip(ui, IconName::Check, theme::CPU, 14.0);
            ui.heading(t!("flags-essentials")).selectable();
        });
        if let Some(level) = flags::x86_level(names) {
            ui.row().w_fill().gap(14).items_center().children(|ui| {
                ui.column().px(14).py(10).rounded(8).bg(theme::CPU.alpha(0.12)).children(|ui| {
                    ui.text(format!("x86-64-v{level}")).font_bold().text_size(20).text_color(theme::CPU).selectable();
                });
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(t!("flags-level")).font_semibold().selectable();
                    ui.text(t!("flags-level.detail")).text_sm().muted().selectable();
                });
            });
        }
        ui.fit_grid(200.0).w_fill().gap(8).children(|ui| {
            for feature in flags::essentials(names) {
                let color = if feature.present { theme::STORAGE } else { ui.theme().muted_foreground };
                ui.row().w_fill().gap(8).items_start().px(10).py(8).rounded(8).bg(color.alpha(0.1)).children(|ui| {
                    ui.icon(if feature.present { IconName::Check } else { IconName::Close }).size(14).text_color(color);
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.text(feature.label).text_sm().font_semibold().text_color(color).selectable();
                        ui.text(i18n::text(feature.id)).text_sm().muted().selectable();
                    });
                });
            }
        });
    });
}

fn cache_table(ui: &mut Ui<'_>, caches: &[&Node]) {
    ui.card().children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            icon_chip(ui, IconName::Layers, theme::MEMORY, 14.0);
            ui.heading(t!("cache-title")).selectable();
        });
        let columns = [("cache-total", None), ("cache-layout", Some("per_instance")), ("cache-ways", Some("ways"))];
        let muted = ui.theme().muted_foreground;
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(t!("cache-level")).text_sm().muted().w(CACHE_NAME).selectable();
            for (column, help) in columns {
                ui.row().w_fill().gap(5).items_center().children(|ui| {
                    ui.text(i18n::text(column)).text_sm().muted().truncate().selectable();
                    if let Some(help) = help.and_then(i18n::config_help) {
                        ui.icon(IconName::Info).size(12).text_color(muted.alpha(0.7)).tooltip(help);
                    }
                });
            }
        });
        for cache in caches {
            ui.separator();
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                let name = cache.description.as_deref().map(i18n::description).unwrap_or_else(|| cache.id.clone());
                ui.text(name).text_sm().font_medium().w(CACHE_NAME).selectable();
                ui.text(cache.size.map(format::bytes).unwrap_or_default())
                    .text_sm()
                    .font_semibold()
                    .text_color(theme::MEMORY)
                    .w_fill()
                    .selectable();
                let layout = match (cache.config("instances"), cache.config("per_instance")) {
                    (Some(count), Some(each)) => format!("{count} × {each}"),
                    (None, Some(each)) => each.to_string(),
                    _ => "—".to_string(),
                };
                ui.text(layout).text_sm().w_fill().selectable();
                ui.text(cache.config("ways").unwrap_or("—")).text_sm().w_fill().selectable();
            });
        }
    });
}

fn filesystem_slices(disks: &[&Node]) -> Vec<Slice> {
    let mut totals: Vec<(Option<String>, f64)> = Vec::new();
    let mut unallocated = 0.0;
    for disk in disks {
        let size = disk.size.unwrap_or(0.0);
        let mut allocated = 0.0;
        for volume in disk.children.iter().filter(|c| c.class == Class::Volume) {
            let bytes = volume.size.unwrap_or(0.0);
            allocated += bytes;
            let filesystem = volume.config("filesystem").map(str::to_string);
            match totals.iter_mut().find(|(f, _)| *f == filesystem) {
                Some(entry) => entry.1 += bytes,
                None => totals.push((filesystem, bytes)),
            }
        }
        unallocated += (size - allocated).max(0.0);
    }
    totals.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut slices: Vec<Slice> = totals
        .into_iter()
        .map(|(filesystem, bytes)| {
            let color = filesystem_color(filesystem.as_deref());
            Slice::new(filesystem.unwrap_or_else(|| i18n::text("storage-unknown-fs")), bytes, color)
        })
        .collect();
    if unallocated > disks.iter().filter_map(|d| d.size).sum::<f64>() * 0.001 {
        slices.push(Slice::new(i18n::text("storage-unallocated"), unallocated, theme::INTERCONNECT));
    }
    slices
}

fn usage_row(ui: &mut Ui<'_>, name: &str, used: f64, total: f64, color: cpui::Color) {
    ui.column().w_fill().gap(6).children(|ui| {
        ui.row().w_fill().justify_between().children(|ui| {
            ui.text(name).font_medium().selectable();
            ui.text(format!("{} / {}", format::bytes(used), format::bytes(total))).text_sm().mono().muted().selectable();
        });
        bar(ui, name, (used / total.max(1.0)) as f32, color);
    });
}

fn tree_label(node: &Node) -> String {
    super::cards::node_name(node)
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

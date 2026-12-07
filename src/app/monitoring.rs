use std::collections::HashMap;

use cpui::{Color, IconName, Ui, t};

use super::HwApp;
use super::cards::{empty_state, section_title, stat_tile, temperature_color};
use super::charts::{Breakdown, Slice, breakdown, group_header};
use super::layout::Responsive;
use super::page::Page;
use super::theme;
use super::widgets::{Series, bar, dot, icon_chip, ring, sparkline};
use crate::format;
use crate::i18n;
use crate::live::{DiskIo, HISTORY, LONG_HISTORY};
use crate::model::{Class, Node};
use crate::monitor::{Battery, Chip, ChipKind, Kind, Process, Reading};
use crate::scan::Scan;

const PALETTE: [Color; 8] =
    [theme::CPU, theme::GRAPHICS, theme::STORAGE, theme::AUDIO, theme::MEMORY, theme::NETWORK, theme::POWER, theme::PERIPHERAL];
const TOP_PROCESSES: usize = 8;
const CHART_SLICES: usize = 7;

pub fn reading_value(reading: &Reading) -> String {
    match reading.kind {
        Kind::Temperature => format!("{:.1} °C", reading.value),
        Kind::Fan => format!("{:.0} RPM", reading.value),
        Kind::Voltage => format!("{:.3} V", reading.value),
        Kind::Power => format!("{:.1} W", reading.value),
        Kind::Current => format!("{:.2} A", reading.value),
    }
}

pub fn pin_key(chip: &Chip, reading: &Reading) -> String {
    let channel = reading.key.rsplit_once('/').map_or(reading.key.as_str(), |(_, c)| c);
    format!("{}@{}/{channel}", chip.name, chip.device.as_deref().unwrap_or_default())
}

pub fn find_pinned<'c>(chips: &'c [Chip], key: &str) -> Option<(&'c Chip, &'c Reading)> {
    chips.iter().find_map(|chip| chip.readings.iter().find(|r| pin_key(chip, r) == key).map(|r| (chip, r)))
}

pub fn chip_style(kind: ChipKind) -> (&'static str, IconName, Color) {
    match kind {
        ChipKind::Processor => ("sensor-processor", IconName::Cpu, theme::CPU),
        ChipKind::Graphics => ("sensor-graphics", IconName::Monitor, theme::GRAPHICS),
        ChipKind::Storage => ("sensor-storage", IconName::HardDrive, theme::STORAGE),
        ChipKind::Memory => ("sensor-memory", IconName::Layers, theme::MEMORY),
        ChipKind::Network => ("sensor-network", IconName::Wifi, theme::NETWORK),
        ChipKind::Board => ("sensor-board", IconName::Server, theme::PLATFORM),
        ChipKind::Battery => ("sensor-battery", IconName::Battery, theme::POWER),
        ChipKind::Other => ("sensor-other", IconName::Flame, theme::INTERCONNECT),
    }
}

fn fraction(reading: &Reading) -> Option<f32> {
    let limit = match reading.kind {
        Kind::Temperature => reading.limit.unwrap_or(100.0),
        Kind::Fan | Kind::Power | Kind::Current => reading.limit?,
        Kind::Voltage => return None,
    };
    Some((reading.value / limit).clamp(0.0, 1.0) as f32)
}

fn reading_color(reading: &Reading, fallback: Color) -> Color {
    match reading.kind {
        Kind::Temperature => temperature_color(reading.value as f32, reading.limit.unwrap_or(100.0) as f32),
        _ => fallback,
    }
}

pub struct AppUsage {
    pub name: String,
    pub count: usize,
    pub cpu: f64,
    pub memory: f64,
}

pub fn by_application(processes: &[Process], query: &str) -> Vec<AppUsage> {
    let query = query.to_lowercase();
    let mut apps: HashMap<&str, AppUsage> = HashMap::new();
    for process in processes.iter().filter(|p| query.is_empty() || p.name.to_lowercase().contains(&query)) {
        let entry =
            apps.entry(process.name.as_str()).or_insert_with(|| AppUsage { name: process.name.clone(), count: 0, cpu: 0.0, memory: 0.0 });
        entry.count += 1;
        entry.cpu += process.cpu;
        entry.memory += process.memory;
    }
    let mut apps: Vec<AppUsage> = apps.into_values().collect();
    apps.sort_by(|a, b| b.memory.total_cmp(&a.memory).then_with(|| a.name.cmp(&b.name)));
    apps
}

pub fn top_slices(apps: &[AppUsage], value: impl Fn(&AppUsage) -> f64, rest: f64, others_key: &str) -> Vec<Slice> {
    let mut ranked: Vec<&AppUsage> = apps.iter().filter(|a| value(a) > 0.0).collect();
    ranked.sort_by(|a, b| value(b).total_cmp(&value(a)));
    let mut slices: Vec<Slice> = ranked
        .iter()
        .take(CHART_SLICES)
        .enumerate()
        .map(|(i, a)| Slice::new(a.name.clone(), value(a), PALETTE[i % PALETTE.len()]))
        .collect();
    let others: f64 = ranked.iter().skip(CHART_SLICES).map(|a| value(a)).sum::<f64>() + rest.max(0.0);
    if others > 0.0 {
        slices.push(Slice::new(i18n::text(others_key), others, theme::INTERCONNECT));
    }
    slices
}

fn chip_title(chip: &Chip, root: &Node) -> String {
    let nodes = root.flatten();
    let by_device = chip.device.as_deref().and_then(|device| {
        nodes.iter().find(|n| {
            n.businfo.as_deref().and_then(|b| b.strip_prefix("pci@")) == Some(device)
                || n.logicalname.iter().any(|l| l.trim_start_matches("/dev/") == device)
        })
    });
    let found = match chip.kind {
        ChipKind::Processor => nodes.iter().find(|n| n.class == Class::Processor),
        ChipKind::Board if chip.name != "acpitz" => nodes.iter().find(|n| n.id == "core"),
        _ => by_device.filter(|n| n.class != Class::Bridge && n.class != Class::Generic),
    };
    match found {
        Some(node) => node.display_name(),
        None => i18n::chip_name(&chip.name),
    }
}

impl HwApp {
    pub(super) fn sensors(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let mut toggled = None;
        self.sensors_view(ui, &scan.root, &mut toggled);
        if let Some(key) = toggled {
            self.settings.toggle_pin(&key);
            self.save_settings(ui);
        }
    }

    fn sensors_view(&mut self, ui: &mut Ui<'_>, root: &Node, toggled: &mut Option<String>) {
        let query = self.query.trim().to_lowercase();
        let matches = |chip: &Chip, reading: &Reading| {
            query.is_empty()
                || reading.label.to_lowercase().contains(&query)
                || i18n::sensor_label(&reading.label).to_lowercase().contains(&query)
                || chip.name.to_lowercase().contains(&query)
        };
        let chips: Vec<(&Chip, Vec<&Reading>)> = self
            .live
            .chips
            .iter()
            .map(|c| (c, c.readings.iter().filter(|r| matches(c, r)).collect::<Vec<_>>()))
            .filter(|(_, readings)| !readings.is_empty())
            .collect();
        let batteries: Vec<&Battery> = self
            .live
            .batteries
            .iter()
            .filter(|b| {
                query.is_empty()
                    || b.name.to_lowercase().contains(&query)
                    || b.model.as_deref().unwrap_or_default().to_lowercase().contains(&query)
            })
            .collect();
        if chips.is_empty() && batteries.is_empty() {
            empty_state(ui, Page::Sensors.icon());
            return;
        }

        let all: Vec<&Reading> = chips.iter().flat_map(|(_, r)| r.iter().copied()).collect();
        let hottest = all.iter().filter(|r| r.kind == Kind::Temperature).max_by(|a, b| a.value.total_cmp(&b.value));
        let fans: Vec<&&Reading> = all.iter().filter(|r| r.kind == Kind::Fan).collect();
        let power: f64 = all.iter().filter(|r| r.kind == Kind::Power).map(|r| r.value).sum();
        ui.fit_grid(200.0).w_fill().gap(16).children(|ui| {
            if let Some(hot) = hottest {
                let color = reading_color(hot, theme::HOT);
                stat_tile(
                    ui,
                    t!("sensors-hottest", label = i18n::sensor_label(&hot.label).as_str()).to_string(),
                    reading_value(hot),
                    color,
                );
            }
            stat_tile(ui, i18n::text("sensors-count"), all.len().to_string(), theme::PLATFORM);
            if !fans.is_empty() {
                let spinning = fans.iter().filter(|f| f.value > 0.0).count();
                stat_tile(ui, i18n::text("sensors-fans"), format!("{spinning} / {}", fans.len()), theme::NETWORK);
            }
            if power > 0.0 {
                stat_tile(ui, i18n::text("sensors-power"), format!("{power:.1} W"), theme::POWER);
            }
            if let Some(ac) = self.live.on_ac {
                stat_tile(
                    ui,
                    i18n::text("sensors-ac"),
                    i18n::text(if ac { "sensors-ac-online" } else { "sensors-ac-offline" }),
                    theme::POWER,
                );
            }
        });

        let spans = [(false, i18n::text("sensors-span-short")), (true, i18n::text("sensors-span-long"))];
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            ui.text(t!("sensors-span")).text_sm().muted().selectable();
            ui.tabs(&mut self.long_span, &spans);
            ui.spacer();
            let muted = ui.theme().muted_foreground;
            ui.icon(IconName::Pin).size(14).text_color(muted);
            ui.text(t!("sensors-pin-hint")).text_sm().muted().selectable();
        });

        if !batteries.is_empty() {
            group_header(ui, IconName::Battery, theme::POWER, t!("sensors-batteries"), batteries.len());
            ui.fit_grid(460.0).w_fill().gap(16).children(|ui| {
                for battery in batteries {
                    ui.key(("battery", battery.name.as_str()), |ui| battery_card(ui, battery));
                }
            });
        }

        let groups = super::categories::group_by_key(chips, |(chip, _)| chip.kind);
        for (kind, members) in groups {
            let (key, icon, color) = chip_style(kind);
            group_header(ui, icon, color, i18n::text(key), members.len());
            ui.fit_grid(460.0).w_fill().gap(16).children(|ui| {
                for (chip, readings) in members {
                    let title = chip_title(chip, root);
                    if let Some(key) = ui.key(("chip", chip.id.as_str()), |ui| self.chip_card(ui, chip, &title, &readings, color, icon)) {
                        *toggled = Some(key);
                    }
                }
            });
        }
    }

    fn history_of(&self, key: &str) -> (Vec<f32>, usize) {
        if self.long_span {
            (self.live.long_history.get(key).cloned().unwrap_or_default(), LONG_HISTORY)
        } else {
            (self.live.sensor_history.get(key).cloned().unwrap_or_default(), HISTORY)
        }
    }

    fn chip_card(&self, ui: &mut Ui<'_>, chip: &Chip, title: &str, readings: &[&Reading], color: Color, icon: IconName) -> Option<String> {
        let mut toggled = None;
        let expert = super::cards::expert();
        ui.card().children(|ui| {
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                icon_chip(ui, icon, color, 16.0);
                ui.column().w_fill().gap(1).children(|ui| {
                    ui.text(title).font_semibold().truncate().w_fill().selectable();
                    let parts = if expert {
                        vec![Some(chip.name.as_str()), Some(chip.id.as_str()), chip.device.as_deref()]
                    } else {
                        vec![Some(chip.name.as_str())]
                    };
                    let detail = parts.into_iter().flatten().filter(|p| *p != title).collect::<Vec<_>>().join(" · ");
                    ui.text(detail).text_sm().muted().truncate().w_fill().selectable();
                });
                ui.badge(readings.len().to_string());
            });
            let temperatures: Vec<(usize, &&Reading)> = readings.iter().enumerate().filter(|(_, r)| r.kind == Kind::Temperature).collect();
            if !temperatures.is_empty() {
                let histories: Vec<(Vec<f32>, Color)> =
                    temperatures.iter().map(|(i, r)| (self.history_of(&r.key).0, PALETTE[i % PALETTE.len()])).collect();
                let series: Vec<Series<'_>> = histories.iter().map(|(values, color)| Series { values, color: *color }).collect();
                let peak = temperatures.iter().map(|(_, r)| r.limit.unwrap_or(100.0)).fold(0.0, f64::max).max(60.0);
                let span = if self.long_span { LONG_HISTORY } else { HISTORY };
                sparkline(ui, &series, span, Some(peak as f32), 70.0);
            }
            ui.column().w_fill().gap(10).children(|ui| {
                for (i, reading) in readings.iter().enumerate() {
                    let accent = if reading.kind == Kind::Temperature { PALETTE[i % PALETTE.len()] } else { color };
                    ui.column().w_fill().gap(5).children(|ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            dot(ui, accent);
                            ui.text(i18n::sensor_label(&reading.label))
                                .text_sm()
                                .font_medium()
                                .truncate()
                                .w_fill()
                                .tooltip(&reading.label)
                                .selectable();
                            ui.text(i18n::text(kind_key(reading.kind))).text_sm().muted().selectable();
                            ui.text(reading_value(reading))
                                .text_sm()
                                .mono()
                                .font_semibold()
                                .text_color(reading_color(reading, color))
                                .selectable();
                            let key = pin_key(chip, reading);
                            let pinned = self.settings.pinned.contains(&key);
                            let tip = if pinned { "sensors-unpin" } else { "sensors-pin" };
                            let button = ui.button(t!(tip)).icon(IconName::Pin).icon_only().small();
                            let button = if pinned { button.primary() } else { button.ghost() };
                            if button.tooltip(t!(tip)).clicked() {
                                toggled = Some(key);
                            }
                        });
                        if let Some(share) = fraction(reading) {
                            bar(ui, &reading.key, share, reading_color(reading, color));
                        }
                        if let Some(limit) = reading.limit {
                            let shown = Reading { value: limit, ..(*reading).clone() };
                            ui.text(t!("sensors-limit", value = reading_value(&shown))).text_sm().muted().selectable();
                        }
                    });
                }
            });
        });
        toggled
    }

    pub(super) fn pinned(&mut self, ui: &mut Ui<'_>, root: &Node) {
        if self.settings.pinned.is_empty() {
            return;
        }
        section_title(ui, t!("overview-pinned"));
        let mut unpin = None;
        ui.fit_grid(260.0).w_fill().gap(16).children(|ui| {
            for key in &self.settings.pinned {
                let Some((chip, reading)) = find_pinned(&self.live.chips, key) else {
                    continue;
                };
                let (_, _, color) = chip_style(chip.kind);
                let accent = reading_color(reading, color);
                ui.key(("pinned", key.as_str()), |ui| {
                    ui.card().children(|ui| {
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            dot(ui, accent);
                            ui.column().w_fill().gap(0).children(|ui| {
                                ui.text(i18n::sensor_label(&reading.label)).font_medium().truncate().w_fill().selectable();
                                ui.text(chip_title(chip, root)).text_sm().muted().truncate().w_fill().selectable();
                            });
                            let button = ui.button(t!("sensors-unpin")).icon(IconName::Close).icon_only().small().ghost();
                            if button.tooltip(t!("sensors-unpin")).clicked() {
                                unpin = Some(key.clone());
                            }
                        });
                        ui.text(reading_value(reading)).text_size(24).font_bold().text_color(accent).selectable();
                        let long = self.live.long_history.get(&reading.key).filter(|h| h.len() > 2);
                        let (values, span) = match long {
                            Some(values) => (values.clone(), LONG_HISTORY),
                            None => (self.live.sensor_history.get(&reading.key).cloned().unwrap_or_default(), HISTORY),
                        };
                        let peak = reading.limit.map(|l| l as f32);
                        sparkline(ui, &[Series { values: &values, color: accent }], span, peak, 50.0);
                    });
                });
            }
        });
        if let Some(key) = unpin {
            self.settings.toggle_pin(&key);
            self.save_settings(ui);
        }
    }

    pub(super) fn activity(&self, ui: &mut Ui<'_>, _scan: &Scan) {
        let query = self.query.trim();
        let live = &self.live;
        if live.processes.is_empty() {
            let radius = ui.theme().radius_lg;
            ui.card().children(|ui| {
                ui.row().gap(10).items_center().children(|ui| {
                    ui.spinner();
                    ui.text(t!("activity-collecting")).font_medium().selectable();
                });
                ui.text(t!("activity-collecting.description")).text_sm().muted().selectable();
                for _ in 0..5 {
                    ui.skeleton().w_fill().h(34).rounded(radius);
                }
            });
            return;
        }
        let apps = by_application(&live.processes, query);
        if apps.is_empty() {
            empty_state(ui, Page::Activity.icon());
            return;
        }
        let total_cpu: f64 = apps.iter().map(|a| a.cpu).sum();
        let total_memory: f64 = apps.iter().map(|a| a.memory).sum();
        let idle = if query.is_empty() { 1.0 - total_cpu } else { 0.0 };
        let cpu_slices = top_slices(&apps, |a| a.cpu, idle, "activity-others");
        let memory_slices = top_slices(&apps, |a| a.memory, 0.0, "activity-other-apps");
        let processes: usize = apps.iter().map(|a| a.count).sum();

        ui.fit_grid(200.0).w_fill().gap(16).children(|ui| {
            stat_tile(ui, i18n::text("activity-processes"), processes.to_string(), theme::CONNECTIVITY);
            stat_tile(ui, i18n::text("activity-apps"), apps.len().to_string(), theme::CONNECTIVITY);
            stat_tile(ui, i18n::text("activity-cpu"), format!("{:.0}%", total_cpu * 100.0), theme::CPU);
            stat_tile(ui, i18n::text("activity-memory"), format::bytes(total_memory), theme::MEMORY);
        });
        ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("activity-cpu-chart"),
                    icon: IconName::Cpu,
                    color: theme::CPU,
                    slices: &cpu_slices,
                    center: format!("{:.0}%", total_cpu * 100.0),
                    caption: i18n::text("chart-in-use"),
                    format: &|v| format!("{:.1}%", v * 100.0),
                    interactive: false,
                },
            );
            breakdown(
                ui,
                Breakdown {
                    title: i18n::text("activity-memory-chart"),
                    icon: IconName::Layers,
                    color: theme::MEMORY,
                    slices: &memory_slices,
                    center: format::bytes(total_memory),
                    caption: i18n::text("activity-private"),
                    format: &|v| format::bytes(v),
                    interactive: false,
                },
            );
        });
        ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
            let mut by_cpu: Vec<&AppUsage> = apps.iter().collect();
            by_cpu.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then_with(|| b.memory.total_cmp(&a.memory)));
            top_list(ui, t!("activity-top-cpu"), IconName::Cpu, theme::CPU, &by_cpu, |a| a.cpu, &|v| format!("{:.1}%", v * 100.0));
            let by_memory: Vec<&AppUsage> = apps.iter().collect();
            top_list(ui, t!("activity-top-memory"), IconName::Layers, theme::MEMORY, &by_memory, |a| a.memory, &|v| format::bytes(v));
        });

        if !live.disk_io.is_empty() {
            section_title(ui, t!("activity-disks"));
            ui.fit_grid(440.0).w_fill().gap(16).children(|ui| {
                for io in &live.disk_io {
                    ui.key(("io", io.name.as_str()), |ui| disk_io_card(ui, io));
                }
            });
        }
    }
}

const fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Temperature => "sensor-kind-temperature",
        Kind::Fan => "sensor-kind-fan",
        Kind::Voltage => "sensor-kind-voltage",
        Kind::Power => "sensor-kind-power",
        Kind::Current => "sensor-kind-current",
    }
}

fn battery_card(ui: &mut Ui<'_>, battery: &Battery) {
    ui.card().children(|ui| {
        ui.row().w_fill().gap(20).items_center().children(|ui| {
            let percent = battery.percent.unwrap_or(0.0);
            let color = match battery.percent {
                Some(p) if p < 20.0 => theme::HOT,
                Some(_) => theme::POWER,
                None => theme::INTERCONNECT,
            };
            let label = battery.percent.map_or_else(|| "—".to_string(), |p| format!("{p:.0}%"));
            ring(ui, &format!("battery-{}", battery.name), (percent / 100.0) as f32, label, i18n::text("sensors-charge"), color);
            ui.column().w_fill().gap(4).children(|ui| {
                let title = battery.model.clone().unwrap_or_else(|| battery.name.clone());
                ui.text(title).font_semibold().line_clamp(2).w_fill().selectable();
                if let Some(vendor) = &battery.vendor {
                    ui.text(vendor).text_sm().muted().selectable();
                }
                ui.flow().gap(6).children(|ui| {
                    if let Some(status) = &battery.status {
                        ui.badge(super::cards::sentence_case(i18n::value(status))).icon(IconName::Zap);
                    }
                    if let Some(technology) = &battery.technology {
                        ui.badge(technology);
                    }
                    if !battery.system {
                        ui.badge(t!("sensors-device-battery"));
                    }
                });
            });
        });
        if let Some(health) = battery.health() {
            ui.column().w_fill().gap(6).children(|ui| {
                ui.row().w_fill().justify_between().children(|ui| {
                    ui.text(t!("sensors-health")).text_sm().font_medium().selectable();
                    ui.text(format!("{:.0}%", health * 100.0)).text_sm().font_semibold().selectable();
                });
                let color = if health < 0.6 {
                    theme::HOT
                } else if health < 0.8 {
                    theme::WARM
                } else {
                    theme::COOL
                };
                bar(ui, &format!("health-{}", battery.name), health as f32, color);
            });
        }
        let mut rows: Vec<(String, String)> = Vec::new();
        if let Some(power) = battery.power {
            rows.push((i18n::text("sensors-draw"), format!("{power:.1} W")));
        }
        if let Some(cycles) = battery.cycles {
            rows.push((i18n::text("sensors-cycles"), cycles.to_string()));
        }
        if let Some(now) = battery.energy_now {
            rows.push((i18n::text("sensors-energy"), format!("{now:.1} Wh")));
        }
        if let (Some(full), Some(design)) = (battery.energy_full, battery.energy_design) {
            rows.push((i18n::text("sensors-capacity"), format!("{full:.1} / {design:.1} Wh")));
        }
        for (label, value) in rows {
            ui.row().w_fill().justify_between().children(|ui| {
                ui.text(label).text_sm().muted().selectable();
                ui.text(value).text_sm().mono().selectable();
            });
        }
    });
}

fn top_list(
    ui: &mut Ui<'_>,
    title: impl std::fmt::Display,
    icon: IconName,
    color: Color,
    apps: &[&AppUsage],
    value: impl Fn(&AppUsage) -> f64,
    format: &dyn Fn(f64) -> String,
) {
    let peak = apps.iter().map(|a| value(a)).fold(0.0, f64::max).max(f64::MIN_POSITIVE);
    ui.card().children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            icon_chip(ui, icon, color, 14.0);
            ui.heading(title.to_string()).selectable();
        });
        ui.column().w_fill().gap(9).children(|ui| {
            for (rank, app) in apps.iter().take(TOP_PROCESSES).enumerate() {
                ui.column().w_fill().gap(4).children(|ui| {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(format!("{}", rank + 1)).text_sm().muted().w(18).selectable();
                        ui.text(&app.name).text_sm().font_medium().truncate().w_fill().selectable();
                        if app.count > 1 {
                            ui.badge(format!("×{}", app.count));
                        }
                        ui.text(format(value(app))).text_sm().mono().font_semibold().selectable();
                    });
                    bar(ui, &format!("{title}-{}", app.name), (value(app) / peak) as f32, color);
                });
            }
        });
    });
}

fn disk_io_card(ui: &mut Ui<'_>, io: &DiskIo) {
    ui.card().children(|ui| {
        ui.row().w_fill().gap(12).items_center().children(|ui| {
            icon_chip(ui, IconName::HardDrive, theme::STORAGE, 16.0);
            ui.text(format!("/dev/{}", io.name)).font_semibold().mono().w_fill().selectable();
        });
        ui.row().w_fill().gap(16).items_center().children(|ui| {
            dot(ui, theme::DOWNLOAD);
            ui.text(t!("activity-read", rate = format::rate(io.read_rate))).text_sm().font_medium().selectable();
            dot(ui, theme::UPLOAD);
            ui.text(t!("activity-write", rate = format::rate(io.write_rate))).text_sm().font_medium().selectable();
        });
        let series =
            [Series { values: &io.read_history, color: theme::DOWNLOAD }, Series { values: &io.write_history, color: theme::UPLOAD }];
        sparkline(ui, &series, HISTORY, None, 80.0);
        let totals = t!("activity-totals", read = format::bytes(io.read_total as f64), written = format::bytes(io.written_total as f64));
        ui.text(totals).text_sm().muted().selectable();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(pid: u32, name: &str, cpu: f64, memory: f64) -> Process {
        Process { pid, name: name.into(), cpu, memory }
    }

    #[test]
    fn groups_processes_by_application() {
        let processes = [
            process(1, "firefox", 0.10, 500.0),
            process(2, "firefox", 0.05, 300.0),
            process(3, "bash", 0.0, 10.0),
            process(4, "code", 0.20, 400.0),
        ];
        let apps = by_application(&processes, "");
        assert_eq!(apps.iter().map(|a| (a.name.as_str(), a.count)).collect::<Vec<_>>(), [("firefox", 2), ("code", 1), ("bash", 1)]);
        assert!((apps[0].cpu - 0.15).abs() < 1e-9);
        assert_eq!(apps[0].memory, 800.0);
        assert_eq!(by_application(&processes, "FIRE").len(), 1);
    }

    #[test]
    fn keeps_the_largest_slices_and_groups_the_rest() {
        let processes: Vec<Process> = (0..10).map(|i| process(i, &format!("app{i}"), 0.01 * f64::from(i), 100.0)).collect();
        let apps = by_application(&processes, "");
        let slices = top_slices(&apps, |a| a.cpu, 0.5, "activity-others");
        assert_eq!(slices.len(), CHART_SLICES + 1);
        assert_eq!(slices[0].label, "app9");
        let others = slices.last().expect("others");
        assert!((others.value - (0.01 + 0.02 + 0.5)).abs() < 1e-9);
        assert_eq!(top_slices(&apps, |a| a.cpu, 0.0, "activity-others").len(), CHART_SLICES + 1);
        assert_eq!(top_slices(&[], |a| a.cpu, 0.0, "activity-others").len(), 0);
    }

    #[test]
    fn formats_and_scales_readings() {
        let reading = |kind, value, limit| Reading { key: "k".into(), label: "l".into(), kind, value, limit };
        assert_eq!(reading_value(&reading(Kind::Temperature, 41.25, None)), "41.2 °C");
        assert_eq!(reading_value(&reading(Kind::Fan, 1200.0, None)), "1200 RPM");
        assert_eq!(reading_value(&reading(Kind::Voltage, 0.85, None)), "0.850 V");
        assert_eq!(reading_value(&reading(Kind::Power, 45.0, None)), "45.0 W");
        assert_eq!(reading_value(&reading(Kind::Current, 1.5, None)), "1.50 A");
        assert_eq!(fraction(&reading(Kind::Temperature, 50.0, None)), Some(0.5));
        assert_eq!(fraction(&reading(Kind::Temperature, 50.0, Some(200.0))), Some(0.25));
        assert_eq!(fraction(&reading(Kind::Fan, 1200.0, None)), None);
        assert_eq!(fraction(&reading(Kind::Power, 300.0, Some(200.0))), Some(1.0));
        assert_eq!(fraction(&reading(Kind::Voltage, 1.0, Some(2.0))), None);
    }

    #[test]
    fn pins_readings_by_chip_device_and_channel() {
        let reading = Reading { key: "hwmon4/temp1".into(), label: "Tctl".into(), kind: Kind::Temperature, value: 50.0, limit: None };
        let chip = Chip {
            id: "hwmon4".into(),
            name: "k10temp".into(),
            kind: ChipKind::Processor,
            device: Some("0000:00:18.3".into()),
            readings: vec![reading.clone()],
        };
        let key = pin_key(&chip, &reading);
        assert_eq!(key, "k10temp@0000:00:18.3/temp1");
        let renumbered = Chip { id: "hwmon7".into(), readings: vec![Reading { key: "hwmon7/temp1".into(), ..reading }], ..chip };
        let chips = [renumbered];
        assert_eq!(find_pinned(&chips, &key).map(|(_, r)| r.label.as_str()), Some("Tctl"));
        assert!(find_pinned(&chips, "k10temp@/temp9").is_none());
    }
}

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use cpui::{Color, CursorIcon, IconName, Ui, t};

use super::HwApp;
use super::charts::percent;
use super::layout::Responsive;
use super::theme;
use super::widgets::{Segment, bar, icon_chip, segmented_bar};
use crate::format;
use crate::i18n;
use crate::usage::{self, Item, Kind, Packages, Progress, Report};

const ITEMS_SHOWN: usize = 12;
const PACKAGES_SHOWN: usize = 10;
const WINDOWS_APPS: &str = "windows";
const VIRTUAL: Color = Color::hex(0xb07d48);
const PROGRESS_REFRESH: Duration = Duration::from_millis(250);

pub struct UsageJob {
    progress: Arc<Progress>,
    receiver: Receiver<Option<Report>>,
}

pub const fn kind_color(kind: Kind) -> Color {
    match kind {
        Kind::Apps => theme::CPU,
        Kind::Games => theme::GRAPHICS,
        Kind::Development => theme::NETWORK,
        Kind::Virtual => VIRTUAL,
        Kind::Documents => theme::AUDIO,
        Kind::Downloads => theme::PLATFORM,
        Kind::Desktop => theme::CONNECTIVITY,
        Kind::Pictures => theme::PERIPHERAL,
        Kind::Videos => theme::UPLOAD,
        Kind::Music => theme::POWER,
        Kind::Caches => theme::GOLD,
        Kind::Trash => theme::HOT,
        Kind::Personal => theme::MEMORY,
        Kind::System => theme::STORAGE,
        Kind::Unmeasured => theme::INTERCONNECT,
    }
}

pub const fn kind_icon(kind: Kind) -> IconName {
    match kind {
        Kind::Apps => IconName::Package,
        Kind::Games => IconName::PlaySquare,
        Kind::Development => IconName::Code,
        Kind::Virtual => IconName::Cube,
        Kind::Documents => IconName::FileText,
        Kind::Downloads => IconName::Download,
        Kind::Desktop => IconName::Monitor,
        Kind::Pictures => IconName::Image,
        Kind::Videos => IconName::Film,
        Kind::Music => IconName::Music,
        Kind::Caches => IconName::Archive,
        Kind::Trash => IconName::Trash,
        Kind::Personal => IconName::User,
        Kind::System => IconName::Settings,
        Kind::Unmeasured => IconName::Help,
    }
}

fn bytes(value: u64) -> String {
    format::bytes(value as f64)
}

fn folder_of(path: &Path) -> &Path {
    if path.is_dir() { path } else { path.parent().unwrap_or(path) }
}

impl HwApp {
    pub(super) fn start_usage(&mut self, ui: &mut Ui<'_>) {
        if self.usage_job.is_some() {
            return;
        }
        let progress = Arc::new(Progress::default());
        let (sender, receiver) = channel();
        let waker = ui.waker();
        usage::spawn(Arc::clone(&progress), move |report| {
            let _ = sender.send(report);
            waker.wake();
        });
        self.usage_job = Some(UsageJob { progress, receiver });
    }

    pub(super) fn poll_usage(&mut self, ui: &mut Ui<'_>) {
        let Some(job) = &self.usage_job else {
            return;
        };
        let Ok(result) = job.receiver.try_recv() else {
            ui.request_repaint_after(PROGRESS_REFRESH);
            return;
        };
        let cancelled = job.progress.cancel.load(Ordering::Relaxed);
        self.usage_job = None;
        match result {
            Some(report) => {
                ui.toast(t!("toast-usage-done")).description(t!("usage-summary-short", size = bytes(report.measured()))).success();
                self.usage_kind = None;
                self.usage = Some(report);
            }
            None if cancelled => {}
            None => drop(ui.toast(t!("toast-usage-failed")).danger()),
        }
    }

    pub(super) fn storage_usage(&mut self, ui: &mut Ui<'_>) {
        if !usage::SUPPORTED {
            return;
        }
        if let Some(job) = &self.usage_job {
            let (files, measured) = (job.progress.files.load(Ordering::Relaxed), job.progress.bytes.load(Ordering::Relaxed));
            let cancel = ui.card().children(|ui| {
                let cancel = ui.row().w_fill().gap(12).items_center().children(|ui| {
                    ui.spinner();
                    ui.column().w_fill().gap(2).children(|ui| {
                        ui.text(t!("usage-running")).font_semibold().selectable();
                        ui.text(t!("usage-progress", files = files, size = bytes(measured))).text_sm().muted().selectable();
                    });
                    ui.button(t!("usage-cancel")).icon(IconName::Close).outline().small().clicked()
                });
                let radius = ui.theme().radius;
                ui.skeleton().h(26).rounded(radius);
                cancel
            });
            if cancel {
                job.progress.cancel.store(true, Ordering::Relaxed);
            }
            return;
        }
        let Some(report) = self.usage.take() else {
            self.usage_prompt(ui);
            return;
        };
        self.usage_report(ui, &report);
        self.usage = Some(report);
    }

    fn usage_prompt(&mut self, ui: &mut Ui<'_>) {
        let start = ui.card().children(|ui| {
            ui.row().w_fill().flex_wrap().gap(14).items_center().children(|ui| {
                icon_chip(ui, IconName::Layers, theme::STORAGE, 18.0);
                ui.column().w_fill().min_w(220).gap(4).children(|ui| {
                    ui.text(t!("usage-title")).font_semibold().selectable();
                    ui.text(t!("usage-intro")).text_sm().muted().selectable();
                });
                ui.button(t!("usage-analyze")).icon(IconName::Search).primary().clicked()
            })
        });
        if start {
            self.start_usage(ui);
        }
    }

    fn usage_report(&mut self, ui: &mut Ui<'_>, report: &Report) {
        let totals = report.totals();
        let total = report.total().max(1) as f64;
        let mut again = false;
        ui.card().children(|ui| {
            ui.row().w_fill().flex_wrap().gap(12).items_center().children(|ui| {
                icon_chip(ui, IconName::Layers, theme::STORAGE, 14.0);
                ui.column().w_fill().min_w(220).gap(2).children(|ui| {
                    ui.heading(t!("usage-title")).selectable();
                    let seconds = format!("{:.1}", report.seconds);
                    let summary = t!(
                        "usage-summary",
                        mount = report.mount.as_str(),
                        date = report.date.as_str(),
                        files = report.files,
                        seconds = seconds
                    );
                    ui.text(summary).text_sm().muted().selectable();
                });
                again = ui.button(t!("usage-reanalyze")).icon(IconName::Refresh).outline().small().clicked();
            });
            let segments =
                totals.iter().map(|(kind, b)| Segment { fraction: (*b as f64 / total) as f32, color: kind_color(*kind) }).collect();
            segmented_bar(ui, segments);
            ui.fit_grid(190.0).w_fill().gap(8).children(|ui| {
                for (kind, size) in &totals {
                    ui.key(kind.id(), |ui| self.usage_tile(ui, *kind, *size, total));
                }
            });
            let muted = ui.theme().muted_foreground;
            let notes = [
                (report.compressed && report.measured() > report.used, t!("usage-compressed").to_string()),
                (report.unreadable > 0, t!("usage-unreadable", count = report.unreadable).to_string()),
            ];
            for (_, note) in notes.into_iter().filter(|(show, _)| *show) {
                ui.row().w_fill().gap(8).items_start().children(|ui| {
                    ui.icon(IconName::Info).size(14).text_color(muted);
                    ui.text(note).text_sm().muted().selectable().w_fill();
                });
            }
        });
        if again {
            self.start_usage(ui);
            return;
        }
        self.usage_items(ui, report);
    }

    fn usage_tile(&mut self, ui: &mut Ui<'_>, kind: Kind, size: u64, total: f64) {
        let color = kind_color(kind);
        let selected = self.usage_kind == Some(kind);
        let (background, border) = if selected { (color.alpha(0.14), color.alpha(0.7)) } else { (color.alpha(0.05), color.alpha(0.0)) };
        let (_, response) = ui
            .row()
            .w_fill()
            .gap(10)
            .items_center()
            .p(10)
            .rounded(8)
            .bg(background)
            .border(1, border)
            .hover(|s| s.bg(color.alpha(0.12)))
            .children_with_response(|ui| {
                icon_chip(ui, kind_icon(kind), color, 13.0);
                ui.column().w_fill().gap(1).children(|ui| {
                    ui.text(i18n::text(kind.id())).text_sm().font_medium().truncate().w_fill();
                    ui.text(format!("{} · {}", bytes(size), percent(size as f64, total))).text_sm().muted().truncate().w_fill();
                });
            });
        if response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
        }
        super::widgets::copy_on_right_click(ui, &response, &format!("{}: {}", i18n::text(kind.id()), bytes(size)));
        if response.clicked() {
            self.usage_kind = if selected { None } else { Some(kind) };
        }
    }

    fn usage_items(&mut self, ui: &mut Ui<'_>, report: &Report) {
        let kind = self.usage_kind;
        let items = report.top(kind);
        let mut clear = false;
        ui.card().children(|ui| {
            ui.row().w_fill().gap(10).items_center().children(|ui| {
                match kind {
                    Some(kind) => {
                        icon_chip(ui, kind_icon(kind), kind_color(kind), 14.0);
                        ui.heading(i18n::text(kind.id())).selectable();
                    }
                    None => {
                        icon_chip(ui, IconName::HardDrive, theme::STORAGE, 14.0);
                        ui.heading(t!("usage-top")).selectable();
                    }
                }
                ui.spacer();
                if kind.is_some() {
                    clear = ui.button(t!("usage-show-all")).ghost().small().clicked();
                }
            });
            if kind == Some(Kind::Unmeasured) {
                ui.text(t!("usage-unmeasured.description")).text_sm().muted().selectable();
                return;
            }
            let largest = items.first().map_or(1, |i| i.bytes.max(1)) as f32;
            ui.column().w_fill().gap(10).children(|ui| {
                for item in items.into_iter().take(ITEMS_SHOWN) {
                    ui.key(item.path.to_string_lossy().as_ref(), |ui| usage_row(ui, item, item.bytes as f32 / largest));
                }
            });
        });
        if clear {
            self.usage_kind = None;
        }
        if let Some(packages) = &report.packages
            && kind.is_none_or(|k| k == packages_kind(packages))
        {
            usage_packages(ui, packages);
        }
    }
}

fn packages_kind(packages: &Packages) -> Kind {
    if packages.manager == WINDOWS_APPS { Kind::Apps } else { Kind::System }
}

fn usage_packages(ui: &mut Ui<'_>, packages: &Packages) {
    let color = kind_color(packages_kind(packages));
    let (title, summary) = if packages.manager == WINDOWS_APPS {
        (t!("usage-windows-apps"), t!("usage-windows-apps-summary", count = packages.count, size = bytes(packages.bytes)))
    } else {
        (
            t!("usage-packages"),
            t!("usage-packages-summary", count = packages.count, size = bytes(packages.bytes), manager = packages.manager.as_str()),
        )
    };
    ui.card().children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            icon_chip(ui, IconName::Package, color, 14.0);
            ui.column().w_fill().gap(2).children(|ui| {
                ui.heading(title).selectable();
                ui.text(summary).text_sm().muted().selectable();
            });
        });
        let largest = packages.largest.first().map_or(1, |(_, b)| (*b).max(1)) as f32;
        ui.column().w_fill().gap(10).children(|ui| {
            for (name, size) in packages.largest.iter().take(PACKAGES_SHOWN) {
                ui.key(name.as_str(), |ui| {
                    ui.column().w_fill().gap(5).children(|ui| {
                        ui.row().w_fill().gap(10).items_center().children(|ui| {
                            ui.text(name).text_sm().font_medium().truncate().selectable().w_fill();
                            ui.text(bytes(*size)).text_sm().mono().font_semibold().selectable();
                        });
                        bar(ui, name, *size as f32 / largest, color);
                    });
                });
            }
        });
    });
}

fn usage_row(ui: &mut Ui<'_>, item: &Item, fraction: f32) {
    let color = kind_color(item.kind);
    ui.column().w_fill().gap(5).children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            icon_chip(ui, kind_icon(item.kind), color, 12.0);
            ui.column().w_fill().gap(1).children(|ui| {
                ui.text(&item.name).text_sm().font_medium().truncate().selectable().w_fill();
                ui.text(item.path.to_string_lossy()).text_sm().muted().truncate().selectable().w_fill();
            });
            ui.text(bytes(item.bytes)).text_sm().mono().font_semibold().selectable();
            let label = i18n::text("usage-open");
            if ui.button(&label).icon(IconName::FolderOpen).ghost().small().icon_only().tooltip(&label).clicked() {
                crate::platform::open_path(folder_of(&item.path));
            }
        });
        bar(ui, &item.path.to_string_lossy(), fraction, color);
    });
}

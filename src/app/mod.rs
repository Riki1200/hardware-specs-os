mod alerts;
mod baseline;
mod bench_page;
mod cards;
mod categories;
mod charts;
mod export;
mod flags;
mod insights;
mod layout;
mod map;
mod monitoring;
mod overview;
mod page;
mod pages;
mod palette;
mod report;
mod sections;
mod security;
mod sidebar;
mod theme;
mod usage_view;
mod widgets;

use std::collections::{HashMap, HashSet};
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use cpui::{App, IconName, Options, Shortcut, Style, Ui, t};

use crate::bench;
use crate::i18n;
use crate::live::Live;
use crate::model::Node;
use crate::scan::nvme::Health;
use crate::scan::{self, Scan, SmbiosError};
use crate::settings::Settings;
use alerts::{Alert, Level};
use page::Page;
use palette::{Action, Target};
use sidebar::SETTINGS_DIALOG;
use widgets::icon_chip;

const BACKGROUND_INTERVAL: Duration = Duration::from_secs(5);
const PAGE_ENTRANCE: f32 = 0.32;
const PAGE_SLIDE: f32 = 14.0;
const ICON: &[u8] = include_bytes!("../../assets/icons/png/256.png");

type ScanResult = Result<(Scan, Option<Vec<u8>>), SmbiosError>;

pub fn run() -> ExitCode {
    let settings = Settings::load();
    i18n::install(&settings.language);
    let (light, dark) = theme::themes();
    let mut options =
        Options::new(i18n::text("app-title")).size(1320, 880).min_size(640, 480).themes(light, dark).appearance(settings.appearance);
    if let Ok(icon) = cpui::Bitmap::from_png(ICON) {
        options = options.icon(icon);
    }
    match cpui::run(options, HwApp::new(settings)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hardware-specs-os: {error}");
            ExitCode::FAILURE
        }
    }
}

struct HwApp {
    page: Page,
    scan: Option<Scan>,
    error: Option<SmbiosError>,
    pending: Option<Receiver<ScanResult>>,
    smbios: Option<Vec<u8>>,
    started: bool,
    live: Live,
    last_sample: Duration,
    sampling: bool,
    sidebar_peek: bool,
    shown_page: Option<Page>,
    shown_view: Option<(Page, crate::settings::DeviceView)>,
    generation: u64,
    selected: Option<usize>,
    query: String,
    show_bridges: bool,
    map: map::MapState,
    category_filter: Option<categories::Category>,
    usb_map: map::MapState,
    health: HashMap<String, Health>,
    health_pending: Option<Receiver<HealthResult>>,
    health_checked: bool,
    usage: Option<crate::usage::Report>,
    usage_job: Option<usage_view::UsageJob>,
    usage_kind: Option<crate::usage::Kind>,
    baseline: Option<baseline::Baseline>,
    alerts: Vec<Alert>,
    alerts_stale: bool,
    notified: HashSet<String>,
    long_span: bool,
    palette_query: String,
    palette_index: usize,
    open_palette: bool,
    bench: bench_page::BenchState,
    comparison: Option<Comparison>,
    settings: Settings,
}

pub struct Comparison {
    pub name: String,
    pub root: Node,
}

type HealthResult = Result<Vec<(String, Health)>, SmbiosError>;

impl HwApp {
    fn new(settings: Settings) -> HwApp {
        HwApp {
            page: Page::Overview,
            scan: None,
            error: None,
            pending: None,
            smbios: None,
            started: false,
            live: Live::new(),
            last_sample: Duration::ZERO,
            sampling: true,
            sidebar_peek: false,
            shown_page: None,
            shown_view: None,
            generation: 0,
            selected: None,
            query: String::new(),
            show_bridges: false,
            map: map::MapState::default(),
            category_filter: None,
            usb_map: map::MapState::default(),
            health: scan::read_health().into_iter().collect(),
            health_pending: None,
            health_checked: false,
            usage: crate::usage::load(),
            usage_job: None,
            usage_kind: None,
            baseline: baseline::load(),
            alerts: Vec::new(),
            alerts_stale: true,
            notified: HashSet::new(),
            long_span: false,
            palette_query: String::new(),
            palette_index: 0,
            open_palette: false,
            bench: bench_page::BenchState { history: bench::load(), ..bench_page::BenchState::default() },
            comparison: None,
            settings,
        }
    }

    fn busy(&self) -> bool {
        self.pending.is_some()
    }

    fn start_scan(&mut self, ui: &mut Ui<'_>, elevate: bool) {
        if self.busy() {
            return;
        }
        let (sender, receiver) = channel();
        let waker = ui.waker();
        let cached = self.smbios.clone();
        std::thread::spawn(move || {
            let table = if elevate { scan::read_smbios_elevated().map(Some) } else { Ok(cached.or_else(scan::read_smbios)) };
            let _ = sender.send(table.map(|t| (scan::scan(t.as_deref()), t)));
            waker.wake();
        });
        self.pending = Some(receiver);
        self.error = None;
    }

    fn poll(&mut self, ui: &mut Ui<'_>) {
        let Some(result) = self.pending.as_ref().and_then(|r| r.try_recv().ok()) else {
            return;
        };
        self.pending = None;
        match result {
            Ok((scan, table)) => {
                ui.toast(t!("toast-scan-done"))
                    .description(t!("toast-scan-detail", count = scan.count, millis = scan.millis as u64))
                    .success();
                if table.is_some() {
                    self.smbios = table;
                }
                self.scan = Some(scan);
                self.live.refresh_disks();
                self.alerts_stale = true;
            }
            Err(error) => {
                ui.toast(t!("toast-smbios-failed")).description(error_text(&error)).danger();
                self.error = Some(error);
            }
        }
    }

    fn start_health(&mut self, ui: &mut Ui<'_>) {
        if self.health_pending.is_some() {
            return;
        }
        let (sender, receiver) = channel();
        let waker = ui.waker();
        std::thread::spawn(move || {
            let _ = sender.send(scan::read_health_elevated());
            waker.wake();
        });
        self.health_pending = Some(receiver);
    }

    fn poll_health(&mut self, ui: &mut Ui<'_>) {
        let Some(result) = self.health_pending.as_ref().and_then(|r| r.try_recv().ok()) else {
            return;
        };
        self.health_pending = None;
        self.health_checked = true;
        match result {
            Ok(logs) => {
                ui.toast(t!("toast-health-done")).description(t!("toast-health-detail", count = logs.len())).success();
                self.health = logs.into_iter().collect();
                self.alerts_stale = true;
            }
            Err(SmbiosError::Cancelled) => {}
            Err(error) => drop(ui.toast(t!("toast-health-failed")).description(error.to_string()).danger()),
        }
    }

    fn save_baseline(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let saved = baseline::Baseline { saved: crate::format::now(), devices: baseline::fingerprint(&scan.root) };
        match baseline::save(&saved) {
            Ok(()) => {
                ui.toast(t!("toast-baseline-saved")).success();
                self.baseline = Some(saved);
                self.alerts_stale = true;
            }
            Err(error) => drop(ui.toast(t!("toast-baseline-failed")).description(error.to_string()).danger()),
        }
    }

    fn export_report(&self, ui: &mut Ui<'_>, scan: &Scan) {
        match report::write_report(&scan.root, &self.live) {
            Ok(path) => {
                ui.toast(t!("toast-report-saved")).description(path.display().to_string()).success();
                crate::platform::open_path(&path);
            }
            Err(error) => drop(ui.toast(t!("toast-export-failed")).description(error.to_string()).danger()),
        }
    }

    fn sample(&mut self, ui: &mut Ui<'_>) {
        self.live.track_processes = self.page == Page::Activity;
        let mut interval = self.settings.refresh.interval();
        if !ui.window_focused() {
            interval = interval.max(BACKGROUND_INTERVAL);
        }
        let now = ui.elapsed();
        if self.sampling && now.saturating_sub(self.last_sample) >= interval {
            self.last_sample = now;
            self.live.sample();
            self.alerts_stale = true;
        }
        if self.alerts_stale {
            self.alerts_stale = false;
            self.refresh_alerts(ui);
        }
        ui.request_repaint_after(interval);
    }

    fn refresh_alerts(&mut self, ui: &mut Ui<'_>) {
        let inputs = alerts::Inputs {
            live: &self.live,
            root: self.scan.as_ref().map(|s| &s.root),
            health: &self.health,
            baseline: self.baseline.as_ref(),
        };
        let found = alerts::collect(&inputs);
        if self.settings.alerts {
            for alert in found.iter().filter(|a| a.notifies()) {
                if self.notified.insert(alert.key.clone()) {
                    let toast = ui.toast(alert.title()).description(alert.detail());
                    if alert.level == Level::Danger {
                        drop(toast.danger());
                    } else {
                        drop(toast.warning());
                    }
                }
            }
        }
        self.alerts = found;
    }

    fn open_alert(&mut self, index: usize, scan: Option<&Scan>) {
        let Some(alert) = self.alerts.get(index) else {
            return;
        };
        self.page = alert.page();
        self.query.clear();
        if let Some(idx) = scan.and_then(|s| alerts::slow_link_node(&s.root, alert)) {
            self.selected = Some(idx);
        }
    }

    fn open_target(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>, target: Target) {
        match target {
            Target::Page(page) => {
                self.page = page;
                self.query.clear();
            }
            Target::Device(page, idx) => {
                self.page = page;
                self.query.clear();
                if page == Page::Devices {
                    self.selected = Some(idx);
                } else if let Some(node) = scan.and_then(|s| s.root.find(idx)) {
                    self.query = node.title().to_string();
                }
            }
            Target::Action(action) => self.run_action(ui, scan, action),
        }
    }

    fn run_action(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>, action: Action) {
        match action {
            Action::Rescan => self.start_scan(ui, false),
            Action::ReadSmbios => self.start_scan(ui, true),
            Action::CheckHealth => {
                self.page = Page::Storage;
                self.start_health(ui);
            }
            Action::ExportJson => {
                if let Some(scan) = scan {
                    self.export_json(ui, scan);
                }
            }
            Action::Report => {
                if let Some(scan) = scan {
                    self.export_report(ui, scan);
                }
            }
            Action::CopySummary => {
                if let Some(scan) = scan {
                    ui.copy_text(export::summary(&scan.root, &self.live));
                    ui.toast(t!("toast-copied"));
                }
            }
            Action::ToggleSidebar => self.toggle_sidebar(ui),
            Action::ToggleDetail => {
                self.settings.expert = !self.settings.expert;
                self.save_settings(ui);
                let mode = if self.settings.expert { "detail-expert" } else { "detail-simple" };
                ui.toast(t!("toast-detail", mode = i18n::text(mode)));
            }
            Action::Settings => ui.open_dialog(SETTINGS_DIALOG),
            Action::Benchmark => {
                self.page = Page::Benchmark;
                self.start_benchmark(ui);
            }
            Action::Compare => {
                self.page = Page::System;
                sections::open_compare_dialog(ui);
            }
        }
    }

    fn shortcuts(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        if ui.shortcut_pressed(Shortcut::command('k')) {
            self.open_palette = true;
        }
        if ui.shortcut_pressed(Shortcut::command('b')) {
            self.toggle_sidebar(ui);
        }
        if ui.shortcut_pressed(Shortcut::command('r')) {
            self.start_scan(ui, false);
        }
        if ui.shortcut_pressed(Shortcut::command('e'))
            && let Some(scan) = scan
        {
            self.export_json(ui, scan);
        }
    }

    fn export_json(&self, ui: &mut Ui<'_>, scan: &Scan) {
        match export::write_json(&scan.root, &self.live.hostname) {
            Ok(path) => drop(ui.toast(t!("toast-exported")).description(path.display().to_string()).success()),
            Err(error) => drop(ui.toast(t!("toast-export-failed")).description(error.to_string()).danger()),
        }
    }

    fn header(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        let page = self.page;
        let narrow = layout::narrow_window(ui);
        ui.row().w_fill().gap(if narrow { 8 } else { 16 }).items_center().children(|ui| {
            if !narrow {
                icon_chip(ui, page.icon(), page.color(), 24.0);
            }
            ui.column().w_fill().gap(2).children(|ui| {
                ui.title(t!(page.id())).truncate().w_fill().selectable();
                let subtitle = match page {
                    Page::Overview => format!("{} · {}", self.live.os, self.live.kernel),
                    _ => i18n::text(&format!("{}.subtitle", page.id())),
                };
                ui.text(subtitle).muted().truncate().w_fill().selectable();
            });
            if self.busy() {
                ui.spinner();
            }
            let search = ui.button(t!("palette-title")).icon(IconName::Search).outline().icon_only();
            if search.tooltip(t!("palette-title.tooltip")).clicked() {
                self.open_palette = true;
            }
            self.alerts_button(ui, scan);
            let refresh = ui.button(t!("action-rescan")).icon(IconName::Refresh).outline().disabled(self.busy());
            let refresh = if narrow { refresh.icon_only() } else { refresh };
            if refresh.tooltip(t!("action-rescan.tooltip")).clicked() {
                self.start_scan(ui, false);
            }
            if let Some(scan) = scan {
                if !scan.smbios && crate::platform::privileged_reads() && !matches!(self.page, Page::Memory | Page::System) {
                    let read = ui.button(t!("action-smbios")).icon(IconName::Key).outline().disabled(self.busy());
                    let read = if narrow { read.icon_only() } else { read };
                    if read.tooltip(t!("action-smbios.tooltip")).clicked() {
                        self.start_scan(ui, true);
                    }
                }
                self.more_menu(ui, scan);
            }
        });
        if page.searchable() && scan.is_some() {
            ui.text_input(&mut self.query).placeholder(t!("search-placeholder")).icon(IconName::Search);
        }
    }

    fn alerts_button(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        let count = self.alerts.len();
        let label = if count == 0 { i18n::text("alerts-title") } else { count.to_string() };
        let button = ui.button(label).icon(IconName::Bell).outline();
        let button = if count == 0 { button.icon_only() } else { button };
        let trigger = button.tooltip(t!("alerts-title")).response();
        let mut opened = None;
        ui.popover(&trigger).children(|ui| {
            let width = (ui.window_size().0 - 48.0).clamp(240.0, 420.0);
            ui.column().w(width).gap(8).children(|ui| {
                ui.text(t!("alerts-title")).font_semibold().selectable();
                opened = self.alert_list(ui, 8);
            });
        });
        if let Some(index) = opened {
            self.open_alert(index, scan);
        }
    }

    fn alert_list(&self, ui: &mut Ui<'_>, limit: usize) -> Option<usize> {
        if self.alerts.is_empty() {
            ui.row().gap(8).items_center().children(|ui| {
                ui.icon(IconName::ShieldCheck).size(16).text_color(theme::COOL);
                ui.text(t!("alerts-none")).text_sm().selectable();
            });
            return None;
        }
        let mut clicked = None;
        let t = ui.theme();
        for (i, alert) in self.alerts.iter().enumerate().take(limit) {
            let color = alert.level.color();
            let (_, response) = ui
                .row()
                .w_fill()
                .gap(10)
                .p(10)
                .items_center()
                .rounded(8)
                .bg(color.alpha(0.08))
                .hover(|s| s.bg(color.alpha(0.16)))
                .children_with_response(|ui| {
                    ui.icon(alert.icon()).size(16).text_color(color);
                    ui.column().w_fill().gap(1).children(|ui| {
                        ui.text(alert.title()).text_sm().font_semibold().line_clamp(2).w_fill();
                        ui.text(alert.detail()).text_sm().muted().line_clamp(2).w_fill();
                    });
                    ui.icon(IconName::ChevronRight).size(14).text_color(t.muted_foreground);
                });
            if response.hovered() {
                ui.set_cursor(cpui::CursorIcon::Pointer);
            }
            if response.clicked() {
                clicked = Some(i);
            }
        }
        if self.alerts.len() > limit {
            ui.text(t!("changes-more", count = self.alerts.len() - limit)).text_sm().muted().selectable();
        }
        clicked
    }

    fn more_menu(&mut self, ui: &mut Ui<'_>, scan: &Scan) {
        let more = ui.button(t!("action-more")).icon(IconName::Menu).outline().icon_only().tooltip(t!("action-more")).response();
        ui.dropdown_menu(&more).children(|ui| {
            if ui.menu_item(t!("action-copy")).icon(IconName::Copy).clicked() {
                ui.copy_text(export::summary(&scan.root, &self.live));
                ui.toast(t!("toast-copied"));
            }
            if ui.menu_item(t!("action-export")).icon(IconName::Download).shortcut(Shortcut::command('e')).clicked() {
                self.export_json(ui, scan);
            }
            if ui.menu_item(t!("action-report")).icon(IconName::FileText).clicked() {
                self.export_report(ui, scan);
            }
        });
    }

    fn body(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        if let Some(error) = &self.error {
            ui.alert(error_text(error)).title(t!("alert-smbios-failed")).danger();
        }
        let Some(scan) = scan else {
            ui.column().w_fill().gap(12).children(|ui| {
                ui.row().gap(10).items_center().children(|ui| {
                    ui.spinner();
                    ui.text(t!("scanning")).muted().selectable();
                });
                let radius = ui.theme().radius_lg;
                for _ in 0..3 {
                    ui.skeleton().h(110).rounded(radius);
                }
            });
            return;
        };
        if !scan.smbios && crate::platform::privileged_reads() && matches!(self.page, Page::Memory | Page::System) {
            let read = ui.card().w_fill().children(|ui| {
                ui.row().w_fill().flex_wrap().items_center().gap(14).children(|ui| {
                    icon_chip(ui, IconName::Key, theme::MEMORY, 18.0);
                    ui.column().w_fill().min_w(220).gap(4).children(|ui| {
                        ui.text(t!("alert-partial.title")).font_semibold().selectable();
                        ui.text(t!("alert-partial")).text_sm().muted().selectable();
                    });
                    ui.button(t!("action-smbios")).icon(IconName::Key).primary().disabled(self.busy()).clicked()
                })
            });
            if read {
                self.start_scan(ui, true);
            }
        }
        match self.page {
            Page::Overview => self.overview(ui, scan),
            Page::Processor => self.processor(ui, scan),
            Page::Memory => self.memory(ui, scan),
            Page::Graphics => self.graphics(ui, scan),
            Page::Storage => self.storage(ui, scan),
            Page::Network => self.network(ui, scan),
            Page::Devices => self.devices(ui, scan),
            Page::Audio => self.audio(ui, scan),
            Page::Peripherals => self.peripherals(ui, scan),
            Page::Sensors => self.sensors(ui, scan),
            Page::Activity => self.activity(ui, scan),
            Page::Benchmark => self.benchmark(ui, scan),
            Page::System => self.system(ui, scan),
        }
    }
}

impl App for HwApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        cards::set_expert(self.settings.expert);
        let view = (self.page, self.settings.device_view);
        if self.shown_view.replace(view) != Some(view) {
            self.generation += 1;
        }
        widgets::set_generation(self.generation);
        if !self.started {
            self.started = true;
            self.start_scan(ui, false);
        }
        self.poll(ui);
        self.poll_health(ui);
        self.poll_usage(ui);
        self.poll_benchmark(ui);
        self.sample(ui);
        let scan = self.scan.take();
        self.shortcuts(ui, scan.as_ref());
        if std::mem::take(&mut self.open_palette) {
            self.palette_query.clear();
            self.palette_index = 0;
            ui.open_dialog(palette::DIALOG);
        }
        if let Some(target) = self.palette(ui, scan.as_ref()) {
            self.open_target(ui, scan.as_ref(), target);
        }
        let border = ui.theme().border;
        ui.row().fill().children(|ui| {
            self.sidebar(ui, scan.as_ref());
            ui.container(Style::default().w(1).h_fill().bg(border));
            let (padding_x, padding_y, gap) = if layout::narrow_window(ui) { (16, 16, 16) } else { (36, 28, 24) };
            let (_, content) = ui.scroll().fill().children_with_response(|ui| {
                ui.column().w_fill().px(padding_x).py(padding_y).gap(gap).children(|ui| {
                    self.header(ui, scan.as_ref());
                    let shown = widgets::entrance(ui, "page", PAGE_ENTRANCE);
                    ui.column().w_fill().gap(gap).opacity(shown).offset(0, (1.0 - shown) * PAGE_SLIDE).children(|ui| {
                        self.body(ui, scan.as_ref());
                    });
                });
            });
            if self.shown_page.replace(self.page) != Some(self.page) {
                ui.set_scroll_offset(&content, 0.0);
            }
        });
        self.scan = scan;
    }
}

fn error_text(error: &SmbiosError) -> String {
    match error {
        SmbiosError::Cancelled => i18n::text("error-cancelled"),
        SmbiosError::Sandboxed => i18n::text("error-sandboxed"),
        SmbiosError::Launch(e) => t!("error-launch", reason = e.to_string()).to_string(),
        SmbiosError::Failed(reason) => t!("error-failed", reason = reason.as_str()).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::LANGUAGES;
    use crate::testing::language_lock;

    struct Screen {
        target: cpui::Offscreen,
        ctx: cpui::Context,
    }

    impl Screen {
        fn new(appearance: cpui::Appearance) -> Screen {
            let (light, dark) = theme::themes();
            let theme = if appearance == cpui::Appearance::Light { light } else { dark };
            Screen {
                target: cpui::Offscreen::new(1320.0, 880.0, 1.0).expect("offscreen target"),
                ctx: cpui::Context::new(cpui::Theme { motion: 0.0, ..theme }),
            }
        }

        fn render(&mut self, app: &mut HwApp) -> Vec<String> {
            for _ in 0..3 {
                self.ctx.frame(&mut self.target, app);
            }
            let nodes = self.ctx.accessibility().nodes;
            nodes.iter().flat_map(|(_, node)| [node.label(), node.value()]).flatten().map(str::to_string).collect()
        }
    }

    fn app(language: &str, scan: Option<&Scan>) -> HwApp {
        let mut app = HwApp::new(Settings { language: language.into(), ..Settings::default() });
        app.started = true;
        app.sampling = false;
        app.baseline = None;
        app.usage = None;
        app.scan = scan.map(|s| Scan { root: s.root.clone(), smbios: s.smbios, count: s.count, millis: s.millis });
        app
    }

    #[test]
    fn renders_every_page_in_every_language() {
        let _guard = language_lock();
        let scan = scan::scan(None);
        let mut screen = Screen::new(cpui::Appearance::Dark);
        for (language, _) in LANGUAGES {
            i18n::install(language);
            for page in Page::ALL {
                let mut app = app(language, Some(&scan));
                app.page = page;
                let labels = screen.render(&mut app);
                let title = i18n::text(page.id());
                assert!(labels.iter().any(|l| l == &title), "{language}: {title} missing on {page:?}");
                if page != Page::Overview {
                    let subtitle = i18n::text(&format!("{}.subtitle", page.id()));
                    assert!(labels.iter().any(|l| l == &subtitle), "{language}: subtitle missing on {page:?}");
                }
            }
            let mut map = app(language, Some(&scan));
            map.page = Page::Devices;
            map.settings.device_view = crate::settings::DeviceView::Map;
            let labels = screen.render(&mut map);
            assert!(labels.iter().any(|l| l == &i18n::text("map-hint")), "{language}: map view missing");
            map.selected = scan.root.flatten().last().map(|n| n.idx);
            assert!(!screen.render(&mut map).iter().any(|l| l == &i18n::text("tree-select")), "{language}: map detail missing");

            let mut grouped = app(language, Some(&scan));
            grouped.page = Page::Devices;
            grouped.settings.device_view = crate::settings::DeviceView::Categories;
            let labels = screen.render(&mut grouped);
            assert!(labels.iter().any(|l| l == &i18n::text("chart-by-category")), "{language}: categories view missing");
            grouped.category_filter = Some(categories::Category::Compute);
            grouped.selected = scan.root.flatten().iter().find(|n| n.class == crate::model::Class::Processor).map(|n| n.idx);
            let labels = screen.render(&mut grouped);
            assert!(labels.iter().any(|l| l == &i18n::text("cat-compute")), "{language}: filtered category missing");

            let mut overview = app(language, Some(&scan));
            assert!(
                screen.render(&mut overview).iter().any(|l| l == &i18n::text("overview-composition")),
                "{language}: composition missing"
            );
        }
        i18n::install(i18n::DEFAULT_LANGUAGE);
    }

    #[test]
    fn switches_between_simple_and_expert_detail() {
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        let scan = scan::scan(None);
        let has_flags = scan.root.flatten().iter().any(|n| n.class == crate::model::Class::Processor && !n.caps.is_empty());
        let mut screen = Screen::new(cpui::Appearance::Dark);
        let mut simple = app(i18n::DEFAULT_LANGUAGE, Some(&scan));
        simple.page = Page::Processor;
        let labels = screen.render(&mut simple);
        let mut expert = app(i18n::DEFAULT_LANGUAGE, Some(&scan));
        expert.page = Page::Processor;
        expert.settings.expert = true;
        let expert_labels = screen.render(&mut expert);
        if has_flags {
            assert!(labels.iter().any(|l| l == &i18n::text("flags-simple-hint")));
            assert!(!expert_labels.iter().any(|l| l == &i18n::text("flags-simple-hint")));
            assert!(expert_labels.iter().any(|l| l == &i18n::text("flags-family-other")));
        }
        cards::set_expert(false);
    }

    #[test]
    fn fits_every_page_in_a_narrow_window() {
        let _guard = language_lock();
        i18n::install("es-ES");
        let scan = scan::scan(None);
        let (_, dark) = theme::themes();
        let width = 640.0;
        for page in Page::ALL {
            let mut target = cpui::Offscreen::new(width, 900.0, 1.0).expect("offscreen target");
            let mut ctx = cpui::Context::new(cpui::Theme { motion: 0.0, ..dark });
            let mut narrow = app("es-ES", Some(&scan));
            narrow.page = page;
            for _ in 0..3 {
                ctx.frame(&mut target, &mut narrow);
            }
            let tree = ctx.accessibility();
            let placed = tree.nodes.iter().filter(|(_, node)| node.bounds().is_some_and(|b| b.x1 > b.x0)).count();
            assert!(placed > 10, "{page:?}: only {placed} nodes have bounds");
            let overflow: Vec<String> = tree
                .nodes
                .iter()
                .filter_map(|(_, node)| {
                    let bounds = node.bounds()?;
                    (bounds.x1 > f64::from(width) + 1.0).then(|| format!("{:?} {:?} x1={}", node.role(), node.label(), bounds.x1))
                })
                .collect();
            assert!(overflow.is_empty(), "{page:?} overflows: {overflow:?}");
        }
        i18n::install(i18n::DEFAULT_LANGUAGE);
    }

    #[test]
    fn renders_loading_error_and_empty_states() {
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        let scan = scan::scan(None);
        let mut screen = Screen::new(cpui::Appearance::Light);

        let mut loading = app("en-US", None);
        assert!(screen.render(&mut loading).iter().any(|l| l == &i18n::text("scanning")));

        let mut failed = app("en-US", Some(&scan));
        failed.error = Some(SmbiosError::Cancelled);
        assert!(screen.render(&mut failed).iter().any(|l| l == &i18n::text("error-cancelled")));

        for page in Page::ALL.into_iter().filter(|p| p.searchable() && !matches!(p, Page::Devices | Page::Activity)) {
            let mut empty = app("en-US", Some(&scan));
            empty.page = page;
            empty.query = "no-device-matches-this-query".into();
            assert!(screen.render(&mut empty).iter().any(|l| l == &i18n::text("empty-title")), "{page:?}");
        }

        let mut tree = app("en-US", Some(&scan));
        tree.page = Page::Devices;
        tree.show_bridges = true;
        assert!(screen.render(&mut tree).iter().any(|l| l == &i18n::text("tree-select")));
        tree.selected = scan.root.flatten().iter().find(|n| n.class == crate::model::Class::Processor).map(|n| n.idx);
        let labels = screen.render(&mut tree);
        assert!(!labels.iter().any(|l| l == &i18n::text("tree-select")));
        tree.query = "cpu".into();
        screen.render(&mut tree);
    }

    #[test]
    fn renders_storage_usage() {
        use crate::usage::{Item, Kind, Packages, Report};
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        let mut machine = Node::new(crate::model::Class::System, "computer");
        let mut disk = Node::new(crate::model::Class::Disk, "disk");
        disk.size = Some(1e12);
        machine.children.push(disk);
        machine.number(0);
        let custom = Scan { root: machine, smbios: false, count: 1, millis: 1 };
        let mut screen = Screen::new(cpui::Appearance::Dark);
        let mut storage = app("en-US", Some(&custom));
        storage.page = Page::Storage;
        let labels = screen.render(&mut storage);
        assert_eq!(labels.iter().any(|l| l == &i18n::text("usage-analyze")), crate::usage::SUPPORTED);
        if !crate::usage::SUPPORTED {
            return;
        }
        let item = |kind, name: &str, bytes| Item { kind, name: name.into(), path: format!("/home/me/{name}").into(), bytes };
        storage.usage = Some(Report {
            mount: "/home".into(),
            size: 1_000_000_000_000,
            used: 600_000_000_000,
            compressed: true,
            files: 1200,
            unreadable: 3,
            seconds: 2.5,
            date: "2026-12-18 10:00".into(),
            items: vec![
                item(Kind::Games, "Elden Ring", 300_000_000_000),
                item(Kind::Documents, "thesis", 100_000_000_000),
                item(Kind::Virtual, "Podman", 20_000_000_000),
            ],
            packages: Some(Packages {
                manager: "rpm".into(),
                count: 2,
                bytes: 900_000_000,
                largest: vec![("kernel-core".into(), 600_000_000), ("firefox".into(), 300_000_000)],
            }),
        });
        let labels = screen.render(&mut storage);
        for key in ["usage-games", "usage-documents", "usage-virtual", "usage-unmeasured", "usage-top", "usage-reanalyze", "usage-packages"]
        {
            assert!(labels.iter().any(|l| l == &i18n::text(key)), "{key} missing");
        }
        assert!(labels.iter().any(|l| l == "Elden Ring") && labels.iter().any(|l| l == "thesis"));
        assert!(labels.iter().any(|l| l == "kernel-core"));
        storage.usage_kind = Some(Kind::Games);
        let labels = screen.render(&mut storage);
        assert!(labels.iter().any(|l| l == "Elden Ring") && !labels.iter().any(|l| l == "thesis"));
        assert!(!labels.iter().any(|l| l == "kernel-core"));
        storage.usage_kind = Some(Kind::System);
        let labels = screen.render(&mut storage);
        assert!(labels.iter().any(|l| l == "kernel-core"));
        if let Some(packages) = storage.usage.as_mut().and_then(|r| r.packages.as_mut()) {
            packages.manager = "windows".into();
        }
        let labels = screen.render(&mut storage);
        assert!(!labels.iter().any(|l| l == "kernel-core"));
        storage.usage_kind = Some(Kind::Apps);
        let labels = screen.render(&mut storage);
        assert!(labels.iter().any(|l| l == &i18n::text("usage-windows-apps")) && labels.iter().any(|l| l == "kernel-core"));
    }

    #[test]
    fn renders_drive_health_changes_and_monitoring() {
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        let scan = scan::scan(None);
        let mut screen = Screen::new(cpui::Appearance::Dark);

        let mut log = vec![0u8; 512];
        log[1..3].copy_from_slice(&310u16.to_le_bytes());
        log[3] = 100;
        log[4] = 10;
        let health = Health::parse(&log).expect("valid log");
        let mut disk = Node::new(crate::model::Class::Disk, "disk");
        disk.description = Some("NVMe disk".into());
        disk.logicalname = vec!["/dev/nvme7n1".into()];
        disk.size = Some(1e12);
        let mut machine = scan.root.clone();
        machine.children.push(disk);
        machine.number(0);
        let custom = Scan { root: machine, smbios: false, count: 1, millis: 1 };

        let mut storage = app("en-US", Some(&custom));
        storage.page = Page::Storage;
        storage.health.insert("nvme7".into(), health);
        assert!(screen.render(&mut storage).iter().any(|l| l == &i18n::text("health-title")));
        storage.health.clear();
        assert!(screen.render(&mut storage).iter().any(|l| l == &i18n::text("health-prompt")));

        let mut system = app("en-US", Some(&scan));
        system.page = Page::System;
        assert!(screen.render(&mut system).iter().any(|l| l == &i18n::text("changes-empty")));
        system.baseline = Some(baseline::Baseline { saved: "2026-01-01 10:00".into(), devices: vec!["disk · Old drive".into()] });
        let labels = screen.render(&mut system);
        assert!(labels.iter().any(|l| l.contains("Old drive")));
        system.baseline = Some(baseline::Baseline { saved: "2026-01-01 10:00".into(), devices: baseline::fingerprint(&scan.root) });
        assert!(screen.render(&mut system).iter().any(|l| l == &i18n::text("changes-none")));

        let mut activity = app("en-US", Some(&scan));
        activity.page = Page::Activity;
        assert!(screen.render(&mut activity).iter().any(|l| l == &i18n::text("activity-collecting")));
        activity.live.processes = vec![
            crate::monitor::Process { pid: 1, name: "editor".into(), cpu: 0.2, memory: 4e8 },
            crate::monitor::Process { pid: 2, name: "editor".into(), cpu: 0.1, memory: 1e8 },
        ];
        let labels = screen.render(&mut activity);
        assert!(labels.iter().any(|l| l == "editor"));
        assert!(labels.iter().any(|l| l == &i18n::text("activity-top-cpu")));

        let mut sensors = app("en-US", Some(&scan));
        sensors.page = Page::Sensors;
        sensors.live.chips = vec![crate::monitor::Chip {
            id: "hwmon9".into(),
            name: "k10temp".into(),
            kind: crate::monitor::ChipKind::Processor,
            device: None,
            readings: vec![crate::monitor::Reading {
                key: "hwmon9/temp1".into(),
                label: "Tctl".into(),
                kind: crate::monitor::Kind::Temperature,
                value: 55.0,
                limit: None,
            }],
        }];
        sensors.live.batteries =
            vec![crate::monitor::Battery { name: "BAT0".into(), percent: Some(42.0), system: true, ..Default::default() }];
        let labels = screen.render(&mut sensors);
        assert!(labels.iter().any(|l| l == &i18n::sensor_label("Tctl")));
        assert!(labels.iter().any(|l| l == &i18n::text("sensors-batteries")));
    }

    #[test]
    fn renders_palette_alerts_comparison_and_compact_sidebar() {
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        let scan = scan::scan(None);
        let mut screen = Screen::new(cpui::Appearance::Dark);

        let mut overview = app("en-US", Some(&scan));
        overview.live.memory_total = 16e9;
        overview.live.memory_used = 15.8e9;
        overview.alerts_stale = true;
        overview.settings.alerts = false;
        let labels = screen.render(&mut overview);
        assert!(labels.iter().any(|l| l == &i18n::text("alert-memory-full")), "memory alert missing");

        let mut compact = app("en-US", Some(&scan));
        compact.settings.compact_sidebar = true;
        compact.page = Page::Benchmark;
        let labels = screen.render(&mut compact);
        assert!(labels.iter().any(|l| l == &i18n::text("bench-title")));
        assert!(!labels.iter().any(|l| l == &i18n::text("nav-components")));

        let mut search = app("en-US", Some(&scan));
        search.open_palette = true;
        screen.render(&mut search);
        search.palette_query = "mem".into();
        let labels = screen.render(&mut search);
        assert!(labels.iter().any(|l| l == &i18n::text("palette-title")), "palette missing");
        assert!(labels.iter().any(|l| l == &i18n::text("page-memory")));

        let mut screen = Screen::new(cpui::Appearance::Dark);
        let mut system = app("en-US", Some(&scan));
        system.page = Page::System;
        assert!(screen.render(&mut system).iter().any(|l| l == &i18n::text("compare-empty")));
        let mut other = scan.root.clone();
        other.children.push(Node::new(crate::model::Class::Display, "display"));
        other.number(0);
        system.comparison = Some(Comparison { name: "laptop".into(), root: other });
        let labels = screen.render(&mut system);
        assert!(labels.iter().any(|l| l == "laptop"));
        assert!(labels.iter().any(|l| l == &t!("compare-only-there", count = 1).to_string()));
    }

    #[test]
    fn reports_smbios_errors_in_plain_language() {
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        assert_eq!(error_text(&SmbiosError::Cancelled), "Authentication was cancelled.");
        let failed = error_text(&SmbiosError::Failed("permission denied".into()));
        assert!(failed.contains("permission denied"));
        let launch = error_text(&SmbiosError::Launch(std::io::Error::new(std::io::ErrorKind::NotFound, "pkexec missing")));
        assert!(launch.contains("pkexec missing"));
    }

    #[test]
    fn embeds_a_valid_window_icon() {
        let icon = cpui::Bitmap::from_png(ICON).expect("icon decodes");
        assert_eq!(icon.size(), (256, 256));
    }

    #[test]
    #[ignore]
    fn capture_screenshots() {
        use crate::settings::DeviceView;
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        let dir = std::env::var("SCREENSHOT_DIR").expect("SCREENSHOT_DIR");
        let scan = scan::scan(None);
        let mut app = app("en-US", Some(&scan));
        app.live.track_processes = true;
        for _ in 0..40 {
            app.live.sample();
            std::thread::sleep(Duration::from_millis(400));
        }
        let dark = cpui::Appearance::Dark;
        let shots = [
            ("overview", dark, Page::Overview, (1320.0, 880.0), DeviceView::Tree),
            ("overview-light", cpui::Appearance::Light, Page::Overview, (1320.0, 880.0), DeviceView::Tree),
            ("processor", dark, Page::Processor, (1320.0, 880.0), DeviceView::Tree),
            ("memory", dark, Page::Memory, (1320.0, 880.0), DeviceView::Tree),
            ("storage", dark, Page::Storage, (1320.0, 880.0), DeviceView::Tree),
            ("graphics", dark, Page::Graphics, (1320.0, 880.0), DeviceView::Tree),
            ("devices-map", dark, Page::Devices, (1320.0, 880.0), DeviceView::Map),
            ("devices-categories", dark, Page::Devices, (1320.0, 880.0), DeviceView::Categories),
            ("sensors", dark, Page::Sensors, (1320.0, 880.0), DeviceView::Tree),
            ("activity", dark, Page::Activity, (1320.0, 880.0), DeviceView::Tree),
            ("narrow", dark, Page::Overview, (640.0, 1000.0), DeviceView::Tree),
            ("narrow-processor", dark, Page::Processor, (640.0, 1000.0), DeviceView::Tree),
        ];
        for (name, appearance, page, (width, height), view) in shots {
            app.settings.device_view = view;
            app.page = page;
            let (light, dark) = theme::themes();
            let theme = if appearance == cpui::Appearance::Light { light } else { dark };
            let mut target = cpui::Offscreen::new(width, height, 1.0).expect("offscreen");
            let mut ctx = cpui::Context::new(cpui::Theme { motion: 0.0, ..theme });
            for _ in 0..4 {
                ctx.frame(&mut target, &mut app);
            }
            let snap = target.snapshot();
            let mut out = format!("P6\n{} {}\n255\n", snap.width, snap.height).into_bytes();
            for px in &snap.pixels {
                out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
            }
            std::fs::write(format!("{dir}/{name}.ppm"), out).expect("write");
        }
    }
}

mod baseline;
mod cards;
mod categories;
mod charts;
mod export;
mod graph;
mod monitoring;
mod overview;
mod page;
mod pages;
mod report;
mod sections;
mod sidebar;
mod theme;
mod widgets;

use std::collections::HashMap;
use std::process::ExitCode;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use cpui::{App, IconName, Options, Shortcut, Style, Ui, t};

use crate::i18n;
use crate::live::Live;
use crate::scan::nvme::Health;
use crate::scan::{self, Scan, SmbiosError};
use crate::settings::Settings;
use page::Page;
use widgets::icon_chip;

const USB_DEPTH: usize = 8;
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const ICON: &[u8] = include_bytes!("../../assets/icons/png/256.png");

type ScanResult = Result<(Scan, Option<Vec<u8>>), SmbiosError>;

pub fn run() -> ExitCode {
    let settings = Settings::load();
    i18n::install(&settings.language);
    let (light, dark) = theme::themes();
    let mut options =
        Options::new(i18n::text("app-title")).size(1320, 880).min_size(960, 640).themes(light, dark).appearance(settings.appearance);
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
    selected: Option<usize>,
    query: String,
    show_bridges: bool,
    graph: graph::GraphState,
    category_filter: Option<categories::Category>,
    usb_graph: graph::GraphState,
    health: HashMap<String, Health>,
    health_pending: Option<Receiver<HealthResult>>,
    health_checked: bool,
    baseline: Option<baseline::Baseline>,
    settings: Settings,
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
            selected: None,
            query: String::new(),
            show_bridges: false,
            graph: graph::GraphState::default(),
            category_filter: None,
            usb_graph: graph::GraphState::with_depth(USB_DEPTH),
            health: scan::read_health().into_iter().collect(),
            health_pending: None,
            health_checked: false,
            baseline: baseline::load(),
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
            }
            Err(error) => drop(ui.toast(t!("toast-baseline-failed")).description(error.to_string()).danger()),
        }
    }

    fn export_report(&self, ui: &mut Ui<'_>, scan: &Scan) {
        match report::write_report(&scan.root, &self.live) {
            Ok(path) => {
                ui.toast(t!("toast-report-saved")).description(path.display().to_string()).success();
                let _ = std::process::Command::new("xdg-open").arg(&path).spawn();
            }
            Err(error) => drop(ui.toast(t!("toast-export-failed")).description(error.to_string()).danger()),
        }
    }

    fn sample(&mut self, ui: &mut Ui<'_>) {
        self.live.track_processes = self.page == Page::Activity;
        let now = ui.elapsed();
        if now.saturating_sub(self.last_sample) >= SAMPLE_INTERVAL {
            self.last_sample = now;
            self.live.sample();
        }
        ui.request_repaint_after(SAMPLE_INTERVAL);
    }

    fn shortcuts(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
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
        ui.row().w_fill().gap(16).items_center().children(|ui| {
            icon_chip(ui, page.icon(), page.color(), 24.0);
            ui.column().w_fill().gap(2).children(|ui| {
                ui.title(t!(page.id()));
                let subtitle = match page {
                    Page::Overview => format!("{} · {}", self.live.os, self.live.kernel),
                    _ => i18n::text(&format!("{}.subtitle", page.id())),
                };
                ui.text(subtitle).muted();
            });
            if self.busy() {
                ui.spinner();
            }
            let refresh = ui.button(t!("action-rescan")).icon(IconName::Refresh).outline().disabled(self.busy());
            if refresh.tooltip(t!("action-rescan.tooltip")).clicked() {
                self.start_scan(ui, false);
            }
            if let Some(scan) = scan {
                if !scan.smbios {
                    let read = ui.button(t!("action-smbios")).icon(IconName::Key).primary().disabled(self.busy());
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
                    ui.text(t!("scanning")).muted();
                });
                let radius = ui.theme().radius_lg;
                for _ in 0..3 {
                    ui.skeleton().h(110).rounded(radius);
                }
            });
            return;
        };
        if !scan.smbios && matches!(self.page, Page::Memory | Page::System) {
            ui.alert(t!("alert-partial")).title(t!("alert-partial.title"));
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
            Page::System => self.system(ui, scan),
        }
    }
}

impl App for HwApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.started {
            self.started = true;
            self.start_scan(ui, false);
        }
        self.poll(ui);
        self.poll_health(ui);
        self.sample(ui);
        let scan = self.scan.take();
        self.shortcuts(ui, scan.as_ref());
        let border = ui.theme().border;
        ui.row().fill().children(|ui| {
            self.sidebar(ui, scan.as_ref());
            ui.container(Style::default().w(1).h_fill().bg(border));
            ui.scroll().fill().children(|ui| {
                ui.column().w_fill().px(36).py(28).gap(24).children(|ui| {
                    self.header(ui, scan.as_ref());
                    self.body(ui, scan.as_ref());
                });
            });
        });
        self.scan = scan;
    }
}

fn error_text(error: &SmbiosError) -> String {
    match error {
        SmbiosError::Cancelled => i18n::text("error-cancelled"),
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
            let mut graph = app(language, Some(&scan));
            graph.page = Page::Devices;
            graph.settings.device_view = crate::settings::DeviceView::Graph;
            let labels = screen.render(&mut graph);
            assert!(labels.iter().any(|l| l == &i18n::text("graph-hint")), "{language}: graph view missing");
            graph.selected = scan.root.flatten().last().map(|n| n.idx);
            graph.graph.locate();
            assert!(!screen.render(&mut graph).iter().any(|l| l == &i18n::text("tree-select")), "{language}: graph detail missing");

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
        let mut disk = crate::model::Node::new(crate::model::Class::Disk, "disk");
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
        assert!(labels.iter().any(|l| l == "Tctl"));
        assert!(labels.iter().any(|l| l == &i18n::text("sensors-batteries")));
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
}

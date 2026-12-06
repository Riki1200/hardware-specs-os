use cpui::{Appearance, IconName, Style, Ui, t};

use super::HwApp;
use super::layout;
use super::page::Page;
use super::widgets::icon_chip;
use crate::i18n::{self, LANGUAGES};
use crate::model::Node;
use crate::scan::Scan;
use crate::settings::Refresh;

const WIDTH: f32 = 256.0;
const COMPACT_WIDTH: f32 = 68.0;
pub const SETTINGS_DIALOG: &str = "settings";

impl HwApp {
    pub(super) fn sidebar(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        let forced = layout::compact_window(ui);
        let compact = if forced { !self.sidebar_peek } else { self.settings.compact_sidebar };
        if compact {
            self.compact_sidebar(ui);
        } else {
            let before = self.page;
            self.full_sidebar(ui, scan);
            if forced && self.page != before {
                self.sidebar_peek = false;
            }
        }
        self.settings_sheet(ui);
    }

    fn full_sidebar(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        let t = ui.theme();
        let nodes: Vec<&Node> = scan.map(|s| s.root.flatten()).unwrap_or_default();
        let before = self.page;
        let mut toggle = false;
        ui.column().w(WIDTH).h_fill().p(14).gap(2).bg(t.surface).children(|ui| {
            ui.row().w_fill().gap(12).items_center().px(6).pt(6).pb(14).children(|ui| {
                icon_chip(ui, IconName::Cpu, t.accent, 20.0);
                ui.column().w_fill().gap(0).children(|ui| {
                    ui.text(t!("app-title")).font_bold().text_size(17);
                    ui.text(&self.live.hostname).text_sm().muted().truncate();
                });
            });
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.column().w_fill().gap(2).children(|ui| {
                    for page in Page::ALL {
                        if let Some(section) = page.section() {
                            ui.sidebar_label(t!(section));
                        }
                        let item = ui.sidebar_item(&mut self.page, page, t!(page.id())).icon(page.icon());
                        if scan.is_some() && page.counted() {
                            item.badge(page.count(&nodes));
                        }
                    }
                });
            });
            ui.separator();
            ui.row().w_fill().gap(8).items_center().p(6).children(|ui| {
                let settings = ui.button(t!("action-settings")).icon(IconName::Settings).icon_only().small().ghost();
                if settings.tooltip(t!("action-settings.tooltip")).clicked() {
                    ui.open_dialog(SETTINGS_DIALOG);
                }
                let collapse = ui.button(t!("action-sidebar")).icon(IconName::SidebarCollapsed).icon_only().small().ghost();
                toggle = collapse.tooltip(t!("action-sidebar")).clicked();
                ui.spacer();
                match scan {
                    Some(scan) if scan.smbios => drop(ui.badge(t!("status-smbios")).success().icon(IconName::ShieldCheck)),
                    Some(_) => drop(ui.badge(t!("status-no-smbios")).warning().icon(IconName::Shield)),
                    None => {}
                }
            });
        });
        if self.page != before {
            self.query.clear();
        }
        if toggle {
            self.toggle_sidebar(ui);
        }
    }

    fn compact_sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let mut toggle = false;
        ui.column().w(COMPACT_WIDTH).h_fill().py(14).gap(6).items_center().bg(t.surface).children(|ui| {
            let expand = ui.button(t!("action-sidebar")).icon(IconName::Sidebar).icon_only().ghost();
            toggle = expand.tooltip(t!("action-sidebar")).clicked();
            ui.separator();
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.column().w_fill().gap(4).items_center().children(|ui| {
                    for page in Page::ALL {
                        if page.section().is_some() {
                            ui.container(Style::default().w(28).h(1).bg(t.border));
                        }
                        let button = ui.button(t!(page.id())).icon(page.icon()).icon_only();
                        let button = if self.page == page { button.primary() } else { button.ghost() };
                        if button.tooltip(t!(page.id())).clicked() && self.page != page {
                            self.page = page;
                            self.query.clear();
                        }
                    }
                });
            });
            let settings = ui.button(t!("action-settings")).icon(IconName::Settings).icon_only().ghost();
            if settings.tooltip(t!("action-settings.tooltip")).clicked() {
                ui.open_dialog(SETTINGS_DIALOG);
            }
        });
        if toggle {
            self.toggle_sidebar(ui);
        }
    }

    pub(super) fn toggle_sidebar(&mut self, ui: &mut Ui<'_>) {
        if layout::compact_window(ui) {
            self.sidebar_peek = !self.sidebar_peek;
            return;
        }
        self.settings.compact_sidebar = !self.settings.compact_sidebar;
        self.save_settings(ui);
    }

    fn settings_sheet(&mut self, ui: &mut Ui<'_>) {
        let mut changed = false;
        ui.sheet(SETTINGS_DIALOG).title(t!("settings-title")).description(t!("settings-description")).children(|ui| {
            ui.column().w_fill().gap(18).children(|ui| {
                field(ui, "settings-language", |ui| {
                    let languages: Vec<(String, &str)> = LANGUAGES.iter().map(|(tag, name)| ((*tag).to_string(), *name)).collect();
                    if ui.select(&mut self.settings.language, &languages).w_fill().changed() {
                        ui.set_language(&self.settings.language);
                        ui.set_title(t!("app-title"));
                        changed = true;
                    }
                });
                field(ui, "settings-appearance", |ui| {
                    let appearances = [
                        (Appearance::System, i18n::text("appearance-system")),
                        (Appearance::Light, i18n::text("appearance-light")),
                        (Appearance::Dark, i18n::text("appearance-dark")),
                    ];
                    if ui.select(&mut self.settings.appearance, &appearances).w_fill().changed() {
                        ui.set_appearance(self.settings.appearance);
                        changed = true;
                    }
                });
                field(ui, "settings-refresh", |ui| {
                    let rates: Vec<(Refresh, String)> =
                        Refresh::ALL.into_iter().map(|r| (r, i18n::text(&format!("refresh-{}", r.name())))).collect();
                    changed |= ui.select(&mut self.settings.refresh, &rates).w_fill().changed();
                    ui.text(t!("settings-refresh.description")).text_sm().muted();
                });
                field(ui, "settings-detail", |ui| {
                    let levels = [(false, i18n::text("detail-simple")), (true, i18n::text("detail-expert"))];
                    changed |= ui.select(&mut self.settings.expert, &levels).w_fill().changed();
                    ui.text(t!("settings-detail.description")).text_sm().muted();
                });
                changed |= ui.switch(&mut self.settings.alerts, t!("settings-alerts")).changed();
                ui.text(t!("settings-alerts.description")).text_sm().muted();
                changed |= ui.switch(&mut self.settings.compact_sidebar, t!("settings-compact")).changed();
                ui.separator();
                ui.text(t!("settings-shortcuts")).font_semibold();
                for (keys, action) in
                    [("Ctrl+K", "palette-title"), ("Ctrl+R", "action-rescan"), ("Ctrl+E", "action-export"), ("Ctrl+B", "action-sidebar")]
                {
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        ui.kbd(keys);
                        ui.text(t!(action)).text_sm();
                    });
                }
            });
            ui.spacer();
            if ui.button(t!("settings-done")).primary().w_fill().clicked() {
                ui.close_dialog(SETTINGS_DIALOG);
            }
        });
        if changed {
            self.save_settings(ui);
        }
    }

    pub(super) fn save_settings(&self, ui: &mut Ui<'_>) {
        if let Err(error) = self.settings.save() {
            ui.toast(t!("toast-settings-failed")).description(error.to_string()).danger();
        }
    }
}

fn field(ui: &mut Ui<'_>, label: &str, content: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().gap(6).children(|ui| {
        ui.text(t!(label)).text_sm().font_medium();
        content(ui);
    });
}

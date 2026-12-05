use cpui::{Appearance, IconName, Ui, t};

use super::HwApp;
use super::page::Page;
use super::widgets::icon_chip;
use crate::i18n::{self, LANGUAGES};
use crate::model::Node;
use crate::scan::Scan;

const WIDTH: f32 = 256.0;

impl HwApp {
    pub(super) fn sidebar(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        let t = ui.theme();
        let nodes: Vec<&Node> = scan.map(|s| s.root.flatten()).unwrap_or_default();
        ui.column().w(WIDTH).h_fill().p(14).gap(2).bg(t.surface).children(|ui| {
            ui.row().w_fill().gap(12).items_center().px(6).pt(6).pb(14).children(|ui| {
                icon_chip(ui, IconName::Cpu, t.accent, 20.0);
                ui.column().gap(0).children(|ui| {
                    ui.text(t!("app-title")).font_bold().text_size(17);
                    ui.text(&self.live.hostname).text_sm().muted().truncate();
                });
            });
            for page in Page::ALL {
                if let Some(section) = page.section() {
                    ui.sidebar_label(t!(section));
                }
                let item = ui.sidebar_item(&mut self.page, page, t!(page.id())).icon(page.icon());
                if scan.is_some() && page != Page::Overview {
                    item.badge(page.count(&nodes));
                }
            }
            ui.spacer();
            ui.separator();
            self.preferences(ui, scan);
        });
    }

    fn preferences(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) {
        ui.column().w_fill().gap(10).p(6).children(|ui| {
            ui.text(t!("settings-language")).text_sm().muted();
            let languages: Vec<(String, &str)> = LANGUAGES.iter().map(|(tag, name)| ((*tag).to_string(), *name)).collect();
            if ui.select(&mut self.settings.language, &languages).w_fill().changed() {
                ui.set_language(&self.settings.language);
                ui.set_title(t!("app-title"));
                self.save_settings(ui);
            }
            ui.text(t!("settings-appearance")).text_sm().muted();
            let appearances = [
                (Appearance::System, i18n::text("appearance-system")),
                (Appearance::Light, i18n::text("appearance-light")),
                (Appearance::Dark, i18n::text("appearance-dark")),
            ];
            if ui.select(&mut self.settings.appearance, &appearances).w_fill().changed() {
                ui.set_appearance(self.settings.appearance);
                self.save_settings(ui);
            }
            match scan {
                Some(scan) if scan.smbios => drop(ui.badge(t!("status-smbios")).success().icon(IconName::ShieldCheck)),
                Some(_) => drop(ui.badge(t!("status-no-smbios")).warning().icon(IconName::Shield)),
                None => {}
            }
        });
    }

    pub(super) fn save_settings(&self, ui: &mut Ui<'_>) {
        if let Err(error) = self.settings.save() {
            ui.toast(t!("toast-settings-failed")).description(error.to_string()).danger();
        }
    }
}

use cpui::{CursorIcon, IconName, Key, Ui, t};

use super::HwApp;
use super::page::Page;
use super::theme::class_icon;
use crate::i18n;
use crate::model::Node;
use crate::scan::Scan;

pub const DIALOG: &str = "palette";
const SHOWN: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Rescan,
    ReadSmbios,
    CheckHealth,
    ExportJson,
    Report,
    CopySummary,
    ToggleSidebar,
    ToggleDetail,
    Settings,
    Benchmark,
    Compare,
}

impl Action {
    const ALL: [Action; 11] = [
        Action::Rescan,
        Action::ReadSmbios,
        Action::CheckHealth,
        Action::ExportJson,
        Action::Report,
        Action::CopySummary,
        Action::Benchmark,
        Action::Compare,
        Action::ToggleDetail,
        Action::ToggleSidebar,
        Action::Settings,
    ];

    const fn id(self) -> &'static str {
        match self {
            Action::Rescan => "action-rescan",
            Action::ReadSmbios => "action-smbios",
            Action::CheckHealth => "health-check",
            Action::ExportJson => "action-export",
            Action::Report => "action-report",
            Action::CopySummary => "action-copy",
            Action::ToggleSidebar => "action-sidebar",
            Action::ToggleDetail => "action-detail",
            Action::Settings => "action-settings",
            Action::Benchmark => "bench-run",
            Action::Compare => "compare-open",
        }
    }

    const fn icon(self) -> IconName {
        match self {
            Action::Rescan => IconName::Refresh,
            Action::ReadSmbios => IconName::Key,
            Action::CheckHealth => IconName::ShieldCheck,
            Action::ExportJson => IconName::Download,
            Action::Report => IconName::FileText,
            Action::CopySummary => IconName::Copy,
            Action::ToggleSidebar => IconName::Sidebar,
            Action::ToggleDetail => IconName::Layers,
            Action::Settings => IconName::Settings,
            Action::Benchmark => IconName::Rocket,
            Action::Compare => IconName::Compare,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Page(Page),
    Device(Page, usize),
    Action(Action),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub label: String,
    pub detail: String,
    pub icon: IconName,
    pub target: Target,
}

pub fn device_page(node: &Node) -> Page {
    Page::ALL.into_iter().find(|p| !matches!(p, Page::Overview | Page::Devices) && p.includes(node)).unwrap_or(Page::Devices)
}

pub fn entries(root: Option<&Node>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Page::ALL
        .into_iter()
        .map(|page| Entry {
            label: i18n::text(page.id()),
            detail: i18n::text("palette-page"),
            icon: page.icon(),
            target: Target::Page(page),
        })
        .collect();
    let privileged = crate::platform::privileged_reads();
    let available = Action::ALL.into_iter().filter(|a| privileged || !matches!(a, Action::ReadSmbios | Action::CheckHealth));
    entries.extend(available.map(|action| Entry {
        label: i18n::text(action.id()),
        detail: i18n::text("palette-action"),
        icon: action.icon(),
        target: Target::Action(action),
    }));
    if let Some(root) = root {
        entries.extend(root.flatten().into_iter().filter(|n| n.idx != 0 && !n.is_evdev()).map(|node| {
            let page = device_page(node);
            let detail = [node.vendor.as_deref(), node.logicalname.first().map(String::as_str)]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            Entry { label: node.title().to_string(), detail, icon: class_icon(node.class), target: Target::Device(page, node.idx) }
        }));
    }
    entries
}

fn score(entry: &Entry, query: &str) -> Option<u32> {
    let label = entry.label.to_lowercase();
    let detail = entry.detail.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return matches!(entry.target, Target::Page(_)).then_some(1);
    }
    let mut total = 0;
    for word in words {
        total += if label.starts_with(word) {
            8
        } else if label.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(word)) {
            5
        } else if label.contains(word) {
            3
        } else if detail.contains(word) {
            1
        } else {
            return None;
        };
    }
    let bonus = match entry.target {
        Target::Page(_) => 2,
        Target::Action(_) => 1,
        Target::Device(..) => 0,
    };
    Some(total + bonus)
}

pub fn search<'e>(entries: &'e [Entry], query: &str) -> Vec<&'e Entry> {
    let query = query.trim().to_lowercase();
    let mut ranked: Vec<(u32, usize, &Entry)> = entries.iter().enumerate().filter_map(|(i, e)| Some((score(e, &query)?, i, e))).collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut seen = std::collections::HashSet::new();
    ranked.into_iter().filter(|(_, _, e)| seen.insert((e.label.clone(), e.detail.clone()))).take(SHOWN).map(|(_, _, e)| e).collect()
}

impl HwApp {
    pub(super) fn palette(&mut self, ui: &mut Ui<'_>, scan: Option<&Scan>) -> Option<Target> {
        if !ui.is_dialog_open(DIALOG) {
            return None;
        }
        let entries = entries(scan.map(|s| &s.root));
        let mut chosen = None;
        let t = ui.theme();
        ui.dialog(DIALOG).title(t!("palette-title")).children(|ui| {
            let before = self.palette_query.clone();
            ui.text_input(&mut self.palette_query).placeholder(t!("palette-placeholder")).icon(IconName::Search).autofocus();
            if before != self.palette_query {
                self.palette_index = 0;
            }
            let results = search(&entries, &self.palette_query);
            if results.is_empty() {
                ui.text(t!("palette-empty")).text_sm().muted();
                return;
            }
            if ui.key_pressed(Key::Down) {
                self.palette_index = (self.palette_index + 1) % results.len();
            }
            if ui.key_pressed(Key::Up) {
                self.palette_index = (self.palette_index + results.len() - 1) % results.len();
            }
            self.palette_index = self.palette_index.min(results.len() - 1);
            if ui.key_pressed(Key::Enter) {
                chosen = Some(results[self.palette_index].target);
            }
            let width = (ui.window_size().0 - 80.0).clamp(260.0, 520.0);
            ui.column().w(width).gap(2).children(|ui| {
                for (i, entry) in results.iter().enumerate() {
                    let active = i == self.palette_index;
                    let (_, response) = ui
                        .row()
                        .w_fill()
                        .px(10)
                        .py(8)
                        .gap(12)
                        .items_center()
                        .rounded(t.radius)
                        .when(active, |s| s.bg(t.accent.alpha(0.14)))
                        .hover(|s| s.bg(t.muted))
                        .children_with_response(|ui| {
                            ui.icon(entry.icon).size(16).text_color(if active { t.accent } else { t.muted_foreground });
                            ui.column().w_fill().gap(0).children(|ui| {
                                ui.text(&entry.label).font_medium().truncate().w_fill();
                                if !entry.detail.is_empty() {
                                    ui.text(&entry.detail).text_sm().muted().truncate().w_fill();
                                }
                            });
                            if active {
                                ui.kbd("↵");
                            }
                        });
                    if response.hovered() {
                        ui.set_cursor(CursorIcon::Pointer);
                    }
                    if response.clicked() {
                        chosen = Some(entry.target);
                    }
                }
            });
            ui.row().gap(12).items_center().children(|ui| {
                ui.kbd("↑↓");
                ui.text(t!("palette-move")).text_sm().muted();
                ui.kbd("↵");
                ui.text(t!("palette-open")).text_sm().muted();
                ui.kbd("Esc");
                ui.text(t!("palette-close")).text_sm().muted();
            });
        });
        if chosen.is_some() {
            ui.close_dialog(DIALOG);
            self.palette_query.clear();
            self.palette_index = 0;
        }
        chosen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Class;

    fn entry(label: &str, detail: &str, target: Target) -> Entry {
        Entry { label: label.into(), detail: detail.into(), icon: IconName::Cpu, target }
    }

    #[test]
    fn ranks_prefix_matches_first_and_requires_every_word() {
        let entries = vec![
            entry("Network adapter", "Intel", Target::Device(Page::Network, 5)),
            entry("Network", "Page", Target::Page(Page::Network)),
            entry("Wireless keyboard", "Logitech", Target::Device(Page::Peripherals, 9)),
        ];
        let found: Vec<&str> = search(&entries, "net").iter().map(|e| e.label.as_str()).collect();
        assert_eq!(found, vec!["Network", "Network adapter"]);
        let found: Vec<&str> = search(&entries, "keyboard logi").iter().map(|e| e.label.as_str()).collect();
        assert_eq!(found, vec!["Wireless keyboard"]);
        assert!(search(&entries, "gpu").is_empty());
        let pages: Vec<&str> = search(&entries, "  ").iter().map(|e| e.label.as_str()).collect();
        assert_eq!(pages, vec!["Network"]);
    }

    #[test]
    fn sends_devices_to_their_page() {
        let mut gpu = Node::new(Class::Display, "display");
        gpu.product = Some("Radeon RX".into());
        assert_eq!(device_page(&gpu), Page::Graphics);
        assert_eq!(device_page(&Node::new(Class::Bridge, "pci")), Page::Devices);
        let mut root = Node::new(Class::System, "computer");
        root.children = vec![gpu];
        root.number(0);
        let all = entries(Some(&root));
        assert!(all.iter().any(|e| e.label == "Radeon RX" && e.target == Target::Device(Page::Graphics, 1)));
        assert!(all.iter().any(|e| e.target == Target::Action(Action::Rescan)));
    }
}

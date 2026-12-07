use std::collections::HashSet;

use cpui::{CursorIcon, IconName, Ui, t};

use super::cards::{copy_menu, node_icon, node_name};
use super::layout::Responsive;
use super::theme::class_color;
use super::widgets::icon_chip;
use crate::i18n;
use crate::model::{Class, Node};

const TILE_MIN_WIDTH: f32 = 230.0;

#[derive(Debug, Default)]
pub struct MapState {
    collapsed: HashSet<usize>,
}

impl MapState {
    pub fn expand_all(&mut self) {
        self.collapsed.clear();
    }

    pub fn collapse_all(&mut self, root: &Node, show_bridges: bool) {
        self.collapsed = groups(root, show_bridges).into_iter().filter(|&idx| idx != root.idx).collect();
    }

    pub fn is_open(&self, idx: usize) -> bool {
        !self.collapsed.contains(&idx)
    }

    fn toggle(&mut self, idx: usize) {
        if !self.collapsed.remove(&idx) {
            self.collapsed.insert(idx);
        }
    }
}

pub fn visible_children(node: &Node, show_bridges: bool) -> Vec<&Node> {
    let mut out = Vec::new();
    for child in &node.children {
        if child.class == Class::Bridge && !show_bridges {
            out.extend(visible_children(child, show_bridges));
        } else {
            out.push(child);
        }
    }
    out
}

pub fn descendants(node: &Node, show_bridges: bool) -> usize {
    visible_children(node, show_bridges).into_iter().map(|c| 1 + descendants(c, show_bridges)).sum()
}

fn groups(root: &Node, show_bridges: bool) -> Vec<usize> {
    let children = visible_children(root, show_bridges);
    if children.is_empty() {
        return Vec::new();
    }
    let mut out = vec![root.idx];
    for child in children {
        out.extend(groups(child, show_bridges));
    }
    out
}

pub fn relevant(root: &Node, query: &str, show_bridges: bool) -> HashSet<usize> {
    fn visit(node: &Node, query: &str, show_bridges: bool, out: &mut HashSet<usize>) -> bool {
        let mut found = node.matches(query);
        for child in visible_children(node, show_bridges) {
            found |= visit(child, query, show_bridges, out);
        }
        if found {
            out.insert(node.idx);
        }
        found
    }
    let mut out = HashSet::new();
    visit(root, query, show_bridges, &mut out);
    out
}

fn subtitle(node: &Node) -> String {
    let mut parts = vec![i18n::class_name(node.class)];
    if let Some(speed) = node.config("speed") {
        parts.push(speed.to_string());
    } else if let Some(vendor) = &node.vendor {
        parts.push(vendor.clone());
    }
    parts.join(" · ")
}

struct Map<'s> {
    state: &'s mut MapState,
    selected: Option<usize>,
    keep: Option<HashSet<usize>>,
    show_bridges: bool,
    clicked: Option<usize>,
}

impl Map<'_> {
    fn children<'n>(&self, node: &'n Node) -> Vec<&'n Node> {
        let children = visible_children(node, self.show_bridges);
        match &self.keep {
            Some(keep) => children.into_iter().filter(|c| keep.contains(&c.idx)).collect(),
            None => children,
        }
    }

    fn group(&mut self, ui: &mut Ui<'_>, node: &Node, depth: usize) {
        let children = self.children(node);
        if children.is_empty() {
            self.tile(ui, node);
            return;
        }
        let color = class_color(node.class);
        let open = self.keep.is_some() || self.state.is_open(node.idx);
        let shown = ui.animate(("map-open", node.idx), if open { 1.0 } else { 0.0 });
        let selected = self.selected == Some(node.idx);
        let t = ui.theme();
        let border = if selected { color.alpha(0.8) } else { color.alpha(0.22) };
        let background = if depth == 0 { t.surface } else { color.alpha(0.035) };
        let count = descendants(node, self.show_bridges);
        ui.column().w_fill().gap(10).p(12).rounded(t.radius_lg).bg(background).border(1, border).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                let chevron = if open { IconName::ChevronDown } else { IconName::ChevronRight };
                let label = i18n::text(if open { "map-collapse" } else { "map-expand" });
                if ui.button(&label).icon(chevron).ghost().small().icon_only().tooltip(&label).clicked() {
                    self.state.toggle(node.idx);
                }
                let (_, header) = ui
                    .row()
                    .w_fill()
                    .gap(10)
                    .items_center()
                    .px(6)
                    .py(4)
                    .rounded(8)
                    .bg(if selected { color.alpha(0.14) } else { color.alpha(0.0) })
                    .hover(|s| s.bg(color.alpha(0.1)))
                    .children_with_response(|ui| {
                        icon_chip(ui, node_icon(node), color, 14.0);
                        ui.column().w_fill().gap(1).children(|ui| {
                            ui.text(node_name(node)).font_semibold().truncate().w_fill();
                            ui.text(subtitle(node)).text_sm().muted().truncate().w_fill();
                        });
                        ui.badge(t!("map-devices", count = count));
                    });
                if header.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                copy_menu(ui, &header, node);
                if header.clicked() {
                    self.clicked = Some(node.idx);
                }
                if header.double_clicked() {
                    self.state.toggle(node.idx);
                }
            });
            if shown <= 0.01 {
                return;
            }
            ui.column().w_fill().gap(10).opacity(shown).offset(0, (1.0 - shown) * -6.0).children(|ui| {
                self.contents(ui, children, depth + 1);
            });
        });
    }

    fn contents(&mut self, ui: &mut Ui<'_>, children: Vec<&Node>, depth: usize) {
        let (leaves, nested): (Vec<&Node>, Vec<&Node>) = children.into_iter().partition(|c| self.children(c).is_empty());
        if !leaves.is_empty() {
            ui.fit_grid(TILE_MIN_WIDTH).w_fill().gap(8).children(|ui| {
                for leaf in leaves {
                    ui.key(leaf.idx, |ui| self.tile(ui, leaf));
                }
            });
        }
        for child in nested {
            ui.key(child.idx, |ui| self.group(ui, child, depth));
        }
    }

    fn tile(&mut self, ui: &mut Ui<'_>, node: &Node) {
        let color = class_color(node.class);
        let selected = self.selected == Some(node.idx);
        let t = ui.theme();
        let (background, border) = if selected { (color.alpha(0.16), color.alpha(0.8)) } else { (t.surface, t.border) };
        let name = node_name(node);
        let (_, response) = ui
            .row()
            .w_fill()
            .gap(10)
            .items_center()
            .p(10)
            .rounded(10)
            .bg(background)
            .border(1, border)
            .hover(|s| s.bg(color.alpha(0.1)).border(1, color.alpha(0.55)))
            .children_with_response(|ui| {
                icon_chip(ui, node_icon(node), color, 13.0);
                ui.column().w_fill().gap(1).children(|ui| {
                    ui.text(&name).text_sm().font_medium().truncate().w_fill();
                    ui.text(subtitle(node)).text_sm().muted().truncate().w_fill();
                });
            });
        if response.hovered() {
            ui.set_cursor(CursorIcon::Pointer);
            ui.tooltip(&response, &name);
        }
        copy_menu(ui, &response, node);
        if response.clicked() {
            self.clicked = Some(node.idx);
        }
    }
}

pub struct MapView<'a> {
    pub root: &'a Node,
    pub query: &'a str,
    pub show_bridges: bool,
    pub root_header: bool,
}

pub fn device_map(ui: &mut Ui<'_>, view: MapView<'_>, state: &mut MapState, selected: &mut Option<usize>) {
    let MapView { root, query, show_bridges, root_header } = view;
    let query = query.trim();
    let keep = (!query.is_empty()).then(|| relevant(root, query, show_bridges));
    if keep.as_ref().is_some_and(HashSet::is_empty) {
        super::cards::empty_state(ui, IconName::Search);
        return;
    }
    let mut map = Map { state, selected: *selected, keep, show_bridges, clicked: None };
    ui.key(("map", root.idx), |ui| {
        if root_header {
            map.group(ui, root, 0);
        } else {
            ui.column().w_fill().gap(10).children(|ui| {
                let children = map.children(root);
                map.contents(ui, children, 0);
            });
        }
    });
    if let Some(idx) = map.clicked {
        *selected = Some(idx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> Node {
        let mut root = Node::new(Class::System, "root");
        let mut bridge = Node::new(Class::Bridge, "pci");
        let mut gpu = Node::new(Class::Display, "display");
        gpu.product = Some("Radeon".into());
        let mut usb = Node::new(Class::Bus, "usb");
        usb.children.push(Node::new(Class::Input, "mouse"));
        bridge.children.push(gpu);
        bridge.children.push(usb);
        root.children.push(bridge);
        root.children.push(Node::new(Class::Processor, "cpu"));
        root.number(0);
        root
    }

    fn ids<'a>(nodes: &[&'a Node]) -> Vec<&'a str> {
        nodes.iter().map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn promotes_children_of_hidden_bridges() {
        let root = tree();
        assert_eq!(ids(&visible_children(&root, false)), ["display", "usb", "cpu"]);
        assert_eq!(ids(&visible_children(&root, true)), ["pci", "cpu"]);
        assert_eq!(descendants(&root, false), 4);
        assert_eq!(descendants(&root, true), 5);
    }

    #[test]
    fn keeps_matches_and_their_ancestors() {
        let root = tree();
        let keep = relevant(&root, "mouse", false);
        let kept: HashSet<&str> = root.flatten().into_iter().filter(|n| keep.contains(&n.idx)).map(|n| n.id.as_str()).collect();
        assert_eq!(kept, HashSet::from(["root", "usb", "mouse"]));
    }

    #[test]
    fn collapses_every_group_but_the_root() {
        let root = tree();
        let usb = root.flatten().into_iter().find(|n| n.id == "usb").unwrap().idx;
        let mut state = MapState::default();
        state.collapse_all(&root, false);
        assert!(state.is_open(root.idx));
        assert!(!state.is_open(usb));
        state.toggle(usb);
        assert!(state.is_open(usb));
        state.expand_all();
        assert!(state.collapsed.is_empty());
    }
}

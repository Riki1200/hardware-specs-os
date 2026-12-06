use std::collections::{HashMap, HashSet};
use std::time::Duration;

use cpui::{Color, CursorIcon, Font, LineCap, Painter, Path, Rect, Sizing, StrokeStyle, Ui};

use super::theme::{class_color, class_icon};
use crate::i18n;
use crate::model::{Class, Node};

const NODE_WIDTH: f32 = 232.0;
const NODE_HEIGHT: f32 = 54.0;
const COLUMN: f32 = 300.0;
const ROW: f32 = 66.0;
const MARGIN: f32 = 48.0;
const BADGE_WIDTH: f32 = 34.0;
const BADGE_HEIGHT: f32 = 20.0;
const BADGE_GAP: f32 = 8.0;
const DEFAULT_DEPTH: usize = 2;
const MIN_ZOOM: f32 = 0.25;
const FIT_MIN_ZOOM: f32 = 0.75;
const TEXT_MIN_ZOOM: f32 = 0.3;
const MAX_ZOOM: f32 = 2.5;
pub const ZOOM_STEP: f32 = 1.25;
const CLICK_SLOP: f32 = 4.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub idx: usize,
    pub parent: Option<usize>,
    pub depth: usize,
    pub x: f32,
    pub y: f32,
    pub hidden: usize,
    pub expandable: bool,
    pub open: bool,
}

impl Placed {
    fn contains(&self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x <= self.x + NODE_WIDTH && y >= self.y && y <= self.y + NODE_HEIGHT
    }

    fn badge(&self) -> Rect {
        Rect::new(self.x + NODE_WIDTH + BADGE_GAP, self.y + (NODE_HEIGHT - BADGE_HEIGHT) / 2.0, BADGE_WIDTH, BADGE_HEIGHT)
    }

    fn badge_contains(&self, (x, y): (f32, f32)) -> bool {
        let badge = self.badge();
        self.expandable && x >= badge.x && x <= badge.x + badge.w && y >= badge.y && y <= badge.y + badge.h
    }
}

#[derive(Debug, Default)]
pub struct Layout {
    pub nodes: Vec<Placed>,
    pub width: f32,
    pub height: f32,
}

impl Layout {
    pub fn hit(&self, point: (f32, f32)) -> Option<usize> {
        self.nodes.iter().position(|n| n.contains(point) || n.badge_contains(point))
    }

    fn path_to_root(&self, index: usize) -> HashSet<usize> {
        let mut path = HashSet::new();
        let mut current = Some(index);
        while let Some(i) = current {
            path.insert(i);
            current = self.nodes[i].parent;
        }
        path
    }
}

pub fn fitted_height(root: &Node, state: &GraphState, show_bridges: bool) -> f32 {
    let graph = layout(root, show_bridges, &|node, depth| state.is_open(node, depth, &HashSet::new()));
    graph.height * FIT_MIN_ZOOM + 2.0 * MARGIN
}

pub fn layout(root: &Node, show_bridges: bool, open: &dyn Fn(&Node, usize) -> bool) -> Layout {
    let mut nodes = Vec::new();
    let mut rows = 0usize;
    place(root, None, 0, show_bridges, open, &mut nodes, &mut rows);
    let width = nodes.iter().map(|n| n.x).fold(0.0, f32::max) + NODE_WIDTH + BADGE_GAP + BADGE_WIDTH;
    let height = rows.saturating_sub(1) as f32 * ROW + NODE_HEIGHT;
    Layout { nodes, width, height }
}

fn visible_children<'a>(node: &'a Node, show_bridges: bool, out: &mut Vec<&'a Node>) {
    for child in &node.children {
        if child.class == Class::Bridge && !show_bridges {
            visible_children(child, show_bridges, out);
        } else {
            out.push(child);
        }
    }
}

fn descendants(node: &Node, show_bridges: bool) -> usize {
    let mut children = Vec::new();
    visible_children(node, show_bridges, &mut children);
    children.iter().map(|c| 1 + descendants(c, show_bridges)).sum()
}

fn place(
    node: &Node,
    parent: Option<usize>,
    depth: usize,
    show_bridges: bool,
    open: &dyn Fn(&Node, usize) -> bool,
    nodes: &mut Vec<Placed>,
    rows: &mut usize,
) -> f32 {
    let mut children = Vec::new();
    visible_children(node, show_bridges, &mut children);
    let index = nodes.len();
    let expandable = !children.is_empty();
    let is_open = expandable && open(node, depth);
    nodes.push(Placed { idx: node.idx, parent, depth, x: depth as f32 * COLUMN, y: 0.0, hidden: 0, expandable, open: is_open });
    let y = if is_open {
        let ys: Vec<f32> = children.iter().map(|c| place(c, Some(index), depth + 1, show_bridges, open, nodes, rows)).collect();
        (ys[0] + ys[ys.len() - 1]) / 2.0
    } else {
        nodes[index].hidden = children.iter().map(|c| 1 + descendants(c, show_bridges)).sum();
        let y = *rows as f32 * ROW;
        *rows += 1;
        y
    };
    nodes[index].y = y;
    y
}

pub fn ancestors_of(root: &Node, matches: &dyn Fn(&Node) -> bool) -> HashSet<usize> {
    fn visit(node: &Node, matches: &dyn Fn(&Node) -> bool, out: &mut HashSet<usize>) -> bool {
        let mut found = false;
        for child in &node.children {
            found |= visit(child, matches, out);
        }
        if found {
            out.insert(node.idx);
        }
        found || matches(node)
    }
    let mut out = HashSet::new();
    visit(root, matches, &mut out);
    out
}

struct Drag {
    last: (f32, f32),
    moved: f32,
}

pub struct GraphState {
    zoom: f32,
    offset: (f32, f32),
    viewport: (f32, f32),
    expanded: HashMap<usize, bool>,
    drag: Option<Drag>,
    fit_pending: bool,
    locate_pending: bool,
    depth: usize,
}

impl Default for GraphState {
    fn default() -> GraphState {
        GraphState {
            zoom: 1.0,
            offset: (MARGIN, MARGIN),
            viewport: (0.0, 0.0),
            expanded: HashMap::new(),
            drag: None,
            fit_pending: true,
            locate_pending: false,
            depth: DEFAULT_DEPTH,
        }
    }
}

impl GraphState {
    pub fn with_depth(depth: usize) -> GraphState {
        GraphState { depth, ..GraphState::default() }
    }

    pub fn is_open(&self, node: &Node, depth: usize, forced: &HashSet<usize>) -> bool {
        self.expanded.get(&node.idx).copied().unwrap_or(depth < self.depth || forced.contains(&node.idx))
    }

    pub fn toggle(&mut self, placed: &Placed) {
        self.expanded.insert(placed.idx, !placed.open);
    }

    pub fn expand_all(&mut self, root: &Node) {
        self.expanded.extend(root.flatten().into_iter().map(|n| (n.idx, true)));
        self.fit_pending = true;
    }

    pub fn collapse_all(&mut self, root: &Node) {
        self.expanded.extend(root.flatten().into_iter().map(|n| (n.idx, false)));
        self.expanded.insert(root.idx, true);
        self.fit_pending = true;
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn zoom_by(&mut self, factor: f32) {
        let center = (self.viewport.0 / 2.0, self.viewport.1 / 2.0);
        self.zoom_at(factor, center);
    }

    pub fn fit(&mut self) {
        self.fit_pending = true;
    }

    pub fn locate(&mut self) {
        self.locate_pending = true;
    }

    fn zoom_at(&mut self, factor: f32, (cx, cy): (f32, f32)) {
        let next = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset.0 = cx - (cx - self.offset.0) * next / self.zoom;
        self.offset.1 = cy - (cy - self.offset.1) * next / self.zoom;
        self.zoom = next;
    }

    fn fit_to(&mut self, layout: &Layout) {
        let (w, h) = self.viewport;
        let zoom = ((w - 2.0 * MARGIN) / layout.width).min((h - 2.0 * MARGIN) / layout.height).clamp(FIT_MIN_ZOOM, 1.0);
        self.zoom = zoom;
        let x = if layout.width * zoom <= w - 2.0 * MARGIN { (w - layout.width * zoom) / 2.0 } else { MARGIN };
        let y = if layout.height * zoom <= h - 2.0 * MARGIN {
            (h - layout.height * zoom) / 2.0
        } else {
            let root = layout.nodes.first().map_or(0.0, |n| n.y + NODE_HEIGHT / 2.0);
            h / 2.0 - root * zoom
        };
        self.offset = (x, y);
    }

    fn center_on(&mut self, placed: &Placed) {
        let (w, h) = self.viewport;
        self.offset = (w / 2.0 - (placed.x + NODE_WIDTH / 2.0) * self.zoom, h / 2.0 - (placed.y + NODE_HEIGHT / 2.0) * self.zoom);
    }

    fn to_world(&self, (x, y): (f32, f32)) -> (f32, f32) {
        ((x - self.offset.0) / self.zoom, (y - self.offset.1) / self.zoom)
    }

    fn to_screen(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x * self.zoom + self.offset.0, y * self.zoom + self.offset.1)
    }
}

struct Card {
    title: String,
    subtitle: String,
    class: Class,
    dimmed: bool,
}

pub fn graph_view(
    ui: &mut Ui<'_>,
    root: &Node,
    state: &mut GraphState,
    selected: &mut Option<usize>,
    query: &str,
    show_bridges: bool,
    height: f32,
) {
    let query = query.trim();
    let mut forced = if query.is_empty() { HashSet::new() } else { ancestors_of(root, &|n| n.matches(query)) };
    if let Some(selection) = *selected {
        forced.extend(ancestors_of(root, &|n| n.idx == selection));
    }
    let graph = layout(root, show_bridges, &|node, depth| state.is_open(node, depth, &forced));
    let nodes = root.flatten();
    let cards: Vec<Card> = graph
        .nodes
        .iter()
        .map(|placed| {
            let node = nodes.iter().find(|n| n.idx == placed.idx).copied().unwrap_or(root);
            Card {
                title: title(node),
                subtitle: match node.config("speed") {
                    Some(speed) => format!("{} · {speed}", i18n::class_name(node.class)),
                    None => i18n::class_name(node.class),
                },
                class: node.class,
                dimmed: !query.is_empty() && !node.matches(query),
            }
        })
        .collect();

    let pointer = ui.pointer();
    let previous = state.viewport;
    let hovered_point = |rect: Rect| pointer.map(|(x, y)| (x - rect.x, y - rect.y));
    let selected_index = selected.and_then(|s| graph.nodes.iter().position(|n| n.idx == s));
    let highlight = selected_index.map(|i| graph.path_to_root(i)).unwrap_or_default();
    let mut hovered_index = None;

    let radius = ui.theme().radius_lg;
    let response = ui.canvas(Sizing::FILL, height).rounded(radius).paint(|p| {
        let rect = Rect::new(0.0, 0.0, p.size().0, p.size().1);
        let local = p.response().rect();
        hovered_index = hovered_point(local).filter(|_| p.response().hovered()).and_then(|point| graph.hit(state.to_world(point)));
        draw(p, rect, &graph, &cards, state, selected_index, hovered_index, &highlight);
    });

    let rect = response.rect();
    state.viewport = (rect.w, rect.h);
    if rect.w > 0.0 && (state.fit_pending || previous.0 <= 0.0) {
        state.fit_to(&graph);
        state.fit_pending = false;
        ui.request_repaint_after(Duration::ZERO);
    }
    if state.locate_pending
        && let Some(index) = selected_index
    {
        state.center_on(&graph.nodes[index]);
        state.locate_pending = false;
    }

    if let Some(pinch) = ui.pinch_on(&response) {
        state.zoom_at(pinch.factor, pinch.center);
    }

    let local = pointer.map(|(x, y)| (x - rect.x, y - rect.y));
    let input = ui.input();
    let (pressed, down) = (input.pressed, input.down);
    if pressed
        && response.hovered()
        && let Some(point) = local
    {
        state.drag = Some(Drag { last: point, moved: 0.0 });
    }
    let mut dragged = false;
    if let Some(drag) = &mut state.drag {
        if let Some(point) = local {
            let delta = (point.0 - drag.last.0, point.1 - drag.last.1);
            if down {
                state.offset.0 += delta.0;
                state.offset.1 += delta.1;
            }
            drag.moved += delta.0.abs() + delta.1.abs();
            drag.last = point;
        }
        dragged = drag.moved > CLICK_SLOP;
        if !down {
            state.drag = None;
        }
    }
    if dragged && down {
        ui.set_cursor(CursorIcon::Grabbing);
    } else if hovered_index.is_some() {
        ui.set_cursor(CursorIcon::Pointer);
    } else if response.hovered() {
        ui.set_cursor(CursorIcon::Grab);
    }

    if let Some(index) = hovered_index {
        let card = &cards[index];
        let placed = &graph.nodes[index];
        let mut tip = format!("{} · {}", card.title, card.subtitle);
        if placed.expandable {
            tip.push_str(&format!(" · {}", i18n::text(if placed.open { "graph-collapse-node" } else { "graph-expand-node" })));
        }
        ui.tooltip(&response, tip);
    }

    if response.clicked()
        && !dragged
        && let Some(index) = hovered_index
    {
        let placed = graph.nodes[index].clone();
        let on_badge = local.is_some_and(|point| placed.badge_contains(state.to_world(point)));
        if on_badge || response.double_clicked() {
            state.toggle(&placed);
        }
        if !on_badge {
            *selected = Some(placed.idx);
        }
    }
}

fn title(node: &Node) -> String {
    super::cards::node_name(node)
}

pub(super) fn fit_text(p: &Painter<'_>, font: Font, text: &str, max: f32) -> String {
    if p.measure(font, text) <= max {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
        if p.measure(font, &candidate) <= max {
            return candidate;
        }
    }
    String::new()
}

fn faded(color: Color, amount: f32) -> Color {
    color.alpha(color.a * amount)
}

fn visible(rect: Rect, x: f32, y: f32, w: f32, h: f32) -> bool {
    x + w >= rect.x && y + h >= rect.y && x <= rect.x + rect.w && y <= rect.y + rect.h
}

#[allow(clippy::too_many_arguments)]
fn draw(
    p: &mut Painter<'_>,
    rect: Rect,
    graph: &Layout,
    cards: &[Card],
    state: &GraphState,
    selected: Option<usize>,
    hovered: Option<usize>,
    highlight: &HashSet<usize>,
) {
    let theme = *p.theme();
    p.rounded(rect, theme.radius_lg, theme.surface);
    let grid = 32.0 * state.zoom;
    if grid >= 12.0 {
        let dot = theme.border.alpha(0.9);
        let (mut x, start_y) = (state.offset.0.rem_euclid(grid), state.offset.1.rem_euclid(grid));
        while x < rect.w {
            let mut y = start_y;
            while y < rect.h {
                p.rounded(Rect::new(x - 1.0, y - 1.0, 2.0, 2.0), 1.0, dot);
                y += grid;
            }
            x += grid;
        }
    }

    let zoom = state.zoom;
    for (index, node) in graph.nodes.iter().enumerate() {
        let Some(parent) = node.parent.map(|i| &graph.nodes[i]) else {
            continue;
        };
        let from = state.to_screen((parent.x + NODE_WIDTH, parent.y + NODE_HEIGHT / 2.0));
        let to = state.to_screen((node.x, node.y + NODE_HEIGHT / 2.0));
        if !visible(rect, from.0.min(to.0), from.1.min(to.1), (to.0 - from.0).abs(), (to.1 - from.1).abs() + 1.0) {
            continue;
        }
        let bend = (to.0 - from.0) / 2.0;
        let mut path = Path::new();
        path.move_to(from.0, from.1).cubic_to(from.0 + bend, from.1, to.0 - bend, to.1, to.0, to.1);
        let on_path = highlight.contains(&index);
        let (width, color) = if on_path {
            (2.5 * zoom.max(0.6), theme.accent)
        } else {
            let base = class_color(cards[index].class).alpha(0.45);
            (1.5 * zoom.max(0.6), if cards[index].dimmed { faded(base, 0.25) } else { base })
        };
        p.stroke_path(&path, StrokeStyle::new(width).cap(LineCap::Round), color);
    }

    for (index, node) in graph.nodes.iter().enumerate() {
        let (x, y) = state.to_screen((node.x, node.y));
        let (w, h) = (NODE_WIDTH * zoom, NODE_HEIGHT * zoom);
        if !visible(rect, x, y, w + (BADGE_GAP + BADGE_WIDTH) * zoom, h) {
            continue;
        }
        let card = &cards[index];
        let color = class_color(card.class);
        let radius = 10.0 * zoom;
        let is_selected = selected == Some(index);
        let is_hovered = hovered == Some(index);
        let fade = if card.dimmed { 0.35 } else { 1.0 };

        if is_selected {
            p.rounded(Rect::new(x - 3.0, y - 3.0, w + 6.0, h + 6.0), radius + 3.0, theme.accent.alpha(0.35));
        }
        let border = if is_selected {
            theme.accent
        } else if is_hovered {
            color
        } else {
            theme.border
        };
        p.rounded(Rect::new(x, y, w, h), radius, faded(border, fade));
        let fill = if is_selected { theme.background.mix(theme.accent, 0.10) } else { theme.background };
        p.rounded(Rect::new(x + 1.5, y + 1.5, w - 3.0, h - 3.0), radius - 1.0, fill);
        p.rounded(Rect::new(x + 1.5, y + 8.0 * zoom, 3.0 * zoom, h - 16.0 * zoom), 2.0 * zoom, faded(color, fade));

        let chip = 30.0 * zoom;
        let chip_rect = Rect::new(x + 14.0 * zoom, y + (h - chip) / 2.0, chip, chip);
        p.rounded(chip_rect, 8.0 * zoom, faded(color.alpha(0.16), fade));
        let icon = 16.0 * zoom;
        p.icon(
            class_icon(card.class),
            Rect::new(chip_rect.x + (chip - icon) / 2.0, chip_rect.y + (chip - icon) / 2.0, icon, icon),
            faded(color, fade),
        );

        if zoom >= TEXT_MIN_ZOOM {
            let text_x = chip_rect.x + chip + 10.0 * zoom;
            let max = x + w - 12.0 * zoom - text_x;
            let title_font = Font::ui(13.0 * zoom).bold();
            let title = fit_text(p, title_font, &card.title, max);
            p.text(title_font, (text_x, y + 9.0 * zoom), title, faded(theme.foreground, fade));
            let subtitle_font = Font::ui(11.0 * zoom);
            let subtitle = fit_text(p, subtitle_font, &card.subtitle, max);
            p.text(subtitle_font, (text_x, y + 30.0 * zoom), subtitle, faded(theme.muted_foreground, fade));
        }

        if node.expandable {
            let badge = node.badge();
            let (bx, by) = state.to_screen((badge.x, badge.y));
            let (bw, bh) = (badge.w * zoom, badge.h * zoom);
            let open = node.open;
            let (fill, text_color) = if open { (theme.border, theme.muted_foreground) } else { (color.alpha(0.18), color) };
            p.rounded(Rect::new(bx, by, bw, bh), bh / 2.0, faded(fill, fade));
            if zoom >= TEXT_MIN_ZOOM {
                let label = if open { "−".to_string() } else { format!("+{}", node.hidden) };
                let font = Font::ui(10.5 * zoom).bold();
                let width = p.measure(font, &label);
                p.text(font, (bx + (bw - width) / 2.0, by + 3.5 * zoom), label, faded(text_color, fade));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEIGHT: f32 = 720.0;

    fn tree() -> Node {
        let leaf = |class: Class, id: &str| Node::new(class, id);
        let mut root = leaf(Class::System, "computer");
        let mut board = leaf(Class::Bus, "core");
        let mut bridge = leaf(Class::Bridge, "pci");
        bridge.children = vec![leaf(Class::Display, "display"), leaf(Class::Network, "network")];
        let mut usb = leaf(Class::Bus, "usb");
        let mut hub = leaf(Class::Bus, "hub");
        hub.children = vec![leaf(Class::Input, "mouse"), leaf(Class::Input, "keyboard")];
        usb.children = vec![hub];
        board.children = vec![leaf(Class::Processor, "cpu"), bridge, usb];
        root.children = vec![board, leaf(Class::Power, "battery")];
        root.number(0);
        root
    }

    fn all_open(_: &Node, _: usize) -> bool {
        true
    }

    fn ids(root: &Node, graph: &Layout) -> Vec<String> {
        graph.nodes.iter().map(|p| root.find(p.idx).expect("node").id.clone()).collect()
    }

    struct Harness {
        root: Node,
        state: GraphState,
        selected: Option<usize>,
    }

    impl cpui::App for Harness {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            graph_view(ui, &self.root, &mut self.state, &mut self.selected, "", true, HEIGHT);
        }
    }

    struct Driver {
        target: cpui::Offscreen,
        ctx: cpui::Context,
        app: Harness,
    }

    impl Driver {
        fn new() -> Driver {
            let mut driver = Driver {
                target: cpui::Offscreen::new(1200.0, HEIGHT, 1.0).expect("offscreen target"),
                ctx: cpui::Context::new(cpui::Theme { motion: 0.0, ..cpui::Theme::dark() }),
                app: Harness { root: tree(), state: GraphState::default(), selected: None },
            };
            driver.frames(3);
            driver
        }

        fn frames(&mut self, count: usize) {
            for _ in 0..count {
                self.ctx.frame(&mut self.target, &mut self.app);
            }
        }

        fn graph(&self) -> Layout {
            let state = &self.app.state;
            layout(&self.app.root, true, &|n, d| state.is_open(n, d, &HashSet::new()))
        }

        fn screen(&self, id: &str, badge: bool) -> (f32, f32) {
            let graph = self.graph();
            let placed = graph.nodes.iter().find(|p| self.app.root.find(p.idx).is_some_and(|n| n.id == id)).expect("placed");
            let world = if badge {
                let b = placed.badge();
                (b.x + b.w / 2.0, b.y + b.h / 2.0)
            } else {
                (placed.x + NODE_WIDTH / 2.0, placed.y + NODE_HEIGHT / 2.0)
            };
            self.app.state.to_screen(world)
        }

        fn click(&mut self, point: (f32, f32)) {
            self.ctx.input.pointer = Some(point);
            self.frames(1);
            self.ctx.input.pressed = true;
            self.ctx.input.down = true;
            self.frames(1);
            self.ctx.input.down = false;
            self.ctx.input.released = true;
            self.frames(2);
        }

        fn idx(&self, id: &str) -> usize {
            self.app.root.flatten().into_iter().find(|n| n.id == id).expect("node").idx
        }
    }

    #[test]
    fn selects_toggles_and_pans_with_the_pointer() {
        let mut driver = Driver::new();
        assert!(!driver.app.state.fit_pending);
        assert_eq!(driver.graph().nodes.len(), 6);

        let cpu = driver.screen("cpu", false);
        driver.click(cpu);
        assert_eq!(driver.app.selected, Some(driver.idx("cpu")));

        let usb = driver.screen("usb", true);
        driver.click(usb);
        assert_eq!(driver.app.selected, Some(driver.idx("cpu")));
        assert_eq!(driver.graph().nodes.len(), 7);

        let offset = driver.app.state.offset;
        let start = driver.screen("battery", false);
        driver.ctx.input.pointer = Some(start);
        driver.frames(1);
        driver.ctx.input.pressed = true;
        driver.ctx.input.down = true;
        driver.frames(1);
        for step in 1..=4 {
            driver.ctx.input.pointer = Some((start.0 - 20.0 * step as f32, start.1 - 10.0 * step as f32));
            driver.frames(1);
        }
        driver.ctx.input.down = false;
        driver.ctx.input.released = true;
        driver.frames(2);
        let moved = driver.app.state.offset;
        assert!((moved.0 - offset.0 + 80.0).abs() < 0.5 && (moved.1 - offset.1 + 40.0).abs() < 0.5, "{offset:?} -> {moved:?}");
        assert_eq!(driver.app.selected, Some(driver.idx("cpu")));

        let empty = driver.app.state.to_screen((-30.0, -30.0));
        driver.click(empty);
        assert_eq!(driver.app.selected, Some(driver.idx("cpu")));
    }

    #[test]
    fn lays_out_columns_by_depth_and_rows_by_leaf() {
        let root = tree();
        let graph = layout(&root, true, &all_open);
        assert_eq!(
            ids(&root, &graph),
            ["computer", "core", "cpu", "pci", "display", "network", "usb", "hub", "mouse", "keyboard", "battery"]
        );
        let depth = |id: &str| graph.nodes[ids(&root, &graph).iter().position(|i| i == id).expect("id")].clone();
        assert_eq!((depth("display").depth, depth("display").x), (3, 3.0 * COLUMN));
        assert_eq!(depth("cpu").y, 0.0);
        assert_eq!(depth("display").y, ROW);
        assert_eq!(depth("network").y, 2.0 * ROW);
        assert_eq!(depth("pci").y, 1.5 * ROW);
        assert_eq!(depth("battery").y, 5.0 * ROW);
        assert_eq!(graph.height, 5.0 * ROW + NODE_HEIGHT);
        assert_eq!(graph.width, 4.0 * COLUMN + NODE_WIDTH + BADGE_GAP + BADGE_WIDTH);
        for node in &graph.nodes {
            if let Some(parent) = node.parent {
                assert_eq!(graph.nodes[parent].depth + 1, node.depth);
            }
        }
    }

    #[test]
    fn hides_bridges_by_promoting_their_children() {
        let root = tree();
        let graph = layout(&root, false, &all_open);
        let names = ids(&root, &graph);
        assert!(!names.contains(&"pci".to_string()));
        let display = &graph.nodes[names.iter().position(|i| i == "display").expect("display")];
        assert_eq!(display.depth, 2);
        assert_eq!(names[display.parent.expect("parent")], "core");
    }

    #[test]
    fn collapses_subtrees_and_counts_hidden_devices() {
        let root = tree();
        let graph = layout(&root, true, &|_, depth| depth < 2);
        assert_eq!(ids(&root, &graph), ["computer", "core", "cpu", "pci", "usb", "battery"]);
        let usb = &graph.nodes[4];
        assert!(usb.expandable && !usb.open);
        assert_eq!(usb.hidden, 3);
        assert_eq!(graph.nodes[3].hidden, 2);
        assert!(!graph.nodes[2].expandable);
        assert_eq!(graph.nodes[5].y, 3.0 * ROW);
    }

    #[test]
    fn finds_ancestors_of_matching_devices() {
        let root = tree();
        let found = ancestors_of(&root, &|n| n.id == "keyboard");
        let mut names: Vec<String> = found.iter().map(|i| root.find(*i).expect("node").id.clone()).collect();
        names.sort();
        assert_eq!(names, ["computer", "core", "hub", "usb"]);
        assert!(ancestors_of(&root, &|n| n.id == "missing").is_empty());
    }

    #[test]
    fn opens_nodes_by_default_depth_overrides_and_search() {
        let root = tree();
        let usb = root.flatten().into_iter().find(|n| n.id == "usb").expect("usb").clone();
        let mut state = GraphState::default();
        let forced = HashSet::new();
        assert!(state.is_open(&root, 0, &forced));
        assert!(!state.is_open(&usb, 2, &forced));
        assert!(state.is_open(&usb, 2, &HashSet::from([usb.idx])));
        assert!(GraphState::with_depth(6).is_open(&usb, 2, &forced));

        let graph = layout(&root, true, &|n, d| state.is_open(n, d, &forced));
        let placed = graph.nodes.iter().find(|p| p.idx == usb.idx).expect("placed").clone();
        state.toggle(&placed);
        assert!(state.is_open(&usb, 2, &forced));

        state.collapse_all(&root);
        assert!(state.is_open(&root, 0, &forced));
        assert!(!state.is_open(&usb, 2, &HashSet::from([usb.idx])));
        state.expand_all(&root);
        assert_eq!(layout(&root, true, &|n, d| state.is_open(n, d, &forced)).nodes.len(), 11);
    }

    #[test]
    fn hit_tests_cards_and_badges() {
        let root = tree();
        let graph = layout(&root, true, &|_, depth| depth < 2);
        let usb = &graph.nodes[4];
        assert_eq!(graph.hit((usb.x + 10.0, usb.y + 10.0)), Some(4));
        let badge = usb.badge();
        assert_eq!(graph.hit((badge.x + 2.0, badge.y + 2.0)), Some(4));
        assert!(usb.badge_contains((badge.x + 2.0, badge.y + 2.0)));
        assert!(!graph.nodes[2].badge_contains((graph.nodes[2].badge().x + 2.0, graph.nodes[2].badge().y + 2.0)));
        assert_eq!(graph.hit((-50.0, -50.0)), None);
        assert_eq!(graph.path_to_root(4), HashSet::from([0, 1, 4]));
    }

    #[test]
    fn zooms_around_a_point_and_fits_the_view() {
        let mut state = GraphState { viewport: (1000.0, 600.0), ..GraphState::default() };
        let point = (300.0, 200.0);
        let world = state.to_world(point);
        state.zoom_at(2.0, point);
        assert_eq!(state.zoom(), 2.0);
        let after = state.to_screen(world);
        assert!((after.0 - point.0).abs() < 0.01 && (after.1 - point.1).abs() < 0.01);
        state.zoom_at(100.0, point);
        assert_eq!(state.zoom(), MAX_ZOOM);
        state.zoom_by(0.0001);
        assert_eq!(state.zoom(), MIN_ZOOM);

        let root = tree();
        let graph = layout(&root, true, &all_open);
        state.viewport = (1600.0, 800.0);
        state.fit_to(&graph);
        assert_eq!(state.zoom(), 1.0);
        let (left, top) = state.to_screen((0.0, 0.0));
        let (right, bottom) = state.to_screen((graph.width, graph.height));
        assert!(((left + right) / 2.0 - 800.0).abs() < 0.5 && ((top + bottom) / 2.0 - 400.0).abs() < 0.5);

        state.viewport = (1000.0, 300.0);
        state.fit_to(&graph);
        assert_eq!(state.zoom(), FIT_MIN_ZOOM);
        let root_center = state.to_screen((0.0, graph.nodes[0].y + NODE_HEIGHT / 2.0));
        assert!((root_center.1 - 150.0).abs() < 0.01);
        assert_eq!(state.to_screen((0.0, 0.0)).0, MARGIN);

        state.viewport = (1000.0, 600.0);

        state.center_on(&graph.nodes[4]);
        let center = state.to_screen((graph.nodes[4].x + NODE_WIDTH / 2.0, graph.nodes[4].y + NODE_HEIGHT / 2.0));
        assert!((center.0 - 500.0).abs() < 0.01 && (center.1 - 300.0).abs() < 0.01);
    }
}

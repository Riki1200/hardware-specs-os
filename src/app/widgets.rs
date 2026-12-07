use std::cell::Cell;
use std::f32::consts::PI;
use std::hash::Hash;
use std::time::Duration;

use cpui::{Color, FillRule, Font, IconName, LineCap, Motion, Path, Rect, Response, Sizing, StrokeStyle, Ui, t};

use super::theme::{self, GOLD, load_color};
use crate::monitor::CoreKind;

const RING_SIZE: f32 = 150.0;
const RING_STROKE: f32 = 11.0;

thread_local! {
    static GENERATION: Cell<u64> = const { Cell::new(0) };
}

pub fn set_generation(generation: u64) {
    GENERATION.with(|g| g.set(generation));
}

pub fn entrance(ui: &mut Ui<'_>, key: impl Hash, seconds: f32) -> f32 {
    let key = (key, GENERATION.with(Cell::get));
    let motion = Motion::new(seconds).cubic_bezier(0.22, 1.0, 0.36, 1.0);
    if !ui.local(("entrance-started", &key), || false) {
        ui.local_mut(("entrance-started", &key), || false, |started| *started = true);
        ui.request_repaint_after(Duration::ZERO);
        return ui.animate_with(("entrance", &key), 0.0, motion);
    }
    ui.animate_with(("entrance", &key), 1.0, motion)
}

pub fn copy_on_right_click(ui: &mut Ui<'_>, target: &Response, text: &str) {
    ui.context_menu(target).children(|ui| {
        if ui.menu_item(t!("action-copy-text")).icon(IconName::Copy).clicked() {
            ui.copy_text(text);
            ui.toast(t!("toast-copied-text"));
        }
    });
}

pub fn icon_chip(ui: &mut Ui<'_>, icon: IconName, color: Color, size: f32) {
    ui.row().p(size * 0.5).rounded(size * 0.6).bg(color.alpha(0.15)).children(|ui| {
        ui.icon(icon).size(size).text_color(color);
    });
}

const RING_GLOW_FROM: f32 = 0.1;

pub fn ring(ui: &mut Ui<'_>, key: &str, fraction: f32, value: String, label: String, color: Color) {
    let shown = ui.animate(("ring", key), fraction.clamp(0.0, 1.0)) * entrance(ui, ("ring", key), 0.9);
    let copy = format!("{label}: {value}");
    let response = ui.canvas(RING_SIZE, RING_SIZE).paint(move |p| {
        let (w, h) = p.size();
        let center = (w / 2.0, h / 2.0);
        let radius = w.min(h) / 2.0 - 10.0;
        let (start, sweep) = (PI * 0.75, PI * 1.5);
        let style = StrokeStyle::new(RING_STROKE).cap(LineCap::Round);
        let mut track = Path::new();
        track.arc(center, radius, start, start + sweep);
        let muted = p.theme().muted;
        p.stroke_path(&track, style, muted);
        if shown > 0.002 {
            let mut arc = Path::new();
            arc.arc(center, radius, start, start + sweep * shown);
            if shown >= RING_GLOW_FROM {
                p.stroke_path(&arc, StrokeStyle::new(RING_STROKE + 8.0).cap(LineCap::Round), color.alpha(0.18));
            }
            p.stroke_path(&arc, style, color);
        }
        let (foreground, muted_foreground) = (p.theme().foreground, p.theme().muted_foreground);
        let (big, small) = (Font::ui(24.0).bold(), Font::ui(12.0));
        let value_width = p.measure(big, &value);
        p.text(big, (center.0 - value_width / 2.0, center.1 - 20.0), &value, foreground);
        let label_width = p.measure(small, &label);
        p.text(small, (center.0 - label_width / 2.0, center.1 + 10.0), &label, muted_foreground);
    });
    copy_on_right_click(ui, &response, &copy);
}

pub struct Series<'a> {
    pub values: &'a [f32],
    pub color: Color,
}

pub fn sparkline(ui: &mut Ui<'_>, series: &[Series<'_>], capacity: usize, scale: Option<f32>, height: f32) {
    let series: Vec<(Vec<f32>, Color)> = series.iter().map(|s| (s.values.to_vec(), s.color)).collect();
    let peak = series.iter().flat_map(|(v, _)| v.iter().copied()).fold(0.0_f32, f32::max);
    let scale = scale.unwrap_or_else(|| (peak * 1.15).max(1.0));
    ui.canvas(Sizing::FILL, height).paint(move |p| {
        let (w, h) = p.size();
        let grid = p.theme().border.alpha(0.6);
        for i in 1..4 {
            let y = (h * i as f32 / 4.0).round() + 0.5;
            p.line((0.0, y), (w, y), 1.0, grid);
        }
        let filled = series.iter().map(|(v, _)| v.len()).max().unwrap_or(0).clamp(2, capacity.max(2));
        let step = w / (filled - 1) as f32;
        for (values, color) in &series {
            if values.len() < 2 {
                continue;
            }
            let x0 = (w - step * (values.len() - 1) as f32).max(0.0);
            let point = |i: usize, v: f32| (x0 + step * i as f32, h - 2.0 - (v / scale).clamp(0.0, 1.0) * (h - 4.0));
            let mut line = Path::new();
            let mut area = Path::new();
            area.move_to(x0, h);
            for (i, &v) in values.iter().enumerate() {
                let (x, y) = point(i, v);
                if i == 0 {
                    line.move_to(x, y);
                } else {
                    line.line_to(x, y);
                }
                area.line_to(x, y);
            }
            area.line_to(w, h).close();
            p.fill_path(&area, FillRule::NonZero, color.alpha(0.14));
            p.stroke_path(&line, StrokeStyle::new(2.0).cap(LineCap::Round), *color);
            if let Some(&last) = values.last() {
                let (x, y) = point(values.len() - 1, last);
                p.rounded(Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0, *color);
            }
        }
    });
}

pub fn core_bars(ui: &mut Ui<'_>, usage: &[f32], frequencies_mhz: &[f32], kinds: &[Option<CoreKind>]) {
    let usage = usage.to_vec();
    let frequencies = frequencies_mhz.to_vec();
    let kinds = kinds.to_vec();
    let reveal = entrance(ui, "cores", 0.8);
    ui.canvas(Sizing::FILL, 170).paint(move |p| {
        let (w, h) = p.size();
        let count = usage.len().max(1);
        let gap = 6.0;
        let bar_width = ((w - gap * (count - 1) as f32) / count as f32).max(4.0);
        let bar_height = h - 34.0;
        let (track, label_color) = (p.theme().muted, p.theme().muted_foreground);
        let font = Font::ui(10.0);
        for (i, &u) in usage.iter().enumerate() {
            let x = i as f32 * (bar_width + gap);
            p.rounded(Rect::new(x, 0.0, bar_width, bar_height), 5.0, track);
            let filled = (u * reveal * bar_height).max(3.0);
            p.rounded(Rect::new(x, bar_height - filled, bar_width, filled), 5.0, load_color(u));
            if let Some(kind) = kinds.get(i).copied().flatten() {
                p.rounded(Rect::new(x + 2.0, 2.0, (bar_width - 4.0).max(2.0), 4.0), 2.0, core_color(kind));
            }
            let percent = format!("{:.0}%", u * 100.0);
            let text_width = p.measure(font, &percent);
            p.text(font, (x + (bar_width - text_width) / 2.0, bar_height + 4.0), &percent, label_color);
            if let Some(mhz) = frequencies.get(i) {
                let ghz = format!("{:.1} GHz", mhz / 1000.0);
                let text_width = p.measure(font, &ghz);
                p.text(font, (x + (bar_width - text_width) / 2.0, bar_height + 18.0), &ghz, label_color.alpha(0.7));
            }
        }
    });
}

pub const fn core_color(kind: CoreKind) -> Color {
    match kind {
        CoreKind::Performance => theme::CPU,
        CoreKind::Efficiency => theme::NETWORK,
    }
}

pub fn bar(ui: &mut Ui<'_>, key: &str, fraction: f32, color: Color) {
    let shown = ui.animate(("bar", key), fraction.clamp(0.0, 1.0)) * entrance(ui, ("bar", key), 0.7);
    ui.canvas(Sizing::FILL, 8).paint(move |p| {
        let (w, h) = p.size();
        let track = p.theme().muted;
        p.rounded(Rect::new(0.0, 0.0, w, h), h / 2.0, track);
        if shown > 0.0 {
            p.rounded(Rect::new(0.0, 0.0, (w * shown).max(h), h), h / 2.0, color);
        }
    });
}

pub struct Slot {
    pub name: String,
    pub size: Option<String>,
    pub detail: String,
}

pub fn memory_slot(ui: &mut Ui<'_>, slot: Slot, color: Color, empty_label: String) {
    let copy = format!("{}: {} · {}", slot.name, slot.size.as_deref().unwrap_or(&empty_label), slot.detail);
    let response = ui.canvas(Sizing::FILL, 62).paint(move |p| {
        let (w, h) = p.size();
        let body = Rect::new(0.0, 0.0, w, h - 12.0);
        let occupied = slot.size.is_some();
        let (muted, foreground, muted_foreground) = (p.theme().muted, p.theme().foreground, p.theme().muted_foreground);
        p.rounded(body, 6.0, if occupied { color.alpha(0.16) } else { muted.alpha(0.5) });
        if occupied {
            p.rect(Rect::new(0.0, 0.0, 4.0, body.h), color);
        }
        let notch = w * 0.42;
        let mut x = 10.0;
        while x < w - 10.0 {
            if (x - notch).abs() > 8.0 {
                let pin = if occupied { GOLD.alpha(0.85) } else { muted_foreground.alpha(0.25) };
                p.rect(Rect::new(x, h - 10.0, 3.0, 8.0), pin);
            }
            x += 6.0;
        }
        let title = Font::ui(13.0).bold();
        let small = Font::ui(12.0);
        p.text(title, (16.0, 9.0), &slot.name, foreground);
        let size = slot.size.unwrap_or(empty_label);
        let size_width = p.measure(title, &size);
        p.text(title, (w - size_width - 16.0, 9.0), &size, if occupied { color } else { muted_foreground });
        p.text(small, (16.0, 28.0), &slot.detail, muted_foreground);
    });
    copy_on_right_click(ui, &response, &copy);
}

pub struct Segment {
    pub fraction: f32,
    pub color: Color,
}

pub fn segmented_bar(ui: &mut Ui<'_>, segments: Vec<Segment>) {
    let reveal = entrance(ui, "segments", 0.8);
    ui.canvas(Sizing::FILL, 26).paint(move |p| {
        let (w, h) = p.size();
        let track = p.theme().muted;
        p.rounded(Rect::new(0.0, 0.0, w, h), 6.0, track);
        let gap = 2.0;
        let mut x = 0.0;
        for segment in &segments {
            let width = (segment.fraction * reveal * w - gap).max(3.0).min(w - x);
            if width <= 0.0 {
                break;
            }
            p.rounded(Rect::new(x, 0.0, width, h), 6.0, segment.color);
            x += width + gap;
        }
    });
}

pub fn dot(ui: &mut Ui<'_>, color: Color) {
    ui.canvas(10, 10).paint(move |p| {
        p.rounded(Rect::new(0.0, 0.0, 10.0, 10.0), 5.0, color);
    });
}

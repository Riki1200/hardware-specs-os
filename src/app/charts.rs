use std::f32::consts::{PI, TAU};

use cpui::{Color, CursorIcon, Font, IconName, LineCap, Painter, Path, StrokeStyle, Ui, t};

use super::widgets::{copy_on_right_click, dot, entrance, icon_chip};

const DONUT_SIZE: f32 = 176.0;
const SLICE_GAP: f32 = 0.035;
const HOVER_GROWTH: f32 = 6.0;
const LEGEND_MAX_WIDTH: f32 = 460.0;
const MAX_SLICES: usize = 8;
const OTHERS: Color = Color::hex(0xa1a1aa);

#[derive(Clone, Debug)]
pub struct Slice {
    pub label: String,
    pub value: f64,
    pub color: Color,
}

impl Slice {
    pub fn new(label: impl Into<String>, value: f64, color: Color) -> Slice {
        Slice { label: label.into(), value, color }
    }
}

#[derive(Default, Clone, Copy)]
pub struct Chart {
    pub hovered: Option<usize>,
    pub clicked: Option<usize>,
}

pub fn slice_at(values: &[f64], fraction: f64) -> Option<usize> {
    let total: f64 = values.iter().map(|v| v.max(0.0)).sum();
    if total <= 0.0 || !(0.0..=1.0).contains(&fraction) {
        return None;
    }
    let mut end = 0.0;
    for (i, value) in values.iter().enumerate() {
        end += value.max(0.0) / total;
        if fraction < end {
            return Some(i);
        }
    }
    values.iter().rposition(|v| *v > 0.0)
}

pub fn percent(value: f64, total: f64) -> String {
    if total <= 0.0 {
        return "0%".into();
    }
    let share = value / total * 100.0;
    if share > 0.0 && share < 1.0 { "<1%".into() } else { format!("{share:.0}%") }
}

pub fn count(value: f64) -> String {
    format!("{value:.0}")
}

pub fn donut(ui: &mut Ui<'_>, slices: &[Slice], center: &str, caption: &str, format: &dyn Fn(f64) -> String) -> Chart {
    let values: Vec<f64> = slices.iter().map(|s| s.value.max(0.0)).collect();
    let total: f64 = values.iter().sum();
    let visible = values.iter().filter(|v| **v > 0.0).count();
    let pointer = ui.pointer();
    let mut hovered = None;
    let reveal = entrance(ui, "donut", 0.9);
    let response = ui.canvas(DONUT_SIZE, DONUT_SIZE).paint(|p| {
        let (w, h) = p.size();
        let middle = (w / 2.0, h / 2.0);
        let outer = w.min(h) / 2.0 - HOVER_GROWTH / 2.0 - 2.0;
        let thickness = (outer * 0.3).max(10.0);
        let radius = outer - thickness / 2.0;
        let rect = p.response().rect();
        if p.response().hovered()
            && let Some((x, y)) = pointer
        {
            let (dx, dy) = (x - rect.x - middle.0, y - rect.y - middle.1);
            let distance = (dx * dx + dy * dy).sqrt();
            if distance >= radius - thickness / 2.0 - 2.0 && distance <= outer + HOVER_GROWTH {
                let angle = (dy.atan2(dx) + PI / 2.0).rem_euclid(TAU);
                hovered = slice_at(&values, f64::from(angle / TAU));
            }
        }
        let theme = *p.theme();
        let mut track = Path::new();
        track.arc(middle, radius, 0.0, TAU);
        p.stroke_path(&track, StrokeStyle::new(thickness), theme.muted);
        let gap = if visible > 1 { SLICE_GAP } else { 0.0 };
        let mut start = -PI / 2.0;
        let limit = start + reveal * TAU;
        for (i, slice) in slices.iter().enumerate() {
            let sweep = (values[i] / total.max(f64::MIN_POSITIVE)) as f32 * TAU;
            if sweep <= 0.0 {
                continue;
            }
            let (from, to) = (start + gap / 2.0, (start + (sweep - gap / 2.0).max(gap / 2.0 + 0.004)).min(limit));
            start += sweep;
            if to <= from {
                continue;
            }
            let active = hovered == Some(i);
            let width = if active { thickness + HOVER_GROWTH } else { thickness };
            let color = if hovered.is_some() && !active { slice.color.alpha(slice.color.a * 0.4) } else { slice.color };
            let mut arc = Path::new();
            arc.arc(middle, radius, from, to);
            p.stroke_path(&arc, StrokeStyle::new(width).cap(LineCap::Butt), color);
        }
        let inner = (radius - thickness / 2.0) * 2.0 - 16.0;
        let small = Font::ui(12.0);
        let (value, label) = match hovered.and_then(|i| slices.get(i)) {
            Some(slice) => (percent(slice.value, total), slice.label.clone()),
            None => (center.to_string(), caption.to_string()),
        };
        let big = [22.0, 19.0, 16.0]
            .into_iter()
            .map(|size| Font::ui(size).bold())
            .find(|f| p.measure(*f, &value) <= inner)
            .unwrap_or(Font::ui(16.0).bold());
        let value = fit_text(p, big, &value, inner);
        let label = fit_text(p, small, &label, inner);
        let value_width = p.measure(big, &value);
        p.text(big, (middle.0 - value_width / 2.0, middle.1 - 19.0), &value, theme.foreground);
        let label_width = p.measure(small, &label);
        p.text(small, (middle.0 - label_width / 2.0, middle.1 + 9.0), &label, theme.muted_foreground);
    });
    let mut chart = Chart { hovered, clicked: None };
    if let Some(slice) = hovered.and_then(|i| slices.get(i)) {
        ui.tooltip(&response, format!("{} · {} · {}", slice.label, format(slice.value), percent(slice.value, total)));
        ui.set_cursor(CursorIcon::Pointer);
        if response.clicked() {
            chart.clicked = hovered;
        }
    }
    chart
}

pub fn legend(
    ui: &mut Ui<'_>,
    slices: &[Slice],
    hovered: Option<usize>,
    format: &dyn Fn(f64) -> String,
    interactive: bool,
) -> Option<usize> {
    let total: f64 = slices.iter().map(|s| s.value.max(0.0)).sum();
    let mut clicked = None;
    ui.column().w_fill().gap(2).children(|ui| {
        for (i, slice) in slices.iter().enumerate() {
            let color = slice.color;
            let active = hovered == Some(i);
            let background = if active { color.alpha(0.14) } else { color.alpha(0.0) };
            let (_, response) = ui
                .row()
                .w_fill()
                .gap(10)
                .items_center()
                .px(8)
                .py(5)
                .rounded(6)
                .bg(background)
                .hover(|s| s.bg(color.alpha(0.09)))
                .children_with_response(|ui| {
                    dot(ui, color);
                    ui.text(&slice.label).text_sm().truncate().w_fill();
                    ui.text(format(slice.value)).text_sm().font_semibold();
                    ui.row().w(44).justify_end().children(|ui| {
                        ui.text(percent(slice.value, total)).text_sm().muted();
                    });
                });
            copy_on_right_click(ui, &response, &format!("{}: {} ({})", slice.label, format(slice.value), percent(slice.value, total)));
            if interactive {
                if response.hovered() {
                    ui.set_cursor(CursorIcon::Pointer);
                }
                if response.clicked() {
                    clicked = Some(i);
                }
            }
        }
    });
    clicked
}

pub struct Breakdown<'a> {
    pub title: String,
    pub icon: IconName,
    pub color: Color,
    pub slices: &'a [Slice],
    pub center: String,
    pub caption: String,
    pub format: &'a dyn Fn(f64) -> String,
    pub interactive: bool,
}

fn condense(slices: &[Slice]) -> (Vec<Slice>, Vec<Option<usize>>) {
    if slices.len() <= MAX_SLICES {
        return (slices.to_vec(), (0..slices.len()).map(Some).collect());
    }
    let mut order: Vec<usize> = (0..slices.len()).collect();
    order.sort_by(|&a, &b| slices[b].value.total_cmp(&slices[a].value).then(a.cmp(&b)));
    let kept = &order[..MAX_SLICES - 1];
    let (mut shown, mut origin): (Vec<Slice>, Vec<Option<usize>>) =
        slices.iter().enumerate().filter(|(i, _)| kept.contains(i)).map(|(i, s)| (s.clone(), Some(i))).unzip();
    let merged = &order[MAX_SLICES - 1..];
    let rest = merged.iter().map(|&i| slices[i].value).sum();
    shown.push(Slice::new(t!("chart-others", count = merged.len()).to_string(), rest, OTHERS));
    origin.push(None);
    (shown, origin)
}

pub fn breakdown(ui: &mut Ui<'_>, chart: Breakdown<'_>) -> Option<usize> {
    let mut clicked = None;
    ui.card().children(|ui| {
        ui.row().w_fill().gap(10).items_center().children(|ui| {
            icon_chip(ui, chart.icon, chart.color, 14.0);
            ui.heading(&chart.title).selectable();
        });
        if chart.slices.iter().all(|s| s.value <= 0.0) {
            ui.text(t!("chart-empty")).text_sm().muted().selectable();
            return;
        }
        let (slices, origin) = condense(chart.slices);
        ui.row().w_fill().gap(20).items_center().children(|ui| {
            let result = donut(ui, &slices, &chart.center, &chart.caption, chart.format);
            ui.column().w_fill().max_w(LEGEND_MAX_WIDTH).children(|ui| {
                let picked = legend(ui, &slices, result.hovered, chart.format, chart.interactive);
                clicked = picked.or(result.clicked.filter(|_| chart.interactive)).and_then(|i| origin.get(i).copied().flatten());
            });
        });
    });
    clicked
}

pub fn group_header(ui: &mut Ui<'_>, icon: IconName, color: Color, title: impl std::fmt::Display, count: usize) {
    ui.row().w_fill().gap(10).items_center().pt(6).children(|ui| {
        icon_chip(ui, icon, color, 15.0);
        ui.text(title).font_semibold().text_size(17).selectable();
        ui.badge(count.to_string());
        ui.column().w_fill().children(|ui| {
            ui.separator();
        });
    });
}

fn fit_text(p: &Painter<'_>, font: Font, text: &str, max: f32) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_the_smallest_slices_into_others() {
        let few: Vec<Slice> = (0..3).map(|i| Slice::new(format!("s{i}"), 1.0, OTHERS)).collect();
        let (shown, origin) = condense(&few);
        assert_eq!(shown.len(), 3);
        assert_eq!(origin, vec![Some(0), Some(1), Some(2)]);

        let values = [5.0, 1.0, 9.0, 2.0, 7.0, 3.0, 8.0, 4.0, 6.0, 0.5, 1.5];
        let many: Vec<Slice> = values.iter().enumerate().map(|(i, &v)| Slice::new(format!("s{i}"), v, OTHERS)).collect();
        let (shown, origin) = condense(&many);
        assert_eq!(shown.len(), MAX_SLICES);
        assert_eq!(origin, vec![Some(0), Some(2), Some(4), Some(5), Some(6), Some(7), Some(8), None]);
        assert!((shown[MAX_SLICES - 1].value - 5.0).abs() < 1e-9);
        let total: f64 = shown.iter().map(|s| s.value).sum();
        assert!((total - values.iter().sum::<f64>()).abs() < 1e-9);
    }

    #[test]
    fn finds_the_slice_under_a_fraction_of_the_circle() {
        let values = [1.0, 0.0, 3.0];
        assert_eq!(slice_at(&values, 0.0), Some(0));
        assert_eq!(slice_at(&values, 0.24), Some(0));
        assert_eq!(slice_at(&values, 0.25), Some(2));
        assert_eq!(slice_at(&values, 0.99), Some(2));
        assert_eq!(slice_at(&values, 1.0), Some(2));
        assert_eq!(slice_at(&values, 1.5), None);
        assert_eq!(slice_at(&[0.0, 0.0], 0.5), None);
        assert_eq!(slice_at(&[-4.0, 2.0], 0.1), Some(1));
    }

    #[test]
    fn formats_shares() {
        assert_eq!(percent(1.0, 4.0), "25%");
        assert_eq!(percent(1.0, 1000.0), "<1%");
        assert_eq!(percent(0.0, 10.0), "0%");
        assert_eq!(percent(5.0, 0.0), "0%");
        assert_eq!(count(12.0), "12");
    }
}

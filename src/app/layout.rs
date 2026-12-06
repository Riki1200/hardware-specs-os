use cpui::{Container, Ui};

pub const COMPACT_SIDEBAR_BELOW: f32 = 1100.0;
pub const NARROW_BELOW: f32 = 860.0;
pub const SIDE_BY_SIDE_MIN: f32 = 900.0;

pub fn compact_window(ui: &Ui<'_>) -> bool {
    ui.window_size().0 < COMPACT_SIDEBAR_BELOW
}

pub fn narrow_window(ui: &Ui<'_>) -> bool {
    ui.window_size().0 < NARROW_BELOW
}

pub fn column_min(min: f32, available: f32) -> f32 {
    min.min(available.max(1.0))
}

pub trait Responsive<'a> {
    fn fit_grid(&mut self, min: f32) -> Container<'_, 'a>;
    fn side_by_side(&mut self) -> bool;
}

impl<'a> Responsive<'a> for Ui<'a> {
    fn fit_grid(&mut self, min: f32) -> Container<'_, 'a> {
        let available = self.available_width();
        self.grid(column_min(min, available))
    }

    fn side_by_side(&mut self) -> bool {
        self.available_width() >= SIDE_BY_SIDE_MIN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_asks_for_more_than_the_available_width() {
        assert_eq!(column_min(440.0, 1000.0), 440.0);
        assert_eq!(column_min(440.0, 320.0), 320.0);
        assert_eq!(column_min(440.0, 0.0), 1.0);
    }
}

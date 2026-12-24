use rune::{Live, LiveText, TextEdit};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span {
    pub low: f64,
    pub high: f64,
}

impl Span {
    pub const fn new(low: f64, high: f64) -> Self {
        Self { low, high }
    }

    pub fn checked(low: f64, high: f64) -> Option<Self> {
        let width = high - low;
        (low.is_finite() && high.is_finite() && width.is_finite() && width > 0.0)
            .then_some(Self::new(low, high))
    }

    pub fn width(self) -> f64 {
        self.high - self.low
    }

    pub(super) fn bound_text(self, value: f64) -> String {
        if value == 0.0 {
            return "0".into();
        }
        let digits = (3.0 - self.width().log10().floor()).max(3.0) as usize;
        if digits > 8 || value.abs() >= 1e7 || value.abs() < 1e-3 {
            return format!("{value:e}");
        }
        let text = format!("{value:.digits$}");
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }

    pub fn at(self, fraction: f64) -> f64 {
        self.low + fraction * self.width()
    }

    pub fn fraction(self, value: f64) -> f64 {
        (value - self.low) / self.width()
    }

    pub fn contains(self, value: f64) -> bool {
        (self.low..=self.high).contains(&value)
    }

    pub fn zoom(self, full: Self, fraction: f64, factor: f64, minimum: f64) -> Self {
        let width = (self.width() * factor).clamp(minimum.min(full.width()), full.width());
        let low = (self.at(fraction) - width * fraction)
            .clamp(full.low, (full.high - width).max(full.low));
        Self::new(low, low + width)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tool {
    #[default]
    Seek,
    Box,
    A,
    B,
}

#[derive(Clone, Copy)]
pub(super) struct Pointer {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub(super) struct Hover {
    pub pointer: Cell<Option<Pointer>>,
    pub size: Cell<[f32; 2]>,
    pub opacity: Live<f32>,
    pub value_opacity: Live<f32>,
    pub vertical: Live<[f32; 2]>,
    pub horizontal: Live<[f32; 2]>,
    pub readout: LiveText,
}

impl Default for Hover {
    fn default() -> Self {
        Self {
            pointer: Cell::new(None),
            size: Cell::new([0.0; 2]),
            opacity: Live::new(0.0),
            value_opacity: Live::new(0.0),
            vertical: Live::new([0.0; 2]),
            horizontal: Live::new([0.0; 2]),
            readout: LiveText::new(""),
        }
    }
}

impl Hover {
    pub fn clear(&self) {
        self.pointer.set(None);
        self.opacity.set(0.0);
        self.value_opacity.set(0.0);
        self.readout.set("");
    }
}

#[derive(Clone, Copy)]
pub(super) struct Gesture {
    pub tool: Tool,
    pub origin: Playback,
    pub start: [f64; 2],
    pub end: [f64; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Playback {
    pub cursor: usize,
    pub playing: bool,
    pub follow: bool,
}

#[derive(Default)]
pub(super) struct Interaction {
    pub x: Option<Span>,
    pub y: Option<Span>,
    pub show_axis: bool,
    pub lower: TextEdit,
    pub upper: TextEdit,
    seeded_y: Option<Span>,
    pub invalid_y: bool,
    pub tool: Tool,
    pub gesture: Option<Gesture>,
    last_seek: Option<(Playback, Playback)>,
    pub double_seek_origin: Option<Playback>,
    pub markers: [Option<usize>; 2],
    hidden: [u64; 4],
    solo: Option<u8>,
    restore_on_double: bool,
    pub hover: Hover,
}

impl Interaction {
    pub fn record_seek(&mut self, before: Playback, after: Playback) {
        self.double_seek_origin = self
            .last_seek
            .replace((before, after))
            .filter(|&(_, previous_target)| previous_target == before)
            .map(|(first_origin, _)| first_origin);
    }

    pub fn clear_seek_pair(&mut self) {
        self.last_seek = None;
        self.double_seek_origin = None;
    }

    pub fn visible(&self, id: u8) -> bool {
        if let Some(solo) = self.solo {
            return id == solo;
        }
        let id = usize::from(id);
        self.hidden[id / 64] & (1 << (id % 64)) == 0
    }

    pub fn toggle_line(&mut self, id: u8) {
        self.restore_on_double = self.solo == Some(id) && self.hidden == [0; 4];
        if let Some(solo) = self.solo.take() {
            self.hidden = [u64::MAX; 4];
            let solo = usize::from(solo);
            self.hidden[solo / 64] &= !(1 << (solo % 64));
        }
        let id = usize::from(id);
        self.hidden[id / 64] ^= 1 << (id % 64);
    }

    pub fn isolate_line(&mut self, id: u8) {
        self.hidden = [0; 4];
        self.solo = (!self.restore_on_double).then_some(id);
        self.restore_on_double = false;
    }

    pub fn choose_tool(&mut self, tool: Tool) {
        self.tool = if self.tool == tool { Tool::Seek } else { tool };
        self.gesture = None;
        self.clear_seek_pair();
    }

    pub fn reset_view(&mut self) {
        self.x = None;
        self.auto_y();
        self.tool = Tool::Seek;
        self.gesture = None;
        self.clear_seek_pair();
    }

    pub fn auto_y(&mut self) {
        self.y = None;
        self.invalid_y = false;
    }

    pub fn seed_y(&mut self, range: Span) {
        self.seeded_y = Some(range);
        self.lower = TextEdit::new(range.bound_text(range.low));
        self.upper = TextEdit::new(range.bound_text(range.high));
    }

    pub fn apply_y(&mut self) {
        // A compact label should never round the untouched end of a manual range.
        let parse = |edit: &TextEdit, lower: bool| {
            let input = edit.text.trim();
            if let Some(seed) = self.seeded_y {
                let value = if lower { seed.low } else { seed.high };
                if input == seed.bound_text(value) {
                    return Some(value);
                }
            }
            input.parse::<f64>().ok()
        };
        let range = parse(&self.lower, true)
            .zip(parse(&self.upper, false))
            .filter(|_| self.lower.text.trim() != self.upper.text.trim())
            .and_then(|(low, high)| Span::checked(low, high));
        self.invalid_y = range.is_none();
        if let Some(range) = range {
            self.y = Some(range);
        }
    }

    pub fn place(&mut self, tool: Tool, index: usize) {
        match tool {
            Tool::A => self.markers[0] = Some(index),
            Tool::B => self.markers[1] = Some(index),
            _ => return,
        }
        self.tool = Tool::Seek;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_limits_preserve_unedited_values_and_distinguish_narrow_ranges() {
        let mut chart = Interaction::default();
        let range = Span::new(20.9219437, 52.7574862);
        chart.seed_y(range);
        assert_eq!(chart.lower.text, "20.922");
        assert_eq!(chart.upper.text, "52.757");
        chart.apply_y();
        assert_eq!(chart.y, Some(range));
        chart.lower = TextEdit::new("30");
        chart.apply_y();
        assert_eq!(chart.y, Some(Span::new(30.0, range.high)));
        chart.lower = TextEdit::new(chart.upper.text.clone());
        chart.apply_y();
        assert!(chart.invalid_y);
        for range in [Span::new(0.0, 1e-9), Span::new(35.000002, 35.000003)] {
            chart.seed_y(range);
            assert_ne!(chart.lower.text, chart.upper.text);
            chart.apply_y();
            assert_eq!(chart.y, Some(range));
        }
    }
}

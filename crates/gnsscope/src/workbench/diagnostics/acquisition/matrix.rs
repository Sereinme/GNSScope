use crate::telemetry::AcqGrid;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

pub(super) const FLOOR_DB: f64 = -36.0;
pub(super) const DEFAULT_ROTATION: [f32; 2] = [-0.65, 0.62];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Span(pub f64, pub f64);

impl Span {
    pub fn width(self) -> f64 {
        self.1 - self.0
    }

    pub fn at(self, fraction: f64) -> f64 {
        self.0 + self.width() * fraction
    }

    pub fn fraction(self, value: f64) -> f64 {
        (value - self.0) / self.width()
    }

    fn fit(self, start: f64, width: f64) -> Self {
        if width >= self.width() {
            return self;
        }
        let low = start.clamp(self.0, self.1 - width);
        Self(low, low + width)
    }

    pub fn pan(self, full: Self, fraction: f64) -> Self {
        full.fit(self.at(fraction), self.width())
    }

    pub fn zoom(self, full: Self, anchor: f64, factor: f64, minimum: f64) -> Self {
        let width = (self.width() * factor).clamp(minimum, full.width());
        full.fit(self.at(anchor) - anchor * width, width)
    }
}

/// Midpoints separate the recorded bins, including the potentially irregular end bins.
pub(super) struct Axis {
    edges: Vec<f64>,
    pub minimum: f64,
}

impl Axis {
    fn new(values: &[f32]) -> Option<Self> {
        if values.is_empty()
            || values.iter().any(|value| !value.is_finite())
            || values.windows(2).any(|pair| pair[0] >= pair[1])
        {
            return None;
        }
        let first = f64::from(values[0]);
        let last = f64::from(*values.last().unwrap());
        if values.len() == 1 {
            let padding = (first.abs() * f64::from(f32::EPSILON)).max(0.5);
            return Some(Self {
                edges: vec![first - padding, first + padding],
                minimum: 2.0 * padding,
            });
        }
        let mut edges = Vec::with_capacity(values.len() + 1);
        edges.push(first - (f64::from(values[1]) - first) * 0.5);
        edges.extend(
            values
                .windows(2)
                .map(|pair| (f64::from(pair[0]) + f64::from(pair[1])) * 0.5),
        );
        edges.push(last + (last - f64::from(values[values.len() - 2])) * 0.5);
        let representable = first.abs().max(last.abs()) * (8.0 * f64::EPSILON);
        let minimum = edges
            .windows(2)
            .map(|v| v[1] - v[0])
            .fold(f64::INFINITY, f64::min)
            .max(representable);
        Some(Self { edges, minimum })
    }

    pub fn full(&self) -> Span {
        self.bounds(0..self.edges.len() - 1)
    }

    pub fn bounds(&self, bins: Range<usize>) -> Span {
        Span(self.edges[bins.start], self.edges[bins.end])
    }

    pub fn bin(&self, value: f64) -> usize {
        self.edges
            .partition_point(|&edge| edge <= value)
            .saturating_sub(1)
            .min(self.edges.len() - 2)
    }

    pub fn visible(&self, span: Span) -> Range<usize> {
        let end = self.edges.partition_point(|&edge| edge < span.1);
        self.bin(span.0)..end.clamp(1, self.edges.len() - 1)
    }

    fn code_phase(values: &[f32]) -> Option<Self> {
        let mut axis = Self::new(values)?;
        let period = gnss_data::gps_l1ca::CODE_LENGTH as f64;
        if values[0] < 0.0 || f64::from(*values.last()?) >= period {
            return None;
        }
        axis.edges[0] = axis.edges[0].max(0.0);
        let last = axis.edges.last_mut()?;
        *last = last.min(period);
        axis.minimum = axis.minimum.min(axis.full().width());
        Some(axis)
    }

    fn doppler(values: &[f32]) -> Option<Self> {
        let mut axis = Self::new(values)?;
        // The outer Doppler bins terminate at the saved search limits.
        if values.len() > 1 {
            axis.edges[0] = f64::from(values[0]);
            *axis.edges.last_mut()? = f64::from(*values.last()?);
            axis.minimum = axis.minimum.min(axis.full().width());
        }
        Some(axis)
    }
}

pub(super) struct Scan {
    pub grid: Arc<AcqGrid>,
    pub axes: [Axis; 2],
    pub max: f32,
}

impl Scan {
    pub fn validate(grid: &Arc<AcqGrid>) -> Option<Rc<Self>> {
        let nr = grid.doppler_hz.len();
        let nc = grid.code_chips.len();
        if nr.checked_mul(nc)? != grid.power.len() || grid.peak_row >= nr || grid.peak_col >= nc {
            return None;
        }
        let axes = [
            Axis::doppler(&grid.doppler_hz)?,
            Axis::code_phase(&grid.code_chips)?,
        ];
        let mut max = 0.0_f32;
        for &power in &grid.power {
            if !power.is_finite() || power < 0.0 {
                return None;
            }
            max = max.max(power);
        }
        if grid.power[grid.peak_row * nc + grid.peak_col] != max {
            return None;
        }
        Some(Rc::new(Self {
            grid: Arc::clone(grid),
            axes,
            max,
        }))
    }

    pub fn full(&self) -> [Span; 2] {
        [self.axes[0].full(), self.axes[1].full()]
    }

    pub fn bins(&self, view: [Span; 2]) -> [Range<usize>; 2] {
        [self.axes[0].visible(view[0]), self.axes[1].visible(view[1])]
    }

    pub fn power(&self, [r, c]: [usize; 2]) -> f32 {
        self.grid.power[r * self.grid.code_chips.len() + c]
    }

    pub fn peak(&self) -> [usize; 2] {
        [self.grid.peak_row, self.grid.peak_col]
    }

    pub fn values(&self, axis: usize) -> &[f32] {
        if axis == 0 {
            &self.grid.doppler_hz
        } else {
            &self.grid.code_chips
        }
    }

    pub fn around_peak(&self) -> [Span; 2] {
        let [r, c] = self.peak();
        [
            self.axes[0].bounds(r.saturating_sub(4)..(r + 5).min(self.grid.doppler_hz.len())),
            self.axes[1].bounds(c.saturating_sub(12)..(c + 13).min(self.grid.code_chips.len())),
        ]
    }
}

pub(super) fn relative(power: f32, max: f32, db: bool) -> Option<f64> {
    if max == 0.0 {
        return None;
    }
    let ratio = f64::from(power) / f64::from(max);
    Some(if db { 10.0 * ratio.log10() } else { ratio })
}

pub(super) fn level(power: f32, max: f32, db: bool) -> f32 {
    let Some(value) = relative(power, max, db) else {
        return 0.0;
    };
    (if db { 1.0 - value / FLOOR_DB } else { value }).clamp(0.0, 1.0) as f32
}

/// A bounded number of tiles. Taking the maximum of each tile preserves narrow peaks.
pub(super) fn tiles(
    scan: &Scan,
    [rows, cols]: [Range<usize>; 2],
    limits: [usize; 2],
    mut emit: impl FnMut(Range<usize>, Range<usize>, f32),
) {
    let nr = rows.len().min(limits[0]);
    let nc = cols.len().min(limits[1]);
    for r in 0..nr {
        let rr = rows.start + r * rows.len() / nr..rows.start + (r + 1) * rows.len() / nr;
        for c in 0..nc {
            let cc = cols.start + c * cols.len() / nc..cols.start + (c + 1) * cols.len() / nc;
            let mut max = 0.0_f32;
            for y in rr.clone() {
                let row = y * scan.grid.code_chips.len();
                for &power in &scan.grid.power[row + cc.start..row + cc.end] {
                    max = max.max(power);
                }
            }
            emit(rr.clone(), cc, max);
        }
    }
}

//! Pure derivations from recorded epochs. Nothing here invents data: a value is
//! `None` whenever the receiver did not report it at that epoch.

use crate::receiver::Epoch;

/// Per-PRN C/N₀ series aligned to the run's epochs.
pub(super) struct History {
    pub prns: Vec<u8>,
    pub series: Vec<Vec<Option<f32>>>,
    pub mean: Vec<f32>,
    pub max: Vec<f32>,
    pub seen: Vec<f32>,
    pub lo: f32,
    pub hi: f32,
}

impl History {
    pub fn new(epochs: &[Epoch]) -> Self {
        let mut present = [false; 256];
        for epoch in epochs {
            for sat in &epoch.telemetry.satellites {
                if sat.cn0.is_some_and(f64::is_finite) {
                    present[sat.prn as usize] = true;
                }
            }
        }
        let prns: Vec<u8> = (0..=255u8).filter(|&p| present[p as usize]).collect();
        let mut slot = [usize::MAX; 256];
        for (index, &prn) in prns.iter().enumerate() {
            slot[prn as usize] = index;
        }
        let mut series = vec![vec![None; epochs.len()]; prns.len()];
        for (k, epoch) in epochs.iter().enumerate() {
            for sat in &epoch.telemetry.satellites {
                let index = slot[sat.prn as usize];
                if let (Some(value), true) =
                    (sat.cn0.filter(|v| v.is_finite()), index != usize::MAX)
                {
                    series[index][k] = Some(value as f32);
                }
            }
        }
        let mut mean = vec![];
        let mut max = vec![];
        let mut seen = vec![];
        let (mut min_all, mut max_all) = (f32::INFINITY, f32::NEG_INFINITY);
        for line in &series {
            let values: Vec<f32> = line.iter().flatten().copied().collect();
            let sum: f32 = values.iter().sum();
            mean.push(sum / values.len().max(1) as f32);
            let peak = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let floor = values.iter().copied().fold(f32::INFINITY, f32::min);
            max.push(peak);
            min_all = min_all.min(floor);
            max_all = max_all.max(peak);
            seen.push(values.len() as f32 / epochs.len().max(1) as f32);
        }
        let (mut lo, mut hi) = if prns.is_empty() {
            (20.0, 55.0)
        } else {
            ((min_all / 5.0).floor() * 5.0, (max_all / 5.0).ceil() * 5.0)
        };
        lo = lo.max(0.0);
        if hi - lo < 15.0 {
            hi = lo + 15.0;
        }
        Self {
            prns,
            series,
            mean,
            max,
            seen,
            lo,
            hi,
        }
    }

    pub fn index(&self, prn: u8) -> Option<usize> {
        self.prns.binary_search(&prn).ok()
    }
}

/// Local east/north/up of every PVT fix relative to the run's first valid fix.
pub(super) struct Track {
    pub reference: Option<usize>,
    pub points: Vec<Option<[f64; 3]>>,
}

impl Track {
    pub fn new(epochs: &[Epoch]) -> Self {
        let first = epochs
            .iter()
            .position(|epoch| epoch.telemetry.position.is_some());
        let Some(first) = first else {
            return Self {
                reference: None,
                points: vec![None; epochs.len()],
            };
        };
        let origin = epochs[first].telemetry.position.as_ref().map(|fix| {
            let (lat, lon) = (
                fix.latitude_deg.to_radians(),
                fix.longitude_deg.to_radians(),
            );
            (lat, lon, ecef(lat, lon, fix.altitude_m))
        });
        let points = epochs
            .iter()
            .map(|epoch| {
                let (lat0, lon0, p0) = origin?;
                let fix = epoch.telemetry.position.as_ref()?;
                let p = ecef(
                    fix.latitude_deg.to_radians(),
                    fix.longitude_deg.to_radians(),
                    fix.altitude_m,
                );
                let d = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
                let (sl, cl, so, co) = (lat0.sin(), lat0.cos(), lon0.sin(), lon0.cos());
                Some([
                    -so * d[0] + co * d[1],
                    -sl * co * d[0] - sl * so * d[1] + cl * d[2],
                    cl * co * d[0] + cl * so * d[1] + sl * d[2],
                ])
            })
            .collect();
        Self {
            reference: Some(first),
            points,
        }
    }

    pub fn last_fix_at_or_before(&self, cursor: usize) -> Option<usize> {
        let end = (cursor + 1).min(self.points.len());
        self.points[..end].iter().rposition(Option::is_some)
    }
}

fn ecef(lat: f64, lon: f64, height: f64) -> [f64; 3] {
    const A: f64 = 6_378_137.0;
    const E2: f64 = 0.006_694_379_990_14;
    let n = A / (1.0 - E2 * lat.sin().powi(2)).sqrt();
    [
        (n + height) * lat.cos() * lon.cos(),
        (n + height) * lat.cos() * lon.sin(),
        (n * (1.0 - E2) + height) * lat.sin(),
    ]
}

/// Split a sparse series into continuous runs (a `None` breaks the line).
pub(super) fn runs(points: impl IntoIterator<Item = Option<[f32; 2]>>) -> Vec<Vec<[f32; 2]>> {
    let mut out = vec![];
    let mut current: Vec<[f32; 2]> = vec![];
    for point in points {
        match point {
            Some(point) => current.push(point),
            None => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// 1-2-5 ladder step at least `raw`.
pub(super) fn nice_step(raw: f64) -> f64 {
    if !(raw.is_finite() && raw > 0.0) {
        return 1.0;
    }
    let power = 10f64.powf(raw.log10().floor());
    let mantissa = raw / power;
    let ladder = if mantissa <= 1.0 {
        1.0
    } else if mantissa <= 2.0 {
        2.0
    } else if mantissa <= 5.0 {
        5.0
    } else {
        10.0
    };
    ladder * power
}

/// A value printed with just enough decimals for a tick spacing of `step`.
pub(super) fn tick_text(value: f64, step: f64) -> String {
    let decimals = if step >= 1.0 {
        0
    } else {
        (-step.log10().floor()) as usize
    };
    let text = format!("{value:.decimals$}");
    if text
        .trim_start_matches('-')
        .chars()
        .all(|c| c == '0' || c == '.')
    {
        text.trim_start_matches('-').to_owned()
    } else {
        text
    }
}

/// Index of the epoch whose start time is closest at-or-before `ms`.
pub(super) fn index_at(times: &[f32], ms: f32) -> usize {
    times.partition_point(|&t| t <= ms).saturating_sub(1)
}

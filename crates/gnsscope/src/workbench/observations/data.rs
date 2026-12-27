//! Pure derivations from recorded epochs. Nothing here invents data: a value is
//! `None` whenever the receiver did not report it at that epoch.

use crate::receiver::Epoch;
use crate::workbench::locked;
use std::collections::BTreeMap;
use std::ops::Range;

/// Keep the cursor lookup aligned with the epochs and cache drawable ranges
/// separately. An interruption between snapshots need not erase either value.
pub(super) struct Cn0Series {
    pub values: Vec<Option<f32>>,
    pub spans: Vec<Range<usize>>,
}

/// Per-PRN C/N₀ series aligned to the run's epochs.
pub(super) struct History {
    pub first_lock: [Option<usize>; 256],
    pub prns: Vec<u8>,
    pub series: Vec<Cn0Series>,
    pub mean: Vec<f32>,
    pub max: Vec<f32>,
    pub seen: Vec<f32>,
    pub lo: f32,
    pub hi: f32,
}

impl History {
    pub fn new(epochs: &[Epoch]) -> Self {
        let mut first_lock = [None; 256];
        let mut by_prn = BTreeMap::new();
        for (k, epoch) in epochs.iter().enumerate() {
            let mut reset = [false; 256];
            for event in &epoch.telemetry.events {
                if let Some(prn) = locked::segment_break(event) {
                    reset[usize::from(prn)] = true;
                }
            }
            for sat in &epoch.telemetry.satellites {
                let cn0 = if locked::is_locked(sat) {
                    first_lock[usize::from(sat.prn)].get_or_insert(k);
                    sat.cn0
                } else {
                    locked::weak_cn0(epochs, k, sat)
                };
                if let Some(value) = cn0.map(|v| v as f32).filter(|v| v.is_finite()) {
                    let line = by_prn.entry(sat.prn).or_insert_with(|| Cn0Series {
                        values: vec![None; epochs.len()],
                        spans: vec![],
                    });
                    if line.values[k].replace(value).is_some() {
                        continue;
                    }
                    if let Some(span) = line.spans.last_mut()
                        && span.end == k
                        && !reset[usize::from(sat.prn)]
                    {
                        span.end += 1;
                    } else {
                        line.spans.push(k..k + 1);
                    }
                }
            }
        }
        let (prns, series): (Vec<_>, Vec<_>) = by_prn.into_iter().unzip();
        let mut mean = vec![];
        let mut max = vec![];
        let mut seen = vec![];
        let (mut min_all, mut max_all) = (f32::INFINITY, f32::NEG_INFINITY);
        for line in &series {
            let values: Vec<f32> = line.values.iter().flatten().copied().collect();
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
            first_lock,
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

#[test]
fn buffered_restarts_break_only_the_affected_trace_and_keep_both_readings() {
    let mut epochs = crate::demo::run().epochs[40..46].to_vec();
    for (e, event) in epochs.iter_mut().zip([
        "TRK G16 locked",
        "TRK G16 weak",
        "TRK G16 recovered",
        "LOSS G16",
        "REACQ G16",
        "TRK G16 start",
    ]) {
        e.telemetry.events = vec![event.into()];
    }
    let history = History::new(&epochs);
    let g16 = &history.series[history.index(16).unwrap()];
    assert!(g16.values.iter().all(Option::is_some));
    assert_eq!(g16.spans, [0..3, 3..4, 4..5, 5..6]);
    let g03 = &history.series[history.index(3).unwrap()];
    assert_eq!(g03.spans.len(), 1);
    assert_eq!(g03.spans[0], 0..6);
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

//! Measurements derived from stored epochs. Nothing here draws; the views only format these.
use crate::config::Settings;
use crate::receiver::{Epoch, Run};
use crate::telemetry::{
    AcqRecord, Candidate, Satellite, Telemetry, TrackDiag, event_kind, event_prn,
};
use crate::workbench::locked;
use gnss_core::pvt::lla_to_ecef;
use std::collections::BTreeMap;

/// Maps stored epochs onto the shared 0..1 timeline.
#[derive(Clone, Copy)]
pub struct Timebase {
    pub duration_ms: usize,
    samples_per_ms: usize,
}

impl Timebase {
    pub fn of(run: &Run, settings: Settings) -> Self {
        Self {
            duration_ms: run.duration_ms(settings),
            samples_per_ms: settings.samples_per_ms().max(1),
        }
    }

    pub fn x(self, epoch: &Epoch) -> f32 {
        epoch.start_sample as f32 / (self.samples_per_ms * self.duration_ms.max(1)) as f32
    }

    pub fn ms(self, epoch: &Epoch) -> usize {
        epoch.start_sample / self.samples_per_ms
    }
}

pub type Points = Vec<Option<[f32; 2]>>;

/// Round a data span outward to multiples of `step`, never returning an empty range.
pub fn nice_range(min: f32, max: f32, step: f32) -> (f32, f32) {
    if !min.is_finite() || !max.is_finite() {
        return (0.0, step);
    }
    let low = (min / step).floor() * step;
    let high = ((max / step).ceil() * step).max(low + step);
    (low, high)
}

// ---------------------------------------------------------------- tracking

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Metric {
    #[default]
    Cn0,
    Doppler,
    Lock,
    DllError,
}

impl Metric {
    pub const ALL: [Self; 4] = [Self::Cn0, Self::Doppler, Self::Lock, Self::DllError];

    pub fn label(self) -> &'static str {
        match self {
            Self::Cn0 => "C/N₀",
            Self::Doppler => "Doppler",
            Self::Lock => "PLL lock",
            Self::DllError => "DLL error",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::Cn0 => "dB-Hz",
            Self::Doppler => "Hz",
            Self::Lock => "0–1",
            Self::DllError => "chips",
        }
    }

    pub fn decimals(self) -> usize {
        match self {
            Self::Cn0 => 0,
            Self::Doppler => 0,
            Self::Lock => 2,
            Self::DllError => 3,
        }
    }

    pub(crate) fn value(self, sat: &Satellite, track: Option<&TrackDiag>) -> Option<f32> {
        match self {
            Self::Cn0 => sat.cn0.map(|value| value as f32),
            Self::Doppler => sat.doppler.map(|value| value as f32),
            Self::Lock => track.map(|track| track.pll_lock),
            Self::DllError => track.map(|track| track.dll_error),
        }
        .filter(|value| value.is_finite())
    }

    /// Axis range for the plotted values.
    pub fn range(self, values: impl Iterator<Item = f32>) -> (f32, f32) {
        let (min, max) = values.fold((f32::INFINITY, f32::NEG_INFINITY), |(min, max), value| {
            (min.min(value), max.max(value))
        });
        match self {
            Self::Lock => (0.0, 1.0),
            _ if !min.is_finite() => match self {
                Self::Cn0 => (15.0, 55.0),
                Self::Doppler => (-5_000.0, 5_000.0),
                _ => (-0.5, 0.5),
            },
            Self::Cn0 => nice_range(min.min(30.0), max.max(50.0), 5.0),
            Self::Doppler => nice_range(min, max, 500.0),
            Self::DllError => {
                let reach = min.abs().max(max.abs()).max(0.05);
                nice_range(-reach, reach, 0.05)
            }
        }
    }
}

/// One epoch-aligned series per PRN that reached confirmed lock.
pub fn metric_history(run: &Run, metric: Metric, base: Timebase) -> BTreeMap<u8, Points> {
    let mut history = BTreeMap::new();
    for (index, epoch) in run.epochs.iter().enumerate() {
        let mut tracks = [None; 256];
        if matches!(metric, Metric::Lock | Metric::DllError) {
            for track in &epoch.telemetry.tracks {
                tracks[usize::from(track.prn)] = Some(track);
            }
        }
        let x = base.x(epoch);
        for sat in &epoch.telemetry.satellites {
            if !locked::is_locked(sat)
                && (metric != Metric::Cn0 || locked::weak_cn0(&run.epochs, index, sat).is_none())
            {
                continue;
            }
            let points = history
                .entry(sat.prn)
                .or_insert_with(|| vec![None; run.epochs.len()]);
            points[index] = metric
                .value(sat, tracks[usize::from(sat.prn)])
                .map(|value| [x, value]);
        }
    }
    history
}

/// Prompt correlator samples of one channel ending at `cursor`, oldest first, scaled to ±1.
pub fn prompt_trail(run: &Run, prn: u8, cursor: usize, length: usize, raw: bool) -> Vec<[f32; 2]> {
    let cursor = cursor.min(run.epochs.len().saturating_sub(1));
    let start = (cursor + 1).saturating_sub(length);
    let epochs = run.epochs.get(start..=cursor).unwrap_or(&[]);
    let prompt = |track: &TrackDiag| {
        track
            .prompt
            .into_iter()
            .all(f32::is_finite)
            .then_some(track.prompt)
    };
    let samples: Vec<_> = if raw {
        epochs
            .iter()
            .filter_map(|epoch| {
                epoch
                    .telemetry
                    .tracks
                    .iter()
                    .find(|track| track.prn == prn)
                    .and_then(prompt)
            })
            .collect()
    } else {
        let mut samples: Vec<_> = epochs
            .iter()
            .rev()
            .map_while(|epoch| locked::track_at(epoch, prn).and_then(prompt))
            .collect();
        samples.reverse();
        samples
    };
    let scale = samples
        .iter()
        .fold(0.0_f32, |max, [i, q]| max.max(i.abs()).max(q.abs()));
    if scale <= 0.0 {
        return Vec::new();
    }
    samples
        .into_iter()
        .map(|[i, q]| [i / scale, q / scale])
        .collect()
}

/// Share of prompt energy that falls in-phase (1 = all signal in I, 0.5 = random phase).
pub fn in_phase_fraction(trail: &[[f32; 2]]) -> Option<f32> {
    let (i, q) = trail
        .iter()
        .fold((0.0_f32, 0.0_f32), |(i, q), [a, b]| (i + a * a, q + b * b));
    (i + q > 0.0).then(|| i / (i + q))
}

// ------------------------------------------------------------- acquisition

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AcqSort {
    #[default]
    Prn,
    Ratio,
    Doppler,
    Time,
}

#[derive(Clone, Copy, Debug)]
pub struct AcqRow {
    pub prn: u8,
    pub latest: AcqRecord,
    pub best: AcqRecord,
    pub scans: u32,
    pub detections: u32,
}

/// Per-PRN acquisition summary over every stored epoch up to and including `upto`.
pub fn acquisition_rows(run: &Run, upto: usize) -> Vec<AcqRow> {
    let mut rows: BTreeMap<u8, AcqRow> = BTreeMap::new();
    for epoch in run.epochs.iter().take(upto.saturating_add(1)) {
        for record in &epoch.telemetry.acquisitions {
            let row = rows.entry(record.prn).or_insert(AcqRow {
                prn: record.prn,
                latest: *record,
                best: *record,
                scans: 0,
                detections: 0,
            });
            row.latest = *record;
            if (record.detected, record.peak_ratio) > (row.best.detected, row.best.peak_ratio) {
                row.best = *record;
            }
            row.scans += u32::from(record.scans);
            row.detections += u32::from(record.detected);
        }
    }
    rows.into_values().collect()
}

pub fn sort_acquisitions(rows: &mut [AcqRow], sort: AcqSort, descending: bool) {
    rows.sort_by(|a, b| {
        let order = match sort {
            AcqSort::Prn => a.prn.cmp(&b.prn),
            AcqSort::Ratio => a.best.peak_ratio.total_cmp(&b.best.peak_ratio),
            AcqSort::Doppler => a.best.doppler_hz.total_cmp(&b.best.doppler_hz),
            AcqSort::Time => a.latest.at_ms.cmp(&b.latest.at_ms),
        }
        .then(a.prn.cmp(&b.prn));
        if descending { order.reverse() } else { order }
    });
}

// -------------------------------------------------------------- navigation

/// `(prn, subframe id)` of a `NAV Gxx SFn TOW …` event.
pub fn parse_subframe(event: &str) -> Option<(u8, u8)> {
    if event_kind(event) != "NAV" {
        return None;
    }
    let id = event
        .split_whitespace()
        .find_map(|word| word.strip_prefix("SF")?.parse().ok())?;
    Some((event_prn(event)?, id))
}

/// Subframe arrivals per PRN as `(timeline fraction, subframe id)`.
pub fn subframe_arrivals(run: &Run, base: Timebase) -> BTreeMap<u8, Vec<(f32, u8)>> {
    let mut arrivals: BTreeMap<u8, Vec<(f32, u8)>> = BTreeMap::new();
    for epoch in &run.epochs {
        for (prn, id) in epoch
            .telemetry
            .events
            .iter()
            .filter_map(|event| parse_subframe(event))
        {
            arrivals.entry(prn).or_default().push((base.x(epoch), id));
        }
    }
    arrivals
}

/// Event occurrences as `(epoch index, kind)`, optionally for one satellite.
pub fn event_marks(
    run: &Run,
    kinds: &[&str],
    includes: impl Fn(Option<u8>) -> bool + Copy,
) -> Vec<(usize, String)> {
    let mut history = crate::loss::History::default();
    run.epochs
        .iter()
        .enumerate()
        .flat_map(|(index, epoch)| {
            let frame = history.advance(index, &epoch.telemetry);
            epoch
                .telemetry
                .events
                .iter()
                .enumerate()
                .filter(move |(_, event)| {
                    kinds.contains(&event_kind(event)) && includes(event_prn(event))
                })
                .map(move |(ordinal, event)| {
                    (
                        index,
                        frame
                            .class(ordinal)
                            .map(crate::loss::Incident::key)
                            .unwrap_or_else(|| event_kind(event))
                            .to_owned(),
                    )
                })
        })
        .collect()
}

// ---------------------------------------------------------------- position

#[derive(Clone, Copy, Debug)]
pub struct Fix {
    pub epoch: usize,
    pub x: f32,
    pub ms: usize,
    pub ecef: [f64; 3],
    pub lla_deg: [f64; 3],
}

pub(super) fn pvt_age(telemetry: &Telemetry) -> Option<u32> {
    telemetry
        .pvt_age_ms
        .or_else(|| telemetry.position.as_ref()?.age_ms)
}

// Archives without either age field keep their original per-snapshot behavior.
pub(super) fn is_new_pvt(telemetry: &Telemetry) -> bool {
    matches!(pvt_age(telemetry), None | Some(0))
}

/// Source epoch for the position displayed at the cursor, if it was recorded.
pub(super) fn fix_source(run: &Run, base: Timebase, cursor: usize) -> Option<usize> {
    let epoch = run.epochs.get(cursor)?;
    epoch.telemetry.position.as_ref()?;
    let age = match pvt_age(&epoch.telemetry) {
        None | Some(0) => return Some(cursor),
        Some(age) => age,
    };
    let source_ms = base.ms(epoch).checked_sub(age as usize)?;
    let earlier = &run.epochs[..cursor];
    let index = earlier.partition_point(|epoch| base.ms(epoch) < source_ms);
    earlier
        .get(index)
        .filter(|epoch| {
            base.ms(epoch) == source_ms
                && is_new_pvt(&epoch.telemetry)
                && epoch.telemetry.position.is_some()
        })
        .map(|_| index)
}

pub fn fixes(run: &Run, base: Timebase) -> Vec<Fix> {
    run.epochs
        .iter()
        .enumerate()
        .filter(|(_, epoch)| is_new_pvt(&epoch.telemetry))
        .filter_map(|(index, epoch)| {
            let fix = epoch.telemetry.position.as_ref()?;
            let lla_deg = [fix.latitude_deg, fix.longitude_deg, fix.altitude_m];
            let ecef = fix.ecef.unwrap_or_else(|| {
                lla_to_ecef([lla_deg[0].to_radians(), lla_deg[1].to_radians(), lla_deg[2]])
            });
            Some(Fix {
                epoch: index,
                x: base.x(epoch),
                ms: base.ms(epoch),
                ecef,
                lla_deg,
            })
        })
        .collect()
}

/// Rotate an ECEF difference into east/north/up at the given geodetic reference.
pub fn enu(delta: [f64; 3], latitude_rad: f64, longitude_rad: f64) -> [f64; 3] {
    let (sin_lat, cos_lat) = latitude_rad.sin_cos();
    let (sin_lon, cos_lon) = longitude_rad.sin_cos();
    [
        -sin_lon * delta[0] + cos_lon * delta[1],
        -sin_lat * cos_lon * delta[0] - sin_lat * sin_lon * delta[1] + cos_lat * delta[2],
        cos_lat * cos_lon * delta[0] + cos_lat * sin_lon * delta[1] + sin_lat * delta[2],
    ]
}

fn minus(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Reference {
    #[default]
    Median,
    First,
    Pinned,
    Trend,
}

impl Reference {
    pub const ALL: [Self; 4] = [Self::Median, Self::First, Self::Pinned, Self::Trend];

    pub fn label(self) -> &'static str {
        match self {
            Self::Median => "Run median",
            Self::First => "First fix",
            Self::Pinned => "Pinned",
            Self::Trend => "Linear trend",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ErrorPoint {
    pub epoch: usize,
    pub x: f32,
    pub east: f64,
    pub north: f64,
    pub up: f64,
}

impl ErrorPoint {
    pub fn horizontal(&self) -> f64 {
        self.east.hypot(self.north)
    }
}

#[derive(Clone, Debug)]
pub struct ErrorTrack {
    pub points: Vec<ErrorPoint>,
    /// What the errors are measured against, in plain words.
    pub reference: String,
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        0.5 * (sorted[mid - 1] + sorted[mid])
    }
}

/// Least-squares line `value = a + b·t`; falls back to the mean for a single instant.
fn line_fit(times: &[f64], values: &[f64]) -> (f64, f64) {
    let n = times.len() as f64;
    let mean_t = times.iter().sum::<f64>() / n;
    let mean_v = values.iter().sum::<f64>() / n;
    let spread: f64 = times.iter().map(|t| (t - mean_t).powi(2)).sum();
    if spread <= 0.0 {
        return (mean_v, 0.0);
    }
    let slope = times
        .iter()
        .zip(values)
        .map(|(t, v)| (t - mean_t) * (v - mean_v))
        .sum::<f64>()
        / spread;
    (mean_v - slope * mean_t, slope)
}

/// East/north/up of every fix relative to the chosen reference.
pub fn error_track(fixes: &[Fix], mode: Reference, pinned: Option<usize>) -> Option<ErrorTrack> {
    let first = fixes.first()?;
    let [latitude, longitude, _] = first.lla_deg;
    let (lat, lon) = (latitude.to_radians(), longitude.to_radians());
    let local: Vec<[f64; 3]> = fixes
        .iter()
        .map(|fix| enu(minus(fix.ecef, first.ecef), lat, lon))
        .collect();
    let axis = |index: usize| local.iter().map(|value| value[index]).collect::<Vec<_>>();
    let (e, n, u) = (axis(0), axis(1), axis(2));
    let times: Vec<f64> = fixes.iter().map(|fix| fix.ms as f64 / 1_000.0).collect();
    let (offsets, reference): (Vec<[f64; 3]>, String) = match mode {
        Reference::First => (vec![[0.0; 3]; fixes.len()], "first fix".into()),
        Reference::Pinned => {
            let index = fixes.binary_search_by_key(&pinned?, |fix| fix.epoch).ok()?;
            (
                vec![local[index]; fixes.len()],
                format!("fix pinned at {:.3} s", fixes[index].ms as f64 / 1_000.0),
            )
        }
        Reference::Trend if fixes.len() >= 2 => {
            let fits = [&e, &n, &u].map(|values| line_fit(&times, values));
            (
                times
                    .iter()
                    .map(|time| fits.map(|(offset, slope)| offset + slope * time))
                    .collect(),
                "least-squares line through the run".into(),
            )
        }
        _ => (
            vec![[median(&e), median(&n), median(&u)]; fixes.len()],
            "run median".into(),
        ),
    };
    let points = fixes
        .iter()
        .zip(local.iter().zip(&offsets))
        .map(|(fix, (value, offset))| ErrorPoint {
            epoch: fix.epoch,
            x: fix.x,
            east: value[0] - offset[0],
            north: value[1] - offset[1],
            up: value[2] - offset[2],
        })
        .collect();
    Some(ErrorTrack { points, reference })
}

#[derive(Clone, Copy, Debug)]
pub struct ErrorStats {
    pub count: usize,
    pub mean: [f64; 3],
    pub rms_horizontal: f64,
    pub rms_vertical: f64,
    pub cep50: f64,
    pub cep95: f64,
    pub max_horizontal: f64,
}

fn nearest_rank(sorted: &[f64], fraction: f64) -> f64 {
    let rank = (fraction * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

pub fn error_stats(points: &[ErrorPoint]) -> Option<ErrorStats> {
    if points.is_empty() {
        return None;
    }
    let n = points.len() as f64;
    let mut horizontal: Vec<f64> = points.iter().map(ErrorPoint::horizontal).collect();
    let mean = [
        points.iter().map(|p| p.east).sum::<f64>() / n,
        points.iter().map(|p| p.north).sum::<f64>() / n,
        points.iter().map(|p| p.up).sum::<f64>() / n,
    ];
    let rms_horizontal = (horizontal.iter().map(|h| h * h).sum::<f64>() / n).sqrt();
    let rms_vertical = (points.iter().map(|p| p.up * p.up).sum::<f64>() / n).sqrt();
    horizontal.sort_by(f64::total_cmp);
    Some(ErrorStats {
        count: points.len(),
        mean,
        rms_horizontal,
        rms_vertical,
        cep50: nearest_rank(&horizontal, 0.5),
        cep95: nearest_rank(&horizontal, 0.95),
        max_horizontal: *horizontal.last()?,
    })
}

/// Latest fix at or before `cursor`.
pub fn last_fix_before(fixes: &[Fix], cursor: usize) -> Option<&Fix> {
    fixes.iter().rev().find(|fix| fix.epoch <= cursor)
}

// ----------------------------------------------------------------- compare

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Basis {
    #[default]
    Selected,
    Raw,
    Smoothed,
    Kalman,
}

impl Basis {
    pub const ALL: [Self; 4] = [Self::Selected, Self::Raw, Self::Smoothed, Self::Kalman];

    pub fn label(self) -> &'static str {
        match self {
            Self::Selected => "Selected",
            Self::Raw => "Raw",
            Self::Smoothed => "Smoothed",
            Self::Kalman => "Kalman",
        }
    }

    pub fn pick(self, candidates: &[Candidate]) -> Option<&Candidate> {
        match self {
            Self::Selected => candidates.iter().find(|candidate| candidate.selected),
            other => candidates
                .iter()
                .find(|candidate| candidate.kind == other.label()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Delta {
    pub east: f64,
    pub north: f64,
    pub up: f64,
}

impl Delta {
    pub fn horizontal(&self) -> f64 {
        self.east.hypot(self.north)
    }

    pub fn distance(&self) -> f64 {
        self.horizontal().hypot(self.up)
    }
}

/// `candidate − base` in the local frame of `base`; `None` unless both converged.
pub fn delta(candidate: &Candidate, base: &Candidate) -> Option<Delta> {
    let [latitude, longitude, _] = base.geodetic?;
    let local = enu(
        minus(candidate.ecef?, base.ecef?),
        latitude.to_radians(),
        longitude.to_radians(),
    );
    Some(Delta {
        east: local[0],
        north: local[1],
        up: local[2],
    })
}

/// Horizontal distance of one candidate kind from the basis at each new PVT epoch.
pub fn delta_series(run: &Run, kind: &str, basis: Basis, base: Timebase) -> Points {
    run.epochs
        .iter()
        .map(|epoch| {
            if !is_new_pvt(&epoch.telemetry) {
                return None;
            }
            let candidates = &epoch.telemetry.candidates;
            let reference = basis.pick(candidates)?;
            let candidate = candidates.iter().find(|candidate| candidate.kind == kind)?;
            let delta = delta(candidate, reference)?;
            Some([base.x(epoch), delta.horizontal() as f32])
        })
        .collect()
}

pub fn series_stats(points: &Points) -> Option<(f32, f32, usize)> {
    let values: Vec<f32> = points.iter().flatten().map(|[_, y]| *y).collect();
    (!values.is_empty()).then(|| {
        (
            values.iter().sum::<f32>() / values.len() as f32,
            values.iter().copied().fold(0.0, f32::max),
            values.len(),
        )
    })
}

// ------------------------------------------------------------------ signal

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpectrumSummary {
    pub floor_db: f32,
    pub peak_db: f32,
    pub peak_mhz: f32,
    pub dc_spur_db: f32,
}

/// Noise floor (median), strongest bin and DC spur of an fft-shifted dBFS spectrum.
pub fn spectrum_summary(bins: &[f32], nyquist_mhz: f64) -> Option<SpectrumSummary> {
    if bins.len() < 4 {
        return None;
    }
    let mut sorted = bins.to_vec();
    sorted.sort_by(f32::total_cmp);
    let floor_db = sorted[sorted.len() / 2];
    let (peak_bin, &peak_db) = bins.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))?;
    let center = bins.len() / 2;
    Some(SpectrumSummary {
        floor_db,
        peak_db,
        peak_mhz: ((peak_bin as f64 - center as f64) / bins.len() as f64 * 2.0 * nyquist_mhz)
            as f32,
        dc_spur_db: bins[center] - floor_db,
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::telemetry::{Angles, Channel, Position, Satellite, Telemetry, TrackDiag};

    fn epoch(ms: usize, telemetry: Telemetry) -> Epoch {
        Epoch {
            start_sample: ms * 4_000,
            samples: 4_000,
            rms_dbfs: -20.0,
            spectrum_dbfs: None,
            telemetry,
        }
    }

    fn run_of(epochs: Vec<Epoch>) -> Run {
        Run {
            epochs,
            ..Run::default()
        }
    }

    fn fix_at(lat: f64, lon: f64, alt: f64) -> Position {
        Position {
            kind: "Raw".into(),
            latitude_deg: lat,
            longitude_deg: lon,
            altitude_m: alt,
            speed_mps: None,
            pdop: None,
            used: 5,
            gps_week: None,
            gps_week_mod_1024: None,
            week_conflict: false,
            gps_time: None,
            ecef: None,
            hdop: None,
            vdop: None,
            horizontal_sigma_m: None,
            vertical_sigma_m: None,
            residual_rms_m: None,
            clock_bias_s: None,
            age_ms: None,
            utc: None,
        }
    }

    fn base_for(run: &Run) -> Timebase {
        Timebase::of(run, Settings::default())
    }

    fn walk(offsets_m: &[[f64; 3]]) -> Run {
        // Metres of north/east/up around a reference near 41°N.
        run_of(
            offsets_m
                .iter()
                .enumerate()
                .map(|(index, [north, east, up])| {
                    let lat = 41.0 + north / 111_132.0;
                    let lon = 2.0 + east / (111_320.0 * 41.0_f64.to_radians().cos());
                    epoch(
                        index * 10,
                        Telemetry {
                            position: Some(fix_at(lat, lon, 100.0 + up)),
                            ..Telemetry::default()
                        },
                    )
                })
                .collect(),
        )
    }

    #[test]
    fn enu_rotation_matches_the_local_axes() {
        // At lat 0, lon 0: east = +Y, north = +Z, up = +X in ECEF.
        let local = enu([1.0, 2.0, 3.0], 0.0, 0.0);
        assert_eq!(local, [2.0, 3.0, 1.0]);
        // At the north pole facing lon 0, up is +Z and north is -X.
        let pole = enu([1.0, 0.0, 0.0], std::f64::consts::FRAC_PI_2, 0.0);
        assert!((pole[1] + 1.0).abs() < 1e-12 && pole[2].abs() < 1e-12);
    }

    #[test]
    fn error_track_recovers_metre_offsets_from_geodetic_fixes() {
        let run = walk(&[[0.0, 0.0, 0.0], [3.0, 4.0, 1.0], [0.0, 0.0, 2.0]]);
        let fixes = fixes(&run, base_for(&run));
        assert_eq!(fixes.len(), 3);
        let first = error_track(&fixes, Reference::First, None).unwrap();
        assert_eq!(first.reference, "first fix");
        let p = first.points[1];
        assert!((p.north - 3.0).abs() < 0.01 && (p.east - 4.0).abs() < 0.01);
        assert!((p.horizontal() - 5.0).abs() < 0.01 && (p.up - 1.0).abs() < 0.01);
        let median = error_track(&fixes, Reference::Median, None).unwrap();
        // North and east medians sit at the origin; the vertical median is the middle fix.
        assert!((median.points[1].horizontal() - 5.0).abs() < 0.01);
        assert!(median.points[1].up.abs() < 0.01 && (median.points[2].up - 1.0).abs() < 0.01);
    }

    #[test]
    fn pinned_reference_requires_an_existing_fix_at_the_pinned_epoch() {
        let run = walk(&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [20.0, 0.0, 0.0]]);
        let fixes = fixes(&run, base_for(&run));
        let track = error_track(&fixes, Reference::Pinned, Some(1)).unwrap();
        assert!(track.points[1].north.abs() < 1e-6);
        assert!((track.points[2].north - 10.0).abs() < 0.01);
        assert!(track.reference.starts_with("fix pinned"));
        assert!(error_track(&fixes, Reference::Pinned, None).is_none());
        assert!(error_track(&fixes[1..], Reference::Pinned, Some(0)).is_none());
    }

    #[test]
    fn linear_trend_removes_steady_motion_but_keeps_jitter() {
        let offsets: Vec<[f64; 3]> = (0..20)
            .map(|index| {
                let jitter = if index % 2 == 0 { 0.5 } else { -0.5 };
                [index as f64 * 1.5 + jitter, index as f64 * 0.5, 0.0]
            })
            .collect();
        let run = walk(&offsets);
        let fixes = fixes(&run, base_for(&run));
        let track = error_track(&fixes, Reference::Trend, None).unwrap();
        let stats = error_stats(&track.points).unwrap();
        assert!(stats.rms_horizontal < 0.6, "{stats:?}");
        assert!(stats.rms_horizontal > 0.3, "{stats:?}");
        let median =
            error_stats(&error_track(&fixes, Reference::Median, None).unwrap().points).unwrap();
        assert!(median.rms_horizontal > 5.0);
    }

    #[test]
    fn error_statistics_use_nearest_rank_percentiles() {
        let points: Vec<_> = (1..=20)
            .map(|step| ErrorPoint {
                epoch: step,
                x: 0.0,
                east: f64::from(step as u32),
                north: 0.0,
                up: -1.0,
            })
            .collect();
        let stats = error_stats(&points).unwrap();
        assert_eq!(stats.count, 20);
        assert_eq!(stats.cep50, 10.0);
        assert_eq!(stats.cep95, 19.0);
        assert_eq!(stats.max_horizontal, 20.0);
        assert_eq!(stats.rms_vertical, 1.0);
        assert!((stats.mean[0] - 10.5).abs() < 1e-12 && stats.mean[2] == -1.0);
        assert!(error_stats(&[]).is_none());
        assert!(error_track(&[], Reference::Median, None).is_none());
    }

    #[test]
    fn last_fix_search_ignores_future_fixes() {
        let run = walk(&[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
        let list = fixes(&run, base_for(&run));
        assert_eq!(last_fix_before(&list, 1).unwrap().epoch, 1);
        assert_eq!(last_fix_before(&list, 99).unwrap().epoch, 2);
        assert!(last_fix_before(&list[1..], 0).is_none());
    }

    fn candidate(kind: &str, selected: bool, geodetic: Option<[f64; 3]>) -> Candidate {
        Candidate {
            kind: kind.into(),
            selected,
            status: "Available".into(),
            converged: geodetic.is_some(),
            ecef: geodetic
                .map(|[lat, lon, h]| lla_to_ecef([lat.to_radians(), lon.to_radians(), h])),
            geodetic,
            clock_bias_s: None,
            speed_mps: None,
            pdop: None,
            used: 5,
            residual_rms_m: None,
        }
    }

    /// Reproduce the observed LabSat 4 snapshot counts and cursor times without a recording.
    pub(in crate::workbench::diagnostics) fn labsat_pvt_replay() -> Run {
        let mut epochs: Vec<_> = (0..821)
            .map(|i| epoch(i * 50, Telemetry::default()))
            .collect();
        let candidates = |selected| {
            ["Raw", "Smoothed", "Kalman"]
                .into_iter()
                .enumerate()
                .map(|(i, kind)| candidate(kind, selected && i == 2, Some([0., i as f64, 0.])))
                .collect()
        };
        epochs.extend((0..36).map(|i| {
            epoch(
                43_999 + i * 50,
                Telemetry {
                    pvt_age_ms: Some(0),
                    candidates: candidates(false),
                    ..Telemetry::default()
                },
            )
        }));
        for i in 0..63 {
            let mut position = fix_at(0., 0., 0.);
            // Include identical coordinates at consecutive independent PVT epochs.
            position.ecef = Some([6_378_137., (i / 2) as f64, 0.]);
            let ages = [0, 41, 100, 200, 300, 400, 663, 800];
            for &age in &ages[..if i < 48 { 8 } else { 7 }] {
                let mut position = position.clone();
                position.age_ms = Some(age);
                epochs.push(epoch(
                    46_999 + i * 1_000 + age as usize,
                    Telemetry {
                        pvt_age_ms: Some(age),
                        position: Some(position),
                        candidates: candidates(true),
                        ..Telemetry::default()
                    },
                ));
            }
        }
        run_of(epochs)
    }

    #[test]
    fn labsat_replay_statistics_track_only_new_pvt_epochs() {
        let run = labsat_pvt_replay();
        let base = base_for(&run);
        assert_eq!(run.epochs.len(), 1_346);
        assert_eq!(
            run.epochs
                .iter()
                .filter(|e| e.telemetry.position.is_some())
                .count(),
            489
        );
        let fixes = fixes(&run, base);
        assert_eq!(fixes.len(), 63);
        assert_eq!(fixes[0].ecef, fixes[1].ecef);
        assert_eq!(fixes[0].ms, 46_999);
        assert_eq!(fixes[62].ms, 108_999);
        let epoch_at = |ms| {
            run.epochs
                .iter()
                .position(|epoch| base.ms(epoch) == ms)
                .unwrap()
        };
        for (mode, expected_mean) in [(Reference::Median, 16.0 / 63.0), (Reference::Trend, 0.)] {
            let track = error_track(&fixes, mode, None).unwrap();
            let stats = error_stats(&track.points).unwrap();
            assert_eq!(stats.count, 63);
            assert!((stats.mean[0] - expected_mean).abs() < 1e-9);
        }
        for kind in ["Raw", "Smoothed", "Kalman"] {
            let selected = delta_series(&run, kind, Basis::Selected, base);
            let named = delta_series(&run, kind, Basis::Raw, base);
            assert_eq!(series_stats(&selected).unwrap().2, 63);
            assert_eq!(series_stats(&named).unwrap().2, 99);
            let unselected = epoch_at(43_999);
            let held = epoch_at(47_040);
            assert!(selected[unselected].is_none() && named[unselected].is_some());
            assert!(selected[held].is_none() && named[held].is_none());
        }
    }

    #[test]
    fn pvt_age_prefers_snapshot_age_and_falls_back_for_older_archives() {
        let samples = [
            (100, None, None),
            (110, None, Some(10)),
            (120, Some(0), Some(20)),
            (130, Some(10), Some(0)),
            (150, Some(20), None), // The claimed 130 ms source is itself held.
            (160, Some(19), None), // There is no saved epoch at 141 ms.
        ];
        let mut run = run_of(
            samples
                .into_iter()
                .map(|(ms, age, position_age)| {
                    let mut position = fix_at(0., 0., 0.);
                    position.age_ms = position_age;
                    epoch(
                        ms,
                        Telemetry {
                            pvt_age_ms: age,
                            position: Some(position),
                            candidates: vec![candidate("Raw", true, Some([0.; 3]))],
                            ..Telemetry::default()
                        },
                    )
                })
                .collect(),
        );
        run.epochs.push(epoch(
            170,
            Telemetry {
                pvt_age_ms: Some(5),
                candidates: vec![candidate("Raw", false, Some([0.; 3]))],
                ..Telemetry::default()
            },
        ));
        let base = base_for(&run);
        assert_eq!(
            (0..6)
                .map(|cursor| fix_source(&run, base, cursor))
                .collect::<Vec<_>>(),
            [Some(0), Some(0), Some(2), Some(2), None, None]
        );
        assert_eq!(
            fixes(&run, base)
                .iter()
                .map(|fix| fix.ms)
                .collect::<Vec<_>>(),
            [100, 120]
        );
        let series = delta_series(&run, "Raw", Basis::Raw, base);
        assert_eq!(
            series.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, true, false, false, false, false]
        );
    }

    #[test]
    fn candidate_deltas_are_expressed_in_the_basis_frame() {
        let kalman = candidate("Kalman", true, Some([41.0, 2.0, 100.0]));
        let east = 2.0 + 3.0 / (111_320.0 * 41.0_f64.to_radians().cos());
        let raw = candidate("Raw", false, Some([41.0 + 4.0 / 111_132.0, east, 102.0]));
        let d = delta(&raw, &kalman).unwrap();
        assert!((d.north - 4.0).abs() < 0.02 && (d.east - 3.0).abs() < 0.02);
        assert!((d.horizontal() - 5.0).abs() < 0.03 && (d.up - 2.0).abs() < 0.01);
        assert!((d.distance() - 29.0_f64.sqrt()).abs() < 0.03);
        let missing = candidate("Smoothed", false, None);
        assert!(delta(&missing, &kalman).is_none() && delta(&kalman, &missing).is_none());
        let all = [raw, missing, kalman];
        assert_eq!(Basis::Selected.pick(&all).unwrap().kind, "Kalman");
        assert_eq!(Basis::Raw.pick(&all).unwrap().kind, "Raw");
        assert!(Basis::Smoothed.pick(&all).unwrap().geodetic.is_none());
    }

    #[test]
    fn delta_series_skips_epochs_without_both_solutions() {
        let epochs = (0..3)
            .map(|index| {
                let kalman = candidate("Kalman", true, Some([41.0, 2.0, 0.0]));
                let raw = candidate(
                    "Raw",
                    false,
                    (index != 1).then_some([
                        41.0 + 2.0 * (index as f64 + 1.0) / 111_132.0,
                        2.0,
                        0.0,
                    ]),
                );
                epoch(
                    index * 10,
                    Telemetry {
                        candidates: vec![raw, kalman],
                        ..Telemetry::default()
                    },
                )
            })
            .collect();
        let run = run_of(epochs);
        let series = delta_series(&run, "Raw", Basis::Selected, base_for(&run));
        assert!(series[1].is_none());
        assert!((series[0].unwrap()[1] - 2.0).abs() < 0.02);
        assert!((series[2].unwrap()[1] - 6.0).abs() < 0.03);
        let (mean, max, count) = series_stats(&series).unwrap();
        assert_eq!(count, 2);
        assert!((mean - 4.0).abs() < 0.05 && (max - 6.0).abs() < 0.03);
        assert!(series_stats(&vec![None]).is_none());
    }

    fn satellite(prn: u8, cn0: Option<f64>) -> Satellite {
        Satellite {
            prn,
            channel: Channel::Healthy,
            cn0,
            doppler: cn0.map(|value| value * 10.0),
            pseudorange: None,
            angles: None::<Angles>,
        }
    }

    #[test]
    fn metric_series_leaves_gaps_where_a_channel_is_not_tracked() {
        let epochs = [
            Channel::Healthy,
            Channel::Lost,
            Channel::Suspect,
            Channel::Reacquiring,
            Channel::Tracking,
            Channel::Healthy,
            Channel::Healthy,
        ]
        .into_iter()
        .enumerate()
        .map(|(index, channel)| {
            let mut sat = satellite(22, Some(f64::from(index as u32) + 40.0));
            sat.channel = channel;
            let mut candidate = satellite(3, Some(59.0));
            candidate.channel = Channel::Tracking;
            if index == 5 {
                sat.cn0 = Some(f64::NAN);
            }
            epoch(
                index * 10,
                Telemetry {
                    satellites: vec![candidate, sat, satellite(24, None)],
                    tracks: vec![TrackDiag {
                        profile: None,
                        profile_limited: false,
                        prn: 22,
                        prompt: [3.0, 0.0],
                        early: 1.0,
                        late: 1.0,
                        code_phase_chips: 1.0,
                        dll_error: 0.01,
                        pll_lock: 0.9,
                        ms_in_bit: 0,
                    }],
                    ..Telemetry::default()
                },
            )
        })
        .collect();
        let run = run_of(epochs);
        let base = base_for(&run);
        let history = metric_history(&run, Metric::Cn0, base);
        assert_eq!(history.keys().copied().collect::<Vec<_>>(), [22, 24]);
        let cn0 = &history[&22];
        assert_eq!(
            cn0.iter().map(Option::is_some).collect::<Vec<_>>(),
            [true, false, false, false, false, false, true]
        );
        assert_eq!(cn0[6].unwrap()[1], 46.0);
        assert!(history[&24].iter().all(Option::is_none));
        for metric in [Metric::Doppler, Metric::Lock, Metric::DllError] {
            let history = metric_history(&run, metric, base);
            assert_eq!(
                history[&22].iter().map(Option::is_some).collect::<Vec<_>>(),
                [true, false, false, false, false, true, true]
            );
        }
        assert!(prompt_trail(&run, 22, 3, 10, false).is_empty());
        assert_eq!(prompt_trail(&run, 22, 6, 10, false).len(), 2);
        assert_eq!(prompt_trail(&run, 22, 6, 10, true).len(), 7);
    }

    #[test]
    fn weak_readings_need_present_data_and_uninterrupted_confirmed_tracking() {
        let mut frame = crate::demo::run().epochs[40].clone();
        let prn = 31;
        frame.telemetry.events.clear();
        let mut run = run_of(vec![frame.clone()]);
        let sat = frame
            .telemetry
            .satellites
            .iter_mut()
            .find(|s| s.prn == prn)
            .unwrap();
        assert!(locked::is_locked(sat));
        sat.channel = Channel::Suspect;
        sat.cn0 = Some(33.5);
        frame.telemetry.events.push("TRK G31 weak".into());
        run.epochs.extend([frame.clone(), frame.clone()]);
        let series = |r: &Run| metric_history(r, Metric::Cn0, base_for(r))[&prn].clone();
        assert_eq!(series(&run)[2].unwrap()[1], 33.5);
        assert!(locked::track_at(&run.epochs[2], prn).is_none());
        assert!(locked::mean_cn0(&frame.telemetry.satellites, Some(prn)).is_none());
        for event in ["LOSS G31", "REACQ G31 searching", "TRK G31 start"] {
            run.epochs[1].telemetry.events = vec![event.into()];
            assert_eq!(&series(&run)[1..], &[None, None]);
        }
        run.epochs[1].telemetry.events = vec!["LOSS G03".into()];
        for value in [None, Some(0.), Some(f64::NAN), Some(f64::INFINITY)] {
            run.epochs[1]
                .telemetry
                .satellites
                .iter_mut()
                .find(|s| s.prn == prn)
                .unwrap()
                .cn0 = value;
            assert_eq!(series(&run)[1], None);
            assert_eq!(series(&run)[2].unwrap()[1], 33.5);
        }
        run.epochs[2].telemetry.tracks.clear();
        assert_eq!(series(&run)[2], None);
    }

    #[test]
    fn metric_ranges_are_rounded_and_never_empty() {
        assert_eq!(
            Metric::Cn0.range([33.2_f32, 47.9].into_iter()),
            (30.0, 50.0)
        );
        assert_eq!(
            Metric::Cn0.range([22.0_f32, 58.0].into_iter()),
            (20.0, 60.0)
        );
        assert_eq!(Metric::Cn0.range(std::iter::empty()), (15.0, 55.0));
        assert_eq!(Metric::Lock.range([0.4_f32].into_iter()), (0.0, 1.0));
        let (low, high) = Metric::DllError.range([-0.07_f32, 0.02].into_iter());
        assert!((low + 0.1).abs() < 1e-6 && (high - 0.1).abs() < 1e-6);
        assert_eq!(
            Metric::Doppler.range([1_200.0_f32, 1_200.0].into_iter()),
            (1_000.0, 1_500.0)
        );
        assert_eq!(nice_range(f32::NAN, 1.0, 5.0), (0.0, 5.0));
    }

    #[test]
    fn prompt_trail_is_windowed_to_the_cursor_and_normalised() {
        let epochs = (0..6)
            .map(|index| {
                epoch(
                    index * 10,
                    Telemetry {
                        satellites: vec![satellite(9, None)],
                        tracks: vec![TrackDiag {
                            profile: None,
                            profile_limited: false,
                            prn: 9,
                            prompt: [100.0 * (index as f32 + 1.0), 20.0],
                            early: 0.0,
                            late: 0.0,
                            code_phase_chips: 0.0,
                            dll_error: 0.0,
                            pll_lock: 1.0,
                            ms_in_bit: 0,
                        }],
                        ..Telemetry::default()
                    },
                )
            })
            .collect();
        let run = run_of(epochs);
        let trail = prompt_trail(&run, 9, 3, 2, false);
        assert_eq!(trail.len(), 2);
        assert_eq!(trail[1][0], 1.0);
        assert!((trail[0][0] - 0.75).abs() < 1e-6);
        assert!(prompt_trail(&run, 9, 99, 3, false).len() == 3);
        assert!(prompt_trail(&run, 2, 3, 4, false).is_empty());
        let fraction = in_phase_fraction(&trail).unwrap();
        assert!(fraction > 0.98);
        assert!((in_phase_fraction(&[[0.0, 1.0], [1.0, 0.0]]).unwrap() - 0.5).abs() < 1e-6);
        assert!(in_phase_fraction(&[]).is_none());
    }

    fn record(prn: u8, ratio: f32, detected: bool, at_ms: u32, scans: u16) -> AcqRecord {
        AcqRecord {
            prn,
            at_ms,
            doppler_hz: prn as f32 * 100.0,
            code_phase: 5.0,
            peak_ratio: ratio,
            detected,
            scans,
        }
    }

    #[test]
    fn acquisition_rows_accumulate_only_up_to_the_cursor() {
        let epochs = vec![
            epoch(
                0,
                Telemetry {
                    acquisitions: vec![record(4, 1.5, false, 0, 2), record(9, 3.4, true, 0, 1)],
                    ..Telemetry::default()
                },
            ),
            epoch(
                10,
                Telemetry {
                    acquisitions: vec![record(4, 2.2, false, 10, 3)],
                    ..Telemetry::default()
                },
            ),
            epoch(
                20,
                Telemetry {
                    acquisitions: vec![record(4, 3.9, true, 20, 1)],
                    ..Telemetry::default()
                },
            ),
        ];
        let run = run_of(epochs);
        let rows = acquisition_rows(&run, 1);
        assert_eq!(rows.len(), 2);
        let four = rows.iter().find(|row| row.prn == 4).unwrap();
        assert_eq!((four.scans, four.detections), (5, 0));
        assert_eq!(four.best.peak_ratio, 2.2);
        assert_eq!(four.latest.at_ms, 10);
        let rows = acquisition_rows(&run, 2);
        let four = rows.iter().find(|row| row.prn == 4).unwrap();
        assert!(four.best.detected && four.detections == 1 && four.scans == 6);
        assert!(acquisition_rows(&run_of(Vec::new()), 0).is_empty());
    }

    #[test]
    fn acquisition_sorting_is_stable_and_reversible() {
        let make = |prn, ratio, at| {
            let r = record(prn, ratio, ratio > 3.0, at, 1);
            AcqRow {
                prn,
                latest: r,
                best: r,
                scans: 1,
                detections: 0,
            }
        };
        let mut rows = vec![make(7, 2.0, 30), make(3, 4.0, 10), make(5, 4.0, 20)];
        sort_acquisitions(&mut rows, AcqSort::Ratio, true);
        assert_eq!(rows.iter().map(|r| r.prn).collect::<Vec<_>>(), [5, 3, 7]);
        sort_acquisitions(&mut rows, AcqSort::Prn, false);
        assert_eq!(rows.iter().map(|r| r.prn).collect::<Vec<_>>(), [3, 5, 7]);
        sort_acquisitions(&mut rows, AcqSort::Time, true);
        assert_eq!(rows[0].prn, 7);
        sort_acquisitions(&mut rows, AcqSort::Doppler, false);
        assert_eq!(rows[0].prn, 3);
    }

    #[test]
    fn navigation_events_parse_into_subframe_arrivals() {
        assert_eq!(parse_subframe("NAV G07 SF3 TOW 345600"), Some((7, 3)));
        assert_eq!(parse_subframe("NAV G07 bit sync 4 ms"), None);
        assert_eq!(parse_subframe("TRK G07 locked"), None);
        let epochs = vec![
            epoch(
                0,
                Telemetry {
                    events: vec!["NAV G07 SF1 TOW 6".into(), "LOSS G02".into()],
                    ..Telemetry::default()
                },
            ),
            epoch(
                1000,
                Telemetry {
                    events: vec!["NAV G07 SF2 TOW 12".into(), "NAV G09 SF5 TOW 12".into()],
                    ..Telemetry::default()
                },
            ),
        ];
        let run = run_of(epochs);
        let base = base_for(&run);
        let arrivals = subframe_arrivals(&run, base);
        assert_eq!(arrivals[&7].iter().map(|a| a.1).collect::<Vec<_>>(), [1, 2]);
        assert!(arrivals[&7][0].0 < arrivals[&7][1].0);
        assert_eq!(arrivals[&9].len(), 1);
        let marks = event_marks(&run, &["LOSS", "NAV"], |id| id.is_none_or(|prn| prn == 7));
        assert_eq!(
            marks.iter().map(|m| m.1.as_str()).collect::<Vec<_>>(),
            ["NAV", "NAV"]
        );
        assert_eq!(event_marks(&run, &["LOSS"], |_| true).len(), 1);
    }

    #[test]
    fn spectrum_summary_finds_floor_peak_and_dc_spur() {
        let mut bins = vec![-80.0_f32; 256];
        bins[128] = -60.0;
        bins[128 + 32] = -40.0;
        let summary = spectrum_summary(&bins, 2.0).unwrap();
        assert_eq!(summary.floor_db, -80.0);
        assert_eq!(summary.peak_db, -40.0);
        assert!((summary.peak_mhz - 0.5).abs() < 1e-6);
        assert_eq!(summary.dc_spur_db, 20.0);
        assert!(spectrum_summary(&[1.0, 2.0], 2.0).is_none());
    }

    #[test]
    fn timebase_places_epochs_on_the_shared_axis() {
        let run = run_of(vec![
            epoch(0, Telemetry::default()),
            epoch(30, Telemetry::default()),
        ]);
        let base = base_for(&run);
        assert_eq!(base.duration_ms, 31);
        assert_eq!(base.ms(&run.epochs[1]), 30);
        assert!((base.x(&run.epochs[1]) - 30.0 / 31.0).abs() < 1e-6);
    }
}

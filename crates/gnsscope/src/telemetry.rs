use gnss_core::io::IqFormat;
use gnss_core::pvt::{
    PvtCandidateDisposition, PvtEpochOutput, continuous::WeekAmbiguity, gps_time_to_utc,
};
use gnss_core::receiver::{ReceiverChannelState, StreamingPvtRunner, StreamingTrackingUpdate};
use rustfft::num_complex::Complex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

mod acq_grids;
pub(crate) use acq_grids::{
    MAX_GRID_FLOATS, MAX_MISS_GRIDS, MAX_REACQUISITION_GRIDS, MAX_RUN_GRIDS,
};

/// Longest event list kept for one stored epoch, including the overflow marker.
pub const MAX_EVENTS: usize = 24;
/// Navigation symbols retained per satellite at one epoch.
pub const SYMBOL_HISTORY: usize = 24;
/// Histogram bins per IQ component over the full-scale range.
pub const IQ_BINS: usize = 24;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Channel {
    Searching,
    Acquiring,
    Tracking,
    Healthy,
    Suspect,
    Lost,
    Reacquiring,
}

impl Channel {
    pub fn label(self) -> &'static str {
        match self {
            Self::Searching => "Searching",
            Self::Acquiring => "Acquiring",
            Self::Tracking => "Tracking",
            Self::Healthy => "Locked",
            Self::Suspect => "Suspect",
            Self::Lost => "Lost",
            Self::Reacquiring => "Reacquiring",
        }
    }
}

impl From<ReceiverChannelState> for Channel {
    fn from(state: ReceiverChannelState) -> Self {
        match state {
            ReceiverChannelState::Absent => Self::Searching,
            ReceiverChannelState::Acquiring => Self::Acquiring,
            ReceiverChannelState::TrackingProbation => Self::Tracking,
            ReceiverChannelState::Healthy => Self::Healthy,
            ReceiverChannelState::Suspect => Self::Suspect,
            ReceiverChannelState::Lost => Self::Lost,
            ReceiverChannelState::Reacquiring => Self::Reacquiring,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Angles {
    pub azimuth_deg: f64,
    pub elevation_deg: f64,
    pub used: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Satellite {
    pub prn: u8,
    pub channel: Channel,
    pub cn0: Option<f64>,
    pub doppler: Option<f64>,
    pub pseudorange: Option<f64>,
    pub angles: Option<Angles>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Position {
    pub kind: String,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub altitude_m: f64,
    pub speed_mps: Option<f64>,
    pub pdop: Option<f64>,
    pub used: usize,
    pub gps_week: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gps_week_mod_1024: Option<u16>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub week_conflict: bool,
    pub gps_time: Option<f64>,
    /// Receiver-fixed Cartesian position [m].
    #[serde(default)]
    pub ecef: Option<[f64; 3]>,
    #[serde(default)]
    pub hdop: Option<f64>,
    #[serde(default)]
    pub vdop: Option<f64>,
    #[serde(default)]
    pub horizontal_sigma_m: Option<f64>,
    #[serde(default)]
    pub vertical_sigma_m: Option<f64>,
    #[serde(default)]
    pub residual_rms_m: Option<f64>,
    #[serde(default)]
    pub clock_bias_s: Option<f64>,
    /// Milliseconds between the solution epoch and the stored epoch.
    #[serde(default)]
    pub age_ms: Option<u32>,
    #[serde(default)]
    pub utc: Option<String>,
}

/// Front-end statistics for a block. Real input has no Q histogram.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IqStats {
    pub samples: u32,
    pub mean_i: f32,
    pub mean_q: f32,
    /// RMS of each component as a fraction of full scale.
    pub rms_i: f32,
    pub rms_q: f32,
    /// Largest absolute component as a fraction of full scale.
    pub peak: f32,
    /// Fraction of components within 1 % of the converter rails.
    pub clipped: f32,
    /// Pearson correlation between I and Q.
    pub correlation: f32,
    /// Per-mille histogram counts over [-1, 1) full scale, `IQ_BINS` each.
    pub hist_i: Vec<u16>,
    pub hist_q: Vec<u16>,
}

impl IqStats {
    pub fn measure(samples: &[Complex<f64>], format: IqFormat) -> Option<Self> {
        if samples.is_empty() {
            return None;
        }
        let full_scale = format.full_scale();
        let count = samples.len() as f64;
        let (mut sum_i, mut sum_q, mut sq_i, mut sq_q, mut cross) = (0.0, 0.0, 0.0, 0.0, 0.0);
        let (mut peak, mut rails) = (0.0_f64, 0_u64);
        let mut hist_i = [0_u32; IQ_BINS];
        let mut hist_q = [0_u32; IQ_BINS];
        let bin = |value: f64| {
            (((value + 1.0) * 0.5 * IQ_BINS as f64).floor().max(0.0) as usize).min(IQ_BINS - 1)
        };
        for sample in samples {
            let i = sample.re / full_scale;
            sum_i += i;
            sq_i += i * i;
            peak = peak.max(i.abs());
            rails += u64::from(i.abs() >= 0.99);
            hist_i[bin(i)] += 1;
            if !format.is_real() {
                let q = sample.im / full_scale;
                sum_q += q;
                sq_q += q * q;
                cross += i * q;
                peak = peak.max(q.abs());
                rails += u64::from(q.abs() >= 0.99);
                hist_q[bin(q)] += 1;
            }
        }
        let (mean_i, mean_q) = (sum_i / count, sum_q / count);
        let var_i = sq_i / count - mean_i * mean_i;
        let var_q = sq_q / count - mean_q * mean_q;
        let covariance = cross / count - mean_i * mean_q;
        let correlation = if var_i > 1e-18 && var_q > 1e-18 {
            (covariance / (var_i * var_q).sqrt()).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        let permille = |bins: [u32; IQ_BINS]| {
            bins.map(|value| {
                ((u64::from(value) * 1000 + samples.len() as u64 / 2) / samples.len() as u64) as u16
            })
            .to_vec()
        };
        Some(Self {
            samples: samples.len() as u32,
            mean_i: mean_i as f32,
            mean_q: mean_q as f32,
            rms_i: (sq_i / count).sqrt() as f32,
            rms_q: (sq_q / count).sqrt() as f32,
            peak: peak as f32,
            clipped: (rails as f64 / if format.is_real() { count } else { 2.0 * count }) as f32,
            correlation: correlation as f32,
            hist_i: permille(hist_i),
            hist_q: if format.is_real() {
                Vec::new()
            } else {
                permille(hist_q)
            },
        })
    }

    /// I/Q amplitude imbalance in dB (positive when I is stronger).
    pub fn gain_imbalance_db(&self) -> Option<f32> {
        (self.rms_i > 0.0 && self.rms_q > 0.0).then(|| 20.0 * (self.rms_i / self.rms_q).log10())
    }

    /// Quadrature skew implied by the I/Q correlation.
    pub fn phase_skew_deg(&self) -> f32 {
        f32::asin(self.correlation.clamp(-1.0, 1.0)).to_degrees()
    }
}

/// Correlator state of one tracked channel at a stored epoch.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackDiag {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Arc<Profile>>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub profile_limited: bool,
    pub prn: u8,
    /// Prompt correlator output (I, Q) in receiver units.
    pub prompt: [f32; 2],
    pub early: f32,
    pub late: f32,
    pub code_phase_chips: f32,
    pub dll_error: f32,
    pub pll_lock: f32,
    pub ms_in_bit: u8,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Profile {
    pub grid: crate::config::ProfileGrid,
    pub sides_i: [f32; 2],
    pub iq: Vec<[f32; 2]>,
}

impl TrackDiag {
    pub fn measured(&self) -> Option<&Profile> {
        self.profile.as_deref().filter(|p| {
            !p.grid.off()
                && p.iq.len() == p.grid.delays().len()
                && p.iq
                    .iter()
                    .flatten()
                    .chain(&p.sides_i)
                    .all(|v| v.is_finite())
        })
    }

    /// Dimensionless amplitude asymmetry, in-phase Delta and in-phase Ratio.
    /// The caller must check the receiver's lock at this exact epoch.
    pub fn sqm(&self) -> [Option<f64>; 3] {
        let [i, q] = self.prompt.map(f64::from);
        let (e, l) = (f64::from(self.early), f64::from(self.late));
        let p = i.hypot(q);
        if ![p, e, l].iter().all(|v| v.is_finite() && *v >= 0.) {
            return [None; 3];
        }
        let floor = 1e-6 * p.max(e).max(l).max(1.);
        let mut result = [(p > floor).then(|| (e - l) / p), None, None];
        if i.abs() > floor
            && let Some(profile) = self.measured()
        {
            let [ei, li] = profile.sides_i.map(f64::from);
            result[1] = Some((ei - li) / i);
            result[2] = Some((ei + li) / i);
        }
        result
    }
}

/// Best result of the acquisition scans for one PRN since the previous stored epoch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct AcqRecord {
    pub prn: u8,
    pub at_ms: u32,
    pub doppler_hz: f32,
    pub code_phase: f32,
    #[serde(deserialize_with = "acq_peak_ratio")]
    pub peak_ratio: f32,
    pub detected: bool,
    /// Scans folded into this record.
    pub scans: u16,
}

fn acq_peak_ratio<'de, D: serde::Deserializer<'de>>(de: D) -> Result<f32, D::Error> {
    // A zero-power scan has a 0/0 statistic, which the legacy JSON writes as null.
    Ok(Option::<f32>::deserialize(de)?.unwrap_or(f32::NAN))
}

/// One acquisition scan's linear correlation power in Doppler-major order.
#[derive(Debug, Clone, PartialEq)]
pub struct AcqGrid {
    pub prn: u8,
    /// Start of the acquisition window, by the same clock as `AcqRecord`.
    pub at_ms: u32,
    /// Scanned Doppler frequencies in ascending order.
    pub doppler_hz: Vec<f32>,
    /// Retained code phases in ascending receiver direction.
    pub code_chips: Vec<f32>,
    /// Linear power with `code_chips.len()` cells per Doppler row.
    pub power: Vec<f32>,
    pub peak_row: usize,
    pub peak_col: usize,
    pub simulated: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EphemerisInfo {
    pub iode: u8,
    pub iodc: u16,
    pub toe: f64,
    pub week: u16,
    pub health: u8,
    pub accuracy: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NavDiag {
    pub prn: u8,
    pub subframes: u32,
    pub last_subframe: Option<u8>,
    /// Time of week of the last decoded subframe start [s].
    pub tow_sow: Option<f64>,
    pub age_ms: Option<u32>,
    /// Bit boundary in ms within the 20 ms data bit.
    pub bit_sync: Option<u16>,
    pub ephemeris: Option<EphemerisInfo>,
    /// Most recent soft symbols scaled to ±127.
    pub symbols: Vec<i8>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct NavGlobal {
    pub ionosphere: bool,
    pub ionosphere_source: Option<String>,
    pub rinex_source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rinex_week_source: Option<String>,
    pub ephemerides: usize,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SatResidual {
    pub prn: u8,
    pub residual_m: f32,
    pub standardized: f32,
    pub sigma_m: f32,
    pub used: bool,
    pub excluded: bool,
}

/// One PVT candidate (Raw, Smoothed or Kalman) at the solution epoch.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub kind: String,
    pub selected: bool,
    pub status: String,
    pub converged: bool,
    /// Latitude °, longitude °, ellipsoidal height m. Absent when not converged.
    pub geodetic: Option<[f64; 3]>,
    pub ecef: Option<[f64; 3]>,
    pub clock_bias_s: Option<f64>,
    pub speed_mps: Option<f64>,
    pub pdop: Option<f64>,
    pub used: usize,
    pub residual_rms_m: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Telemetry {
    pub satellites: Vec<Satellite>,
    pub position: Option<Position>,
    /// `CATEGORY Gxx detail` lines for things that happened at this epoch.
    #[serde(default)]
    pub events: Vec<String>,
    /// Values were synthesised by the display fixture, not measured.
    #[serde(default)]
    pub simulated: bool,
    #[serde(default)]
    pub iq: Option<IqStats>,
    #[serde(default)]
    pub tracks: Vec<TrackDiag>,
    #[serde(default)]
    pub acquisitions: Vec<AcqRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "acq_grids")]
    pub acq_grids: Vec<Arc<AcqGrid>>,
    #[serde(default)]
    pub nav: Vec<NavDiag>,
    #[serde(default)]
    pub nav_global: Option<NavGlobal>,
    #[serde(default)]
    pub residuals: Vec<SatResidual>,
    #[serde(default)]
    pub candidates: Vec<Candidate>,
    /// Age of the PVT epoch behind `position`, `residuals` and satellite angles.
    #[serde(default)]
    pub pvt_age_ms: Option<u32>,
}

/// Navigation observations carried between stored epochs.
#[derive(Clone, Debug, Default)]
pub struct NavObs {
    pub bit_sync: Option<u16>,
    pub subframe: Option<u8>,
    pub symbols: Vec<i8>,
}

#[derive(Default)]
pub struct NavWatch {
    bit_sync: BTreeMap<u8, u16>,
    subframe: BTreeMap<u8, u8>,
    symbols: BTreeMap<u8, VecDeque<f64>>,
}

impl NavWatch {
    pub fn symbol(&mut self, prn: u8, value: f64) {
        if !value.is_finite() {
            return;
        }
        let ring = self.symbols.entry(prn).or_default();
        if ring.len() == SYMBOL_HISTORY {
            ring.pop_front();
        }
        ring.push_back(value);
    }

    pub fn bit_sync(&mut self, prn: u8, boundary_ms: usize) {
        self.bit_sync
            .insert(prn, boundary_ms.min(u16::MAX as usize) as u16);
    }

    pub fn subframe(&mut self, prn: u8, id: u8) {
        self.subframe.insert(prn, id);
    }

    pub fn snapshot(&self) -> BTreeMap<u8, NavObs> {
        let prns: BTreeSet<u8> = self
            .bit_sync
            .keys()
            .chain(self.subframe.keys())
            .chain(self.symbols.keys())
            .copied()
            .collect();
        prns.into_iter()
            .map(|prn| {
                let symbols = self.symbols.get(&prn).map_or_else(Vec::new, |ring| {
                    let scale = ring.iter().fold(0.0_f64, |max, value| max.max(value.abs()));
                    ring.iter()
                        .map(|value| {
                            if scale > 0.0 {
                                (value / scale * 127.0).round() as i8
                            } else {
                                0
                            }
                        })
                        .collect()
                });
                (
                    prn,
                    NavObs {
                        bit_sync: self.bit_sync.get(&prn).copied(),
                        subframe: self.subframe.get(&prn).copied(),
                        symbols,
                    },
                )
            })
            .collect()
    }
}

/// Everything the caller observed outside the runner snapshot at this epoch.
#[derive(Default)]
pub struct Extras {
    pub now_ms: u64,
    pub pvt_age_ms: Option<u32>,
    pub iq: Option<IqStats>,
    pub acquisitions: Vec<AcqRecord>,
    pub acq_grids: Vec<Arc<AcqGrid>>,
    pub events: Vec<String>,
    pub nav: BTreeMap<u8, NavObs>,
}

/// Leading category token of an event line (`ACQ`, `TRK`, `NAV`, `LOSS`, `FIX`, `REACQ`, …).
pub fn event_kind(event: &str) -> &str {
    event.split_whitespace().next().unwrap_or("")
}

/// Satellite number embedded in an event line (`G07` → 7).
pub fn event_prn(event: &str) -> Option<u8> {
    event
        .split_whitespace()
        .find_map(|word| word.strip_prefix('G')?.parse().ok())
}

/// Bound a list of event lines, replacing the excess with a counted marker.
pub fn cap_events(mut events: Vec<String>) -> Vec<String> {
    if events.len() > MAX_EVENTS {
        let extra = events.len() - (MAX_EVENTS - 1);
        events.truncate(MAX_EVENTS - 1);
        events.push(format!("MORE +{extra} events"));
    }
    events
}

/// Only channels that are tracking in the current epoch carry a trustworthy geometry.
pub fn geometry_is_current(state: ReceiverChannelState, tracking_active: bool) -> bool {
    tracking_active
        && matches!(
            state,
            ReceiverChannelState::TrackingProbation
                | ReceiverChannelState::Healthy
                | ReceiverChannelState::Suspect
        )
}

impl Telemetry {
    pub fn capture_with(
        runner: &StreamingPvtRunner,
        tracking: &[Option<&StreamingTrackingUpdate>; 33],
        pvt: Option<&PvtEpochOutput>,
        extras: Extras,
    ) -> Self {
        let observations = runner.pseudorange_epoch_at_latest_sample();
        let mut current = BTreeSet::new();
        let mut tracks = Vec::new();
        let satellites = runner
            .channel_snapshots()
            .map(|snap| {
                let tracked = tracking[snap.prn as usize].filter(|_| snap.tracking_active);
                let observable = observations.as_ref().and_then(|epoch| {
                    epoch
                        .pseudoranges
                        .iter()
                        .find(|entry| entry.prn == snap.prn)
                });
                let fresh = geometry_is_current(snap.state, snap.tracking_active);
                if fresh {
                    current.insert(snap.prn);
                }
                if let Some(diag) = tracked.and_then(track_diag) {
                    tracks.push(diag);
                }
                let geometry = pvt
                    .filter(|_| fresh)
                    .and_then(|fix| fix.satellites.iter().find(|entry| entry.prn == snap.prn));
                Satellite {
                    prn: snap.prn,
                    channel: snap.state.into(),
                    cn0: tracked.and_then(|entry| {
                        finite(entry.output.cn0_db_hz).filter(|value| *value > 0.0)
                    }),
                    doppler: tracked.and_then(|entry| finite(entry.output.carrier_doppler_hz)),
                    pseudorange: observable.and_then(|entry| finite(entry.pseudorange_m)),
                    angles: geometry.and_then(|entry| {
                        Some(Angles {
                            azimuth_deg: finite(entry.azimuth_rad.to_degrees())?,
                            elevation_deg: finite(entry.elevation_rad.to_degrees())?,
                            used: entry.used_in_solution,
                        })
                    }),
                }
            })
            .collect();
        let position = pvt.filter(|fix| fix.quality.converged).and_then(|fix| {
            Some(Position {
                kind: format!("{:?}", fix.solution_kind),
                latitude_deg: finite(fix.lla_rad[0].to_degrees())?,
                longitude_deg: finite(fix.lla_rad[1].to_degrees())?,
                altitude_m: finite(fix.lla_rad[2])?,
                speed_mps: fix.velocity.as_ref().and_then(|vel| finite(vel.speed_mps)),
                pdop: finite(fix.quality.pdop).filter(|value| *value > 0.0),
                used: fix.quality.n_sats,
                gps_week: fix.time.gps_week,
                gps_week_mod_1024: match fix.time.week_ambiguity {
                    Some(WeekAmbiguity::Truncated(week)) => Some(week),
                    _ => None,
                },
                week_conflict: fix.time.week_ambiguity == Some(WeekAmbiguity::Conflict),
                gps_time: fix.time.corrected_gps_time_sow.and_then(finite),
                ecef: finite3(fix.ecef),
                hdop: finite(fix.quality.hdop).filter(|value| *value > 0.0),
                vdop: finite(fix.quality.vdop).filter(|value| *value > 0.0),
                horizontal_sigma_m: finite(fix.quality.horizontal_sigma_m),
                vertical_sigma_m: finite(fix.quality.vertical_sigma_m),
                residual_rms_m: finite(fix.quality.residual_rms_m),
                clock_bias_s: finite(fix.time.receiver_clock_bias_s),
                age_ms: extras.pvt_age_ms,
                utc: fix
                    .time
                    .gps_week
                    .zip(fix.time.corrected_gps_time_sow)
                    .and_then(|(week, sow)| utc_stamp(week, sow)),
            })
        });
        let residuals = pvt
            .map(|fix| {
                fix.satellites
                    .iter()
                    .filter(|entry| current.contains(&entry.prn))
                    .filter_map(|entry| {
                        Some(SatResidual {
                            prn: entry.prn,
                            residual_m: finite(entry.residual_m)? as f32,
                            standardized: finite(entry.standardized_residual)? as f32,
                            sigma_m: finite(entry.pseudorange_sigma_m)? as f32,
                            used: entry.used_in_solution,
                            excluded: entry.raim_excluded,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let candidates = pvt.map_or_else(Vec::new, |fix| {
            fix.candidates
                .iter()
                .map(|candidate| {
                    let disposition = fix
                        .candidate_statuses
                        .iter()
                        .find(|status| status.solution_kind == candidate.solution_kind)
                        .map(|status| status.disposition);
                    let converged = candidate.quality.converged;
                    let geodetic = converged
                        .then(|| {
                            Some([
                                finite(candidate.lla_rad[0].to_degrees())?,
                                finite(candidate.lla_rad[1].to_degrees())?,
                                finite(candidate.lla_rad[2])?,
                            ])
                        })
                        .flatten();
                    Candidate {
                        kind: format!("{:?}", candidate.solution_kind),
                        selected: disposition == Some(PvtCandidateDisposition::Selected),
                        status: disposition.map_or("Unknown", disposition_label).into(),
                        converged,
                        ecef: geodetic.and(finite3(candidate.ecef)),
                        geodetic,
                        clock_bias_s: geodetic.and(finite(candidate.receiver_clock_bias_s)),
                        speed_mps: candidate
                            .velocity
                            .as_ref()
                            .and_then(|vel| finite(vel.speed_mps)),
                        pdop: finite(candidate.quality.pdop).filter(|value| *value > 0.0),
                        used: candidate.quality.n_sats,
                        residual_rms_m: finite(candidate.quality.residual_rms_m),
                    }
                })
                .collect()
        });
        Self {
            satellites,
            position,
            events: cap_events(extras.events),
            simulated: false,
            iq: extras.iq,
            tracks,
            acquisitions: extras.acquisitions,
            acq_grids: extras.acq_grids,
            nav: nav_diagnostics(runner, extras.now_ms, &extras.nav),
            nav_global: Some({
                let state = runner.nav_state();
                NavGlobal {
                    ionosphere: state.ionosphere.valid,
                    ionosphere_source: state.ionosphere_source.clone(),
                    rinex_source: state.rinex_nav_source.clone(),
                    rinex_week_source: state.rinex_week_source.clone(),
                    ephemerides: state.ephemerides.len(),
                }
            }),
            residuals,
            candidates,
            pvt_age_ms: pvt.and(extras.pvt_age_ms),
        }
    }
}

fn nav_diagnostics(
    runner: &StreamingPvtRunner,
    now_ms: u64,
    observed: &BTreeMap<u8, NavObs>,
) -> Vec<NavDiag> {
    let state = runner.nav_state();
    let prns: BTreeSet<u8> = state
        .channels
        .keys()
        .chain(state.ephemerides.keys())
        .chain(observed.keys())
        .copied()
        .collect();
    prns.into_iter()
        .map(|prn| {
            let channel = state.channels.get(&prn);
            let watch = observed.get(&prn);
            NavDiag {
                prn,
                subframes: channel.map_or(0, |channel| channel.subframes_decoded),
                last_subframe: watch.and_then(|watch| watch.subframe),
                tow_sow: channel
                    .and_then(|channel| channel.last_tow_count)
                    .map(|count| f64::from(count) * 6.0),
                age_ms: channel
                    .and_then(|channel| channel.last_subframe_ms)
                    .map(|at| now_ms.saturating_sub(at).min(u64::from(u32::MAX)) as u32),
                bit_sync: watch.and_then(|watch| watch.bit_sync),
                ephemeris: state.ephemerides.get(&prn).map(|eph| EphemerisInfo {
                    iode: eph.iode,
                    iodc: eph.iodc,
                    toe: eph.toe,
                    week: eph.week_number,
                    health: eph.sv_health,
                    accuracy: eph.sv_accuracy,
                }),
                symbols: watch.map_or_else(Vec::new, |watch| watch.symbols.clone()),
            }
        })
        .filter(|nav| {
            nav.subframes > 0
                || nav.ephemeris.is_some()
                || nav.bit_sync.is_some()
                || !nav.symbols.is_empty()
        })
        .collect()
}

fn track_diag(entry: &StreamingTrackingUpdate) -> Option<TrackDiag> {
    let output = &entry.output;
    let values = [
        output.prompt.re,
        output.prompt.im,
        output.early_mag,
        output.late_mag,
        output.code_phase_chips,
        output.dll_error,
        output.pll_lock_metric,
    ];
    values
        .iter()
        .all(|value| value.is_finite())
        .then_some(TrackDiag {
            profile: None,
            profile_limited: false,
            prn: entry.prn,
            prompt: [output.prompt.re as f32, output.prompt.im as f32],
            early: output.early_mag as f32,
            late: output.late_mag as f32,
            code_phase_chips: output.code_phase_chips as f32,
            dll_error: output.dll_error as f32,
            pll_lock: output.pll_lock_metric as f32,
            ms_in_bit: output.ms_within_bit,
        })
}

fn disposition_label(value: PvtCandidateDisposition) -> &'static str {
    match value {
        PvtCandidateDisposition::Selected => "Selected",
        PvtCandidateDisposition::Available => "Available",
        PvtCandidateDisposition::NonConverged => "Not converged",
        PvtCandidateDisposition::QualityRejected => "Rejected",
        PvtCandidateDisposition::NeedFifthSatellite => "Need 5 sats",
        PvtCandidateDisposition::ColdStartRejected => "No valid start",
        PvtCandidateDisposition::Unavailable => "Unavailable",
    }
}

/// Round on the continuous GPS scale so milliseconds carry through midnight
/// and the leap second before formatting the calendar fields.
pub(crate) fn utc_stamp(week: u16, sow: f64) -> Option<String> {
    let (_, utc) = gps_time_to_utc(week, (sow * 1000.).round() / 1000.)?;
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:06.3}",
        utc.year, utc.month, utc.day, utc.hour, utc.minute, utc.second
    ))
}

fn finite(value: f64) -> Option<f64> {
    value.is_finite().then_some(value)
}

fn finite3(value: [f64; 3]) -> Option<[f64; 3]> {
    value.iter().all(|value| value.is_finite()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    #[test]
    fn iq_statistics_measure_offset_gain_and_rails() {
        let block: Vec<_> = (0..1000)
            .map(|index| {
                let phase = TAU * index as f64 / 100.0;
                Complex::new(32.0 + 64.0 * phase.cos(), 16.0 * phase.sin())
            })
            .collect();
        let stats = IqStats::measure(&block, IqFormat::Int8).unwrap();
        assert!((stats.mean_i - 0.25).abs() < 1e-4);
        assert!(stats.mean_q.abs() < 1e-4);
        assert!((stats.gain_imbalance_db().unwrap() - 13.8).abs() < 0.3);
        assert!(stats.correlation.abs() < 0.01);
        assert_eq!(stats.clipped, 0.0);
        assert_eq!(stats.hist_i.len(), IQ_BINS);
        assert!(
            (stats.hist_i.iter().map(|&bin| u32::from(bin)).sum::<u32>() as i32 - 1000).abs()
                <= IQ_BINS as i32
        );

        let rail = [Complex::new(127.0, 0.0), Complex::new(-128.0, 3.0)];
        let stats = IqStats::measure(&rail, IqFormat::Int8).unwrap();
        assert_eq!(stats.clipped, 0.5);
        assert_eq!(stats.peak, 1.0);
        assert!(IqStats::measure(&[], IqFormat::Int8).is_none());
        let real = IqStats::measure(&rail, IqFormat::RealInt8).unwrap();
        assert_eq!(real.clipped, 1.0);
        assert_eq!(real.rms_q, 0.0);
        assert!(real.hist_q.is_empty());
    }

    #[test]
    fn skewed_quadrature_reports_correlation() {
        let block: Vec<_> = (0..400)
            .map(|index| {
                let value = (index % 20) as f64 - 10.0;
                Complex::new(value, 0.5 * value)
            })
            .collect();
        let stats = IqStats::measure(&block, IqFormat::Int8).unwrap();
        assert!(stats.correlation > 0.999);
        assert!(stats.phase_skew_deg() > 85.0);
    }

    #[test]
    fn events_are_categorised_and_bounded() {
        assert_eq!(event_kind("REACQ G16 +2500 Hz"), "REACQ");
        assert_eq!(event_prn("LOSS G16"), Some(16));
        assert_eq!(event_prn("FIX Kalman 6 sats"), None);
        let many: Vec<_> = (0..40)
            .map(|index| format!("NAV G{:02} SF1", index % 32 + 1))
            .collect();
        let capped = cap_events(many);
        assert_eq!(capped.len(), MAX_EVENTS);
        assert_eq!(capped.last().unwrap(), "MORE +17 events");
        assert_eq!(cap_events(vec!["LOSS G01".into()]), ["LOSS G01"]);
    }

    #[test]
    fn nav_watch_scales_symbols_and_keeps_only_recent() {
        let mut watch = NavWatch::default();
        for index in 0..(SYMBOL_HISTORY + 5) {
            watch.symbol(7, if index % 2 == 0 { 40.0 } else { -20.0 });
        }
        watch.symbol(7, f64::NAN);
        watch.bit_sync(7, 13);
        watch.subframe(7, 2);
        let seen = watch.snapshot();
        let obs = &seen[&7];
        assert_eq!(obs.symbols.len(), SYMBOL_HISTORY);
        assert_eq!(obs.symbols.iter().map(|value| value.abs()).max(), Some(127));
        assert_eq!((obs.bit_sync, obs.subframe), (Some(13), Some(2)));
    }

    #[test]
    fn stale_channels_have_no_geometry() {
        use ReceiverChannelState::*;
        assert!(geometry_is_current(Healthy, true));
        assert!(geometry_is_current(Suspect, true));
        assert!(!geometry_is_current(Healthy, false));
        for state in [Absent, Acquiring, Lost, Reacquiring] {
            assert!(!geometry_is_current(state, true), "{state:?}");
        }
    }

    #[test]
    fn archives_written_before_diagnostics_still_load() {
        let old = r#"{"satellites":[{"prn":3,"channel":"Healthy","cn0":41.0,"doppler":10.0,
            "pseudorange":null,"angles":null}],
            "position":{"kind":"Raw","latitude_deg":1.0,"longitude_deg":2.0,"altitude_m":3.0,
            "speed_mps":null,"pdop":null,"used":4,"gps_week":null,"gps_time":null}}"#;
        let telemetry: Telemetry = serde_json::from_str(old).unwrap();
        assert!(telemetry.events.is_empty() && !telemetry.simulated);
        assert!(telemetry.iq.is_none() && telemetry.tracks.is_empty());
        assert!(telemetry.acq_grids.is_empty());
        let position = telemetry.position.unwrap();
        assert!(position.ecef.is_none() && position.age_ms.is_none());
        let round: Telemetry =
            serde_json::from_str(&serde_json::to_string(&Telemetry::default()).unwrap()).unwrap();
        assert!(round.candidates.is_empty() && round.pvt_age_ms.is_none());
        assert!(!serde_json::to_string(&round).unwrap().contains("acq_grids"));
    }
}

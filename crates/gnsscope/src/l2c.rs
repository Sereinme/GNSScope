//! Shared CNAV epoch envelope. L5 component measurements are explicitly tagged.
use crate::{config::L5Policy, receiver::Run};
use gnss_core::{io::cnav::CnavInput, l2c, pvt::GpsTime, receiver::CnavConfig};
use serde::{Deserialize, Serialize};
mod indexed;
pub(crate) use indexed::open_l5;
use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

// Preserve the receiver's exact decimal representation across JSON replay even
// on builds of serde_json without the float_roundtrip feature.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Number(pub f64);

impl TryFrom<String> for Number {
    type Error = &'static str;
    fn try_from(s: String) -> Result<Self, Self::Error> {
        s.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(Self)
            .ok_or("invalid receiver number")
    }
}
impl From<Number> for String {
    fn from(n: Number) -> String {
        n.0.to_string()
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate_hz: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub l5: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_id: Option<u64>,
    // V01 had no seals. Never synthesize a binding for legacy data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seals: Option<[u64; 2]>,
    #[serde(skip)]
    pub library: Option<std::path::PathBuf>,
    // Even a new run with no fixes exports the sigma column. A missing flag
    // identifies a legacy snapshot whose original CSV schema must survive.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub sigma_column: bool,
    pub epochs: Vec<Epoch>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            rate_hz: None,
            output_ms: None,
            l5: false,
            archive_id: None,
            seals: None,
            library: None,
            sigma_column: true,
            epochs: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Epoch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Box<Candidates>>,
    /// Radius and step in tracking samples, also present before first lock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_grid: Option<(usize, usize)>,
    // An absent policy identifies an older strict L5 epoch or an L2C epoch.
    // Keep it absent on reserialization to preserve the original CSV schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l5_health_policy: Option<L5Policy>,
    pub sample: u64,
    pub processed_samples: u64,
    pub status: String,
    pub receiver_time: Option<(u16, Number)>,
    pub gps_time: Option<(u16, Number)>,
    pub solution: Option<Position>,
    pub velocity: Option<Velocity>,
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidates {
    pub raw: Option<Position>,
    pub smoothed: Option<Position>,
    pub kalman_selected: bool,
}

impl Candidates {
    pub fn selected(&self) -> &'static str {
        if self.kalman_selected {
            "Kalman"
        } else if self.smoothed.is_some() {
            "Hatch WLS"
        } else if self.raw.is_some() {
            "Raw WLS"
        } else {
            ""
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Position {
    pub lla_deg_m: [Number; 3],
    pub ecef: [Number; 3],
    pub clock_bias_s: Number,
    pub n_sats: usize,
    pub gdop: Number,
    pub pdop: Number,
    pub hdop: Number,
    pub vdop: Number,
    pub residual_rms_m: Number,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Velocity {
    pub ecef_mps: [Number; 3],
    pub enu_mps: [Number; 3],
    pub clock_drift_sps: Number,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pilot {
    pub nh20: u8,
    pub symbols: u64,
    pub healthy: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l1_healthy: Option<bool>,
    pub coherence: Number,
}

impl Pilot {
    pub fn admitted(&self, policy: L5Policy) -> bool {
        policy.receiver().admits(self.healthy, self.l1_healthy)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Channel {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pilot: Option<Pilot>,
    pub prn: u8,
    pub cm_locked: bool,
    pub cl_locked: bool,
    pub cl_phase: Option<u8>,
    pub frames: u64,
    pub message_type: Option<u8>,
    pub ephemeris: bool,
    pub next_tow_s: Option<u32>,
    pub week: Option<u16>,
    pub toe_s: Option<Number>,
    pub transmit_time: Option<(u16, Number)>,
    pub pseudorange_m: Option<Number>,
    pub doppler_hz: Option<Number>,
    pub cn0_dbhz: Option<Number>,
    pub jitter_chips: Option<Number>,
    pub used: bool,
    pub residual_m: Option<Number>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sigma_m: Option<Number>,
    pub residual_mps: Option<Number>,
    pub segment: u64,
    pub symbol_sample: Option<Number>,
    pub frame_start_sample: Option<Number>,
    pub ratio: Option<Number>,
    pub soft: Option<Number>,
}

fn finite(n: f64) -> Option<Number> {
    n.is_finite().then_some(Number(n))
}
fn time(t: GpsTime) -> (u16, Number) {
    (t.week, Number(t.sow))
}
fn residual(prn: u8, used: &[u8], values: &[f64]) -> Option<Number> {
    let i = used.iter().position(|&p| p == prn)?;
    finite(*values.get(i)?)
}

impl From<l2c::Epoch> for Epoch {
    fn from(e: l2c::Epoch) -> Self {
        let channels = e
            .channels
            .into_iter()
            .map(|c| {
                let m = c.measurement.as_ref();
                let used_solution = e.solution.as_ref().filter(|p| p.used_prns.contains(&c.prn));
                Channel {
                    profile: c.profile.into_iter().map(Number).collect(),
                    pilot: None,
                    prn: c.prn,
                    cm_locked: c.locked,
                    cl_locked: c.cl_locked,
                    cl_phase: c.cl_phase,
                    frames: c.frames,
                    message_type: c.message_type,
                    ephemeris: c.ephemeris,
                    next_tow_s: c.next_tow_s,
                    week: c.week,
                    toe_s: c.toe_s.and_then(finite),
                    transmit_time: c.transmit_time.map(time),
                    pseudorange_m: m.and_then(|v| finite(v.pseudorange_m)),
                    doppler_hz: finite(m.map_or(c.doppler_hz, |v| v.doppler_hz)),
                    cn0_dbhz: finite(m.map_or(c.cn0_dbhz, |v| v.cn0_db_hz)),
                    jitter_chips: m.and_then(|v| finite(v.tracking_jitter_chips)),
                    used: used_solution.is_some(),
                    residual_m: used_solution
                        .and_then(|p| residual(c.prn, &p.used_prns, &p.residuals_m)),
                    sigma_m: used_solution
                        .and_then(|p| p.satellite_diagnostics.iter().find(|d| d.prn == c.prn))
                        .and_then(|d| finite(d.pseudorange_sigma_m))
                        .filter(|sigma| sigma.0 > 0.0),
                    residual_mps: e
                        .velocity
                        .as_ref()
                        .and_then(|v| residual(c.prn, &v.used_prns, &v.residuals_mps)),
                    segment: c.segment,
                    symbol_sample: finite(c.sample),
                    frame_start_sample: c.frame_start_sample.and_then(finite),
                    ratio: finite(c.ratio),
                    soft: finite(c.soft),
                }
            })
            .collect();
        Self {
            candidates: e.candidates.map(|c| {
                Box::new(Candidates {
                    raw: c.raw.map(Into::into),
                    smoothed: c.smoothed.map(Into::into),
                    kalman_selected: c.kalman_selected,
                })
            }),
            profile_grid: None,
            l5_health_policy: None,
            sample: e.sample,
            processed_samples: e.processed_samples,
            status: e.status.into(),
            channels,
            receiver_time: e.receiver_time.map(time),
            gps_time: e.gps_time.map(time),
            solution: e.solution.map(Into::into),
            velocity: e.velocity.map(Into::into),
        }
    }
}

impl From<gnss_core::pvt::PvtSolution> for Position {
    fn from(p: gnss_core::pvt::PvtSolution) -> Self {
        Self {
            lla_deg_m: [p.lla[0].to_degrees(), p.lla[1].to_degrees(), p.lla[2]].map(Number),
            ecef: p.ecef.map(Number),
            clock_bias_s: Number(p.clock_bias_s),
            n_sats: p.n_sats,
            gdop: Number(p.gdop),
            pdop: Number(p.pdop),
            hdop: Number(p.hdop),
            vdop: Number(p.vdop),
            residual_rms_m: Number(p.residual_rms_m),
        }
    }
}

impl From<gnss_core::pvt::VelocitySolution> for Velocity {
    fn from(v: gnss_core::pvt::VelocitySolution) -> Self {
        Self {
            ecef_mps: v.ecef_velocity_mps.map(Number),
            enu_mps: v.enu_velocity_mps.map(Number),
            clock_drift_sps: Number(v.clock_drift_sps),
        }
    }
}

impl Snapshot {
    pub fn interval_ms(&self) -> u32 {
        self.output_ms.unwrap_or(CnavConfig::DEFAULT_OUTPUT_MS)
    }
    pub fn rate(&self) -> u64 {
        self.rate_hz.unwrap_or(if self.l5 {
            gnss_core::l5::FS
        } else {
            gnss_core::l2cm::SAMPLE_RATE
        })
    }
    pub fn step(&self) -> u64 {
        (self.rate() / 1000)
            .max(1)
            .saturating_mul(u64::from(self.interval_ms().max(1)))
    }
    pub fn sample_at(&self, index: usize) -> Option<u64> {
        if self.archive_id.is_none() {
            return Some(self.epochs.get(index)?.sample);
        }
        let end = self.epochs.last()?.sample;
        (index < self.len()).then(|| ((index as u64 + 1) * self.step()).min(end))
    }
    pub fn len(&self) -> usize {
        if self.archive_id.is_some() {
            self.epochs
                .last()
                .map_or(0, |e| e.sample.div_ceil(self.step()) as usize)
        } else {
            self.epochs.len()
        }
    }
    pub fn at(&self, i: usize) -> Option<Epoch> {
        if self.archive_id.is_none() {
            return self.epochs.get(i).cloned();
        }
        if i >= self.len() {
            return None;
        }
        let end = self.epochs.last()?.sample;
        let from = i as u64 * self.step();
        let mut row = None;
        self.reader()
            .ok()?
            .epochs(from, end.min(from + self.step()), |e| {
                row = Some(e);
                Ok(())
            })
            .ok()?;
        row
    }
    pub fn visit(&self, mut f: impl FnMut(&Epoch)) -> std::io::Result<()> {
        if self.archive_id.is_some() {
            let mut reader = self.reader()?;
            reader.epochs(0, reader.samples(), |e| {
                f(&e);
                Ok(())
            })
        } else {
            self.epochs.iter().for_each(f);
            Ok(())
        }
    }
    pub fn valid(&self, samples: u64) -> bool {
        CnavConfig::valid_output(self.interval_ms())
            && self.rate().is_multiple_of(1000)
            && (2_500_000..=80_000_000).contains(&self.rate())
            && self.l5 == self.archive_id.is_some()
            && if self.l5 {
                self.archive_id != Some(0)
                    && self.sigma_column
                    && self.epochs.len() == 1
                    && self.epochs[0].sample == samples
            } else {
                self.seals.is_none()
                    && (self.output_ms.is_none() && self.rate_hz.is_none()
                        || (self.epochs.len() as u64 == samples.div_ceil(self.step())
                            && self.epochs.iter().enumerate().all(|(i, e)| {
                                e.sample == ((i as u64 + 1) * self.step()).min(samples)
                            })))
            }
            && self
                .epochs
                .last()
                .is_some_and(|e| e.processed_samples == samples)
            && self.epochs.windows(2).all(|w| {
                w[0].sample < w[1].sample && w[0].processed_samples <= w[1].processed_samples
            })
            && self
                .epochs
                .iter()
                .all(|e| e.valid(samples, self.l5, self.sigma_column))
    }
}

impl Epoch {
    pub fn policy(&self) -> L5Policy {
        self.l5_health_policy.unwrap_or_default()
    }

    fn valid(&self, samples: u64, l5: bool, sigma_column: bool) -> bool {
        let e = self;
        e.processed_samples > 0
            && (l5 || e.l5_health_policy.is_none())
            && e.sample <= e.processed_samples
            && e.processed_samples <= samples
            && matches!(
                e.status.as_str(),
                "tracking" | "cnav" | "insufficient" | "rejected" | "fix"
            )
            && (e.status == "fix") == e.solution.is_some()
            && e.gps_time.is_some() == e.solution.is_some()
            && (e.velocity.is_none() || e.solution.is_some())
            && e.candidates.as_ref().is_none_or(|c| {
                c.raw.is_some() == e.solution.is_some()
                    && (c.smoothed.is_none() || c.raw.is_some())
                    && (!c.kalman_selected || e.velocity.is_some())
            })
            && e.profile_grid.is_none_or(|grid| {
                if l5 {
                    matches!(grid, (3 | 6, 1))
                } else {
                    matches!(grid, (20 | 30, 1 | 2))
                }
            })
            && e.channels.windows(2).all(|w| w[0].prn < w[1].prn)
            && e.channels.iter().all(|c| {
                (1..=32).contains(&c.prn)
                    && (c.profile.is_empty()
                        || (c.cm_locked || l5)
                            && e.profile_grid.is_some_and(|(radius, step)| {
                                c.profile.len() == 2 * radius / step + 1
                                    && c.profile.iter().all(|v| (0.0..=1.).contains(&v.0))
                            }))
                    && l5 == c.pilot.is_some()
                    && c.pilot.as_ref().is_none_or(|p| {
                        p.nh20 < 20
                            && !c.cm_locked
                            && !c.cl_locked
                            && p.l1_healthy.is_some()
                                == (e.l5_health_policy.is_some() && p.healthy.is_some())
                            && (!c.ephemeris || p.admitted(e.policy()))
                            && (c.pseudorange_m.is_none() || c.ephemeris)
                    })
                    && c.cl_locked == c.cl_phase.is_some()
                    && c.cl_phase.is_none_or(|phase| phase < 75 && c.cm_locked)
                    && c.used == c.residual_m.is_some()
                    && c.sigma_m
                        .is_none_or(|v| sigma_column && c.used && v.0.is_finite() && v.0 > 0.)
                    && (!c.used || (e.solution.is_some() && c.pseudorange_m.is_some()))
            })
            && e.solution.as_ref().is_none_or(|p| {
                p.n_sats == e.channels.iter().filter(|c| c.used).count() && p.n_sats >= 4
            })
    }
}

impl Snapshot {
    pub fn csv(&self) -> String {
        self.csv_from(0)
    }
    fn csv_from(&self, offset: usize) -> String {
        let mut out = String::from(
            "signal,epoch,sample,processed_samples,status,gps_week,gps_sow,lat_deg,lon_deg,height_m,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps,clock_bias_s,clock_drift_sps,n_sats,gdop,pdop,hdop,vdop,tdop,residual_rms_m,prn,cm_locked,cl_locked,cl_phase,frames,message_type,ephemeris,pseudorange_m,doppler_hz,cn0_dbhz,used,residual_m,receiver_week,receiver_sow,tx_week,tx_sow,next_tow_s,week,toe_s,jitter_chips,residual_mps,east_mps,north_mps,up_mps,segment,symbol_sample,frame_start_sample,ratio,soft",
        );
        if self.sigma_column {
            out.push_str(",sigma_m");
        }
        if self.l5 {
            out = out
                .replace(
                    "cm_locked,cl_locked,cl_phase",
                    "q5_locked,i5_symbols,nh20_at_prompt",
                )
                .replace("tx_week,tx_sow", "code_week,code_sow")
                .replace("ratio,soft", "q5_coherence,i5_soft");
            out.push_str(",l5_healthy,elapsed_s,archive_segment,range_status");
            if self
                .epochs
                .first()
                .is_some_and(|e| e.l5_health_policy.is_some())
            {
                out.push_str(",l1_healthy,l5_health_policy,research_only");
            }
        }
        if self.epochs.first().is_some_and(|e| e.candidates.is_some()) {
            out.push_str(",selected_pvt,raw_x_m,raw_y_m,raw_z_m,raw_bias_s,raw_rms_m,hatch_x_m,hatch_y_m,hatch_z_m,hatch_bias_s,hatch_rms_m");
        }
        if self
            .epochs
            .first()
            .is_some_and(|e| e.profile_grid.is_some())
        {
            out.push_str(",profile_step_chips,profile_magnitude");
        }
        out.push_str("\r\n");
        fn text(v: Option<impl ToString>) -> String {
            v.map(|v| v.to_string()).unwrap_or_default()
        }
        fn num(v: Option<Number>) -> String {
            v.map(String::from).unwrap_or_default()
        }
        for (i, e) in self.epochs.iter().enumerate() {
            let p = e.solution.as_ref();
            let v = e.velocity.as_ref();
            let mut common = vec![
                if self.l5 { "GPS-L5" } else { "GPS-L2C" }.into(),
                (offset + i + 1).to_string(),
                e.sample.to_string(),
                e.processed_samples.to_string(),
                e.status.clone(),
                text(e.gps_time.map(|t| t.0)),
                num(e.gps_time.map(|t| t.1)),
            ];
            for xyz in [
                p.map(|p| p.lla_deg_m),
                p.map(|p| p.ecef),
                v.map(|v| v.ecef_mps),
            ] {
                common.extend((0..3).map(|j| num(xyz.map(|a| a[j]))));
            }
            common.extend([
                num(p.map(|p| p.clock_bias_s)),
                num(v.map(|v| v.clock_drift_sps)),
                text(p.map(|p| p.n_sats)),
                num(p.map(|p| p.gdop)),
                num(p.map(|p| p.pdop)),
                num(p.map(|p| p.hdop)),
                num(p.map(|p| p.vdop)),
                num(p.and_then(|p| finite((p.gdop.0.powi(2) - p.pdop.0.powi(2)).sqrt()))),
                num(p.map(|p| p.residual_rms_m)),
            ]);
            let prefix = common.join(",");
            for j in 0..e.channels.len().max(1) {
                let c = e.channels.get(j);
                let tx = c.and_then(|c| c.transmit_time);
                let fields = [
                    text(c.map(|c| c.prn)),
                    text(c.map(|c| c.cm_locked || c.pilot.is_some())),
                    if self.l5 {
                        text(c.and_then(|c| c.pilot.as_ref()).map(|p| p.symbols))
                    } else {
                        text(c.map(|c| c.cl_locked))
                    },
                    text(c.and_then(|c| c.pilot.as_ref().map(|p| p.nh20).or(c.cl_phase))),
                    text(c.map(|c| c.frames)),
                    text(c.and_then(|c| c.message_type)),
                    text(c.map(|c| c.ephemeris)),
                    num(c.and_then(|c| c.pseudorange_m)),
                    num(c.and_then(|c| c.doppler_hz)),
                    num(c.and_then(|c| c.cn0_dbhz)),
                    text(c.map(|c| c.used)),
                    num(c.and_then(|c| c.residual_m)),
                    text(e.receiver_time.map(|t| t.0)),
                    num(e.receiver_time.map(|t| t.1)),
                    text(tx.map(|t| t.0)),
                    num(tx.map(|t| t.1)),
                    text(c.and_then(|c| c.next_tow_s)),
                    text(c.and_then(|c| c.week)),
                    num(c.and_then(|c| c.toe_s)),
                    num(c.and_then(|c| c.jitter_chips)),
                    num(c.and_then(|c| c.residual_mps)),
                    num(v.map(|v| v.enu_mps[0])),
                    num(v.map(|v| v.enu_mps[1])),
                    num(v.map(|v| v.enu_mps[2])),
                    text(c.map(|c| c.segment)),
                    num(c.and_then(|c| c.symbol_sample)),
                    num(c.and_then(|c| c.frame_start_sample)),
                    num(c.and_then(|c| c.pilot.as_ref().map(|p| p.coherence).or(c.ratio))),
                    num(c.and_then(|c| c.soft)),
                ];
                out.push_str(&prefix);
                out.push(',');
                out.push_str(&fields.join(","));
                if self.sigma_column {
                    out.push(',');
                    out.push_str(&num(c.and_then(|c| c.sigma_m)));
                }
                if self.l5 {
                    let pilot = c.and_then(|c| c.pilot.as_ref());
                    let health = pilot.and_then(|p| p.healthy);
                    let reason = match c {
                        None => "no_lock",
                        Some(_) if health.is_none() => "awaiting_mt10",
                        Some(_) if pilot.is_some_and(|p| !p.admitted(e.policy())) => {
                            if e.policy() == L5Policy::L1Reference {
                                "unhealthy_l1_mt10"
                            } else {
                                "unhealthy_mt10"
                            }
                        }
                        Some(r) if !r.ephemeris => "missing_or_stale_cei",
                        Some(r) if r.pseudorange_m.is_none() => "quality_or_time",
                        Some(_) => "available",
                    };
                    out.push_str(&format!(
                        ",{},{},{},{reason}",
                        text(health),
                        e.sample as f64 / self.rate() as f64,
                        (e.sample - 1) / (self.rate() * 3)
                    ));
                    if let Some(policy) = e.l5_health_policy {
                        out.push_str(&format!(
                            ",{},{},{}",
                            text(pilot.and_then(|p| p.l1_healthy)),
                            policy.as_str(),
                            !policy.strict()
                        ));
                    }
                }
                if let Some(fits) = &e.candidates {
                    out.push(',');
                    out.push_str(fits.selected());
                    for fit in [fits.raw.as_ref(), fits.smoothed.as_ref()] {
                        for k in 0..3 {
                            out.push(',');
                            out.push_str(&num(fit.map(|p| p.ecef[k])));
                        }
                        out.push_str(&format!(
                            ",{},{}",
                            num(fit.map(|p| p.clock_bias_s)),
                            num(fit.map(|p| p.residual_rms_m))
                        ));
                    }
                }
                if let Some((_, step)) = e.profile_grid {
                    out.push_str(&format!(
                        ",{},",
                        step as f64 / if self.l5 { 3. } else { 20. }
                    ));
                    if let Some(c) = c {
                        for (k, v) in c.profile.iter().enumerate() {
                            if k != 0 {
                                out.push(' ');
                            }
                            out.push_str(&String::from(*v));
                        }
                    }
                }
                out.push_str("\r\n");
            }
        }
        out
    }
}

pub fn segment_dir(id: u64) -> Result<std::path::PathBuf, String> {
    Ok(sidecar(
        &crate::Archive::location().map_err(|e| e.to_string())?,
        id,
    ))
}

pub(crate) fn sidecar(library: &Path, id: u64) -> std::path::PathBuf {
    let mut p = library.as_os_str().to_owned();
    p.push(format!(".l5-{id}"));
    p.into()
}

#[cfg(test)]
pub fn visit_l5(
    id: u64,
    from: u64,
    end: u64,
    f: impl FnMut(Epoch) -> std::io::Result<()>,
) -> std::io::Result<()> {
    open_l5(id)?.epochs(from, end, f)
}
pub fn export_l5(id: u64, path: &Path) -> std::io::Result<()> {
    let temp = path.with_file_name(format!(
        ".gnsscope-{id}-{}-{}.part",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    publish_l5_csv(&temp, path, |out| write_l5_csv(&mut open_l5(id)?, out))
}

fn publish_l5_csv(
    temp: &Path,
    path: &Path,
    write: impl FnOnce(&mut std::io::BufWriter<std::fs::File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::{
        fs,
        io::{self, BufWriter, Write},
    };
    if temp == path {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // Record the directory entry selected in the save dialog, including a
    // dangling symlink. Only a missing entry counts as a new destination.
    let destination = || match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(unix)]
            let identity = {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino())
            };
            #[cfg(not(unix))]
            let identity = meta.created().ok();
            Ok(Some((
                identity,
                meta.file_type(),
                meta.len(),
                meta.modified().ok(),
            )))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    let selected = destination()?;
    // A failed exclusive create gives us no ownership of the temporary name.
    let mut file = BufWriter::new(fs::File::create_new(temp)?);
    let written = write(&mut file)
        .and_then(|_| file.flush())
        .and_then(|_| file.get_ref().sync_all());
    drop(file);
    let published = written.and_then(|_| {
        // Best effort: portable rename cannot combine this check and replacement
        // atomically. Never unlink the user's original to make room for the CSV.
        if destination()? != selected {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "CSV destination changed during export",
            ));
        }
        fs::rename(temp, path)
    });
    if published.is_err() {
        let _ = fs::remove_file(temp);
    }
    published
}

fn write_l5_csv(
    reader: &mut indexed::Indexed,
    file: &mut impl std::io::Write,
) -> std::io::Result<()> {
    let mut i = 0;
    let rate = reader.rate();
    reader.epochs(0, reader.samples(), |e| {
        let text = Snapshot {
            rate_hz: Some(rate),
            l5: true,
            epochs: vec![e],
            ..Default::default()
        }
        .csv_from(i);
        let rows = if i == 0 {
            text.as_str()
        } else {
            text.split_once('\n').unwrap().1
        };
        i += 1;
        file.write_all(rows.as_bytes())
    })
}

fn l5_epoch(e: gnss_core::l5::Epoch, policy: L5Policy, min_fix_satellites: usize) -> Epoch {
    let mut rows = vec![];
    for c in e.channels {
        let used = e.solution.as_ref().filter(|p| p.used_prns.contains(&c.prn));
        rows.push(Channel {
            profile: c.profile.into_iter().map(Number).collect(),
            prn: c.prn,
            segment: c.segment,
            symbol_sample: finite(c.sample),
            frames: c.frames,
            message_type: c.last.map(|v| v.0),
            next_tow_s: c.last.map(|v| v.1),
            frame_start_sample: c.frame_start.and_then(finite),
            week: c.code_time.map(|x| x.week),
            transmit_time: c.code_time.map(time),
            ephemeris: c.ephemeris,
            toe_s: c.toe_s.and_then(finite),
            soft: finite(c.soft),
            doppler_hz: finite(c.doppler_hz),
            cn0_dbhz: finite(c.cn0_dbhz),
            pseudorange_m: c.pseudorange_m.and_then(finite),
            used: used.is_some(),
            residual_m: used.and_then(|p| residual(c.prn, &p.used_prns, &p.residuals_m)),
            residual_mps: e
                .velocity
                .as_ref()
                .and_then(|v| residual(c.prn, &v.used_prns, &v.residuals_mps)),
            sigma_m: used
                .and_then(|p| p.satellite_diagnostics.iter().find(|d| d.prn == c.prn))
                .and_then(|d| finite(d.pseudorange_sigma_m)),
            pilot: Some(Pilot {
                nh20: c.nh20,
                symbols: c.symbols,
                healthy: c.health,
                l1_healthy: c.l1_health,
                coherence: Number(c.coherent),
            }),
            ..Default::default()
        });
    }
    let status = if e.solution.is_some() {
        "fix"
    } else if rows.iter().filter(|r| r.pseudorange_m.is_some()).count() >= min_fix_satellites {
        "rejected"
    } else if rows.iter().any(|r| r.week.is_some()) {
        "insufficient"
    } else if rows.iter().any(|r| r.frames > 0) {
        "cnav"
    } else {
        "tracking"
    };
    let mut epoch = Epoch::from(l2c::Epoch {
        candidates: e.candidates,
        sample: e.sample,
        processed_samples: e.sample,
        status,
        receiver_time: e.receiver_time,
        gps_time: e.gps_time,
        solution: e.solution,
        velocity: e.velocity,
        channels: vec![],
    });
    epoch.channels = rows;
    epoch.l5_health_policy = Some(policy);
    epoch
}

pub fn process_l5(
    path: &Path,
    input: CnavInput,
    config: CnavConfig,
    policy: L5Policy,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, &Run),
) -> Result<Option<Run>, String> {
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    let count = (path.metadata().map_err(|e| e.to_string())?.len()
        / input.format.bytes_per_sample())
    .min(config.sample_limit(input.rate_hz));
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos() as u64;
    let step = input.rate_hz / 1000 * u64::from(config.output_ms);
    let mut writer = gnss_core::l5::archive::Writer::with_clock(
        &segment_dir(id)?,
        input.rate_hz * 3,
        step,
        input.rate_hz,
    )
    .map_err(|e| e.to_string())?;
    let mut rows = gnss_core::l5::archive::Writer::with_clock(
        &segment_dir(id)?.join("epochs"),
        input.rate_hz * 3,
        step,
        input.rate_hz,
    )
    .map_err(|e| e.to_string())?;
    let mut run = Run {
        l2c: Some(Box::new(Snapshot {
            l5: true,
            archive_id: Some(id),
            rate_hz: (input.rate_hz != gnss_core::l5::FS).then_some(input.rate_hz),
            output_ms: (config.output_ms != CnavConfig::DEFAULT_OUTPUT_MS)
                .then_some(config.output_ms),
            ..Default::default()
        })),
        ..Default::default()
    };
    let result =
        gnss_core::l5::process_recording(path, input, config, policy.receiver(), cancelled, |e| {
            writer.epoch(&e)?;
            run.samples = e.sample as usize;
            let mut row = l5_epoch(e, policy, config.quality.min_fix_satellites);
            row.profile_grid = config.profile.grid(true);
            rows.push(row.sample, &serde_json::to_vec(&row)?)?;
            run.l2c.as_mut().unwrap().epochs = vec![row];
            progress(run.samples, &run);
            Ok(())
        });
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    result.map_err(|e| e.to_string())?;
    if !run.l2c.as_ref().unwrap().valid(count) {
        return Err("Incomplete GPS-L5 run".into());
    }
    rows.finish(count).map_err(|e| e.to_string())?;
    writer.finish(count).map_err(|e| e.to_string())?;
    let data = run.l2c.as_mut().unwrap();
    data.seals = indexed::seals(&segment_dir(id)?, input.rate_hz).map_err(|e| e.to_string())?;
    if data.seals.is_none() {
        return Err("Missing GPS-L5 seals".into());
    }
    Ok(Some(run))
}

pub fn process(
    path: &Path,
    input: CnavInput,
    config: CnavConfig,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, &Run),
) -> Result<Option<Run>, String> {
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    let samples = (path.metadata().map_err(|e| e.to_string())?.len()
        / input.format.bytes_per_sample())
    .min(config.sample_limit(input.rate_hz));
    let mut run = Run {
        l2c: Some(Box::new(Snapshot {
            rate_hz: (input.rate_hz != gnss_core::l2cm::SAMPLE_RATE).then_some(input.rate_hz),
            output_ms: (config.output_ms != CnavConfig::DEFAULT_OUTPUT_MS)
                .then_some(config.output_ms),
            ..Default::default()
        })),
        ..Run::default()
    };
    let result = l2c::process_recording(path, input, config, cancelled, |epoch| {
        run.samples = epoch.processed_samples as usize;
        let mut row = Epoch::from(epoch);
        row.profile_grid = config.profile.grid(false);
        run.l2c.as_mut().unwrap().epochs.push(row);
        progress(run.samples, &run);
    });
    if cancelled.load(Ordering::Acquire) {
        return Ok(None);
    }
    result.map_err(|e| e.to_string())?;
    if !run.l2c.as_ref().unwrap().valid(samples) {
        return Err("Missing or inconsistent GPS-L2C epochs".into());
    }
    run.samples = samples as usize;
    Ok(Some(run))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{Archive, Draft, Outcome, Record, Source, archive, config::Signal, receiver};
    use gnss_core::{
        io::IqFormat,
        pvt::{PvtSatelliteDiagnostic, PvtSolution, VelocitySolution},
    };

    #[test]
    fn l5_archive_checks_policy_without_rewriting_health_or_claiming_use() {
        let mut epoch = fixture().l2c.unwrap().epochs.remove(0);
        epoch.channels = vec![Channel {
            prn: 10,
            pilot: Some(Pilot {
                nh20: 0,
                symbols: 1800,
                healthy: Some(false),
                l1_healthy: Some(true),
                coherence: Number(0.9),
            }),
            frames: 3,
            ephemeris: true,
            pseudorange_m: Some(Number(21_000_000.)),
            ..Default::default()
        }];
        epoch.status = "insufficient".into();
        let csv = |e: &Epoch| {
            Snapshot {
                l5: true,
                epochs: vec![e.clone()],
                ..Default::default()
            }
            .csv()
        };
        let valid = |e: &Epoch| e.valid(e.sample, true, true);
        for policy in [L5Policy::Research, L5Policy::L1Reference] {
            epoch.l5_health_policy = Some(policy);
            assert!(valid(&epoch));
            let output = csv(&epoch);
            let mut lines = output.lines();
            let row: std::collections::HashMap<_, _> = lines
                .next()
                .unwrap()
                .split(',')
                .zip(lines.next().unwrap().split(','))
                .collect();
            for (key, value) in [
                ("l5_healthy", "false"),
                ("l1_healthy", "true"),
                ("l5_health_policy", policy.as_str()),
                ("research_only", "true"),
                ("range_status", "available"),
                ("used", "false"),
            ] {
                assert_eq!(row[key], value);
            }
        }
        epoch.l5_health_policy = Some(L5Policy::Strict);
        assert!(!valid(&epoch));
        epoch.l5_health_policy = Some(L5Policy::L1Reference);
        epoch.channels[0].pilot.as_mut().unwrap().l1_healthy = Some(false);
        assert!(!valid(&epoch));
        epoch.channels[0].ephemeris = false;
        assert!(!valid(&epoch));
        epoch.channels[0].pseudorange_m = None;
        assert!(valid(&epoch));
        assert!(csv(&epoch).contains(",unhealthy_l1_mt10,false,l1_reference,true"));
        epoch.channels[0].pilot.as_mut().unwrap().healthy = None;
        assert!(!valid(&epoch));
        epoch.channels[0].pilot.as_mut().unwrap().l1_healthy = None;
        assert!(valid(&epoch));
        assert!(csv(&epoch).contains(",awaiting_mt10,,l1_reference,true"));
    }

    #[test]
    fn l5_csv_cleans_up_failed_writes_and_protects_existing_files() -> std::io::Result<()> {
        use std::{
            fs,
            io::{ErrorKind, Write},
        };
        let dir = archive::test_directory("l5-export");
        fs::create_dir_all(&dir)?;
        let csv = dir.join("epochs.csv");
        let temp = dir.join(".gnsscope-42.part");
        for kind in [ErrorKind::StorageFull, ErrorKind::InvalidData] {
            let error = publish_l5_csv(&temp, &csv, |out| {
                out.write_all(b"partial data")?;
                out.flush()?;
                Err(kind.into())
            })
            .unwrap_err();
            assert_eq!(error.kind(), kind);
            assert!(!temp.try_exists()? && !csv.try_exists()?);
        }

        // The target comes into existence after the export starts.
        let error = publish_l5_csv(&temp, &csv, |out| {
            out.write_all(b"new")?;
            fs::write(&csv, b"original")
        })
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&csv)?, b"original");
        assert!(!temp.try_exists()?);

        // A failed replacement leaves the selected file intact. A retry can
        // replace it only after the complete output has been written.
        let error = publish_l5_csv(&temp, &csv, |out| {
            out.write_all(b"partial")?;
            out.flush()?;
            Err(ErrorKind::StorageFull.into())
        })
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::StorageFull);
        assert_eq!(fs::read(&csv)?, b"original");
        assert!(!temp.try_exists()?);
        publish_l5_csv(&temp, &csv, |out| {
            assert_eq!(fs::read(&csv)?, b"original");
            out.write_all(b"complete")
        })?;
        assert_eq!(fs::read(&csv)?, b"complete");
        assert!(!temp.try_exists()?);

        let error = publish_l5_csv(&temp, &csv, |out| {
            out.write_all(b"ours")?;
            fs::write(&csv, b"changed by another writer")
        })
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&csv)?, b"changed by another writer");
        assert!(!temp.try_exists()?);

        let occupied = dir.join("folder.csv");
        fs::create_dir(&occupied)?;
        assert!(publish_l5_csv(&temp, &occupied, |out| out.write_all(b"data")).is_err());
        assert!(occupied.is_dir() && !temp.try_exists()?);
        let new = dir.join("new.csv");
        publish_l5_csv(&temp, &new, |out| out.write_all(b"fresh"))?;
        assert_eq!(fs::read(new)?, b"fresh");
        assert!(!temp.try_exists()?);
        fs::write(&temp, b"other export")?;
        let error =
            publish_l5_csv(&temp, &csv, |_| panic!("temporary name already taken")).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(temp)?, b"other export");
        assert_eq!(fs::read(csv)?, b"changed by another writer");
        Ok(())
    }

    pub(crate) fn fixture() -> Run {
        let mut input = l2c::Epoch {
            candidates: None,
            sample: 2_046_000,
            processed_samples: 2_046_000,
            channels: vec![],
            status: "tracking",
            receiver_time: None,
            gps_time: None,
            solution: None,
            velocity: None,
        };
        let first = Epoch::from(input.clone());
        input.sample = 6_138_000;
        input.processed_samples = 6_138_004;
        input.status = "fix";
        input.gps_time = Some(GpsTime {
            week: 2321,
            sow: 345678.123456789,
        });
        input.solution = Some(PvtSolution {
            used_prns: vec![28, 5, 8, 12],
            residuals_m: vec![-2.5, 1.5, 0.1, 0.9],
            // Deliberately shuffled, with a missing G12 and an unused G23.
            satellite_diagnostics: [(8, 4.125), (23, 9.), (28, 3.25), (5, 7.123456789012345)]
                .into_iter()
                .map(|(prn, pseudorange_sigma_m)| PvtSatelliteDiagnostic {
                    prn,
                    pseudorange_sigma_m,
                    residual_m: 0.,
                    standardized_residual: 0.,
                    azimuth_rad: 0.,
                    elevation_rad: 0.,
                    cn0_sigma_m: 0.,
                    elevation_sigma_m: 0.,
                    iono_sigma_m: 0.,
                    tracking_jitter_sigma_m: 0.,
                    weight: 0.,
                    iono_delay_m: 0.,
                    tropo_delay_m: 0.,
                })
                .collect(),
            n_sats: 4,
            lla: [0.71, -1.2, 123.45],
            ecef: [1.0, 2.0, 3.0],
            gdop: 2.5,
            pdop: 2.,
            hdop: 1.2,
            vdop: 1.6,
            ..Default::default()
        });
        input.velocity = Some(VelocitySolution {
            ecef_velocity_mps: [1., -2., 3.],
            ..Default::default()
        });
        input.channels = [5, 8, 12, 23, 28]
            .into_iter()
            .map(|prn| l2c::Channel {
                profile: vec![],
                prn,
                sample: 5_900_000.,
                segment: 1,
                locked: true,
                cl_locked: true,
                cl_phase: Some(22),
                ratio: 16.,
                soft: 0.1,
                doppler_hz: 234.56,
                cn0_dbhz: 44.,
                frames: 7,
                message_type: Some(11),
                frame_start_sample: None,
                next_tow_s: None,
                ephemeris: true,
                week: Some(2321),
                toe_s: None,
                transmit_time: None,
                measurement: Some(gnss_core::pvt::Pseudorange {
                    prn,
                    pseudorange_m: 22_000_000.12345679,
                    transmit_time_sow: 345678.,
                    receive_time_sow: 345678.07,
                    cn0_db_hz: 43.,
                    doppler_hz: 234.567,
                    tracking_jitter_chips: 0.04,
                }),
            })
            .collect();
        Run {
            samples: 6_138_004,
            l2c: Some(Box::new(Snapshot {
                epochs: vec![first, input.into()],
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    #[test]
    fn autonomous_replay_preserves_epoch_csv_and_rejects_mixed_archives() -> archive::Result<()> {
        let mut draft = Draft::default();
        draft.select_signal(Signal::L2c);
        let settings = draft.settings()?;
        let dir = archive::test_directory("l2c-archive");
        let path = dir.join("runs.sqlite3");
        let db = Archive::at(path.clone())?;
        let run = fixture();
        let mut record = Record {
            id: 0,
            source: Source::File {
                path: dir.join("absent.iq"),
                format: IqFormat::Int8,
            },
            settings,
            outcome: Outcome::Complete,
            started_at: 0,
            samples: run.samples,
            scans: 0,
            detected: true,
            message: None,
        };
        db.save(&mut record, Some(&run))?;
        let original = record.id;
        db.save(&mut record, Some(&run))?;
        assert_ne!(record.id, original);
        record.settings.signal = Signal::L1;
        assert!(db.save(&mut record, Some(&run)).is_err());
        for (field, value) in [
            (crate::config::Field::Duration, "599"),
            (crate::config::Field::Prn, "5"),
        ] {
            draft.inputs[field as usize] = rune::TextEdit::new(value);
            record.settings = draft.settings()?;
            assert!(db.save(&mut record, Some(&run)).is_err());
            draft.inputs[field as usize] = rune::TextEdit::new("0");
        }
        record.settings = settings;
        assert!(db.save(&mut record, Some(&Run::default())).is_err());
        let db = Archive::at(path)?;
        let replay = db.load(original)?.unwrap();
        assert_eq!(replay.epoch_ms(1, settings), 600);
        assert_eq!(replay.index_at_ms(599, settings), 0);
        assert_eq!(replay.index_at_ms(600, settings), 1);
        let csv = replay.l2c.unwrap().csv();
        assert_eq!(csv, run.l2c.unwrap().csv());
        let rows: Vec<Vec<_>> = csv.lines().map(|s| s.split(',').collect()).collect();
        assert_eq!(rows.len(), 7);
        assert!(rows.iter().all(|r| r.len() == rows[0].len()));
        assert_eq!(rows[1][25], "");
        assert_eq!(&rows[2][25..28], &["5", "true", "true"]);
        assert_eq!(&rows[2][33..37], &["234.567", "43", "true", "1.5"]);
        assert_eq!(&rows[5][35..37], &["false", ""]);
        assert_eq!(rows[6][36], "-2.5");
        assert_eq!(rows[0].len(), 55);
        assert_eq!(
            rows.iter().map(|row| row[54]).collect::<Vec<_>>(),
            ["sigma_m", "", "7.123456789012345", "4.125", "", "", "3.25"]
        );
        Ok(())
    }

    #[test]
    fn legacy_snapshot_keeps_original_columns_and_new_no_fix_keeps_blank_sigma() {
        let mut data = fixture().l2c.unwrap();
        let current = data.csv();
        let mut json = serde_json::to_value(&data).unwrap();
        json.as_object_mut().unwrap().remove("sigma_column");
        for epoch in json["epochs"].as_array_mut().unwrap() {
            for c in epoch["channels"].as_array_mut().unwrap() {
                c.as_object_mut().unwrap().remove("sigma_m");
            }
        }
        let legacy: Snapshot = serde_json::from_value(json.clone()).unwrap();
        assert!(legacy.valid(6_138_004));
        assert_eq!(serde_json::to_value(&legacy).unwrap(), json);
        let original: String = current
            .lines()
            .map(|line| format!("{}\r\n", line.rsplit_once(',').unwrap().0))
            .collect();
        assert_eq!(legacy.csv(), original);
        data.epochs.truncate(1);
        let reopened: Snapshot =
            serde_json::from_value(serde_json::to_value(&data).unwrap()).unwrap();
        let csv = reopened.csv();
        assert!(csv.lines().next().unwrap().ends_with(",sigma_m"));
        assert_eq!(csv.lines().nth(1).unwrap().split(',').nth(54), Some(""));
    }

    #[test]
    fn rejects_sigma_for_unused_satellite_or_invalid_value() {
        let mut data = fixture().l2c.unwrap();
        for (index, value) in [(3, 4.), (0, -1.), (0, 0.), (0, f64::INFINITY)] {
            let old = data.epochs[1].channels[index]
                .sigma_m
                .replace(Number(value));
            assert!(!data.valid(6_138_004));
            data.epochs[1].channels[index].sigma_m = old;
        }
    }

    #[test]
    fn strict_input_and_pre_cancel() -> archive::Result<()> {
        let dir = archive::test_directory("l2c-input");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("manual.iq");
        let mut draft = Draft::default();
        draft.select_signal(Signal::L2c);
        draft.select_file(&path);
        let settings = draft.settings()?;
        assert!(
            settings.l2c()
                && !settings.auto_discover_colocated_nav
                && !settings.use_rinex_nav_environment
        );
        std::fs::write(&path, [0; 3])?;
        assert!(draft.file_settings(Some(&path)).is_err());
        std::fs::write(&path, [0; 4])?;
        assert!(Draft::validate_file(&path, settings, IqFormat::Int16).is_err());
        for invalid in [
            crate::Settings {
                sample_rate_hz: 10_230_001,
                ..settings
            },
            crate::Settings {
                intermediate_frequency_hz: 1.,
                ..settings
            },
            crate::Settings {
                use_rinex_nav_environment: true,
                ..settings
            },
        ] {
            assert!(Draft::validate_file(&path, invalid, IqFormat::Int8).is_err());
        }
        let source = Source::File {
            path,
            format: IqFormat::Int8,
        };
        assert!(
            receiver::process_live(
                source.clone(),
                settings,
                &AtomicBool::new(true),
                |_, _| panic!()
            )?
            .is_none()
        );
        let mut samples = 0;
        let run = receiver::process_live(source, settings, &AtomicBool::new(false), |n, _| {
            samples = n
        })?
        .unwrap();
        assert_eq!(samples, 2);
        assert!(run.l2c.is_some() && run.cm.is_none() && run.epochs.is_empty());
        Ok(())
    }
}

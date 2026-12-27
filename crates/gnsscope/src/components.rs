//! Inline replay for B1I and L1C. Keep data and pilot separately, with one
//! ranging decision per satellite. All week/second pairs use the run's scale.
use crate::{
    Settings,
    config::Signal,
    l2c::{Number, Position, Velocity},
    receiver::Run,
};
use gnss_core::{
    io::{IqFormat, labsat::Recording},
    nav::{b1i::Orbit, cnav2::Gate},
    receiver::{b1i, component::State, l1c},
    signal::{SignalId, SignalKey},
};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

mod csv;
mod validate;

type Time = (u16, Number);

#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub signal: Signal,
    pub rate: usize,
    pub if_hz: Number,
    pub epochs: Vec<Epoch>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Epoch {
    pub sample: u64,
    pub receiver: Option<Time>,
    pub system: Option<Time>,
    pub position: Option<Position>,
    pub velocity: Option<Velocity>,
    pub sats: Vec<Satellite>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Satellite {
    pub prn: u8,
    pub data: Track,
    pub pilot: Option<Track>,
    pub nav: Option<Frame>,
    pub unhealthy: Option<bool>,
    pub orbit: Option<String>,
    pub ura_index: Option<u8>,
    pub status: Qualification,
    pub range: Option<Range>,
    pub used: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Frame {
    pub segment: u64,
    pub count: u64,
    pub decision: u64,
    pub start: Number,
    pub start_sow: Number,
    pub week: Option<u16>,
    pub subframe: Option<u8>,
    pub page: Option<u8>,
    pub toi: Option<u16>,
    pub corrected: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    pub component: String,
    pub segment: u64,
    #[serde(with = "TrackState")]
    pub state: State,
    pub origin: Option<Number>,
    pub cn0: Option<Number>,
    pub doppler: Option<Number>,
    pub overlay: Option<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<f32>,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "State", rename_all = "snake_case")]
enum TrackState {
    Miss,
    Candidate,
    Confirming,
    Rejected,
    Locked,
    Weak,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Qualification {
    NoLock,
    AwaitingTime,
    AwaitingOrbit,
    AwaitingFrame,
    Unhealthy,
    NoAccuracy,
    MissingBias,
    InvalidOrbit,
    TimeMismatch,
    ComponentMismatch,
    Stale,
    Available,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Range {
    pub component: String,
    pub time: Time,
    pub metres: Number,
    pub ecef: [Number; 3],
    pub clock: Number,
}

impl From<l1c::Component> for Track {
    fn from(c: l1c::Component) -> Self {
        Self {
            component: c.key.signal().as_str().into(),
            segment: c.segment,
            state: c.state,
            origin: c.origin.map(Number),
            cn0: c.cn0_db_hz.map(Number),
            doppler: c.doppler_hz.map(Number),
            overlay: c.overlay,
            profile: c.profile.map_or_else(Vec::new, |p| p.magnitudes().to_vec()),
        }
    }
}

impl From<l1c::Observation> for Satellite {
    fn from(r: l1c::Observation) -> Self {
        use Qualification as Q;
        use l1c::RangeStatus as S;
        let status = match r.status {
            S::NoLock => Q::NoLock,
            S::AwaitingFrame => Q::AwaitingFrame,
            S::ComponentMismatch => Q::ComponentMismatch,
            S::Rejected(g) => match g {
                Gate::Unhealthy => Q::Unhealthy,
                Gate::NoAccuracy => Q::NoAccuracy,
                Gate::TimeMismatch => Q::TimeMismatch,
                Gate::MissingBias => Q::MissingBias,
                Gate::InvalidOrbit => Q::InvalidOrbit,
                Gate::Stale => Q::Stale,
            },
            S::Available => Q::Available,
        };
        Self {
            prn: r.data.key.prn(),
            data: r.data.into(),
            pilot: Some(r.pilot.into()),
            nav: None,
            unhealthy: r.unhealthy,
            orbit: None,
            ura_index: None,
            status,
            range: r.range.map(|m| Range {
                component: m.key.signal().as_str().into(),
                time: (m.transmit.week, Number(m.transmit.sow)),
                metres: Number(m.pseudorange_m),
                ecef: m.satellite.ecef.map(Number),
                clock: Number(m.satellite.clock_correction_s),
            }),
            used: r.used,
        }
    }
}

impl From<b1i::Observation> for Satellite {
    fn from(r: b1i::Observation) -> Self {
        use Qualification as Q;
        use b1i::RangeStatus as S;
        let status = match r.status {
            S::NoLock => Q::NoLock,
            S::AwaitingTime => Q::AwaitingTime,
            S::AwaitingOrbit => Q::AwaitingOrbit,
            S::Unhealthy => Q::Unhealthy,
            S::NoAccuracy => Q::NoAccuracy,
            S::TimeMismatch => Q::TimeMismatch,
            S::Stale => Q::Stale,
            S::Available => Q::Available,
        };
        let component = r.key.signal().as_str();
        Self {
            prn: r.key.prn(),
            data: Track {
                component: component.into(),
                segment: r.segment,
                state: r.state,
                origin: r.sample.map(Number),
                cn0: r.cn0_db_hz.map(Number),
                doppler: r.doppler_hz.map(Number),
                overlay: None,
                profile: r.profile.map_or_else(Vec::new, |p| p.magnitudes().to_vec()),
            },
            pilot: None,
            nav: None,
            unhealthy: r.sat_h1,
            orbit: r.orbit.map(|o| {
                match o {
                    Orbit::Meo => "MEO",
                    Orbit::Igso => "IGSO",
                    Orbit::Geo => "GEO",
                }
                .into()
            }),
            ura_index: r.ura_index,
            status,
            range: r.range.map(|m| Range {
                component: component.into(),
                time: (m.transmit.week, Number(m.transmit.sow)),
                metres: Number(m.pseudorange_m),
                ecef: m.satellite.ecef.map(Number),
                clock: Number(m.satellite.clock_correction_s),
            }),
            used: r.used,
        }
    }
}

impl Satellite {
    pub fn locked(&self) -> bool {
        self.data.state == State::Locked
            || self
                .pilot
                .as_ref()
                .is_some_and(|p| p.state == State::Locked)
    }
    pub fn ranging_track(&self) -> Option<&Track> {
        let r = self.range.as_ref()?;
        if self.data.component == r.component {
            Some(&self.data)
        } else {
            self.pilot.as_ref().filter(|p| p.component == r.component)
        }
    }
}

impl Epoch {
    pub fn stage(&self) -> u8 {
        if self.position.is_some() {
            4
        } else if self.sats.iter().any(|s| s.range.is_some()) {
            3
        } else if self.sats.iter().any(|s| s.nav.is_some()) {
            2
        } else if self.sats.iter().any(Satellite::locked) {
            1
        } else {
            0
        }
    }
}

impl Snapshot {
    pub fn new(s: Settings) -> Self {
        Self {
            signal: s.signal,
            rate: s.sample_rate_hz,
            if_hz: Number(s.intermediate_frequency_hz),
            epochs: vec![],
        }
    }
}

pub fn process(
    path: &Path,
    format: IqFormat,
    s: Settings,
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize, &Run),
) -> Result<Option<Run>, String> {
    let cfg = s.component_config(format)?;
    let iq = Recording::open(path, format == IqFormat::Ls4Int8).map_err(|e| e.to_string())?;
    let expected = s.file_samples(iq.byte_len() / format.bytes_per_sample());
    let mut run = Run {
        components: Some(Box::new(Snapshot::new(s))),
        ..Default::default()
    };
    let frames = RefCell::new(BTreeMap::<u8, Frame>::new());
    let record = |prn, mut f: Frame| {
        let mut frames = frames.borrow_mut();
        if let Some(last) = frames.get(&prn).filter(|last| last.segment == f.segment) {
            f.count += last.count;
        }
        frames.insert(prn, f);
        Ok(())
    };
    let mut emit = |mut e: Epoch| -> io::Result<()> {
        for sat in &mut e.sats {
            if matches!(sat.data.state, State::Locked | State::Weak) {
                sat.nav = frames
                    .borrow()
                    .get(&sat.prn)
                    .filter(|f| f.segment == sat.data.segment)
                    .cloned();
            }
        }
        run.samples = e.sample as usize;
        run.components.as_mut().unwrap().epochs.push(e);
        progress(run.samples, &run);
        Ok(())
    };
    let prns = s.prns();
    let result = if s.bds() {
        b1i::process(
            iq,
            cfg,
            &prns,
            s.parallel_tracking,
            cancel,
            |m, end| {
                record(
                    m.frame.key().prn(),
                    Frame {
                        segment: m.segment,
                        count: 1,
                        decision: end,
                        start: Number(m.sample),
                        start_sow: Number(f64::from(m.frame.start_ms()) / 1000.),
                        week: m.frame.week(),
                        subframe: Some(m.frame.id()),
                        page: m.frame.page(),
                        toi: None,
                        corrected: m.frame.corrected.into(),
                    },
                )
            },
            |e| {
                emit(Epoch {
                    sample: e.sample,
                    receiver: e.receiver_time.map(|t| (t.week, Number(t.sow))),
                    system: e.system_time.map(|t| (t.week, Number(t.sow))),
                    position: e.position.map(Into::into),
                    velocity: e.velocity.map(Into::into),
                    sats: e.observations.into_iter().map(Into::into).collect(),
                })
            },
        )
    } else {
        l1c::process(
            iq,
            cfg,
            &prns,
            s.parallel_tracking,
            cancel,
            |m, end| {
                record(
                    m.broadcast.key.prn(),
                    Frame {
                        segment: m.segment,
                        count: 1,
                        decision: end,
                        start: Number(m.sample),
                        start_sow: Number(m.broadcast.start.sow),
                        week: Some(m.broadcast.start.week),
                        subframe: None,
                        page: Some(m.broadcast.page),
                        toi: Some(m.broadcast.toi),
                        corrected: m.corrected.iter().sum(),
                    },
                )
            },
            |e| {
                emit(Epoch {
                    sample: e.sample,
                    receiver: e.receiver_time.map(|t| (t.week, Number(t.sow))),
                    system: e.system_time.map(|t| (t.week, Number(t.sow))),
                    position: e.position.map(Into::into),
                    velocity: e.velocity.map(Into::into),
                    sats: e.observations.into_iter().map(Into::into).collect(),
                })
            },
        )
    };
    if cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    result.map_err(|e| e.to_string())?;
    if run.samples != expected || !run.components.as_ref().unwrap().valid(s, expected) {
        return Err("Invalid B1I or L1C epochs.".into());
    }
    Ok(Some(run))
}

use super::{Component, Gate, Message, Observation, RangeStatus, SignalId, SignalKey, State, RF};
use crate::{
    nav::{
        cnav2::{Broadcast, Decoder, CONFIRMATION_S},
        IonoParams,
    },
    pvt::{normalize_gps_time, GpsTime},
    receiver::component::{Config, Update},
};
use std::collections::VecDeque;

struct Track {
    view: Component,
    periods: u64,
    good: u64,
    delay: f64,
    power: f64,
    jitter: f64,
    phase: VecDeque<(f64, f64)>,
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

impl Track {
    fn new(key: SignalKey) -> Self {
        Self {
            view: Component {
                key,
                state: State::Miss,
                segment: 0,
                origin: None,
                cn0_db_hz: None,
                doppler_hz: None,
                overlay: None,
                profile: None,
            },
            periods: 0,
            good: 0,
            delay: 0.,
            power: 0.,
            jitter: 0.,
            phase: VecDeque::new(),
        }
    }

    fn update(&mut self, row: &Update, cfg: Config) {
        let fs = f64::from(cfg.sample_rate_hz);
        if row.segment != self.view.segment || !matches!(row.state, State::Locked | State::Weak) {
            *self = Self::new(row.key);
        }
        self.view.segment = row.segment;
        self.view.state = row.state;
        if !matches!(row.state, State::Locked | State::Weak) {
            return;
        }
        self.periods += 1;
        if row.state == State::Weak {
            self.view.origin = None;
            self.view.doppler_hz = None;
            self.view.cn0_db_hz = None;
            self.view.overlay = None;
            self.view.profile = None;
            return;
        }
        let t = row.tracking.unwrap();
        // Average code minus integrated carrier inside this continuous arc.
        // A change of BOC peak invalidates the previous code bias estimate.
        if t.peak_shift_samples != 0 {
            self.good = 0;
            self.phase.clear();
        }
        self.good += 1;
        let phase = t.carrier_cycles - cfg.if_hz * row.sample / fs;
        // The fixed-rate local replica measures mean code lag over 10 ms.
        // A positive Doppler advances code, so the lag at the leading edge
        // exceeds that mean by half a window of carrier-aided code drift.
        let edge = row.sample + 0.005 * row.doppler_hz * fs / RF;
        let residual = edge - self.periods as f64 * (fs / 100.) + phase * fs / RF;
        self.delay += (residual - self.delay) / self.good.min(500) as f64;
        cfg.tracking
            .update_power(&mut self.power, t.power, self.good);
        self.jitter += (t.code_error_samples.powi(2) - self.jitter) / self.good.min(100) as f64;
        self.phase.push_back((row.sample, phase));
        while self
            .phase
            .front()
            .is_some_and(|&(at, _)| row.sample - at > (f64::from(cfg.output_ms + 1) / 1000.) * fs)
        {
            self.phase.pop_front();
        }
        let (at, cycles) = self.phase[0];
        let hz = if cfg.average_doppler && cfg.can_average(row.sample - at) {
            (phase - cycles) * fs / (row.sample - at)
        } else {
            row.doppler_hz
        };
        self.view.origin = Some(if cfg.hatch {
            edge + (self.delay - residual)
        } else {
            edge
        });
        self.view.doppler_hz = Some(hz);
        self.view.cn0_db_hz = Some(10. * ((self.power - 1.).max(0.001) * 100.).log10());
        self.view.overlay = t.secondary_index;
        self.view.profile = t.profile;
    }
}

pub(super) struct Channel {
    fs: f64,
    config: Config,
    data: Track,
    pilot: Track,
    nav: Decoder,
    latest: Option<(u64, Broadcast)>,
    time_conflict: bool,
    pub iono: IonoParams,
}

pub(super) struct Code {
    pub time: GpsTime,
    pub key: SignalKey,
    pub cn0: f64,
    pub doppler: f64,
    pub jitter: f64,
}

impl Channel {
    pub fn new(d: SignalKey, p: SignalKey, cfg: Config) -> Self {
        Self {
            fs: f64::from(cfg.sample_rate_hz),
            config: cfg,
            data: Track::new(d),
            pilot: Track::new(p),
            nav: Decoder::new(d, cfg.sample_rate_hz).unwrap(),
            latest: None,
            time_conflict: false,
            iono: Default::default(),
        }
    }
    pub fn prn(&self) -> u8 {
        self.data.view.key.prn()
    }
    pub fn broadcast(&self) -> Option<&Broadcast> {
        self.latest.as_ref().map(|(_, b)| b)
    }

    pub fn update(&mut self, row: &Update) -> Option<Message> {
        if row.key.signal() == SignalId::GpsL1Cp {
            self.pilot.update(row, self.config);
            return None;
        }
        if !self.nav.continues(row) || !matches!(row.state, State::Locked | State::Weak) {
            self.data = Track::new(row.key);
            self.latest = None;
            self.time_conflict = false;
            self.iono = Default::default();
        }
        self.data.update(row, self.config);
        let m = self.nav.push(row)?;
        self.time_conflict = !m.continuous_time;
        if self.time_conflict || m.broadcast.unhealthy {
            self.iono = Default::default();
        } else if let Some(iono) = &m.broadcast.iono {
            self.iono = iono.clone();
        }
        self.latest = Some((self.data.periods, m.broadcast.clone()));
        Some(m)
    }

    fn code(&self, sample: u64) -> Result<Code, RangeStatus> {
        use RangeStatus::{AwaitingFrame, ComponentMismatch, NoLock, Rejected};
        let origin = self.data.view.origin.ok_or(NoLock)?;
        let (at, b) = self.latest.as_ref().ok_or(AwaitingFrame)?;
        let elapsed = self.data.periods - at;
        if self.time_conflict {
            return Err(Rejected(Gate::TimeMismatch));
        }
        if elapsed >= 3600 {
            return Err(Rejected(Gate::Stale));
        }
        // Resolve the pilot period relative to the latest data origin. Its
        // independent overlay must agree modulo 18 s, even across week zero.
        let delta = CONFIRMATION_S + elapsed as f64 / 100.;
        let mut track = &self.data;
        let mut offset = 0.;
        if let (Some(p), Some(overlay)) = (self.pilot.view.origin, self.pilot.view.overlay) {
            let periods = ((p - origin) * 100. / self.fs).round();
            let expected = ((delta * 100.).round() as i64 + periods as i64).rem_euclid(1800);
            let skew = (p - origin) / self.fs - periods / 100.;
            if periods.abs() > 1.
                || expected != i64::from(overlay)
                || skew.abs() > 0.45 / 1_023_000.
            {
                return Err(ComponentMismatch);
            }
            if b.isc_l1cp_s.is_some() {
                track = &self.pilot;
                offset = periods / 100.;
            }
        }
        let v = track.view;
        let dt = (sample as f64 - v.origin.ok_or(NoLock)?) / self.fs;
        if !(0.0..0.0201).contains(&dt) {
            return Err(NoLock);
        }
        let doppler = v.doppler_hz.ok_or(NoLock)?;
        let sow = b.start.sow + delta + offset + dt * (1. + doppler / RF);
        let time = normalize_gps_time(b.start.week, sow).ok_or(Rejected(Gate::TimeMismatch))?;
        b.position(v.key.signal(), time).map_err(Rejected)?;
        let count = if self.config.hatch {
            track.good.min(500)
        } else {
            1
        };
        Ok(Code {
            time,
            key: v.key,
            cn0: v.cn0_db_hz.ok_or(NoLock)?,
            doppler,
            jitter: (track.jitter / count as f64).sqrt() * 1_023_000. / self.fs,
        })
    }

    pub fn snapshot(&self, sample: u64) -> (Observation, Option<Code>) {
        let result = self.code(sample);
        let row = Observation {
            data: self.data.view,
            pilot: self.pilot.view,
            unhealthy: self.broadcast().map(|b| b.unhealthy),
            status: result
                .as_ref()
                .err()
                .copied()
                .unwrap_or(RangeStatus::Rejected(Gate::TimeMismatch)),
            range: None,
            used: false,
        };
        (row, result.ok())
    }
}

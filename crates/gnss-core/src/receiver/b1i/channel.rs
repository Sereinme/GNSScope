use super::{Bdt, Message, Observation, RangeStatus, SignalKey, State, RF};
use crate::{
    nav::b1i::{Broadcast, Decoder},
    receiver::component::{Config, Update},
};
use std::collections::VecDeque;

const WEEK_MS: u64 = 604_800_000;

/// Count complete primary periods since an on-air time mark. Use integer ms
/// to avoid accumulating floating-point offsets over long captures.
#[derive(Default)]
struct Arc {
    count: u64,
    time_ms: Option<u64>,
    bad_time: bool,
    health: Option<(bool, u8)>,
    broadcast: Option<Broadcast>,
    power: f64,
    profile: Option<crate::receiver::component::Profile>,
    delay: Option<f64>,
    origin: f64,
    doppler: f64,
    phase: VecDeque<(f64, f64)>,
    jitter: f64,
}

pub(super) struct Channel {
    pub key: SignalKey,
    fs: f64,
    config: Config,
    nav: Decoder,
    segment: u64,
    state: State,
    arc: Arc,
}

impl Arc {
    fn message(&mut self, msg: &Message) {
        let frame = &msg.frame;
        let offset = frame.confirmation_offset_ms();
        let start = u64::from(frame.start_ms());
        let current = start + offset;
        let known = frame.week().map(|week| u64::from(week) * WEEK_MS + current);
        if self.time_ms.is_some_and(|predicted| {
            predicted % WEEK_MS != current % WEEK_MS || known.is_some_and(|t| t != predicted)
        }) {
            self.broadcast = None;
            self.health = None;
            self.time_ms = None;
            self.bad_time = true;
            return;
        }
        if let Some(t) = known {
            self.time_ms = Some(t);
            self.bad_time = false;
            self.health = frame.health();
            if self.health.is_some_and(|(bad, ura)| bad || ura == 15) {
                self.broadcast = None;
            }
        }
        if let Some(b) = &msg.broadcast {
            let elapsed = if frame.page().is_some() { 27000 } else { 12000 };
            let sent = u64::from(b.sent().week) * WEEK_MS + b.sent().sow as u64 * 1000;
            if self.time_ms == Some(sent + elapsed + offset) {
                self.broadcast = Some(b.clone());
            }
        }
    }
}

impl Channel {
    pub fn new(key: SignalKey, cfg: Config) -> Self {
        Self {
            key,
            fs: f64::from(cfg.sample_rate_hz),
            config: cfg,
            nav: Decoder::new(key, cfg.sample_rate_hz).unwrap(),
            segment: 0,
            state: State::Miss,
            arc: Arc::default(),
        }
    }

    pub fn update(&mut self, row: &Update) -> Option<Message> {
        let msg = self.nav.push(row);
        self.state = row.state;
        if self.segment != row.segment || !matches!(row.state, State::Locked | State::Weak) {
            self.arc = Arc::default();
        }
        self.segment = row.segment;
        if !matches!(row.state, State::Locked | State::Weak) {
            return None;
        }
        let a = &mut self.arc;
        a.count += 1;
        if let Some(t) = &mut a.time_ms {
            *t += 1;
        }
        if let Some(m) = &msg {
            a.message(m);
        }
        if row.state == State::Weak {
            return msg;
        }
        let t = row.tracking.as_ref()?;
        let fs = self.fs;
        let cfg = self.config;
        a.profile = t.profile;
        let phase = t.carrier_cycles - cfg.if_hz * row.sample / fs;
        let residual = row.sample - a.count as f64 * (fs / 1000.) + phase * fs / RF;
        // Carrier smoothing in samples. The unknown constant integer/half
        // cycles cancel inside each arc. Reacquisition resets the average.
        let gain = 1. / (a.count.min(500) as f64);
        let delay = a.delay.get_or_insert(residual);
        *delay += gain * (residual - *delay);
        a.origin = if cfg.hatch {
            row.sample + (*delay - residual)
        } else {
            row.sample
        };
        cfg.tracking.update_power(&mut a.power, t.power, a.count);
        a.jitter += (t.code_error_samples.powi(2) - a.jitter) / (a.count.min(100) as f64);
        a.phase.push_back((row.sample, phase));
        while a
            .phase
            .front()
            .is_some_and(|&(at, _)| row.sample - at > fs * (f64::from(cfg.output_ms + 1) / 1000.))
        {
            a.phase.pop_front();
        }
        a.doppler = match a.phase.front() {
            Some(&(at, cycles)) if cfg.average_doppler && cfg.can_average(row.sample - at) => {
                (phase - cycles) * fs / (row.sample - at)
            }
            _ => row.doppler_hz,
        };
        msg
    }

    pub fn broadcast(&self) -> Option<&Broadcast> {
        self.arc.broadcast.as_ref()
    }

    /// The interval from the latest complete code origin to this sample
    /// is shorter than two primary periods. Extrapolate only inside lock.
    pub fn snapshot(&self, sample: u64) -> (Observation, Option<Bdt>) {
        let a = &self.arc;
        let elapsed = (sample as f64 - a.origin) / self.fs;
        let locked = self.state == State::Locked && (0.0..0.0021).contains(&elapsed);
        let mut row = Observation {
            key: self.key,
            segment: self.segment,
            state: self.state,
            sample: locked.then_some(a.origin),
            profile: a.profile.filter(|_| locked),
            doppler_hz: locked.then_some(a.doppler),
            cn0_db_hz: locked.then(|| 10. * ((a.power - 1.).max(0.001) * 1000.).log10()),
            orbit: self.broadcast().map(Broadcast::orbit),
            sat_h1: a.health.map(|v| v.0),
            ura_index: a.health.map(|v| v.1),
            status: RangeStatus::NoLock,
            range: None,
            used: false,
        };
        let mut tx = None;
        if locked {
            row.status = match (a.time_ms, a.health, self.broadcast()) {
                _ if a.bad_time => RangeStatus::TimeMismatch,
                (None, _, _) => RangeStatus::AwaitingTime,
                (_, Some((true, _)), _) => RangeStatus::Unhealthy,
                (_, Some((_, 15)), _) => RangeStatus::NoAccuracy,
                (Some(t), Some((false, _)), Some(_)) => {
                    let b = Bdt {
                        week: (t / WEEK_MS) as u16,
                        sow: (t % WEEK_MS) as f64 / 1000.,
                    };
                    tx = b.offset(elapsed * (1. + a.doppler / RF));
                    RangeStatus::TimeMismatch
                }
                _ => RangeStatus::AwaitingOrbit,
            };
        }
        (row, tx)
    }

    pub fn jitter_chips(&self) -> f64 {
        let count = if self.config.hatch {
            self.arc.count.clamp(1, 500)
        } else {
            1
        };
        (self.arc.jitter / count as f64).sqrt() * 2_046_000. / self.fs
    }
}

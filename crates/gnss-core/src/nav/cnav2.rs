//! GPS L1CD CNAV-2 (IS-GPS-800). A frame is confirmed by the following
//! 52-symbol time-of-interval word. L1CP never supplies navigation bits.
mod fields;
mod ldpc;

use crate::{
    nav::{Ephemeris, IonoParams},
    pvt::{GpsTime, SatPos},
    receiver::component::{State, Update},
    signal::{SignalId, SignalKey},
};
use std::{collections::VecDeque, sync::LazyLock};

const FRAME: usize = 1800;
const HEADER: usize = 52;
const SYMBOLS: usize = FRAME + HEADER;
const WEEK: f64 = 604800.;
pub(crate) const CONFIRMATION_S: f64 = (SYMBOLS - 1) as f64 * 0.01;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Unhealthy,
    NoAccuracy,
    MissingBias,
    InvalidOrbit,
    TimeMismatch,
    Stale,
}

/// CRC-verified SF2 and SF3 from one L1CD frame. Unhealthy data is retained
/// for diagnostics. The component-specific gate is applied before propagation.
#[derive(Clone, Debug)]
pub struct Broadcast {
    pub key: SignalKey,
    pub start: GpsTime,
    pub toi: u16,
    pub itow: u8,
    pub page: u8,
    pub unhealthy: bool,
    pub ura_ed: i8,
    pub ura_ned0: i8,
    pub integrity: bool,
    pub top_s: u32,
    pub wn_op: u8,
    pub tgd_s: Option<f64>,
    pub isc_l1cd_s: Option<f64>,
    pub isc_l1cp_s: Option<f64>,
    pub iono: Option<IonoParams>,
    elements: Ephemeris,
    a_dot: f64,
    delta_n_dot: f64,
}

pub(crate) fn difference(t: GpsTime, origin: GpsTime) -> f64 {
    (f64::from(t.week) - f64::from(origin.week)) * WEEK + (t.sow - origin.sow)
}

impl Broadcast {
    pub fn toe_s(&self) -> f64 {
        self.elements.toe
    }

    pub fn position(&self, component: SignalId, t: GpsTime) -> Result<SatPos, Gate> {
        if self.unhealthy {
            return Err(Gate::Unhealthy);
        }
        if self.ura_ed == -16 || self.ura_ned0 == -16 {
            return Err(Gate::NoAccuracy);
        }
        let isc = match component {
            SignalId::GpsL1Cd => self.isc_l1cd_s,
            SignalId::GpsL1Cp => self.isc_l1cp_s,
            _ => return Err(Gate::MissingBias),
        }
        .ok_or(Gate::MissingBias)?;
        self.tgd_s.ok_or(Gate::MissingBias)?;
        let toe = self.elements.toe;
        if toe >= WEEK || self.elements.eccentricity > 0.03 {
            return Err(Gate::InvalidOrbit);
        }
        let elapsed = difference(t, self.start);
        let op_weeks = (self.start.week as u8).wrapping_sub(self.wn_op) as i8;
        let op_age = f64::from(op_weeks) * WEEK + self.start.sow - f64::from(self.top_s);
        if !(0.0..WEEK).contains(&t.sow)
            || f64::from(self.top_s) >= WEEK
            || !(0.0..WEEK).contains(&op_age)
        {
            return Err(Gate::TimeMismatch);
        }
        let age = (self.start.sow - toe + WEEK / 2.).rem_euclid(WEEK) - WEEK / 2.;
        if !(-5400.0..5400.0).contains(&age) || !(-5400.0..5400.0).contains(&(age + elapsed)) {
            return Err(Gate::Stale);
        }
        Ok(crate::pvt::satpos::modern_gps_position(
            &self.elements,
            self.a_dot,
            self.delta_n_dot,
            t.sow,
            isc,
        ))
    }
}

#[derive(Debug, Clone)]
pub struct Message {
    pub broadcast: Broadcast,
    pub sample: f64,
    pub segment: u64,
    pub inverted: bool,
    /// SF1 differences, SF2 and SF3 hard decisions changed by LDPC decoding.
    pub corrected: [u16; 3],
    /// A contradictory time mark must not move the common receiver clock.
    pub continuous_time: bool,
}

// Extended 51-symbol BCH sequence. The high bit complements the entire
// sequence, so even two headers can leave a TOI/polarity ambiguity. Check
// both parity matrices, both CRCs and transmitter PRN before resolving it.
fn header(toi: u16) -> u64 {
    let mut reg = (toi as u8).reverse_bits();
    let high = u64::from(toi >> 8);
    let mut word = high;
    for _ in 0..51 {
        word = (word << 1) | (u64::from(reg & 1) ^ high);
        reg = (reg >> 1) | ((((reg & 0x9f).count_ones() & 1) as u8) << 7);
    }
    word
}

static HEADERS: LazyLock<[u64; 400]> = LazyLock::new(|| std::array::from_fn(|i| header(i as u16)));

pub struct Decoder {
    key: SignalKey,
    period: f64,
    samples: VecDeque<(f64, f32)>,
    segment: Option<u64>,
    count: u64,
    mark: Option<(u64, GpsTime, u16)>,
}

impl Decoder {
    pub fn new(key: SignalKey, sample_rate_hz: u32) -> Option<Self> {
        if key.signal() != SignalId::GpsL1Cd || sample_rate_hz < 100 {
            return None;
        }
        Some(Self {
            key,
            period: f64::from(sample_rate_hz) / 100.,
            samples: VecDeque::with_capacity(SYMBOLS),
            segment: None,
            count: 0,
            mark: None,
        })
    }

    fn clear(&mut self) {
        self.samples.clear();
        self.segment = None;
        self.count = 0;
        self.mark = None;
    }

    pub(crate) fn continues(&self, row: &Update) -> bool {
        self.segment == Some(row.segment)
            && self.samples.back().is_some_and(|&(last, _)| {
                (row.sample - last - self.period).abs() <= self.period * 1e-5 + 2.
            })
    }

    /// A weak period without a measured, pilot-aided L1CD symbol is a
    /// zero-LLR erasure. Missing samples or reacquisition discard the window.
    pub fn push(&mut self, row: &Update) -> Option<Message> {
        let Some(t) = row.tracking.filter(|t| {
            matches!(row.state, State::Locked | State::Weak)
                && row.key == self.key
                && row.sample.is_finite()
                && row.sample >= 0.
                && t.soft.is_finite()
                && (row.state == State::Weak || t.soft != 0.)
        }) else {
            self.clear();
            return None;
        };
        if !self.continues(row) {
            self.clear();
        }
        self.segment = Some(row.segment);
        let soft = if row.state == State::Weak && !t.pilot_aided_symbol {
            0.
        } else {
            t.soft.clamp(-100., 100.) as f32
        };
        if self.samples.len() == SYMBOLS {
            self.samples.pop_front();
        }
        self.samples.push_back((row.sample, soft));
        self.count += 1;
        if self.samples.len() != SYMBOLS {
            return None;
        }
        let word = |offset: usize| {
            (0..HEADER).fold((0u64, 0u64), |(v, erased), i| {
                let x = self.samples[offset + i].1;
                (
                    (v << 1) | u64::from(x < 0.),
                    (erased << 1) | u64::from(x == 0.),
                )
            })
        };
        let (a, ea) = word(0usize);
        let (b, eb) = word(FRAME);
        let mask = (1u64 << HEADER) - 1;
        let predicted = self.mark.and_then(|(at, _, toi)| {
            (self.count - at == FRAME as u64).then_some((usize::from(toi) + 1) % HEADERS.len())
        });
        for (toi, &h) in HEADERS.iter().enumerate() {
            let distance = (a ^ h).count_ones();
            if (5..=47).contains(&distance) {
                continue;
            }
            let inverted = distance > 26;
            let flip = if inverted { mask } else { 0 };
            let errors = ((a ^ h ^ flip) | ea).count_ones();
            let next = ((b ^ HEADERS[(toi + 1) % HEADERS.len()] ^ flip) | eb).count_ones();
            // At an independently established boundary only, allow one of
            // the two headers to spend its two-error budget on known erasures.
            // A wrong sign costs two, an absent sign one. Acquisition and
            // recovery after any gap still require both original checks.
            if errors.max(next) > 2
                && (predicted != Some(toi)
                    || errors.min(next) > 2
                    || 2 * errors - ea.count_ones() > 4
                    || 2 * next - eb.count_ones() > 4)
            {
                continue;
            }
            let coded = std::array::from_fn(|i| {
                let x = self.samples[HEADER + (i % 46) * 38 + i / 46].1;
                if inverted {
                    -x
                } else {
                    x
                }
            });
            let Some((sf2, sf3, [c2, c3])) = ldpc::decode(&coded) else {
                continue;
            };
            let Some(broadcast) = fields::decode(self.key, toi as u16, &sf2, &sf3) else {
                continue;
            };
            let continuous_time = self.mark.is_none_or(|(at, t, _)| {
                (difference(broadcast.start, t) - (self.count - at) as f64 / 100.).abs() < 0.0001
            });
            self.mark = Some((self.count, broadcast.start, broadcast.toi));
            return Some(Message {
                broadcast,
                sample: self.samples[0].0,
                segment: row.segment,
                inverted,
                corrected: [errors as u16, c2, c3],
                continuous_time,
            });
        }
        None
    }
}

#[cfg(test)]
pub(crate) mod tests;

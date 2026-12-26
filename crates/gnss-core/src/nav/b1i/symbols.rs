use super::{Broadcast, Message, Subframe, PREAMBLE};
use crate::{
    receiver::component::{State, Update},
    signal::{SignalFamily, SignalKey},
};
use std::collections::VecDeque;

#[derive(Default)]
struct Symbols {
    sum: f64,
    first: f64,
    count: usize,
    votes: usize,
    bits: VecDeque<(f64, u8)>,
}

impl Symbols {
    fn push(
        &mut self,
        sample: f64,
        sign: f64,
        index: usize,
        span: usize,
        key: SignalKey,
    ) -> Option<(f64, bool, Subframe)> {
        if index != self.count {
            *self = Self::default();
            if index != 0 {
                return None;
            }
        }
        if index == 0 {
            self.first = sample;
        }
        // A wrong D2 lane integrates adjacent bits. Even a strong signal can
        // mimic the preamble there when the two amplitudes are unequal.
        if span == 2 && index == 1 && self.sum * sign < 0. {
            self.bits.clear();
            self.count = 0;
            self.sum = 0.;
            self.votes = 0;
            return None;
        }
        self.count += 1;
        self.sum += sign;
        self.votes += usize::from(sign != 0.);
        if self.count != span {
            return None;
        }
        self.count = 0;
        let sum = std::mem::take(&mut self.sum);
        let votes = std::mem::take(&mut self.votes);
        if sum == 0. || votes < if span == 20 { 16 } else { 1 } {
            self.bits.clear();
            return None;
        }
        self.bits.push_back((self.first, u8::from(sum < 0.)));
        if self.bits.len() < super::CONFIRMED_BITS {
            return None;
        }
        let first = self.bits[0].0;
        let preamble =
            |at: usize| (0..11).fold(0, |acc, j| (acc << 1) | u16::from(self.bits[at + j].1));
        let head = preamble(0);
        let candidate = if (head == PREAMBLE || head == PREAMBLE ^ 0x7ff) && preamble(300) == head {
            Subframe::decode(key, std::array::from_fn(|i| self.bits[i].1))
        } else {
            None
        };
        self.bits.pop_front();
        candidate.map(|frame| (first, head != PREAMBLE, frame))
    }
}

/// Consumes every component update, including misses and weak samples. Reset
/// partial words, symbol alignment and page sets at every discontinuity.
pub struct Decoder {
    key: SignalKey,
    period: f64,
    last: Option<(u64, f64)>,
    parity: usize,
    lanes: [Symbols; 2],
    pages: Vec<Subframe>,
    previous: Option<(f64, bool, u32)>,
}

impl Decoder {
    pub fn new(key: SignalKey, sample_rate_hz: u32) -> Option<Self> {
        if key.signal().spec().family != SignalFamily::B1I || sample_rate_hz < 1000 {
            return None;
        }
        Some(Self {
            key,
            period: f64::from(sample_rate_hz) / 1000.,
            last: None,
            parity: 0,
            lanes: Default::default(),
            pages: vec![],
            previous: None,
        })
    }

    fn clear(&mut self) {
        self.lanes = Default::default();
        self.last = None;
        self.pages.clear();
        self.previous = None;
        self.parity = 0;
    }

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
        if self.last.is_some_and(|(segment, sample)| {
            segment != row.segment || (row.sample - sample - self.period).abs() > 2.
        }) {
            self.clear();
        }
        self.last = Some((row.segment, row.sample));
        let sign = if row.state == State::Weak { 0. } else { t.soft };
        let (sample, inverted, frame) = if let Some(nh) = self.key.secondary_code() {
            let Some(i) = t.secondary_index.map(usize::from).filter(|&i| i < nh.len()) else {
                self.clear();
                return None;
            };
            self.lanes[0].push(row.sample, sign * f64::from(nh[i]), i, 20, self.key)?
        } else {
            // Test both possible D2 bit boundaries. A valid pair of preambles
            // and the complete BCH checks select a lane. Never mix the lanes.
            let i = self.parity;
            self.parity ^= 1;
            let a = self.lanes[0].push(row.sample, sign, i, 2, self.key);
            let b = self.lanes[1].push(row.sample, sign, 1 - i, 2, self.key);
            a.or(b)?
        };
        let step = if frame.d2() { 600 } else { 6000 };
        if let Some((prior, polarity, start_ms)) = self.previous {
            let elapsed = (sample - prior) / self.period;
            if elapsed < f64::from(step) * 0.5 {
                return None;
            }
            if (elapsed - f64::from(step)).abs() > 0.1
                || polarity != inverted
                || (start_ms + step) % (super::WEEK * 1000) != frame.start_ms()
            {
                self.pages.clear();
            }
        }
        self.previous = Some((sample, inverted, frame.start_ms()));
        let mut broadcast = None;
        if let Some(number) = frame
            .page()
            .or_else(|| (!frame.d2() && frame.id() <= 3).then(|| frame.id()))
        {
            if number == 1 || usize::from(number) != self.pages.len() + 1 {
                self.pages.clear();
            }
            if usize::from(number) == self.pages.len() + 1 {
                self.pages.push(frame.clone());
            }
            if self.pages.len() == if frame.d2() { 10 } else { 3 } {
                broadcast = Broadcast::from_frames(&self.pages);
                self.pages.clear();
            }
        }
        Some(Message {
            frame,
            sample,
            segment: row.segment,
            inverted,
            broadcast,
        })
    }
}

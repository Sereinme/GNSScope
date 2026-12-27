//! BeiDou B1I navigation, BDS-SIS-ICD-B1I 3.0 §5. D1 and D2 carry different
//! time scales within a frame, but both broadcast seconds of the BDT week.
mod orbit;
mod rinex;
mod symbols;
pub use orbit::{Broadcast, Orbit};
pub use rinex::{
    load_optional_rinex_catalog, parse_rinex_catalog, select_rinex_ephemeris, RinexCatalog,
    RinexEphemeris, RinexFallback,
};
pub use symbols::Decoder;

use crate::{
    pvt::{normalize_gps_time, GpsTime},
    signal::{SignalFamily, SignalId, SignalKey},
};

const WEEK: u32 = 604_800;
const PREAMBLE: u16 = 0x712;
const CONFIRMED_BITS: usize = 300 + 11;

/// BDT, with a full week since 2006-01-01 and normalized seconds of week.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bdt {
    pub week: u16,
    pub sow: f64,
}

impl Bdt {
    pub fn valid(self) -> bool {
        (0.0..f64::from(WEEK)).contains(&self.sow)
    }

    pub fn gps(self) -> Option<GpsTime> {
        if !self.valid() {
            return None;
        }
        normalize_gps_time(self.week.checked_add(1356)?, self.sow + 14.)
    }

    pub fn offset(self, seconds: f64) -> Option<Self> {
        if !self.valid() || seconds.abs() > f64::from(WEEK) {
            return None;
        }
        let t = normalize_gps_time(self.week, self.sow + seconds)?;
        Some(Self {
            week: t.week,
            sow: t.sow,
        })
    }

    pub fn difference(self, other: Self) -> f64 {
        (f64::from(self.week) - f64::from(other.week)) * f64::from(WEEK) + (self.sow - other.sow)
    }
}

/// Corrected, deinterleaved subframe. Fields retain the ICD's transmitted bit
/// numbers, including parity. No navigation state is shared between satellites.
#[derive(Clone, Debug)]
pub struct Subframe {
    key: SignalKey,
    bits: [u8; 300],
    pub corrected: u8,
}

// BCH(15,11), g(x) = x^4 + x + 1. A nonzero syndrome locates a single
// error. Multiple errors in one block are not in general detectable.
fn syndrome(word: &[u8; 15]) -> u8 {
    word.iter()
        .fold(0, |r, &b| (r << 1 | b) ^ if r & 8 != 0 { 0x13 } else { 0 })
}

fn correct(word: &mut [u8; 15]) -> u8 {
    let s = syndrome(word);
    if s == 0 {
        return 0;
    }
    let mut power = 1;
    for b in word.iter_mut().rev() {
        if power == s {
            *b ^= 1;
            return 1;
        }
        power = (power << 1) ^ if power & 8 != 0 { 0x13 } else { 0 };
    }
    unreachable!("all nonzero syndromes have a single-bit leader")
}

impl Subframe {
    /// One bit per byte in transmission order. Resolve either carrier polarity.
    pub fn decode(key: SignalKey, mut raw: [u8; 300]) -> Option<Self> {
        if key.signal().spec().family != SignalFamily::B1I || raw.iter().any(|&v| v > 1) {
            return None;
        }
        let inverted = raw[0] ^ 1;
        raw.iter_mut().for_each(|b| *b ^= inverted);
        if raw[..11].iter().fold(0u16, |n, &b| n << 1 | u16::from(b)) != PREAMBLE {
            return None;
        }
        let mut corrected = correct((&mut raw[15..30]).try_into().unwrap());
        for word in raw[30..].as_chunks_mut::<30>().0 {
            let lanes: [[u8; 15]; 2] =
                std::array::from_fn(|lane| std::array::from_fn(|i| word[2 * i + lane]));
            for (j, mut lane) in lanes.into_iter().enumerate() {
                corrected += correct(&mut lane);
                word[11 * j..11 * j + 11].copy_from_slice(&lane[..11]);
                word[22 + j * 4..26 + j * 4].copy_from_slice(&lane[11..]);
            }
        }
        let frame = Self {
            key,
            bits: raw,
            corrected,
        };
        let id = frame.id();
        let sow = frame.sow();
        // Bound the correction burden, and validate the uncoded preamble and
        // recovered frame clock separately. BCH alone cannot reject noise.
        if corrected > 4 || !(1..=5).contains(&id) || sow >= WEEK {
            return None;
        }
        if frame.d2() {
            if !sow.is_multiple_of(3)
                || frame
                    .page()
                    .is_some_and(|p| u32::from(p) != sow / 3 % 10 + 1)
            {
                return None;
            }
        } else if sow % 30 != 6 * u32::from(id - 1) {
            return None;
        }
        Some(frame)
    }

    pub fn key(&self) -> SignalKey {
        self.key
    }
    pub fn id(&self) -> u8 {
        self.u(15, 3) as u8
    }
    /// D2 SOW is common to all five 600 ms subframes of a three-second frame.
    pub fn sow(&self) -> u32 {
        self.u(18, 20) as u32
    }
    pub fn start_ms(&self) -> u32 {
        self.sow() * 1000
            + if self.d2() {
                u32::from(self.id() - 1) * 600
            } else {
                0
            }
    }
    /// Milliseconds from the subframe start to the last primary-code origin
    /// of the confirming preamble in the following subframe.
    pub(crate) fn confirmation_offset_ms(&self) -> u64 {
        CONFIRMED_BITS as u64 * u64::from(self.key.signal().spec().symbol_ms) - 1
    }
    pub fn page(&self) -> Option<u8> {
        (self.d2() && self.id() == 1).then(|| self.u(42, 4) as u8)
    }
    /// Latest health and accuracy must take effect before a new orbit is complete.
    pub fn health(&self) -> Option<(bool, u8)> {
        if self.id() != 1 || self.d2() && self.page() != Some(1) {
            return None;
        }
        Some(if self.d2() {
            (self.u(46, 1) != 0, self.u(60, 4) as u8)
        } else {
            (self.u(42, 1) != 0, self.u(48, 4) as u8)
        })
    }

    pub fn week(&self) -> Option<u16> {
        self.health()
            .map(|_| self.u(if self.d2() { 64 } else { 60 }, 13) as u16)
    }
    fn d2(&self) -> bool {
        self.key.signal() == SignalId::BdsB1ID2
    }

    // Zero-based position in the deinterleaved frame. Skip each word's
    // check bits automatically when a field crosses a word boundary.
    fn u(&self, mut start: usize, width: usize) -> u64 {
        let mut value = 0;
        for _ in 0..width {
            if start == 26 {
                start = 30;
            }
            if start >= 30 && start % 30 == 22 {
                start += 8;
            }
            value = (value << 1) | u64::from(self.bits[start]);
            start += 1;
        }
        value
    }
}

/// First primary-code origin of this subframe, scoped to a continuous arc.
#[derive(Debug, Clone)]
pub struct Message {
    pub frame: Subframe,
    pub sample: f64,
    pub segment: u64,
    pub inverted: bool,
    /// Present only upon collecting a complete coherent ephemeris.
    pub broadcast: Option<Broadcast>,
}

#[cfg(test)]
mod tests;

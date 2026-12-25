//! Continuous GPS CNAV decoding (IS-GPS-200N §30 and IS-GPS-705J §20).
//!
//! Feed consecutive 20 ms CM or 10 ms I5 prompts, including erasures. A frame's time
//! belongs to the next message, so its own start is 12 or 6 s earlier modulo
//! the GPS week. A lost frame does not change this symbol-to-time mapping.
//! Start a new decoder on a gap, reacquisition, or change of satellite.
use super::ephemeris::{Ephemeris, IonoParams};
mod pages;
mod viterbi;

const WEEK: u32 = 604_800;
const SYMBOLS: u64 = 600;

/// Health gate for one continuous I5 decoder. The two opt-in modes are
/// for offline research only. Neither changes the transmitted MT10 bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum L5HealthPolicy {
    #[default]
    Strict,
    Research,
    L1Reference,
}

impl L5HealthPolicy {
    /// `true` means healthy. Both flags come from the same satellite's MT10.
    /// Older strict archives contain only the L5 flag.
    pub fn admits(self, l5: Option<bool>, l1: Option<bool>) -> bool {
        match self {
            Self::Strict => l5 == Some(true),
            Self::Research => l5.is_some(),
            Self::L1Reference => l5.is_some() && l1 == Some(true),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Link {
    #[default]
    L2Cm,
    L5I,
}
impl Link {
    pub fn seconds(self) -> u32 {
        if self == Self::L5I {
            6
        } else {
            12
        }
    }
    fn rate(self) -> u64 {
        SYMBOLS / u64::from(self.seconds())
    }
}

/// A validated CNAV message, including the CRC, one bit per byte, MSB first.
#[derive(Clone, Debug)]
pub struct Frame {
    pub prn: u8,
    pub message_type: u8,
    /// Absolute sample at the beginning of the first coded CM or I5 symbol.
    pub start_sample: f64,
    /// GPS seconds of week at the beginning of the next message.
    pub next_tow_s: u32,
    pub bits: [u8; 300],
}

impl Frame {
    /// Raw health flags for L5 and L1 respectively (one-based bits 54 and 52).
    pub fn mt10_health(&self) -> Option<(bool, bool)> {
        (self.message_type == 10).then(|| (self.bits[53] == 0, self.bits[51] == 0))
    }
}

/// Validated orbit, clock and L2C corrections from the same satellite.
#[derive(Clone, Debug)]
pub struct CnavEphemeris {
    /// SI units, with the original broadcast TGD in seconds. For single
    /// frequency L2C add `-eph.tgd + isc_l2c` to the SV clock correction.
    /// `week_number` and `tow` refer to MT10 (13-bit week and six-second
    /// counts at message start). `sv_accuracy` holds the raw five bits of
    /// signed URA_ED. The LNAV-only IODE and IODC fields are zero.
    pub eph: Ephemeris,
    /// Semi-major axis rate in m/s.
    pub a_dot: f64,
    /// Mean motion difference rate in rad/s².
    pub delta_n_dot: f64,
    /// Broadcast L2C inter-signal correction in seconds.
    pub isc_l2c: f64,
    /// MT30 ISCs in seconds. The all-zero value with only the MSB set denotes no data.
    pub isc_l5i: Option<f64>,
    pub isc_l5q: Option<f64>,
    /// Broadcast Klobuchar coefficients, before frequency scaling.
    pub iono: IonoParams,
}

/// One continuous channel. Construct a fresh decoder after reacquisition.
#[derive(Clone, Debug)]
pub struct Decoder {
    link: Link,
    l5_policy: L5HealthPolicy,
    prn: u8,
    count: u64,
    previous: Option<(f64, f64)>,
    phases: [viterbi::Trellis; 2],
    anchor: Option<(u64, u32)>,
    pages: pages::Pages,
}

impl Decoder {
    /// Start with unknown encoder state, symbol pairing and carrier polarity.
    pub fn new(prn: u8) -> Self {
        Self::for_link(prn, Link::L2Cm)
    }
    pub fn for_link(prn: u8, link: Link) -> Self {
        Self::start(prn, link, L5HealthPolicy::Strict)
    }
    /// Select the policy at channel creation, never on an existing page set.
    pub fn for_l5(prn: u8, policy: L5HealthPolicy) -> Self {
        Self::start(prn, Link::L5I, policy)
    }
    fn start(prn: u8, link: Link, l5_policy: L5HealthPolicy) -> Self {
        Self {
            link,
            l5_policy,
            prn,
            count: 0,
            previous: None,
            phases: std::array::from_fn(|_| Default::default()),
            anchor: None,
            pages: Default::default(),
        }
    }
    /// Push one signed soft symbol of either polarity at the link cadence.
    /// `sample` is the absolute sample at the beginning of that symbol.
    /// Zero denotes an erasure. A frame is emitted on its last coded symbol.
    pub fn push(&mut self, sample: f64, soft: f64) -> Option<Frame> {
        if !sample.is_finite()
            || sample < 0.0
            || self.previous.is_some_and(|(s, _)| sample <= s)
            || (self.link == Link::L5I && !soft.is_finite())
        {
            *self = Self::start(self.prn, self.link, self.l5_policy);
            return None;
        }
        let soft = if soft.is_finite() {
            soft.clamp(-1e300, 1e300)
        } else {
            0.0
        };
        self.count += 1;
        let (first, a) = self.previous.replace((sample, soft))?;
        let phase = &mut self.phases[(self.count % 2) as usize];
        phase.advance(first, a, soft);
        // A continuous channel can lose whole messages to CRC failures. Keep
        // counting CM symbols, including those missing messages, across Sunday.
        if let Some((at, _)) = self.anchor {
            if !(self.count - at).is_multiple_of(SYMBOLS) {
                return None;
            }
        }
        let (start_sample, bits) = phase.message()?;
        let r = pages::Fields(&bits);
        if !(1..=32).contains(&self.prn) || r.u(9, 6) != u64::from(self.prn) {
            self.pages.invalidate();
            return None;
        }
        let next_tow_s = r.u(21, 17) as u32 * 6;
        let message_type = r.u(15, 6) as u8;
        if next_tow_s >= WEEK
            || !next_tow_s.is_multiple_of(self.link.seconds())
            || r.u(38, 1) != 0
            || self.anchor.is_some_and(|(at, t)| {
                (self.link == Link::L5I && !(self.count - at).is_multiple_of(SYMBOLS))
                    || (u64::from(t) + (self.count - at) / self.link.rate()) % u64::from(WEEK)
                        != u64::from(next_tow_s)
            })
        {
            self.pages.invalidate();
            if self.link == Link::L5I {
                self.anchor = None;
            }
            return None;
        }
        let frame = Frame {
            prn: self.prn,
            message_type,
            start_sample,
            next_tow_s,
            bits,
        };
        if !self
            .pages
            .accept(&frame, self.count, self.link, self.l5_policy)
        {
            self.pages.invalidate();
            // Preserve CRC-valid I5 broadcasts for diagnostics even when their
            // CEI is unusable. No orbit can be assembled from rejected pages.
            if self.link == Link::L2Cm {
                return None;
            }
        }
        self.anchor = Some((self.count, next_tow_s));
        Some(frame)
    }
    /// Current self-contained CNAV solution. Require matching MT10, MT11
    /// and MT30–37 within four message intervals and MT30 corrections within
    /// 24 intervals. An interval is 6 seconds on I5 and 12 seconds on L2 CM.
    pub fn ephemeris(&self) -> Option<CnavEphemeris> {
        self.pages.solution(self.count, self.link)
    }
}

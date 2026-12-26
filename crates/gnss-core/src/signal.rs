//! Signal identity, nominal timing and per-channel replica phase.

use crate::{acquisition, pvt, receiver};
mod codes;
pub use codes::Replica;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Constellation {
    Gps,
    BeiDou,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct SatelliteId {
    pub constellation: Constellation,
    pub prn: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum SignalFamily {
    L1Ca,
    L2C,
    L5,
    L1C,
    B1I,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum Component {
    Ca,
    Cm,
    I5,
    Q5,
    L1Cd,
    L1Cp,
    B1I,
}

/// Only valid constellation, signal and component combinations have IDs.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum SignalId {
    GpsL1Ca,
    GpsL2Cm,
    GpsL5I,
    GpsL5Q,
    GpsL1Cd,
    GpsL1Cp,
    BdsB1ID1,
    BdsB1ID2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SignalSpec {
    pub constellation: Constellation,
    pub family: SignalFamily,
    pub component: Component,
    pub carrier_hz: u64,
    /// Component chips per second, excluding slots occupied by other components.
    pub code_rate_hz: u32,
    pub code_length: u32,
    pub period_ms: u32,
    /// Fixed secondary codes only. Use `SignalKey::secondary_code` for L1CO.
    pub secondary_code: Option<&'static [i8]>,
    /// Default coherent integration window.
    pub integration_ms: u32,
    /// Transmitted symbol duration, including the effect of channel coding.
    pub symbol_ms: u32,
}

impl SignalId {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GpsL1Ca => "GPS-L1CA",
            Self::GpsL2Cm => "GPS-L2CM",
            Self::GpsL5I => "GPS-L5I",
            Self::GpsL5Q => "GPS-L5Q",
            Self::GpsL1Cd => "GPS-L1CD",
            Self::GpsL1Cp => "GPS-L1CP",
            Self::BdsB1ID1 => "BDS-B1I-D1",
            Self::BdsB1ID2 => "BDS-B1I-D2",
        }
    }

    pub const fn spec(self) -> SignalSpec {
        match self {
            Self::GpsL1Cd | Self::GpsL1Cp => SignalSpec {
                constellation: Constellation::Gps,
                family: SignalFamily::L1C,
                component: if matches!(self, Self::GpsL1Cp) {
                    Component::L1Cp
                } else {
                    Component::L1Cd
                },
                carrier_hz: 1_575_420_000,
                code_rate_hz: 1_023_000,
                code_length: 10_230,
                period_ms: 10,
                secondary_code: None,
                integration_ms: 10,
                symbol_ms: 10, // CNAV-2 symbol or a single L1CO chip.
            },
            Self::BdsB1ID1 | Self::BdsB1ID2 => {
                let d1 = matches!(self, Self::BdsB1ID1);
                SignalSpec {
                    constellation: Constellation::BeiDou,
                    family: SignalFamily::B1I,
                    component: Component::B1I,
                    carrier_hz: 1_561_098_000,
                    code_rate_hz: 2_046_000,
                    code_length: 2_046,
                    period_ms: 1,
                    secondary_code: if d1 { Some(&crate::l5::NH20) } else { None },
                    integration_ms: 1,
                    symbol_ms: if d1 { 20 } else { 2 },
                }
            }
            Self::GpsL5I | Self::GpsL5Q => {
                let pilot = matches!(self, Self::GpsL5Q);
                SignalSpec {
                    constellation: Constellation::Gps,
                    family: SignalFamily::L5,
                    component: if pilot { Component::Q5 } else { Component::I5 },
                    carrier_hz: 1_176_450_000,
                    code_rate_hz: 10_230_000,
                    code_length: 10_230,
                    period_ms: 1,
                    secondary_code: Some(if pilot {
                        &crate::l5::NH20
                    } else {
                        &crate::l5::NH10
                    }),
                    integration_ms: 1,
                    symbol_ms: if pilot { 20 } else { 10 },
                }
            }
            Self::GpsL1Ca => SignalSpec {
                constellation: Constellation::Gps,
                family: SignalFamily::L1Ca,
                component: Component::Ca,
                carrier_hz: 1_575_420_000,
                code_rate_hz: 1_023_000,
                code_length: 1023,
                period_ms: 1,
                secondary_code: None,
                integration_ms: 1,
                symbol_ms: 20,
            },
            Self::GpsL2Cm => SignalSpec {
                constellation: Constellation::Gps,
                family: SignalFamily::L2C,
                component: Component::Cm,
                carrier_hz: 1_227_600_000,
                code_rate_hz: 511_500,
                code_length: 10_230,
                period_ms: 20,
                secondary_code: None,
                integration_ms: 20,
                symbol_ms: 20,
            },
        }
    }
}

/// A channel key within one recording. GPS G01..G32 and BeiDou C01..C63.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct SignalKey {
    signal: SignalId,
    prn: u8,
}

impl SignalKey {
    pub const fn new(signal: SignalId, prn: u8) -> Option<Self> {
        match signal {
            SignalId::BdsB1ID1 if !matches!(prn, 6..=58) => None,
            SignalId::BdsB1ID2 if !matches!(prn, 1..=5 | 59..=63) => None,
            SignalId::BdsB1ID1 | SignalId::BdsB1ID2 => Some(Self { signal, prn }),
            _ if prn == 0 || prn > 32 => None,
            _ => Some(Self { signal, prn }),
        }
    }

    /// Nominal B1I assignment by PRN. This does not establish navigation sync.
    pub const fn b1i(prn: u8) -> Option<Self> {
        Self::new(
            if matches!(prn, 6..=58) {
                SignalId::BdsB1ID1
            } else {
                SignalId::BdsB1ID2
            },
            prn,
        )
    }

    /// One sign per primary period. The pilot overlay is satellite specific.
    pub fn secondary_code(self) -> Option<&'static [i8]> {
        if self.signal == SignalId::GpsL1Cp {
            Some(codes::overlay(usize::from(self.prn - 1)))
        } else {
            self.signal.spec().secondary_code
        }
    }

    pub const fn signal(self) -> SignalId {
        self.signal
    }

    pub const fn prn(self) -> u8 {
        self.prn
    }

    pub const fn satellite(self) -> SatelliteId {
        SatelliteId {
            constellation: self.signal.spec().constellation,
            prn: self.prn,
        }
    }
}

/// Borrow the identity of a single record from the existing L1 C/A pipeline.
pub trait L1CaIdentity {
    fn signal_key(&self) -> Option<SignalKey>;
}

macro_rules! l1_ca_records {
    ($($record:ty),+ $(,)?) => {$(
        impl L1CaIdentity for $record {
            fn signal_key(&self) -> Option<SignalKey> {
                SignalKey::new(SignalId::GpsL1Ca, self.prn)
            }
        }
    )+};
}

l1_ca_records!(
    acquisition::AcquisitionResult,
    receiver::ReceiverChannelSnapshot,
    receiver::StreamingTrackingUpdate,
    receiver::StreamingBitSyncUpdate,
    receiver::StreamingNavSymbol,
    receiver::StreamingNavDecode,
    pvt::TrackingChannelSnapshot<'_>,
    pvt::TrackingObservation,
    pvt::TrackingTimestampObservation<'_>,
    pvt::TowHistoryObservation<'_>,
    pvt::Pseudorange,
    pvt::DopplerVelocityObservation,
    pvt::PvtSatelliteOutput,
);

/// Preserve event row order. For PVT, visit the selected output's satellites.
/// An invalid PRN rejects the whole batch instead of shifting row indices.
pub fn l1_ca_event_keys(event: &receiver::StreamingPvtEvent) -> Option<Vec<SignalKey>> {
    use receiver::StreamingPvtEvent::*;
    match event {
        AcquisitionScanPlanned(scan) => scan
            .plan
            .prns
            .iter()
            .map(|&prn| SignalKey::new(SignalId::GpsL1Ca, prn))
            .collect(),
        AcquisitionScanCompleted(scan) => {
            scan.results.iter().map(L1CaIdentity::signal_key).collect()
        }
        TrackingBatch(rows) => rows.iter().map(L1CaIdentity::signal_key).collect(),
        BitSyncUpdated(row) => Some(vec![row.signal_key()?]),
        NavSymbolReady(row) => Some(vec![row.signal_key()?]),
        NavSubframeDecoded(row) => Some(vec![row.signal_key()?]),
        PvtOutput(epoch) => epoch
            .satellites
            .iter()
            .map(L1CaIdentity::signal_key)
            .collect(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClockError {
    ZeroSampleRate,
    InvalidCodeRate,
    Discontinuous { expected: u64, received: u64 },
    SampleOverflow,
}

/// Nominal cadence from file sample zero. A boundary at fractional sample t
/// belongs to the first sample >= t. No navigation synchronization is implied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Cadence {
    pub completed: u128,
    /// Elapsed fraction of the current interval is remainder / denominator.
    pub remainder: u64,
    pub denominator: u64,
}

impl Cadence {
    fn at(sample: u64, fs: u32, ms: u32) -> Self {
        let ticks = u128::from(sample) * 1000;
        let denominator = u64::from(fs) * u64::from(ms);
        Self {
            completed: ticks / u128::from(denominator),
            remainder: (ticks % u128::from(denominator)) as u64,
            denominator,
        }
    }

    /// Split a read chunk here to apply a loop update at the next boundary.
    pub fn samples_to_boundary(self) -> u64 {
        (self.denominator - self.remainder).div_ceil(1000)
    }
}

const MICRO: i128 = 1_000_000;

/// Per-channel state at the next unconsumed absolute IQ sample. NCO rates
/// use microhertz and phase numerators use a common denominator of fs * 10^6.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SignalClock {
    key: SignalKey,
    fs: u32,
    sample: u64,
    code_rate_uhz: i64,
    carrier_uhz: i64,
    code_phase: i128,
    carrier_phase: i128,
}

impl SignalClock {
    /// Start with nominal code rate and signed baseband carrier frequency.
    /// Both replicas have zero phase at file sample zero.
    pub fn new(key: SignalKey, fs: u32, sample: u64, carrier_uhz: i64) -> Result<Self, ClockError> {
        if fs == 0 {
            return Err(ClockError::ZeroSampleRate);
        }
        let mut clock = Self {
            key,
            fs,
            sample: 0,
            code_rate_uhz: i64::from(key.signal().spec().code_rate_hz) * 1_000_000,
            carrier_uhz,
            code_phase: 0,
            carrier_phase: 0,
        };
        clock.advance(0, sample)?;
        Ok(clock)
    }

    pub fn key(&self) -> SignalKey {
        self.key
    }

    pub fn sample_index(&self) -> u64 {
        self.sample
    }

    pub fn integration(&self) -> Cadence {
        Cadence::at(
            self.sample,
            self.fs,
            self.key.signal().spec().integration_ms,
        )
    }

    pub fn code_period(&self) -> Cadence {
        Cadence::at(self.sample, self.fs, self.key.signal().spec().period_ms)
    }

    pub fn symbol(&self) -> Cadence {
        Cadence::at(self.sample, self.fs, self.key.signal().spec().symbol_ms)
    }

    fn scale(&self) -> i128 {
        i128::from(self.fs) * MICRO
    }

    fn code_modulus(&self) -> i128 {
        self.scale() * i128::from(self.key.signal().spec().code_length)
    }

    pub fn code_phase_chips(&self) -> f64 {
        self.code_phase as f64 / self.scale() as f64
    }

    pub fn carrier_phase_cycles(&self) -> f64 {
        self.carrier_phase as f64 / self.scale() as f64
    }

    /// Align replicas at the current sample, e.g. after acquisition.
    pub fn set_phase(&mut self, microchips: i64, microcycles: i64) {
        let fs = i128::from(self.fs);
        self.code_phase = (i128::from(microchips) * fs).rem_euclid(self.code_modulus());
        self.carrier_phase = (i128::from(microcycles) * fs).rem_euclid(self.scale());
    }

    /// Change the absolute code rate and signed carrier rate without a phase jump.
    pub fn retune(&mut self, code_rate_uhz: i64, carrier_uhz: i64) -> Result<(), ClockError> {
        if code_rate_uhz <= 0 {
            return Err(ClockError::InvalidCodeRate);
        }
        self.code_rate_uhz = code_rate_uhz;
        self.carrier_uhz = carrier_uhz;
        Ok(())
    }

    /// Consume [start, start + count). Rejected chunks leave the clock intact.
    pub fn advance(&mut self, start: u64, count: u64) -> Result<(), ClockError> {
        if start != self.sample {
            return Err(ClockError::Discontinuous {
                expected: self.sample,
                received: start,
            });
        }
        let end = start.checked_add(count).ok_or(ClockError::SampleOverflow)?;
        // i64 * u64 fits i128. Reduce before adding the previous phase.
        let step = |phase: i128, rate: i64, modulus: i128| {
            let delta = (i128::from(rate) * i128::from(count)).rem_euclid(modulus);
            (phase + delta) % modulus
        };
        self.code_phase = step(self.code_phase, self.code_rate_uhz, self.code_modulus());
        self.carrier_phase = step(self.carrier_phase, self.carrier_uhz, self.scale());
        self.sample = end;
        Ok(())
    }
}

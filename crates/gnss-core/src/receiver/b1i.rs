//! Standalone BeiDou B1I. The clock, ephemeris and observations come from
//! one IQ stream. All receiver and satellite times here are in BDT.
mod channel;
mod position;

use super::component::{self, State, Summary};
use crate::{
    nav::b1i::{Bdt, Message, Orbit},
    pvt::{PvtSolution, SatPos, VelocitySolution},
    signal::{SignalFamily, SignalKey},
};
use std::{
    io::{self, Read},
    sync::atomic::AtomicBool,
};

const RF: f64 = 1_561_098_000.;
const C: f64 = 299_792_458.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeStatus {
    NoLock,
    AwaitingTime,
    AwaitingOrbit,
    Unhealthy,
    NoAccuracy,
    TimeMismatch,
    Stale,
    Available,
}

#[derive(Debug, Clone, Copy)]
pub struct Range {
    /// System transmission time after removal of the B1I satellite clock.
    pub transmit: Bdt,
    pub satellite: SatPos,
    /// Uncorrected code measurement, including receiver and satellite clocks.
    pub pseudorange_m: f64,
}

#[derive(Debug, Clone)]
pub struct Observation {
    pub key: SignalKey,
    pub segment: u64,
    pub state: State,
    pub sample: Option<f64>,
    pub cn0_db_hz: Option<f64>,
    pub doppler_hz: Option<f64>,
    pub sat_h1: Option<bool>,
    pub ura_index: Option<u8>,
    pub orbit: Option<Orbit>,
    pub status: RangeStatus,
    pub range: Option<Range>,
    pub used: bool,
}

#[derive(Debug, Clone)]
pub struct Epoch {
    /// Exclusive end of the input used, in complex samples.
    pub sample: u64,
    /// Common reading of the receiver clock, before subtracting clock bias.
    pub receiver_time: Option<Bdt>,
    /// Estimated system receive time. Unavailable until a fix is accepted.
    pub system_time: Option<Bdt>,
    pub observations: Vec<Observation>,
    pub position: Option<PvtSolution>,
    pub velocity: Option<VelocitySolution>,
}

/// Decode one or more B1I satellites in a single pass. `front` supplies the
/// shared IQ and search parameters. Select satellites explicitly in `prns`.
/// Both callbacks see only evidence available at the decision sample.
pub fn process(
    input: impl Read,
    front: component::Config,
    prns: &[u8],
    parallel: bool,
    cancel: &AtomicBool,
    mut message: impl FnMut(&Message, u64) -> io::Result<()>,
    mut publish: impl FnMut(Epoch) -> io::Result<()>,
) -> io::Result<Vec<Summary>> {
    front.validate()?;
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected distinct B1I PRNs in 1..=63",
        )
    };
    if front.key.signal().spec().family != SignalFamily::B1I || prns.is_empty() || prns.len() > 63 {
        return Err(invalid());
    }
    let keys = prns
        .iter()
        .map(|&p| SignalKey::b1i(p).ok_or_else(invalid))
        .collect::<Result<Vec<_>, _>>()?;
    let mut channels: Vec<_> = keys
        .iter()
        .map(|&key| channel::Channel::new(key, front))
        .collect();
    channels.sort_unstable_by_key(|c| c.key.prn());
    let mut solver = position::Solver::new(front);
    let period = u64::from(front.sample_rate_hz) / 5;
    let mut next = period;
    let result =
        component::process_bank(input, front, &keys, parallel, cancel, |rows, watermark| {
            for row in rows {
                component::check(cancel)?;
                while next < row.decision_sample_exclusive {
                    publish(solver.epoch(next, &channels))?;
                    component::check(cancel)?;
                    next += period;
                }
                let i = channels
                    .binary_search_by_key(&row.key.prn(), |c| c.key.prn())
                    .unwrap();
                if let Some(m) = channels[i].update(row) {
                    message(&m, row.decision_sample_exclusive)?;
                }
            }
            while next <= watermark {
                component::check(cancel)?;
                publish(solver.epoch(next, &channels))?;
                next += period;
            }
            Ok(())
        })?;
    if result[0].samples > next - period {
        publish(solver.epoch(result[0].samples, &channels))?;
    }
    Ok(result)
}

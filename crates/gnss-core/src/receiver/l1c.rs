//! Standalone GPS L1C reception. Data and pilot have separate loops and
//! continuous arcs. Only L1CD provides time and navigation. Use one range per
//! satellite, preferring a synchronized pilot with the correct L1CP bias.
mod channel;
mod position;

use super::component::{self, State, Summary};
use crate::{
    nav::cnav2::{Gate, Message},
    pvt::{GpsTime, PvtSolution, SatPos, VelocitySolution},
    signal::{SignalFamily, SignalId, SignalKey},
};
use std::{
    io::{self, Read},
    sync::atomic::AtomicBool,
};

const C: f64 = 299_792_458.;
const RF: f64 = 1_575_420_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RangeStatus {
    NoLock,
    AwaitingFrame,
    ComponentMismatch,
    Rejected(Gate),
    Available,
}

#[derive(Clone, Copy, Debug)]
pub struct Component {
    pub key: SignalKey,
    pub state: State,
    pub segment: u64,
    pub origin: Option<f64>,
    pub cn0_db_hz: Option<f64>,
    pub doppler_hz: Option<f64>,
    pub overlay: Option<u16>,
    pub profile: Option<component::Profile>,
}

#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub key: SignalKey,
    pub transmit: GpsTime,
    pub satellite: SatPos,
    pub pseudorange_m: f64,
    pub cn0_db_hz: f64,
    pub doppler_hz: f64,
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub data: Component,
    pub pilot: Component,
    pub unhealthy: Option<bool>,
    pub status: RangeStatus,
    pub range: Option<Range>,
    pub used: bool,
}

#[derive(Clone, Debug)]
pub struct Epoch {
    pub sample: u64,
    pub receiver_time: Option<GpsTime>,
    pub system_time: Option<GpsTime>,
    pub observations: Vec<Observation>,
    pub position: Option<PvtSolution>,
    pub velocity: Option<VelocitySolution>,
}

/// Read signed samples in the configured format. The two summaries per requested satellite
/// follow input PRN order, data then pilot. Epoch rows are sorted by PRN.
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
            "Expected distinct GPS L1C PRNs in 1..=32",
        )
    };
    if front.key.signal().spec().family != SignalFamily::L1C || prns.is_empty() || prns.len() > 32 {
        return Err(invalid());
    }
    let mut keys = Vec::with_capacity(2 * prns.len());
    let mut channels = Vec::with_capacity(prns.len());
    for &p in prns {
        let d = SignalKey::new(SignalId::GpsL1Cd, p).ok_or_else(invalid)?;
        let pilot = SignalKey::new(SignalId::GpsL1Cp, p).ok_or_else(invalid)?;
        keys.extend([d, pilot]);
        channels.push(channel::Channel::new(d, pilot, front));
    }
    channels.sort_unstable_by_key(|c| c.prn());
    let mut solver = position::Solver::new(front);
    component::timed_bank(input, front, &keys, parallel, cancel, |decision| {
        match decision {
            component::Decision::Epoch(sample) => publish(solver.epoch(sample, &channels))?,
            component::Decision::Update(row) => {
                let i = channels
                    .binary_search_by_key(&row.key.prn(), channel::Channel::prn)
                    .unwrap();
                if let Some(m) = channels[i].update(row) {
                    message(&m, row.decision_sample_exclusive)?;
                }
            }
        }
        Ok(())
    })
}

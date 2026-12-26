//! Single-component B1I / L1C reception. All positions count complex samples
//! from the start of the file. A candidate alone never establishes a lock.
mod search;
mod secondary;
mod track;

use crate::signal::{Replica, SignalFamily, SignalKey};
use std::{
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub key: SignalKey,
    pub sample_rate_hz: u32,
    pub if_hz: f64,
    /// Symmetric search half-width, aligned to half a primary-code FFT bin.
    pub doppler_max_hz: u32,
    pub min_peak_ratio: f64,
    pub retry_ms: u32,
    /// Zero processes the complete recording.
    pub duration_ms: u32,
    pub chunk_samples: usize,
}

impl Config {
    pub fn new(key: SignalKey, sample_rate_hz: u32) -> Self {
        Self {
            key,
            sample_rate_hz,
            if_hz: 0.,
            doppler_max_hz: 5000,
            min_peak_ratio: 16.,
            retry_ms: 200,
            duration_ms: 0,
            chunk_samples: 65536,
        }
    }

    pub fn step_hz(self) -> u32 {
        500 / self.key.signal().spec().period_ms
    }

    fn samples(self, ms: u32) -> u64 {
        u64::from(self.sample_rate_hz / 1000) * u64::from(ms)
    }

    pub fn validate(self) -> io::Result<()> {
        let invalid = |message| io::Error::new(io::ErrorKind::InvalidInput, message);
        let spec = self.key.signal().spec();
        if !matches!(spec.family, SignalFamily::B1I | SignalFamily::L1C) {
            return Err(invalid("Expected B1I, L1CD or L1CP"));
        }
        if !(4_092_000..=40_000_000).contains(&self.sample_rate_hz)
            || !self.sample_rate_hz.is_multiple_of(1000)
        {
            return Err(invalid("Expected 4092–40000 kSps in whole kSps"));
        }
        if !self.if_hz.is_finite()
            || self.if_hz.abs() + f64::from(self.doppler_max_hz)
                >= f64::from(self.sample_rate_hz) * 0.5
        {
            return Err(invalid("The carrier search reaches Nyquist"));
        }
        if !(self.step_hz()..=10_000).contains(&self.doppler_max_hz)
            || !self.doppler_max_hz.is_multiple_of(self.step_hz())
            || !(8.0..=100.).contains(&self.min_peak_ratio)
        {
            return Err(invalid("Invalid component acquisition grid or threshold"));
        }
        if !(3 * spec.period_ms..=60_000).contains(&self.retry_ms)
            || !(1..=1_048_576).contains(&self.chunk_samples)
        {
            return Err(invalid("Invalid component retry interval or chunk size"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Miss,
    Candidate,
    Confirming,
    Rejected,
    Locked,
    Weak,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Update {
    pub key: SignalKey,
    pub segment: u64,
    pub state: State,
    /// Estimated primary-code origin, or search start for a miss.
    pub sample: f64,
    /// Exclusive end of the required input, independent of file read-ahead.
    pub decision_sample_exclusive: u64,
    /// Signed offset relative to the configured IF.
    pub doppler_hz: f64,
    pub peak_ratio: f64,
    pub tracking: Option<Tracking>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tracking {
    /// Prompt power divided by the sum of the input sample powers.
    pub power: f64,
    /// Signed prompt normalized by sqrt(input energy). Unknown BPSK polarity.
    pub soft: f64,
    /// Continuous carrier replica at the prompt origin, including IF.
    pub carrier_cycles: f64,
    pub phase_error_rad: f64,
    pub code_error_samples: f64,
    /// Signed main-peak correction, zero if no competing BOC peak won.
    pub peak_shift_samples: i32,
    /// Confirmed L1CO or NH20 phase at this primary-code origin.
    pub secondary_index: Option<u16>,
    /// L1CO resolves the pilot half-cycle ambiguity. D1 retains its data sign.
    pub pilot_polarity: Option<i8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub samples: u64,
    pub searches: u64,
    pub locks: u64,
    pub losses: u64,
    pub locked_periods: u64,
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err(io::ErrorKind::Interrupted.into())
    } else {
        Ok(())
    }
}

/// Process signed interleaved Int8 I,Q. The caller owns file selection and any
/// packed-word unpacking. Report only complete search and tracking windows.
pub fn process(
    input: impl Read,
    config: Config,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Update) -> io::Result<()>,
) -> io::Result<Summary> {
    config.validate()?;
    check(cancel)?;
    let spec = config.key.signal().spec();
    let n = config.samples(spec.period_ms) as usize;
    let r = Replica::new(config.key).expect("validated component");
    let local: Vec<_> = (0..n)
        .map(|i| r.waveform[(i as u64 * r.waveform.len() as u64 / n as u64) as usize])
        .collect();
    let mut grid = search::Grid::new(&local);
    let mut track: Option<track::Channel> = None;
    let limit = if config.duration_ms == 0 {
        u64::MAX
    } else {
        2 * config.samples(config.duration_ms)
    };
    let mut input = input.take(limit);
    let mut summary = Summary::default();
    let mut bytes = vec![0; 2 * config.chunk_samples];
    let mut buf = Vec::<u8>::with_capacity(2 * (3 * n + config.chunk_samples));
    let (mut base, mut scan) = (0u64, 0u64);
    loop {
        check(cancel)?;
        let (start, count) = track.as_ref().map_or((scan, 3 * n), |t| (t.start(), n));
        let end = start + count as u64;
        // Retain overlap when Doppler advances the next code boundary. File reads
        // may even split an IQ pair. Only whole pairs advance the watermark.
        if summary.samples < end {
            let drop = start.min(summary.samples) - base;
            if drop > 0 {
                buf.drain(..2 * drop as usize);
                base += drop;
            }
            let read = match input.read(&mut bytes) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                other => other?,
            };
            if read == 0 {
                if !buf.len().is_multiple_of(2) || summary.samples == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Expected complete Int8 IQ pairs",
                    ));
                }
                return Ok(summary);
            }
            buf.extend_from_slice(&bytes[..read]);
            summary.samples = base + (buf.len() / 2) as u64;
            continue;
        }
        let offset = 2 * (start - base) as usize;
        let iq = buf[offset..offset + 2 * count].as_chunks::<2>().0;
        let row = if let Some(t) = &mut track {
            let row = t.step(iq, &local, config, end);
            match row.state {
                State::Locked => {
                    summary.locks = row.segment + 1;
                    summary.locked_periods += 1;
                }
                State::Lost | State::Rejected => {
                    summary.losses += u64::from(row.state == State::Lost);
                    scan = end;
                    track = None;
                }
                _ => {}
            }
            row
        } else {
            summary.searches += 1;
            let peak = grid.find(iq, config, cancel)?;
            let hit = peak.ratio >= config.min_peak_ratio;
            let row = Update {
                key: config.key,
                segment: summary.locks,
                sample: if hit {
                    (scan + peak.lag as u64) as f64
                } else {
                    scan as f64
                },
                decision_sample_exclusive: end,
                state: if hit { State::Candidate } else { State::Miss },
                doppler_hz: peak.hz,
                peak_ratio: peak.ratio,
                tracking: None,
            };
            if hit {
                track = Some(track::Channel::new(row, n));
            } else {
                scan += config.samples(config.retry_ms);
            }
            row
        };
        check(cancel)?;
        emit(row)?;
    }
}

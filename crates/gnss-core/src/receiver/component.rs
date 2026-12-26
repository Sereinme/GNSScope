//! B1I / L1C component reception. All positions count complex samples
//! from the start of the file. A candidate alone never establishes a lock.
mod search;
mod secondary;
mod track;

use crate::signal::{Replica, SignalFamily, SignalId, SignalKey};
use rayon::prelude::*;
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

    pub(super) fn tap_samples(self) -> u32 {
        let spec = self.key.signal().spec();
        let chip = f64::from(self.sample_rate_hz) / f64::from(spec.code_rate_hz);
        let fraction = if spec.family == SignalFamily::L1C {
            0.10
        } else {
            0.25
        };
        (chip * fraction).round().max(1.) as u32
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
    /// A weak L1CD period retained for demodulation only. No range or code
    /// measurement may be formed from the pilot prediction in that period.
    pub pilot_aided_symbol: bool,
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

pub(super) fn check(cancel: &AtomicBool) -> io::Result<()> {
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
    let summaries = process_bank(input, config, &[config.key], false, cancel, |rows, _| {
        for &row in rows {
            check(cancel)?;
            emit(row)?;
        }
        Ok(())
    })?;
    Ok(summaries[0])
}

struct Channel {
    config: Config,
    local: Vec<i8>,
    grid: search::Grid,
    track: Option<track::Channel>,
    scan: u64,
    guided_attempts: u8,
    summary: Summary,
    rows: Vec<Update>,
    previous: Option<Update>,
}

impl Channel {
    fn new(config: Config) -> Self {
        let n = config.samples(config.key.signal().spec().period_ms) as usize;
        let r = Replica::new(config.key).expect("validated component");
        let local: Vec<_> = (0..n)
            .map(|i| r.waveform[(i as u64 * r.waveform.len() as u64 / n as u64) as usize])
            .collect();
        Self {
            config,
            grid: search::Grid::new(&local),
            local,
            track: None,
            scan: 0,
            guided_attempts: 0,
            summary: Summary::default(),
            rows: vec![],
            previous: None,
        }
    }

    fn window(&self) -> (u64, usize) {
        let n = self.local.len();
        self.track
            .as_ref()
            .map_or((self.scan, 3 * n), |t| (t.start(), n))
    }

    /// The pilot may have processed the entire read already. Only use a
    /// confirmed decision available at this exact data-window boundary.
    fn pilot_at(&self, end: u64) -> Option<&Update> {
        let index = self
            .rows
            .partition_point(|r| r.decision_sample_exclusive <= end);
        let row = self.rows[..index].last().or(self.previous.as_ref())?;
        (row.state == State::Locked
            && end - row.decision_sample_exclusive <= self.local.len() as u64 + 2
            && row.doppler_hz.abs() <= f64::from(self.config.doppler_max_hz))
        .then_some(row)
    }

    fn advance(
        &mut self,
        base: u64,
        iq: &[[u8; 2]],
        cancel: &AtomicBool,
        pilot: Option<&Channel>,
    ) -> io::Result<()> {
        let config = self.config;
        self.summary.samples = base + iq.len() as u64;
        loop {
            let (start, count) = self.window();
            let end = start + count as u64;
            if end > self.summary.samples {
                return Ok(());
            }
            check(cancel)?;
            let offset = (start - base) as usize;
            let window = &iq[offset..offset + count];
            let aid = pilot.and_then(|p| p.pilot_at(end));
            let row = if let Some(t) = &mut self.track {
                let row = t.step(window, &self.local, config, end, aid);
                match row.state {
                    State::Locked => {
                        self.guided_attempts = 0;
                        self.summary.locks = row.segment + 1;
                        self.summary.locked_periods += 1;
                    }
                    State::Lost | State::Rejected => {
                        self.summary.losses += u64::from(row.state == State::Lost);
                        self.scan = end;
                        self.track = None;
                    }
                    _ => {}
                }
                row
            } else {
                // The first scan is always blind. A retry can use same-SV
                // L1CP, but still needs a separate L1CD peak and four
                // disjoint data confirmations. Periodically scan the full
                // grid in case the pilot is tracking a different path.
                let guide = aid.filter(|_| self.summary.searches != 0 && self.guided_attempts < 15);
                self.guided_attempts = guide.map_or(0, |_| self.guided_attempts + 1);
                self.summary.searches += 1;
                let peak = self.grid.find(
                    window,
                    config,
                    cancel,
                    guide.map(|r| (r.doppler_hz, r.sample - start as f64)),
                )?;
                let hit = peak.distinct && peak.ratio >= config.min_peak_ratio;
                let row = Update {
                    key: config.key,
                    segment: self.summary.locks,
                    sample: (self.scan + if hit { peak.lag as u64 } else { 0 }) as f64,
                    decision_sample_exclusive: end,
                    state: if hit { State::Candidate } else { State::Miss },
                    doppler_hz: peak.hz,
                    peak_ratio: peak.ratio,
                    tracking: None,
                };
                if hit {
                    self.track = Some(track::Channel::new(row, self.local.len()));
                } else {
                    self.scan += config.samples(config.retry_ms);
                }
                row
            };
            self.rows.push(row);
        }
    }
}

/// One bounded input pass for a bank of components of one signal family.
/// Config supplies the common front end. Results follow decision time, PRN,
/// then component. The callback watermark includes only complete IQ pairs.
/// Summaries follow input key order, regardless of worker scheduling.
pub fn process_bank(
    input: impl Read,
    config: Config,
    keys: &[SignalKey],
    parallel: bool,
    cancel: &AtomicBool,
    mut emit: impl FnMut(&[Update], u64) -> io::Result<()>,
) -> io::Result<Vec<Summary>> {
    config.validate()?;
    check(cancel)?;
    let spec = config.key.signal().spec();
    if keys.is_empty()
        || keys
            .iter()
            .enumerate()
            .any(|(i, key)| key.signal().spec().family != spec.family || keys[..i].contains(key))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Expected distinct components of one signal family",
        ));
    }
    let mut channels: Vec<_> = keys
        .iter()
        .map(|&key| Channel::new(Config { key, ..config }))
        .collect();
    channels.sort_by_key(|c| c.config.key.signal() != SignalId::GpsL1Cp);
    let pilots = channels.partition_point(|c| c.config.key.signal() == SignalId::GpsL1Cp);
    let partners: Vec<_> = channels[pilots..]
        .iter()
        .map(|c| {
            channels[..pilots]
                .iter()
                .position(|p| p.config.key.prn() == c.config.key.prn())
        })
        .collect();
    let n = config.samples(spec.period_ms) as usize;
    let limit = if config.duration_ms == 0 {
        u64::MAX
    } else {
        2 * config.samples(config.duration_ms)
    };
    let mut input = input.take(limit);
    let mut bytes = vec![0; 2 * config.chunk_samples];
    let mut buf = Vec::<u8>::with_capacity(2 * (3 * n + config.chunk_samples));
    let mut base = 0u64;
    let mut rows = Vec::new();
    loop {
        check(cancel)?;
        let read = match input.read(&mut bytes) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => other?,
        };
        if read == 0 {
            if !buf.len().is_multiple_of(2) || channels[0].summary.samples == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Expected complete Int8 IQ pairs",
                ));
            }
            channels.sort_by_key(|c| keys.iter().position(|k| k == &c.config.key).unwrap());
            return Ok(channels.into_iter().map(|c| c.summary).collect());
        }
        buf.extend_from_slice(&bytes[..read]);
        let iq = buf.as_chunks::<2>().0;
        let watermark = base + iq.len() as u64;
        let (pilot, other) = channels.split_at_mut(pilots);
        let advance = |c: &mut Channel| c.advance(base, iq, cancel, None);
        if parallel && pilot.len() > 1 {
            pilot.par_iter_mut().try_for_each(advance)?;
        } else {
            pilot.iter_mut().try_for_each(advance)?;
        }
        let advance = |(c, index): (&mut Channel, &Option<usize>)| {
            c.advance(base, iq, cancel, index.map(|i| &pilot[i]))
        };
        if parallel && other.len() > 1 {
            other.par_iter_mut().zip(&partners).try_for_each(advance)?;
        } else {
            other.iter_mut().zip(&partners).try_for_each(advance)?;
        }
        rows.clear();
        let mut next = watermark;
        for c in &mut channels {
            next = next.min(c.window().0);
            if let Some(row) = c.rows.last() {
                c.previous = Some(*row);
            }
            rows.append(&mut c.rows);
        }
        rows.sort_unstable_by_key(|r| (r.decision_sample_exclusive, r.key.prn(), r.key.signal()));
        check(cancel)?;
        emit(&rows, watermark)?;
        // Keep the earliest overlap, including any unmatched final I byte.
        buf.drain(..2 * (next - base) as usize);
        base = next;
    }
}

pub(super) enum Decision<'a> {
    Update(&'a Update),
    Epoch(u64),
}

/// Publish only after every component at the epoch's right edge has been
/// merged. No later decision may contribute, even if the input read ahead.
pub(super) fn timed_bank(
    input: impl Read,
    front: Config,
    keys: &[SignalKey],
    parallel: bool,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Decision<'_>) -> io::Result<()>,
) -> io::Result<Vec<Summary>> {
    let period = front.samples(200);
    let mut next = period;
    let result = process_bank(input, front, keys, parallel, cancel, |rows, watermark| {
        for row in rows {
            check(cancel)?;
            while next < row.decision_sample_exclusive {
                emit(Decision::Epoch(next))?;
                check(cancel)?;
                next += period;
            }
            emit(Decision::Update(row))?;
        }
        while next <= watermark {
            check(cancel)?;
            emit(Decision::Epoch(next))?;
            next += period;
        }
        Ok(())
    })?;
    check(cancel)?;
    if result[0].samples > next - period {
        emit(Decision::Epoch(result[0].samples))?;
    }
    check(cancel)?;
    Ok(result)
}

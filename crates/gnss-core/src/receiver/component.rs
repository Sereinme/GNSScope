//! B1I / L1C component reception. All positions count sample instants
//! from the start of the file. A candidate alone never establishes a lock.
mod search;
mod secondary;
mod track;

use crate::{
    io::IqFormat,
    signal::{Replica, SignalFamily, SignalId, SignalKey},
};
use rayon::prelude::*;
use std::{
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub key: SignalKey,
    pub sample_rate_hz: u32,
    pub format: IqFormat,
    pub if_hz: f64,
    /// Symmetric search half-width, aligned to the configured grid.
    pub doppler_max_hz: u32,
    pub doppler_step_hz: u32,
    /// Noncoherent sum of complete primary periods, plus one guard period in the buffer.
    pub integration_ms: u32,
    pub min_peak_ratio: f64,
    /// Older callers used retry_ms for both an initial miss and a lost channel.
    pub cold_ms: Option<u32>,
    pub retry_ms: u32,
    pub prns_per_scan: usize,
    /// None follows the process caller's tracking execution mode.
    pub parallel_acquisition: Option<bool>,
    pub tracking: Loops,
    pub profile: super::CnavProfile,
    pub output_ms: u32,
    pub hatch: bool,
    pub kalman: bool,
    pub raim: bool,
    pub average_doppler: bool,
    /// Zero processes the complete recording.
    pub duration_ms: u32,
    pub chunk_samples: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loops {
    pub code_gain: f64,
    pub carrier_gain: f64,
    /// Distance from prompt to either arm, rounded to the nearest input sample.
    pub spacing_chips: f64,
    pub carrier_aiding: bool,
    pub cn0_samples: u64,
    pub cn0_alpha: f64,
    pub min_cn0: f64,
    pub min_lock: f64,
    pub min_power: f64,
    pub confirmation: u8,
    pub loss_periods: u8,
}

impl Loops {
    pub fn new(bds: bool) -> Self {
        Self {
            code_gain: 0.18,
            carrier_gain: 0.6,
            spacing_chips: if bds { 0.25 } else { 0.10 },
            carrier_aiding: true,
            cn0_samples: 100,
            cn0_alpha: 1.,
            min_cn0: 0.,
            min_lock: 0.,
            min_power: 6.,
            confirmation: 4,
            loss_periods: 3,
        }
    }

    pub(super) fn update_power(self, value: &mut f64, power: f64, count: u64) {
        let change = (power - *value) / count.min(self.cn0_samples) as f64;
        *value += if count == 1 {
            change
        } else {
            self.cn0_alpha * change
        };
    }
}

impl Config {
    pub fn new(key: SignalKey, sample_rate_hz: u32) -> Self {
        let spec = key.signal().spec();
        let bds = spec.family == SignalFamily::B1I;
        Self {
            key,
            sample_rate_hz,
            format: IqFormat::Int8,
            if_hz: 0.,
            doppler_max_hz: 5000,
            doppler_step_hz: 500 / spec.period_ms,
            integration_ms: 2 * spec.period_ms,
            min_peak_ratio: 16.,
            cold_ms: None,
            retry_ms: 200,
            prns_per_scan: if bds { 63 } else { 32 },
            parallel_acquisition: None,
            tracking: Loops::new(bds),
            profile: super::CnavProfile::Off,
            output_ms: 200,
            hatch: true,
            kalman: false,
            raim: true,
            average_doppler: true,
            duration_ms: 0,
            chunk_samples: 65536,
        }
    }

    pub fn step_hz(self) -> u32 {
        self.doppler_step_hz
    }

    fn bin_hz(self) -> u32 {
        500 / self.key.signal().spec().period_ms
    }

    fn periods(self) -> usize {
        (self.integration_ms / self.key.signal().spec().period_ms) as usize
    }

    pub(super) fn tap_samples(self) -> u32 {
        let spec = self.key.signal().spec();
        let chip = f64::from(self.sample_rate_hz) / f64::from(spec.code_rate_hz);
        (chip * self.tracking.spacing_chips).round().max(1.) as u32
    }

    fn samples(self, ms: u32) -> u64 {
        u64::from(self.sample_rate_hz / 1000) * u64::from(ms)
    }

    pub(super) fn can_average(self, span: f64) -> bool {
        // Keep the original warm-up for longer epochs. At the minimum
        // interval, allow a full 20 ms span minus sub-sample code drift.
        span > self.samples(20) as f64 - f64::from(self.output_ms == 20)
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
        if self.format.is_real() {
            let guard = 2_046_000. + f64::from(self.doppler_max_hz);
            if self.if_hz.abs() < guard
                || self.if_hz.abs() + guard > f64::from(self.sample_rate_hz) / 2.
            {
                return Err(invalid(
                    "Keep the real IF clear of DC and Nyquist by 2.046 MHz plus the Doppler range.",
                ));
            }
        }
        let bds = spec.family == SignalFamily::B1I;
        let steps = if bds { [125, 250, 500] } else { [10, 25, 50] };
        if !steps.contains(&self.doppler_step_hz)
            || !(self.doppler_step_hz..=10_000).contains(&self.doppler_max_hz)
            || !self.doppler_max_hz.is_multiple_of(self.doppler_step_hz)
            || !(8.0..=100.).contains(&self.min_peak_ratio)
        {
            return Err(invalid("Invalid component acquisition grid or threshold"));
        }
        if !(1..=4).contains(&self.periods()) || !self.integration_ms.is_multiple_of(spec.period_ms)
        {
            return Err(invalid("Integrate 1–4 whole primary code periods."));
        }
        let interval = self.integration_ms + spec.period_ms..=60_000;
        if !interval.contains(&self.retry_ms)
            || self.cold_ms.is_some_and(|ms| !interval.contains(&ms))
            || !(1..=if bds { 63 } else { 32 }).contains(&self.prns_per_scan)
            || !(1..=1_048_576).contains(&self.chunk_samples)
        {
            return Err(invalid("Invalid component retry interval or chunk size"));
        }
        let t = self.tracking;
        if !(0.01..=0.5).contains(&t.code_gain)
            || !(0.1..=1.).contains(&t.carrier_gain)
            || !(0.05..=if bds { 0.5 } else { 0.2 }).contains(&t.spacing_chips)
        {
            return Err(invalid(
                "Invalid component loop gain or early/late spacing.",
            ));
        }
        if !(1..=1000).contains(&t.cn0_samples)
            || !(0.01..=1.).contains(&t.cn0_alpha)
            || !(0.0..=80.).contains(&t.min_cn0)
            || !(0.0..=1.).contains(&t.min_lock)
            || !(6.0..=100.).contains(&t.min_power)
            || !(4..=20).contains(&t.confirmation)
            || !(1..=3).contains(&t.loss_periods)
        {
            return Err(invalid("Invalid component tracking or lock thresholds."));
        }
        if !(20..=3000).contains(&self.output_ms) || !self.output_ms.is_multiple_of(spec.period_ms)
        {
            return Err(invalid(
                "Use a 20–3000 ms PVT interval aligned to the primary code period.",
            ));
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
    /// Measured only for a locked period immediately before a publication.
    pub profile: Option<Profile>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    values: [f32; 61],
    count: usize,
}

impl Profile {
    pub fn magnitudes(&self) -> &[f32] {
        &self.values[..self.count]
    }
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

/// Process signed samples in the configured format. The caller owns file selection and any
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
    batch: usize,
    batches: usize,
    guided_attempts: u8,
    summary: Summary,
    rows: Vec<Update>,
    previous: Option<Update>,
}

impl Channel {
    fn new(config: Config, batch: usize, batches: usize) -> Self {
        let n = config.samples(config.key.signal().spec().period_ms) as usize;
        let r = Replica::new(config.key).expect("validated component");
        let local: Vec<_> = (0..n)
            .map(|i| r.waveform[(i as u64 * r.waveform.len() as u64 / n as u64) as usize])
            .collect();
        Self {
            config,
            grid: search::Grid::new(&local, config.periods()),
            local,
            track: None,
            scan: batch as u64 * config.samples(config.cold_ms.unwrap_or(config.retry_ms)),
            batch,
            batches,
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
            .map_or((self.scan, (1 + self.config.periods()) * n), |t| {
                (t.start(), n)
            })
    }

    fn schedule(&mut self, after_loss: Option<u64>) {
        let c = self.config;
        let cold = c.samples(c.cold_ms.unwrap_or(c.retry_ms));
        let interval = if self.summary.locks == 0 {
            cold
        } else {
            c.samples(c.retry_ms)
        };
        let earliest = after_loss.unwrap_or(self.scan + interval);
        // Keep both L1C components of a satellite in the same scan slot.
        // With an unrestricted budget retain the immediate post-loss search.
        self.scan = if self.batches == 1 {
            earliest
        } else {
            let batch = self.batch as u64;
            let batches = self.batches as u64;
            let first = batch * interval;
            let cycle = batches * interval;
            let slot = first + earliest.saturating_sub(first).div_ceil(cycle) * cycle;
            // A retry clock can coincide with a different cold batch. Reserve
            // that boundary for the cold batch so the PRN budget still holds.
            // Both intervals exceed one primary period, so this slot is free.
            if slot.is_multiple_of(cold) && slot / cold % batches != batch {
                slot + self.local.len() as u64
            } else {
                slot
            }
        };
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
        iq: &[[i16; 2]],
        cancel: &AtomicBool,
        pilot: Option<&Channel>,
        tracking: Option<bool>,
    ) -> io::Result<()> {
        let config = self.config;
        self.summary.samples = base + iq.len() as u64;
        loop {
            let (start, count) = self.window();
            let end = start + count as u64;
            if end > self.summary.samples || tracking.is_some_and(|v| v != self.track.is_some()) {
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
                        self.schedule(Some(end));
                        self.track = None;
                    }
                    _ => {}
                }
                row
            } else {
                // The first scan is always blind. A retry can use same-SV
                // L1CP, but still needs a separate L1CD peak and at least four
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
                    self.track = Some(track::Channel::new(row, count));
                } else {
                    self.schedule(None);
                }
                row
            };
            self.rows.push(row);
        }
    }
}

fn advance_group<'a>(
    channels: &mut [Channel],
    parallel: bool,
    base: u64,
    iq: &[[i16; 2]],
    cancel: &AtomicBool,
    pilot: impl Fn(usize) -> Option<&'a Channel> + Sync,
) -> io::Result<()> {
    let Some(first) = channels.first() else {
        return Ok(());
    };
    let acquisition = first.config.parallel_acquisition.unwrap_or(parallel);
    let split = acquisition != parallel && channels.len() > 1;
    let mut phase = split.then_some(false);
    loop {
        let run = |(i, c): (usize, &mut Channel)| c.advance(base, iq, cancel, pilot(i), phase);
        if channels.len() > 1
            && phase.map_or(
                parallel,
                |tracking| if tracking { parallel } else { acquisition },
            )
        {
            channels.par_iter_mut().enumerate().try_for_each(run)?;
        } else {
            channels.iter_mut().enumerate().try_for_each(run)?;
        }
        if !split
            || !channels.iter().any(|c| {
                let (start, n) = c.window();
                start + n as u64 <= c.summary.samples
            })
        {
            return Ok(());
        }
        phase = phase.map(|tracking| !tracking);
    }
}

/// One bounded input pass for a bank of components of one signal family.
/// Config supplies the common front end. Results follow decision time, PRN,
/// then component. The callback watermark includes only complete samples.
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
    let mut prns: Vec<_> = keys.iter().map(|k| k.prn()).collect();
    prns.sort_unstable();
    prns.dedup();
    let batches = prns.len().div_ceil(config.prns_per_scan);
    let mut channels: Vec<_> = keys
        .iter()
        .map(|&key| {
            let batch = prns.binary_search(&key.prn()).unwrap() / config.prns_per_scan;
            Channel::new(Config { key, ..config }, batch, batches)
        })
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
    let width = config.format.bytes_per_sample() as usize;
    let limit = if config.duration_ms == 0 {
        u64::MAX
    } else {
        width as u64 * config.samples(config.duration_ms)
    };
    let mut input = input.take(limit);
    let mut bytes = vec![0; width * config.chunk_samples];
    let mut partial = 0;
    let mut iq = Vec::with_capacity((config.periods() + 1) * n + config.chunk_samples);
    let mut base = 0u64;
    let mut rows = Vec::new();
    loop {
        check(cancel)?;
        let read = match input.read(&mut bytes[partial..]) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            other => other?,
        };
        if read == 0 {
            if partial != 0 || channels[0].summary.samples == 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    if config.format.is_real() {
                        "Expected complete signed real samples"
                    } else {
                        "Expected complete signed IQ pairs"
                    },
                ));
            }
            channels.sort_by_key(|c| keys.iter().position(|k| k == &c.config.key).unwrap());
            return Ok(channels.into_iter().map(|c| c.summary).collect());
        }
        let count = partial + read;
        iq.extend(
            bytes[..count]
                .chunks_exact(width)
                .map(|v| match config.format {
                    IqFormat::Int8 | IqFormat::Ls4Int8 => [v[0] as i8 as i16, v[1] as i8 as i16],
                    IqFormat::Int16 => [
                        i16::from_le_bytes([v[0], v[1]]),
                        i16::from_le_bytes([v[2], v[3]]),
                    ],
                    IqFormat::RealInt8 => [v[0] as i8 as i16, 0],
                    IqFormat::RealInt16 => [i16::from_le_bytes([v[0], v[1]]), 0],
                }),
        );
        partial = count % width;
        bytes.copy_within(count - partial..count, 0);
        let watermark = base + iq.len() as u64;
        let (pilot, other) = channels.split_at_mut(pilots);
        advance_group(pilot, parallel, base, &iq, cancel, |_| None)?;
        advance_group(other, parallel, base, &iq, cancel, |i| {
            partners[i].map(|j| &pilot[j])
        })?;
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
        iq.drain(..(next - base) as usize);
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
    let period = front.samples(front.output_ms);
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

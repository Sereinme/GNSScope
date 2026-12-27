//! Streaming GPS L2C tracking for 10.23 Msps signed interleaved IQ.
use super::{code, CHIP, PERIOD, SAMPLE_RATE, SPEC};
use crate::{
    acquisition::L2C_SEARCH,
    receiver::{CnavConfig, CnavLoops},
};
use num_complex::Complex64 as C;
use rayon::prelude::*;
use std::{
    f64::consts::{PI, TAU},
    io::{self, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
mod acquire;
mod channel;
mod pilot;
use channel::Channel;

const SLOT: usize = CHIP / 2;
/// Full early-to-late separation in TDM slots, also used by the range weights.
pub(crate) fn dll_spacing_slots(loops: CnavLoops) -> f64 {
    (2 * loops.tap_radius_samples) as f64 / SLOT as f64
}
const CHIPS: usize = PERIOD / CHIP;
const STRIDE: usize = 8 * PERIOD;
const _: () = assert!(STRIDE as u64 == SAMPLE_RATE * L2C_SEARCH.rescan_step_ms as u64 / 1_000);
const LOOKAHEAD: usize = 4 * PERIOD;

#[derive(Default, Clone, Copy)]
struct Seed {
    delay: f64,
    hz: f64,
    ratio: f64,
}

// Modular prefix sums are exact for ten samples, including the fixed-point
// representation of a mixed or resampled 16-bit input.
// One pass over IQ supplies all early/late, data and pilot integrations.
struct Block {
    base: u64,
    prefix: Vec<[i32; 2]>,
    count: usize,
}

impl Block {
    fn slot(&self, i: usize) -> C {
        self.integral(i, i + SLOT)
    }
    fn integral(&self, i: usize, end: usize) -> C {
        let a = self.prefix[i];
        let b = self.prefix[end];
        C::new(
            b[0].wrapping_sub(a[0]) as f64,
            b[1].wrapping_sub(a[1]) as f64,
        )
    }
    fn append(&mut self, raw: &[u8]) {
        let mut s = self.prefix[self.count];
        for (&[i, q], v) in raw
            .as_chunks::<2>()
            .0
            .iter()
            .zip(&mut self.prefix[self.count + 1..])
        {
            s[0] = s[0].wrapping_add(i as i8 as i32);
            s[1] = s[1].wrapping_add(q as i8 as i32);
            *v = s;
        }
        self.count += raw.len() / 2;
    }
}

#[derive(Default)]
struct Edges {
    early: C,
    late: C,
}

impl Edges {
    fn add(&mut self, b: &Block, j: usize, r: usize, wipe: C) {
        self.early += b.slot(j - r) * wipe;
        self.late += b.slot(j + r) * wipe;
    }

    // Project L-E onto L+E separately for data and pilot. Combining powers
    // cancels the data sign and weights each slope by its own amplitude².
    fn error(&self, pilot: Option<&Self>, r: usize) -> f64 {
        let mut num = self.late.norm_sqr() - self.early.norm_sqr();
        let mut den = (self.late + self.early).norm_sqr();
        if let Some(p) = pilot {
            num += p.late.norm_sqr() - p.early.norm_sqr();
            den += (p.late + p.early).norm_sqr();
        }
        (SLOT - r) as f64 * num / den.max(1.)
    }
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub profile: Vec<f64>,
    pub prn: u8,
    /// Absolute fractional complex sample of the leading CM chip edge.
    pub sample: f64,
    /// Signed coherent CM prompt. One unknown polarity per segment.
    pub soft: f64,
    /// Positive for positive complex rotation of I+jQ.
    pub doppler_hz: f64,
    /// CM alone, averaged over both TDM slots, dB-Hz. For white complex
    /// noise E|n|² and on-slot amplitude A, C/N0 = A² fs / (2 E|n|²).
    /// Equal-power CL adds 3.01 dB to *combined* power only.
    pub cn0_dbhz: f64,
    /// Only confirmed CM arcs are emitted, including their initial symbols.
    pub locked: bool,
    pub cl_locked: bool,
    /// CL segment at sample, 0..=74, only when independently verified.
    pub cl_phase: Option<u8>,
    /// Acquisition peak power relative to mean noise power.
    pub ratio: f64,
    /// Per-PRN arc number, starts at zero and increments on reacquisition.
    pub segment: u64,
}

/// Emit processed absolute complex sample count and time-ordered symbols.
/// Batches can be empty. Cancellation returns Interrupted.
pub fn track(
    path: &Path,
    cancelled: &AtomicBool,
    emit: impl FnMut(u64, &[Symbol]),
) -> io::Result<()> {
    track_with_carrier(path, cancelled, emit, |_, _| {})
}

/// Relative CL phase at the midpoint of the integrated pilot slots. Each
/// contiguous verified CL interval has its own origin and unknown ambiguity.
#[derive(Clone, Copy, Debug)]
pub struct ClCarrier {
    pub center_sample: f64,
    pub origin_sample: f64,
    /// Positive complex rotation, including whole NCO turns since origin.
    pub cycles: f64,
    /// Independent intra-symbol frequency from two CL half prompts. Residual
    /// is ambiguous modulo 100 Hz. Agreement cannot rule out cycle slips.
    pub split_hz: f64,
}

/// As `track`, with a separate diagnostic callback for each verified pilot
/// in time order immediately before its symbol batch is emitted.
pub fn track_with_carrier(
    path: &Path,
    cancelled: &AtomicBool,
    emit: impl FnMut(u64, &[Symbol]),
    carrier: impl FnMut(&Symbol, ClCarrier),
) -> io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let (source, grid) =
        crate::io::cnav::CnavInput::native(path, false).open(path, false, CnavConfig::l2c())?;
    track_configured(
        source,
        grid.ticks,
        CnavConfig::l2c(),
        cancelled,
        emit,
        carrier,
    )
}

pub(crate) fn track_configured(
    mut file: crate::io::cnav::Source<'_>,
    total: u64,
    config: CnavConfig,
    cancelled: &AtomicBool,
    mut emit: impl FnMut(u64, &[Symbol]),
    mut carrier: impl FnMut(&Symbol, ClCarrier),
) -> io::Result<()> {
    let check = || {
        if cancelled.load(Ordering::Relaxed) {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            Ok::<_, io::Error>(())
        }
    };
    check()?;
    let capacity = STRIDE + LOOKAHEAD;
    let mut block = Block {
        base: 0,
        prefix: vec![[0; 2]; capacity + 1],
        count: 0,
    };
    let mut mixed = vec![num_complex::Complex32::default(); 32_768];
    let mut grid = acquire::Grid::new(config);
    let mut channels: Vec<_> = (1..=32)
        .filter(|&prn| config.selects(prn))
        .map(|prn| Channel::new(prn, config))
        .collect();
    let mut batch = Vec::new();
    let mut symbols = Vec::new();
    let mut cursor = 0;
    loop {
        check()?;
        let size = (total - block.base).min(capacity as u64) as usize;
        if let crate::io::cnav::Source::Native(input, raw) = &mut file {
            raw.resize(2 * (size - block.count), 0);
            input.read_exact(raw)?;
            block.append(raw);
        } else {
            while block.count < size {
                let n = mixed.len().min(size - block.count);
                if file.read(&mut mixed[..n], false, cancelled)? != n {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                let mut sum = block.prefix[block.count];
                for z in &mixed[..n] {
                    sum[0] = sum[0].wrapping_add((z.re * 256.).round() as i32);
                    sum[1] = sum[1].wrapping_add((z.im * 256.).round() as i32);
                    block.count += 1;
                    block.prefix[block.count] = sum;
                }
            }
        }
        let end = block.base + size as u64;
        let limit = if end == total {
            end
        } else {
            block.base + STRIDE as u64
        };
        let mut pending: Vec<_> = channels
            .iter()
            .filter(|c| c.due(block.base))
            .map(|c| c.prn)
            .collect();
        let search = size >= config.confirmation * PERIOD
            && !pending.is_empty()
            && block.prefix[1..=grid.periods * PERIOD]
                .iter()
                .any(|s| *s != block.prefix[0]);
        if search {
            config.nominate(&mut pending, &mut cursor);
            grid.prepare(&block);
            let acquire = |c: &mut Channel| {
                if pending.contains(&c.prn) {
                    c.acquire(&block, &grid, cancelled);
                }
            };
            if config.parallel_acquisition {
                channels.par_iter_mut().for_each(acquire);
            } else {
                channels.iter_mut().for_each(acquire);
            }
        }
        let track = |c: &mut Channel| c.track(&block, limit, cancelled);
        if config.parallel_tracking {
            channels.par_iter_mut().for_each(track);
        } else {
            channels.iter_mut().for_each(track);
        }
        check()?;
        for c in &mut channels {
            batch.append(&mut c.output);
        }
        batch.sort_unstable_by(|(a, _), (b, _)| {
            a.sample.total_cmp(&b.sample).then(a.prn.cmp(&b.prn))
        });
        // A tracked start can move by at most 0.35 * (2 + 0.5) samples
        // after the DLL correction. Keep the boundary until both sides are
        // ordered, even if two satellites straddle the same sample.
        let ready = if limit == total {
            batch.len()
        } else {
            batch.partition_point(|(s, _)| s.sample < limit as f64 - 1.)
        };
        symbols.clear();
        for (s, cl) in batch.drain(..ready) {
            if let Some(c) = cl {
                carrier(&s, c);
            }
            symbols.push(s);
        }
        emit(limit, &symbols);
        if limit == total {
            return Ok(());
        }
        block.prefix.copy_within(STRIDE..=size, 0);
        block.count -= STRIDE;
        block.base = limit;
    }
}

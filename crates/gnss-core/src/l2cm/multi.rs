//! Streaming GPS L2C tracking for 10.23 Msps signed interleaved IQ.
use super::{code, CHIP, PERIOD, SAMPLE_RATE, SPEC};
use crate::acquisition::{CnavSearch, L2C_SEARCH};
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
// For a unit-slope discriminator at 50 Hz, one-sided bandwidth is 25 g/(2-g).
pub(crate) const DLL_GAIN: f64 = 0.09;
const DLL_RADIUS_SAMPLES: usize = 1;
/// Full steady-state early-to-late separation in TDM slots.
pub(crate) const DLL_SPACING_SLOTS: f64 = (2 * DLL_RADIUS_SAMPLES) as f64 / SLOT as f64;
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

// Modular prefix sums are exact for a ten-sample slot (at most 1280).
// One pass over IQ supplies all early/late, data and pilot integrations.
struct Block {
    base: u64,
    prefix: Vec<[i16; 2]>,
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
            s[0] = s[0].wrapping_add(i as i8 as i16);
            s[1] = s[1].wrapping_add(q as i8 as i16);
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
    track_configured(
        path,
        L2C_SEARCH.defaults,
        crate::receiver::CnavQuality::default().min_tracking_power,
        cancelled,
        emit,
        carrier,
    )
}

pub(crate) fn track_configured(
    path: &Path,
    search: CnavSearch,
    min_tracking_power: f64,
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
    let mut file = crate::io::labsat::Recording::cnav(path, false)?;
    let bytes = file.byte_len();
    if bytes % 2 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "incomplete L2C IQ pair",
        ));
    }
    let total = bytes / 2;
    let capacity = STRIDE + LOOKAHEAD;
    let mut block = Block {
        base: 0,
        prefix: vec![[0; 2]; capacity + 1],
        count: 0,
    };
    let mut raw = vec![0; 2 * capacity];
    let mut grid = acquire::Grid::new(search);
    let mut channels: Vec<_> = (1..=32)
        .map(|prn| Channel::new(prn, min_tracking_power))
        .collect();
    let mut batch = Vec::new();
    let mut symbols = Vec::new();
    loop {
        check()?;
        let size = (total - block.base).min(capacity as u64) as usize;
        let input = &mut raw[..2 * (size - block.count)];
        file.read_exact(input)?;
        block.append(input);
        let end = block.base + size as u64;
        let limit = if end == total {
            end
        } else {
            block.base + STRIDE as u64
        };
        let search = size >= 3 * PERIOD
            && channels.iter().any(|c| c.due(block.base))
            && block.prefix[1..=2 * PERIOD]
                .iter()
                .any(|s| *s != block.prefix[0]);
        if search {
            grid.prepare(&block);
        }
        channels
            .par_iter_mut()
            .for_each(|c| c.process(&block, limit, search.then_some(&grid), cancelled));
        check()?;
        for c in &mut channels {
            batch.append(&mut c.output);
        }
        batch.sort_unstable_by(|(a, _), (b, _)| {
            a.sample.total_cmp(&b.sample).then(a.prn.cmp(&b.prn))
        });
        // A tracked start can move by at most DLL_GAIN * (2 + 0.5) samples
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

//! Full-rate PCPS. Four zero-padded half-period spectra give both coherent
//! and segmented power at every delay without retaining prior Doppler rows.
use num_complex::{Complex32 as C, Complex64};
use rustfft::FftPlanner;
use std::f32::consts::PI;
use std::ops::RangeInclusive;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Peak {
    pub lag: usize,
    pub hz: f64,
    pub ratio: f64,
}

#[derive(Debug, Default)]
pub(super) struct Scan {
    pub full: Peak,
    pub split: Peak,
    pub power_bytes: usize,
}

impl Scan {
    /// A transition inside a circular PCPS dwell can move its maximum by a
    /// spectral null. Each lag admits one complete symbol inside two periods.
    pub fn aligned_candidate(&self, iq: &[u8], code: &[i8]) -> Option<Peak> {
        let primary = self.candidate()?;
        if self.full.hz == self.split.hz && self.full.lag == self.split.lag {
            return Some(primary);
        }
        let n = code.len();
        let step = super::SAMPLE_RATE as f64 / (2 * n) as f64;
        let mut best = None;
        let mut max_score = 0.;
        for (seed, threshold) in [(self.full, 15.), (self.split, 10.)] {
            if seed.ratio < threshold {
                continue;
            }
            let symbol = &iq.as_chunks::<2>().0[seed.lag..seed.lag + n];
            let energy = |samples: &[[u8; 2]]| samples.iter().any(|x| *x != [0, 0]);
            if !energy(&symbol[..n / 2]) || !energy(&symbol[n / 2..]) {
                continue;
            }
            for offset in -2..=2 {
                let hz = seed.hz + f64::from(offset) * step;
                if hz.abs() > 5000. {
                    continue;
                }
                let mut phasor = Complex64::new(1., 0.);
                let rotation = Complex64::from_polar(
                    1.,
                    -std::f64::consts::TAU * hz / super::SAMPLE_RATE as f64,
                );
                let mut sum = Complex64::default();
                for (&[i, q], &sign) in symbol.iter().zip(code) {
                    let x = Complex64::new(i as i8 as f64, q as i8 as f64);
                    sum += x * phasor * f64::from(sign);
                    phasor *= rotation;
                }
                let score = sum.norm_sqr();
                if score > max_score {
                    max_score = score;
                    best = Some(Peak { hz, ..seed });
                }
            }
        }
        // Both neighborhoods can select the same cell. If it is itself a
        // measured PCPS maximum, keep that cell's ratio rather than the first
        // seed's ratio at a different frequency.
        best.map(|winner| {
            [self.full, self.split]
                .into_iter()
                .find(|p| p.lag == winner.lag && p.hz == winner.hz)
                .unwrap_or(winner)
        })
    }

    pub fn candidate(&self) -> Option<Peak> {
        // Separate thresholds for 2 and 4 noncoherent sums. A candidate still
        // has to pass consecutive aligned symbol checks before declaring lock.
        if self.full.ratio >= 15.0 {
            Some(self.full)
        } else if self.split.ratio >= 10.0 {
            Some(self.split)
        } else {
            None
        }
    }
}

fn update(best: &mut Peak, row: &[f32], hz: f64) {
    let (mut lag, mut sum) = (0, 0.0);
    for (i, &value) in row.iter().enumerate() {
        sum += f64::from(value);
        if value > row[lag] {
            lag = i;
        }
    }
    if sum > 0.0 {
        let ratio = f64::from(row[lag]) * row.len() as f64 / sum;
        if ratio > best.ratio || (ratio == best.ratio && hz < best.hz) {
            *best = Peak { lag, hz, ratio };
        }
    }
}

/// Signed interleaved IQ for two periods. None means cancellation, not a miss.
pub(super) fn scan(
    iq: &[u8],
    code: &[i8],
    bins: RangeInclusive<i32>,
    cancel: &mut impl FnMut() -> bool,
) -> Option<Scan> {
    let n = code.len();
    assert_eq!(iq.len(), 4 * n);
    let mut plan = FftPlanner::new();
    let fft = plan.plan_fft_forward(n);
    let ifft = plan.plan_fft_inverse(n);
    let mut scratch = vec![
        C::default();
        fft.get_inplace_scratch_len()
            .max(ifft.get_inplace_scratch_len())
    ];
    let mut local: Vec<_> = code.iter().map(|&c| C::new(c as f32, 0.0)).collect();
    fft.process_with_scratch(&mut local, &mut scratch);
    for c in &mut local {
        *c = c.conj();
    }
    let mut spectra = vec![C::default(); 4 * n];
    let mut pair = vec![C::default(); 2 * n];
    let mut power = vec![0_f32; 2 * n];
    let mut result = Scan {
        power_bytes: power.capacity() * size_of::<f32>(),
        ..Scan::default()
    };
    // For 20 ms, one cyclic bin is 50 Hz. A second pre-mix covers the 25 Hz grid.
    let step = super::SAMPLE_RATE as f64 / (2 * n) as f64;
    for half in 0..=1 {
        let mut frequencies = bins.clone().filter(|b| b.rem_euclid(2) == half).peekable();
        if frequencies.peek().is_none() {
            continue;
        }
        for (j, spectrum) in spectra.chunks_exact_mut(n).enumerate() {
            if cancel() {
                return None;
            }
            spectrum.fill(C::default());
            let start = (j % 2) * (n / 2);
            for (k, slot) in spectrum.iter_mut().enumerate().skip(start).take(n / 2) {
                let i = 2 * (j / 2 * n + k);
                let x = C::new(iq[i] as i8 as f32, iq[i + 1] as i8 as f32);
                *slot = if half == 0 {
                    x
                } else {
                    x * C::from_polar(1., -PI * k as f32 / n as f32)
                };
            }
            fft.process_with_scratch(spectrum, &mut scratch);
        }
        for bin in frequencies {
            if cancel() {
                return None;
            }
            let shift = bin.div_euclid(2).rem_euclid(n as i32) as usize;
            power.fill(0.);
            let (full, split) = power.split_at_mut(n);
            for epoch in spectra.chunks_exact(2 * n) {
                for (src, dst) in epoch.chunks_exact(n).zip(pair.chunks_exact_mut(n)) {
                    let rotated = src[shift..].iter().chain(&src[..shift]);
                    for ((v, x), c) in dst.iter_mut().zip(rotated).zip(&local) {
                        *v = x * c;
                    }
                    ifft.process_with_scratch(dst, &mut scratch);
                }
                let (a, b) = pair.split_at(n);
                for i in 0..n {
                    full[i] += (a[i] + b[i]).norm_sqr();
                    split[i] += a[i].norm_sqr() + b[i].norm_sqr();
                }
            }
            update(&mut result.full, full, bin as f64 * step);
            update(&mut result.split, split, bin as f64 * step);
        }
    }
    Some(result)
}

//! Share the two 20 ms input FFTs for each half-bin shift across all PRNs.
use super::*;
use num_complex::Complex32 as F;
use rustfft::{Fft, FftPlanner};
use std::sync::Arc;

const N: usize = PERIOD / SLOT;
pub(super) struct Grid {
    pub search: CnavSearch,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    spectra: Vec<F>,
}

impl Grid {
    pub fn new(search: CnavSearch) -> Self {
        let mut plan = FftPlanner::new();
        Self {
            search,
            forward: plan.plan_fft_forward(N),
            inverse: plan.plan_fft_inverse(N),
            spectra: vec![F::default(); 4 * N],
        }
    }

    pub fn prepare(&mut self, block: &Block) {
        for (j, row) in self.spectra.as_chunks_mut::<N>().0.iter_mut().enumerate() {
            for (k, x) in row.iter_mut().enumerate() {
                let v = block.slot((j % 2) * PERIOD + k * SLOT);
                *x = F::new(v.re as f32, v.im as f32);
                if j >= 2 {
                    *x *= F::from_polar(1., -std::f32::consts::PI * k as f32 / N as f32);
                }
            }
        }
        self.forward.process(&mut self.spectra);
    }

    pub fn scan(&self, cm: &[i8], cancelled: &AtomicBool) -> Option<Seed> {
        let mut local = vec![F::default(); N];
        for (pair, &sign) in local.as_chunks_mut::<2>().0.iter_mut().zip(cm) {
            pair[0].re = sign as f32;
        }
        self.forward.process(&mut local);
        for c in &mut local {
            *c = c.conj();
        }
        let mut work = vec![F::default(); 2 * N];
        let mut scratch = vec![F::default(); self.inverse.get_inplace_scratch_len()];
        let mut best = Seed::default();
        let bins = (self.search.doppler_max_hz / L2C_SEARCH.doppler_step_hz) as i32;
        for bin in -bins..=bins {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let shift = bin.div_euclid(2).rem_euclid(N as i32) as usize;
            let start = bin.rem_euclid(2) as usize * 2 * N;
            for (src, dst) in self.spectra[start..]
                .as_chunks::<N>()
                .0
                .iter()
                .zip(work.as_chunks_mut::<N>().0)
            {
                for ((y, x), c) in dst
                    .iter_mut()
                    .zip(src[shift..].iter().chain(&src[..shift]))
                    .zip(&local)
                {
                    *y = x * c;
                }
            }
            self.inverse.process_with_scratch(&mut work, &mut scratch);
            let (a, b) = work.split_at(N);
            let (mut peak, mut sum, mut lag) = (0., 0., 0);
            for i in 0..N {
                let p = a[i].norm_sqr() + b[i].norm_sqr();
                sum += p as f64;
                if p > peak {
                    peak = p;
                    lag = i;
                }
            }
            let ratio = peak as f64 * N as f64 / sum.max(1.);
            if ratio > best.ratio {
                best = Seed {
                    delay: (lag * SLOT) as f64,
                    hz: bin as f64 * L2C_SEARCH.doppler_step_hz as f64,
                    ratio,
                };
            }
        }
        (best.ratio >= self.search.min_peak_ratio).then_some(best)
    }
}

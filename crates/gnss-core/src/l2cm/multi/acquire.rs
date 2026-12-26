//! Share one input FFT per 20 ms period and fractional bin across all PRNs.
use super::*;
use num_complex::Complex32 as F;
use rustfft::{Fft, FftPlanner};
use std::sync::Arc;

const N: usize = PERIOD / SLOT;
pub(super) struct Grid {
    pub periods: usize,
    config: CnavConfig,
    subdivisions: i32,
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    spectra: Vec<F>,
}

impl Grid {
    pub fn new(config: CnavConfig) -> Self {
        let mut plan = FftPlanner::new();
        let periods = (config.integration_ms / 20) as usize;
        let subdivisions = (50 / config.doppler_step_hz) as i32;
        Self {
            config,
            periods,
            subdivisions,
            forward: plan.plan_fft_forward(N),
            inverse: plan.plan_fft_inverse(N),
            spectra: vec![F::default(); subdivisions as usize * periods * N],
        }
    }

    pub fn prepare(&mut self, block: &Block) {
        for (j, row) in self.spectra.as_chunks_mut::<N>().0.iter_mut().enumerate() {
            let fraction = j / self.periods;
            let phase = std::f32::consts::TAU * fraction as f32 / self.subdivisions as f32;
            for (k, x) in row.iter_mut().enumerate() {
                let v = block.slot((j % self.periods) * PERIOD + k * SLOT);
                *x = F::new(v.re as f32, v.im as f32);
                if fraction != 0 {
                    *x *= F::from_polar(1., -phase * k as f32 / N as f32);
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
        let mut work = vec![F::default(); self.periods * N];
        let mut scratch = vec![F::default(); self.inverse.get_inplace_scratch_len()];
        let mut best = Seed::default();
        let bins = (self.config.search.doppler_max_hz / self.config.doppler_step_hz) as i32;
        for bin in -bins..=bins {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let shift = bin.div_euclid(self.subdivisions).rem_euclid(N as i32) as usize;
            let start = bin.rem_euclid(self.subdivisions) as usize * self.periods * N;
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
            let rows = work.as_chunks::<N>().0;
            let (mut peak, mut sum, mut lag) = (0., 0., 0);
            for i in 0..N {
                let p = match rows {
                    [a] => a[i].norm_sqr(),
                    [a, b] => a[i].norm_sqr() + b[i].norm_sqr(),
                    [a, b, c] => a[i].norm_sqr() + b[i].norm_sqr() + c[i].norm_sqr(),
                    _ => unreachable!(),
                };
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
                    hz: bin as f64 * self.config.doppler_step_hz as f64,
                    ratio,
                };
            }
        }
        (best.ratio >= self.config.search.min_peak_ratio).then_some(best)
    }
}

#[test]
fn fractional_grid_and_complete_cm_periods() {
    let cm: Vec<_> = code::replica(7, CHIPS, 2)
        .unwrap()
        .into_iter()
        .step_by(2)
        .collect();
    for (step, periods, hz) in [(5, 1, -15), (10, 2, 30), (25, 3, -75)] {
        let mut config = CnavConfig::l2c();
        config.search.doppler_max_hz = 3 * step;
        config.doppler_step_hz = step;
        config.integration_ms = 20 * periods;
        let mut grid = Grid::new(config);
        let mut block = Block {
            base: 0,
            count: 0,
            prefix: vec![[0; 2]; 3 * PERIOD + 1],
        };
        // Only the last selected period contains this signal. Later periods
        // contain a much stronger interferer at the opposite frequency.
        for n in 0..3 {
            let mut raw = vec![0; PERIOD * 2];
            let (amp, freq) = match (n + 1).cmp(&periods) {
                std::cmp::Ordering::Less => (0., 0),
                std::cmp::Ordering::Equal => (10., hz),
                std::cmp::Ordering::Greater => (100., -hz),
            };
            for (j, pair) in raw.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let k = (j + PERIOD - 7 * SLOT) % PERIOD;
                if k % CHIP < SLOT {
                    let z = C::from_polar(
                        amp * cm[k / CHIP] as f64,
                        TAU * freq as f64 * j as f64 / SAMPLE_RATE as f64,
                    );
                    *pair = [z.re.round() as i8 as u8, z.im.round() as i8 as u8];
                }
            }
            block.append(&raw);
        }
        grid.prepare(&block);
        let seed = grid.scan(&cm, &AtomicBool::new(false)).unwrap();
        assert_eq!((seed.hz, seed.delay), (hz as f64, (7 * SLOT) as f64));
    }
}

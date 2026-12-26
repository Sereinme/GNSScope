use super::{check, Config};
use num_complex::{Complex32 as Z, Complex64};
use rustfft::{Fft, FftPlanner};
use std::{
    f64::consts::TAU,
    io,
    sync::{atomic::AtomicBool, Arc},
};

#[derive(Default)]
pub(super) struct Peak {
    pub lag: usize,
    pub hz: f64,
    pub ratio: f64,
    pub distinct: bool,
}

/// Linear correlation at every possible primary-code origin. Two overlapping
/// 2N inputs give two complete N-sample integrations per lag, even when the
/// data sign changes at every boundary. Retain a single Doppler row.
pub(super) struct Grid {
    forward: Arc<dyn Fft<f32>>,
    inverse: Arc<dyn Fft<f32>>,
    code: Vec<Z>,
    spectra: Vec<Z>,
    work: Vec<Z>,
    scratch: Vec<Z>,
    power: Vec<f32>,
}

impl Grid {
    pub fn new(local: &[i8]) -> Self {
        let n = local.len();
        let mut plan = FftPlanner::new();
        let forward = plan.plan_fft_forward(2 * n);
        let inverse = plan.plan_fft_inverse(2 * n);
        let mut code = vec![Z::default(); 2 * n];
        for (z, &v) in code.iter_mut().zip(local) {
            z.re = v as f32;
        }
        forward.process(&mut code);
        code.iter_mut().for_each(|z| *z = z.conj());
        let scratch = vec![
            Z::default();
            forward
                .get_inplace_scratch_len()
                .max(inverse.get_inplace_scratch_len())
        ];
        Self {
            forward,
            inverse,
            code,
            spectra: vec![Z::default(); 4 * n],
            work: vec![Z::default(); 2 * n],
            scratch,
            power: vec![0.; n],
        }
    }

    pub fn find(&mut self, iq: &[[u8; 2]], cfg: Config, cancel: &AtomicBool) -> io::Result<Peak> {
        let n = self.power.len();
        let mut best = Peak::default();
        if iq.iter().all(|x| *x == [0, 0]) {
            return Ok(best);
        }
        let rot = Complex64::from_polar(1., -TAU * cfg.if_hz / f64::from(cfg.sample_rate_hz));
        for (start, spec) in [0, n].into_iter().zip(self.spectra.chunks_exact_mut(2 * n)) {
            let mut osc = Complex64::new(1., 0.);
            for (z, &[i, q]) in spec.iter_mut().zip(&iq[start..]) {
                let mixed = Complex64::new(i as i8 as f64, q as i8 as f64) * osc;
                *z = Z::new(mixed.re as f32, mixed.im as f32);
                osc *= rot;
            }
        }
        self.forward
            .process_with_scratch(&mut self.spectra, &mut self.scratch);
        let bins = (cfg.doppler_max_hz / cfg.step_hz()) as i32;
        for bin in -bins..=bins {
            check(cancel)?;
            self.power.fill(0.);
            let k = bin.rem_euclid((2 * n) as i32) as usize;
            for src in self.spectra.chunks_exact(2 * n) {
                for ((y, z), code) in self
                    .work
                    .iter_mut()
                    .zip(src[k..].iter().chain(&src[..k]))
                    .zip(&self.code)
                {
                    *y = *z * code;
                }
                self.inverse
                    .process_with_scratch(&mut self.work, &mut self.scratch);
                for (v, z) in self.power.iter_mut().zip(&self.work) {
                    *v += z.norm_sqr();
                }
            }
            let (mut sum, mut lag) = (0., 0);
            for (i, &value) in self.power.iter().enumerate() {
                sum += f64::from(value);
                if value > self.power[lag] {
                    lag = i;
                }
            }
            let ratio = f64::from(self.power[lag]) * n as f64 / sum.max(1.);
            if ratio > best.ratio {
                // An intense B1I signal can exceed the peak/mean threshold
                // on other PRNs. Require 3 dB separation from independent
                // code delays in the winning row, excluding one chip on
                // either side (also across the cyclic delay boundary).
                let spec = cfg.key.signal().spec();
                let distinct =
                    if spec.family == super::SignalFamily::B1I && ratio >= cfg.min_peak_ratio {
                        let chip = n.div_ceil(spec.code_length as usize);
                        self.power.iter().enumerate().all(|(i, &value)| {
                            let d = i.abs_diff(lag);
                            d.min(n - d) < chip || value * 2. <= self.power[lag]
                        })
                    } else {
                        true
                    };
                best = Peak {
                    lag,
                    hz: f64::from(bin) * f64::from(cfg.step_hz()),
                    ratio,
                    distinct,
                };
            }
        }
        Ok(best)
    }
}

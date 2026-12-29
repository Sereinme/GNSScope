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

/// Linear correlation at every possible primary-code origin. Overlapping
/// 2N inputs give complete N-sample integrations per lag, even when the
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
    pub fn new(local: &[i8], periods: usize) -> Self {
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
            spectra: vec![Z::default(); 2 * n * periods],
            work: vec![Z::default(); 2 * n],
            scratch,
            power: vec![0.; n],
        }
    }

    pub fn find(
        &mut self,
        iq: &[[i16; 2]],
        cfg: Config,
        cancel: &AtomicBool,
        pilot: Option<(f64, f64)>,
    ) -> io::Result<Peak> {
        let n = self.power.len();
        let mut best = Peak::default();
        if iq.iter().all(|x| *x == [0, 0]) {
            return Ok(best);
        }
        // A 2N transform gives half-period bins. Shift the mixer for each
        // sub-grid to search finer steps without interpolating a peak.
        let bin_hz = cfg.bin_hz();
        for offset in (0..bin_hz).step_by(cfg.doppler_step_hz as usize) {
            check(cancel)?;
            let center = pilot.map_or(f64::from(offset), |(hz, _)| hz);
            let step = -TAU * (cfg.if_hz + center) / f64::from(cfg.sample_rate_hz);
            let rot = Complex64::from_polar(1., step);
            for (index, spec) in self.spectra.chunks_exact_mut(2 * n).enumerate() {
                let start = index * n;
                let mut osc = if pilot.is_some() {
                    Complex64::from_polar(1., step * start as f64)
                } else {
                    Complex64::new(1., 0.)
                };
                for (z, &[i, q]) in spec.iter_mut().zip(&iq[start..]) {
                    let mixed = Complex64::new(f64::from(i), f64::from(q)) * osc;
                    *z = Z::new(mixed.re as f32, mixed.im as f32);
                    osc *= rot;
                }
            }
            self.forward
                .process_with_scratch(&mut self.spectra, &mut self.scratch);
            if let Some((hz, origin)) = pilot {
                return self.guided(cfg, cancel, hz, origin);
            }
            let bins = cfg.doppler_max_hz.div_ceil(bin_hz) as i32;
            for bin in -bins..=bins {
                let hz = bin * bin_hz as i32 + offset as i32;
                if hz.unsigned_abs() > cfg.doppler_max_hz {
                    continue;
                }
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
                    // A strong B1I signal or an isolated L1C pilot can exceed
                    // the threshold on a different code. A blind peak must also
                    // beat independent delays in the same row by 3 dB.
                    let spec = cfg.key.signal().spec();
                    let chip = n.div_ceil(spec.code_length as usize);
                    let distinct = ratio >= cfg.min_peak_ratio
                        && self.power.iter().enumerate().all(|(i, &value)| {
                            let d = i.abs_diff(lag);
                            d.min(n - d) < chip || value * 2. <= self.power[lag]
                        });
                    best = Peak {
                        lag,
                        hz: f64::from(hz),
                        ratio,
                        distinct,
                    };
                }
            }
        }
        Ok(best)
    }

    /// With pilot Doppler removed, add complete data symbols coherently.
    /// The first sign is arbitrary. Test the remaining relative signs (at
    /// most eight combinations), each against its own full-row mean.
    fn guided(
        &mut self,
        cfg: Config,
        cancel: &AtomicBool,
        hz: f64,
        origin: f64,
    ) -> io::Result<Peak> {
        let n = self.power.len();
        let spec = cfg.key.signal().spec();
        let period = n as f64 * (1. - hz / spec.carrier_hz as f64);
        let chip = n as f64 / f64::from(spec.code_length);
        let mut best = Peak::default();
        for mask in 0..1 << (cfg.periods() - 1) {
            check(cancel)?;
            let mut symbols = self.spectra.chunks_exact(2 * n);
            self.work.copy_from_slice(symbols.next().unwrap());
            for (bit, symbol) in symbols.enumerate() {
                let sign = if mask & (1 << bit) == 0 { 1. } else { -1. };
                for (z, s) in self.work.iter_mut().zip(symbol) {
                    *z += *s * sign;
                }
            }
            for (z, code) in self.work.iter_mut().zip(&self.code) {
                *z *= *code;
            }
            self.inverse
                .process_with_scratch(&mut self.work, &mut self.scratch);
            let mut sum = 0.;
            let mut max = 0.;
            let mut lag = 0;
            for (i, z) in self.work[..n].iter().enumerate() {
                let power = f64::from(z.norm_sqr());
                sum += power;
                let d = i as f64 - origin;
                if power > max && (d - (d / period).round() * period).abs() < 0.25 * chip {
                    lag = i;
                    max = power;
                }
            }
            let ratio = max * n as f64 / sum.max(1.);
            if ratio > best.ratio {
                best = Peak {
                    lag,
                    hz,
                    ratio,
                    distinct: true,
                };
            }
        }
        Ok(best)
    }
}

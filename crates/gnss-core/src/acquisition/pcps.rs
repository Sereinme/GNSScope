//! PCPS (Parallel Code Phase Search) acquisition for GPS L1 C/A.
//!
//! Based on GNSS-SDR's `pcps_acquisition.cc` algorithm:
//! 1. Generate local PRN code, FFT-conjugate it
//! 2. For each Doppler bin: wipe carrier, FFT, multiply by conj(code_fft), IFFT
//! 3. Compute squared magnitude → non-coherent accumulation
//! 4. Find peak and compare with CFAR threshold (peak/mean)

use gnss_data::gps_l1ca::{CODE_LENGTH, PRN_CODES};
use num_complex::Complex;
use rayon::prelude::*;
use rustfft::{Fft, FftPlanner};
use std::cell::RefCell;
use std::f64::consts::TAU;
use std::sync::Arc;

mod inverse;
use inverse::BatchedInverse;

const POWER_CELLS: usize = (128 << 20) / size_of::<f64>();

/// Result of an acquisition attempt for a single satellite.
#[derive(Debug, Clone)]
pub struct AcquisitionResult {
    /// PRN number (1-32)
    pub prn: u8,
    /// Absolute sample index of the first sample in the acquisition window.
    pub sample_index: u64,
    /// Detected Doppler frequency in Hz
    pub doppler_hz: f64,
    /// Detected code phase in chips (fractional, 0..1023)
    pub code_phase_chips: f64,
    /// Peak magnitude / mean magnitude (CFAR test statistic)
    pub peak_to_mean: f64,
    /// Whether the signal was detected (above threshold)
    pub detected: bool,
}

/// Borrowed, non-coherently accumulated PCPS power for one acquisition result.
/// Columns follow ascending receiver code phase, with circular wrap at 1023 chips.
/// Read in row order when possible. Oversized grids recompute a row on a cache miss.
pub struct AcquisitionPower<'a> {
    pub doppler_hz: &'a [f64],
    pub cols: usize,
    pub peak_row: usize,
    pub peak_col: usize,
    magnitude: &'a dyn Fn(usize, usize) -> f64,
}

impl AcquisitionPower<'_> {
    pub fn code_phase_chips(&self, col: usize) -> f64 {
        receiver_code_phase(self.lag(col), self.cols)
    }

    pub fn power(&self, row: usize, col: usize) -> f64 {
        (self.magnitude)(row, self.lag(col))
    }

    fn lag(&self, col: usize) -> usize {
        if col == 0 {
            0
        } else {
            self.cols - col
        }
    }
}

pub type PowerObserver<'a> = dyn FnMut(&AcquisitionResult, AcquisitionPower<'_>) + 'a;

/// PCPS acquisition configuration.
#[derive(Debug, Clone, Copy)]
pub struct PcpsConfig {
    /// Sampling frequency in Hz
    pub fs: f64,
    /// Intermediate frequency in Hz (0 for zero-IF)
    pub if_freq: f64,
    /// Doppler search center in Hz.
    pub doppler_center_hz: f64,
    /// Doppler search half-width around `doppler_center_hz`.
    pub doppler_max: f64,
    /// Doppler bin step in Hz
    pub doppler_step: f64,
    /// Coherent integration time in seconds (typically 0.001 for 1ms)
    pub coherent_integration_ms: f64,
    /// Number of coherent integrations to accumulate non-coherently.
    pub noncoherent_integrations: usize,
    /// Detection threshold: peak/mean ratio
    pub threshold: f64,
}

impl Default for PcpsConfig {
    fn default() -> Self {
        Self {
            fs: 4_000_000.0,
            if_freq: 0.0,
            doppler_center_hz: 0.0,
            doppler_max: 10_000.0,
            doppler_step: 500.0,
            coherent_integration_ms: 1.0,
            noncoherent_integrations: 1,
            threshold: 2.5,
        }
    }
}

/// Parallel Code Phase Search acquisition engine.
pub struct PcpsAcquisition {
    config: PcpsConfig,
    fft_forward: Arc<dyn Fft<f64>>,
    fft_inverse: Arc<dyn Fft<f64>>,
    scratch: Vec<Scratch>,
    batched: Option<&'static BatchedInverse>,
}

impl PcpsAcquisition {
    pub fn new(config: PcpsConfig) -> Self {
        Self::try_new(config).expect("unsupported PCPS row length")
    }

    /// Reject an impossible single FFT row before planning or allocating scratch.
    pub fn try_new(config: PcpsConfig) -> Result<Self, &'static str> {
        let fft_size = (config.fs * config.coherent_integration_ms / 1000.0) as usize;
        if !(1..=POWER_CELLS).contains(&fft_size) {
            return Err("PCPS requires 1–16777216 samples per coherent window (128 MiB power row)");
        }
        let mut fft_planner = FftPlanner::new();
        Ok(Self {
            config,
            fft_forward: fft_planner.plan_fft_forward(fft_size),
            fft_inverse: fft_planner.plan_fft_inverse(fft_size),
            scratch: Vec::new(),
            batched: BatchedInverse::shared(&mut fft_planner, fft_size),
        })
    }

    /// Acquire a single PRN on the given signal samples.
    ///
    /// `samples` must contain `noncoherent_integrations` coherent windows.
    /// With the default config this is exactly one 1 ms GPS L1 C/A code.
    pub fn acquire(&mut self, prn: usize, samples: &[Complex<f64>]) -> AcquisitionResult {
        self.acquire_at_sample(prn, samples, 0)
    }

    pub fn acquire_at_sample(
        &mut self,
        prn: usize,
        samples: &[Complex<f64>],
        sample_index: u64,
    ) -> AcquisitionResult {
        self.acquire_noncoherent_at_sample(
            prn,
            samples,
            sample_index,
            self.config.noncoherent_integrations,
        )
    }

    /// Acquire multiple PRNs over one shared IQ window and Doppler grid.
    pub fn acquire_many_at_sample(
        &mut self,
        prns: &[usize],
        samples: &[Complex<f64>],
        sample_index: u64,
    ) -> Vec<AcquisitionResult> {
        self.acquire_many_noncoherent_at_sample(
            prns,
            samples,
            sample_index,
            self.config.noncoherent_integrations,
        )
    }

    pub fn acquire_many_noncoherent_at_sample(
        &mut self,
        prns: &[usize],
        samples: &[Complex<f64>],
        sample_index: u64,
        noncoherent_integrations: usize,
    ) -> Vec<AcquisitionResult> {
        self.acquire_many_observing_power(
            prns,
            samples,
            sample_index,
            noncoherent_integrations,
            None,
        )
    }

    pub fn acquire_many_observing_power(
        &mut self,
        prns: &[usize],
        samples: &[Complex<f64>],
        sample_index: u64,
        noncoherent_integrations: usize,
        observe: Option<&mut PowerObserver<'_>>,
    ) -> Vec<AcquisitionResult> {
        self.search(
            prns,
            samples,
            sample_index,
            noncoherent_integrations,
            observe,
            rayon::current_num_threads(),
        )
    }

    fn search(
        &mut self,
        prns: &[usize],
        samples: &[Complex<f64>],
        sample_index: u64,
        noncoherent_integrations: usize,
        mut observe: Option<&mut PowerObserver<'_>>,
        threads: usize,
    ) -> Vec<AcquisitionResult> {
        if prns.is_empty() {
            return Vec::new();
        }

        let n = self.fft_forward.len();
        let noncoherent_integrations = noncoherent_integrations.max(1);
        let expected_samples = n * noncoherent_integrations;
        debug_assert_eq!(
            samples.len(),
            expected_samples,
            "Expected {} samples for {} non-coherent integrations, got {}",
            expected_samples,
            noncoherent_integrations,
            samples.len()
        );

        let bins = self.doppler_bins();
        let budget = POWER_CELLS / n;
        // A callback may read an arbitrary cell. Keep complete grids only for
        // the current PRN batch. Peak searches recycle one row per worker.
        let workers = threads.min(bins.len()).min((budget / prns.len()).max(1));
        let retain = observe.is_some() && bins.len() <= budget;
        let batch = if observe.is_some() {
            (budget / bins.len()).max(1)
        } else {
            budget.max(1)
        };
        let forward = &*self.fft_forward;
        let inverse = &*self.fft_inverse;
        self.scratch
            .resize_with(workers, || Scratch::new(forward, inverse));
        let mut results = Vec::with_capacity(prns.len());
        for group in prns.chunks(batch) {
            let mut codes: Vec<_> = group
                .iter()
                .map(|&p| self.generate_local_code_fft(p, n))
                .collect();
            if let Some(plan) = self.batched {
                for code in &mut codes {
                    plan.reorder(code, &mut self.scratch[0].fft);
                }
            }
            let scan = Scan {
                batched: self.batched,
                config: self.config,
                forward,
                inverse,
                codes: &codes,
                samples: &samples[..expected_samples],
                bins: &bins,
            };
            let stride = group.len() * n;
            let rows = if retain { bins.len() } else { workers };
            debug_assert!(rows * stride <= POWER_CELLS);
            let mut power = vec![0.0; rows * stride];
            let peaks = scan.run(&mut self.scratch, &mut power, retain);
            for (i, (&prn, peak)) in group.iter().zip(peaks).enumerate() {
                let result = AcquisitionResult {
                    prn: (prn + 1) as u8,
                    sample_index,
                    doppler_hz: bins[peak.row],
                    code_phase_chips: receiver_code_phase(peak.lag, n),
                    peak_to_mean: peak.ratio,
                    detected: peak.ratio > self.config.threshold,
                };
                if let Some(callback) = observe.as_deref_mut() {
                    // An oversized grid has a single PRN. Reuse the first worker's
                    // row and FFT scratch after the global peak reduction. The
                    // observer can revisit any cell, including across the wrap.
                    let cache = RefCell::new((None, &mut self.scratch[0], &mut power));
                    callback(
                        &result,
                        AcquisitionPower {
                            doppler_hz: &bins,
                            cols: n,
                            peak_row: peak.row,
                            peak_col: (n - peak.lag) % n,
                            magnitude: &|row, lag| {
                                let mut cache = cache.borrow_mut();
                                let (loaded, scratch, power) = &mut *cache;
                                if retain {
                                    return power[row * stride + i * n + lag];
                                }
                                if *loaded != Some(row) {
                                    scan.row(row, scratch, &mut power[..n], &mut [Peak::EMPTY]);
                                    *loaded = Some(row);
                                }
                                power[lag]
                            },
                        },
                    );
                }
                results.push(result);
            }
        }
        results
    }

    pub fn acquire_noncoherent_at_sample(
        &mut self,
        prn: usize,
        samples: &[Complex<f64>],
        sample_index: u64,
        noncoherent_integrations: usize,
    ) -> AcquisitionResult {
        self.acquire_observing_power(prn, samples, sample_index, noncoherent_integrations, None)
    }

    pub fn acquire_observing_power(
        &mut self,
        prn: usize,
        samples: &[Complex<f64>],
        sample_index: u64,
        noncoherent_integrations: usize,
        observe: Option<&mut PowerObserver<'_>>,
    ) -> AcquisitionResult {
        self.search(
            &[prn],
            samples,
            sample_index,
            noncoherent_integrations,
            observe,
            1,
        )
        .remove(0)
    }

    /// Generate the FFT of the local PRN code, conjugated.
    fn generate_local_code_fft(&self, prn: usize, fft_size: usize) -> Vec<Complex<f64>> {
        let code = &PRN_CODES[prn];
        // Resample code to match sample rate
        let samples_per_chip = fft_size as f64 / CODE_LENGTH as f64;
        let local: Vec<Complex<f64>> = (0..fft_size)
            .map(|n| {
                let chip_idx = ((n as f64) / samples_per_chip) as usize % CODE_LENGTH;
                Complex::new(code[chip_idx] as f64, 0.0)
            })
            .collect();

        let mut fft_data = local;
        self.fft_forward.process(&mut fft_data);

        // Conjugate
        for value in &mut fft_data {
            *value = value.conj();
        }
        fft_data
    }

    fn doppler_bins(&self) -> Vec<f64> {
        let half_steps = (self.config.doppler_max / self.config.doppler_step).ceil() as i32;
        (-half_steps..=half_steps)
            .map(|step| {
                self.config.doppler_center_hz
                    + (step as f64 * self.config.doppler_step)
                        .clamp(-self.config.doppler_max, self.config.doppler_max)
            })
            .collect()
    }
}

#[derive(Clone, Copy, Default)]
struct Peak {
    row: usize,
    lag: usize,
    value: f64,
    ratio: f64,
}

impl Peak {
    const EMPTY: Self = Self {
        row: usize::MAX,
        lag: 0,
        value: 0.0,
        ratio: 0.0,
    };

    fn consider(&mut self, row: usize, power: &[f64]) {
        let fft_size = power.len();
        let mut max_val = self.value;
        let mut max_code_idx = 0;
        for (lag, &value) in power.iter().enumerate() {
            if value > max_val {
                max_val = value;
                max_code_idx = lag;
            }
        }
        // Row zero also defines the mean for an all-zero or NaN grid.
        if row != 0 && max_val == self.value {
            return;
        }

        // Compute mean excluding a small circular region around the peak for
        // robustness. Tiny synthetic windows cannot support a five-bin
        // exclusion region, so exclude only the peak bin there.
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for (code_idx, &val) in power.iter().enumerate() {
            let in_exclude = if fft_size > 5 {
                let forward = code_idx.abs_diff(max_code_idx);
                let circular = forward.min(fft_size - forward);
                circular <= 2
            } else {
                code_idx == max_code_idx
            };
            if !in_exclude {
                sum += val;
                count += 1;
            }
        }
        let mean = if count > 0 {
            sum / count as f64
        } else {
            max_val.max(1e-30)
        };
        *self = Self {
            row,
            lag: max_code_idx,
            value: max_val,
            ratio: max_val / mean,
        };
    }
}

fn receiver_code_phase(lag: usize, fft_size: usize) -> f64 {
    let raw_phase = (lag as f64 / fft_size as f64) * CODE_LENGTH as f64;
    (CODE_LENGTH as f64 - raw_phase) % CODE_LENGTH as f64
}

struct Scratch {
    carrier: Vec<Complex<f64>>,
    signal: Vec<Complex<f64>>,
    product: Vec<Complex<f64>>,
    fft: Vec<Complex<f64>>,
}

impl Scratch {
    fn new(forward: &dyn Fft<f64>, inverse: &dyn Fft<f64>) -> Self {
        let n = forward.len();
        let len = forward
            .get_inplace_scratch_len()
            .max(inverse.get_inplace_scratch_len())
            .max(n);
        Self {
            carrier: vec![Complex::default(); n],
            signal: vec![Complex::default(); n],
            product: vec![Complex::default(); n],
            fft: vec![Complex::default(); len],
        }
    }
}

struct Scan<'a> {
    batched: Option<&'a BatchedInverse>,
    config: PcpsConfig,
    forward: &'a dyn Fft<f64>,
    inverse: &'a dyn Fft<f64>,
    codes: &'a [Vec<Complex<f64>>],
    samples: &'a [Complex<f64>],
    bins: &'a [f64],
}

impl Scan<'_> {
    fn run(&self, scratch: &mut [Scratch], power: &mut [f64], retain: bool) -> Vec<Peak> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let next = AtomicUsize::new(0);
        let n = self.forward.len();
        let stride = n * self.codes.len();
        let block = if retain {
            self.bins.len().div_ceil(scratch.len())
        } else {
            1
        };
        let work = |(index, (s, buffer)): (usize, (&mut Scratch, &mut [f64]))| {
            let mut peaks = vec![Peak::EMPTY; self.codes.len()];
            if retain {
                for (offset, row) in buffer.chunks_exact_mut(stride).enumerate() {
                    self.row(index * block + offset, s, row, &mut peaks);
                }
            } else {
                loop {
                    let row = next.fetch_add(1, Ordering::Relaxed);
                    if row >= self.bins.len() {
                        break;
                    }
                    self.row(row, s, buffer, &mut peaks);
                }
            }
            peaks
        };
        if scratch.len() == 1 {
            return work((0, (&mut scratch[0], power)));
        }
        let partial = scratch
            .par_iter_mut()
            .zip(power.par_chunks_mut(block * stride))
            .enumerate()
            .map(work)
            .collect::<Vec<_>>();
        let mut best = vec![Peak::EMPTY; self.codes.len()];
        for peaks in partial {
            for (winner, p) in best.iter_mut().zip(peaks) {
                if p.value > winner.value || (p.value == winner.value && p.row < winner.row) {
                    *winner = p;
                }
            }
        }
        best
    }

    fn row(&self, row: usize, s: &mut Scratch, power: &mut [f64], peaks: &mut [Peak]) {
        let n = self.forward.len();
        let normalization = (n as f64).powi(2);
        fill_carrier(self.config, self.bins[row], &mut s.carrier);
        for (i, samples) in self.samples.chunks_exact(n).enumerate() {
            for ((dst, x), carrier) in s.signal.iter_mut().zip(samples).zip(&s.carrier) {
                *dst = x * carrier;
            }
            self.forward.process_with_scratch(&mut s.signal, &mut s.fft);
            if let Some(plan) = self.batched {
                plan.reorder(&mut s.signal, &mut s.fft);
            }
            for (code, out) in self.codes.iter().zip(power.chunks_exact_mut(n)) {
                for ((dst, x), c) in s.product.iter_mut().zip(&s.signal).zip(code) {
                    *dst = x * c;
                }
                let correlation = if let Some(plan) = self.batched {
                    plan.process(&mut s.product, &mut s.fft)
                } else {
                    self.inverse
                        .process_with_scratch(&mut s.product, &mut s.fft);
                    &s.product
                };
                if i == 0 {
                    out.fill(0.0);
                }
                for (dst, x) in out.iter_mut().zip(correlation) {
                    *dst += x.norm_sqr() / normalization;
                }
            }
        }
        for (peak, values) in peaks.iter_mut().zip(power.chunks_exact_mut(n)) {
            if let Some(plan) = self.batched {
                plan.restore(values, &mut s.fft);
            }
            peak.consider(row, values);
        }
    }
}

fn fill_carrier(config: PcpsConfig, doppler: f64, output: &mut [Complex<f64>]) {
    let doppler_with_if = doppler + config.if_freq;
    let phase_step = -TAU * doppler_with_if / config.fs;
    let (step_sin, step_cos) = phase_step.sin_cos();
    let carrier_step = Complex::new(step_cos, step_sin);
    let mut carrier = Complex::new(1.0, 0.0);

    for (n, sample) in output.iter_mut().enumerate() {
        *sample = carrier;
        carrier *= carrier_step;
        if n % 256 == 255 {
            carrier /= carrier.norm();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    fn synthetic_signal_ms(
        prn: usize,
        doppler_hz: f64,
        code_phase_chips: f64,
        fs: f64,
        amp: f64,
        start_sample: usize,
        samples: usize,
    ) -> Vec<Complex<f64>> {
        let samples_per_chip = fs / 1.023e6;
        let code = &PRN_CODES[prn];
        (0..samples)
            .map(|idx| {
                let sample_index = start_sample + idx;
                let phase = TAU * doppler_hz * sample_index as f64 / fs;
                let chip_idx = ((sample_index as f64 / samples_per_chip + code_phase_chips)
                    as usize)
                    % CODE_LENGTH;
                let chip = code[chip_idx] as f64;
                Complex::new(phase.cos(), phase.sin()) * Complex::new(amp * chip, 0.0)
            })
            .collect()
    }

    fn deterministic_noise(sample_index: usize) -> Complex<f64> {
        let x = ((sample_index as u64)
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407)
            >> 32) as u32;
        let y = ((sample_index as u64)
            .wrapping_mul(1442695040888963407)
            .wrapping_add(6364136223846793005)
            >> 32) as u32;
        let re = (x as f64 / u32::MAX as f64) * 2.0 - 1.0;
        let im = (y as f64 / u32::MAX as f64) * 2.0 - 1.0;
        Complex::new(re, im)
    }

    #[test]
    fn test_no_signal_returns_no_detection() {
        let config = PcpsConfig::default();
        let mut acq = PcpsAcquisition::new(config);
        // Pure noise
        let noise: Vec<Complex<f64>> = (0..4000).map(|_| Complex::new(0.0, 0.0)).collect();
        let result = acq.acquire(0, &noise);
        assert!(!result.detected, "Pure noise should not trigger detection");
        assert_eq!(result.sample_index, 0);
    }

    #[test]
    fn test_acquisition_result_preserves_window_sample_stamp() {
        let config = PcpsConfig::default();
        let mut acq = PcpsAcquisition::new(config);
        let noise: Vec<Complex<f64>> = (0..4000).map(|_| Complex::new(0.0, 0.0)).collect();

        let result = acq.acquire_at_sample(0, &noise, 123_456);

        assert_eq!(result.sample_index, 123_456);
    }

    #[test]
    fn test_noncoherent_acquisition_accumulates_1ms_power_maps() {
        let fs = 4_000_000.0;
        let samples_per_ms = fs as usize / 1000;
        let integrations = 10;
        let prn = 5;
        let doppler = 1500.0;
        let code_phase = 512.0;
        let amp = 1.2;
        let mut signal = synthetic_signal_ms(
            prn,
            doppler,
            code_phase,
            fs,
            amp,
            0,
            samples_per_ms * integrations,
        );
        for (idx, sample) in signal.iter_mut().enumerate() {
            *sample += deterministic_noise(idx);
        }

        let config = PcpsConfig {
            fs,
            doppler_max: 5_000.0,
            doppler_step: 500.0,
            threshold: 3.0,
            noncoherent_integrations: integrations,
            ..Default::default()
        };
        let mut noncoherent = PcpsAcquisition::new(config);
        let result = noncoherent.acquire_at_sample(prn, &signal, 42_000);

        assert!(result.detected);
        assert_eq!(result.sample_index, 42_000);
        assert_eq!(result.prn, (prn + 1) as u8);
        assert!(
            (result.doppler_hz - doppler).abs() <= 500.0,
            "Doppler error: expected {doppler}, got {}",
            result.doppler_hz
        );
        assert!(
            (result.code_phase_chips - code_phase).abs() < 2.0,
            "Code phase error: expected {code_phase}, got {}",
            result.code_phase_chips
        );
    }

    #[test]
    fn test_acquisition_search_can_be_centered_on_last_doppler() {
        let fs = 4_000_000.0;
        let prn = 10;
        let doppler = 5_500.0;
        let signal = synthetic_signal_ms(prn, doppler, 256.0, fs, 1.0, 0, fs as usize / 1000);
        let config = PcpsConfig {
            fs,
            doppler_center_hz: doppler,
            doppler_max: 1_000.0,
            doppler_step: 250.0,
            threshold: 3.0,
            ..Default::default()
        };

        let result = PcpsAcquisition::new(config).acquire(prn, &signal);

        assert!(result.detected);
        assert!(
            (result.doppler_hz - doppler).abs() <= config.doppler_step,
            "Doppler error: expected {doppler}, got {}",
            result.doppler_hz
        );
    }

    #[test]
    fn observed_power_matches_direct_noncoherent_correlation_in_receiver_phase() {
        let config = PcpsConfig {
            fs: 1_023_000.0,
            if_freq: 32_000.0,
            doppler_center_hz: 1_500.0,
            doppler_max: 600.0,
            doppler_step: 250.0,
            ..Default::default()
        };
        let prn = 27;
        let shift = 137;
        let doppler = 1_750.0;
        let code = &PRN_CODES[prn];
        let block: Vec<_> = (0..CODE_LENGTH)
            .map(|index| {
                let angle = TAU * (doppler + config.if_freq) * index as f64 / config.fs;
                let chip = f64::from(code[(index + shift) % CODE_LENGTH]);
                Complex::from_polar(chip, angle)
            })
            .collect();
        let mut signal = block.clone();
        signal.extend(block.iter().map(|&sample| -2.0 * sample));
        let mut acq = PcpsAcquisition::new(config);
        let baseline = acq.acquire_noncoherent_at_sample(prn, &signal, 100, 2);
        let mut checked = false;
        acq.acquire_observing_power(
            prn,
            &signal,
            100,
            2,
            Some(&mut |result, grid| {
                checked = true;
                assert!(result.detected && baseline.detected);
                assert_eq!(
                    result.peak_to_mean.to_bits(),
                    baseline.peak_to_mean.to_bits()
                );
                assert_eq!(result.sample_index, baseline.sample_index);
                assert_eq!(
                    grid.doppler_hz,
                    [900.0, 1000.0, 1250.0, 1500.0, 1750.0, 2000.0, 2100.0]
                );
                assert_eq!(grid.cols, CODE_LENGTH);
                assert_eq!((grid.peak_row, grid.peak_col), (4, shift));
                assert_eq!(
                    grid.code_phase_chips(grid.peak_col),
                    result.code_phase_chips
                );
                assert!((result.code_phase_chips - shift as f64).abs() < 1e-10);
                assert_eq!(grid.doppler_hz[grid.peak_row], result.doppler_hz);
                assert!((grid.power(4, shift) - 5.0 * (CODE_LENGTH as f64).powi(2)).abs() < 1e-6);

                for (row, col) in [(0, 0), (3, shift + 1), (6, CODE_LENGTH - 1)] {
                    let (periods, remainder) = signal.as_chunks::<CODE_LENGTH>();
                    assert!(remainder.is_empty());
                    let expected: f64 = periods
                        .iter()
                        .map(|samples| {
                            samples
                                .iter()
                                .enumerate()
                                .map(|(index, &sample)| {
                                    let wiped = -TAU
                                        * (grid.doppler_hz[row] + config.if_freq)
                                        * index as f64
                                        / config.fs;
                                    let chip = f64::from(code[(index + col) % CODE_LENGTH]);
                                    sample * Complex::from_polar(chip, wiped)
                                })
                                .sum::<Complex<f64>>()
                                .norm_sqr()
                        })
                        .sum();
                    assert!((grid.power(row, col) - expected).abs() < 1e-7);
                }
            }),
        );
        assert!(checked);
    }

    #[test]
    fn test_batch_acquisition_detects_multiple_prns_on_one_doppler_grid() {
        let fs = 4_000_000.0;
        let integrations = 10;
        let samples = fs as usize / 1000 * integrations;
        let expected = [(5, 1_500.0, 512.0, 1.2), (10, -1_000.0, 256.0, 0.9)];
        let mut signal = vec![Complex::new(0.0, 0.0); samples];
        for (prn, doppler_hz, code_phase_chips, amplitude) in expected {
            for (sample, component) in signal.iter_mut().zip(synthetic_signal_ms(
                prn,
                doppler_hz,
                code_phase_chips,
                fs,
                amplitude,
                0,
                samples,
            )) {
                *sample += component;
            }
        }
        let config = PcpsConfig {
            fs,
            doppler_max: 2_000.0,
            doppler_step: 500.0,
            noncoherent_integrations: integrations,
            threshold: 3.0,
            ..Default::default()
        };

        let results =
            PcpsAcquisition::new(config).acquire_many_at_sample(&[5, 10], &signal, 42_000);

        assert_eq!(results.len(), expected.len());
        for (result, (prn, doppler_hz, code_phase_chips, _)) in results.iter().zip(expected) {
            assert!(result.detected, "G{:02} was not detected", prn + 1);
            assert_eq!(result.prn, (prn + 1) as u8);
            assert_eq!(result.sample_index, 42_000);
            assert!((result.doppler_hz - doppler_hz).abs() <= config.doppler_step);
            assert!((result.code_phase_chips - code_phase_chips).abs() < 2.0);
        }
    }
}

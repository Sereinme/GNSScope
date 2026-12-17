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
use std::f64::consts::TAU;
use std::sync::Arc;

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
    fft_buffer: Vec<Complex<f64>>,
}

impl PcpsAcquisition {
    pub fn new(config: PcpsConfig) -> Self {
        let fft_size = (config.fs * config.coherent_integration_ms / 1000.0) as usize;
        let mut fft_planner = FftPlanner::new();
        Self {
            config,
            fft_forward: fft_planner.plan_fft_forward(fft_size),
            fft_inverse: fft_planner.plan_fft_inverse(fft_size),
            fft_buffer: vec![Complex::new(0.0, 0.0); fft_size],
        }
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
        mut observe: Option<&mut PowerObserver<'_>>,
    ) -> Vec<AcquisitionResult> {
        if prns.is_empty() {
            return Vec::new();
        }

        let samples_per_code =
            (self.config.fs * self.config.coherent_integration_ms / 1000.0) as usize;
        let noncoherent_integrations = noncoherent_integrations.max(1);
        let expected_samples = samples_per_code * noncoherent_integrations;
        debug_assert_eq!(
            samples.len(),
            expected_samples,
            "Expected {} samples for {} non-coherent integrations, got {}",
            expected_samples,
            noncoherent_integrations,
            samples.len()
        );

        let fft_size = samples_per_code;
        let doppler_bins = self.doppler_bins();
        let local_code_ffts = prns
            .iter()
            .copied()
            .map(|prn| self.generate_local_code_fft(prn, fft_size))
            .collect::<Vec<_>>();
        let config = self.config;
        let fft_forward = Arc::clone(&self.fft_forward);
        let fft_inverse = Arc::clone(&self.fft_inverse);
        let normalization = (fft_size as f64).powi(2);
        let magnitudes_by_doppler = doppler_bins
            .par_iter()
            .map_init(
                || {
                    (
                        vec![Complex::new(0.0, 0.0); fft_size],
                        vec![Complex::new(0.0, 0.0); fft_size],
                    )
                },
                |(signal_fft, ifft_buffer), &doppler| {
                    let mut magnitudes_by_prn = vec![vec![0.0f64; fft_size]; local_code_ffts.len()];
                    for integration_idx in 0..noncoherent_integrations {
                        let start = integration_idx * samples_per_code;
                        let end = start + samples_per_code;
                        transform_wiped_samples_into(
                            config,
                            &fft_forward,
                            &samples[start..end],
                            doppler,
                            signal_fft,
                        );
                        for (local_code_fft, magnitudes) in
                            local_code_ffts.iter().zip(&mut magnitudes_by_prn)
                        {
                            ifft_buffer.copy_from_slice(signal_fft);
                            for (sample, code) in ifft_buffer.iter_mut().zip(local_code_fft) {
                                *sample *= code;
                            }
                            fft_inverse.process(ifft_buffer);
                            for (magnitude, value) in magnitudes.iter_mut().zip(&*ifft_buffer) {
                                *magnitude += value.norm_sqr() / normalization;
                            }
                        }
                    }
                    magnitudes_by_prn
                },
            )
            .collect::<Vec<_>>();

        prns.iter()
            .copied()
            .enumerate()
            .map(|(prn_index, prn)| {
                self.compute_result_from_magnitudes(
                    prn,
                    sample_index,
                    &doppler_bins,
                    fft_size,
                    |doppler_index, code_index| {
                        magnitudes_by_doppler[doppler_index][prn_index][code_index]
                    },
                    observe.as_deref_mut(),
                )
            })
            .collect()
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
        let samples_per_code =
            (self.config.fs * self.config.coherent_integration_ms / 1000.0) as usize;
        let noncoherent_integrations = noncoherent_integrations.max(1);
        let expected_samples = samples_per_code * noncoherent_integrations;
        debug_assert_eq!(
            samples.len(),
            expected_samples,
            "Expected {} samples for {} non-coherent integrations, got {}",
            expected_samples,
            noncoherent_integrations,
            samples.len()
        );

        let fft_size = samples_per_code;
        let doppler_bins = self.doppler_bins();

        // Step 1: Generate local code (resampled to fs) and compute FFT + conjugate
        let local_code_fft_conj = self.generate_local_code_fft(prn, fft_size);

        // Step 2: Allocate magnitude grid [doppler_bins × fft_size]
        let mut magnitude_grid = vec![vec![0.0f64; fft_size]; doppler_bins.len()];

        // Step 3: Doppler search per coherent window, accumulated as power.
        for integration_idx in 0..noncoherent_integrations {
            let start = integration_idx * samples_per_code;
            let end = start + samples_per_code;
            self.accumulate_coherent_grid(
                &samples[start..end],
                &doppler_bins,
                &local_code_fft_conj,
                &mut magnitude_grid,
            );
        }

        // Step 4: Compute statistics (cf. GNSS-SDR compute_statistics)
        self.compute_result_from_magnitudes(
            prn,
            sample_index,
            &doppler_bins,
            fft_size,
            |row, lag| magnitude_grid[row][lag],
            observe,
        )
    }

    fn accumulate_coherent_grid(
        &mut self,
        samples: &[Complex<f64>],
        doppler_bins: &[f64],
        local_code_fft_conj: &[Complex<f64>],
        magnitude_grid: &mut [Vec<f64>],
    ) {
        let fft_size = samples.len();
        for (bin_idx, &doppler) in doppler_bins.iter().enumerate() {
            self.transform_wiped_samples(samples, doppler);

            // Multiply by conjugated local code FFT
            for (sample, code) in self.fft_buffer.iter_mut().zip(local_code_fft_conj) {
                *sample *= code;
            }

            // IFFT → circular correlation
            self.fft_inverse.process(&mut self.fft_buffer);

            // Normalize IFFT and compute magnitude squared
            let n = fft_size as f64;
            for (code_idx, value) in self.fft_buffer.iter().enumerate() {
                magnitude_grid[bin_idx][code_idx] += value.norm_sqr() / (n * n);
            }
        }
    }

    fn transform_wiped_samples(&mut self, samples: &[Complex<f64>], doppler: f64) {
        transform_wiped_samples_into(
            self.config,
            &self.fft_forward,
            samples,
            doppler,
            &mut self.fft_buffer,
        );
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

    fn compute_result_from_magnitudes(
        &self,
        prn: usize,
        sample_index: u64,
        doppler_bins: &[f64],
        fft_size: usize,
        magnitude: impl Fn(usize, usize) -> f64,
        observe: Option<&mut PowerObserver<'_>>,
    ) -> AcquisitionResult {
        // Find global maximum
        let mut max_val = 0.0f64;
        let mut max_bin = 0usize;
        let mut max_code_idx = 0usize;

        for bin_idx in 0..doppler_bins.len() {
            for code_idx in 0..fft_size {
                let val = magnitude(bin_idx, code_idx);
                if val > max_val {
                    max_val = val;
                    max_bin = bin_idx;
                    max_code_idx = code_idx;
                }
            }
        }

        // Compute mean excluding a small circular region around the peak for
        // robustness. Tiny synthetic windows cannot support a five-bin
        // exclusion region, so exclude only the peak bin there.
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for code_idx in 0..fft_size {
            let val = magnitude(max_bin, code_idx);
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
        let peak_to_mean = max_val / mean;

        // Convert code index to chips.
        // The IFFT peak gives the shift needed on the LOCAL code.
        // The received signal's code phase = (CODE_LENGTH - detected) % CODE_LENGTH
        let code_phase_chips = receiver_code_phase(max_code_idx, fft_size);

        let result = AcquisitionResult {
            prn: (prn + 1) as u8,
            sample_index,
            doppler_hz: doppler_bins[max_bin],
            code_phase_chips,
            peak_to_mean,
            detected: peak_to_mean > self.config.threshold,
        };
        if let Some(observe) = observe {
            observe(
                &result,
                AcquisitionPower {
                    doppler_hz: doppler_bins,
                    cols: fft_size,
                    peak_row: max_bin,
                    peak_col: (fft_size - max_code_idx) % fft_size,
                    magnitude: &magnitude,
                },
            );
        }
        result
    }
}

fn receiver_code_phase(lag: usize, fft_size: usize) -> f64 {
    let raw_phase = (lag as f64 / fft_size as f64) * CODE_LENGTH as f64;
    (CODE_LENGTH as f64 - raw_phase) % CODE_LENGTH as f64
}

fn transform_wiped_samples_into(
    config: PcpsConfig,
    fft_forward: &Arc<dyn Fft<f64>>,
    samples: &[Complex<f64>],
    doppler: f64,
    fft_buffer: &mut [Complex<f64>],
) {
    let doppler_with_if = doppler + config.if_freq;
    let phase_step = -TAU * doppler_with_if / config.fs;
    let (step_sin, step_cos) = phase_step.sin_cos();
    let carrier_step = Complex::new(step_cos, step_sin);
    let mut carrier = Complex::new(1.0, 0.0);

    for (n, (fft_sample, sample)) in fft_buffer.iter_mut().zip(samples.iter()).enumerate() {
        *fft_sample = sample * carrier;
        carrier *= carrier_step;
        if n % 256 == 255 {
            carrier /= carrier.norm();
        }
    }

    fft_forward.process(fft_buffer);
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

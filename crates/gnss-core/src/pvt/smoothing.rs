//! Carrier-smoothed pseudorange filters.

use crate::pvt::continuous::SampleTime;
use crate::pvt::pseudorange::Pseudorange;
use std::collections::HashMap;

const C_LIGHT: f64 = 299_792_458.0;
const GPS_L1_HZ: f64 = 1_575_420_000.0;

/// Hatch filter configuration for carrier-smoothed code pseudorange.
#[derive(Debug, Clone)]
pub struct HatchConfig {
    /// Maximum smoothing window length, in epochs.
    pub window_epochs: usize,
    /// Reset a PRN state when receive-time gap exceeds this value.
    pub max_gap_s: f64,
    /// Reset when code-carrier divergence exceeds this threshold.
    pub divergence_reset_threshold_m: f64,
    /// Reject smoothed WLS output when its residual RMS exceeds raw by this ratio.
    pub max_smoothed_residual_rms_ratio: f64,
    /// Additive residual RMS margin for smoothed WLS acceptance [m].
    pub max_smoothed_residual_rms_margin_m: f64,
    /// Reset all smoothing states when a smoothed WLS candidate is rejected.
    pub reset_on_rejected_solution: bool,
}

impl Default for HatchConfig {
    fn default() -> Self {
        Self {
            window_epochs: 100,
            max_gap_s: 2.0,
            divergence_reset_threshold_m: 100.0,
            max_smoothed_residual_rms_ratio: 1.0,
            max_smoothed_residual_rms_margin_m: 2.0,
            reset_on_rejected_solution: false,
        }
    }
}

#[derive(Debug, Clone)]
struct HatchState {
    smoothed_pseudorange_m: f64,
    last_receive_time_sow: f64,
    last_doppler_hz: f64,
    count: usize,
}

/// Per-PRN Hatch carrier smoother.
#[derive(Debug, Clone)]
pub struct HatchSmoother {
    config: HatchConfig,
    wavelength_m: f64,
    states: HashMap<u8, HatchState>,
}

impl HatchSmoother {
    pub fn new(config: HatchConfig) -> Self {
        Self::at_carrier(config, GPS_L1_HZ)
    }

    pub(super) fn at_carrier(config: HatchConfig, carrier_hz: f64) -> Self {
        Self {
            config,
            wavelength_m: C_LIGHT / carrier_hz,
            states: HashMap::new(),
        }
    }

    /// Smooth all pseudoranges in one epoch.
    ///
    /// Doppler is integrated with the common GNSS sign convention
    /// `range_rate = -lambda * doppler`.
    pub fn smooth_epoch(&mut self, pseudoranges: &[Pseudorange]) -> Vec<Pseudorange> {
        pseudoranges
            .iter()
            .map(|pr| {
                let smoothed_m = self.smooth_one(pr, None);
                let mut out = *pr;
                out.pseudorange_m = smoothed_m;
                out
            })
            .collect()
    }

    /// Keep the carrier arc on the sample clock, publishing only the range
    /// correction so an unsmoothed observation stays bit-for-bit unchanged.
    pub(super) fn smooth_epoch_at(
        &mut self,
        ranges: &[Pseudorange],
        sample: SampleTime,
        offset_s: f64,
    ) -> Vec<Pseudorange> {
        ranges
            .iter()
            .map(|&range| {
                let local = Pseudorange {
                    receive_time_sow: sample.elapsed_s,
                    pseudorange_m: range.pseudorange_m - C_LIGHT * offset_s,
                    ..range
                };
                let correction =
                    self.smooth_one(&local, sample.doppler_average_s) - local.pseudorange_m;
                Pseudorange {
                    pseudorange_m: range.pseudorange_m + correction,
                    ..range
                }
            })
            .collect()
    }

    pub fn reset_prn(&mut self, prn: u8) {
        self.states.remove(&prn);
    }

    pub fn reset(&mut self) {
        self.states.clear();
    }

    pub fn config(&self) -> &HatchConfig {
        &self.config
    }

    fn smooth_one(&mut self, pr: &Pseudorange, doppler_average_s: Option<f64>) -> f64 {
        let Some(prev) = self.states.get(&pr.prn).cloned() else {
            self.states.insert(pr.prn, initial_state(pr));
            return pr.pseudorange_m;
        };

        let dt = pr.receive_time_sow - prev.last_receive_time_sow;
        if dt <= 0.0
            || dt > self.config.max_gap_s
            || !dt.is_finite()
            || doppler_average_s.is_some_and(|window| (dt - window).abs() > 1e-9)
        {
            self.states.insert(pr.prn, initial_state(pr));
            return pr.pseudorange_m;
        }

        // A trailing mean already integrates this interval. Averaging it
        // with the previous mean introduces a half-epoch lag under motion.
        let doppler_avg_hz = if doppler_average_s.is_some() {
            pr.doppler_hz
        } else {
            0.5 * (prev.last_doppler_hz + pr.doppler_hz)
        };
        let carrier_delta_m = -self.wavelength_m * doppler_avg_hz * dt;
        let predicted = prev.smoothed_pseudorange_m + carrier_delta_m;
        let divergence_m = pr.pseudorange_m - predicted;
        if divergence_m.abs() > self.config.divergence_reset_threshold_m {
            self.states.insert(pr.prn, initial_state(pr));
            return pr.pseudorange_m;
        }

        let count = (prev.count + 1).min(self.config.window_epochs.max(1));
        let alpha = 1.0 / count as f64;
        let smoothed = alpha * pr.pseudorange_m + (1.0 - alpha) * predicted;
        self.states.insert(
            pr.prn,
            HatchState {
                smoothed_pseudorange_m: smoothed,
                last_receive_time_sow: pr.receive_time_sow,
                last_doppler_hz: pr.doppler_hz,
                count,
            },
        );
        smoothed
    }
}

fn initial_state(pr: &Pseudorange) -> HatchState {
    HatchState {
        smoothed_pseudorange_m: pr.pseudorange_m,
        last_receive_time_sow: pr.receive_time_sow,
        last_doppler_hz: pr.doppler_hz,
        count: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integrate_the_current_doppler_window_once_and_reset_after_a_missing_window() {
        let mut smoother = HatchSmoother::new(HatchConfig::default());
        let mut update = |elapsed_s, range_m, rate_mps: f64| {
            let sample = SampleTime {
                elapsed_s,
                doppler_average_s: Some(1.),
            };
            let obs = pseudorange(
                1,
                range_m,
                200. + elapsed_s,
                -rate_mps * GPS_L1_HZ / C_LIGHT,
            );
            smoother.smooth_epoch_at(&[obs], sample, 0.)[0].pseudorange_m
        };
        assert_eq!(update(0., 20_000_000., -10.), 20_000_000.);
        assert!((update(1., 20_000_014., 10.) - 20_000_012.).abs() < 1e-7);
        assert_eq!(update(3., 20_000_028., 4.), 20_000_028.);
    }

    #[test]
    fn anchor_shift_keeps_the_hatch_arc_and_real_divergence_still_resets_it() {
        let mut smoother = HatchSmoother::new(HatchConfig::default());
        let time = |elapsed_s| SampleTime {
            elapsed_s,
            doppler_average_s: None,
        };
        let base = 20_000_000.;
        let shift = 0.002;
        let first = pseudorange(1, base, 604_799.5, 0.);
        let next = pseudorange(1, base + C_LIGHT * shift + 6., 0.502, 0.);
        let jump = pseudorange(1, base + 200., 1.5, 0.);
        assert_eq!(
            smoother.smooth_epoch_at(&[first], time(10.), 0.)[0].pseudorange_m,
            base
        );
        let smoothed = smoother.smooth_epoch_at(&[next], time(11.), shift)[0];
        assert_eq!(smoothed.receive_time_sow, next.receive_time_sow);
        assert_eq!(smoothed.transmit_time_sow, next.transmit_time_sow);
        assert!((smoothed.pseudorange_m - next.pseudorange_m + 3.).abs() < 1e-7);
        assert_eq!(
            smoother.smooth_epoch_at(&[jump], time(12.), 0.)[0].pseudorange_m,
            jump.pseudorange_m
        );
    }

    #[test]
    fn test_hatch_smoother_follows_doppler_integrated_range() {
        let mut smoother = HatchSmoother::new(HatchConfig {
            window_epochs: 10,
            max_gap_s: 2.0,
            divergence_reset_threshold_m: 1_000.0,
            ..Default::default()
        });
        let first = pseudorange(1, 20_000_000.0, 100.0, -1_000.0);
        let second = pseudorange(1, 20_000_190.0, 101.0, -1_000.0);

        let out0 = smoother.smooth_epoch(&[first]);
        let out1 = smoother.smooth_epoch(&[second]);

        assert_eq!(out0[0].pseudorange_m, first.pseudorange_m);
        let lambda_m = C_LIGHT / GPS_L1_HZ;
        let predicted = first.pseudorange_m + lambda_m * 1_000.0;
        let expected = 0.5 * second.pseudorange_m + 0.5 * predicted;
        assert!((out1[0].pseudorange_m - expected).abs() < 1e-6);
    }

    #[test]
    fn test_hatch_smoother_keeps_prn_states_independent() {
        let mut smoother = HatchSmoother::new(HatchConfig::default());
        let out0 = smoother.smooth_epoch(&[
            pseudorange(1, 10_000.0, 10.0, 0.0),
            pseudorange(2, 20_000.0, 10.0, 0.0),
        ]);
        let out1 = smoother.smooth_epoch(&[
            pseudorange(1, 10_002.0, 11.0, 0.0),
            pseudorange(2, 20_006.0, 11.0, 0.0),
        ]);

        assert_eq!(out0[0].pseudorange_m, 10_000.0);
        assert_eq!(out0[1].pseudorange_m, 20_000.0);
        assert_eq!(out1[0].pseudorange_m, 10_001.0);
        assert_eq!(out1[1].pseudorange_m, 20_003.0);
    }

    #[test]
    fn test_hatch_smoother_resets_on_gap_or_divergence() {
        let mut smoother = HatchSmoother::new(HatchConfig {
            window_epochs: 10,
            max_gap_s: 1.0,
            divergence_reset_threshold_m: 10.0,
            ..Default::default()
        });
        smoother.smooth_epoch(&[pseudorange(1, 10_000.0, 10.0, 0.0)]);
        let gap = smoother.smooth_epoch(&[pseudorange(1, 10_050.0, 12.0, 0.0)]);
        assert_eq!(gap[0].pseudorange_m, 10_050.0);

        let normal = smoother.smooth_epoch(&[pseudorange(1, 10_052.0, 12.5, 0.0)]);
        assert_eq!(normal[0].pseudorange_m, 10_051.0);
        let divergent = smoother.smooth_epoch(&[pseudorange(1, 10_200.0, 13.0, 0.0)]);
        assert_eq!(divergent[0].pseudorange_m, 10_200.0);
    }

    fn pseudorange(
        prn: u8,
        pseudorange_m: f64,
        receive_time_sow: f64,
        doppler_hz: f64,
    ) -> Pseudorange {
        Pseudorange {
            prn,
            pseudorange_m,
            transmit_time_sow: receive_time_sow - 0.075,
            receive_time_sow,
            cn0_db_hz: 45.0,
            doppler_hz,
            tracking_jitter_chips: 0.0,
        }
    }
}

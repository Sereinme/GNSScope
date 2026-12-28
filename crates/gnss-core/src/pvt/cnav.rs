//! Optional candidates for the standalone CNAV receivers. The free-running
//! file clock has a fixed origin, so no L1 integer-ms or clock rebasing applies.
use super::{
    continuous::{smoothed_solution_is_acceptable, SampleTime},
    solver::l2c_acceptable,
    GpsTime, HatchConfig, HatchSmoother, PositionVelocityKalman, Pseudorange, PvtSolution,
    VelocitySolution,
};
use crate::receiver::CnavConfig;

/// Keep the original fits alongside the selected output. With Kalman selected,
/// satellite diagnostics still refer to the WLS measurement used for the update.
#[derive(Clone, Debug, Default)]
pub struct CnavCandidates {
    pub raw: Option<PvtSolution>,
    pub smoothed: Option<PvtSolution>,
    pub kalman_selected: bool,
}

#[derive(Default)]
pub(crate) struct CnavPvt {
    pub clock: Option<(u64, GpsTime)>,
    hatch: Option<HatchSmoother>,
    kalman: FixFilter,
    previous: Option<f64>,
    segments: [Option<u64>; 32],
}

#[derive(Default)]
pub(crate) struct Output {
    pub solution: Option<PvtSolution>,
    pub velocity: Option<VelocitySolution>,
    pub candidates: Option<Box<CnavCandidates>>,
}

impl CnavPvt {
    pub fn solve(
        &mut self,
        config: CnavConfig,
        time_and_rf: (f64, f64),
        ranges: &[Pseudorange],
        segments: impl Iterator<Item = (u8, u64)>,
        wls: impl Fn(&[Pseudorange]) -> PvtSolution,
        velocity: impl FnOnce(&PvtSolution) -> Option<VelocitySolution>,
    ) -> Output {
        let (elapsed_s, carrier_hz) = time_and_rf;
        let min = config.quality.min_fix_satellites;
        let mut output = Output::default();
        if config.hatch || config.kalman {
            output.candidates = Some(Box::default());
        }
        let Some(mut position) = (ranges.len() >= min)
            .then(|| wls(ranges))
            .filter(|p| p.n_sats >= min && l2c_acceptable(p))
        else {
            self.previous = None;
            self.hatch = None;
            self.kalman = FixFilter::default();
            return output;
        };
        if let Some(candidates) = &mut output.candidates {
            candidates.raw = Some(position.clone());
            let interval = f64::from(config.output_ms) * 0.001;
            let dt = self
                .previous
                .replace(elapsed_s)
                .map(|prev| elapsed_s - prev);
            if dt.is_none_or(|s| s <= 0. || s > interval + 1e-9) {
                self.hatch = None;
                self.kalman = FixFilter::default();
            }
            if config.hatch {
                let smoother = self.hatch.get_or_insert_with(|| {
                    HatchSmoother::at_carrier(
                        HatchConfig {
                            max_gap_s: interval + 1e-9,
                            ..Default::default()
                        },
                        carrier_hz,
                    )
                });
                let mut current = [None; 32];
                for (prn, segment) in segments {
                    if position.used_prns.contains(&prn) {
                        current[usize::from(prn - 1)] = Some(segment);
                    }
                }
                for (i, &id) in current.iter().enumerate() {
                    if id.is_none() || id != self.segments[i] {
                        smoother.reset_prn(i as u8 + 1);
                    }
                }
                self.segments = current;
                let smooth = smoother.smooth_epoch_at(
                    ranges,
                    SampleTime {
                        elapsed_s,
                        doppler_average_s: dt.filter(|_| config.average_doppler),
                    },
                    0.,
                );
                // Retain the original range eligibility and RAIM decision.
                // A fresh arc with no correction has only a raw candidate.
                if smooth
                    .iter()
                    .zip(ranges)
                    .any(|(s, r)| s.pseudorange_m != r.pseudorange_m)
                {
                    let p = wls(&smooth);
                    if p.used_prns == position.used_prns
                        && l2c_acceptable(&p)
                        && smoothed_solution_is_acceptable(&position, &p, smoother.config())
                    {
                        candidates.smoothed = Some(p.clone());
                        position = p;
                    }
                }
            }
        }
        output.velocity = velocity(&position);
        // A filter may neither manufacture a missing velocity nor bridge a
        // failed epoch. The time input is monotonic across GPS week rollover.
        if let Some(candidates) = output.candidates.as_mut().filter(|_| config.kalman) {
            candidates.kalman_selected =
                self.kalman
                    .apply(elapsed_s, &mut position, &mut output.velocity);
        }
        output.solution = Some(position);
        output
    }
}

/// Standalone receivers filter only consecutive, qualified position/velocity
/// pairs. Keep the satellite diagnostics from the underlying WLS measurement.
#[derive(Default)]
pub(crate) struct FixFilter(Option<PositionVelocityKalman>);

impl FixFilter {
    pub(crate) fn apply(
        &mut self,
        elapsed_s: f64,
        position: &mut PvtSolution,
        velocity: &mut Option<VelocitySolution>,
    ) -> bool {
        let filtered = velocity
            .as_ref()
            .and_then(|v| {
                self.0
                    .get_or_insert_with(|| PositionVelocityKalman::new(Default::default()))
                    .update(elapsed_s, position, Some(v))
            })
            .filter(|k| {
                k.converged
                    && k.clock_bias_s.abs() <= 0.05
                    && (-1000.0..=20_000.0).contains(&k.lla[2])
                    && k.ecef
                        .iter()
                        .chain(&k.lla)
                        .chain(&k.enu_velocity_mps)
                        .all(|x| x.is_finite())
                    && k.ecef_velocity_mps.iter().all(|x| x.abs() < 1000.)
                    && (k.clock_drift_sps * 299_792_458.).abs() < 3000.
            });
        if let (Some(k), Some(v)) = (filtered, velocity) {
            position.ecef = k.ecef;
            position.lla = k.lla;
            position.clock_bias_s = k.clock_bias_s;
            v.ecef_velocity_mps = k.ecef_velocity_mps;
            v.enu_velocity_mps = k.enu_velocity_mps;
            v.clock_drift_sps = k.clock_drift_sps;
            v.clock_drift_mps = k.clock_drift_sps * 299_792_458.;
            true
        } else {
            self.0 = None;
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranges(sow: f64, offset: f64, doppler_hz: f64) -> Vec<Pseudorange> {
        (1..=5)
            .map(|prn| Pseudorange {
                prn,
                pseudorange_m: 22_000_000. + offset,
                transmit_time_sow: (sow - 0.07).rem_euclid(604800.),
                receive_time_sow: sow,
                cn0_db_hz: 45.,
                tracking_jitter_chips: 0.,
                doppler_hz,
            })
            .collect()
    }

    fn fit(obs: &[Pseudorange]) -> PvtSolution {
        PvtSolution {
            ecef: [6_378_137., obs[0].pseudorange_m - 22_000_000., 0.],
            gdop: 2.,
            n_sats: 4,
            used_prns: vec![1, 2, 3, 4],
            excluded_prns: vec![5],
            converged: true,
            residuals_m: vec![0.; 4],
            ..Default::default()
        }
    }

    #[test]
    fn hatch_uses_each_carrier_and_monotonic_time_across_week_and_arc_changes() {
        for rf in [1_227_600_000., 1_176_450_000.] {
            for average_doppler in [false, true] {
                let mut state = CnavPvt::default();
                let cfg = CnavConfig {
                    hatch: true,
                    average_doppler,
                    ..CnavConfig::l2c()
                };
                let mut step = |time, sow, offset, hz, segment| {
                    let observations = ranges(sow, offset, hz);
                    let output = state.solve(
                        cfg,
                        (time, rf),
                        &observations,
                        (1..=5).map(|p| (p, segment)),
                        fit,
                        |_| None,
                    );
                    let options = output.candidates.unwrap();
                    assert_eq!(options.raw.unwrap().ecef[1], offset);
                    assert!(!options.kalman_selected && output.velocity.is_none());
                    options.smoothed.map(|p| p.ecef[1])
                };
                assert!(step(7.8, 604799.9, 0., 0., 0).is_none());
                let smoothed = step(8., 0.1, 12., -200., 0).unwrap();
                let rate = if average_doppler { 200. } else { 100. };
                let expected = (12. + 0.2 * rate * 299_792_458. / rf) / 2.;
                assert!((smoothed - expected).abs() < 1e-7);
                assert!(step(8.2, 0.3, 13., -100., 1).is_none());
                assert!(step(8.6, 0.7, 19., -100., 1).is_none());
            }
        }
    }

    #[test]
    fn hatch_cannot_change_exclusions_or_raise_the_residual_beyond_the_margin() {
        let config = CnavConfig {
            hatch: true,
            ..CnavConfig::l5()
        };
        for change_prns in [false, true] {
            let mut state = CnavPvt::default();
            for (t, offset) in [(1., 0.), (1.2, 10.)] {
                let r = ranges(t, offset, 0.);
                let output = state.solve(
                    config,
                    (t, 1_176_450_000.),
                    &r,
                    (1..=5).map(|p| (p, 0)),
                    |obs| {
                        let mut p = fit(obs);
                        if obs[0].pseudorange_m != r[0].pseudorange_m {
                            if change_prns {
                                p.used_prns[3] = 5;
                                p.excluded_prns[0] = 4;
                            } else {
                                p.residuals_m.fill(2.01);
                                p.residual_rms_m = 2.01;
                            }
                        }
                        p
                    },
                    |_| None,
                );
                assert!(output.candidates.unwrap().smoothed.is_none());
                assert_eq!(output.solution.unwrap().ecef[1], offset);
            }
        }
    }

    #[test]
    fn kalman_requires_velocity_and_resets_on_rejected_velocity_or_missing_fix() {
        let mut state = CnavPvt::default();
        let config = CnavConfig {
            kalman: true,
            ..CnavConfig::l5()
        };
        let mut step = |time, offset, valid, velocity: bool| {
            let r = if valid {
                ranges(time, offset, 0.)
            } else {
                vec![]
            };
            let output = state.solve(
                config,
                (time, 1_176_450_000.),
                &r,
                (1..=5).map(|p| (p, 0)),
                fit,
                |_| {
                    velocity.then_some(VelocitySolution {
                        converged: true,
                        ..Default::default()
                    })
                },
            );
            let c = output.candidates.unwrap();
            assert_eq!(c.kalman_selected, valid && velocity);
            assert_eq!(output.velocity.is_some(), valid && velocity);
            assert_eq!(c.raw.is_some(), valid);
            output.solution.map(|p| p.ecef[1])
        };
        assert_eq!(step(1., 0., true, true), Some(0.));
        assert!(step(1.2, 10., true, true).unwrap() < 10.);
        assert_eq!(step(1.4, 20., true, false), Some(20.));
        assert_eq!(step(1.6, 30., true, true), Some(30.));
        assert_eq!(step(1.8, 40., false, true), None);
        assert_eq!(step(2., 50., true, true), Some(50.));
    }
}

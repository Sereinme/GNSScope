use super::{channel::Channel, Bdt, Epoch, Range, RangeStatus, C, RF};
use crate::{
    nav::b1i::Broadcast,
    pvt::{
        solver::{l2c_acceptable, solve_b1i},
        velocity::{solve_at_wavelength, RangeRateModel},
        DopplerVelocityObservation, Pseudorange, SatPos,
    },
};
use std::collections::BTreeMap;

pub(super) struct Solver {
    fs: f64,
    raim: bool,
    filter: Option<crate::pvt::FixFilter>,
    spacing_chips: f64,
    clock: Option<(u64, Bdt)>,
}

fn propagate(b: &Broadcast, code: Bdt) -> Option<(Bdt, SatPos)> {
    let mut t = code;
    for _ in 0..3 {
        let correction = b.position(t)?.clock_correction_s;
        if correction.abs() > 0.01 {
            return None;
        }
        t = code.offset(-correction)?;
    }
    Some((t, b.position(t)?))
}

impl Solver {
    pub fn new(front: super::component::Config) -> Self {
        let fs = f64::from(front.sample_rate_hz);
        Self {
            fs,
            raim: front.raim,
            filter: front.kalman.then(Default::default),
            spacing_chips: 2. * f64::from(front.tap_samples()) * 2_046_000. / fs,
            clock: None,
        }
    }

    fn receiver_time(&mut self, sample: u64, times: &[Option<Bdt>]) -> Option<Bdt> {
        // Bootstrap from the median, not the first channel to finish. A common
        // 100 ms offset keeps both MEO and GEO delays in range. WLS estimates
        // the actual receiver clock. Advance it by sample count thereafter.
        let mut valid: Vec<_> = times.iter().flatten().copied().collect();
        if valid.is_empty() {
            self.clock = None;
            return None;
        }
        valid.sort_by(|a, b| a.week.cmp(&b.week).then(a.sow.total_cmp(&b.sow)));
        let median = valid[valid.len() / 2];
        if let Some((at, t)) = self.clock {
            let rx = t.offset((sample - at) as f64 / self.fs)?;
            if (0.035..0.165).contains(&rx.difference(median)) {
                return Some(rx);
            }
            // A minority outlier must not move an established clock.
            if valid.len() < 4
                || valid
                    .iter()
                    .filter(|v| v.difference(median).abs() < 0.07)
                    .count()
                    <= valid.len() / 2
            {
                return Some(rx);
            }
        }
        let rx = median.offset(0.1)?;
        // Even single-satellite diagnostics need a stable time origin, or
        // restarting the clock at every epoch would force a constant range.
        self.clock = Some((sample, rx));
        Some(rx)
    }

    pub fn epoch(&mut self, sample: u64, channels: &[Channel]) -> Epoch {
        let (observations, times): (Vec<_>, Vec<_>) =
            channels.iter().map(|c| c.snapshot(sample)).unzip();
        let receiver_time = self.receiver_time(sample, &times);
        let mut e = Epoch {
            sample,
            receiver_time,
            system_time: None,
            observations,
            position: None,
            velocity: None,
        };
        // Restore the filter only when this epoch has a qualified fix.
        let mut filter = self.filter.take();
        if filter.is_some() {
            self.filter = Some(Default::default());
        }
        let Some(rx) = receiver_time else { return e };
        let mut ranges = vec![];
        let mut velocities = vec![];
        let mut satellites = BTreeMap::new();
        for ((row, channel), time) in e.observations.iter_mut().zip(channels).zip(times) {
            let (Some(code), Some(b), Some(cn0_db_hz), Some(doppler_hz)) =
                (time, channel.broadcast(), row.cn0_db_hz, row.doppler_hz)
            else {
                continue;
            };
            let delay = rx.difference(code);
            if !(0.035..0.165).contains(&delay) {
                continue;
            }
            let Some((transmit, satellite)) = propagate(b, code) else {
                row.status = RangeStatus::Stale;
                continue;
            };
            let prn = row.key.prn();
            let pseudorange_m = delay * C;
            row.status = RangeStatus::Available;
            row.range = Some(Range {
                transmit,
                satellite,
                pseudorange_m,
            });
            ranges.push(Pseudorange {
                prn,
                pseudorange_m,
                transmit_time_sow: transmit.sow,
                receive_time_sow: rx.sow,
                cn0_db_hz,
                doppler_hz,
                tracking_jitter_chips: channel.jitter_chips(),
            });
            satellites.insert(prn, (satellite, b.ionosphere()));
            let at = |delta| transmit.offset(delta).and_then(|t| b.position(t));
            if let (Some(left), Some(right)) = (at(-0.5), at(0.5)) {
                velocities.push(DopplerVelocityObservation {
                    prn,
                    doppler_hz,
                    cn0_db_hz,
                    satellite_ecef: satellite.ecef,
                    satellite_velocity_mps: std::array::from_fn(|i| right.ecef[i] - left.ecef[i]),
                    satellite_clock_drift_sps: right.clock_correction_s - left.clock_correction_s,
                    line_of_sight: [0.; 3],
                });
            }
        }
        if satellites.len() < 4 {
            return e;
        }
        let mut p = solve_b1i(&ranges, &satellites, self.spacing_chips, self.raim);
        if !l2c_acceptable(&p) {
            return e;
        }
        for row in &mut e.observations {
            row.used = p.used_prns.contains(&row.key.prn());
        }
        velocities.retain(|s| p.used_prns.contains(&s.prn));
        for s in &mut velocities {
            s.line_of_sight = std::array::from_fn(|i| s.satellite_ecef[i] - p.ecef[i]);
        }
        let v = solve_at_wavelength(&velocities, p.ecef, C / RF, RangeRateModel::B1i);
        if v.converged && v.residuals_mps.iter().all(|r| r.abs() < 2.) {
            e.velocity = Some(v);
        }
        if let Some(f) = &mut filter {
            f.apply(sample as f64 / self.fs, &mut p, &mut e.velocity);
        }
        self.filter = filter;
        e.system_time = rx.offset(-p.clock_bias_s);
        e.position = Some(p);
        e
    }
}

#[test]
fn common_clock_survives_week_rollover_and_a_minority_outlier() {
    let cfg = super::component::Config::new(super::SignalKey::b1i(1).unwrap(), 6_250_000);
    let mut solver = Solver::new(cfg);
    let t = Bdt {
        week: 608,
        sow: 604799.85,
    };
    let first = solver.receiver_time(0, &[Some(t)]).unwrap();
    let later = t.offset(0.199).unwrap();
    let wrong = Bdt { week: 608, ..later };
    let rx = solver
        .receiver_time(1250000, &[Some(wrong), Some(later), None, Some(later)])
        .unwrap();
    assert_eq!(rx.week, 609);
    assert!((rx.difference(first) - 0.2).abs() < 1e-9);
    assert!((rx.difference(later) - 0.101).abs() < 1e-9);
    assert!(solver.receiver_time(2500000, &[None]).is_none());
    assert_eq!(
        solver.receiver_time(3750000, &[Some(wrong)]),
        wrong.offset(0.1)
    );
}

use super::*;
use crate::pvt::{
    normalize_gps_time,
    satpos::cnav_position_with_isc,
    solver::solve_l5,
    velocity::{solve_at_wavelength, RangeRateModel},
    CnavPvt, DopplerVelocityObservation, Pseudorange,
};
use std::collections::BTreeMap;
const C: f64 = 299_792_458.;

pub(super) fn epoch(
    sample: u64,
    tracks: &mut [track::Track],
    events: Vec<Event>,
    pvt: &mut CnavPvt,
    policy: HealthPolicy,
    config: CnavConfig,
    correction_s: f64,
) -> Epoch {
    let quality = config.quality;
    let clock = &mut pvt.clock;
    let mut e = Epoch {
        sample,
        channels: tracks
            .iter_mut()
            .map(|t| t.snapshot(sample, correction_s))
            .collect(),
        events,
        solution: None,
        velocity: None,
        candidates: None,
        gps_time: None,
        receiver_time: clock.and_then(|(at, t)| {
            normalize_gps_time(
                t.week,
                t.sow + (sample - at) as f64 / FS as f64 + correction_s,
            )
        }),
    };
    let mut ranges = vec![];
    let mut satellites = BTreeMap::new();
    let pages: Vec<_> = tracks.iter().map(|t| t.nav.ephemeris()).collect();
    let mut rates = vec![];
    for (row, nav) in e.channels.iter_mut().zip(&pages) {
        let (Some(code), Some(nav)) = (row.code_time, nav) else {
            continue;
        };
        // The measured code epoch is Q5, even though the message came from I5.
        let Some(isc) = nav.isc_l5q else { continue };
        if !policy.admits(row.health, row.l1_health)
            || !row.cn0_dbhz.is_finite()
            || row.cn0_dbhz < quality.min_range_cn0_dbhz
            || row.coherent < config.min_coherence
            || row.cn0_dbhz < config.min_tracking_cn0
            || !(5000.0..5300.0).contains(&nav.eph.sqrt_a)
        {
            continue;
        }
        let at = |t| cnav_position_with_isc(nav, t, isc);
        let mut tx = code.sow;
        for _ in 0..3 {
            tx = code.sow - at(tx).clock_correction_s;
        }
        let sat = at(tx);
        if !sat.ecef.iter().all(|x| x.is_finite()) || sat.clock_correction_s.abs() > 0.01 {
            continue;
        }
        if clock.is_none() {
            e.receiver_time = normalize_gps_time(code.week, tx + nav.eph.sqrt_a.powi(2) / C);
            *clock = e.receiver_time.map(|r| (sample, r));
        }
        let Some(rx) = e.receiver_time else { continue };
        let weeks = (i32::from(rx.week) - i32::from(code.week) + 4096).rem_euclid(8192) - 4096;
        let dt = f64::from(weeks) * 604800. + (rx.sow - code.sow);
        if !(0.025..0.15).contains(&dt) {
            continue;
        }
        row.pseudorange_m = Some(dt * C);
        ranges.push(Pseudorange {
            prn: row.prn,
            pseudorange_m: dt * C,
            transmit_time_sow: tx.rem_euclid(604800.),
            receive_time_sow: rx.sow,
            cn0_db_hz: row.cn0_dbhz,
            tracking_jitter_chips: 0.,
            doppler_hz: row.doppler_hz,
        });
        satellites.insert(row.prn, (sat, &nav.iono));
        let (a, b) = (at(tx - 0.5), at(tx + 0.5));
        rates.push(DopplerVelocityObservation {
            prn: row.prn,
            doppler_hz: row.doppler_hz,
            cn0_db_hz: row.cn0_dbhz,
            satellite_ecef: sat.ecef,
            line_of_sight: [0.; 3],
            satellite_velocity_mps: std::array::from_fn(|i| b.ecef[i] - a.ecef[i]),
            satellite_clock_drift_sps: b.clock_correction_s - a.clock_correction_s,
        });
    }
    let output = pvt.solve(
        config,
        (sample as f64 / FS as f64 + correction_s, RF),
        &ranges,
        e.channels.iter().map(|r| (r.prn, r.segment)),
        |input| solve_l5(input, &satellites, config),
        |p| {
            rates.retain(|r| p.used_prns.contains(&r.prn));
            for r in &mut rates {
                r.line_of_sight = std::array::from_fn(|i| r.satellite_ecef[i] - p.ecef[i]);
            }
            let v = solve_at_wavelength(&rates, p.ecef, C / RF, RangeRateModel::L2c);
            (v.converged
                && v.residuals_mps
                    .iter()
                    .all(|r| r.abs() < quality.max_velocity_residual_mps))
            .then_some(v)
        },
    );
    e.gps_time = output.solution.as_ref().and_then(|p| {
        let r = e.receiver_time?;
        normalize_gps_time(r.week, r.sow - p.clock_bias_s)
    });
    e.solution = output.solution;
    e.velocity = output.velocity;
    e.candidates = output.candidates;
    e
}

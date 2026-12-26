use super::*;
use crate::nav::ephemeris::{Ephemeris, IonoParams};
use crate::pvt::solver::l2c_acceptable as acceptable;
use crate::pvt::{atmosphere::saastamoinen_trop, coords::WGS84_A, SatPos};

fn iono() -> IonoParams {
    IonoParams {
        valid: true,
        alpha: [0.0; 4],
        beta: [0.0; 4],
    }
}

#[test]
fn sunday_last_frame_slip_and_reacquisition() {
    let mut s = Symbol {
        profile: vec![],
        prn: 1,
        sample: 599.0 * SYMBOL * FS,
        soft: 1.0,
        doppler_hz: 0.0,
        cn0_dbhz: 40.0,
        locked: true,
        cl_locked: true,
        cl_phase: Some(74),
        ratio: 22.0,
        segment: 0,
    };
    let mut a = Arc::new(&s);
    a.count = 600;
    let mut frame = Frame {
        prn: 1,
        message_type: 10,
        start_sample: 0.0,
        next_tow_s: 0,
        bits: [0; 300],
    };
    for (i, b) in frame.bits[38..51].iter_mut().enumerate() {
        *b = ((4097 >> (12 - i)) & 1) as u8;
    }
    a.accept(frame);
    let end = 12 * SAMPLE_RATE;
    let t = a.row(end, &VecDeque::new()).0.transmit_time.unwrap();
    assert_eq!(
        t,
        GpsTime {
            week: 4098,
            sow: 0.0
        }
    );
    assert!(
        (difference(
            t,
            GpsTime {
                week: 4097,
                sow: WEEK - 0.08
            }
        ) - 0.08)
            .abs()
            < 1e-9
    );
    a.last.cl_phase = Some(73);
    assert!(a.row(end, &VecDeque::new()).0.transmit_time.is_none());
    s.segment += 1;
    s.sample = end as f64;
    a.push(&s);
    assert!(a
        .row(end + PERIOD, &VecDeque::new())
        .0
        .transmit_time
        .is_none());
    assert_eq!(a.frames, 1);
    assert!(a.frame.is_none());
}

// CRC-bearing MT10, MT11 and MT30 from the G28 decoder test vector. Feed
// real coded symbols so the loss test starts with a populated decoder.
fn decoded_arc() -> Arc {
    let pages = [
        "8b70a25cd13064c06cca0074002002ac12e2bfff7f86310c29e00214f763eb6a7c0a042fb58",
        "8b70b25ce0ca38fc228389ce0aa9a08ff0cbbff600039ffb83601523002e3effc0f805d1474",
        "8b71e25cf0c075732991abd2805e2801ec0ffa0337fcdfe90b03fffe2e06fef883000736215",
    ];
    let mut s = Symbol {
        profile: vec![],
        prn: 28,
        sample: 4_300_000_001.25,
        soft: 1.0,
        doppler_hz: 0.0,
        cn0_dbhz: 41.0,
        locked: true,
        cl_locked: true,
        cl_phase: Some(0),
        ratio: 32.0,
        segment: 2,
    };
    let mut arc = Arc::new(&s);
    let mut register = 37u8;
    for digit in pages.into_iter().flat_map(str::chars) {
        for shift in (0..4).rev() {
            register = (register << 1) | ((digit.to_digit(16).unwrap() >> shift) as u8 & 1);
            for mask in [0o117, 0o155] {
                s.soft = 2.0 * f64::from((register & mask).count_ones() & 1) - 1.0;
                s.cl_phase = Some((arc.count % 75) as u8);
                arc.push(&s);
                s.sample += PERIOD as f64;
            }
        }
    }
    assert!(arc.decoder.ephemeris().is_some());
    arc
}

#[test]
fn missing_complete_symbol_expires_navigation_until_new_frames() {
    let mut arc = decoded_arc();
    let empty = VecDeque::new();
    let end = symbol_end(arc.last.sample);
    let deadline = end + PERIOD;
    let (tail, eph) = arc.row(deadline - 1, &empty);
    assert!(tail.locked && tail.cl_locked && tail.ephemeris && eph.is_some());
    let mut new_symbol = arc.last.clone();
    for now in [deadline, deadline + SAMPLE_RATE] {
        let (lost, eph) = arc.row(now, &empty);
        assert!(!lost.locked && !lost.cl_locked && lost.cl_phase.is_none());
        assert!(lost.doppler_hz.is_nan() && lost.cn0_dbhz.is_nan());
        assert_eq!((lost.frames, lost.message_type), (3, Some(30)));
        assert!(!lost.ephemeris && eph.is_none() && arc.decoder.ephemeris().is_none());
        assert!(lost.week.is_none() && lost.toe_s.is_none() && lost.transmit_time.is_none());
        assert!(lost.next_tow_s.is_none() && lost.frame_start_sample.is_none());
        let state = epoch(
            now,
            vec![lost],
            &BTreeMap::new(),
            &mut CnavPvt::default(),
            CnavConfig::l2c(),
            0.,
        );
        assert_eq!(state.status, "tracking");
        assert!(state.channels[0].measurement.is_none() && state.solution.is_none());
    }
    new_symbol.segment += 1;
    new_symbol.sample = (deadline + SAMPLE_RATE) as f64 + 0.25;
    arc.push(&new_symbol);
    let (recovered, eph) = arc.row(symbol_end(new_symbol.sample), &empty);
    assert!(recovered.locked && recovered.segment == new_symbol.segment);
    assert_eq!((recovered.frames, recovered.message_type), (3, Some(30)));
    assert!(eph.is_none() && !recovered.ephemeris && recovered.transmit_time.is_none());
    assert_eq!(arc.count, 1);
}

#[test]
fn rounded_doppler_boundary_and_pending_dll_correction() {
    let mut arc = decoded_arc();
    arc.last.doppler_hz = -6000.0;
    let nominal = symbol_end(arc.last.sample) + PERIOD;
    assert!(arc.row(nominal, &VecDeque::new()).0.locked);
    assert!(!arc.row(nominal + 1, &VecDeque::new()).0.locked);

    let mut arc = decoded_arc();
    arc.last.sample += 0.2;
    let mut next = arc.last.clone();
    next.sample += PERIOD as f64 + 0.1;
    next.cl_phase = Some(0);
    let boundary = symbol_end(next.sample) - 1;
    let pending = VecDeque::from([next.clone()]);
    assert!(arc.row(boundary, &pending).0.ephemeris);
    arc.push(&next);
    assert!(arc.row(boundary + 1, &VecDeque::new()).0.ephemeris);
}

#[test]
fn wrong_cl_segment_and_inconsistent_common_receive_time_veto_ranges() {
    let mut arc = decoded_arc();
    let end = symbol_end(arc.last.sample);
    let empty = VecDeque::new();
    let (row, eph) = arc.row(end, &empty);
    let tx = row.transmit_time.unwrap();
    let data = BTreeMap::from([(row.prn, (eph.unwrap(), 0.0))]);
    let measure = |r: Channel, week, travel| {
        let mut pvt = CnavPvt::default();
        pvt.clock = Some((
            end,
            GpsTime {
                week,
                sow: tx.sow + travel,
            },
        ));
        epoch(end, vec![r], &data, &mut pvt, CnavConfig::l2c(), 0.).channels[0].measurement
    };
    let valid = measure(row.clone(), tx.week, 0.08).unwrap();
    assert!((valid.pseudorange_m - 0.08 * C).abs() < 0.01);
    let mut stricter = CnavConfig::l2c();
    stricter.quality.min_range_cn0_dbhz = row.cn0_dbhz + 1.;
    let filtered = epoch(
        end,
        vec![row.clone()],
        &data,
        &mut CnavPvt::default(),
        stricter,
        0.,
    );
    assert!(filtered.channels[0].measurement.is_none());
    assert!(filtered.receiver_time.is_none());
    assert!(filtered.channels[0].locked && filtered.channels[0].ephemeris);
    for dt in [0.024, 0.151] {
        assert!(measure(row.clone(), tx.week, dt).is_none());
    }
    assert!(measure(row, tx.week + 1, 0.08).is_none());
    arc.last.cl_phase = Some(73);
    let (bad, eph) = arc.row(end, &empty);
    assert!(bad.transmit_time.is_none() && eph.is_none());
    assert!(measure(bad, tx.week, 0.08).is_none());
}

#[test]
fn cnav_rates_clock_and_week_crossover() {
    let a: f64 = 26_560_000.0;
    let e = CnavEphemeris {
        eph: Ephemeris {
            sqrt_a: a.sqrt(),
            toe: WEEK - 100.0,
            toc: WEEK - 100.0,
            af0: 2e-5,
            af1: 1e-11,
            tgd: 4e-9,
            ..Default::default()
        },
        a_dot: 0.02,
        delta_n_dot: 2e-12,
        isc_l2c: -1e-9,
        isc_l5i: None,
        isc_l5q: None,
        iono: iono(),
    };
    let sat = cnav_position(&e, 100.0);
    assert!((sat.ecef[0].hypot(sat.ecef[1]) - (a + 4.0)).abs() < 1e-6);
    assert!(
        (sat.eccentric_anomaly - ((3.986005e14 / a.powi(3)).sqrt() * 200.0 + 4e-8)).abs() < 1e-14
    );
    assert!((sat.clock_correction_s - (2e-5 + 2e-9 - 5e-9)).abs() < 1e-16);
    let mut eccentric = e;
    eccentric.eph.eccentricity = 0.01;
    eccentric.eph.m0 = 1.0;
    let other = cnav_position(&eccentric, 100.0);
    let rel = -4.442807633e-10 * 0.01 * (a + 4.0).sqrt() * other.eccentric_anomaly.sin();
    assert!((other.clock_correction_s - sat.clock_correction_s - rel).abs() < 1e-16);
}

#[test]
fn synthetic_sagnac_l2_delay_geometry_and_doppler() {
    synthetic_geometry(L2, |ranges, sats| {
        solve_l2c_with_loops(ranges, sats, CnavConfig::l2c())
    });
}

#[test]
fn synthetic_l5_geometry_and_doppler() {
    synthetic_geometry(1_176_450_000., |ranges, sats| {
        crate::pvt::solver::solve_l5(ranges, sats, CnavConfig::l5())
    });
}

fn synthetic_geometry(
    carrier: f64,
    solve: impl Fn(&[Pseudorange], &BTreeMap<u8, (SatPos, &IonoParams)>) -> PvtSolution,
) {
    let rx = [WGS84_A, 0.0, 0.0];
    let mut sats = BTreeMap::new();
    let params = iono();
    let mut ranges = Vec::new();
    let mut rates = Vec::new();
    let bias = 1_200_000.0;
    for (i, (az, el)) in [
        (0., 20.),
        (90., 35.),
        (180., 45.),
        (270., 25.),
        (110., 80.),
        (315., 55.),
    ]
    .into_iter()
    .enumerate()
    {
        let (az, el) = (f64::to_radians(az), f64::to_radians(el));
        let prn = i as u8 + 1;
        let los = [el.sin(), el.cos() * az.sin(), el.cos() * az.cos()];
        let r = 22_000_000.0 + i as f64 * 10_000.0;
        let ion = 299_792_458.0
            * 5e-9
            * (1.0 + 16.0 * (0.53 - el / std::f64::consts::PI).powi(3))
            * (1_575_420_000. / carrier).powi(2);
        let path = r + ion + saastamoinen_trop(0., 0., el);
        let (s, c) = (7.292_115_146_7e-5 * path / C).sin_cos();
        let [x, y, z] = std::array::from_fn(|j| rx[j] + r * los[j]);
        sats.insert(
            prn,
            (
                SatPos {
                    ecef: [c * x - s * y, s * x + c * y, z],
                    clock_correction_s: 0.0,
                    eccentric_anomaly: 0.0,
                },
                &params,
            ),
        );
        ranges.push(Pseudorange {
            prn,
            pseudorange_m: path + bias,
            transmit_time_sow: 100.0,
            receive_time_sow: 100.1,
            cn0_db_hz: 45.0,
            doppler_hz: 0.0,
            tracking_jitter_chips: 0.0,
        });
        rates.push(DopplerVelocityObservation {
            prn,
            line_of_sight: los,
            satellite_ecef: [x, y, z],
            satellite_velocity_mps: [0.; 3],
            satellite_clock_drift_sps: 0.0,
            doppler_hz: -(3.0 - 12.0 * los[2]) * carrier / C,
            cn0_db_hz: 45.0,
        });
    }
    let p = solve(&ranges, &sats);
    assert!(acceptable(&p));
    assert!(p.ecef.iter().zip(rx).all(|(a, b)| (a - b).abs() < 0.001));
    assert!((p.clock_bias_s * C - bias).abs() < 0.001);
    let v = solve_at_wavelength(&rates, rx, C / carrier, RangeRateModel::L2c);
    assert!((v.clock_drift_mps - 3.0).abs() < 1e-9);
    assert!((v.ecef_velocity_mps[2] - 12.0).abs() < 1e-9);
    assert!(!acceptable(&solve(&ranges[..3], &sats)));
    let same = sats[&1];
    sats.values_mut().for_each(|v| *v = same);
    assert!(!acceptable(&solve(&ranges, &sats)));
}

#[test]
fn moving_l2c_doppler_matches_rotated_range_differences() {
    use nalgebra::{Rotation3, Vector3};

    let rx = Vector3::new(-2.1e6, 4.4e6, 4.1e6);
    let velocity = Vector3::new(85.0, -47.0, 12.0);
    let drift = 3.25;
    let mut observations = Vec::new();
    for (xyz, vxyz) in [
        ([12e6, 11e6, 21e6], [-1800., 2400., -220.]),
        ([-11e6, 20e6, -13e6], [1500., 2200., 2100.]),
        ([-22e6, -4e6, 14e6], [-700., 2700., -330.]),
        ([-3e6, 25e6, 8e6], [2400., 800., -1600.]),
        ([4e6, -7e6, 25e6], [2000., -2100., -900.]),
        ([-14e6, 14e6, 18e6], [-2200., -1600., -450.]),
    ] {
        let sat = Vector3::from(xyz);
        let sv = Vector3::from(vxyz);
        // Independently rotate the moving satellite into the receive frame
        // at each endpoint, including the change in propagation time.
        let ranges = |dt: f64| {
            let r = rx + velocity * dt;
            let s = sat + sv * dt;
            let distance = (s - r).norm();
            let angle = -7.292_115_146_7e-5 * distance / C;
            let rotated = Rotation3::from_axis_angle(&Vector3::z_axis(), angle) * s;
            (distance, (rotated - r).norm())
        };
        let (before, rotated_before) = ranges(-0.5);
        let (after, rotated_after) = ranges(0.5);
        let correction = (rotated_after - after) - (rotated_before - before);
        assert!(correction.abs() > 1e-4);
        let los = (sat - rx).normalize();
        let rate = los.dot(&(sv - velocity)) + correction + drift;
        observations.push(DopplerVelocityObservation {
            prn: observations.len() as u8 + 1,
            line_of_sight: los.into(),
            satellite_ecef: xyz,
            satellite_velocity_mps: vxyz,
            satellite_clock_drift_sps: 0.0,
            doppler_hz: -rate * L2 / C,
            cn0_db_hz: 45.0,
        });
    }
    let result = solve_at_wavelength(&observations, rx.into(), C / L2, RangeRateModel::L2c);
    assert!(result.converged);
    assert!((Vector3::from(result.ecef_velocity_mps) - velocity).norm() < 1e-7);
    assert!((result.clock_drift_mps - drift).abs() < 1e-7);
    assert!(result.residuals_mps.iter().all(|r| r.abs() < 1e-7));
}

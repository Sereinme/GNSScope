use super::*;
use data::{Sample, Series};
use truth::{Truth, WEEK, gps};

const X: f64 = 6_378_137.;
const HEADER: &str = "gps_week,gps_sow,x_m,y_m,z_m\n";
fn read(input: &str) -> Result<Truth, usize> {
    Truth::read(input.as_bytes(), &AtomicBool::new(false))
}

#[test]
fn truth_parsing_is_strict_and_week_rollover_is_continuous() {
    let t = read(&format!(
        "\u{feff}{HEADER}1,604799,6378137,0,0\r\n2,1,6378137,4,0\n2,4,6378137,10,0"
    ))
    .unwrap();
    assert_eq!(t.at(None), None);
    assert_eq!(t.at(gps(2, 0.)), Some([X, 2., 0.]));
    assert_eq!(t.at(gps(2, 2.)), None);
    assert_eq!(t.at(gps(2, 4.)), Some([X, 10., 0.]));
    assert_eq!(t.at(gps(1, 604798.)), None);
    assert_eq!(t.at(gps(2, 4.001)), None);
    for text in [
        "1,1,1,2,3\n1,1,4,5,6",
        "2,1,1,2,3\n1,2,3,4,5",
        "1,604800,1,2,3",
        "1,NaN,1,2,3",
        "1,1,1,inf,3",
        "1,-1,1,2,3",
        "1,1,1,2",
        "1,1,0,0,0",
        "",
    ] {
        assert!(read(&format!("{HEADER}{text}")).is_err(), "{text}");
    }
    assert!(read("x_m,y_m,z_m\n1,2,3\n4,5,6").is_err());
    assert_eq!(
        read("x_m,y_m,z_m\n6378137,0,0").unwrap().at(None),
        Some([X, 0., 0.])
    );
    assert_eq!(truth::enu([X + 3., 1., 2.], [X, 0., 0.]), [1., 2., 3.]);
}

#[test]
fn dynamic_truth_uses_unique_named_columns_and_full_row_width() {
    let legacy = read(concat!(
        "sample,gps_week,gps_sow,x_m,y_m,z_m,vx_mps,vy_mps,vz_mps\r\n",
        "0,2435,116153.125,6378137,2,3,-8,-7,3\r\n"
    ))
    .unwrap();
    assert_eq!(legacy.at(gps(2435, 116153.125)), Some([X, 2., 3.]));
    let header = "z_m,sample,gps_sow,y_m,gps_week,x_m";
    let reordered = read(&format!("{header}\n3,0,1,2,1,6378137\n4,1,4,5,1,6378137")).unwrap();
    assert_eq!(reordered.at(gps(1, 1.)), Some([X, 2., 3.]));
    assert_eq!(reordered.at(gps(1, 2.)), None);
    for bad in [
        "gps_week,x_m,y_m,z_m",
        "gps_sow,x_m,y_m,z_m",
        "gps_week,gps_sow,x_m,y_m",
        "gps_week,gps_sow,x_m,y_m,z_m, x_m",
        "sample,sample,gps_week,gps_sow,x_m,y_m,z_m",
    ] {
        assert!(matches!(read(&format!("{bad}\n1,2,3")), Err(1)), "{bad}");
    }
    for row in ["3,0,1,2,1", "3,0,1,2,1,6378137,8"] {
        assert!(matches!(read(&format!("{header}\n{row}")), Err(2)));
    }
    assert_eq!(read("6378137,2,3").unwrap().at(None), Some([X, 2., 3.]));
}

fn prefs() -> Prefs {
    Prefs {
        ids: vec![2, 4, 6],
        base: Some(4),
        ..Prefs::default()
    }
}
fn series(east: f64) -> Series {
    let samples = (0..4)
        .map(|i| Sample {
            elapsed: i as f64,
            gps: gps(1, i as f64),
            pvt: true,
            xyz: Some([X, east, 0.]),
            height: Some(1.),
            ..Sample::default()
        })
        .collect();
    Series {
        samples,
        end: 4.,
        gap: 1.6,
        fix_gap: 1.6,
        ..Series::default()
    }
}

// At [X, y, 0] the local east axis is [-y, X, 0] / hypot(X, y).
// Our 3 m ECEF Y displacement also has a small up component.
fn check_equatorial_offset(row: &report::Row, y: f64) {
    let radius = X.hypot(y);
    let expected = [3. * X / radius, 0., 3. * y / radius, 3.];
    for (i, value) in expected.into_iter().enumerate() {
        let actual = row.stats[11 + i].unwrap();
        assert!((actual - value).abs() < 1e-14, "{i}: {actual} vs {value}");
    }
}

#[test]
fn one_run_requires_truth_and_two_runs_can_compare_after_restart() {
    let mut p = Prefs::default();
    assert!(!p.ready(true));
    p.ids.push(2);
    p.base = Some(2);
    let a = series(4.);
    assert!(p.ready(true));
    let truth = Truth::Static([X, 0., 0.]);
    let single = report::build(&[&a], &p, Some(&truth)).unwrap();
    assert_eq!(single.rows[0].matched, 4);
    assert_eq!(single.rows[0].stats[11], Some(4.));
    assert!(!p.ready(false)); // Cleared or session-only truth lost at restart.
    p.ids.push(4);
    let restored: Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert!(restored.ready(false));
    let b = series(1.);
    let pair = report::build(&[&a, &b], &restored, None).unwrap();
    check_equatorial_offset(&pair.rows[1], 4.);
    p.ids = (1..=8).collect();
    assert!(p.ready(false));
    p.ids.push(9);
    assert!(!p.ready(true));
}

#[test]
fn common_interval_pairs_only_real_samples_and_keeps_gaps() {
    let mut a = series(4.);
    let b = series(1.);
    let mut c = series(0.);
    c.end = 2.5;
    a.samples[1].xyz = None;
    a.samples[1].height = None;
    let mut p = prefs();
    let r = report::build(&[&a, &b, &c], &p, None).unwrap();
    assert_eq!(r.window, [0., 2.5]);
    check_equatorial_offset(&r.rows[0], 1.);
    assert_eq!(r.rows[1].stats[14], Some(0.));
    assert_eq!(r.rows[0].matched, 2);
    let points = &r.rows[0].plots[9].points;
    assert_ne!(points[0].0, points[1].0);
    p.base = Some(6);
    p.window = Some([2., 4.]);
    let r = report::build(&[&a, &b, &c], &p, None).unwrap();
    assert_eq!(r.window, [2., 2.5]);
    assert_eq!(r.rows[0].stats[11], Some(4.));
    p.window = Some([3., 4.]);
    assert!(matches!(
        report::build(&[&a, &b, &c], &p, None),
        Err(Failure::Overlap)
    ));
}
#[test]
fn gps_does_not_fall_back_to_elapsed_and_truth_never_falls_back_to_baseline() {
    let mut a = series(4.);
    let b = series(1.);
    let mut c = series(0.);
    a.samples[1].gps = None;
    let truth = read(&format!("{HEADER}1,0,6378137,0,0\n1,2,6378137,0,0")).unwrap();
    let mut p = prefs();
    let r = report::build(&[&a, &b, &c], &p, Some(&truth)).unwrap();
    assert_eq!((r.rows[0].matched, r.rows[0].fixes), (2, 4));
    assert_eq!(r.rows[0].stats[11], Some(4.));
    let fixed = Truth::Static([X, 0., 0.]);
    assert_eq!(
        report::build(&[&a, &b, &c], &p, Some(&fixed)).unwrap().rows[0].matched,
        4
    );
    p.gps = true;
    a.samples[2].gps = gps(1, 2.003);
    let r = report::build(&[&a, &b, &c], &p, None).unwrap();
    assert_eq!((r.rows[0].matched, r.rows[0].fixes), (2, 3));
    c.samples[2].gps = gps(1, 0.);
    assert!(matches!(
        report::build(&[&a, &b, &c], &p, None),
        Err(Failure::Order(6))
    ));
    for r in &mut c.samples {
        r.gps = None
    }
    assert!(matches!(
        report::build(&[&a, &b, &c], &p, None),
        Err(Failure::NoGps(6))
    ));
}

#[test]
fn drive_final_fixes_straddle_the_last_truth_epoch() {
    let reference = read(&format!(
        "{HEADER}2435,116207.105,6378137,0,0\n2435,116207.125,6378137,1,0"
    ))
    .unwrap();
    let end = gps(2435, 116207.125).unwrap();
    let fixes = [
        "116207.1250000011",
        "116207.12499999974",
        "116207.12500000198",
    ]
    .map(|sow| gps(2435, sow.parse().unwrap()).unwrap());
    for fix in fixes {
        assert_eq!(fix.axis(), end.axis());
    }
    assert_eq!(reference.at(Some(fixes[0])), None);
    let interpolated = reference.at(Some(fixes[1])).unwrap();
    assert!(interpolated[1] > 0.99999 && interpolated[1] < 1.);
    assert_eq!(reference.at(Some(fixes[2])), None);
    assert_eq!(reference.at(Some(end)), Some([X, 1., 0.]));

    // All four instants share a plot coordinate. Ordering and clipping must
    // still distinguish the two samples beyond the requested GPS end.
    let mut a = series(1.);
    for (sample, t) in a
        .samples
        .iter_mut()
        .zip([fixes[1], end, fixes[0], fixes[2]])
    {
        sample.gps = Some(t);
    }
    let mut p = Prefs {
        gps: true,
        ids: vec![3],
        base: Some(3),
        ..Prefs::default()
    };
    let all = report::build(&[&a], &p, Some(&reference)).unwrap();
    assert_eq!((all.rows[0].matched, all.rows[0].fixes), (2, 4));
    p.window = Some([end.axis() - 1., end.axis()]);
    let clipped = report::build(&[&a], &p, Some(&reference)).unwrap();
    assert_eq!((clipped.rows[0].matched, clipped.rows[0].fixes), (2, 2));
}

#[test]
fn gps_precision_preserves_strict_gaps_and_cross_week_order() {
    let t = read(&format!(
        "{HEADER}2435,116205.125,6378137,0,0\n2435,116207.1250000011,6378137,1,0"
    ))
    .unwrap();
    assert_eq!(t.at(gps(2435, 116206.125)), None);
    let t = read(&format!(
        "{HEADER}2435,604799.999999999,6378137,0,0\n2436,0.000000001,6378137,1,0"
    ))
    .unwrap();
    let y = t.at(gps(2436, 0.)).unwrap()[1];
    assert!(y > 0. && y < 1.);
    assert_eq!(t.at(gps(2436, 0.000000002)), None);
}

#[test]
#[ignore = "requires the round 6 pre-U3 archive and round 5 drive truth"]
fn drive_archive_coverage_and_3d_rms() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/rc070");
    let db = rusqlite::Connection::open_with_flags(
        root.join("round6/pre-u3-dynamic/runs.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let file = std::fs::File::open(root.join("round5/sim/drive-default-check/truth.csv")).unwrap();
    let reference = Truth::read(std::io::BufReader::new(file), &AtomicBool::new(false)).unwrap();
    for (id, matched, rms) in [(3, 55, "0.710"), (4, 56, "0.979"), (5, 55, "0.743")] {
        let (snapshot, settings): (String, String) = db
            .query_row(
                "SELECT snapshot, settings FROM analysis_runs WHERE id=?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let run = crate::replay::decode(&snapshot, &AtomicBool::new(false)).unwrap();
        let data = Series::reduce(&run, serde_json::from_str(&settings).unwrap(), None);
        let p = Prefs {
            ids: vec![id],
            base: Some(id),
            ..Prefs::default()
        };
        let report = report::build(&[&data], &p, Some(&reference)).unwrap();
        let row = &report.rows[0];
        assert_eq!((row.matched, row.fixes), (matched, 56), "run {id}");
        assert_eq!(format!("{:.3}", row.stats[14].unwrap()), rms, "run {id}");
    }
}

#[test]
fn l1_excludes_retained_fixes_unused_residuals_and_unlocked_cn0() {
    use crate::telemetry::{Channel, SatResidual, Satellite, Telemetry};
    let mut run = Run {
        samples: 4000,
        ..Run::default()
    };
    for (i, age) in [Some(0), Some(1), None, Some(0)].into_iter().enumerate() {
        let week = (i != 3).then_some(2200);
        let position = serde_json::from_value(serde_json::json!({
            "kind":"Raw", "latitude_deg":0., "longitude_deg":0., "altitude_m":1.,
            "used":4, "gps_week":week, "gps_time":1., "ecef":[X,0.,0.], "age_ms":age
        }))
        .unwrap();
        let satellites = [(1, Channel::Healthy, 40.), (2, Channel::Lost, 80.)]
            .map(|(prn, channel, v)| Satellite {
                prn,
                channel,
                cn0: Some(v),
                doppler: None,
                pseudorange: None,
                angles: None,
            })
            .to_vec();
        let residuals = [(1, 3., true), (2, 9., false)]
            .map(|(prn, residual_m, used)| SatResidual {
                prn,
                residual_m,
                used,
                excluded: !used,
                standardized: 0.,
                sigma_m: 1.,
            })
            .to_vec();
        let telemetry = Telemetry {
            position: Some(position),
            satellites,
            residuals,
            pvt_age_ms: age,
            ..Telemetry::default()
        };
        run.epochs.push(crate::receiver::Epoch {
            start_sample: i * 1000,
            samples: 1000,
            rms_dbfs: 0.,
            spectrum_dbfs: None,
            telemetry,
        });
    }
    let settings = Settings {
        sample_rate_hz: 1000,
        ..Settings::default()
    };
    let a = Series::reduce(&run, settings, None);
    let b = Series::reduce(&run, settings, Some(2));
    let r = report::build(&[&a, &b, &a], &prefs(), None).unwrap();
    assert_eq!((r.rows[0].fixes, r.rows[0].timed), (2, 1));
    assert_eq!(&r.rows[0].stats[3..6], &[Some(1.), Some(40.), Some(3.)]);
    assert_eq!(&r.rows[1].stats[3..6], &[Some(0.), None, None]);
}

#[test]
fn l2c_receiver_and_transmit_clocks_are_not_gps_time() {
    use crate::l2c::{Channel, Epoch, Number, Snapshot};
    let time = Some((2300, Number(12.)));
    let e = Epoch {
        l5_health_policy: None,
        candidates: None,
        profile_grid: None,
        sample: 2000,
        processed_samples: 4000,
        status: String::new(),
        receiver_time: time,
        gps_time: None,
        solution: None,
        velocity: None,
        channels: vec![Channel {
            prn: 8,
            transmit_time: time,
            cm_locked: true,
            cn0_dbhz: Some(Number(42.)),
            ratio: Some(Number(7.)),
            ..Default::default()
        }],
    };
    let run = Run {
        samples: 4000,
        l2c: Some(Box::new(Snapshot {
            epochs: vec![e],
            ..Default::default()
        })),
        ..Default::default()
    };
    let a = Series::reduce(
        &run,
        Settings {
            sample_rate_hz: 4000,
            ..Settings::default()
        },
        Some(8),
    );
    let x = &a.samples[0];
    assert_eq!(x.gps, None);
    assert_eq!(x.elapsed, 0.5);
    assert_eq!(x.cn.mean(), Some(42.));
    assert_eq!(x.peak, Some(7.));
    assert!(a.scans.is_empty());
    let mut run = run;
    let gated = Series::filtered(&run, Settings::default(), Some(8), true);
    assert_eq!(gated.samples[0].cn.mean(), None);
    run.l2c.as_mut().unwrap().epochs[0].channels[0].cl_locked = true;
    let gated = Series::filtered(&run, Settings::default(), Some(8), true);
    assert_eq!(gated.samples[0].cn.mean(), Some(42.));
    assert_eq!(gated.samples[0].gps, None);
}

#[test]
fn restoration_filters_unusable_ids_and_preserves_independent_baseline() {
    let mut p = prefs();
    p.gps = true;
    p.window = Some([WEEK, WEEK + 5.]);
    p.ids.extend([2, 7, 8, 9]);
    let records: Vec<_> = [2, 4, 6, 7, 8]
        .into_iter()
        .map(|id| Record {
            id,
            source: Source::Zero,
            settings: Settings {
                signal: if id == 7 { Signal::Cm } else { Signal::L1 },
                ..Settings::default()
            },
            outcome: if id == 8 {
                Outcome::Cancelled
            } else {
                Outcome::Complete
            },
            started_at: 0,
            samples: 0,
            scans: 0,
            detected: false,
            message: None,
        })
        .collect();
    let mut restored: Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    restored.normalize(&records);
    assert_eq!(restored.ids, [2, 4, 6]);
    assert_eq!(restored.base, Some(4));
    assert!(restored.gps);
    assert_eq!(restored.window, p.window);
    restored.ids.remove(1);
    restored.normalize(&records);
    assert_eq!(restored.base, Some(2));
}

#[test]
fn obsolete_completion_cannot_replace_current_state() {
    let mut e = Experiments::default();
    let old = e.cancel.clone();
    e.cancel = Arc::default();
    e.busy = true;
    assert!(e.blocks_restart());
    assert!(!e.accept(&old, Err(Failure::Library), false));
    assert!(e.busy);
    let active = e.cancel.clone();
    assert!(e.accept(&active, Ok(None), true));
    assert!(!e.busy);
    assert!(!e.blocks_restart());
    e.save_failed = true;
    assert!(e.blocks_restart());
    assert!(!e.accept(&old, Err(Failure::File), false));
    assert!(e.dynamic);
    assert_eq!(e.problem, None);
}

#[test]
fn drawing_reduction_keeps_peaks_and_breaks_without_downsampling_statistics() {
    let mut a = series(0.);
    a.end = 10_000.;
    a.samples = (0..10_000)
        .map(|i| {
            let mut r = Sample {
                elapsed: i as f64,
                ..Sample::default()
            };
            if i != 5000 {
                r.cn.add(if i == 3333 { 50. } else { 30. })
            }
            r
        })
        .collect();
    let report = report::build(&[&a, &a, &a], &prefs(), None).unwrap();
    let row = &report.rows[0];
    let points = &row.plots[1].points;
    assert!(points.len() <= 3072);
    assert!(points.iter().any(|p| p.1 == [3333., 50.]));
    assert_ne!(points.first().unwrap().0, points.last().unwrap().0);
    assert_eq!(row.stats[16], Some(9999.));
    assert_eq!(row.stats[4], Some((9999. * 30. + 20.) / 9999.));
}

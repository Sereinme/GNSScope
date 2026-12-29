//! Synthetic fixed-width navigation records, RINEX 3.05 tables A6 and A14.
use gnss_core::{
    nav::{
        b1i::{
            load_optional_rinex_catalog, parse_rinex_catalog, select_rinex_ephemeris, Bdt, Orbit,
        },
        load_optional_rinex_ephemeris_catalog, parse_rinex_ephemeris_catalog, RinexNavConfig,
        RinexNavSourceKind,
    },
    signal::{SignalId, SignalKey},
};

const HEADER: &str = "     3.05           N: GNSS NAV DATA    M: MIXED            RINEX VERSION / TYPE\n                                                            END OF HEADER\n";
const GPS: &str = concat!(
    "G01 2023 03 14 00 00 00-1.000000000000D-04 2.000000000000D-12 0.000000000000D+00\n",
    "     1.200000000000D+01-1.280000000000D+02 4.100000000000D-09-7.500000000000D-01\n",
    "    -1.000000000000D-06 1.000000000000D-02 7.000000000000D-06 5.153500000000D+03\n",
    "     1.728000000000D+05 3.000000000000D-08-1.500000000000D+00-1.000000000000D-07\n",
    "     9.700000000000D-01 1.250000000000D+02 2.500000000000D-01-8.100000000000D-09\n",
    "    -2.100000000000D-10 1.000000000000D+00 2.253000000000D+03 0.000000000000D+00\n",
    "     2.000000000000D+00 0.000000000000D+00-8.300000000000D-09 2.680000000000D+02\n",
    "     1.656180000000D+05\n",
);

#[test]
fn gps_uses_four_column_indent_and_preserves_glued_signs() {
    let catalog = parse_rinex_ephemeris_catalog(&format!("{HEADER}{GPS}"));
    let e = &catalog[&1][0];
    assert_eq!((e.week_number, e.toe, e.toc), (2253, 172800., 172800.));
    assert!(!e.week_number_conflict);
    assert_eq!((e.af0, e.af1, e.tgd), (-1e-4, 2e-12, -8.3e-9));
    assert_eq!((e.iode, e.iodc, e.sv_health, e.tow), (12, 268, 0, 27603));
    assert_eq!(
        (e.sqrt_a, e.crs, e.m0, e.omega_dot),
        (5153.5, -128., -0.75, -8.1e-9)
    );
}

#[test]
fn mixed_records_keep_gps_week_conflicts_separate_from_bdt() {
    // The GPS fix can retain its position and time of week even if the
    // navigation record cannot establish a calendar date.
    for week in ["2.252000000000D+03", "2.253500000000D+03"] {
        let bad = GPS.replace("2.253000000000D+03", week);
        let file = format!("{HEADER}{bad}{BDS}{GPS}");
        let gps = parse_rinex_ephemeris_catalog(&file);
        assert_eq!(gps[&1].len(), 2);
        assert!(gps[&1][0].week_number_conflict);
        assert!(!gps[&1][1].week_number_conflict);
        let bds = parse_rinex_catalog(&file);
        assert_eq!(bds[&SignalKey::b1i(1).unwrap()][0].reference(), bdt());
    }
}

#[test]
fn observation_files_and_rinex4_do_not_use_the_v3_navigation_layout() {
    for header in [
        HEADER.replace("N: GNSS NAV", "O: OBSERVATION"),
        HEADER.replace("3.05", "4.00"),
    ] {
        let file = format!("{header}{GPS}{BDS}");
        assert!(parse_rinex_ephemeris_catalog(&file).is_empty());
        assert!(parse_rinex_catalog(&file).is_empty());
    }
}

#[test]
fn rinex2_gps_still_uses_three_column_indent_and_a_two_digit_year() {
    let mut file = HEADER
        .replace("3.05", "2.10")
        .replace("N: GNSS NAV DATA    M: MIXED", "NAVIGATION DATA     GPS");
    let mut lines = GPS.lines();
    file.push_str(" 1 23  3 14  0  0  0.0");
    file.push_str(&lines.next().unwrap()[23..]);
    for row in lines {
        file.push('\n');
        file.push_str(&row[1..]);
    }
    assert!(parse_rinex_catalog(&file).is_empty());
    let catalog = parse_rinex_ephemeris_catalog(&file);
    let e = &catalog[&1][0];
    assert_eq!(
        (e.week_number, e.toc, e.af0, e.crs, e.tow),
        (2253, 172800., -1e-4, -128., 27603)
    );
}

#[test]
fn short_foreign_records_and_truncated_gps_do_not_consume_the_next_satellite() {
    for (version, sv, n) in [
        ("3.04", "R02", 3),
        ("3.05", "R02", 4),
        ("3.05", "S20", 3),
        ("3.03", "G02", 6),
    ] {
        let header = HEADER.replace("3.05", version);
        let short = GPS
            .replacen("G01", sv, 1)
            .lines()
            .take(n + 1)
            .collect::<Vec<_>>()
            .join("\n");
        let catalog = parse_rinex_ephemeris_catalog(&format!("{header}{short}\n{GPS}{GPS}"));
        assert_eq!(catalog.len(), 1);
        assert_eq!(catalog[&1].len(), 2);
    }
}

const BDS: &str = concat!(
    "C01 2023 03 14 00 00 00 2.000000000000D-04-3.000000000000D-12 1.000000000000D-18\n",
    "     2.000000000000D+00-1.750000000000D+02 1.100000000000D-09-5.000000000000D-01\n",
    "    -2.000000000000D-06 0.000000000000D+00 9.000000000000D-06 6.493400000000D+03\n",
    "     1.728000000000D+05 2.000000000000D-08-1.300000000000D+00-1.200000000000D-07\n",
    "     1.000000000000D-01 1.450000000000D+02 5.000000000000D-01 2.100000000000D-09\n",
    "    -3.100000000000D-10                    8.970000000000D+02\n",
    "     2.800000000000D+00 0.000000000000D+00-5.000000000000D-09 8.500000000000D-09\n",
    "     1.728000000000D+05 3.000000000000D+00\n",
);

fn bdt() -> Bdt {
    Bdt {
        week: 897,
        sow: 172800.,
    }
}

#[test]
fn same_prn_keeps_each_systems_time_health_and_clock() {
    let unhealthy = BDS.replace("0.000000000000D+00-5.", "1.000000000000D+00-5.");
    let file = format!("{HEADER}{unhealthy}{GPS}{BDS}");
    let gps = parse_rinex_ephemeris_catalog(&file);
    assert_eq!(gps[&1].len(), 1);
    assert_eq!(gps[&1][0].week_number, 2253);
    assert_eq!(gps[&1][0].sv_health, 0);

    let catalog = parse_rinex_catalog(&file);
    let key = SignalKey::b1i(1).unwrap();
    let gps_key = SignalKey::new(SignalId::GpsL1Ca, 1).unwrap();
    assert!(select_rinex_ephemeris(&catalog, gps_key, bdt()).is_none());
    assert_eq!(catalog[&key].len(), 2);
    assert!(catalog[&key][0].sat_h1());
    assert!(catalog[&key][0].position(bdt()).is_none());
    let e = select_rinex_ephemeris(&catalog, key, bdt()).unwrap();
    assert_eq!(e.key(), key);
    assert!(!e.sat_h1());
    assert_eq!((e.aode(), e.aodc(), e.accuracy_m()), (2, 3, 2.8));
    assert_eq!(e.group_delays_s(), [-5e-9, 8.5e-9]);
    assert_eq!(
        (e.reference(), e.clock_reference(), e.sent()),
        (bdt(), bdt(), Some(bdt()))
    );
    assert_eq!(e.reference().gps().unwrap().sow, 172814.);
}

#[test]
fn b1i_geo_igso_and_meo_use_their_own_orbit_and_tgd1() {
    // RTKLIB eph2pos at Toe + 1800 s for the synthetic records below.
    for (prn, orbit, xyz) in [
        (
            1,
            Orbit::Geo,
            [9860886.00939417, -40893693.528971925, -2881001.663527757],
        ),
        (
            6,
            Orbit::Igso,
            [9847571.079071889, -40994551.14573946, 550939.306071588],
        ),
        (
            19,
            Orbit::Meo,
            [9507158.49141196, -26226751.738097463, 672470.2132680652],
        ),
        (
            59,
            Orbit::Geo,
            [9860886.00939417, -40893693.528971925, -2881001.663527757],
        ),
    ] {
        let mut record = BDS.replace("C01", &format!("C{prn:02}"));
        if orbit == Orbit::Meo {
            record = record.replace("6.4934", "5.2825");
        }
        let catalog = parse_rinex_catalog(&format!("{HEADER}{record}"));
        let key = SignalKey::b1i(prn).unwrap();
        let t = bdt().offset(1800.).unwrap();
        let e = select_rinex_ephemeris(&catalog, key, t).unwrap();
        assert_eq!(e.orbit(), orbit);
        let p = e.position(t).unwrap();
        for (a, b) in p.ecef.into_iter().zip(xyz) {
            assert!((a - b).abs() < 1e-5);
        }
        // Zero eccentricity isolates the clock polynomial and sign of TGD1.
        let expected = 2e-4 - 3e-12 * 1800. + 1e-18 * 1800. * 1800. + 5e-9;
        assert!((p.clock_correction_s - expected).abs() < 1e-16);
    }
}

#[test]
fn clock_and_transmission_may_precede_the_toe_week() {
    let record = BDS
        .replace("03 14 00", "03 11 23")
        .replacen("1.728000000000D+05", "0.000000000000D+00", 1)
        .replace(" 1.728000000000D+05", "-3.000000000000D+01");
    let catalog = parse_rinex_catalog(&format!("{HEADER}{record}"));
    let key = SignalKey::b1i(1).unwrap();
    let toe = Bdt { week: 897, sow: 0. };
    let e = select_rinex_ephemeris(&catalog, key, toe).unwrap();
    assert_eq!(e.sent(), toe.offset(-30.));
    assert_eq!(e.clock_reference(), toe.offset(-3600.).unwrap());
    assert!(select_rinex_ephemeris(&catalog, key, toe.offset(-31.).unwrap()).is_none());
    let expected = 2e-4 - 3e-12 * 3600. + 1e-18 * 3600. * 3600. + 5e-9;
    assert!((e.position(toe).unwrap().clock_correction_s - expected).abs() < 1e-16);
    assert!(e.position(toe.offset(3601.).unwrap()).is_none());
    assert!(e.position(Bdt { week: 898, sow: 0. }).is_none());
}

#[test]
fn configured_sources_are_searched_independently_for_each_constellation() {
    use std::{fs, path::Path};
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("rinex-{}", fastrand::u64(..)));
    fs::create_dir(&dir).unwrap();
    let iq = dir.join("capture.iq");
    let gps = dir.join("gps.nav");
    let bds = dir.join("bds.rnx");
    fs::write(&gps, format!("{HEADER}{GPS}")).unwrap();
    fs::write(&bds, format!("{HEADER}{BDS}")).unwrap();
    let mut config = RinexNavConfig::with_explicit_path(&gps);
    assert!(load_optional_rinex_catalog(&iq, &config).is_none());
    config.auto_discover_colocated = true;
    let g = load_optional_rinex_ephemeris_catalog(&iq, &config).unwrap();
    let c = load_optional_rinex_catalog(&iq, &config).unwrap();
    assert_eq!(g.candidate.path, gps);
    assert_eq!(g.candidate.source_kind, RinexNavSourceKind::ExplicitPath);
    assert_eq!(c.candidate.path, bds);
    assert_eq!(c.candidate.source_kind, RinexNavSourceKind::Colocated);
    assert_eq!(c.catalog[&SignalKey::b1i(1).unwrap()].len(), 1);
    fs::remove_file(gps).unwrap();
    fs::remove_file(bds).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[test]
fn selection_breaks_orbit_ties_by_clock_age_only_after_transmission() {
    let older = BDS.replace("03 14 00", "03 13 23");
    let delayed = BDS.replace("1.728000000000D+05 3.", "1.728300000000D+05 3.");
    let catalog = parse_rinex_catalog(&format!("{HEADER}{older}{delayed}"));
    let key = SignalKey::b1i(1).unwrap();
    assert_eq!(catalog[&key].len(), 2);
    let pick = |dt| select_rinex_ephemeris(&catalog, key, bdt().offset(dt).unwrap());
    assert!(pick(-1.).is_none());
    assert_eq!(
        pick(29.).unwrap().clock_reference(),
        bdt().offset(-3600.).unwrap()
    );
    assert_eq!(pick(30.).unwrap().clock_reference(), bdt());
    assert!(pick(7200.).is_some());
    assert!(pick(7201.).is_none());
}

#[test]
fn unknown_transmission_and_unusable_accuracy_are_distinct() {
    let unknown = BDS.replace("1.728000000000D+05 3.", "9.999999999990D+08 3.");
    let unusable = BDS.replace("2.800000000000D+00", "8.192000000000D+03");
    let catalog = parse_rinex_catalog(&format!("{HEADER}{unusable}{unknown}"));
    let key = SignalKey::b1i(1).unwrap();
    assert_eq!(catalog[&key].len(), 2);
    assert!(catalog[&key][0].position(bdt()).is_none());
    assert_eq!(
        select_rinex_ephemeris(&catalog, key, bdt()).unwrap().sent(),
        None
    );
}

#[test]
fn malformed_records_are_isolated_without_converting_bad_health_to_healthy() {
    for bad in [
        BDS.replace("C01", "C64"),
        BDS.replace("03 14", "02 29"),
        BDS.replace("8.970000000000D+02", "8.960000000000D+02"),
        BDS.replace("8.970000000000D+02", "8.975000000000D+02"),
        BDS.replace("0.000000000000D+00-5.", "0.100000000000D+00-5."),
        BDS.replace("2.000000000000D+00-", "3.200000000000D+01-"),
        BDS.replace("3.000000000000D+00", "3.200000000000D+01"),
        BDS.replace("2.000000000000D-04", &format!("{:>18}", "NaN")),
        BDS.replace("6.4934", "5.1534"),
        BDS.lines().take(6).collect::<Vec<_>>().join("\n") + "\n",
    ] {
        let catalog = parse_rinex_catalog(&format!("{HEADER}{bad}{BDS}"));
        assert_eq!(catalog.len(), 1, "{bad}");
        assert_eq!(catalog[&SignalKey::b1i(1).unwrap()].len(), 1, "{bad}");
    }
    let bad = GPS.replace("0.000000000000D+00-8.", &format!("{:>18}-8.", "NaN"));
    let gps = parse_rinex_ephemeris_catalog(&format!("{HEADER}{bad}{GPS}"));
    assert_eq!(gps[&1].len(), 1);
}

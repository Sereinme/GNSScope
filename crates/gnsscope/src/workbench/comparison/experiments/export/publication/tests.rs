use super::*;
use crate::telemetry::{Channel, Satellite, Telemetry};
use std::fs;

fn save(db: &Archive, started_at: i64, source: Source, east: f64) -> Record {
    let mut run = Run {
        samples: 4000,
        ..Default::default()
    };
    for i in 0..4 {
        let position = serde_json::from_value(json!({
            "kind":"Raw", "latitude_deg":0., "longitude_deg":0., "altitude_m":0.,
            "used":4, "gps_week":2300, "gps_time":10. + i as f64,
            "ecef":[6378137.,east,0.], "age_ms":0
        }))
        .unwrap();
        let telemetry = Telemetry {
            simulated: matches!(source, Source::Demo),
            satellites: vec![Satellite {
                prn: 7,
                channel: Channel::Healthy,
                cn0: (i != 1).then_some(40.),
                doppler: None,
                pseudorange: None,
                angles: None,
            }],
            position: Some(position),
            pvt_age_ms: Some(0),
            ..Default::default()
        };
        run.epochs.push(crate::receiver::Epoch {
            start_sample: i * 1000,
            samples: 1000,
            rms_dbfs: 0.,
            spectrum_dbfs: None,
            telemetry,
        });
    }
    let mut record = Record {
        id: 0,
        started_at,
        source,
        outcome: Outcome::Complete,
        samples: run.samples,
        settings: Settings {
            sample_rate_hz: 1000,
            pvt_output_rate_ms: 1000,
            ..Default::default()
        },
        scans: 0,
        detected: false,
        message: None,
    };
    db.save(&mut record, Some(&run)).unwrap();
    record
}

fn source() -> Source {
    Source::File {
        path: PathBuf::from(r"C:\private-folder\<img onerror=x>&.dat"),
        format: gnss_core::io::IqFormat::Int8,
    }
}

fn render(db: &Archive, records: &[Record], input: Input, gps: bool, language: Language) -> String {
    let q = Request {
        prefs: Prefs {
            ids: records.iter().map(|r| r.id).collect(),
            base: Some(records.last().unwrap().id),
            gps,
            prn: Some(7),
            window: (!gps).then_some([0., 5.000000000000001]),
            require_cl: false,
            declared: Default::default(),
        },
        settings: records.iter().map(|r| r.settings).collect(),
        input,
        cancel: Arc::default(),
    };
    let r = Cache::default().compute(db, &q).unwrap().unwrap();
    let mut out = Vec::new();
    write(&mut out, &q.prefs, &r, records, language, &q.cancel).unwrap();
    q.cancel.store(true, Ordering::Release);
    assert_eq!(
        write(&mut io::sink(), &q.prefs, &r, records, language, &q.cancel)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
    String::from_utf8(out).unwrap()
}

fn data(html: &str) -> Value {
    let raw = html
        .split_once("id=\"gnsscope-results\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    serde_json::from_str(raw).unwrap()
}

#[test]
fn baseline_rebuilds_with_renumbered_runs_and_preserves_gaps_and_provenance() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Archive::at(tmp.path().join("source.sqlite3")).unwrap();
    let records = [
        save(&db, 10, source(), 5.),
        save(&db, 20, Source::Demo, 0.),
        save(&db, 30, Source::Reference, 0.),
    ];
    let html = render(&db, &records, Input::None, false, Language::English);
    assert!(!html.contains("private-folder") && !html.contains("<img"));
    assert!(html.contains("&lt;img onerror=x&gt;&amp;.dat"));
    assert_eq!(html.matches("<script").count(), 2);
    assert!(html.contains("Baseline differences") && html.contains("<svg"));
    assert!(html.contains("No measured points") && html.contains("<td>4 / 4</td>"));
    let d = data(&html);
    assert_eq!(d["common_window_s"], json!([0., 4.]));
    assert_eq!(d["runs"][0]["source_kind"], "file_unverified");
    assert_eq!(d["runs"][1]["source_kind"], "simulated");
    assert_eq!(d["runs"][2]["source_kind"], "synthetic_iq");
    assert_eq!(d["runs"][0]["statistics"]["east_rms_m"], 5.);
    assert_eq!(d["runs"][0]["statistics"]["cn0_count"], 3.);
    assert_eq!(d["runs"][1]["matched_fixes"], 0);
    assert_eq!(
        d["figures"][1]["series"][0]["status"],
        json!({"observed":3,"missing":1})
    );
    assert_eq!(d["figures"][1]["series"][0]["breaks"], 2);
    let input = tmp.path().join("original.html");
    let output = tmp.path().join("checked.html");
    fs::write(&input, &html).unwrap();
    let second = Archive::at(tmp.path().join("new.sqlite3")).unwrap();
    save(&second, 0, Source::Zero, 0.);
    save(&second, 30, Source::Reference, 0.);
    save(&second, 10, source(), 5.);
    assert!(rebuild(&second, &input, &output, None).is_err());
    assert!(!output.exists());
    save(&second, 20, Source::Demo, 0.);
    rebuild(&second, &input, &output, None).unwrap();
    assert_eq!(fs::read_to_string(&output).unwrap(), html);
    fs::write(&output, "keep").unwrap();
    assert!(rebuild(&second, &input, &output, None).is_err());
    assert_eq!(fs::read_to_string(output).unwrap(), "keep");
    save(&second, 10, source(), 5.);
    let ambiguous = tmp.path().join("ambiguous.html");
    assert!(
        rebuild(&second, &input, &ambiguous, None)
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
    assert!(!ambiguous.exists());
}

#[test]
fn legacy_defaults_are_identified_even_if_the_values_match_saved_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("legacy.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    for start in 1..=3 {
        save(&db, start, source(), 0.);
    }
    // Model a library with an absent settings cell, a partial one and a
    // current L1 C/A record, which omits the signal tag by design.
    let fixture = rusqlite::Connection::open(&path).unwrap();
    fixture
        .execute_batch(
            "UPDATE analysis_runs SET settings=NULL WHERE id=1;
             UPDATE analysis_runs SET settings=json_remove(settings,'$.enable_kalman') WHERE id=2;",
        )
        .unwrap();
    let mut records = db.records().unwrap();
    records.sort_by_key(|r| r.id);
    let html = render(&db, &records, Input::None, false, Language::English);
    let rows = &data(&html)["runs"];
    assert!(html.contains("#1 · No processing settings were saved"));
    assert!(html.contains("#2 · The comparison uses defaults"));
    assert_eq!(html.matches("class=\"warning\"").count(), 2);
    assert!(
        rows[0]["defaulted_settings"]
            .as_array()
            .unwrap()
            .contains(&json!("sample_rate_hz"))
    );
    assert_eq!(rows[1]["defaulted_settings"], json!(["enable_kalman"]));
    assert_eq!(rows[1]["settings"], rows[2]["settings"]);
    assert!(rows[2].get("defaulted_settings").is_none());
    let input = tmp.path().join("report.html");
    let output = tmp.path().join("verified.html");
    fs::write(&input, &html).unwrap();
    rebuild(&db, &input, &output, None).unwrap();
    assert_eq!(fs::read_to_string(&output).unwrap(), html);
    fixture
        .execute_batch(
            "UPDATE analysis_runs SET settings=(SELECT settings FROM analysis_runs WHERE id=3)
             WHERE id=2;",
        )
        .unwrap();
    let changed = tmp.path().join("changed.html");
    assert!(rebuild(&db, &input, &changed, None).is_err());
    assert!(!changed.exists());
}

#[test]
fn declared_file_origins_follow_report_ids_and_do_not_override_simulation() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Archive::at(tmp.path().join("a.sqlite3")).unwrap();
    let recs = [
        save(&db, 10, source(), 5.),
        save(&db, 20, source(), 0.),
        save(&db, 30, Source::Demo, 0.),
    ];
    let q = Request {
        prefs: Prefs {
            ids: vec![1, 2, 3],
            base: Some(1),
            declared: [
                (1, FileOrigin::Recorded),
                (2, FileOrigin::Synthetic),
                (3, FileOrigin::Recorded),
            ]
            .into(),
            ..Default::default()
        },
        settings: recs.iter().map(|r| r.settings).collect(),
        input: Input::None,
        cancel: Arc::default(),
    };
    let mut restored: Prefs =
        serde_json::from_str(&serde_json::to_string(&q.prefs).unwrap()).unwrap();
    assert!(restored.declared.is_empty());
    restored.declared = q.prefs.declared.clone();
    restored.ids.remove(0);
    restored.normalize(&recs);
    assert!(!restored.declared.contains_key(&1));
    let r = Cache::default().compute(&db, &q).unwrap().unwrap();
    let mut out = vec![];
    write(&mut out, &q.prefs, &r, &recs, Language::English, &q.cancel).unwrap();
    let html = String::from_utf8(out).unwrap();
    let rows = &data(&html)["runs"];
    assert_eq!(rows[0]["declared_origin"], "recorded");
    assert_eq!(rows[1]["declared_origin"], "synthetic");
    assert_eq!(rows[1]["source_kind"], "file_unverified");
    assert!(rows[2]["declared_origin"].is_null());
    assert_eq!(html.matches("user-declared").count(), 2);
    let other = Archive::at(tmp.path().join("b.sqlite3")).unwrap();
    save(&other, 20, source(), 0.);
    save(&other, 30, Source::Demo, 0.);
    save(&other, 10, source(), 5.);
    let input = tmp.path().join("original.html");
    let output = tmp.path().join("verified.html");
    fs::write(&input, &html).unwrap();
    rebuild(&other, &input, &output, None).unwrap();
    assert_eq!(fs::read_to_string(output).unwrap(), html);
}

#[test]
fn static_csv_is_frozen_and_recomputation_rejects_changed_input_and_results() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Archive::at(tmp.path().join("a.sqlite3")).unwrap();
    let records = [save(&db, 1, source(), 5.)];
    let csv = tmp.path().join("private-static.csv");
    fs::write(&csv, "6378137.000000001,0,0").unwrap();
    let html = render(
        &db,
        &records,
        Input::File(csv.clone(), 1),
        false,
        Language::Chinese,
    );
    fs::remove_file(csv).unwrap();
    assert!(html.contains("静态真值误差") && !html.contains("private-static"));
    assert!(html.contains("6378137.000000001"));
    let input = tmp.path().join("original.html");
    let output = tmp.path().join("verified.html");
    fs::write(&input, &html).unwrap();
    rebuild(&db, &input, &output, None).unwrap();
    fs::remove_file(&output).unwrap();
    let altered = Archive::at(tmp.path().join("b.sqlite3")).unwrap();
    save(&altered, 1, source(), 6.);
    assert!(
        rebuild(&altered, &input, &output, None)
            .unwrap_err()
            .to_string()
            .contains("Snapshot mismatch")
    );
    for invalid in [
        html.replace("静态真值误差", "基线对比数据"),
        html.replace(VERSION, "0.0.0"),
        html.replace(SCHEMA, "other"),
    ] {
        fs::write(&input, invalid).unwrap();
        assert!(rebuild(&db, &input, &output, None).is_err());
        assert!(!output.exists());
    }
}

#[test]
fn trajectory_requires_matching_points_even_outside_the_overlap() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Archive::at(tmp.path().join("runs.sqlite3")).unwrap();
    let records = [save(&db, 1, source(), 5.)];
    let csv = tmp.path().join("private-truth.csv");
    let points = "gps_week,gps_sow,x_m,y_m,z_m\n2300,10,6378137,0,0\n2300,12,6378137,0,0\n2300,16,6378137,1,0\n";
    fs::write(&csv, points).unwrap();
    let html = render(
        &db,
        &records,
        Input::File(csv.clone(), 1),
        true,
        Language::English,
    );
    let d = data(&html);
    assert_eq!(d["gps_week_sow_bounds"], json!([[2300, 10.], [2300, 13.]]));
    assert_eq!(d["runs"][0]["matched_fixes"], 3);
    assert_eq!(d["figures"][6]["series"][0]["status"]["missing"], 1);
    assert!(html.contains("trajectory truth") && !html.contains("private-truth"));
    let input = tmp.path().join("original.html");
    let output = tmp.path().join("verified.html");
    fs::write(&input, html).unwrap();
    assert!(rebuild(&db, &input, &output, None).is_err());
    fs::write(&csv, "gps_week,gps_sow,x_m,y_m,z_m\n2300,10,0,0,0").unwrap();
    assert!(
        rebuild(&db, &input, &output, Some(csv.clone()))
            .unwrap_err()
            .to_string()
            .contains("Invalid truth CSV at line 2")
    );
    fs::write(&csv, points.replace(",16,", ",17,")).unwrap();
    assert!(rebuild(&db, &input, &output, Some(csv.clone())).is_err());
    assert!(!output.exists());
    fs::write(&csv, points.replace('\n', "\r\n")).unwrap();
    rebuild(&db, &input, &output, Some(csv)).unwrap();
    assert_eq!(fs::read(&input).unwrap(), fs::read(&output).unwrap());
}

#[test]
fn interval_between_epochs_has_no_invented_measurements() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Archive::at(tmp.path().join("library.sqlite3")).unwrap();
    let rec = save(&db, 1, source(), 3.);
    let q = Request {
        prefs: Prefs {
            ids: vec![rec.id],
            base: Some(rec.id),
            window: Some([0.1, 0.2]),
            ..Default::default()
        },
        settings: vec![rec.settings],
        input: Input::Static([6378137., 0., 0.]),
        cancel: Arc::default(),
    };
    let report = Cache::default().compute(&db, &q).unwrap().unwrap();
    let mut out = vec![];
    write(
        &mut out,
        &q.prefs,
        &report,
        &[rec],
        Language::English,
        &q.cancel,
    )
    .unwrap();
    let html = String::from_utf8(out).unwrap();
    assert!(html.contains("no saved epochs") && !html.contains("<svg"));
    let d = data(&html);
    assert_eq!(d["runs"][0]["epochs"], 0);
    assert!(d["runs"][0]["statistics"]["fix_rate_percent"].is_null());
    assert!(d["runs"][0]["statistics"]["rms_3d_m"].is_null());
    assert_eq!(
        d["figures"][1]["series"][0]["time_bounds"],
        json!([null, null])
    );
    let input = tmp.path().join("empty.html");
    let output = tmp.path().join("checked.html");
    fs::write(&input, &html).unwrap();
    rebuild(&db, &input, &output, None).unwrap();
    assert_eq!(fs::read_to_string(output).unwrap(), html);
}

#[test]
fn embedded_svg_and_coverage_match_the_full_interval_figure_at_gps_precision() {
    let tmp = tempfile::tempdir().unwrap();
    let db = Archive::at(tmp.path().join("library.sqlite3")).unwrap();
    let rec = save(&db, 5, source(), 4.);
    let p = Prefs {
        gps: true,
        ids: vec![rec.id],
        base: Some(rec.id),
        ..Default::default()
    };
    let mut series = data::Series {
        fix_gap: 1.,
        gap: 1.,
        ..Default::default()
    };
    for i in 0..5000 {
        let mut sample = data::Sample {
            sample: i,
            elapsed: i as f64,
            gps: truth::gps(2435, 1. + i as f64 * 1e-8),
            pvt: true,
            locks: Some(1.),
            ..Default::default()
        };
        if i != 25 {
            sample.cn.add(if i == 27 { 70. } else { 32. });
        }
        series.samples.push(sample);
    }
    let r = report::build(
        &[&series],
        &p,
        Some(&truth::Truth::Static([6378137., 0., 0.])),
    )
    .unwrap();
    let mut out = vec![];
    let cancel = AtomicBool::new(false);
    write(
        &mut out,
        &p,
        &r,
        std::slice::from_ref(&rec),
        Language::English,
        &cancel,
    )
    .unwrap();
    let html = String::from_utf8(out).unwrap();
    let d = data(&html);
    let coverage = &d["figures"][1]["series"][0];
    assert_eq!(coverage["samples"], 5000);
    assert_eq!(coverage["breaks"], 2);
    assert_eq!(coverage["status"], json!({"observed":4999,"missing":1}));
    assert!(html.contains("1.00004999"));
    let selection = Selection {
        metric: 1,
        report: &r,
        prefs: &p,
        input: &Input::Static([6378137., 0., 0.]),
        runs: vec![Identity {
            id: Some(rec.id),
            name: rec.source.name(),
            settings: rec.settings,
            source: rec.source,
            simulated: false,
        }],
    };
    let mut svg = vec![];
    selection.write(&mut svg, "svg", OPTIONS, &cancel).unwrap();
    assert!(html.contains(&String::from_utf8(svg).unwrap()));
}

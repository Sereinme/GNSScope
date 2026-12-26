use super::*;
use crate::{
    l2c::{Channel, Epoch, Number, Pilot, segment_dir},
    workbench::paper::Identity,
};
use gnss_core::l5::{
    FS,
    archive::{DEFAULT_SPAN, Writer},
};
use std::time::Instant;

const STEP: u64 = FS / 5;
const CHANNELS: [u8; 6] = [3, 10, 25, 26, 28, 32];
fn prefs() -> Prefs {
    Prefs {
        ids: vec![5],
        base: Some(5),
        prn: Some(28),
        require_cl: true,
        ..Default::default()
    }
}

#[test]
fn clock_switch_drops_absolute_bounds_and_restores_relative_selection() {
    let rec = Record {
        id: 5,
        source: Source::Zero,
        settings: Settings {
            signal: Signal::L5,
            ..Default::default()
        },
        outcome: Outcome::Complete,
        started_at: 0,
        samples: 0,
        scans: 0,
        detected: false,
        message: None,
    };
    let mut p = Prefs {
        gps: true,
        window: Some([1.4e9, 1.5e9]),
        ..prefs()
    };
    p.normalize(std::slice::from_ref(&rec));
    assert!(!p.gps && !p.require_cl);
    assert_eq!(p.window, None);
    p.window = Some([3., 4.]);
    let mut restored: Prefs = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    restored.normalize(&[rec]);
    assert_eq!(restored, p);
}

#[test]
fn bounded_plot_retains_missing_break_and_extrema() {
    let mut stream = report::Stream::new([0., 7200.], None, None, None, 0.32);
    for i in 1..=36000 {
        let mut s = data::Sample {
            elapsed: i as f64 / 5.,
            ..Default::default()
        };
        if i != 18000 {
            s.cn.add(if i == 10 { 80. } else { 40. });
        }
        let row = stream.push(&s);
        assert_eq!(row.split[1], i == 1 || i == 18001);
    }
    let trace = stream.trace(1);
    assert!(trace.points.len() <= 3072);
    assert!(trace.points.iter().any(|(_, p)| p[1] == 80.));
    assert_eq!(trace.points.last().unwrap().0, 2);
}

fn isolated() {
    assert!(
        std::env::var_os("GNSSCOPE_RUNE_LIBRARY").is_some(),
        "use a disposable library"
    );
}
fn duration() -> u64 {
    std::env::var("COMPARE_SECONDS").unwrap().parse().unwrap()
}
fn locator() -> indexed::Window {
    let n = duration();
    indexed::Window {
        archive: std::env::var("COMPARE_ARCHIVE").map_or(n, |id| id.parse().unwrap()),
        end: n * FS,
        step: STEP,
        rate: FS,
        v01: false,
    }
}
fn cn(i: u64, p: u8) -> f64 {
    if i == 1999 {
        75.
    } else {
        30. + f64::from(p) / 3. + (i % 101) as f64 / 123.
    }
}

#[test]
#[ignore = "one-time fixture generation in an isolated test library"]
fn prepare_six_channels() {
    isolated();
    let loc = locator();
    let path = segment_dir(loc.archive).unwrap();
    let mut events = Writer::create(&path, DEFAULT_SPAN).unwrap();
    let mut rows = Writer::create(&path.join("epochs"), DEFAULT_SPAN).unwrap();
    let mut tail = None;
    for i in 1..=duration() * 5 {
        let sample = i * STEP;
        let channels = CHANNELS
            .iter()
            .map(|&prn| Channel {
                prn,
                pilot: Some(Pilot {
                    nh20: 1,
                    symbols: i * 20,
                    healthy: None,
                    l1_healthy: None,
                    coherence: Number(0.95),
                }),
                cn0_dbhz: (!i.is_multiple_of(257)).then(|| Number(cn(i, prn))),
                symbol_sample: Some(Number(sample as f64)),
                doppler_hz: Some(Number(0.)),
                ..Default::default()
            })
            .collect();
        let e = Epoch {
            l5_health_policy: None,
            candidates: None,
            profile_grid: None,
            sample,
            processed_samples: sample,
            channels,
            status: "tracking".into(),
            receiver_time: None,
            gps_time: None,
            solution: None,
            velocity: None,
        };
        events
            .epoch(&gnss_core::l5::Epoch {
                candidates: None,
                sample,
                events: vec![],
                solution: None,
                receiver_time: None,
                gps_time: None,
                velocity: None,
                channels: e
                    .channels
                    .iter()
                    .map(|c| gnss_core::l5::Channel {
                        profile: vec![],
                        prn: c.prn,
                        segment: 0,
                        sample: sample as f64,
                        doppler_hz: 0.,
                        cn0_dbhz: c.cn0_dbhz.map_or(f64::NAN, |n| n.0),
                        nh20: 1,
                        coherent: 0.95,
                        soft: 0.,
                        symbols: i * 20,
                        frames: 0,
                        health: None,
                        l1_health: None,
                        ephemeris: false,
                        last: None,
                        code_time: None,
                        pseudorange_m: None,
                        toe_s: None,
                        frame_start: None,
                    })
                    .collect(),
            })
            .unwrap();
        rows.push(sample, &serde_json::to_vec(&e).unwrap()).unwrap();
        tail = Some(e);
    }
    events.finish(loc.end).unwrap();
    rows.finish(loc.end).unwrap();
    // Copy the test writers' V02 tags. Archive::save and open_l5 perform the
    // production identity, event and SQLite tail checks for these fixtures.
    let seals = [path.clone(), path.join("epochs")].map(|dir| {
        let bytes = std::fs::read(dir.join("complete")).unwrap();
        u64::from_le_bytes(bytes[40..].try_into().unwrap())
    });
    let run = Run {
        samples: loc.end as usize,
        l2c: Some(Box::new(crate::l2c::Snapshot {
            l5: true,
            archive_id: Some(loc.archive),
            seals: Some(seals),
            epochs: vec![tail.unwrap()],
            ..Default::default()
        })),
        ..Default::default()
    };
    let mut draft = crate::Draft::default();
    draft.select_signal(Signal::L5);
    let mut rec = Record {
        id: 0,
        source: Source::File {
            path: path.with_extension("dat"),
            format: gnss_core::io::IqFormat::Int8,
        },
        settings: draft.settings().unwrap(),
        outcome: Outcome::Complete,
        started_at: loc.archive as i64,
        samples: run.samples,
        scans: 0,
        detected: false,
        message: None,
    };
    Archive::open().unwrap().save(&mut rec, Some(&run)).unwrap();
    println!("fixture run #{}", rec.id);
}

#[test]
#[ignore = "run separately under /usr/bin/time -l with COMPARE_SECONDS and COMPARE_MODE"]
fn measure_six_channels() {
    isolated();
    let loc = locator();
    let mode = std::env::var("COMPARE_MODE").unwrap();
    let end = duration() as f64;
    if mode == "html" {
        use std::io::{BufWriter, Write};
        let db = Archive::existing().unwrap();
        let records = db.records().unwrap();
        assert_eq!(records.len(), 1);
        let id = records[0].id;
        let q = Request {
            prefs: Prefs {
                ids: vec![id],
                base: Some(id),
                ..Default::default()
            },
            settings: vec![records[0].settings],
            input: Input::Static([6378137., 0., 0.]),
            cancel: Arc::default(),
        };
        let r = Cache::default().compute(&db, &q).unwrap().unwrap();
        assert!(r.rows[0].raw.is_empty());
        let timer = Instant::now();
        let path = std::env::var_os("COMPARE_OUTPUT").unwrap();
        let mut out = BufWriter::new(std::fs::File::create_new(path).unwrap());
        export::publication::write(
            &mut out,
            &q.prefs,
            &r,
            &records,
            Language::English,
            &q.cancel,
        )
        .unwrap();
        out.flush().unwrap();
        out.get_ref().sync_all().unwrap();
        println!(
            "mode={mode} seconds={end} export_ms={:.3} bytes={}",
            timer.elapsed().as_secs_f64() * 1000.,
            out.get_ref().metadata().unwrap().len()
        );
        return;
    }
    let mut p = Prefs {
        prn: None,
        require_cl: false,
        ..prefs()
    };
    let mut series = loc.series();
    let start = Instant::now();
    if mode == "eager" {
        series.index = None;
        crate::l2c::visit_l5(loc.archive, 0, loc.end, |e| {
            series.samples.push(data::Sample::cnav(
                &e,
                FS as f64,
                None,
                false,
                true,
                &mut series.prns,
            ));
            Ok(())
        })
        .unwrap();
    }
    if mode == "tail" {
        p.window = Some([end - 2., end]);
    }
    let r = report::build(&[&series], &p, None).unwrap();
    let ms = start.elapsed().as_secs_f64() * 1000.;
    let row = &r.rows[0];
    let first = if mode == "tail" {
        loc.end / STEP - 10
    } else {
        1
    };
    let mut reference = data::Moments::default();
    for i in first..=loc.end / STEP {
        if !i.is_multiple_of(257) {
            let mut epoch = data::Moments::default();
            for prn in CHANNELS {
                epoch.add(cn(i, prn))
            }
            reference.merge(epoch);
        }
    }
    assert_eq!(row.stats[4], reference.mean());
    assert_eq!(row.stats[16], Some(reference.n as f64));
    if mode != "eager" {
        assert!(series.samples.is_empty() && row.raw.is_empty());
        assert_eq!(row.publications, (loc.end / STEP - first + 1) as usize);
        assert!(row.plots[1].points.len() <= 3072);
    }
    if matches!(
        mode.as_str(),
        "export" | "stream" | "document" | "svg" | "pdf" | "png" | "json" | "json-full"
    ) {
        let mut draft = crate::Draft::default();
        draft.select_signal(Signal::L5);
        let id = Identity {
            id: Some(5),
            source: Source::Zero,
            settings: draft.settings().unwrap(),
            name: "test".into(),
            simulated: false,
        };
        let timer = Instant::now();
        if matches!(mode.as_str(), "svg" | "pdf" | "png" | "json" | "json-full") {
            let options = crate::workbench::paper::Options {
                style: Default::default(),
                width: 2400,
                height: 1500,
                x: None,
                y: None,
            };
            let mut output = Vec::new();
            if mode == "json-full" {
                let doc = export::document(1, &r, &p, vec![id], &Input::None);
                serde_json::to_writer_pretty(&mut output, &doc.report(options)).unwrap();
            } else {
                export::Selection {
                    metric: 1,
                    report: &r,
                    prefs: &p,
                    input: &Input::None,
                    runs: vec![id],
                }
                .write(&mut output, &mode, options, &AtomicBool::new(false))
                .unwrap();
            }
            println!(
                "mode={mode} seconds={end} export_ms={:.3} bytes={}",
                timer.elapsed().as_secs_f64() * 1000.,
                output.len()
            );
            assert!(!output.is_empty());
            if mode.starts_with("json") {
                let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
                assert_eq!(json["series"][0]["samples"], row.publications);
                assert_eq!(json["series"][1]["samples"], row.publications * 6);
                assert_eq!(
                    json["selection"]["common_window_statistics_before_axis_crop"][0]["cn0_count"],
                    reference.n as f64
                );
            }
            if let Some(path) = std::env::var_os("COMPARE_OUTPUT") {
                std::fs::write(path, output).unwrap();
            }
            return;
        }
        if mode != "export" {
            use std::io::{BufWriter, Write};
            let path = std::env::var_os("COMPARE_CSV").unwrap();
            let mut out = BufWriter::new(std::fs::File::create_new(path).unwrap());
            if mode == "stream" {
                export::csv(1, &r, &p, &[id], &mut out, None, &AtomicBool::new(false)).unwrap();
            } else {
                export::document(1, &r, &p, vec![id], &Input::None)
                    .csv(&mut out)
                    .unwrap();
            }
            out.flush().unwrap();
            out.get_ref().sync_all().unwrap();
            println!(
                "mode={mode} seconds={end} export_ms={:.3} bytes={}",
                timer.elapsed().as_secs_f64() * 1000.,
                out.get_ref().metadata().unwrap().len()
            );
            return;
        }
        let doc = export::document(1, &r, &p, vec![id], &Input::None);
        let inputs = &doc.curves[1].rows;
        assert_eq!(inputs.len(), row.publications * 6);
        for (j, v) in inputs.iter().enumerate() {
            let i = (j / 6 + 1) as u64;
            let prn = CHANNELS[j % 6];
            assert_eq!(
                (v.stamp.sample, v.prn, v.y),
                (
                    i * STEP,
                    Some(prn),
                    (!i.is_multiple_of(257)).then(|| cn(i, prn))
                )
            );
        }
        println!(
            "export_ms={:.3} inputs={}",
            timer.elapsed().as_secs_f64() * 1000.,
            inputs.len()
        );
    }
    println!(
        "mode={mode} duration={end} channels=6 columns=512 ms={ms:.3} mean={:?} count={} raw={} plotted={}",
        row.stats[4],
        reference.n,
        row.raw.len(),
        row.plots[1].points.len()
    );
}

#[test]
#[ignore = "isolated copy of first-pass three-frequency library"]
fn verified_recording_windows() {
    isolated();
    let db = Archive::open().unwrap();
    let records = db.records().unwrap();
    let rec = records.iter().find(|r| r.id == 5).unwrap();
    let run = db
        .read_experiment(5, &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let loc = indexed::Window::new(&run).unwrap();
    let series = loc.series();
    let mut source = vec![];
    crate::l2c::visit_l5(loc.archive, 0, loc.end, |e| {
        source.push(e);
        Ok(())
    })
    .unwrap();
    assert_eq!(source.len(), 300);
    let stop = AtomicBool::new(false);
    let mut seen = 0;
    let interrupted = loc.visit(
        [0., series.end],
        None,
        &stop,
        &mut Default::default(),
        |_| {
            seen += 1;
            stop.store(true, Ordering::Release);
        },
    );
    assert_eq!(
        interrupted.unwrap_err().kind(),
        std::io::ErrorKind::Interrupted
    );
    assert_eq!(seen, 1);
    let absent = Prefs {
        prn: Some(1),
        ..prefs()
    };
    let missing = report::build(&[&series], &absent, None).unwrap();
    assert!(missing.rows[0].stats.iter().all(Option::is_none));
    for window in [
        None,
        Some([3., 5.]),
        Some([58., series.end]),
        Some([series.end, series.end + 1.]),
    ] {
        let p = Prefs { window, ..prefs() };
        let r = report::build(&[&series], &p, None).unwrap();
        let row = &r.rows[0];
        let reference: Vec<_> = source
            .iter()
            .filter(|e| (r.window[0]..=r.window[1]).contains(&(e.sample as f64 / FS as f64)))
            .map(|e| {
                (
                    e.sample,
                    e.channels
                        .iter()
                        .find(|c| c.prn == 28)
                        .unwrap()
                        .cn0_dbhz
                        .unwrap()
                        .0,
                )
            })
            .collect();
        assert_eq!(row.publications, reference.len());
        assert_eq!(
            row.stats[4],
            Some(reference.iter().map(|v| v.1).sum::<f64>() / reference.len() as f64)
        );
        for k in [0, 1, 2, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
            assert_eq!(row.stats[k], None, "{k}")
        }
        let identity = || Identity {
            id: Some(5),
            source: rec.source.clone(),
            settings: rec.settings,
            name: "L5".into(),
            simulated: false,
        };
        let d = export::document(1, &r, &p, vec![identity()], &Input::None);
        let options = crate::workbench::paper::Options {
            style: Default::default(),
            width: 2400,
            height: 1500,
            x: None,
            y: None,
        };
        for format in ["json", "csv"] {
            let mut expected = vec![];
            if format == "json" {
                serde_json::to_writer_pretty(&mut expected, &d.report(options)).unwrap();
            } else {
                d.csv(&mut expected).unwrap();
            }
            let mut stream = vec![];
            export::Selection {
                metric: 1,
                report: &r,
                prefs: &p,
                input: &Input::None,
                runs: vec![identity()],
            }
            .write(&mut stream, format, options, &AtomicBool::new(false))
            .unwrap();
            assert_eq!(stream, expected, "{format} in {:?}", r.window);
        }
        assert_eq!(d.curves.len(), 2);
        for curve in d.curves {
            assert_eq!(curve.rows.len(), reference.len());
            for (v, &(sample, value)) in curve.rows.iter().zip(&reference) {
                assert_eq!(v.stamp.sample, sample);
                assert_eq!(v.y, Some(value));
                assert_eq!(v.stamp.gps, None);
            }
        }
        println!(
            "window={:?} n={} mean={:?}",
            r.window, row.publications, row.stats[4]
        );
    }
    let mut cache = Cache::default();
    let mut q = Request {
        prefs: Prefs {
            ids: vec![1, 3, 5],
            base: Some(1),
            ..prefs()
        },
        settings: [1, 3, 5]
            .iter()
            .map(|id| records.iter().find(|r| r.id == *id).unwrap().settings)
            .collect(),
        input: Input::None,
        cancel: Arc::default(),
    };
    let a = cache.compute(&db, &q).unwrap().unwrap();
    q.prefs.require_cl = false;
    q.prefs.base = Some(5);
    let b = cache.compute(&db, &q).unwrap().unwrap();
    assert_eq!(a.rows[2].stats, b.rows[2].stats);
    assert!(b.rows.iter().all(|row| row.matched == 0));
    q.prefs.gps = true;
    assert!(matches!(cache.compute(&db, &q), Err(Failure::NoGps(5))));
}

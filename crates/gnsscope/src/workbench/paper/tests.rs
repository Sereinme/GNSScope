use super::*;

fn sample() -> Document {
    let rows = [Some(1.), Some(3.), None, Some(2.), Some(0.)]
        .into_iter()
        .enumerate()
        .map(|(i, y)| Datum {
            x: Some(i as f64),
            y,
            stamp: Stamp {
                sample: i as u64,
                elapsed: i as f64,
                gps: None,
            },
            ..Default::default()
        })
        .collect();
    Document {
        title: "GPS / G07".into(),
        x: "Time (s)",
        y: "Residual (m)",
        clock: "recording_elapsed",
        runs: vec![Identity {
            id: Some(3),
            source: Source::Demo,
            name: "demo".into(),
            settings: Settings::default(),
            simulated: true,
        }],
        curves: vec![Curve {
            run: 0,
            label: "G07".into(),
            rows,
            raw_only: false,
        }],
        baseline: None,
        heat: None,
        equal: false,
        details: json!({}),
    }
}
const OPT: Options = Options {
    style: Style {
        monochrome: false,
        bold: false,
        hide_grid: false,
    },
    width: 2400,
    height: 1500,
    x: None,
    y: None,
};

#[test]
fn batch_preserves_conflicts_and_reports_each_failure_and_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = dir.path().join("实验.json");
    let prior = dir.path().join("实验-cn0.pdf");
    std::fs::write(&prior, "previous").unwrap();
    let cancel = AtomicBool::default();
    let plot = batch::Plot {
        slug: "cn0",
        keep_axes: [true; 2],
        write: Box::new(|out, fmt, _, stop| match fmt {
            "json" => out.write_all(b"{}"),
            "svg" => out.write_all(b"complete"),
            "png" => {
                out.write_all(b"partial")?;
                Err(io::ErrorKind::StorageFull.into())
            }
            "csv" => {
                stop.store(true, Ordering::Release);
                out.write_all(b"stopped")
            }
            _ => panic!("must skip the existing PDF"),
        }),
    };
    let result = batch::Plan::Experiments {
        all: false,
        plots: vec![plot],
    }
    .run(&manifest, OPT, &cancel)
    .unwrap();
    assert_eq!(
        result,
        batch::Counts {
            saved: 1,
            conflict: 1,
            failed: 1,
            cancelled: 2
        }
    );
    let report: Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
    assert_eq!(
        report["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["status"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["saved", "conflict", "failed", "cancelled", "cancelled"]
    );
    assert_eq!(std::fs::read_to_string(&prior).unwrap(), "previous");
    assert_eq!(
        std::fs::read_to_string(dir.path().join("实验-cn0.svg")).unwrap(),
        "complete"
    );
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    let result = batch::Plan::Figure(Box::new(|| panic!("manifest already exists")))
        .run(&manifest, OPT, &cancel);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
}

#[test]
fn batch_embeds_the_original_report_without_rounding_sqm() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = dir.path().join("profiles.json");
    // A second float parse changed the last digit of this G31 measurement.
    let original = r#"{"sqm":{"ratio_i":0.9210541985440631},"sample":536860170}"#;
    let plan = batch::Plan::Experiments {
        all: true,
        plots: vec![batch::Plot {
            slug: "g31",
            keep_axes: [true; 2],
            write: Box::new(move |out, fmt, _, _| match fmt {
                "json" => out.write_all(original.as_bytes()),
                "svg" => out.write_all(b"<svg/>"),
                _ => unreachable!(),
            }),
        }],
    };
    let counts = plan.run(&manifest, OPT, &AtomicBool::default()).unwrap();
    assert_eq!(counts.saved, 1);
    let text = std::fs::read_to_string(manifest).unwrap();
    assert!(text.contains(original));
}

#[test]
fn batch_matches_single_export_and_uses_one_selection_in_all_five_formats() {
    let dir = tempfile::tempdir().unwrap();
    let manifest = dir.path().join("figure.json");
    let options = Options {
        style: Style {
            monochrome: true,
            bold: true,
            hide_grid: true,
        },
        x: Some([1., 4.]),
        ..OPT
    };
    let plan = batch::Plan::Figure(Box::new(sample));
    let result = plan
        .run(&manifest, options, &AtomicBool::default())
        .unwrap();
    assert_eq!(result.saved, 5);
    let batch: Value = serde_json::from_slice(&std::fs::read(manifest).unwrap()).unwrap();
    let report = &batch["figures"][0]["report"];
    assert_eq!(report["x_unit"], "Time (s)");
    assert_eq!(report["series"][0]["time_bounds"][0]["sample"], 1);
    assert_eq!(report["style"], json!(options.style));
    for format in ["json", "csv", "svg", "pdf", "png"] {
        let single = dir.path().join(format!("single.{format}"));
        save(&single, format, sample(), options).unwrap();
        assert!(
            std::fs::read(&single).unwrap()
                == std::fs::read(dir.path().join(format!("figure-figure.{format}"))).unwrap()
        );
    }
    let scene = scene::layout(&sample(), options).unwrap();
    assert!(
        scene
            .ops
            .iter()
            .any(|op| matches!(op, scene::Op::Path(_, _, 2.6, _)))
    );
    for op in scene.ops {
        let ink = match op {
            scene::Op::Path(_, ink, ..) | scene::Op::Rect(_, ink) => ink,
            scene::Op::Text(..) => scene.text_ink,
        };
        assert_eq!(ink, [ink[0]; 3]);
    }
}

#[test]
fn frequency_ticks_use_display_units_and_preserve_native_bounds() {
    for (half, unit) in [(5_115_000., "MHz"), (125_000., "kHz"), (140., "Hz")] {
        let (caption, marks) = scene::axis("Frequency (Hz)", [-half, half]);
        assert_eq!(caption, format!("Frequency ({unit})"));
        assert!(marks.iter().any(|(x, label)| *x == 0.5 && label == "0"));
        for ((a, x), (b, y)) in marks.iter().zip(marks.iter().rev()) {
            assert!((a + b - 1.).abs() < 1e-6);
            assert_eq!(x.parse::<f64>().unwrap(), -y.parse::<f64>().unwrap());
        }
    }
    for unit in ["Frequency (Hz)", "Elapsed time (s)", "North (m)"] {
        let (caption, marks) = scene::axis(unit, [1_500_000_000., 1_500_000_000.000_001]);
        assert!(caption.contains("offset"));
        assert!(marks.len() >= 3 && marks.windows(2).all(|w| w[0].1 != w[1].1));
    }
    let mut doc = sample();
    doc.x = "Frequency (Hz)";
    for row in &mut doc.curves[0].rows {
        row.x = row.x.map(|v| (v - 2.) * 1e6);
    }
    let opts = Options {
        x: Some([-1e6, 1e6]),
        ..OPT
    };
    doc.select(opts);
    let scene = scene::layout(&doc, opts).unwrap();
    assert!(
        scene
            .ops
            .iter()
            .any(|o| matches!(o,scene::Op::Text(_,s,_) if s=="Frequency (MHz)"))
    );
    let mut csv = vec![];
    doc.csv(&mut csv).unwrap();
    let csv = String::from_utf8(csv).unwrap();
    assert_eq!(csv.lines().count(), 4);
    assert!(csv.contains(",-1000000,Frequency (Hz),"));
    assert_eq!(doc.report(opts)["x_unit"], "Frequency (Hz)");
}

#[test]
fn waterfall_marks_are_discrete_with_no_line_legend() {
    let mut doc = sample();
    doc.x = "Frequency (Hz)";
    doc.y = "Elapsed time (s)";
    doc.heat = Some(Heat {
        step: 1000.,
        height: 0.001,
        limits: [-100., -20.],
    });
    for row in &mut doc.curves[0].rows {
        row.power = row.y.map(|_| -45.);
        row.y = Some(row.stamp.elapsed);
        row.x = Some(0.);
    }
    let scene = scene::layout(
        &doc,
        Options {
            x: Some([-2000., 2000.]),
            y: Some([-1., 5.]),
            ..OPT
        },
    )
    .unwrap();
    assert!(scene.ops.iter().any(
        |o| matches!(o,scene::Op::Text(_,s,_) if s.contains("Discrete FFT") && s.contains("gaps"))
    ));
    assert!(
        !scene
            .ops
            .iter()
            .any(|o| matches!(o,scene::Op::Path(_,_,w,_) if *w>1.))
    );
    let rows: Vec<_> = scene
        .ops
        .iter()
        .filter_map(|o| match o {
            scene::Op::Rect([_, y, w, h], _) if *w > 20. && *h < 10. => Some((*y, *h)),
            _ => None,
        })
        .collect();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|(_, h)| (1.99..=2.61).contains(h)));
    assert!(rows[1].0 - rows[2].0 > 1.9 * (rows[0].0 - rows[1].0));
}
#[test]
fn vector_output_preserves_breaks_and_uses_no_images() {
    let scene = scene::layout(&sample(), OPT).unwrap();
    assert_eq!(
        scene
            .ops
            .iter()
            .filter(|op| matches!(op,scene::Op::Path(_,_,w,_) if *w==1.7))
            .count(),
        2
    );
    let mut data = vec![];
    vector::svg(&scene, &mut data).unwrap();
    let svg = String::from_utf8(data).unwrap();
    assert!(svg.contains("<path") && svg.contains("Time (s)") && !svg.contains("<image"));
    let mut bytes = vec![];
    vector::pdf(&scene, &mut bytes).unwrap();
    let pdf = String::from_utf8_lossy(&bytes);
    assert!(pdf.starts_with("%PDF-1.4") && pdf.contains("/Helvetica") && !pdf.contains("/Image"));
    let offset = pdf
        .split("startxref\n")
        .nth(1)
        .unwrap()
        .lines()
        .next()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(bytes[offset..].starts_with(b"xref"));
}

#[test]
fn u4_png_has_real_pixels_and_dpi() {
    let mut bytes = vec![];
    raster::png(&scene::layout(&sample(), OPT).unwrap(), &mut bytes).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    assert_eq!(reader.info().size(), (2400, 1500));
    assert_eq!(reader.info().pixel_dims.unwrap().xppu, 11811);
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut pixels).unwrap();
    assert_eq!(&pixels[..3], &[255; 3]);
    assert!(
        pixels[..120 * 2400 * 3]
            .as_chunks::<3>()
            .0
            .iter()
            .any(|p| p[0] < 100)
    );
    assert!(
        pixels[300 * 2400 * 3..]
            .as_chunks::<3>()
            .0
            .iter()
            .any(|p| p[0] < 40 && p[2] > 130)
    );
}

#[test]
fn interrupted_failed_and_successful_publication_are_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("previous.json");
    let cancel = AtomicBool::new(false);
    for existing in [false, true] {
        if existing {
            std::fs::write(&path, "previous").unwrap();
        }
        for error in [io::ErrorKind::StorageFull, io::ErrorKind::Interrupted] {
            cancel.store(false, Ordering::Release);
            let failure = publish(&path, &cancel, |out| {
                out.write_all(b"incomplete")?;
                out.flush()?;
                if error == io::ErrorKind::Interrupted {
                    // Simulate a cancellation after rendering but before rename.
                    cancel.store(true, Ordering::Release);
                    Ok(())
                } else {
                    Err(error.into())
                }
            });
            assert_eq!(failure.unwrap_err().kind(), error);
            assert_eq!(
                std::fs::read_to_string(&path).ok().as_deref(),
                existing.then_some("previous")
            );
            assert_eq!(
                std::fs::read_dir(dir.path()).unwrap().count(),
                usize::from(existing)
            );
        }
    }
    cancel.store(false, Ordering::Release);
    publish(&path, &cancel, |out| out.write_all(b"complete")).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "complete");
    let occupied = dir.path().join("directory");
    std::fs::create_dir(&occupied).unwrap();
    assert!(publish(&occupied, &cancel, |out| out.write_all(b"test")).is_err());
    assert!(occupied.is_dir());
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn u4_interval_retains_missing_and_out_of_scale_values_and_failure_preserves_file() {
    let dir = crate::archive::test_directory("u4");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("interval.csv");
    let options = Options {
        x: Some([1., 3.]),
        y: Some([0., 1.]),
        ..OPT
    };
    save(&path, "csv", sample(), options).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.lines().count(), 4);
    assert!(text.lines().all(|row| row.split(',').count() == 27));
    assert!(
        text.contains(",missing,")
            && text.contains(",3,Residual (m),")
            && text.contains(",simulated,")
    );
    let mut doc = sample();
    for d in &mut doc.curves[0].rows {
        d.y = None;
    }
    assert!(save(&path, "svg", doc, options).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    save(&dir.join("report.json"), "json", sample(), options).unwrap();
    let report: Value =
        serde_json::from_slice(&std::fs::read(dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["series"][0]["status"]["missing"], 1);
    assert_eq!(report["runs"][0]["source_kind"], "simulated");
}

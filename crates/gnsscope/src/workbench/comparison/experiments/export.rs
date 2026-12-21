//! Export full measurements. Indexed runs reopen their immutable epoch window.
use super::*;
use crate::workbench::paper::{self, Curve, Datum, Identity, Stamp};
use serde_json::json;
use std::io::{self, Write};

#[test]
fn u4_raw_export_survives_decimation_and_sub_microsecond_gps() {
    let mut series = data::Series {
        end: 5000.,
        gap: 1.5,
        fix_gap: 1.5,
        ..Default::default()
    };
    for i in 0..5000 {
        let value = 30. + (i % 7) as f64;
        let mut r = data::Sample {
            sample: i,
            elapsed: i as f64,
            pvt: true,
            locks: Some(1.),
            gps: truth::gps(2435, 1. + i as f64 * 1e-8),
            observations: Arc::from([data::Observation {
                prn: 7,
                locked: true,
                cn: Some(value),
                ..Default::default()
            }]),
            ..Default::default()
        };
        r.cn.add(value);
        series.samples.push(r);
    }
    let p = Prefs {
        gps: true,
        ids: vec![2],
        prn: Some(7),
        ..Default::default()
    };
    let report = report::build(&[&series], &p, None).unwrap();
    assert!(report.rows[0].plots[1].points.len() < 5000);
    let id = Identity {
        id: Some(2),
        name: "test".into(),
        settings: Settings::default(),
        source: Source::Reference,
        simulated: false,
    };
    let d = document(1, &report, &p, vec![id], &Input::None);
    assert_eq!(d.curves[0].rows.len(), 5000);
    assert_eq!(d.curves[1].rows.len(), 5000);
    assert!(d.curves[1].raw_only);
    assert_eq!(d.curves[1].rows[1].prn, Some(7));
    assert_eq!(d.curves[0].rows[1].stamp.gps, Some((2435, 1.00000001)));
    assert!(d.curves[0].rows[1].x.unwrap() > 0.);
    assert_eq!(report.rows[0].stats[16], Some(5000.));
    let mut expected = vec![];
    d.csv(&mut expected).unwrap();
    let mut actual = vec![];
    let cancel = AtomicBool::new(false);
    csv(1, &report, &p, &d.runs, &mut actual, None, &cancel).unwrap();
    assert_eq!(actual, expected);
    let mut cropped = vec![];
    csv(
        1,
        &report,
        &p,
        &d.runs,
        &mut cropped,
        Some([0., d.curves[0].rows[1].x.unwrap()]),
        &cancel,
    )
    .unwrap();
    assert_eq!(String::from_utf8(cropped).unwrap().lines().count(), 5);
    assert!(
        csv(
            1,
            &report,
            &p,
            &d.runs,
            &mut io::sink(),
            Some([1., 2.]),
            &cancel
        )
        .is_err()
    );
    let mut trajectory = vec![];
    csv(
        9,
        &report,
        &p,
        &d.runs,
        &mut trajectory,
        Some([1., 2.]),
        &cancel,
    )
    .unwrap();
    assert_eq!(String::from_utf8(trajectory).unwrap().lines().count(), 5001);
    cancel.store(true, Ordering::Release);
    assert_eq!(
        csv(1, &report, &p, &d.runs, &mut io::sink(), None, &cancel)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

pub(super) struct Epoch {
    stamp: Stamp,
    observations: Arc<[data::Observation]>,
    pvt: bool,
    xyz: Option<truth::Point>,
    values: [Option<f64>; 6],
    pub xy: Option<[f64; 2]>,
    pub delta: Option<truth::Point>,
    pub split: [bool; report::PLOTS],
}
impl Epoch {
    pub fn new(r: &data::Sample, single: bool) -> Self {
        let residual = if single {
            r.residual.mean()
        } else {
            r.residual.rms()
        };
        Self {
            stamp: Stamp {
                sample: r.sample,
                elapsed: r.elapsed,
                gps: r.gps.map(truth::Gps::parts),
            },
            observations: r.observations.clone(),
            pvt: r.pvt,
            xyz: r.xyz,
            values: [r.locks, r.cn.mean(), residual, r.height, r.speed, r.pdop],
            xy: None,
            delta: None,
            split: [false; report::PLOTS],
        }
    }
    pub(super) fn coordinate(
        &self,
        k: usize,
        origin: Option<truth::Gps>,
    ) -> (Option<f64>, Option<f64>) {
        let time = if let Some(origin) = origin {
            self.stamp
                .gps
                .and_then(|(w, s)| truth::gps(w, s))
                .map(|t| t.since(origin))
        } else {
            Some(self.stamp.elapsed)
        };
        match k {
            0..=5 => (time, self.values[k]),
            6..=8 => (time, self.delta.map(|v| v[k - 6])),
            _ => (self.xy.map(|p| p[0]), self.xy.map(|p| p[1])),
        }
    }
}
const METRICS: [(&str, &str); 10] = [
    ("Tracking", "Locked channels (count)"),
    ("Carrier-to-noise density", "C/N0 (dB-Hz)"),
    ("Pseudorange residual", "Residual (m)"),
    ("Ellipsoidal height", "Height (m)"),
    ("Speed", "Speed (m/s)"),
    ("Position dilution", "PDOP (unitless)"),
    ("East", "East (m)"),
    ("North", "North (m)"),
    ("Up", "Up (m)"),
    ("Horizontal trajectory", "North (m)"),
];
fn units(k: usize, p: &Prefs) -> (&'static str, &'static str) {
    let x = if k == 9 {
        "East (m)"
    } else if p.gps {
        "GPS time since common start (s)"
    } else {
        "Elapsed time (s)"
    };
    let y = if k == 2 && p.prn.is_none() {
        "Residual RMS (m)"
    } else {
        METRICS[k].1
    };
    (x, y)
}
fn label(k: usize, p: &Prefs, runs: &[Identity], i: usize) -> String {
    let id = p.ids[i];
    let suffix = if Some(id) == p.base { " (base)" } else { "" };
    let component = if k <= 2 && runs[i].settings.signal == Signal::L2c {
        if p.require_cl {
            "L2C CM+CL locked"
        } else {
            "L2C CM tracking"
        }
    } else {
        runs[i].component()
    };
    format!("#{id} {component}{suffix}")
}
impl Epoch {
    fn append(
        &self,
        k: usize,
        p: &Prefs,
        origin: Option<truth::Gps>,
        raw: bool,
        rows: &mut Vec<Datum>,
    ) {
        let e = self;
        let (x, y) = e.coordinate(k, origin);
        if !raw {
            let absent = if k <= 1 {
                e.values[0].is_none()
            } else {
                !e.pvt
            };
            rows.push(Datum {
                stamp: e.stamp,
                x,
                y,
                prn: p.prn.filter(|_| k <= 2),
                split: e.split[k],
                between_fixes: k >= 2 && !e.pvt,
                status: if absent { "not_sampled" } else { "" },
                ecef: e.xyz,
                ..Default::default()
            });
        } else if k == 1 || k == 2 {
            for o in e.observations.iter() {
                let (value, status) = if k == 1 {
                    (o.cn, if o.locked { "" } else { "unlocked" })
                } else {
                    (
                        o.residual,
                        if !e.pvt {
                            "not_sampled"
                        } else if o.used {
                            ""
                        } else {
                            "not_used"
                        },
                    )
                };
                rows.push(Datum {
                    stamp: e.stamp,
                    x,
                    y: value,
                    prn: Some(o.prn),
                    status,
                    ..Default::default()
                });
            }
        }
    }
}
fn visit(
    r: &report::Report,
    p: &Prefs,
    i: usize,
    inputs_only: bool,
    cancel: &AtomicBool,
    mut append: impl FnMut(&Epoch) -> io::Result<()>,
) -> io::Result<()> {
    let row = &r.rows[i];
    if let Some(index) = row.index {
        let mut stream = report::Stream::new(r.window, r.origin, r.static_reference, p.prn);
        let count = index.try_visit(r.window, p.prn, cancel, &mut Default::default(), |s| {
            // Input curves carry the epoch stamp and signed channel values only.
            if inputs_only {
                append(&Epoch::new(s, p.prn.is_some()))
            } else {
                append(&stream.push(s))
            }
        })?;
        if count != row.publications {
            return Err(io::Error::other("L5 epoch count changed"));
        }
    } else {
        for e in &row.raw {
            if cancel.load(Ordering::Acquire) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            append(e)?;
        }
    }
    Ok(())
}
fn clock(p: &Prefs) -> &'static str {
    if p.gps {
        "corrected_gps"
    } else {
        "recording_elapsed"
    }
}
pub(super) fn csv(
    k: usize,
    r: &report::Report,
    p: &Prefs,
    runs: &[Identity],
    out: &mut dyn Write,
    limits: Option<paper::Range>,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let (x, y) = units(k, p);
    let csv = paper::Csv {
        runs,
        x,
        y,
        clock: clock(p),
        baseline: p.base,
        heat: false,
    };
    csv.header(out)?;
    let origin = r.gps_bounds.and_then(|[(w, s), _]| truth::gps(w, s));
    let mut written = 0;
    for i in 0..r.rows.len() {
        let mut curve = Curve {
            run: i,
            label: label(k, p, runs, i),
            rows: vec![],
            raw_only: false,
        };
        // CSV groups all trace rows before all channel inputs of each run.
        // Revisit the immutable window for inputs, retaining only one epoch.
        for raw in [false, true] {
            if raw {
                if !matches!(k, 1 | 2) {
                    break;
                }
                curve.raw_only = true;
                curve.label.push_str(" channel");
            }
            visit(r, p, i, raw, cancel, |e| {
                curve.rows.clear();
                e.append(k, p, origin, raw, &mut curve.rows);
                written += csv.curve(out, &curve, if k == 9 { None } else { limits })?;
                Ok(())
            })
            .map_err(|err| io::Error::new(err.kind(), format!("#{} · {err}", p.ids[i])))?;
        }
    }
    if written == 0 {
        return Err(io::Error::other("Empty interval"));
    }
    Ok(())
}
pub(super) fn document(
    k: usize,
    r: &report::Report,
    p: &Prefs,
    runs: Vec<Identity>,
    input: &Input,
) -> paper::Document {
    let mut curves = vec![];
    let mut stats = vec![];
    let origin = r.gps_bounds.and_then(|[(w, s), _]| truth::gps(w, s));
    let l5_base = *input == Input::None
        && p.ids
            .iter()
            .zip(&r.rows)
            .any(|(&id, row)| Some(id) == p.base && row.index.is_some());
    for (i, row) in r.rows.iter().enumerate() {
        let id = p.ids[i];
        let label = label(k, p, &runs, i);
        let mut rows = vec![];
        let mut inputs = vec![];
        if visit(r, p, i, false, &AtomicBool::new(false), |e| {
            e.append(k, p, origin, false, &mut rows);
            e.append(k, p, origin, true, &mut inputs);
            Ok(())
        })
        .is_err()
        {
            // The paper writer rejects empty documents before touching a destination.
            // Never publish an incomplete multi-run export.
            curves.clear();
            break;
        }
        curves.push(Curve {
            run: i,
            label: label.clone(),
            rows,
            raw_only: false,
        });
        if !inputs.is_empty() {
            curves.push(Curve {
                run: i,
                label: format!("{label} channel"),
                rows: inputs,
                raw_only: true,
            })
        }
        stats.push(json!({
            "id":id,"fixes":row.stats[6].map(|_|row.fixes),
            "matched":(!l5_base && (row.index.is_none() || row.matched>0)).then_some(row.matched),
            "full_run_timed_fixes":row.index.is_none().then_some(row.timed),
            "full_run_fixes":row.index.is_none().then_some(row.total),
            "cn0_mean_dbhz":row.stats[4],"cn0_count":row.stats[16],
            "residual_rms_m":row.stats[5],"residual_count":row.stats[15],
            "enu_3d_rms_m":&row.stats[11..15]
        }));
    }
    let (x, y) = units(k, p);
    let scope = match k {
        0..=2 => p
            .prn
            .map_or_else(|| "All PRNs".into(), |n| format!("G{n:02}")),
        6..=8 if *input == Input::None => "Relative to baseline".into(),
        6..=8 => "Truth error".into(),
        _ => "Selected PVT".into(),
    };
    let reference = match input {
        Input::None => json!("relative only"),
        Input::Static(x) => json!({"ecef_m":x}),
        Input::File(path, _) => {
            json!({"csv":path.display().to_string(),"max_interpolation_gap_s":truth::GAP})
        }
    };
    let mut title = format!("GPS   /   {}   /   {scope}", METRICS[k].0);
    if k != 9
        && let Some([(week, sow), _]) = r.gps_bounds
    {
        title.push_str(&format!("   /   W{week} + {sow} s"));
    }
    paper::Document {
        title,
        x,
        y,
        clock: clock(p),
        runs,
        curves,
        baseline: p.base,
        heat: None,
        equal: k == 9,
        details: json!({
            "prn_filter_channels_only":p.prn,"l2c_channels_require_cm_and_cl_lock":p.require_cl,
            "common_window_s":r.window,"gps_week_sow_bounds":r.gps_bounds,
            "origin_ecef_m":r.origin,"reference":reference,"common_window_statistics_before_axis_crop":stats,
            "observations":"L1 confirmed lock, L2C CM lock, L5 Q5 pilot lock. L5 comparisons use elapsed time only. C/N0 means use locked observations. No independent CL C/N0. Residuals use selected PVT only. Input residuals are signed metres, trace is RMS for all PRNs. Sample gaps are never interpolated. GPS mode excludes untagged snapshots."
        }),
    }
}
pub(super) fn tray(s: &State, t: Theme, r: &Arc<report::Report>, k: usize) -> El {
    let (mut x, y) = units(k, &s.experiments.prefs);
    if k != 9 && r.gps_bounds.is_some() {
        x = s.ui.language.choose(x, "距 GPS 公共起点 (s)")
    }
    let r = r.clone();
    paper::comparison_tray(
        s,
        t,
        format!("experiments-plot-{k}"),
        &format!("X · {x}   Y · {y}"),
        move |s, stream| {
            let prefs = s.experiments.prefs.clone();
            let input = s.experiments.input.clone();
            let r = r.clone();
            let runs: Vec<_> = prefs
                .ids
                .iter()
                .enumerate()
                .map(|(i, &id)| {
                    let rec = s
                        .records
                        .iter()
                        .find(|v| v.id == id)
                        .expect("selected completed run");
                    let name = s
                        .projects
                        .run_name(id)
                        .filter(|n| !n.trim().is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| rec.source.name());
                    Identity {
                        id: Some(id),
                        name,
                        source: rec.source.clone(),
                        settings: rec.settings,
                        simulated: r.rows[i].simulated,
                    }
                })
                .collect();
            if stream {
                paper::Export::Csv(Box::new(move |out, limits, cancel| {
                    csv(k, &r, &prefs, &runs, out, limits, cancel)
                }))
            } else {
                paper::Export::Figure(Box::new(move || document(k, &r, &prefs, runs, &input)))
            }
        },
    )
}

//! Retain report inputs before plotting reduces them. No re-read of truth or IQ.
use super::*;
use crate::workbench::paper::{self, Curve, Datum, Identity, Stamp};
use serde_json::json;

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
    fn coordinate(&self, k: usize, origin: Option<truth::Gps>) -> (Option<f64>, Option<f64>) {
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
fn document(
    k: usize,
    r: &report::Report,
    p: &Prefs,
    runs: Vec<Identity>,
    input: &Input,
) -> paper::Document {
    let mut curves = vec![];
    let mut stats = vec![];
    let origin = r.gps_bounds.and_then(|[(w, s), _]| truth::gps(w, s));
    for (i, row) in r.rows.iter().enumerate() {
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
        let label = format!("#{id} {component}{suffix}");
        let mut rows = vec![];
        let mut inputs = vec![];
        for e in &row.raw {
            let (x, y) = e.coordinate(k, origin);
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
            if k == 1 || k == 2 {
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
                    inputs.push(Datum {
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
        stats.push(json!({"id":id,"fixes":row.fixes,"matched":row.matched,"full_run_timed_fixes":row.timed,"full_run_fixes":row.total,"cn0_mean_dbhz":row.stats[4],"cn0_count":row.stats[16],"residual_rms_m":row.stats[5],"residual_count":row.stats[15],"enu_3d_rms_m":&row.stats[11..15]}));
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
        clock: if p.gps {
            "corrected_gps"
        } else {
            "recording_elapsed"
        },
        runs,
        curves,
        baseline: p.base,
        heat: None,
        equal: k == 9,
        details: json!({
            "prn_filter_channels_only":p.prn,"l2c_channels_require_cm_and_cl_lock":p.require_cl,
            "common_window_s":r.window,"gps_week_sow_bounds":r.gps_bounds,
            "origin_ecef_m":r.origin,"reference":reference,"common_window_statistics_before_axis_crop":stats,
            "observations":"L1 confirmed lock, L2C CM lock. C/N0 means use locked observations. No independent CL C/N0. Residuals use selected PVT only. Input residuals are signed metres, trace is RMS for all PRNs. Sample gaps are never interpolated. GPS mode excludes untagged snapshots."
        }),
    }
}
pub(super) fn tray(s: &State, t: Theme, r: &Arc<report::Report>, k: usize) -> El {
    let (mut x, y) = units(k, &s.experiments.prefs);
    if k != 9 && r.gps_bounds.is_some() {
        x = s.ui.language.choose(x, "距 GPS 公共起点 (s)")
    }
    let r = r.clone();
    paper::tray(
        s,
        t,
        format!("experiments-plot-{k}"),
        &format!("X · {x}   Y · {y}"),
        [None, None],
        true,
        move |s| {
            let prefs = s.experiments.prefs.clone();
            let input = s.experiments.input.clone();
            let r = r.clone();
            let runs = prefs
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
            Box::new(move || document(k, &r, &prefs, runs, &input))
        },
    )
}

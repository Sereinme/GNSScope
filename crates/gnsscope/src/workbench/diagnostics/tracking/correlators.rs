use super::*;
use crate::{
    workbench::{UI_DETAIL, literal, paper},
    workspace::Analysis,
};
use std::sync::Arc;

// Each pane is reset on a run change. During playback the immutable prefix can
// be reused, including while an export still holds the previous snapshot.
#[derive(Default)]
pub(in crate::workbench::diagnostics) struct CorrelatorCache(std::cell::RefCell<Series>);
#[derive(Default)]
struct Series {
    key: (Option<i64>, usize, u8, bool, usize),
    rows: Arc<Vec<Reading>>,
    available: bool,
}
impl CorrelatorCache {
    fn samples(
        &self,
        run: &Run,
        run_id: Option<i64>,
        prn: u8,
        raw: bool,
        hz: usize,
    ) -> (Arc<Vec<Reading>>, bool) {
        let key = (run_id, run.epochs.as_ptr() as usize, prn, raw, hz);
        let mut series = self.0.borrow_mut();
        if series.key != key || series.rows.len() > run.epochs.len() {
            *series = Series {
                key,
                ..Default::default()
            }
        }
        let start = series.rows.len();
        if start < run.epochs.len() {
            let Series {
                rows, available, ..
            } = &mut *series;
            Arc::make_mut(rows).extend(run.epochs[start..].iter().map(|e| {
                let r = reading(e, prn, raw, hz as f64);
                *available |= r.values.iter().any(Option::is_some);
                r
            }));
        }
        (series.rows.clone(), series.available)
    }
}

#[derive(Clone, Copy)]
struct Reading {
    stamp: paper::Stamp,
    iq: Option<[f32; 2]>,
    values: [Option<f64>; 3],
    status: &'static str,
}
fn reading(e: &Epoch, prn: u8, raw: bool, hz: f64) -> Reading {
    let track = e.telemetry.tracks.iter().find(|t| t.prn == prn);
    let allowed = raw || locked::track_at(e, prn).is_some();
    let status = if track.is_none() {
        "not_sampled"
    } else if !allowed {
        "unlocked"
    } else {
        ""
    };
    let mut values = [None; 3];
    let mut iq = None;
    if let Some(t) = track.filter(|_| allowed) {
        let [i, q] = t.prompt.map(f64::from);
        values =
            [f64::from(t.early), i.hypot(q), f64::from(t.late)].map(|v| v.is_finite().then_some(v));
        iq = values[1].map(|_| t.prompt);
    }
    Reading {
        stamp: paper::Stamp {
            sample: e.start_sample as u64,
            elapsed: e.start_sample as f64 / hz,
            gps: None,
        },
        iq,
        values,
        status,
    }
}
const NAMES: [&str; 3] = ["E", "|P|", "L"];
pub(super) fn taps(s: &Analysis<'_>, t: Theme, e: &Epoch, prn: u8, raw: bool) -> El {
    let settings = s.shown_settings();
    let spacing = settings.spacing_chips;
    let r = reading(e, prn, raw, settings.sample_rate_hz.max(1) as f64);
    paper::tray(
        s,
        t,
        s.control_key("correlator-taps"),
        s.ui.language
            .choose("X · chip   Y · receiver units", "X · chip   Y · 接收机单位"),
        [Some([-1., 1.]), None],
        r.values.iter().any(Option::is_some),
        move |s| {
            let id = paper::Identity::current(s);
            Box::new(move || {
                let mut doc = document(id, &[r], prn, raw);
                doc.title = format!(
                    "GPS L1 C/A   /   G{prn:02} discrete taps   /   {:.9} s",
                    r.stamp.elapsed
                );
                doc.x = "Code delay (chip)";
                doc.details["taps"] = serde_json::json!({"delay_chips":[-spacing,0.,spacing],"normalized":false,"sample":r.stamp.sample});
                for (curve, delay) in doc.curves.iter_mut().zip([-spacing, 0., spacing]) {
                    curve.rows[0].x = Some(delay);
                }
                doc
            })
        },
    )
}
fn document(id: paper::Identity, readings: &[Reading], prn: u8, raw: bool) -> paper::Document {
    let curves = NAMES
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut gap = true;
            let rows = readings
                .iter()
                .map(|r| {
                    let y = r.values[i];
                    let split = gap && y.is_some();
                    gap = y.is_none();
                    paper::Datum {
                        stamp: r.stamp,
                        x: Some(r.stamp.elapsed),
                        y,
                        prn: Some(prn),
                        iq: r.iq,
                        split,
                        status: r.status,
                        ..Default::default()
                    }
                })
                .collect();
            paper::Curve {
                run: 0,
                label: name.to_string(),
                rows,
                raw_only: false,
            }
        })
        .collect();
    paper::Document {
        title: format!("GPS L1 C/A   /   G{prn:02} correlator magnitudes"),
        x: "Elapsed time (s)",
        y: "Magnitude (receiver units)",
        clock: "recording_elapsed",
        runs: vec![id],
        curves,
        baseline: None,
        heat: None,
        equal: false,
        details: serde_json::json!({"prn":prn,"raw_tracking":raw,"prompt":"hypot(prompt_i, prompt_q)","taps":"E, |P|, L vs sample time. No interpolation in code delay."}),
    }
}
pub(super) fn view(
    s: &Analysis<'_>,
    t: Theme,
    run: &Run,
    selected: Option<u8>,
    raw: bool,
    large: bool,
) -> El {
    let l = s.ui.language;
    let mut block = card(
        t,
        if large {
            "correlator-expanded"
        } else {
            "correlator-series"
        },
    );
    let Some(prn) = selected else {
        return block.child(
            literal(
                l.choose(
                    "Select a tracked satellite to inspect E / |P| / L.",
                    "请选择跟踪卫星以查看 E / |P| / L。",
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        );
    };
    let hz = s.shown_settings().sample_rate_hz.max(1);
    let (samples, available) =
        s.diagnostics
            .correlators
            .samples(run, s.completed_run_id(), prn, raw, hz);
    let title = l.choose("Correlators over time", "相关器时序");
    block = block.child(literal(format!("{title} · G{prn:02}"), TITLE, t.ink));
    if available {
        let lines = NAMES
            .into_iter()
            .enumerate()
            .map(|(i, name)| Line {
                id: i as u8,
                name: name.into(),
                ink: [t.amber, t.cyan, t.danger][i],
                width: 1.5,
                points: samples
                    .iter()
                    .map(|r| r.values[i].map(|y| [r.stamp.elapsed as f32, y as f32]))
                    .collect(),
            })
            .collect();
        let unit = l.choose("receiver units", "接收机单位");
        block = block.child(chart::view(
            s,
            t,
            Chart {
                id: Id::Correlator,
                title: unit,
                unit,
                lines,
                range: (0., 1.),
                decimals: 3,
                height: 184.,
                selected_line: Some(1),
                marks: vec![],
            },
            large,
        ));
        if let Some(r) = samples.get(s.cursor()) {
            let [e, p, late] = r
                .values
                .map(|v| v.map_or_else(|| "—".into(), |v| format!("{v:.5}")));
            block = block.child(
                literal(
                    format!("{:.9} s · E {e}   |P| {p}   L {late}", r.stamp.elapsed),
                    MONO,
                    t.ink,
                )
                .key(if large {
                    "correlator-large-values"
                } else {
                    "correlator-values"
                })
                .wrap(),
            );
        }
    } else {
        block = block.child(
            literal(
                l.choose(
                    "No stored correlators for this PRN and lock filter.",
                    "此卫星及锁定筛选下没有已保存的相关器数据。",
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
    }
    if !large {
        block = block.child(paper::tray(
            s,
            t,
            s.control_key("correlator"),
            l.choose("X · s   Y · receiver units", "X · s   Y · 接收机单位"),
            s.diagnostics.charts.correlator_limits(),
            available,
            move |s| {
                let id = paper::Identity::current(s);
                let samples = samples.clone();
                Box::new(move || document(id, &samples, prn, raw))
            },
        ))
    }
    block
}

#[test]
fn different_record_replaces_cached_correlators_at_the_same_rate() {
    let mut run = crate::demo::run();
    run.epochs.swap(0, 51);
    run.epochs.truncate(1);
    let cache = CorrelatorCache::default();
    let prn = run.epochs[0].telemetry.tracks[0].prn;
    run.epochs[0].telemetry.tracks[0].prompt = [3., 4.];
    let (old, _) = cache.samples(&run, Some(1), prn, true, 100);
    run.epochs[0].telemetry.tracks[0].prompt = [5., 12.];
    let (new, _) = cache.samples(&run, Some(2), prn, true, 100);
    assert_eq!(old[0].values[1], Some(5.));
    assert_eq!(new[0].values[1], Some(13.));
}

#[test]
fn u4_prompt_magnitude_and_independent_gaps() {
    let mut s = crate::State::default();
    s.show_example();
    let e = &mut s.run.as_mut().unwrap().epochs[51];
    e.start_sample = 127;
    let track = e.telemetry.tracks.iter_mut().find(|v| v.prn == 16).unwrap();
    track.prompt = [-3., 4.];
    track.early = 7.;
    track.late = f32::NAN;
    let r = reading(e, 16, false, 100.);
    assert_eq!(r.stamp.elapsed, 1.27);
    assert_eq!(r.values, [Some(7.), Some(5.), None]);
    e.telemetry.tracks.retain(|t| t.prn != 16);
    let gap = reading(e, 16, true, 100.);
    assert_eq!(gap.status, "not_sampled");
    let d = document(paper::Identity::current(&s), &[r, gap, r], 16, true);
    assert!(d.curves[1].rows[2].split);
    assert_eq!(d.curves[1].rows[1].y, None);
    assert_eq!(d.curves[1].rows[0].iq, Some([-3., 4.]));
}

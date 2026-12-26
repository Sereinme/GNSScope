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
    sqm: [Option<f64>; 3],
    status: &'static str,
}
fn reading(e: &Epoch, prn: u8, raw: bool, hz: f64) -> Reading {
    let track = e.telemetry.tracks.iter().find(|t| t.prn == prn);
    let qualified = locked::track_at(e, prn);
    let allowed = raw || qualified.is_some();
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
        sqm: qualified.map_or([None; 3], TrackDiag::sqm),
        status,
    }
}
const NAMES: [&str; 3] = ["E", "|P|", "L"];
const SQM: [&str; 3] = ["Δ ratio", "Delta (I)", "Ratio (I)"];
pub(super) fn taps(s: &Analysis<'_>, t: Theme, e: &Epoch, prn: u8, raw: bool) -> El {
    let settings = s.shown_settings();
    let spacing = settings.spacing_chips;
    let r = reading(e, prn, raw, settings.sample_rate_hz.max(1) as f64);
    let track = e.telemetry.tracks.iter().find(|v| v.prn == prn);
    let limited = track.is_some_and(|v| v.profile_limited);
    let qualified = locked::track_at(e, prn).is_some();
    let profile = track
        .filter(|v| v.measured().is_some() && r.iq.is_some())
        .and_then(|v| v.profile.clone());
    let radius = profile.as_ref().map_or(1., |p| p.grid.radius());
    let index = s.cursor();
    paper::tray(
        s,
        t,
        s.control_key("correlator-taps"),
        s.ui.language
            .choose("X · chip   Y · receiver units", "X · chip   Y · 接收机单位"),
        [Some([-radius, radius]), None],
        r.values.iter().any(Option::is_some),
        move |s| {
            let id = paper::Identity::current(s);
            let profile = profile.clone();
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
                doc.details["epoch_index"] = serde_json::json!(index);
                doc.details["confirmed_lock"] = serde_json::json!(qualified);
                doc.details["profile_limited"] = serde_json::json!(limited);
                doc.details["sqm"] = serde_json::json!({"delta_ratio":r.sqm[0], "delta_i":r.sqm[1], "ratio_i":r.sqm[2]});
                if let Some(p) = profile {
                    doc.details["profile"] = serde_json::json!({"offset":"negative Early, positive Late", "step_chip":p.grid.step(),"half_range_chip":radius,"integration_ms":1,"early_late_i":p.sides_i,"normalization":"none"});
                    for (component, name) in ["Magnitude", "I", "Q"].into_iter().enumerate() {
                        let rows = p
                            .grid
                            .delays()
                            .zip(&p.iq)
                            .enumerate()
                            .map(|(bin, (x, tap))| {
                                let [i, q] = tap.map(f64::from);
                                paper::Datum {
                                    stamp: r.stamp,
                                    x: Some(x),
                                    y: Some([i.hypot(q), i, q][component]),
                                    prn: Some(prn),
                                    bin: Some(bin),
                                    split: bin == 0,
                                    ..Default::default()
                                }
                            })
                            .collect();
                        doc.curves.push(paper::Curve {
                            run: 0,
                            label: name.into(),
                            rows,
                            raw_only: component != 0,
                        });
                    }
                }
                doc
            })
        },
    )
}
fn document(id: paper::Identity, readings: &[Reading], prn: u8, raw: bool) -> paper::Document {
    series_document(id, readings, prn, raw, false)
}
fn series_document(
    id: paper::Identity,
    readings: &[Reading],
    prn: u8,
    raw: bool,
    sqm: bool,
) -> paper::Document {
    let curves = (if sqm { SQM } else { NAMES })
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let mut gap = true;
            let rows = readings
                .iter()
                .map(|r| {
                    let y = if sqm { r.sqm[i] } else { r.values[i] };
                    let split = gap && y.is_some();
                    gap = y.is_none();
                    paper::Datum {
                        stamp: r.stamp,
                        x: Some(r.stamp.elapsed),
                        y,
                        prn: Some(prn),
                        iq: r.iq,
                        split,
                        status: if sqm && y.is_none() && r.status.is_empty() {
                            "unqualified_or_missing"
                        } else {
                            r.status
                        },
                        ..Default::default()
                    }
                })
                .collect();
            paper::Curve {
                run: 0,
                // The PDF writer uses a Type 1 Latin font.
                label: name.replace('Δ', "Delta"),
                rows,
                raw_only: false,
            }
        })
        .collect();
    let spacing = id.settings.spacing_chips;
    let mut doc = paper::Document {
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
    };
    if sqm {
        doc.title = format!("GPS L1 C/A   /   G{prn:02} signal quality");
        doc.y = "SQM (dimensionless)";
        doc.details = serde_json::json!({"prn":prn,"requires_confirmed_lock":true,"taps_chip":[-spacing,0.,spacing],"delta_ratio":"(|E|-|L|)/|P|", "delta_i":"(Ie-Il)/Ip", "ratio_i":"(Ie+Il)/Ip", "valid":"absolute denominator > 1e-6 * max(1, |P|, |E|, |L|)"});
    }
    doc
}

pub(super) fn sqm_view(
    s: &Analysis<'_>,
    t: Theme,
    run: &Run,
    selected: Option<u8>,
    large: bool,
) -> El {
    let l = s.ui.language;
    let mut block = card(if large { "sqm-expanded" } else { "sqm-series" });
    let Some(prn) = selected else {
        return block.child(literal(
            l.choose("Select a satellite for SQM.", "请选择卫星查看 SQM。"),
            UI_DETAIL,
            t.muted,
        ));
    };
    let hz = s.shown_settings().sample_rate_hz.max(1);
    let (samples, _) = s.diagnostics.correlators.samples(
        run,
        s.completed_run_id(),
        prn,
        s.diagnostics.raw_tracking,
        hz,
    );
    let title = l.choose("Signal quality", "信号质量监测");
    block = block.child(section_title(
        t,
        Icon::Trace,
        format!("{title} · G{prn:02}"),
    ));
    let lines: Vec<_> = SQM
        .into_iter()
        .enumerate()
        .filter(|(i, _)| samples.iter().any(|r| r.sqm[*i].is_some()))
        .map(|(i, name)| Line {
            id: i as u8,
            name: name.into(),
            ink: [t.cyan, t.amber, t.danger][i],
            width: if i == 0 { 2. } else { 1.35 },
            points: samples
                .iter()
                .map(|r| r.sqm[i].map(|v| [r.stamp.elapsed as f32, v as f32]))
                .collect(),
        })
        .collect();
    if lines.is_empty() {
        return block.child(
            literal(
                l.choose(
                    "SQM needs confirmed lock and a valid Prompt.",
                    "SQM 需要确认锁定和有效的 Prompt。",
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        );
    }
    let unit = l.choose("dimensionless", "无量纲");
    block = block.child(chart::view(
        s,
        t,
        Chart {
            id: Id::Sqm,
            title: unit,
            unit,
            lines,
            range: (-1., 1.),
            decimals: 4,
            height: 176.,
            selected_line: Some(0),
            marks: vec![],
        },
        large,
    ));
    if let Some(r) = samples.get(s.cursor()) {
        let values = SQM
            .into_iter()
            .zip(r.sqm)
            .map(|(name, v)| format!("{name} {}", signed(v, 5, "")))
            .collect::<Vec<_>>()
            .join("   ");
        block = block.child(
            literal(format!("{:.9} s · {values}", r.stamp.elapsed), MONO, t.ink)
                .key(if large {
                    "sqm-large-values"
                } else {
                    "sqm-values"
                })
                .wrap(),
        );
    }
    if !large {
        block = block.child(literal("Δ ratio = (|E| − |L|) / |P|    ·    Delta (I) = (IE − IL) / IP    ·    Ratio (I) = (IE + IL) / IP",UI_DETAIL,t.muted).wrap());
        block = block.child(paper::tray(
            s,
            t,
            s.control_key("sqm"),
            l.choose("X · s   Y · dimensionless", "X · s   Y · 无量纲"),
            s.diagnostics.charts.limits(Id::Sqm),
            true,
            move |s| {
                let id = paper::Identity::current(s);
                let samples = samples.clone();
                Box::new(move || series_document(id, &samples, prn, false, true))
            },
        ));
    }
    block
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
    let mut block = card(if large {
        "correlator-expanded"
    } else {
        "correlator-series"
    });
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
    block = block.child(section_title(
        t,
        Icon::Trace,
        format!("{title} · G{prn:02}"),
    ));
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
            s.diagnostics.charts.limits(Id::Correlator),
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
fn sqm_hand_check_gaps_raw_mode_and_recovery() {
    use crate::{config::ProfileGrid, telemetry::Profile};
    let mut s = crate::State::default();
    s.show_example();
    let e = &mut s.run.as_mut().unwrap().epochs[51];
    let profile = Arc::new(Profile {
        grid: ProfileGrid::Standard,
        sides_i: [-5., -2.],
        iq: vec![[0., 0.]; 21],
    });
    let track = e.telemetry.tracks.iter_mut().find(|v| v.prn == 16).unwrap();
    track.early = 8.;
    track.late = 4.;
    track.prompt = [-6., 8.];
    assert_eq!(track.sqm(), [Some(0.4), None, None]);
    track.profile = Some(profile);
    assert_eq!(track.sqm(), [Some(0.4), Some(0.5), Some(7. / 6.)]);
    track.prompt = [1e-12, 10.];
    assert_eq!(track.sqm(), [Some(0.4), None, None]);
    track.prompt = [0., 1e-12];
    assert_eq!(track.sqm(), [None; 3]);
    track.prompt = [-6., 8.];
    let locked = reading(e, 16, false, 1e6);
    let sat = e
        .telemetry
        .satellites
        .iter_mut()
        .find(|v| v.prn == 16)
        .unwrap();
    sat.channel = Channel::Lost;
    let lost = reading(e, 16, true, 1e6);
    assert_eq!(lost.sqm, [None; 3]);
    assert_eq!(lost.values, locked.values);
    e.telemetry
        .satellites
        .iter_mut()
        .find(|v| v.prn == 16)
        .unwrap()
        .channel = Channel::Healthy;
    let restored = reading(e, 16, false, 1e6);
    let doc = series_document(
        paper::Identity::current(&s),
        &[locked, lost, restored],
        16,
        false,
        true,
    );
    assert!(
        doc.curves
            .iter()
            .all(|c| c.rows[1].y.is_none() && c.rows[2].split)
    );
    assert_eq!(doc.curves[0].rows[2].y, Some(0.4));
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

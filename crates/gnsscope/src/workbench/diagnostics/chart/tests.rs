use super::*;
use crate::receiver::{Epoch, Run};
use crate::telemetry::{Channel, IqStats, Satellite, Telemetry};
use crate::{Dock, Page, Selection};
use rune::{Env, KeyEvent, Mods, Runtime, WheelEvent, runtime::ElementInfo};

fn runtime() -> Runtime<State> {
    runtime_at((1260., 890.))
}

fn runtime_at(size: (f32, f32)) -> Runtime<State> {
    let mut state = State {
        width: size.0,
        page: Page::Tracking,
        dock: Dock::Analysis,
        selection: Selection::Latest,
        focus_prn: Some(16),
        ..State::default()
    };
    let samples_per_ms = state.shown_settings().samples_per_ms();
    state.run = Some(Run {
        epochs: [
            (0, Channel::Healthy, 38.),
            (130, Channel::Healthy, 40.),
            (350, Channel::Lost, 59.),
            (800, Channel::Healthy, 44.),
        ]
        .into_iter()
        .map(|(ms, channel, value)| Epoch {
            samples: 10 * samples_per_ms,
            start_sample: ms * samples_per_ms,
            rms_dbfs: -25.,
            spectrum_dbfs: None,
            telemetry: Telemetry {
                satellites: [(16, channel, value), (24, Channel::Healthy, 42.)]
                    .map(|(prn, channel, cn0)| Satellite {
                        prn,
                        channel,
                        cn0: Some(cn0),
                        doppler: None,
                        pseudorange: None,
                        angles: None,
                    })
                    .to_vec(),
                ..Telemetry::default()
            },
        })
        .collect(),
        ..Run::default()
    });
    let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
    rt.frame(0.4);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn at(rt: &Runtime<State>, time: f64, y: f32) -> (f32, f32) {
    at_chart(rt, Id::Tracking, 0.81, time, y)
}

fn at_chart(rt: &Runtime<State>, id: Id, end: f64, time: f64, y: f32) -> (f32, f32) {
    let rect = element(rt, id.key()).rect;
    let span = id.state(&rt.state).x.unwrap_or(Span::new(0., end));
    (
        rect[0] + scale_x(span.fraction(time) as f32, rect[2]),
        rect[1] + y * rect[3],
    )
}

fn click(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.04);
}

fn tap(rt: &mut Runtime<State>, part: &str) {
    let point = rt.find(&Id::Tracking.element(part)).unwrap();
    click(rt, point);
}

fn click_at(rt: &mut Runtime<State>, time: f64, y: f32) {
    let point = at(rt, time, y);
    click(rt, point);
}

#[test]
fn completed_double_click_preserves_cursor_and_playback_in_both_views() {
    for playing in [false, true] {
        let mut rt = runtime();
        rt.update(|state, _| {
            state.select(1);
            if playing {
                state.play();
            }
        });
        rt.frame(0.1);
        for next in [Some(Id::Tracking), None] {
            let target = at(&rt, 0.42, 0.55);
            click(&mut rt, target);
            assert_eq!(rt.state.cursor(), 2);
            assert!(!rt.state.transport.playing);
            click(&mut rt, target);
            assert_eq!(rt.state.diagnostics.charts.expanded, next);
            assert_eq!(rt.state.cursor(), 1);
            assert_eq!(rt.state.transport.playing, playing);
            rt.frame(0.3);
        }
    }
}

#[test]
fn unrelated_clicks_and_a_second_press_that_becomes_a_drag_keep_the_seek() {
    let mut rt = runtime();
    let first = at(&rt, 0.19, 0.55);
    click(&mut rt, first);
    rt.frame(0.8);
    click(&mut rt, first);
    assert!(rt.state.diagnostics.charts.expanded.is_none());
    assert_eq!(rt.state.cursor(), 1);

    let second = at(&rt, 0.42, 0.55);
    click(&mut rt, second);
    assert!(rt.state.diagnostics.charts.expanded.is_none());
    assert_eq!(rt.state.cursor(), 2);
    rt.pointer_down(second.0, second.1);
    rt.frame(0.02);
    let end = at(&rt, 0.805, 0.55);
    rt.pointer_move(end.0, end.1);
    rt.frame(0.03);
    assert_eq!(rt.state.cursor(), 3);
    rt.pointer_up(end.0, end.1);
    rt.frame(0.03);
    assert_eq!(rt.state.cursor(), 3);
    assert!(rt.state.diagnostics.charts.expanded.is_none());
}

#[test]
fn click_after_expand_seeks_in_the_new_view_and_escape_keeps_it() {
    let mut rt = runtime();
    let target = at(&rt, 0.42, 0.55);
    click(&mut rt, target);
    click(&mut rt, target);
    assert_eq!(rt.state.cursor(), 0);
    assert_eq!(rt.state.diagnostics.charts.expanded, Some(Id::Tracking));
    click_at(&mut rt, 0.42, 0.55);
    assert_eq!(rt.state.diagnostics.charts.expanded, Some(Id::Tracking));
    assert_eq!(rt.state.cursor(), 2);
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.03);
    assert!(rt.state.diagnostics.charts.expanded.is_none());
    assert_eq!(rt.state.cursor(), 2);
}

fn value(rt: &Runtime<State>, part: &str) -> String {
    element(rt, &Id::Tracking.element(part)).text.unwrap()
}

fn enter(rt: &mut Runtime<State>, part: &str, text: &str) {
    rt.frame(0.35);
    tap(rt, part);
    assert!(
        element(rt, &Id::Tracking.element(part)).focused,
        "{part} should take focus"
    );
    for key in [Key::Command('a'), Key::Text(text.into())] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.04);
    }
}

#[test]
fn hover_uses_exact_missing_snapshot_without_seeking_and_wheel_keeps_anchor() {
    let mut rt = runtime();
    assert!(rt.find("tracking-history-reset").is_none());
    rt.update(|s, _| s.transport.playing = true);
    let (x, y) = at(&rt, 0.35, 0.4);
    rt.pointer_move(x, y);
    rt.frame(0.03);
    assert_eq!(value(&rt, "hover-readout"), "0.35 s  ·  G16 — dB-Hz");
    assert_eq!(rt.state.cursor(), 0);
    assert!(rt.state.transport.playing);
    rt.wheel_event(WheelEvent::new(0., -80.).at(x, y));
    rt.frame(0.03);
    let x_range = Id::Tracking.state(&rt.state).x.unwrap();
    assert!(x_range.width() < 0.81);
    assert!((x_range.at(0.35 / 0.81) - 0.35).abs() < 1e-6);
    assert!(rt.state.transport.playing);
    rt.pointer_leave();
    rt.frame(0.03);
    assert_eq!(element(&rt, "tracking-history-hover-readout").opacity, 0.0);
    tap(&mut rt, "reset");
    assert!(Id::Tracking.state(&rt.state).x.is_none());
    assert!(rt.find("tracking-history-reset").is_none());
    assert_eq!(rt.presented_focus_key(), Some("tracking-history"));
    click_at(&mut rt, 0.37, 0.6);
    assert_eq!(rt.state.cursor(), 2);
    assert!(!rt.state.transport.playing);
    assert_eq!(
        element(&rt, "tracking-selected-value").text.as_deref(),
        Some("—")
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Lost")
                && e.path.contains("tracking-selected-status"))
    );
}

#[test]
fn markers_follow_irregular_epochs_and_keep_missing_endpoints_empty() {
    let mut rt = runtime();
    let canvas = element(&rt, "tracking-history").rect;
    let a = element(&rt, "tracking-history-mark-a").rect;
    assert!(rt.find("tracking-history-clear-markers").is_none());
    tap(&mut rt, "mark-a");
    assert_eq!(element(&rt, "tracking-history").rect, canvas);
    click_at(&mut rt, 0.16, 0.5);
    // The marker is still releasing. Its centre and the plot must stay fixed.
    let marker = "tracking-history-mark-a";
    assert_eq!(rt.find(marker), Some((a[0] + a[2] / 2., a[1] + a[3] / 2.)));
    assert_eq!(element(&rt, "tracking-history").rect, canvas);
    rt.frame(0.14);
    assert_eq!(element(&rt, "tracking-history-mark-a").rect, a);
    assert!(rt.find("tracking-history-clear-markers").is_some());
    tap(&mut rt, "mark-b");
    click_at(&mut rt, 0.38, 0.5);
    assert_eq!(rt.state.cursor(), 0);
    assert_eq!(Id::Tracking.state(&rt.state).markers, [Some(1), Some(2)]);
    assert_eq!(value(&rt, "measure-a"), "0.13 s");
    assert_eq!(value(&rt, "measure-b"), "0.35 s");
    assert_eq!(value(&rt, "measure-a-value"), "40.0 dB-Hz");
    assert_eq!(value(&rt, "measure-b-value"), "—");
    assert_eq!(value(&rt, "delta-time"), "0.22 s");
    assert_eq!(value(&rt, "delta-value"), "—");
    assert_eq!(value(&rt, "interval-count"), "1");
    let rows = inspector_rows(&rt.state);
    assert!(
        rows.iter()
            .any(|(key, value)| key == "G16 · B" && value == "0.35 s  ·  —")
    );
    assert!(
        rows.iter()
            .any(|(key, value)| key == "Valid samples" && value == "1")
    );
    tap(&mut rt, "mark-b");
    click_at(&mut rt, 0.77, 0.6);
    assert_eq!(value(&rt, "delta-value"), "4.000 dB");
    assert_eq!(value(&rt, "interval-stats"), "40.0 / 44.0 / 42.0");
    rt.update(|state, _| state.ui.language = crate::preferences::Language::Chinese);
    let rows = inspector_rows(&rt.state);
    assert!(
        rows.iter()
            .any(|(key, value)| key == "有效样本" && value == "2")
    );
    tap(&mut rt, "clear-markers");
    assert_eq!(Id::Tracking.state(&rt.state).markers, [None; 2]);
    assert!(rt.find("tracking-history-clear-markers").is_none());
    assert_eq!(rt.presented_focus_key(), Some("tracking-history"));
    assert_eq!(element(&rt, "tracking-history").rect, canvas);
}

#[test]
fn labsat_spacing_click_and_drag_match_hover_and_marker() {
    for (page, id) in [(Page::Tracking, Id::Tracking), (Page::Signal, Id::IqLevel)] {
        let mut rt = runtime_at((1568., 900.));
        rt.update(|state, _| {
            state.choose_page(page);
            let samples_per_ms = state.shown_settings().samples_per_ms();
            for (i, (epoch, ms)) in state
                .run
                .as_mut()
                .unwrap()
                .epochs
                .iter_mut()
                .zip([54_500, 54_684, 54_831, 54_949])
                .enumerate()
            {
                epoch.start_sample = ms * samples_per_ms;
                epoch.telemetry.iq = (i != 2).then_some(IqStats {
                    rms_i: 0.1,
                    rms_q: 0.1,
                    ..IqStats::default()
                });
            }
        });
        rt.frame(0.3);
        let point = at_chart(&rt, id, 54.959, 54.808, 0.5);
        rt.pointer_move(point.0, point.1);
        rt.frame(0.03);
        let readout = element(&rt, &id.element("hover-readout")).text.unwrap();
        let expected = if id == Id::Tracking {
            "54.831 s  ·  G16 — dB-Hz"
        } else {
            "54.831 s  ·  I — dBFS"
        };
        assert_eq!(readout, expected, "{id:?}");
        click(&mut rt, point);
        assert_eq!(rt.state.cursor_ms(), 54_831, "{id:?}");

        let marker = rt.find(&id.element("mark-a")).unwrap();
        click(&mut rt, marker);
        click(&mut rt, point);
        assert_eq!(id.state(&rt.state).markers[0], Some(2));
        assert_eq!(rt.state.cursor_ms(), 54_831);

        rt.update(|state, _| state.select(1));
        rt.frame(0.2);
        let start = at_chart(&rt, id, 54.959, 54.65, 0.35);
        rt.pointer_down(start.0, start.1);
        rt.frame(0.02);
        rt.pointer_move(point.0, point.1);
        rt.frame(0.03);
        assert_eq!(rt.state.cursor_ms(), 54_831);
        rt.pointer_up(point.0, point.1);
        rt.frame(0.03);
        assert_eq!(rt.state.cursor_ms(), 54_831);
    }
}

#[test]
fn seek_respects_zoom_edges_and_empty_windows() {
    let mut rt = runtime();
    rt.update(|state, _| Id::Tracking.edit(state).x = Some(Span::new(0.25, 0.7)));
    rt.frame(0.25);
    let left = at(&rt, 0.25, 0.5);
    let right = at(&rt, 0.7, 0.5);
    click(&mut rt, left);
    assert_eq!(rt.state.cursor(), 2);
    assert_eq!(
        element(&rt, "tracking-selected-value").text.as_deref(),
        Some("—")
    );
    rt.pointer_down(left.0, left.1);
    rt.frame(0.02);
    rt.pointer_move(right.0, right.1);
    rt.frame(0.03);
    rt.pointer_up(right.0, right.1);
    rt.frame(0.03);
    assert_eq!(rt.state.cursor(), 2);

    rt.update(|state, _| {
        state.select(1);
        state.transport.playing = true;
        Id::Tracking.edit(state).x = Some(Span::new(0.42, 0.7));
    });
    rt.frame(0.25);
    let start = at(&rt, 0.48, 0.45);
    let end = at(&rt, 0.65, 0.6);
    rt.pointer_move(start.0, start.1);
    rt.frame(0.03);
    assert_eq!(element(&rt, "tracking-history-hover-readout").opacity, 0.0);
    click(&mut rt, start);
    assert_eq!(rt.state.cursor(), 1);
    assert!(rt.state.transport.playing);
    rt.pointer_down(start.0, start.1);
    rt.frame(0.02);
    rt.pointer_move(end.0, end.1);
    rt.frame(0.03);
    assert_eq!(rt.state.cursor(), 1);
    rt.pointer_up(end.0, end.1);
    rt.frame(0.03);
    assert_eq!(rt.state.cursor(), 1);
    assert!(rt.state.transport.playing);
}

#[test]
fn hover_and_seek_choose_the_earlier_epoch_at_a_decimal_midpoint() {
    let mut rt = runtime();
    rt.update(|state, _| {
        let samples_per_ms = state.shown_settings().samples_per_ms();
        let epochs = &mut state.run.as_mut().unwrap().epochs;
        epochs[1].start_sample = 100 * samples_per_ms;
        epochs[2].start_sample = 300 * samples_per_ms;
        Id::Tracking.edit(state).x = Some(Span::new(0.0, 0.8));
    });
    rt.frame(0.2);
    let rect = element(&rt, Id::Tracking.key()).rect;
    let (x, y) = at(&rt, 0.2, 0.45);
    // The native pointer coordinate can round to the right of the mathematical midpoint.
    let midpoint = (x.next_up(), y);
    assert!(fraction(midpoint.0 - rect[0], rect[2]) > 0.25);
    rt.pointer_move(midpoint.0, midpoint.1);
    rt.frame(0.03);
    assert_eq!(value(&rt, "hover-readout"), "0.1 s  ·  G16 40.0 dB-Hz");
    click(&mut rt, midpoint);
    assert_eq!(rt.state.cursor_ms(), 100);

    rt.frame(0.6);
    let after_midpoint = at(&rt, 0.20001, 0.45);
    rt.pointer_move(after_midpoint.0, after_midpoint.1);
    rt.frame(0.03);
    assert_eq!(value(&rt, "hover-readout"), "0.3 s  ·  G16 — dB-Hz");
    click(&mut rt, after_midpoint);
    assert_eq!(rt.state.cursor_ms(), 300);
}

#[test]
fn labsat_replay_pins_source_fixes_and_measures_only_new_epochs() {
    use super::super::data::{Basis, tests::labsat_pvt_replay};

    let run = labsat_pvt_replay();
    let epoch_at = |ms: usize| {
        run.epochs
            .iter()
            .position(|epoch| epoch.start_sample == ms * 4_000)
            .unwrap()
    };
    let first = epoch_at(46_999);
    let held_first = epoch_at(47_040);
    let last = epoch_at(108_999);
    let held_last = epoch_at(109_662);
    let size = (1568., 1000.);
    let state = State {
        width: size.0,
        page: Page::Position,
        dock: Dock::Analysis,
        selection: Selection::Latest,
        run: Some(run),
        ..State::default()
    };
    let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
    rt.frame(0.4);

    let contains = |rt: &Runtime<State>, path: &str, text: &str| {
        rt.elements().iter().any(|element| {
            !element.exiting
                && element.path.contains(path)
                && element
                    .text
                    .as_deref()
                    .is_some_and(|value| value.contains(text))
        })
    };
    let press = |rt: &mut Runtime<State>, key| {
        let at = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        click(rt, at);
    };
    press(&mut rt, "position-pin-0");
    press(&mut rt, "position-reference-2");
    assert_eq!(rt.state.diagnostics.pinned, None);
    assert!(contains(
        &rt,
        "position-series",
        "pin it to set the reference"
    ));
    assert!(contains(&rt, "position-stats", "63"));

    for (cursor, source, time, age) in [
        (held_first, first, "46.999 s", "41 ms"),
        (held_last, last, "108.999 s", "663 ms"),
    ] {
        rt.update(|state, _| state.select(cursor));
        rt.frame(0.3);
        press(&mut rt, "position-pin-0");
        assert_eq!(rt.state.diagnostics.pinned, Some(source));
        assert_eq!(rt.state.cursor(), cursor);
        assert!(contains(
            &rt,
            "position-series",
            &format!("fix pinned at {time}")
        ));
        assert!(contains(&rt, "position-cursor", time));
        assert!(contains(&rt, "position-cursor", age));
        assert!(contains(&rt, "position-cursor", "+0.00 / +0.00 / +0.00 m"));
    }

    let assert_interval = |rt: &Runtime<State>, id: Id, count| {
        let text = |part| element(rt, &id.element(part)).text.unwrap();
        assert_ne!(text("measure-a-value"), "—");
        assert_eq!(text("measure-b-value"), "—");
        assert_eq!(text("interval-count"), count);
    };
    rt.update(|state, _| {
        let chart = Id::Position.edit(state);
        chart.place(Tool::A, first);
        chart.place(Tool::B, held_last);
    });
    rt.frame(0.3);
    assert_interval(&rt, Id::Position, "63");

    rt.update(|state, _| {
        state.page = Page::Compare;
        let chart = Id::Compare.edit(state);
        chart.place(Tool::A, first);
        chart.place(Tool::B, held_last);
    });
    rt.frame(0.3);
    assert!(contains(&rt, "compare-series", "63 ep"));
    assert_interval(&rt, Id::Compare, "63");
    rt.update(|state, _| state.diagnostics.basis = Basis::Raw);
    rt.frame(0.3);
    assert!(contains(&rt, "compare-series", "99 ep"));
    assert_interval(&rt, Id::Compare, "63");
}

#[test]
fn labsat_replay_candidate_trace_draws_each_isolated_epoch() {
    use super::super::data::{Basis, Timebase, delta_series, tests::labsat_pvt_replay};
    use rune::{Color, Shape, shape::Op};

    let run = labsat_pvt_replay();
    let base = Timebase::of(&run, crate::config::Settings::default());
    let points = delta_series(&run, "Kalman", Basis::Selected, base)
        .into_iter()
        .map(|point| point.map(|xy| xy.map(f64::from)));
    let trace = paint::trace(
        Shape::new(),
        points,
        |xy| xy.map(|v| v as f32),
        1.,
        Color::WHITE,
    );
    assert_eq!(trace.ops.len(), 63);
    assert!(trace.ops.iter().all(|op| !matches!(op, Op::Stroke { .. })));
}

#[test]
fn short_rms_axis_keeps_half_step_limits_distinct_from_the_grid() {
    let mut rt = runtime_at((1568., 900.));
    rt.update(|s, _| {
        s.show_example();
        s.choose_page(Page::Signal);
    });
    rt.frame(0.4);
    let mut labels: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains("/iq-level-plot-panel/"))
        .filter_map(|e| Some((e.rect[1], e.text?.parse::<f64>().ok()?)))
        .collect();
    labels.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(
        labels.iter().map(|(_, value)| *value).collect::<Vec<_>>(),
        [-14.5, -15., -16., -16.5]
    );
}

#[test]
fn box_and_manual_axis_guard_invalid_ranges_and_expanded_returns_with_escape() {
    let mut rt = runtime();
    tap(&mut rt, "box-zoom");
    let start = at(&rt, 0.09, 0.2);
    let end = at(&rt, 0.65, 0.75);
    rt.pointer_down(start.0, start.1);
    rt.frame(0.02);
    rt.pointer_move(end.0, end.1);
    rt.frame(0.03);
    rt.pointer_up(end.0, end.1);
    rt.frame(0.03);
    let chart = Id::Tracking.state(&rt.state);
    let range = chart.x.unwrap();
    assert!((range.low - 0.09).abs() < 1e-6 && (range.high - 0.65).abs() < 1e-6);
    assert_eq!(rt.state.cursor(), 0);
    let before = chart.y.unwrap();
    tap(&mut rt, "axis");
    enter(&mut rt, "y-min", "NaN");
    assert_eq!(Id::Tracking.state(&rt.state).lower.text, "NaN");
    tap(&mut rt, "y-apply");
    assert!(Id::Tracking.state(&rt.state).invalid_y);
    assert_eq!(Id::Tracking.state(&rt.state).y, Some(before));
    enter(&mut rt, "y-min", "30");
    enter(&mut rt, "y-max", "50");
    tap(&mut rt, "y-apply");
    assert_eq!(Id::Tracking.state(&rt.state).y, Some(Span::new(30., 50.)));
    tap(&mut rt, "y-auto");
    assert!(Id::Tracking.state(&rt.state).y.is_none());
    tap(&mut rt, "expand");
    assert_eq!(rt.state.diagnostics.charts.expanded, Some(Id::Tracking));
    assert!(rt.find("tracking-history-collapse").is_some());
    rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rt.frame(0.03);
    assert!(rt.state.diagnostics.charts.expanded.is_none());
    assert_eq!(rt.state.focus_prn, Some(16));
    assert_eq!(Id::Tracking.state(&rt.state).x, Some(range));
}

#[test]
fn satellite_selection_and_trace_visibility_have_distinct_keyboard_targets() {
    for size in [(540., 520.), (1080., 760.), (1568., 900.)] {
        let mut rt = runtime_at(size);
        // Apply the measured tracking viewport before recording the baseline.
        rt.frame(0.2);
        let plot = element(&rt, "tracking-history").rect;
        let select = element(&rt, "tracking-prn-g24").rect;
        let toggle = element(&rt, "tracking-history-legend-g24").rect;
        assert_eq!(toggle[1], select[1]);
        assert_eq!(toggle[0] + toggle[2], select[0]);
        for (key, action, focused, visible) in [
            (
                "tracking-history-legend-g24",
                Key::Text(" ".into()),
                16,
                false,
            ),
            ("tracking-prn-g24", Key::Enter, 24, false),
            ("tracking-history-legend-g24", Key::Enter, 24, true),
            ("tracking-prn-g16", Key::Text(" ".into()), 16, true),
        ] {
            rt.update(move |_, tx| tx.focus(key, true));
            rt.frame(0.2);
            rt.key(KeyEvent {
                key: action,
                mods: Mods::default(),
            });
            rt.frame(0.2);
            assert_eq!(rt.state.focus_prn, Some(focused));
            assert_eq!(Id::Tracking.state(&rt.state).visible(24), visible);
            assert_eq!(rt.presented_focus_key(), Some(key));
            assert!(!rt.state.transport.playing);
            assert_eq!(element(&rt, "tracking-history").rect, plot);
            assert_eq!(element(&rt, "tracking-prn-g24").rect, select);
            assert_eq!(element(&rt, "tracking-history-legend-g24").rect, toggle);
        }
    }
}

#[test]
fn legend_combinations_and_double_press_leave_prn_focus_independent() {
    let mut rt = runtime();
    tap(&mut rt, "legend-g24");
    assert!(!Id::Tracking.state(&rt.state).visible(24));
    rt.frame(0.6);
    tap(&mut rt, "legend-g16");
    assert!(!Id::Tracking.state(&rt.state).visible(16));
    rt.frame(0.6);
    tap(&mut rt, "legend-g24");
    tap(&mut rt, "legend-g24");
    assert!(Id::Tracking.state(&rt.state).visible(24));
    assert!(!Id::Tracking.state(&rt.state).visible(16));
    rt.frame(0.6);
    tap(&mut rt, "legend-g24");
    tap(&mut rt, "legend-g24");
    assert!(Id::Tracking.state(&rt.state).visible(16));
    assert!(Id::Tracking.state(&rt.state).visible(24));
    assert_eq!(rt.state.focus_prn, Some(16));
}

#[test]
fn legend_pairs_four_clicks_across_consecutive_double_presses() {
    let mut rt = runtime();
    rt.double_click_interval = 0.5;
    // tap advances 60 ms. The four presses start at 0, 150, 550 and 700 ms.
    tap(&mut rt, "legend-g16");
    rt.frame(0.09);
    tap(&mut rt, "legend-g16");
    assert!(Id::Tracking.state(&rt.state).visible(16));
    assert!(!Id::Tracking.state(&rt.state).visible(24));

    rt.frame(0.34);
    tap(&mut rt, "legend-g16");
    rt.frame(0.09);
    tap(&mut rt, "legend-g16");
    assert!(Id::Tracking.state(&rt.state).visible(16));
    assert!(Id::Tracking.state(&rt.state).visible(24));
    assert_eq!(rt.state.focus_prn, Some(16));
}

#[test]
fn legend_drag_out_ends_the_click_run_without_toggling() {
    let mut rt = runtime();
    tap(&mut rt, "legend-g16");
    let (x, y) = rt.find("tracking-history-legend-g16").unwrap();
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_move(x, y + 32.0);
    rt.frame(0.02);
    rt.pointer_up(x, y + 32.0);
    rt.frame(0.04);
    assert!(!Id::Tracking.state(&rt.state).visible(16));
    assert!(Id::Tracking.state(&rt.state).visible(24));

    tap(&mut rt, "legend-g16");
    assert!(Id::Tracking.state(&rt.state).visible(16));
    assert!(Id::Tracking.state(&rt.state).visible(24));
    tap(&mut rt, "legend-g16");
    assert!(Id::Tracking.state(&rt.state).visible(16));
    assert!(!Id::Tracking.state(&rt.state).visible(24));
}

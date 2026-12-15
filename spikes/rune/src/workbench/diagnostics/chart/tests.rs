use super::*;
use crate::receiver::{Epoch, Run};
use crate::telemetry::{Channel, Satellite, Telemetry};
use crate::{Dock, Page, Selection};
use rune::{Env, KeyEvent, Mods, Runtime, WheelEvent, runtime::ElementInfo};

fn runtime() -> Runtime<State> {
    let mut state = State {
        width: 1260.,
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
    let mut rt = Runtime::new(state, crate::workbench::view, (1260., 890.), Env::default());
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
    let rect = element(rt, Id::Tracking.key()).rect;
    let span = Id::Tracking
        .state(&rt.state)
        .x
        .unwrap_or(Span::new(0., 0.81));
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
    tap(&mut rt, "mark-a");
    click_at(&mut rt, 0.16, 0.5);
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
    tap(&mut rt, "mark-b");
    click_at(&mut rt, 0.77, 0.6);
    assert_eq!(value(&rt, "delta-value"), "4.000 dB");
    assert_eq!(value(&rt, "interval-stats"), "40.0 / 44.0 / 42.0");
    tap(&mut rt, "clear-markers");
    assert_eq!(Id::Tracking.state(&rt.state).markers, [None; 2]);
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

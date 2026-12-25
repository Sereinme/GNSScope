use super::*;
use crate::Page;
use rune::{Env, Runtime, WheelEvent};

#[test]
fn spectrum_measurements_reject_invalid_or_missing_bins_independently() {
    use crate::workbench::diagnostics::DiagnosticsState;
    let mut run = crate::demo::run();
    run.epochs.truncate(1);
    let bins = vec![-90., -60., -50., -42.];
    run.epochs[0].spectrum_dbfs = Some(bins.clone());
    let data = Data::new(bins, 4e6);
    let mut state = DiagnosticsState::default();
    let view = &mut state.charts.spectrum;
    view.x = Some(Span::new(0., 1e6));
    view.tool = Tool::A;
    view.place(data.bin(0));
    view.tool = Tool::B;
    view.place(data.bin(3));
    view.place(data.bin(2));
    let json = serde_json::to_string(&state.measurements()).unwrap();
    let mut restored = DiagnosticsState::default();
    restored.restore_measurements(serde_json::from_str(&json).unwrap(), &run);
    assert_eq!(restored.measurements(), state.measurements());
    let view = &restored.charts.spectrum;
    assert!(view.x.is_none());
    assert_eq!(indices(&data, view), [Some(0), Some(3)]);
    assert_eq!(
        indices(&Data::new(vec![0.; 8], 4e6), view),
        [Some(0), Some(6)]
    );
    run.epochs[0].spectrum_dbfs.as_mut().unwrap()[3] = f32::NAN;
    state.charts.spectrum.cursor = Some(data.bin(usize::MAX));
    restored.restore_measurements(state.measurements(), &run);
    assert_eq!(restored.charts.spectrum.markers, [Some(data.bin(0)), None]);
    assert_eq!(restored.charts.spectrum.cursor, None);
    run.epochs[0].spectrum_dbfs = Some(vec![0.; 8]);
    restored.restore_measurements(state.measurements(), &run);
    assert_eq!(restored.measurements(), Default::default());
}

#[test]
fn spectrum_readings_wrap_only_between_frequency_and_power() {
    assert_eq!(
        measurement_text("-1.278750001 MHz  ·  -31.8 dBFS"),
        "-1.278750001\u{a0}MHz  ·\u{a0}\u{a0}-31.8\u{a0}dBFS"
    );
    assert_eq!(measurement_text("-1278750.001 Hz"), "-1278750.001\u{a0}Hz");
}

#[test]
fn fft_shift_preserves_missing_bins_and_the_nyquist_boundary() {
    let data = Data::new(vec![-96.0, f32::NAN, -24.0, -58.0], 4e6);
    assert_eq!(data.frequencies, [-2e6, -1e6, 0.0, 1e6]);
    assert_eq!(endpoint(&data, 1), "-1 MHz  ·  —");
    assert_eq!(data.at_point(data.full, 0.0, 640.0), Some(0));
    assert_eq!(data.at_point(data.full, 640.0, 640.0), Some(3));
    assert_eq!(
        data.at_point(Span::new(-900_000.0, -100_000.0), 30.0, 640.0),
        None
    );
    assert_eq!(data.at_point(data.full, 0.0, 0.0), None);
    assert_eq!(
        Data::new(Vec::new(), 4e6).at_point(data.full, 80.0, 640.0),
        None
    );
    let (difference, stats) = controls::interval(1, 3, |i| data.value(i));
    assert_eq!(difference, None);
    assert_eq!(stats.as_ref().unwrap().count, 2);
    assert_eq!(
        controls::interval_text(stats.as_ref(), 1),
        "-58.0 / -24.0 / -41.0"
    );
}

#[test]
fn spectrum_pointer_zoom_and_markers_leave_replay_cursor_alone() {
    let size = (1568., 900.);
    let mut state = State {
        width: size.0,
        ..State::default()
    };
    state.show_example();
    state.choose_page(Page::Signal);
    let original = state.cursor();
    state.run.as_mut().unwrap().epochs[original].spectrum_dbfs = Some(vec![
        -90.0,
        -85.0,
        -80.0,
        -70.0,
        -60.0,
        f32::NAN,
        -50.0,
        -40.0,
    ]);
    let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
    rt.frame(0.3);
    rt.frame(0.2);
    let text = |rt: &Runtime<State>, key| {
        rt.elements()
            .into_iter()
            .find(|entry| !entry.exiting && entry.key.as_deref() == Some(key))
            .unwrap()
            .text
            .unwrap()
    };
    let click = |rt: &mut Runtime<State>, (x, y)| {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.02);
        rt.pointer_up(x, y);
        rt.frame(0.08);
    };
    let tap = |rt: &mut Runtime<State>, key| {
        let position = rt.find(key).unwrap();
        click(rt, position);
    };
    let point = |rt: &Runtime<State>, index: usize| {
        let data = Data::at(&rt.state).unwrap();
        let x = data.span(&rt.state.diagnostics.charts.spectrum);
        let [left, top, width, height] = rt
            .elements()
            .into_iter()
            .find(|node| node.key.as_deref() == Some("spectrum") && !node.exiting)
            .unwrap()
            .rect;
        (
            left + scale_x(x.fraction(data.frequencies[index]) as f32, width),
            top + height * 0.5,
        )
    };
    for key in [
        "spectrum-reset",
        "spectrum-zoom-out",
        "spectrum-clear-markers",
        "spectrum-measurements",
        "spectrum-peak-reset",
    ] {
        assert!(rt.find(key).is_none(), "{key}");
    }
    let point_a = point(&rt, 4);
    rt.pointer_move(point_a.0, point_a.1);
    rt.frame(0.04);
    assert_eq!(text(&rt, "spectrum-hover-readout"), "0 MHz  ·  -60.0 dBFS");
    rt.wheel_event(WheelEvent::new(0., -80.).at(point_a.0, point_a.1));
    rt.frame(0.08);
    assert!((point(&rt, 4).0 - point_a.0).abs() < 0.1);
    assert!(rt.state.diagnostics.charts.spectrum.x.is_some());
    tap(&mut rt, "spectrum-mark-a");
    click(&mut rt, point_a);
    let point_b = point(&rt, 5);
    tap(&mut rt, "spectrum-mark-b");
    click(&mut rt, point_b);
    assert_eq!(rt.state.cursor(), original);
    assert_eq!(
        text(&rt, "spectrum-measure-a"),
        "0\u{a0}MHz  ·\u{a0}\u{a0}-60.0\u{a0}dBFS"
    );
    let data = Data::at(&rt.state).unwrap();
    assert_eq!(
        text(&rt, "spectrum-measure-b").replace('\u{a0}', " "),
        endpoint(&data, 5)
    );
    assert_eq!(
        text(&rt, "spectrum-delta-frequency").replace('\u{a0}', " "),
        controls::delta_text(Some(data.frequencies[5]), 3, "Hz")
    );
    let rows = super::super::inspector_rows(&rt.state);
    assert!(
        rows.iter()
            .any(|(key, value)| key == "Valid samples" && value == "1")
    );
    tap(&mut rt, "spectrum-reset");
    assert!(rt.state.diagnostics.charts.spectrum.x.is_none());
    assert_eq!(rt.state.cursor(), original);
    assert_eq!(super::super::inspector_rows(&rt.state), rows);
    tap(&mut rt, "spectrum-clear-markers");
    assert!(super::super::inspector_rows(&rt.state).is_empty());

    let canvas = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .find(|node| !node.exiting && node.key.as_deref() == Some("spectrum"))
            .unwrap()
    };
    let old = canvas(&rt).rect;
    rt.update(|state, _| {
        state.run.as_mut().unwrap().epochs[original].spectrum_dbfs = None;
    });
    rt.frame(0.2);
    let missing = canvas(&rt);
    assert_eq!(missing.rect, old);
    assert!(!missing.focusable);
    for key in ["spectrum-mark-a", "spectrum-mark-b"] {
        let marker = rt
            .elements()
            .into_iter()
            .find(|node| node.key.as_deref() == Some(key))
            .unwrap();
        assert!(marker.inert && !marker.focusable);
        let [x, y, w, h] = marker.rect;
        click(&mut rt, (x + w / 2., y + h / 2.));
        assert!(rt.state.diagnostics.charts.spectrum.tool == Tool::Seek);
        assert_eq!(rt.state.cursor(), original);
    }
    assert!(rt.find("spectrum-measurements").is_none());
    assert!(rt.find("spectrum-clear-markers").is_none());
    assert!(rt.find("spectrum-reset").is_none());
}

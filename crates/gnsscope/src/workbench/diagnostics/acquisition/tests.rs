use super::matrix::{Scan, Span, level, relative, tiles};
use crate::receiver::{Epoch, Run, Source};
use crate::telemetry::{AcqGrid, AcqRecord, Telemetry};
use crate::{Dock, Page, Selection, State};
use rune::{Env, Key, KeyEvent, Runtime, WheelEvent, runtime::ElementInfo};
use std::sync::Arc;

fn grid(prn: u8, at_ms: u32, max: f32) -> Arc<AcqGrid> {
    Arc::new(AcqGrid {
        prn,
        at_ms,
        doppler_hz: vec![-900.0, -400.0, 0.0, 200.0, 725.0],
        code_chips: vec![0.0, 2.0, 4.0, 14.0, 42.0, 102.0, 400.0, 800.0, 1022.0],
        power: (0..45)
            .map(|i| if i == 20 { max } else { max / (i + 4) as f32 })
            .collect(),
        peak_row: 2,
        peak_col: 2,
        simulated: false,
    })
}

#[test]
fn irregular_bins_are_located_by_physical_edges_and_zoom_keeps_anchor() {
    let scan = Scan::validate(&grid(3, 0, 100.0)).unwrap();
    let row = &scan.axes[0];
    let col = &scan.axes[1];
    assert_eq!(row.full(), Span(-900.0, 725.0));
    assert_eq!(col.full().0, 0.0);
    assert_eq!(row.bounds(3..4), Span(100.0, 462.5));
    assert_eq!(row.bin(125.0), 3);
    assert_eq!(row.bin(462.5), 4);
    assert_eq!(col.bin(12.0), 3);
    assert_eq!(row.visible(Span(100.0, 462.5)), 3..4);
    let full = col.full();
    let zoom = full.zoom(full, 0.21, 0.32, col.minimum);
    assert!((zoom.at(0.21) - full.at(0.21)).abs() < 1e-9);
    assert_eq!(zoom.pan(full, 200.0).1, full.1);
    assert_eq!(zoom.pan(full, -200.0).0, full.0);
}

#[test]
fn validation_rejects_inconsistent_grids_and_zero_stays_at_the_floor() {
    for damage in [
        |g: &mut AcqGrid| g.code_chips[1] = g.code_chips[0],
        |g: &mut AcqGrid| g.doppler_hz[1] = f32::INFINITY,
        |g: &mut AcqGrid| g.power[0] = f32::NAN,
        |g: &mut AcqGrid| g.power[0] = -1.0,
        |g: &mut AcqGrid| g.power.truncate(1),
        |g: &mut AcqGrid| g.peak_col = usize::MAX,
        |g: &mut AcqGrid| g.peak_col = 0,
    ] {
        let mut grid = grid(3, 0, 100.0);
        damage(Arc::make_mut(&mut grid));
        assert!(Scan::validate(&grid).is_none());
    }
    let zero = Scan::validate(&grid(3, 0, 0.0)).unwrap();
    assert_eq!(relative(0.0, zero.max, true), None);
    assert_eq!(level(0.0, zero.max, false), 0.0);
    assert_eq!(relative(0.0, 100.0, true), Some(f64::NEG_INFINITY));
    assert_eq!(relative(1.0, 100.0, true), Some(-20.0));
    assert_eq!(level(0.001, 100.0, true), 0.0);
    assert_eq!(level(40.0, 100.0, false), 0.4);
    assert_eq!(level(100.0, 100.0, true), 1.0);
}

#[test]
fn drawing_tiles_preserve_the_maximum_of_every_block() {
    let scan = Scan::validate(&grid(3, 0, 100.0)).unwrap();
    let mut seen = Vec::new();
    tiles(&scan, [0..5, 0..9], [2, 3], |rows, cols, value| {
        if rows.contains(&2) && cols.contains(&2) {
            assert_eq!(value, 100.0);
        } else {
            assert!(value < 100.0);
        }
        seen.extend(rows.flat_map(|r| cols.clone().map(move |c| (r, c))));
    });
    seen.sort_unstable();
    assert_eq!(
        seen,
        (0..5)
            .flat_map(|r| (0..9).map(move |c| (r, c)))
            .collect::<Vec<_>>()
    );
}

fn state(width: f32) -> State {
    State {
        width,
        page: Page::Acquisition,
        dock: Dock::Analysis,
        selection: Selection::Latest,
        selected: 2,
        ..State::default()
    }
}

fn fixture(width: f32) -> State {
    let mut state = state(width);
    let rate = state.shown_settings().samples_per_ms();
    let epoch = |time, grids| Epoch {
        start_sample: time * rate,
        samples: rate,
        rms_dbfs: -21.0,
        spectrum_dbfs: None,
        telemetry: Telemetry {
            acq_grids: grids,
            acquisitions: vec![AcqRecord {
                prn: 3,
                at_ms: 100,
                doppler_hz: 0.0,
                code_phase: 4.0,
                peak_ratio: 9123.0,
                detected: true,
                scans: 1,
            }],
            ..Telemetry::default()
        },
    };
    state.run = Some(Run {
        epochs: vec![
            epoch(0, vec![]),
            epoch(100, vec![grid(3, 100, 100.0)]),
            epoch(300, vec![grid(3, 250, 250.0), grid(16, 350, 350.0)]),
            epoch(400, vec![]),
        ],
        ..Run::default()
    });
    state
}

fn runtime(state: State, height: f32) -> Runtime<State> {
    let width = state.width;
    let mut rt = Runtime::new(
        state,
        crate::workbench::view,
        (width, height),
        Env::default(),
    );
    rt.frame(0.5);
    rt
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn text(rt: &Runtime<State>, key: &str) -> String {
    element(rt, key).text.expect(key)
}

fn inspector(state: &State, label: &str) -> String {
    super::inspector_rows(state)
        .into_iter()
        .find_map(|row| (row.name == label).then_some(row.value))
        .unwrap_or_else(|| panic!("missing inspector row {label}"))
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let [x, y, width, height] = element(rt, key).visible;
    assert!(width > 0.0 && height > 0.0, "{key} is clipped out");
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.12);
}

fn key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Default::default(),
    });
    rt.frame(0.12);
}

fn many_prns(width: f32, count: u8) -> State {
    let mut state = fixture(width);
    let run = state.run.as_mut().unwrap();
    run.epochs[2].telemetry.acq_grids = (1..=count)
        .map(|prn| grid(prn, 300, f32::from(prn)))
        .collect();
    state
}

#[test]
fn prn_switch_preserves_plot_geometry_on_every_frame() {
    let mut measurements = Vec::new();
    for (width, height, surface, scroll) in [
        (1568.0, 900.0, false, 0.0),
        (1568.0, 640.0, true, 20.0),
        (1138.0, 720.0, false, 0.0),
        (1152.0, 720.0, false, 0.0),
        (1160.0, 720.0, false, 0.0),
        (540.0, 520.0, false, 18.0),
        (540.0, 520.0, true, 0.0),
    ] {
        let mut state = many_prns(width, 2);
        let epochs = &mut state.run.as_mut().unwrap().epochs;
        epochs[1].telemetry.acq_grids = (91..=100).map(|ms| grid(2, ms, 5.0)).collect();
        let epoch = &mut epochs[2];
        epoch.telemetry.acquisitions = vec![
            AcqRecord {
                prn: 1,
                at_ms: 300,
                doppler_hz: 0.0,
                code_phase: 4.0,
                peak_ratio: 12.1,
                detected: true,
                scans: 1,
            },
            AcqRecord {
                prn: 2,
                at_ms: 300,
                doppler_hz: -12_345.678,
                code_phase: 1000.0,
                peak_ratio: 2.81,
                detected: false,
                scans: 1,
            },
        ];
        epoch.telemetry.acq_grids[1] = Arc::new(AcqGrid {
            prn: 2,
            at_ms: 300,
            doppler_hz: (-40..=40).map(|i| -12_345.678 + i as f32 * 300.0).collect(),
            code_chips: (0..=2000).map(|i| i as f32 * 0.5).collect(),
            power: (0..81 * 2001)
                .map(|i| if i == 40 * 2001 + 2000 { 70.0 } else { 0.3 })
                .collect(),
            peak_row: 40,
            peak_col: 2000,
            simulated: false,
        });
        let mut rt = runtime(state, height);
        let main = if surface {
            click(&mut rt, "acquisition-view-3d");
            "acquisition-surface"
        } else {
            "acquisition-heatmap"
        };
        rt.update(|_, tx| tx.scroll_to_instant("Acquisition", 0.0, scroll));
        for _ in 0..24 {
            rt.frame(1.0 / 120.0);
        }
        let mut keys = vec![
            "Acquisition",
            "acquisition-toolbar",
            "acquisition-scan-index",
            "acquisition-scan-details",
            "acquisition-peak",
            main,
            "acquisition-code-slice",
            "acquisition-doppler-slice",
        ];
        if !surface {
            keys.extend(["acquisition-heatmap-tiles", "acquisition-heatmap-crosshair"]);
        }
        let baseline: Vec<_> = keys.iter().map(|key| element(&rt, key)).collect();
        let cursor = rt.state.cursor();
        let point = |rt: &Runtime<State>, key| {
            let [x, y, w, h] = element(rt, key).visible;
            assert!(w > 0.0 && h > 0.0, "{key} is clipped out");
            (x + w * 0.5, y + h * 0.5)
        };
        let mut frames = |rt: &mut Runtime<State>, phase, count| {
            let mut delta = [0.0_f32; 3];
            for _ in 0..count {
                rt.frame(1.0 / 120.0);
                assert_eq!(rt.state.cursor(), cursor);
                for (key, before) in keys.iter().zip(&baseline) {
                    let node = element(rt, key);
                    assert_eq!(node.path, before.path, "{phase}: {key} remounted");
                    for (i, (now, old)) in [(node.rect, before.rect), (node.target, before.target)]
                        .into_iter()
                        .enumerate()
                    {
                        for (a, b) in now.into_iter().zip(old) {
                            delta[i] = delta[i].max((a - b).abs());
                        }
                    }
                    delta[2] = delta[2].max((node.scrolled[1] - before.scrolled[1]).abs());
                }
            }
            measurements.push((width, height, surface, phase, delta));
        };
        for (choice, expected) in [
            ("acquisition-prn-g02", "G02"),
            ("acquisition-prn-g01", "G01"),
            ("acquisition-prn-g01", "G01"),
            ("acquisition-prn-auto", "G01"),
        ] {
            let (x, y) = point(&rt, "acquisition-prn");
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            frames(&mut rt, "press trigger", 5);
            rt.pointer_up(x, y);
            frames(&mut rt, "open", 18);
            let (x, y) = point(&rt, choice);
            rt.pointer_move(x, y);
            frames(&mut rt, "hover", 12);
            rt.pointer_down(x, y);
            frames(&mut rt, "press choice", 5);
            rt.pointer_up(x, y);
            frames(&mut rt, "selection and close", 48);
            assert_eq!(text(&rt, "acquisition-scan-prn"), expected);
            assert!(element(&rt, "acquisition-prn").focused);
            let readout = text(&rt, "acquisition-cursor-readout");
            let coordinate = if expected == "G02" {
                "-12345.678 Hz · 1000.0000 chip"
            } else {
                "+0.000 Hz · 4.0000 chip"
            };
            assert!(readout.contains(coordinate), "{readout}");
        }
        for (input, phase, count) in [
            (Key::Enter, "keyboard open", 18),
            (Key::Right, "keyboard navigation", 12),
            (Key::Enter, "keyboard select and close", 48),
        ] {
            rt.key(KeyEvent {
                key: input,
                mods: Default::default(),
            });
            frames(&mut rt, phase, count);
        }
        assert_eq!(text(&rt, "acquisition-scan-prn"), "G02");
        assert!(element(&rt, "acquisition-prn").focused);
    }
    let max_motion = measurements
        .iter()
        .fold([0.0_f32; 3], |max, (_, _, _, _, delta)| {
            std::array::from_fn(|i| max[i].max(delta[i]))
        });
    eprintln!(
        "Maximum PRN-switch displacement (rendered bounds, target bounds, scroll): {max_motion:?} pt"
    );
    let moved: Vec<_> = measurements
        .into_iter()
        .filter(|(_, _, _, _, d)| d.iter().any(|v| *v > 0.5))
        .collect();
    assert!(
        moved.is_empty(),
        "[rendered bounds, target bounds, scroll] motion: {moved:?}"
    );
}

#[test]
fn prn_readout_and_axis_labels_fit_at_the_compact_breakpoints() {
    use crate::preferences::Language::{Chinese, English};
    for (width, height, language) in [
        (540.0, 520.0, English),
        (540.0, 520.0, Chinese),
        (1138.0, 720.0, English),
        (1152.0, 720.0, English),
        (1160.0, 720.0, English),
    ] {
        let mut state = many_prns(width, 1);
        state.ui.language = language;
        let telemetry = &mut state.run.as_mut().unwrap().epochs[2].telemetry;
        let matrix = Arc::make_mut(&mut telemetry.acq_grids[0]);
        matrix.doppler_hz = vec![-15000.0, -14000.0, -12345.678, -11000.0, -10000.0];
        matrix.code_chips = vec![
            995.0, 998.0, 1000.0, 1001.0, 1002.0, 1003.0, 1004.0, 1005.0, 1006.0,
        ];
        telemetry.acquisitions = vec![AcqRecord {
            prn: 1,
            at_ms: 300,
            doppler_hz: -12345.678,
            code_phase: 1000.0,
            peak_ratio: 2.81,
            detected: false,
            scans: 1,
        }];
        state.set_focus_prn(Some(1));
        let mut rt = runtime(state, height);
        let readout = |rt: &Runtime<State>, suffix: &str| {
            let cursor = element(rt, "acquisition-cursor-readout");
            let text = cursor.text.as_deref().unwrap();
            assert!(
                text.contains("-12345.678 Hz · 1000.0000 chip") && text.ends_with(suffix),
                "{text}"
            );
            assert!(!cursor.text_cut, "{width} {language:?}: {text} ");
            let legend = element(rt, "acquisition-color-scale");
            assert!(legend.rect[1] >= cursor.rect[1] + cursor.rect[3]);
            legend.rect
        };
        let linear = readout(&rt, "1.0000");
        let ratio = element(&rt, "acquisition-scan-ratio");
        let threshold = element(&rt, "acquisition-scan-threshold");
        assert!(!ratio.text_cut && !threshold.text_cut);
        assert!(ratio.text.unwrap().ends_with("2.81×"));
        assert!(threshold.text.unwrap().ends_with(&format!(
            "{:.2}×",
            rt.state.shown_settings().acquisition_threshold
        )));
        assert_eq!(ratio.rect[1], threshold.rect[1]);
        assert!(threshold.rect[0] >= ratio.rect[0] + ratio.rect[2]);
        click(&mut rt, "acquisition-scale-db");
        let db = readout(&rt, "0.00 dB");
        assert_eq!(linear[1], db[1], "{width} {language:?}");
        let [x, y, w, h] = element(&rt, "acquisition-heatmap").visible;
        rt.pointer_move(x + 0.05 * w, y + 0.5 * h);
        rt.frame(0.12);
        let hovered = element(&rt, "acquisition-cursor-readout");
        assert!(
            !hovered.text_cut,
            "{width} {language:?}: {:?}",
            hovered.text
        );
        let power = hovered
            .text
            .as_deref()
            .unwrap()
            .strip_suffix(" dB")
            .unwrap()
            .rsplit_once(" · ")
            .unwrap()
            .1;
        assert!(power.parse::<f32>().unwrap() < 0.0, "{power}");
        assert_eq!(element(&rt, "acquisition-color-scale").rect[1], db[1]);
        if width == 540.0 {
            let status = element(&rt, "acquisition-scan-status");
            assert!(!status.text_cut);
            let metadata = element(&rt, "acquisition-scan-details");
            assert!(status.rect[1] >= metadata.rect[1] + metadata.rect[3]);
            click(&mut rt, "acquisition-view-3d");
            let code = element(&rt, "acquisition-surface-code-range");
            let doppler = element(&rt, "acquisition-surface-doppler-range");
            assert!(!code.text_cut && !doppler.text_cut);
            assert!(doppler.rect[1] >= code.rect[1] + code.rect[3]);
        }
    }
}

#[test]
fn prn_picker_is_anchored_and_all_32_choices_fit_without_moving_the_charts() {
    use crate::preferences::{Language, Scheme};
    for (width, height, language, scheme) in [
        (540.0, 520.0, Language::Chinese, Scheme::Light),
        (1568.0, 900.0, Language::English, Scheme::Dark),
    ] {
        let mut state = many_prns(width, 32);
        state.ui.language = language;
        state.ui.scheme = scheme;
        let mut rt = runtime(state, height);
        let plot_keys = [
            "acquisition-heatmap",
            "acquisition-code-slice",
            "acquisition-doppler-slice",
        ];
        let before = plot_keys.map(|key| element(&rt, key).rect);
        let trigger = element(&rt, "acquisition-prn");
        click(&mut rt, "acquisition-prn");
        assert_eq!(element(&rt, "acquisition-prn").expanded, Some(true));
        let [x, y, w, h] = element(&rt, "acquisition-prn-picker").rect;
        let [bx, by, bw, bh] = trigger.rect;
        assert!(x <= bx + bw && x + w >= bx, "popover x={x}, button x={bx}");
        assert!(
            (y - (by + bh)).abs() <= 8.0 || (by - (y + h)).abs() <= 8.0,
            "popover y={y}, h={h}, button y={by}"
        );
        assert!(x >= 0.0 && y >= 0.0 && x + w <= width && y + h <= height);
        assert_eq!(before, plot_keys.map(|key| element(&rt, key).rect));
        for prn in 1..=32 {
            let item = element(&rt, &format!("acquisition-prn-g{prn:02}"));
            assert_eq!(item.rect, item.visible, "G{prn:02} clipped");
            assert_eq!(item.rect[2..], [48.0, crate::workbench::controls::HEIGHT]);
            assert_eq!(item.radius, crate::workbench::CONTROL_RADIUS);
            assert!(!item.inert);
        }
        assert_eq!(element(&rt, "acquisition-prn-picker").role, "menu");
        assert!(
            element(&rt, "acquisition-prn-selection-mark")
                .path
                .contains("acquisition-prn-auto/")
        );
        click(&mut rt, "acquisition-prn-g32");
        assert_eq!(text(&rt, "acquisition-scan-prn"), "G32");
        assert!(element(&rt, "acquisition-prn").focused);
        assert!(rt.find("acquisition-prn-picker").is_none());
        click(&mut rt, "acquisition-prn");
        assert!(
            element(&rt, "acquisition-prn-selection-mark")
                .path
                .contains("acquisition-prn-g32/")
        );
        assert!(rt.find("acquisition-prn-global-focus").is_none());
        for prn in [4, 32] {
            let name = format!("G{prn:02}");
            let [x, y, w, h] = element(&rt, &format!("acquisition-prn-g{prn:02}")).rect;
            let number = rt
                .elements()
                .into_iter()
                .find(|e| {
                    e.text.as_deref() == Some(name.as_str())
                        && e.rect[0] >= x
                        && e.rect[0] < x + w
                        && e.rect[1] >= y
                        && e.rect[1] < y + h
                })
                .expect("satellite number inside tile");
            assert!((number.rect[0] + number.rect[2] * 0.5 - (x + w * 0.5)).abs() <= 1.0);
            if prn == 32 {
                let [mark_x, _, mark_width, _] =
                    element(&rt, "acquisition-prn-selection-mark").rect;
                assert!(mark_x + mark_width + 2.0 <= number.rect[0]);
            }
        }
    }
}

#[test]
fn prn_picker_keyboard_and_outside_dismissal_preserve_replay_and_global_focus() {
    let mut state = many_prns(1260.0, 32);
    state.set_focus_prn(Some(4));
    let mut rt = runtime(state, 890.0);
    rt.on_key = Some(crate::actions::on_key);
    let cursor = rt.state.cursor();
    rt.update(|_, tx| tx.focus("acquisition-prn", true));
    rt.frame(0.12);
    key(&mut rt, Key::Down);
    assert!(element(&rt, "acquisition-prn-g04").focused);
    key(&mut rt, Key::Down);
    assert!(element(&rt, "acquisition-prn-g12").focused);
    key(&mut rt, Key::Right);
    assert!(element(&rt, "acquisition-prn-g13").focused);
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G04");
    key(&mut rt, Key::Enter);
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G13");
    assert!(element(&rt, "acquisition-prn").focus_visible);
    key(&mut rt, Key::Enter);
    key(&mut rt, Key::Home);
    assert!(element(&rt, "acquisition-prn-auto").focused);
    assert_eq!(text(&rt, "acquisition-prn-global-focus"), "G04");
    assert!(
        element(&rt, "acquisition-prn-selection-mark")
            .path
            .contains("acquisition-prn-g13/")
    );
    key(&mut rt, Key::Escape);
    assert!(rt.find("acquisition-prn-picker").is_none());
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G13");
    assert!(element(&rt, "acquisition-prn").focused);
    click(&mut rt, "acquisition-prn");
    click(&mut rt, "next-epoch");
    assert!(rt.find("acquisition-prn-picker").is_none());
    assert!(element(&rt, "acquisition-prn").focused);
    assert_eq!(rt.state.cursor(), cursor);
    assert_eq!(rt.state.focus_prn, Some(4));
    click(&mut rt, "acquisition-prn");
    click(&mut rt, "acquisition-prn-auto");
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G04");
    click(&mut rt, "acquisition-prn");
    rt.update(|s, _| s.choose_page(Page::Tracking));
    rt.frame(0.12);
    assert!(rt.find("acquisition-prn-picker").is_none());
    rt.update(|s, _| s.choose_page(Page::Acquisition));
    rt.frame(0.12);
    assert_eq!(element(&rt, "acquisition-prn").expanded, Some(false));
    rt.update(|s, _| s.set_focus_prn(None));
    rt.frame(0.12);
    click(&mut rt, "acquisition-prn");
    click(&mut rt, "acquisition-prn-g04");
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G04");
    key(&mut rt, Key::Enter);
    assert!(rt.find("acquisition-prn-global-focus").is_none());
    assert!(
        element(&rt, "acquisition-prn-selection-mark")
            .path
            .contains("acquisition-prn-g04/")
    );
    key(&mut rt, Key::Home);
    key(&mut rt, Key::Enter);
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G03");
    assert_eq!(rt.state.focus_prn, None);
}

#[test]
fn prn_picker_omits_future_choices_and_follows_the_scrolled_anchor() {
    let mut rt = runtime(fixture(540.0), 520.0);
    rt.update(|_, tx| tx.scroll_to_instant("Acquisition", 0.0, 14.0));
    rt.frame(0.12);
    click(&mut rt, "acquisition-prn");
    assert!(rt.find("acquisition-prn-g16").is_none());
    let [_, by, _, bh] = element(&rt, "acquisition-prn").rect;
    let [_, py, pw, _] = element(&rt, "acquisition-prn-picker").rect;
    assert!((py - (by + bh) - 5.0).abs() <= 1.0);
    assert!(pw < 200.0);
    let before = element(&rt, "acquisition-heatmap").rect[1];
    let [x, y, _, height] = element(&rt, "Acquisition").visible;
    rt.wheel_event(
        WheelEvent::new(0.0, -12.0)
            .at(x + 2.0, y + height * 0.5)
            .phase(rune::GesturePhase::Began)
            .precise(true),
    );
    rt.frame(0.15);
    assert!(rt.find("acquisition-prn-picker").is_none());
    assert!(element(&rt, "acquisition-heatmap").rect[1] < before);
    click(&mut rt, "acquisition-prn");
    click(&mut rt, "acquisition-prn-g03");
    assert_eq!(rt.state.cursor(), 2);
}

#[test]
fn example_opens_on_a_simulated_heatmap_and_keeps_legacy_summary_keys() {
    let mut state = state(1568.0);
    state.source = Some(Source::Demo);
    state.active_settings = crate::demo::settings();
    let run = crate::demo::run();
    state.selected = run.index_at_ms(4000, state.active_settings);
    state.run = Some(run);
    let mut rt = runtime(state, 900.0);
    assert_eq!(text(&rt, "acquisition-scan-source"), "Simulated scan");
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G03");
    assert_eq!(rt.state.focus_prn, None);
    assert!(text(&rt, "acquisition-cursor-readout").ends_with("1.0000"));
    let scan = Scan::validate(
        &rt.state.display_run().unwrap().epochs[5]
            .telemetry
            .acq_grids[0],
    )
    .unwrap();
    assert_eq!(
        rt.state.diagnostics.acquisition.camera(&scan).spans,
        scan.around_peak()
    );
    let explorer = element(&rt, "acquisition-explorer");
    for key in [
        "acquisition-toolbar",
        "acquisition-cursor-readout",
        "acquisition-chart-layout",
    ] {
        let item = element(&rt, key);
        assert!(
            (item.rect[0] - explorer.rect[0] - 12.0).abs() <= 0.5,
            "{key}"
        );
    }
    assert!(element(&rt, "acquisition-views").border_color.is_none());
    assert!(rt.find("acquisition-scan-selector").is_none());
    let heatmap = element(&rt, "acquisition-heatmap");
    assert!(heatmap.radius <= 2.0 && heatmap.border_color.is_none());
    let heat = heatmap.rect;
    assert!(heat[2] > 430.0 && heat[3] >= 375.0, "{heat:?}");
    for key in ["acquisition-code-slice", "acquisition-doppler-slice"] {
        let slice = element(&rt, key);
        assert!(slice.radius <= 2.0 && slice.border_color.is_none(), "{key}");
        let [x, y, w, h] = slice.rect;
        assert!(
            w > 280.0
                && x >= heat[0] + heat[2]
                && x + w <= 1568.0
                && h >= 135.0
                && slice.visible[3] >= h - 0.5,
            "{key}: {x} {y} {w} {h}"
        );
    }
    click(&mut rt, "acquisition-view-3d");
    let surface = element(&rt, "acquisition-surface");
    assert!(surface.radius <= 2.0 && surface.border_color.is_none());
    let surface = surface.rect;
    assert!((380.0..=420.0).contains(&surface[3]), "{surface:?}");
    click(&mut rt, "acquisition-go-peak");
    assert_eq!(
        rt.state.diagnostics.acquisition.camera(&scan).spans,
        scan.full()
    );
    click(&mut rt, "acquisition-scale-db");
    assert!(text(&rt, "acquisition-cursor-readout").ends_with("0.00 dB"));
    element(&rt, "acquisition-log");
    click(&mut rt, "acquisition-view-overview");
    element(&rt, "acquisition-table");
    element(&rt, "acquisition-summary");
    click(&mut rt, "acquisition-view-2d");
    element(&rt, "acquisition-heatmap");
    click(&mut rt, "acquisition-view-overview");
    click(&mut rt, "acq-g03");
    assert_eq!(rt.state.focus_prn, Some(3));
    click(&mut rt, "view-tracking");
    click(&mut rt, "tracking-single-toggle");
    assert_eq!(text(&rt, "tracking-single-prn-value"), "G03");
    click(&mut rt, "view-acquisition");
    click(&mut rt, "acquisition-view-2d");
    rt.update(|s, _| s.select(64));
    rt.frame(0.2);
    assert!(
        element(&rt, "acquisition-scan-selector")
            .border_color
            .is_none()
    );
    click(&mut rt, "acquisition-prn");
    click(&mut rt, "acquisition-prn-g16");
    assert_eq!(text(&rt, "acquisition-scan-index"), "2 / 2");
}

#[test]
fn scan_keyboard_focus_follows_the_available_direction() {
    let mut rt = runtime(fixture(1568.), 900.);
    rt.update(|_, tx| tx.focus("acquisition-scan-live", true));
    rt.frame(0.2);
    for (input, expected, focus) in [
        (Key::Enter, "2 / 2", "acquisition-scan-previous"),
        (Key::Text(" ".into()), "1 / 2", "acquisition-scan-next"),
        (Key::Enter, "2 / 2", "acquisition-scan-previous"),
    ] {
        let event = KeyEvent {
            key: input,
            mods: Default::default(),
        };
        rt.key(event.clone());
        rt.key_up(event);
        rt.frame(0.2);
        assert_eq!(text(&rt, "acquisition-scan-index"), expected);
        assert_eq!(rt.presented_focus_key(), Some(focus));
        assert!(!rt.state.transport.playing);
        assert_eq!(rt.state.cursor(), 2);
    }
}

#[test]
fn scan_summary_keeps_all_columns_and_sort_labels_in_the_log() {
    use crate::preferences::Language::{Chinese, English};
    for language in [Chinese, English] {
        for (width, height) in [
            (540., 520.),
            (1079., 760.),
            (1080., 760.),
            (1081., 760.),
            (1568., 900.),
        ] {
            let mut s = fixture(width);
            s.ui.language = language;
            let mut rt = runtime(s, height);
            click(&mut rt, "acquisition-view-overview");
            let log = element(&rt, "acquisition-table-scroll").rect;
            let table = element(&rt, "acquisition-table").rect;
            let elements = rt.elements();
            let note = elements
                .iter()
                .find(|el| {
                    el.path.contains("/acquisition-map-panel/")
                        && el.text.as_deref().is_some_and(|s| s.contains("1023"))
                })
                .unwrap();
            assert!(note.text_size.unwrap()[0] <= note.rect[2] + 0.5 && !note.text_cut);
            assert!(
                (log[2] - table[2]).abs() < 0.5,
                "{language:?} {width} {log:?} {table:?}"
            );
            for i in [0, 1, 2, 4] {
                click(&mut rt, &format!("acquisition-table-sort-{i}"));
                assert_eq!(element(&rt, "acquisition-table").rect, table);
                let nodes = rt.elements();
                let cells: Vec<_> = nodes
                    .iter()
                    .filter(|node| node.path.contains("/acq-g03/") && node.text.is_some())
                    .collect();
                assert_eq!(cells.len(), 8);
                assert!(
                    cells
                        .iter()
                        .any(|node| node.text.as_deref() == Some("9123.00×"))
                );
                for node in nodes
                    .iter()
                    .filter(|node| node.path.contains("/acquisition-table/") && node.text.is_some())
                {
                    assert!(
                        !node.text_cut && node.rect[0] + node.rect[2] <= log[0] + log[2] + 0.5,
                        "{language:?} {width} {:?} {:?}",
                        node.text,
                        node.rect
                    );
                }
            }
        }
    }
}

#[test]
fn scan_paging_requires_two_valid_grids_for_one_prn_at_the_cursor() {
    let mut s = fixture(1568.);
    let grids = &mut s.run.as_mut().unwrap().epochs[2].telemetry.acq_grids;
    let mut damaged = grid(3, 220, 10.);
    Arc::make_mut(&mut damaged).power.clear();
    grids[0] = damaged;
    grids.push(grid(16, 275, 10.));
    let mut rt = runtime(s, 900.);
    assert!(rt.find("acquisition-scan-selector").is_none());
    rt.update(|s, _| s.select(3));
    rt.frame(0.2);
    assert_eq!(text(&rt, "acquisition-scan-index"), "1 / 1");
    rt.update(|s, _| s.set_focus_prn(Some(16)));
    rt.frame(0.2);
    assert_eq!(text(&rt, "acquisition-scan-index"), "2 / 2");
    rt.update(|s, _| s.select(2));
    rt.frame(0.2);
    assert!(rt.find("acquisition-scan-selector").is_none());
}

#[test]
fn measurements_rebind_an_earlier_scan_and_fixed_cell_without_hover() {
    use super::plots::Plot;
    let mut rt = runtime(fixture(1260.), 890.);
    click(&mut rt, "acquisition-scan-live");
    click(&mut rt, "acquisition-scan-previous");
    click(&mut rt, "acquisition-scale-db");
    let scan =
        Scan::validate(&rt.state.run.as_ref().unwrap().epochs[1].telemetry.acq_grids[0]).unwrap();
    let before = rt.state.diagnostics.measurements();
    rt.update(|s, _| {
        s.diagnostics.acquisition.edit(&scan).hover = Some((Plot::Heat, [0, 0]));
    });
    assert_eq!(rt.state.diagnostics.measurements(), before);
    rt.update(|s, _| s.diagnostics.acquisition.edit(&scan).fixed = [1, 4]);
    let saved = rt.state.diagnostics.measurements();
    let json = serde_json::to_string(&saved).unwrap();
    let mut reopened = fixture(1260.);
    let run = reopened.run.as_mut().unwrap();
    reopened
        .diagnostics
        .restore_measurements(serde_json::from_str(&json).unwrap(), run);
    let rebound = Scan::validate(&run.epochs[1].telemetry.acq_grids[0]).unwrap();
    let camera = reopened.diagnostics.acquisition.camera(&rebound);
    assert_eq!(camera.point(), [1, 4]);
    assert!(camera.hover.is_none());
    assert_eq!(camera.spans, rebound.full());
    assert_eq!(reopened.diagnostics.measurements(), saved);
    let grids = &mut run.epochs[1].telemetry.acq_grids;
    Arc::make_mut(&mut grids[0]).code_chips[4] = 43.;
    reopened.diagnostics.restore_measurements(saved, run);
    assert_eq!(reopened.diagnostics.measurements(), before);
    run.epochs[1].telemetry.acq_grids.push(grid(3, 100, 100.));
    reopened.diagnostics.restore_measurements(saved, run);
    let ambiguous = reopened.diagnostics.measurements();
    assert_ne!(ambiguous, before);
    assert_ne!(ambiguous, saved);
}

#[test]
fn scan_selection_respects_time_and_focus_and_never_uses_a_different_scans_peak() {
    let mut rt = runtime(fixture(1260.0), 890.0);
    assert_eq!(text(&rt, "acquisition-scan-time"), "T + 0.100 s");
    click(&mut rt, "acquisition-scan-live");
    assert_eq!(text(&rt, "acquisition-scan-time"), "T + 0.250 s");
    assert!(text(&rt, "acquisition-peak").contains("2.5000e2"));
    assert!(rt.find("acquisition-scan-ratio").is_none());
    assert!(rt.find("acquisition-scan-threshold").is_none());
    assert_eq!(inspector(&rt.state, "Saved scan"), "2 / 2");
    assert_eq!(inspector(&rt.state, "PEAK/MEAN"), "Unavailable");
    click(&mut rt, "acquisition-scan-previous");
    assert_eq!(text(&rt, "acquisition-scan-time"), "T + 0.100 s");
    assert!(text(&rt, "acquisition-peak").contains("1.0000e2"));
    assert!(text(&rt, "acquisition-scan-ratio").contains("9123.00×"));
    for (name, value) in [
        ("Saved scan", "1 / 2"),
        ("Scan time", "T + 0.100 s"),
        ("Peak power (linear)", "1.0000e2"),
        ("PEAK/MEAN", "9123.00×"),
        ("Code phase (chip)", "4.0000 chip"),
        ("Doppler (Hz)", "+0.000 Hz"),
    ] {
        assert_eq!(inspector(&rt.state, name), value, "{name}");
    }
    click(&mut rt, "acquisition-scan-live");
    assert_eq!(text(&rt, "acquisition-scan-time"), "T + 0.250 s");
    rt.update(|s, _| s.set_focus_prn(Some(16)));
    rt.frame(0.12);
    assert!(text(&rt, "acquisition-matrix-empty").contains("ahead of the replay cursor"));
    assert_eq!(
        inspector(&rt.state, "Scan source"),
        "Ahead of replay cursor"
    );
    assert_eq!(inspector(&rt.state, "Scan time"), "Unavailable");
    click(&mut rt, "acquisition-prn");
    click(&mut rt, "acquisition-prn-g03");
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G03");
    assert_eq!(rt.state.focus_prn, Some(16));
    assert_eq!(inspector(&rt.state, "Current PRN"), "G03");
    assert_eq!(super::inspector_rows(&rt.state)[0].prn, Some(3));
    // The inspector animates the change from the global to the local PRN.
    rt.settle_all();
    rt.frame(0.25);
    let local = element(&rt, "acquisition-scan-prn").text_color.unwrap();
    let global = element(&rt, "inspector-prn").text_color.unwrap();
    assert_ne!(local, global);
    assert_eq!(
        element(&rt, "inspector-acquisition-0").text_color,
        Some(local)
    );
    click(&mut rt, "acquisition-prn");
    rt.settle_all();
    rt.frame(0.25);
    assert_eq!(
        element(&rt, "acquisition-prn-global-focus").text_color,
        Some(global)
    );
    for key in ["acquisition-prn", "acquisition-prn-g03"] {
        assert!(
            rt.elements().iter().any(|e| {
                !e.exiting
                    && e.path.split('/').any(|part| part == key)
                    && e.text.as_deref() == Some("G03")
                    && e.text_color == Some(local)
            }),
            "{key}"
        );
    }
    click(&mut rt, "acquisition-prn-auto");
    click(&mut rt, "acquisition-first-scan");
    rt.settle_all();
    rt.frame(0.25);
    assert_eq!(
        element(&rt, "inspector-acquisition-0").text_color,
        Some(global)
    );
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G16");
    assert_eq!(text(&rt, "acquisition-scan-time"), "T + 0.350 s");
}

#[test]
fn inspector_localizes_matrix_availability_and_retains_only_supported_peak_readings() {
    use crate::preferences::Language::Chinese;

    let mut state = fixture(1260.0);
    state.ui.language = Chinese;
    state.set_focus_prn(Some(3));
    let telemetry = &mut state.run.as_mut().unwrap().epochs[2].telemetry;
    telemetry.acq_grids[0] = grid(3, 250, 0.0);
    Arc::get_mut(&mut telemetry.acq_grids[0]).unwrap().simulated = true;
    for (name, value) in [
        ("当前卫星", "G03"),
        ("扫描来源", "模拟扫描"),
        ("扫描时间", "T + 0.250 s"),
        ("峰值功率（线性）", "0.0000e0"),
        ("码相位 (chip)", "缺测"),
        ("峰均比", "缺测"),
        ("固定游标 · 相对功率 (P/Pmax)", "缺测"),
    ] {
        assert_eq!(inspector(&state, name), value, "{name}");
    }
    let threshold = state.shown_settings().acquisition_threshold;
    assert_eq!(inspector(&state, "门限"), format!("{threshold:.2}×"));

    for epoch in &mut state.run.as_mut().unwrap().epochs {
        epoch.telemetry.acq_grids.clear();
    }
    for (name, value) in [
        ("扫描来源", "峰值记录 · 未保存矩阵"),
        ("已保存的扫描", "缺测"),
        ("扫描时间", "T + 0.100 s"),
        ("码相位 (chip)", "4.0000 chip"),
        ("捕获判定", "已捕获"),
        ("峰均比", "9123.00×"),
        ("峰值功率（线性）", "缺测"),
        ("多普勒切片", "缺测"),
    ] {
        assert_eq!(inspector(&state, name), value, "{name}");
    }
}

#[test]
fn pointer_links_both_slices_and_wheel_zoom_preserves_the_hovered_bin() {
    let mut rt = runtime(fixture(1260.0), 890.0);
    let pinned = text(&rt, "acquisition-cursor-readout");
    let [x, y, w, h] = element(&rt, "acquisition-heatmap").rect;
    let (x, y) = (x + w * 0.71, y + h * 0.19);
    let cursor_label = "acquisition-cursor-readout";
    rt.pointer_move(x, y);
    rt.frame(0.06);
    let hovered = text(&rt, cursor_label);
    assert_ne!(hovered, pinned);
    assert!(hovered.contains("800.0000 chip"), "{hovered}");
    let power = hovered.rsplit_once(" · ").unwrap().1;
    assert_eq!(inspector(&rt.state, "Doppler slice"), "800.0000 chip");
    assert_eq!(
        inspector(&rt.state, "Cursor · Relative power (P/Pmax)"),
        power
    );
    rt.wheel_event(WheelEvent::new(0.0, -80.0).at(x, y));
    rt.frame(0.06);
    assert_eq!(text(&rt, cursor_label), hovered);
    rt.magnify_event(rune::MagnifyEvent::new(0.17).at(x, y));
    rt.frame(0.06);
    assert_eq!(text(&rt, cursor_label), hovered);
    rt.pointer_move(0.0, 0.0);
    rt.frame(0.06);
    assert_eq!(text(&rt, cursor_label), pinned);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.06);
    rt.pointer_move(0.0, 0.0);
    rt.frame(0.06);
    assert!(text(&rt, cursor_label).contains("800.0000 chip"));
    assert_eq!(
        inspector(&rt.state, "Pinned cursor · Relative power (P/Pmax)"),
        power
    );
    click(&mut rt, "acquisition-view-3d");
    element(&rt, "acquisition-surface");
    assert!(text(&rt, cursor_label).contains("800.0000 chip"));
    let [x, y, w, h] = element(&rt, "acquisition-code-slice").visible;
    let x = x + w * 0.18;
    let y = y + h * 0.5;
    rt.pointer_move(x, y);
    rt.frame(0.04);
    let slice_hover = text(&rt, cursor_label);
    assert!(!slice_hover.contains("800.0000 chip"), "{slice_hover}");
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.06);
    rt.pointer_move(0.0, 0.0);
    rt.frame(0.06);
    assert_eq!(
        text(&rt, cursor_label),
        slice_hover.replacen("Cursor", "Pinned cursor", 1)
    );
    click(&mut rt, "acquisition-scale-db");
    let db = text(&rt, cursor_label);
    let power = db.rsplit_once(" · ").unwrap().1;
    assert!(power.ends_with(" dB"));
    assert_eq!(
        inspector(&rt.state, "Pinned cursor · Relative power (dB)"),
        power
    );
}

#[test]
fn drag_pans_the_heatmap_and_rotates_the_surface_without_changing_the_pin() {
    let mut rt = runtime(fixture(1260.0), 890.0);
    let data = &rt.state.display_run().unwrap().epochs[1]
        .telemetry
        .acq_grids[0];
    let scan = Scan::validate(data).unwrap();
    let drag = |rt: &mut Runtime<State>, plot, [dx, dy]: [f32; 2]| {
        let (x, y) = rt.find(plot).unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.02);
        rt.pointer_move(x + dx, y + dy);
        rt.frame(0.04);
        rt.pointer_up(x + dx, y + dy);
        rt.frame(0.04);
    };
    let (x, y) = rt.find("acquisition-heatmap").unwrap();
    rt.wheel_event(WheelEvent::new(0.0, -150.0).at(x, y));
    rt.frame(0.06);
    let before = rt.state.diagnostics.acquisition.camera(&scan);
    drag(&mut rt, "acquisition-heatmap", [70.0, 30.0]);
    let after = rt.state.diagnostics.acquisition.camera(&scan);
    assert!(after.spans[0].0 > before.spans[0].0);
    assert!(after.spans[1].0 < before.spans[1].0);
    assert_eq!(after.fixed, before.fixed);
    click(&mut rt, "acquisition-view-3d");
    drag(&mut rt, "acquisition-surface", [80.0, 20.0]);
    let rotated = rt.state.diagnostics.acquisition.camera(&scan);
    assert_ne!(rotated.rotation, after.rotation);
    assert_eq!(rotated.spans, after.spans);
    assert_eq!(rotated.fixed, after.fixed);
    click(&mut rt, "acquisition-reset");
    let reset = rt.state.diagnostics.acquisition.camera(&scan);
    assert_eq!(reset.rotation, super::matrix::DEFAULT_ROTATION);
    assert_eq!(reset.spans, scan.full());
}

#[test]
fn automatic_selection_shows_reached_noise_until_a_valid_detection_arrives() {
    let mut state = fixture(1260.0);
    let run = state.run.as_mut().unwrap();
    run.epochs[0].telemetry.acq_grids.push(grid(1, 0, 1.3));
    run.epochs[0].telemetry.acquisitions.push(AcqRecord {
        prn: 1,
        at_ms: 0,
        doppler_hz: 0.0,
        code_phase: 4.0,
        peak_ratio: 1.3,
        detected: false,
        scans: 1,
    });
    state.selected = 0;
    state.ui.language = crate::preferences::Language::Chinese;
    let mut rt = runtime(state, 890.0);
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G01");
    assert_eq!(text(&rt, "acquisition-scan-status"), "本次未通过捕获门限");
    assert!(text(&rt, "acquisition-cursor-readout").starts_with("固定游标"));
    rt.update(|s, _| s.select(1));
    rt.frame(0.12);
    assert_eq!(text(&rt, "acquisition-scan-prn"), "G03");
    assert_eq!(rt.state.focus_prn, None);
}

#[test]
fn compact_view_scrolls_and_peak_only_history_has_localized_guidance() {
    let mut state = fixture(540.0);
    let mut rt = runtime(state, 520.0);
    let [x, _, width, _] = element(&rt, "acquisition-heatmap").rect;
    assert!(width > 150.0 && x + width <= 540.0, "heatmap {x} {width}");
    let before = element(&rt, "acquisition-doppler-slice").rect[1];
    let [x, y, w, h] = element(&rt, "acquisition-heatmap").visible;
    assert!(h > 0.0, "heatmap is clipped out at {x}, {y}");
    rt.wheel_event(
        WheelEvent::new(0.0, -280.0)
            .at(x + w / 2.0, y + h / 2.0)
            .phase(rune::GesturePhase::Began)
            .precise(true),
    );
    for _ in 0..4 {
        rt.frame(0.05);
    }
    let after = element(&rt, "acquisition-doppler-slice").rect[1];
    assert!(
        after < before,
        "slice position {before} → {after}, scroll at {x}, {y} in {w} × {h}"
    );
    state = fixture(540.0);
    for epoch in &mut state.run.as_mut().unwrap().epochs {
        epoch.telemetry.acq_grids.clear();
    }
    state.ui.language = crate::preferences::Language::Chinese;
    let mut rt = runtime(state, 520.0);
    assert!(text(&rt, "acquisition-matrix-empty").contains("重新分析原录制文件"));
    element(&rt, "acquisition-log");
    let empty = element(&rt, "acquisition-matrix-empty").rect;
    click(&mut rt, "acquisition-prn");
    assert_eq!(element(&rt, "acquisition-matrix-empty").rect, empty);
    click(&mut rt, "acquisition-prn-g03");
    assert!(rt.find("acquisition-heatmap").is_none());
    assert_eq!(element(&rt, "acquisition-matrix-empty").rect, empty);
    assert!(element(&rt, "acquisition-prn").focused);
}

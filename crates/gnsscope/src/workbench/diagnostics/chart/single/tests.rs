use super::*;
use crate::Page;
use crate::preferences::{Language, Scheme};
use crate::telemetry::EphemerisInfo;
use rune::{Env, Key, KeyEvent, Mods, Runtime, WheelEvent, runtime::ElementInfo};

#[test]
fn example_g16_keeps_real_loss_and_reacquisition_boundaries() {
    let mut run = crate::demo::run();
    let rate = crate::demo::settings().sample_rate_hz as f64;
    // Older snapshots may report cached tracking and navigation through a loss.
    let stale = run.epochs[51]
        .telemetry
        .tracks
        .iter()
        .find(|track| track.prn == 16)
        .unwrap()
        .clone();
    run.epochs[52].telemetry.tracks.push(stale);
    let data = Data::new(&run, 16, rate);
    let before = &data.epochs[51];
    let loss = &data.epochs[52];
    let back = &data.epochs[64];
    assert_eq!(data.time(loss.start), 5.2);
    assert_eq!(data.time(back.start), 6.4);
    assert!(loss.loss && back.reacquisition);
    assert!(before.sample.values.iter().all(Option::is_some));
    assert!(back.sample.values.iter().all(Option::is_some));
    assert!(
        run.epochs[52]
            .telemetry
            .nav
            .iter()
            .any(|nav| nav.prn == 16 && nav.subframes > 0)
    );
    for epoch in &data.epochs[52..64] {
        assert_eq!(epoch.sample.nav, Nav::Lost);
        assert_eq!(epoch.sample.values, [None; 4]);
        assert_eq!(epoch.sample.subframes, 0);
    }
    assert_eq!(before.sample.nav, Nav::Subframes);
    assert_eq!(data.epochs[20].sample.nav, Nav::Bits);
    assert_eq!(data.epochs[13].sample.nav, Nav::NoNavigation);
    assert_eq!(back.sample.nav, Nav::Subframes);
    assert_eq!(
        Data::new(&run, 3, rate).epochs[52].sample.nav,
        Nav::Subframes
    );
}

#[test]
fn irregular_snapshots_connect_across_stride_and_break_at_missing_prns_and_values() {
    let demo = crate::demo::run();
    let mut epoch = demo.epochs[42].clone();
    epoch.start_sample = 101;
    epoch.samples = 1;
    let mut adjacent = epoch.clone();
    adjacent.start_sample = 108;
    let mut distant = adjacent.clone();
    distant.start_sample = 149;
    distant.telemetry.tracks.retain(|track| track.prn != 16);
    let mut missing = distant.clone();
    missing.start_sample = 156;
    missing.telemetry.satellites.retain(|sat| sat.prn != 16);
    let data = Data::new(
        &Run {
            epochs: vec![epoch, adjacent, distant, missing],
            samples: 200,
            ..Run::default()
        },
        16,
        1000.0,
    );
    assert_eq!(data.nearest(data.full, 0.0), Some(0));
    assert_eq!(data.nearest(data.full, 0.106), Some(1));
    assert_eq!(data.nearest(data.full, 0.140), Some(2));
    assert_eq!(data.nearest(Span::new(0.10, 0.145), 0.140), Some(1));
    assert_eq!(data.nearest(Span::new(0.12, 0.145), 0.140), None);
    let distant = &data.epochs[data.nearest(data.full, 0.150).unwrap()].sample;
    assert!(distant.values[0].is_some());
    assert_eq!(distant.values[2..], [None, None]);
    let missing = data.epochs[data.nearest(data.full, 0.200).unwrap()].sample;
    assert_eq!(missing.nav, Nav::Missing);
    assert_eq!(missing.values, [None; 4]);
    let points: Vec<_> = data
        .points(0, data.full, 0..4)
        .map(|point| point.is_some())
        .collect();
    assert_eq!(points, [true, true, true, false]);
    assert_eq!(
        data.points(2, data.full, 0..4)
            .map(|point| point.is_some())
            .collect::<Vec<_>>(),
        [true, true, false, false]
    );
    assert_eq!(data.navigation.len(), 1);
    assert_eq!(data.navigation[0].samples, 101..156);
    let t = crate::workbench::theme(crate::preferences::Preferences::default(), true);
    for size in [[0.0, MIN_HEIGHT], [800.0, 0.0]] {
        assert!(plot(&data, data.full, size, t.cyan, t).ops.is_empty());
    }
}

#[test]
fn loss_and_recovery_require_confirmed_lock_and_ignore_suspect_and_reacq_events() {
    let demo = crate::demo::run();
    let mut seed = demo.epochs[42].clone();
    let nav = seed
        .telemetry
        .nav
        .iter_mut()
        .find(|nav| nav.prn == 16)
        .unwrap();
    nav.ephemeris = Some(EphemerisInfo {
        iode: 7,
        iodc: 7,
        toe: 0.0,
        week: 0,
        health: 0,
        accuracy: 0,
    });
    let epochs = [
        (Channel::Tracking, &[][..]),
        (Channel::Lost, &["LOSS G16"][..]),
        (
            Channel::Tracking,
            &["REACQ G16 searching", "REACQ G16 +900 Hz"][..],
        ),
        (Channel::Healthy, &[]),
        (Channel::Suspect, &["TRK G16 weak"]),
        (
            Channel::Healthy,
            &["REACQ G16 searching", "TRK G16 recovered"],
        ),
        (Channel::Lost, &["LOSS G16"]),
        (Channel::Reacquiring, &["REACQ G16 searching"]),
        (Channel::Tracking, &["REACQ G16 +910 Hz"]),
        (Channel::Healthy, &["TRK G16 locked"]),
        (
            Channel::Healthy,
            &["LOSS G16", "REACQ G16 +920 Hz", "TRK G16 locked"],
        ),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (channel, events))| {
        let mut epoch = seed.clone();
        epoch.start_sample = 10 + i * 147;
        epoch.samples = 1;
        epoch.telemetry.events = events.iter().map(|event| (*event).into()).collect();
        epoch
            .telemetry
            .satellites
            .iter_mut()
            .find(|sat| sat.prn == 16)
            .unwrap()
            .channel = channel;
        epoch
    })
    .collect();
    let data = Data::new(
        &Run {
            epochs,
            samples: 2000,
            ..Run::default()
        },
        16,
        1000.0,
    );
    let marks: Vec<_> = data
        .epochs
        .iter()
        .enumerate()
        .filter(|(_, epoch)| epoch.loss || epoch.reacquisition)
        .map(|(i, epoch)| (i, epoch.loss, epoch.reacquisition))
        .collect();
    assert_eq!(
        marks,
        [(6, true, false), (9, false, true), (10, true, true)]
    );
    for i in [1, 2, 7, 8] {
        assert_eq!(data.epochs[i].sample.nav, Nav::Unlocked);
        assert_eq!(data.epochs[i].sample.values, [None; 4]);
        assert_eq!(data.epochs[i].sample.iode, None);
    }
    let weak = data.epochs[4].sample;
    assert_eq!(weak.nav, Nav::Suspect);
    assert!(weak.values[0].is_some());
    assert_eq!(weak.values[1..], [None; 3]);
    assert_eq!(weak.iode, None);
    assert_eq!(data.epochs[6].sample.nav, Nav::Lost);
    assert_eq!(data.epochs[9].sample.nav, Nav::Ephemeris);
    let last = data.navigation.last().unwrap();
    assert_eq!(last.samples, (10 + 9 * 147)..(11 + 10 * 147));
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn value(rt: &Runtime<State>, key: &str) -> String {
    element(rt, key).text.unwrap()
}

fn click(rt: &mut Runtime<State>, (x, y): (f32, f32)) {
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.02);
    rt.pointer_up(x, y);
    rt.frame(0.16);
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let point = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    click(rt, point);
}

fn runtime(size: (f32, f32), language: Language, scheme: Scheme) -> Runtime<State> {
    let mut state = State {
        width: size.0,
        ..State::default()
    };
    state.ui.language = language;
    state.ui.scheme = scheme;
    state.show_example();
    state.choose_page(Page::Tracking);
    let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
    rt.frame(0.4);
    rt
}

fn point(rt: &Runtime<State>, seconds: f64, lane: f32) -> (f32, f32) {
    let [x, y, width, height] = element(rt, "tracking-single-canvas").rect;
    let run = rt.state.display_run().unwrap();
    let seconds_per_sample = 1.0 / rt.state.shown_settings().sample_rate_hz as f64;
    let last = run.epochs.last().unwrap();
    let full = Span::new(
        0.0,
        run.samples.max(last.start_sample + last.samples) as f64 * seconds_per_sample,
    );
    let span = rt.state.diagnostics.single_tracking.x.unwrap_or(full);
    (
        x + scale_x(span.fraction(seconds) as f32, width),
        y + lane.min(4.0) * lane_height(height) + (lane - 4.0).max(0.0) * NAV_LANE,
    )
}

#[test]
fn sparse_recording_hover_and_seek_use_the_same_nearest_snapshot() {
    let mut rt = runtime((1568., 900.), Language::English, Scheme::Dark);
    rt.update(|s, _| {
        let rate = s.shown_settings().samples_per_ms();
        let run = s.run.as_mut().unwrap();
        let seed = run.epochs[42].clone();
        run.epochs = [54_304, 54_451, 54_463, 54_598, 54_745]
            .into_iter()
            .enumerate()
            .map(|(i, ms)| {
                let mut epoch = seed.clone();
                epoch.start_sample = ms * rate;
                epoch.samples = rate;
                epoch.telemetry.events.clear();
                epoch.telemetry.simulated = false;
                let sat = epoch
                    .telemetry
                    .satellites
                    .iter_mut()
                    .find(|sat| sat.prn == 31)
                    .unwrap();
                sat.cn0 = Some(40.0 + i as f64);
                if i == 2 {
                    sat.channel = Channel::Suspect;
                }
                epoch
            })
            .collect();
        run.samples = 55_000 * rate;
        s.select(0);
        s.set_focus_prn(Some(31));
    });
    rt.frame(0.2);
    tap(&mut rt, TOGGLE);
    rt.update(|s, _| s.diagnostics.single_tracking.x = Some(Span::new(54.3, 54.8)));
    rt.frame(0.2);
    let peak = element(&rt, "correlator-plot").rect;
    for (i, (hover, time, expected)) in [
        (54.34, "54.304 s", "40.0"),
        (54.44, "54.451 s", "41.0"),
        (54.49, "54.463 s", "42.0"),
        (54.61, "54.598 s", "43.0"),
        (54.72, "54.745 s", "44.0"),
    ]
    .into_iter()
    .enumerate()
    {
        let p = point(&rt, hover, i as f32 + 0.5);
        rt.pointer_move(p.0, p.1);
        rt.frame(0.02);
        assert_eq!(value(&rt, "tracking-single-time-value"), time);
        assert_eq!(value(&rt, "tracking-single-cn0-value"), expected);
        if i == 2 {
            assert_eq!(value(&rt, "tracking-single-nav-value"), "Weak tracking");
        }
        click(&mut rt, p);
        assert_eq!(rt.state.cursor(), i);
        assert_eq!(element(&rt, "correlator-plot").rect, peak);
    }

    rt.update(|s, _| {
        let epoch = &mut s.run.as_mut().unwrap().epochs[2];
        epoch
            .telemetry
            .satellites
            .iter_mut()
            .find(|s| s.prn == 31)
            .unwrap()
            .cn0 = None;
        s.select(2);
        s.diagnostics.single_tracking.clear_pointer();
    });
    rt.frame(0.2);
    assert_eq!(value(&rt, "tracking-single-cn0-value"), "—");
    assert_eq!(value(&rt, "tracking-single-nav-value"), "Weak tracking");
    assert_eq!(element(&rt, "correlator-plot").rect, peak);

    let viewport = element(&rt, "Tracking").rect;
    let panel = element(&rt, "tracking-single-panel").rect;
    assert!((6.0..=12.0).contains(&(viewport[1] + viewport[3] - panel[1] - panel[3])));
}

#[test]
fn narrow_multi_satellite_chart_and_ticks_remain_visible_in_focus_layout() {
    let mut rt = runtime((540., 520.), Language::English, Scheme::Dark);
    rt.update(|s, _| s.choose_page(Page::Overview));
    rt.frame(0.2);
    tap(&mut rt, "view-tracking");
    assert!(!element(&rt, TOGGLE).focusable);
    tap(&mut rt, "tracking-prn-g16");
    tap(&mut rt, "commands");
    tap(&mut rt, "command-focus");
    let chart = element(&rt, "tracking-history");
    assert_eq!(chart.rect[3], 174.0);
    assert_eq!(chart.visible[3], 174.0);
    for i in 0..=2 {
        let tick = element(&rt, &format!("tracking-history-tick-{i}"));
        assert_eq!(tick.visible[3], tick.rect[3], "{tick:?}");
    }
    let toggle = element(&rt, TOGGLE);
    assert_eq!(toggle.visible[3], toggle.rect[3]);
    tap(&mut rt, "tracking-history-axis");
    rt.frame(0.5);
    let tick = element(&rt, "tracking-history-tick-0");
    assert_eq!(tick.rect, tick.visible);
    assert!(element(&rt, "tracking-history").visible[3] >= 144.);
    tap(&mut rt, "tracking-history-axis");
    rt.frame(0.5);
    assert_eq!(element(&rt, "tracking-history").rect, chart.rect);
    tap(&mut rt, TOGGLE);
    assert!(rt.find("tracking-single-canvas").is_some());
}

#[test]
fn peak_labels_fit_the_full_delay_range_and_keep_delta_in_view() {
    use crate::{config::ProfileGrid, telemetry::Profile};
    for (size, language, scheme) in [
        ((1280., 759.), Language::Chinese, Scheme::Light),
        ((1460., 760.), Language::English, Scheme::Dark),
    ] {
        let mut rt = runtime(size, language, scheme);
        tap(&mut rt, "tracking-prn-g16");
        for (grid, spacing) in [(ProfileGrid::WideFine, 0.05), (ProfileGrid::Standard, 1.)] {
            rt.update(|s, _| {
                s.active_settings.spacing_chips = spacing;
                let i = s.cursor();
                let tracks = &mut s.run.as_mut().unwrap().epochs[i].telemetry.tracks;
                let track = tracks.iter_mut().find(|t| t.prn == 16).unwrap();
                track.profile = Some(std::sync::Arc::new(Profile {
                    grid,
                    sides_i: [0.; 2],
                    iq: vec![[0.; 2]; grid.delays().len()],
                }));
            });
            rt.frame(0.3);
            rt.settle_all();
            rt.frame(0.2);
            for key in [
                "profile-legend",
                "profile-prn",
                "profile-delta-value",
                "profile-direction",
                "correlator-plot",
            ] {
                let node = element(&rt, key);
                assert_eq!(node.rect, node.visible, "{key} at {size:?}");
                assert!(!node.text_cut, "{key}");
            }
            let [x, y, w, _] = element(&rt, "profile-canvas").rect;
            let [e, p, l] = ["E", "P", "L"].map(|name| {
                let mark = element(&rt, &format!("profile-tap-{name}"));
                assert_eq!(mark.rect[1], y);
                assert!(!mark.text_cut);
                mark.rect[0] + mark.rect[2] / 2.
            });
            assert!(e >= x && l <= x + w && e + 12. < p && p + 12. < l);
            assert!((p - x - w / 2.).abs() < 0.1);
            if spacing == 1. {
                assert!(
                    (e - x - PLOT_PAD).abs() < 0.1 && (x + w - PLOT_PAD - l).abs() < 0.1,
                    "canvas {x}..{}, tap labels {e}, {p}, {l}",
                    x + w
                );
            }
        }
    }
}

#[test]
fn tracking_uses_flat_sections_and_stable_prn_targets() {
    use crate::workbench::{
        CONTROL_RADIUS, GROUP_GAP as SECTION_GAP, PANEL_INSET as INSET, SECTION_RULE,
        controls::HEIGHT,
    };

    for (language, scheme) in [
        (Language::English, Scheme::Dark),
        (Language::Chinese, Scheme::Light),
    ] {
        let mut rt = runtime((1568., 900.), language, scheme);
        let multi = element(&rt, "tracking-history-panel");
        let dock = element(&rt, "analysis-dock").rect;
        let channels = element(&rt, "tracking-channels");
        let peak = element(&rt, "tracking-correlator");
        assert_eq!(channels.rect[1], peak.rect[1]);
        assert_eq!(channels.rect[0], dock[0]);
        assert_eq!(multi.rect[0], dock[0]);
        assert_eq!(multi.rect[2], dock[2]);
        assert_eq!(
            peak.rect[0],
            channels.rect[0] + channels.rect[2] + SECTION_RULE
        );
        assert_eq!(peak.rect[0] + peak.rect[2], dock[0] + dock[2]);
        let plot = element(&rt, "correlator-plot");
        assert_eq!(plot.rect[0], peak.rect[0] + INSET);
        assert_eq!(plot.rect, plot.visible);
        assert_eq!(
            channels.rect[1] - multi.rect[1] - multi.rect[3],
            SECTION_RULE
        );
        for section in [&multi, &channels, &peak] {
            assert_eq!(section.fill, Color::TRANSPARENT);
            assert!(section.border_color.is_none());
            assert_eq!(section.radius, 0.);
        }
        let multi_left = multi.rect[0] + INSET;
        for key in [
            "tracking-history-heading",
            "tracking-prn",
            "tracking-history-plot-panel",
            "tracking-table",
        ] {
            assert_eq!(element(&rt, key).rect[0], multi_left, "{key}");
        }
        for key in ["tracking-history-plot-panel", "tracking-history-legend-g16"] {
            let node = element(&rt, key);
            assert!(node.border_color.is_none(), "{key}");
        }
        let chart = element(&rt, "tracking-history").rect;
        let prn = element(&rt, "tracking-prn-g16");
        let group = element(&rt, "tracking-prn-group-g16");
        let metric = element(&rt, "tracking-metric-0-selection");
        assert_eq!(group.rect[3], HEIGHT);
        assert_eq!(metric.rect[3], HEIGHT);
        assert_eq!(group.radius, metric.radius);
        let other = element(&rt, "tracking-prn-g03");
        assert_eq!(prn.rect[2..], other.rect[2..]);
        assert!(prn.focusable && prn.border_color.is_none());
        assert_eq!(prn.fill, Color::TRANSPARENT);
        assert_eq!(prn.radius, CONTROL_RADIUS);
        tap(&mut rt, "tracking-prn-g16");
        rt.pointer_leave();
        rt.settle_all();
        rt.frame(0.2);
        let selected = element(&rt, "tracking-prn-g16");
        assert_eq!(rt.state.focus_prn, Some(16));
        assert_eq!(selected.rect, prn.rect);
        let selected_group = element(&rt, "tracking-prn-group-g16");
        assert_eq!(group.rect, selected_group.rect);
        assert_ne!(group.fill, selected_group.fill);
        assert_ne!(group.border_color, selected_group.border_color);
        assert_ne!(selected_group.fill, metric.fill);
        assert_ne!(selected_group.border_color, metric.border_color);
        assert_eq!(metric.fill, element(&rt, "view-tracking-selection").fill);
        assert_eq!(
            metric.border_color,
            element(&rt, "view-tracking-selection").border_color
        );
        assert!(selected.border_color.is_none());
        assert_eq!(element(&rt, "tracking-history").rect, chart);

        tap(&mut rt, TOGGLE);
        rt.frame(0.2);
        let panel = element(&rt, "tracking-single-panel");
        let profile = element(&rt, "correlator-plot");
        assert_eq!(profile.rect, profile.visible);
        assert!(profile.rect[0] > panel.rect[0] + panel.rect[2]);
        assert!(rt.find("profile-delta-ratio").is_some());
        assert_eq!(panel.radius, 0.);
        assert_eq!(panel.border_color, multi.border_color);
        let left = panel.rect[0] + INSET;
        for key in [
            "tracking-single-title",
            "tracking-single-prn",
            "tracking-single-nav-legend",
        ] {
            assert_eq!(element(&rt, key).rect[0], left, "{key}");
        }
        for metric in KEYS {
            assert_eq!(
                element(&rt, &format!("tracking-single-{metric}-label")).rect[0],
                left
            );
            assert_eq!(
                element(&rt, &format!("tracking-single-{metric}-value")).rect[0],
                left
            );
        }
        let prns = element(&rt, "tracking-single-prn").rect;
        let canvas = element(&rt, "tracking-single-canvas").rect;
        assert_eq!(canvas[1] - prns[1] - prns[3], SECTION_GAP);

        let g03 = element(&rt, "tracking-single-prn-g03").rect;
        let single = element(&rt, "tracking-single-prn-g16");
        assert_eq!(single.fill, selected_group.fill);
        assert_eq!(single.border_color, selected_group.border_color);
        assert_eq!(single.rect[3], HEIGHT);
        let g16 = single.rect;
        assert!(rt.find("tracking-single-restored").is_some());
        tap(&mut rt, "tracking-single-prn-g03");
        assert!(rt.find("tracking-single-restored").is_none());
        assert_eq!(rt.state.focus_prn, Some(3));
        // Rune reports the visual press scale while the release animation runs.
        rt.pointer_leave();
        rt.settle_all();
        rt.frame(0.2);
        assert_eq!(element(&rt, "tracking-single-prn-g03").rect, g03);
        assert_eq!(element(&rt, "tracking-single-prn-g16").rect, g16);
        assert_eq!(element(&rt, "tracking-single-canvas").rect, canvas);
    }
}

#[test]
fn hover_seek_zoom_and_prn_switch_share_the_live_readout() {
    let mut rt = runtime((1280., 900.), Language::Chinese, Scheme::Light);
    tap(&mut rt, "tracking-prn-g16");
    tap(&mut rt, TOGGLE);
    assert_eq!(value(&rt, "tracking-single-prn-value"), "G16");
    assert!(rt.find("tracking-single-reset").is_none());
    assert!(rt.find("tracking-single-zoom-out").is_none());
    rt.update(|s, _| s.transport.playing = true);
    for lane in [0.5, 1.5, 2.5, 3.5, 4.3] {
        let (x, y) = point(&rt, 5.22, lane);
        rt.pointer_move(x, y);
        rt.frame(0.03);
        assert_eq!(value(&rt, "tracking-single-time-value"), "5.2 s");
        assert_eq!(value(&rt, "tracking-single-nav-value"), "失锁");
        for key in KEYS {
            assert_eq!(value(&rt, &format!("tracking-single-{key}-value")), "—");
        }
        assert_eq!(rt.state.cursor(), 40);
        assert!(rt.state.transport.playing);
    }
    let anchor = point(&rt, 5.22, 4.3);
    rt.wheel_event(WheelEvent::new(0., -80.).at(anchor.0, anchor.1));
    rt.frame(0.04);
    let zoomed = rt.state.diagnostics.single_tracking.x.unwrap();
    let shifted = point(&rt, 5.22, 4.3);
    assert!((shifted.0 - anchor.0).abs() < 0.1);
    assert!(rt.state.transport.playing);
    rt.pointer_leave();
    rt.frame(0.04);
    assert_eq!(value(&rt, "tracking-single-time-value"), "4 s");
    for key in KEYS {
        assert_ne!(value(&rt, &format!("tracking-single-{key}-value")), "—");
    }
    click(&mut rt, shifted);
    assert_eq!(rt.state.cursor(), 52);
    assert!(rt.find("profile-gap").is_some());
    assert!(rt.find("correlator-plot").is_none());
    assert!(!rt.state.transport.playing);
    let end = point(&rt, 6.42, 1.5);
    rt.pointer_down(shifted.0, shifted.1);
    rt.frame(0.02);
    rt.pointer_move(end.0, end.1);
    rt.frame(0.02);
    assert_eq!(rt.state.cursor(), 64);
    rt.pointer_up(end.0, end.1);
    rt.frame(0.03);
    assert_eq!(value(&rt, "tracking-single-time-value"), "6.4 s");
    assert_eq!(value(&rt, "tracking-single-nav-value"), "子帧");

    tap(&mut rt, "tracking-single-prn-g03");
    assert_eq!(value(&rt, "tracking-single-prn-value"), "G03");
    assert_eq!(rt.state.diagnostics.single_tracking.x, Some(zoomed));
    tap(&mut rt, "tracking-single-reset");
    assert!(rt.state.diagnostics.single_tracking.x.is_none());
    assert_eq!(rt.presented_focus_key(), Some("tracking-single-zoom-in"));
    assert!(rt.find("tracking-single-reset").is_none());
    assert!(rt.find("tracking-single-zoom-out").is_none());
    tap(&mut rt, "tracking-single-prn-g03");
    assert!(rt.state.focus_prn.is_none());
    assert!(rt.find("tracking-single-canvas").is_none());
    tap(&mut rt, "tracking-prn-g16");
    assert!(rt.find("tracking-single-canvas").is_none());
    tap(&mut rt, TOGGLE);
    assert!(element(&rt, TOGGLE).focused);
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    rt.frame(0.2);
    assert!(rt.find("tracking-single-canvas").is_none());
    assert_eq!(rt.state.focus_prn, Some(16));

    tap(&mut rt, TOGGLE);
    rt.update(|s, _| {
        s.choose_page(Page::Navigation);
        s.choose_page(Page::Tracking);
    });
    rt.frame(0.2);
    assert!(rt.find("tracking-single-canvas").is_none());
    tap(&mut rt, TOGGLE);
    rt.update(|s, _| {
        s.show_example();
        s.choose_page(Page::Tracking);
    });
    rt.frame(0.2);
    assert!(rt.find("tracking-single-canvas").is_none());
    assert!(rt.state.focus_prn.is_none());
    tap(&mut rt, "tracking-prn-g16");
    tap(&mut rt, TOGGLE);
    rt.frame(0.2);
    assert!(element(&rt, "tracking-single-canvas").rect[3] > MIN_HEIGHT);
}

#[test]
fn default_viewport_shows_the_canvas_and_narrow_viewport_scrolls_to_navigation() {
    for (size, language, scheme) in [
        ((1568.0, 900.0), Language::English, Scheme::Dark),
        ((1280.0, 760.0), Language::Chinese, Scheme::Light),
        ((540.0, 520.0), Language::Chinese, Scheme::Light),
    ] {
        let mut rt = runtime(size, language, scheme);
        assert_eq!(rt.state.focus_prn, None);
        assert!(rt.find("tracking-history").is_some());
        tap(&mut rt, "tracking-prn-g16");
        tap(&mut rt, TOGGLE);
        rt.frame(0.15);
        let canvas = element(&rt, "tracking-single-canvas");
        assert!(canvas.rect[2] > 240.0, "{canvas:?}");
        let viewport = element(&rt, "Tracking");
        if size.0 > 540.0 {
            let panel = element(&rt, "tracking-single-panel");
            let unused = viewport.rect[1] + viewport.rect[3] - panel.rect[1] - panel.rect[3];
            assert!(
                (6.0..=12.0).contains(&unused),
                "{size:?}: {unused} pt (viewport {}, controls {})",
                rt.state.tracking_viewport_height,
                rt.state.diagnostics.single_tracking.controls_height
            );
            assert_eq!(canvas.visible[3], canvas.rect[3]);
            for key in ["correlator-plot", "profile-delta-ratio"] {
                let item = element(&rt, key);
                assert_eq!(item.visible, item.rect, "{size:?} {key}");
            }
            assert!(canvas.rect[3] > MIN_HEIGHT);
            let expected = canvas.rect[1] + 3.0 * lane_height(canvas.rect[3]) + PLOT_PAD;
            let tick = element(&rt, "tracking-single-dll-error-max").rect;
            assert!((tick[1] + tick[3] / 2.0 - expected).abs() < 1.0);
            rt.frame(0.5);
            assert_eq!(element(&rt, "tracking-single-canvas").rect, canvas.rect);
        } else {
            assert_eq!(canvas.rect[3], MIN_HEIGHT);
            assert!(viewport.scroll_axes[1]);
            let [x, y, _, h] = viewport.rect;
            rt.pointer_move(x + 15.0, y + h / 2.0);
            rt.wheel_event(WheelEvent::new(0., -h / 2.).at(x + 15.0, y + h / 2.0));
            rt.frame(0.4);
            let nav = element(&rt, "tracking-single-nav-value");
            assert_eq!(nav.visible[3], nav.rect[3], "{nav:?}");
            let top = element(&rt, "correlator-plot").rect[1];
            rt.wheel_event(WheelEvent::new(0., y + 8. - top).at(x + 15., y + h / 2.));
            rt.frame(0.4);
            for key in ["correlator-plot", "profile-delta-ratio"] {
                let item = element(&rt, key);
                assert_eq!(item.visible, item.rect, "{key}");
            }
        }
    }
}

#[test]
fn single_panel_reflows_after_resizing_the_same_window() {
    thread_local! { static SIZE: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((1568., 900.)) }; }
    let mut state = State {
        width: 1568.,
        ..State::default()
    };
    state.ui.language = Language::English;
    state.show_example();
    state.choose_page(Page::Tracking);
    let mut rt = Runtime::new(
        state,
        |s, cx| {
            let (width, height) = SIZE.get();
            col().child(
                col()
                    .size(width, height)
                    .max_w(width)
                    .max_h(height)
                    .child(crate::workbench::view(s, cx)),
            )
        },
        SIZE.get(),
        Env::default(),
    );
    rt.frame(0.4);
    tap(&mut rt, "tracking-prn-g16");
    tap(&mut rt, TOGGLE);
    rt.frame(0.2);
    let large = element(&rt, "tracking-single-canvas").rect;
    SIZE.set((540., 520.));
    rt.update(|s, _| s.width = 540.);
    rt.frame(0.2);
    rt.frame(0.2);
    let narrow = element(&rt, "tracking-single-canvas").rect;
    assert!(narrow[2] < large[2], "{large:?} → {narrow:?}");
    assert_eq!(narrow[3], MIN_HEIGHT);
    SIZE.set((1568., 900.));
    rt.update(|s, _| s.width = 1568.);
    rt.frame(0.2);
    rt.frame(0.2);
    assert_eq!(element(&rt, "tracking-single-canvas").rect, large);
}

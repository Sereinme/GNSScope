use super::*;
use crate::receiver::{Epoch, Source};
use crate::telemetry::{Satellite, TrackDiag};
use crate::{Record, Replay};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn replay_fixture(settings: Settings) -> Run {
    let samples_per_ms = settings.samples_per_ms();
    let epochs = [
        (46_999, Channel::Healthy, Some(37.5)),
        (109_515, Channel::Healthy, Some(38.2)),
        (109_661, Channel::Suspect, Some(66.0)),
        (109_662, Channel::Healthy, None),
    ]
    .into_iter()
    .map(|(ms, channel, cn0)| Epoch {
        start_sample: ms * samples_per_ms,
        samples: samples_per_ms,
        rms_dbfs: -30.,
        spectrum_dbfs: None,
        telemetry: Telemetry {
            satellites: vec![Satellite {
                prn: 31,
                channel,
                cn0,
                doppler: cn0.map(|_| -521.),
                pseudorange: None,
                angles: None,
            }],
            tracks: cn0
                .into_iter()
                .map(|_| TrackDiag {
                    profile: None,
                    profile_limited: false,
                    prn: 31,
                    prompt: [1., 0.],
                    early: 1.,
                    late: 1.,
                    code_phase_chips: 12.,
                    pll_lock: 0.93,
                    dll_error: 0.017,
                    ms_in_bit: 0,
                })
                .collect(),
            ..Telemetry::default()
        },
    })
    .collect();
    Run {
        epochs,
        samples: 109_663 * samples_per_ms,
        ..Run::default()
    }
}

fn runtime(language: Language) -> Runtime<State> {
    let mut state = State::default();
    state.ui.language = language;
    state.show_example();
    let settings = state.shown_settings();
    state.selection = Selection::History(Box::new(Replay {
        entry: Record {
            id: 27,
            source: Source::Reference,
            settings,
            outcome: Outcome::Complete,
            started_at: 0,
            samples: 109_663 * settings.samples_per_ms(),
            scans: 0,
            detected: false,
            message: None,
        },
        data: Some(replay_fixture(settings)),
        cursor: 0,
    }));
    state.focus_prn = Some(31);
    state.queue.push_back((Source::Zero, Settings::default()));
    let mut rt = Runtime::new(state, crate::workbench::view, (1568., 900.), Env::default());
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn activate(rt: &mut Runtime<State>, control: &'static str, key: Key) {
    rt.update(move |_, tx| tx.focus(control, true));
    settle(rt);
    assert_eq!(rt.presented_focus_key(), Some(control));
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
    assert!(!rt.state.transport.playing);
}

fn text(rt: &Runtime<State>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some(key))
        .and_then(|node| node.text)
        .unwrap_or_else(|| panic!("missing text for {key}"))
}

#[test]
fn inspector_pin_keeps_snapshot_and_prn_and_unpin_reveals_the_tracking_gap() {
    let mut rt = runtime(Language::English);
    assert_eq!(text(&rt, "inspector-prn"), "G31");
    assert_eq!(text(&rt, "inspector-time"), "46.999 s");
    assert!(rt.find("inspector-epoch").is_none());
    assert!(rt.find("inspector-locked").is_none());
    assert!(rt.find("inspector-events").is_none());
    assert!(rt.find("inspector-pvt-age").is_none());
    assert_eq!(text(&rt, "inspector-pvt-kind"), "No fix");
    assert_eq!(text(&rt, "inspector-cn0"), "37.5 dB-Hz");
    assert_eq!(text(&rt, "inspector-pll"), "0.930");
    tap(&mut rt, "inspector-pin");
    tap(&mut rt, "last-epoch");
    rt.update(|s, _| s.set_focus_prn(Some(16)));
    settle(&mut rt);
    assert_eq!(rt.state.cursor_ms(), 109_662);
    assert_eq!(rt.state.focus_prn, Some(16));
    assert_eq!(text(&rt, "inspector-epoch"), "1 / 4");
    assert_eq!(text(&rt, "inspector-locked"), "1");
    assert_eq!(text(&rt, "inspector-pvt-age"), MISSING);
    assert_eq!(text(&rt, "inspector-prn"), "G31");
    assert_eq!(text(&rt, "inspector-time"), "46.999 s");
    assert_eq!(text(&rt, "inspector-cn0"), "37.5 dB-Hz");

    tap(&mut rt, "inspector-pin");
    assert_eq!(text(&rt, "inspector-prn"), "G16");
    rt.update(|s, _| s.set_focus_prn(Some(31)));
    settle(&mut rt);
    assert_eq!(text(&rt, "inspector-channel"), "Locked");
    assert_eq!(text(&rt, "inspector-time"), "109.662 s");
    for (key, prior) in [
        ("cn0", "38.2 dB-Hz"),
        ("doppler", "-521 Hz"),
        ("pll", "0.930"),
        ("dll", "0.017 chip"),
    ] {
        assert_eq!(text(&rt, &format!("inspector-{key}")), MISSING);
        assert_eq!(
            text(&rt, &format!("inspector-{key}-prior")),
            format!("{prior} · 147 ms")
        );
    }
    rt.update(|s, _| s.select(2));
    settle(&mut rt);
    assert_eq!(text(&rt, "inspector-channel"), "Weak tracking");
    assert_eq!(text(&rt, "inspector-cn0"), "66.0 dB-Hz");
    assert_eq!(text(&rt, "inspector-pll"), MISSING);
}

#[test]
fn pvt_details_follow_the_page_until_the_user_expands_or_folds_them() {
    let mut rt = runtime(Language::English);
    let details = |rt: &Runtime<State>| {
        assert_eq!(text(rt, "inspector-pvt-kind"), "No fix");
        rt.find("inspector-pvt-age").is_some()
    };
    assert!(!details(&rt));
    tap(&mut rt, "view-tracking");
    assert!(details(&rt));
    tap(&mut rt, "view-overview");
    assert!(!details(&rt));
    activate(&mut rt, "inspector-position-toggle", Key::Enter);
    tap(&mut rt, "view-tracking");
    tap(&mut rt, "view-overview");
    assert!(details(&rt));
    activate(&mut rt, "inspector-position-toggle", Key::Text(" ".into()));
    tap(&mut rt, "view-navigation");
    tap(&mut rt, "inspector-pin");
    assert!(!details(&rt));
    assert_eq!(text(&rt, "inspector-epoch"), "1 / 4");
}

fn space() -> Key {
    Key::Text(" ".into())
}

#[test]
fn folded_satellite_keeps_channel_warnings_and_pin_across_configuration() {
    let mut rt = runtime(Language::English);
    rt.update(|s, _| {
        let Selection::History(replay) = &mut s.selection else {
            unreachable!()
        };
        replay.data.as_mut().unwrap().epochs[0].telemetry.satellites[0].channel = Channel::Lost;
    });
    settle(&mut rt);
    activate(&mut rt, "inspector-satellite-toggle", space());
    assert!(rt.find("inspector-cn0").is_none());
    assert_eq!(text(&rt, "inspector-channel"), "Lost");
    assert_eq!(text(&rt, "inspector-prn"), "G31");
    assert!(rt.find("inspector-nav-state").is_some());
    activate(&mut rt, "inspector-navigation-toggle", Key::Enter);
    assert!(rt.find("inspector-nav-state").is_none());
    assert!(rt.find("inspector-pvt-kind").is_some());
    activate(&mut rt, "inspector-pin", space());
    activate(&mut rt, "configuration-tab", Key::Enter);
    activate(&mut rt, "config-section-tracking", space());
    assert!(rt.find("snapshot-dll-bandwidth").is_none());
    assert!(rt.find("snapshot-sample-rate").is_some());
    tap(&mut rt, "last-epoch");
    activate(&mut rt, "inspector-tab", space());
    assert!(rt.find("inspector-cn0").is_none() && rt.find("inspector-nav-state").is_none());
    assert_eq!(text(&rt, "inspector-channel"), "Lost");
    assert_eq!(text(&rt, "inspector-time"), "46.999 s");
    activate(&mut rt, "inspector-pin", Key::Enter);
    assert_eq!(text(&rt, "inspector-channel"), "Locked");
    activate(&mut rt, "inspector-satellite-toggle", Key::Enter);
    assert_eq!(text(&rt, "inspector-cn0-prior"), "38.2 dB-Hz · 147 ms");
    assert!(rt.find("inspector-nav-state").is_none());
    assert_eq!(rt.state.cursor_ms(), 109_662);
    assert_eq!(rt.state.queue.len(), 1);
}

#[test]
fn draft_controls_edit_a_copy_and_reset_reveals_signal_choices() {
    let mut rt = runtime(Language::English);
    let original = rt.state.shown_settings().parallel_tracking;
    activate(&mut rt, "copy-config", Key::Enter);
    let top = rt.presented("configuration-header").unwrap().0;
    let bottom = rt.presented("start-analysis").unwrap().0;
    let signals = rt.presented("signal-selector").unwrap().0;
    rt.update(|_, tx| tx.scroll_to_instant("draft-scroll", 0., 2000.));
    settle(&mut rt);
    assert!(rt.presented("signal-selector").unwrap().0[1] < signals[1]);
    activate(&mut rt, "config-parallel-tracking", Key::Text(" ".into()));
    assert_ne!(rt.state.draft.options.parallel_tracking, original);
    assert_eq!(rt.presented("configuration-header").unwrap().0, top);
    assert_eq!(rt.presented("start-analysis").unwrap().0, bottom);
    activate(&mut rt, "preset-recording", Key::Enter);
    assert_eq!(rt.presented("signal-selector").unwrap().0, signals);
    assert!(rt.find("l2c-mode").is_none());
    activate(&mut rt, "signal-l2c", Key::Enter);
    assert!(rt.state.shown_settings().l2c());
    activate(&mut rt, "l2c-cm-diagnostic", Key::Enter);
    assert!(rt.find("config-prn").is_some() && rt.find("config-sample-rate").is_none());
    activate(&mut rt, "l2c-positioning", Key::Text(" ".into()));
    assert!(rt.find("l2c-configuration").is_some());
    assert!(rt.find("config-code-gain").is_some());
    activate(&mut rt, "config-section-tracking", space());
    assert!(rt.find("config-code-gain").is_none());
    assert!(rt.find("config-integration").is_some());
    activate(&mut rt, "config-section-tracking", Key::Enter);
    activate(&mut rt, "signal-l5", Key::Enter);
    activate(&mut rt, "config-section-acquisition", space());
    assert!(rt.find("config-prn").is_none());
    assert!(rt.find("l5-policy").is_some() && rt.find("config-tap-radius").is_some());
    activate(&mut rt, "config-section-acquisition", space());
    assert!(rt.find("l2c-mode").is_none());
    assert!(rt.find("l5-configuration").is_some() && rt.find("example-actions").is_none());
    assert_eq!(rt.state.queue.len(), 1);
}

#[test]
fn inspector_keeps_the_third_pll_decimal_for_current_and_prior_samples() {
    let mut rt = runtime(Language::English);
    rt.update(|s, _| {
        let Selection::History(replay) = &mut s.selection else {
            unreachable!()
        };
        let epochs = &mut replay.data.as_mut().unwrap().epochs;
        epochs[0].telemetry.tracks[0].pll_lock = 0.9864;
        epochs[1].telemetry.tracks[0].pll_lock = 0.9846;
    });
    settle(&mut rt);
    assert_eq!(text(&rt, "inspector-pll"), "0.986");
    tap(&mut rt, "last-epoch");
    assert_eq!(text(&rt, "inspector-pll"), MISSING);
    assert_eq!(text(&rt, "inspector-pll-prior"), "0.985 · 147 ms");
}

#[test]
fn inspector_interval_wraps_between_complete_readouts_in_a_narrow_column() {
    fn view(_: &(), _: &mut rune::Cx<()>) -> El {
        let t = crate::workbench::theme(crate::preferences::Preferences::default(), true);
        provider_rows(
            t,
            "inspector-interval",
            vec![(
                "频谱 · A".into(),
                "-12.345678901 MHz  ·  -123.4 dBFS".into(),
            )],
        )
        .w_full()
    }

    let mut rt = Runtime::new((), view, (190., 150.), Env::default());
    rt.frame(0.5);
    let endpoint = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("inspector-interval-0"))
        .unwrap();
    assert_eq!(
        endpoint.text.as_deref(),
        Some("-12.345678901 MHz\n-123.4 dBFS")
    );
    assert!(!endpoint.wrap && !endpoint.text_cut);
    let [width, height] = endpoint.text_size.unwrap();
    let [x, _, rect_width, rect_height] = endpoint.rect;
    assert!(width <= rect_width + 0.5 && height <= rect_height + 0.5);
    assert!(x >= 0.0 && x + rect_width <= 190.5);
}

#[test]
fn inspector_counts_consecutive_identical_events_in_snapshot_order() {
    let mut rt = runtime(Language::Chinese);
    let raw = [
        "TRK G31 locked",
        "TRK G31 locked",
        "NAV G31 bit sync 4 ms",
        "TRK G31 locked",
    ];
    rt.update(|s, _| {
        let Selection::History(replay) = &mut s.selection else {
            unreachable!()
        };
        replay.data.as_mut().unwrap().epochs[0].telemetry.events = raw.map(str::to_owned).into();
    });
    settle(&mut rt);
    assert_eq!(text(&rt, "inspector-event-0-count"), "×2");
    assert!(rt.find("inspector-event-1").is_none());
    let (next, _) = rt.presented("inspector-event-2").unwrap();
    let (last, _) = rt.presented("inspector-event-3").unwrap();
    assert!(next[1] < last[1]);
    assert_eq!(
        text(&rt, "inspector-events-log-hint"),
        "完整顺序见事件日志。"
    );
    assert_eq!(
        rt.state.display_run().unwrap().epochs[0].telemetry.events,
        raw.map(str::to_owned)
    );
}

#[test]
fn inspector_tabs_keep_the_dock_and_pin_and_run_switches_clear_the_context() {
    let mut rt = runtime(Language::Chinese);
    assert_eq!(text(&rt, "inspector-run-id"), "#27");
    let (dock, _) = rt.presented("configuration-dock").unwrap();
    tap(&mut rt, "inspector-pin");
    tap(&mut rt, "configuration-tab");
    assert!(rt.find("snapshot-sample-rate").is_some());
    assert!(rt.find("copy-config").is_some() && rt.find("rerun").is_some());
    rt.key(KeyEvent {
        key: Key::Left,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(rt.presented_focus_key(), Some("inspector-tab"));
    assert!(rt.find("snapshot-sample-rate").is_some());
    assert!(rt.find("inspector-prn").is_none());
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut rt);
    assert_eq!(text(&rt, "inspector-prn"), "G31");
    assert!(rt.state.diagnostics.inspector.pinned());
    assert_eq!(rt.presented("configuration-dock").unwrap().0, dock);

    tap(&mut rt, "latest-run");
    assert!(rt.find("inspector-run-id").is_none());
    assert_eq!(text(&rt, "config-mode"), "预览");
    assert_eq!(text(&rt, "inspector-time"), "4.000 s");
    assert!(rt.find("inspector-prn").is_none());
    assert!(!rt.state.diagnostics.inspector.pinned());
    tap(&mut rt, "queue-open-0");
    assert!(rt.find("inspector-panel").is_none());
    assert!(rt.find("snapshot-sample-rate").is_some());
    tap(&mut rt, "copy-config");
    assert!(rt.find("config-sample-rate").is_some());
    assert!(rt.find("open-iq").is_some() ^ rt.find("choose-data").is_some());
}

#[test]
fn inspector_legacy_snapshot_uses_only_fields_actually_recorded() {
    let mut rt = runtime(Language::English);
    rt.update(|state, _| {
        let Selection::History(replay) = &mut state.selection else {
            unreachable!()
        };
        let epoch = &mut replay.data.as_mut().unwrap().epochs[0];
        epoch.telemetry.tracks.clear();
    });
    settle(&mut rt);
    assert_eq!(text(&rt, "inspector-cn0"), "37.5 dB-Hz");
    assert_eq!(text(&rt, "inspector-pll"), MISSING);
    assert_eq!(text(&rt, "inspector-nav-state"), MISSING);
    activate(&mut rt, "inspector-position-toggle", Key::Enter);
    assert_eq!(text(&rt, "inspector-pvt-age"), MISSING);
    assert!(rt.find("inspector-pll-prior").is_none());
}

#[test]
fn compact_inspector_tabs_switch_in_place_and_acquisition_uses_the_scan_provider() {
    let mut state = State {
        width: 540.,
        ..State::default()
    };
    state.show_example();
    let mut compact = Runtime::new(state, crate::workbench::view, (540., 520.), Env::default());
    settle(&mut compact);
    tap(&mut compact, "nav-config");
    assert_eq!(text(&compact, "inspector-locked"), "8");
    assert!(compact.find("inspector-pvt-age").is_some());
    assert!(compact.find("inspector-epoch").is_none());
    let (dock, _) = compact.presented("configuration-dock").unwrap();
    for key in ["inspector-tab", "configuration-tab", "inspector-pin"] {
        let (rect, _) = compact.presented(key).unwrap();
        assert!(rect[0] >= dock[0] && rect[0] + rect[2] <= dock[0] + dock[2]);
        assert!(rect[1] >= dock[1] && rect[1] + rect[3] <= dock[1] + dock[3]);
    }
    tap(&mut compact, "configuration-tab");
    assert_eq!(compact.presented("configuration-dock").unwrap().0, dock);
    assert!(compact.find("snapshot-sample-rate").is_some());

    let mut wide = runtime(Language::English);
    tap(&mut wide, "view-acquisition");
    assert!(wide.find("inspector-acquisition").is_some());
    assert!(wide.find("inspector-acquisition-0").is_some());
}

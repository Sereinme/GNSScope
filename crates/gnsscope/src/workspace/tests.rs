use super::*;
use crate::{Archive, Record, Source, actions, archive, demo, preferences, workbench_app};
use rune::{App, AppSpec, Env, Key, KeyEvent, PointerButton, Runtime, runtime::ElementInfo};
use std::path::Path;

fn preview() -> State {
    let mut s = State::default();
    s.show_example();
    s
}

fn frame(rt: &mut Runtime<State>) {
    rt.frame(0.2);
    rt.frame(0.2);
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    frame(rt);
}

fn tap_element(rt: &mut Runtime<State>, element: &ElementInfo) {
    let [x, y, w, h] = element.visible;
    assert!(w > 0. && h > 0., "{element:?}");
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    frame(rt);
}

fn send(rt: &mut Runtime<State>, key: Key) {
    let event = KeyEvent {
        key,
        mods: Default::default(),
    };
    rt.key(event.clone());
    rt.key_up(event);
    frame(rt);
}

fn find(rt: &Runtime<State>, scope: Option<Side>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| {
            el.key.as_deref() == Some(key)
                && scope.is_none_or(|side| el.path.split('/').any(|part| part == side.key()))
        })
        .unwrap_or_else(|| panic!("missing {key} in {scope:?}"))
}

fn right_click(rt: &mut Runtime<State>, element: &ElementInfo, edge: bool) {
    let [x, y, w, h] = element.visible;
    assert!(w > 2. && h > 2., "{element:?}");
    let (x, y) = if edge {
        (x + w - 1., y + h - 1.)
    } else {
        (x + w / 2., y + h / 2.)
    };
    rt.button_down(x, y, PointerButton::Secondary);
    rt.button_up(x, y, PointerButton::Secondary);
    frame(rt);
}

fn runtime(size: (f32, f32), ui: preferences::Preferences) -> Runtime<State> {
    runtime_state(size, State { ui, ..preview() })
}

fn runtime_state(size: (f32, f32), state: State) -> Runtime<State> {
    let mut spec = AppSpec::new("Workspace test", size, preview, crate::workbench::view);
    spec.on_key = Some(actions::on_key);
    let mut rt = App::new(spec)
        .init(move || state)
        .headless_runtime(size, Env::new(true, 1.));
    frame(&mut rt);
    rt
}

#[test]
fn loss_row_enters_exact_tracking_evidence_and_keeps_it_through_comparison() {
    let mut state = preview();
    state.run.as_mut().unwrap().epochs[90]
        .telemetry
        .events
        .push("LOSS G16 second".into());
    let mut rt = runtime_state((1568., 900.), state);
    tap(&mut rt, "events");
    tap(&mut rt, "event-type-filter");
    tap(&mut rt, "event-type-filter-loss");
    let loss = rt
        .elements()
        .into_iter()
        .find(|el| {
            el.visible[3] > 8.
                && el
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("diagnose-loss-"))
        })
        .unwrap();
    tap_element(&mut rt, &loss);
    assert_eq!(rt.state.cursor(), 52);
    assert!(rt.find("loss-review-before").is_some());
    assert!(rt.find("loss-review-previous-snapshot").is_none());
    assert_eq!(
        find(&rt, None, "loss-review-prior-time").text.as_deref(),
        Some("5.100 s")
    );
    assert_eq!(rt.state.focus_prn, Some(16));
    assert!(rt.state.diagnostics.single_tracking());
    assert!(
        find(&rt, None, "loss-review-duration")
            .text
            .unwrap()
            .contains("1.200 s")
    );
    assert!(rt.find("tracking-single-canvas").is_some());
    tap(&mut rt, "loss-review-recovery");
    assert_eq!(rt.state.cursor(), 64);
    tap(&mut rt, "loss-review-event");
    send(&mut rt, Key::Command('['));
    assert_eq!(rt.state.cursor(), 64);
    send(&mut rt, Key::Command(']'));
    assert_eq!(rt.state.cursor(), 52);
    tap(&mut rt, "loss-review-next");
    assert_eq!(rt.state.cursor(), 90);
    tap(&mut rt, "loss-review-previous");
    assert_eq!(rt.state.cursor(), 52);
    tap(&mut rt, "loss-review-compare");
    assert_eq!(find(&rt, None, "loss-review-compare").expanded, Some(true));
    tap(&mut rt, "loss-compare-g31");
    assert_eq!(rt.state.active_side(), Side::Left);
    assert_eq!(rt.state.analysis(Side::Right).focus_prn, Some(31));
    assert_eq!(rt.state.cursor(), 52);
    assert!(find(&rt, Some(Side::Right), "tracking-single-canvas").visible[3] > 0.);
    rt.set_viewport((540., 520.), 1.);
    frame(&mut rt);
    tap(&mut rt, "analysis-pane-switcher/activate-right-pane");
    assert!(rt.find("loss-review").is_none());
    tap(&mut rt, "analysis-pane-switcher/activate-left-pane");
    assert!(rt.find("loss-review").is_some());
    assert_eq!(rt.state.diagnostics.loss.unwrap().epoch, 52);
}

#[test]
fn loss_review_without_peers_or_neighbors_ignores_pointer_clicks() {
    let mut state = preview();
    state.ui.language = preferences::Language::English;
    for (index, epoch) in state.run.as_mut().unwrap().epochs.iter_mut().enumerate() {
        epoch.telemetry.satellites.retain(|sat| sat.prn == 16);
        epoch.telemetry.tracks.retain(|track| track.prn == 16);
        if index != 52 {
            epoch.telemetry.events.retain(|event| event != "LOSS G16");
        }
    }
    state.investigate_loss(crate::loss::Loss::new(52, 16));
    state.select(51);
    let mut rt = runtime_state((1568., 900.), state);
    let location = rt.state.location();
    assert_eq!(location.cursor, 51);
    assert_eq!(location.left.loss.unwrap().epoch, 52);
    let compare = find(&rt, None, "loss-review-compare");
    assert_eq!(compare.expanded, Some(false));
    let canvas = find(&rt, None, "tracking-single-canvas").target;

    for (key, help) in [
        (
            "loss-review-compare",
            "No satellite has comparable measurements",
        ),
        ("loss-review-previous", "Previous loss for this satellite"),
        ("loss-review-next", "Next loss for this satellite"),
    ] {
        let control = find(&rt, None, key);
        assert!(!control.focusable);
        assert_eq!(control.help.as_deref(), Some(help));
        tap_element(&mut rt, &control);
        assert_eq!(rt.state.location(), location);
        let current_compare = find(&rt, None, "loss-review-compare");
        assert_eq!(current_compare.expanded, Some(false));
        assert_eq!(current_compare.fill, compare.fill);
        assert_eq!(find(&rt, None, "tracking-single-canvas").target, canvas);
    }
}

#[test]
fn prior_trial_tracking_from_a_sparse_record_is_separate_from_the_locked_plot() {
    use crate::telemetry::Channel;

    for language in [
        preferences::Language::English,
        preferences::Language::Chinese,
    ] {
        let mut state = preview();
        state.ui.language = language;
        state.active_settings.sample_rate_hz = 10_230_000;
        let run = state.run.as_mut().unwrap();
        run.epochs = run.epochs.drain(40..42).collect();
        for (epoch, (sample, channel)) in run.epochs.iter_mut().zip([
            (481_219_200, Channel::Tracking),
            (482_723_010, Channel::Lost),
        ]) {
            epoch.start_sample = sample;
            epoch.telemetry.events.clear();
            let mut sat = epoch
                .telemetry
                .satellites
                .iter()
                .find(|sat| sat.prn == 16)
                .unwrap()
                .clone();
            sat.prn = 13;
            sat.channel = channel;
            sat.cn0 = (channel == Channel::Tracking).then_some(15.640694958656201);
            sat.doppler = (channel == Channel::Tracking).then_some(425.3471680847953);
            epoch.telemetry.satellites.push(sat);
            if channel == Channel::Tracking {
                let mut track = epoch
                    .telemetry
                    .tracks
                    .iter()
                    .find(|track| track.prn == 16)
                    .unwrap()
                    .clone();
                track.prn = 13;
                track.pll_lock = 0.071074;
                track.dll_error = 0.21631883;
                epoch.telemetry.tracks.push(track);
            }
        }
        run.epochs[1].telemetry.events.push("LOSS G13".into());
        state.select(1);
        let mut rt = runtime_state((540., 520.), state);
        tap(&mut rt, "events");
        tap(&mut rt, "diagnose-loss-0");
        assert_eq!(rt.state.cursor_ms(), 47_187);
        assert_eq!(
            find(&rt, None, "loss-review-classification")
                .text
                .as_deref(),
            Some(language.choose("Trial tracking failed", "试跟踪失败"))
        );
        for (key, text) in [
            ("loss-review-prior-time", "47.040 s"),
            ("loss-review-prior-gap", "147 ms"),
            (
                "loss-review-prior-state",
                language.choose("Trial tracking", "试跟踪"),
            ),
            ("loss-review-prior-cn0", "15.6 dB-Hz"),
            ("loss-review-prior-doppler", "+425 Hz"),
            ("loss-review-prior-pll", "0.071"),
            ("loss-review-prior-dll", "+0.216 chip"),
        ] {
            let element = find(&rt, None, key);
            assert_eq!(element.text.as_deref(), Some(text));
            assert!(
                element.visible[2] > 0. && element.visible[3] > 0.,
                "{element:?}"
            );
        }
        assert!(rt.find("loss-review-before").is_none());
        assert!(rt.find("loss-review-recovery").is_none());
        assert!(find(&rt, None, "tracking-single-no-locked-data").visible[3] > 0.);
        assert!(find(&rt, None, "tracking-single-canvas").visible[3] > 65.);
        tap(&mut rt, "loss-review-previous-snapshot");
        assert_eq!(rt.state.cursor(), 0);
        assert_eq!(rt.state.cursor_ms(), 47_040);
        assert_eq!(
            find(&rt, None, "tracking-single-cn0-value").text.as_deref(),
            Some("—")
        );
        tap(&mut rt, "loss-review-compare");
        tap(&mut rt, "loss-compare-g31");
        tap(&mut rt, "analysis-pane-switcher/activate-right-pane");
        assert_eq!(rt.state.focus_prn, Some(31));
        assert_eq!(rt.state.cursor_ms(), 47_040);
        assert!(rt.find("tracking-single-no-locked-data").is_none());
    }
}

fn open_presets(rt: &mut Runtime<State>) {
    tap(rt, "commands");
    send(rt, Key::Text("Workspace presets".into()));
    tap(rt, "open-workspace-presets");
}

#[test]
fn research_edits_survive_reopen_and_presets_apply_without_seeking() {
    let path = archive::test_directory("research").join("rune-runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    let first = record(&db);
    let second = record(&db);
    let mut state = restart(&db);
    state.open_replay(first);
    state.open_single_tracking(31);
    state.select(41);
    state.open_other(Page::Observations, Some(16), false, None);
    let mut rt = runtime_state((540., 520.), state);
    tap(&mut rt, "timeline-annotations");
    tap(&mut rt, "research-add");
    send(&mut rt, Key::Text("检查 G16 的 PLL".into()));
    tap(&mut rt, "research-save");
    let note = rt.state.annotations()[0].clone();
    assert_eq!(
        (note.epoch, note.prn, note.text.as_str()),
        (41, Some(16), "检查 G16 的 PLL")
    );
    tap(&mut rt, &format!("annotation-edit-{}", note.id));
    send(&mut rt, Key::Command('a'));
    send(&mut rt, Key::Text("已复核 · checked".into()));
    tap(&mut rt, "research-save");
    tap(&mut rt, "research-close");
    open_presets(&mut rt);
    tap(&mut rt, "research-add");
    send(&mut rt, Key::Text("双星对照".into()));
    tap(&mut rt, "research-save");
    let preset = rt.state.research.presets[0].id;
    tap(&mut rt, &format!("preset-edit-{preset}"));
    send(&mut rt, Key::Command('a'));
    send(&mut rt, Key::Text("G31 与 G16".into()));
    tap(&mut rt, "research-save");
    tap(&mut rt, "research-add");
    send(&mut rt, Key::Text("Navigation review".into()));
    tap(&mut rt, "research-save");
    let updated = rt
        .state
        .research
        .presets
        .iter()
        .find(|saved| saved.id != preset)
        .unwrap()
        .id;
    tap(&mut rt, "view-navigation");
    rt.update(|s, _| s.configuration_open = false);
    frame(&mut rt);
    open_presets(&mut rt);
    tap(&mut rt, &format!("preset-update-{updated}"));
    rt.state.finish_session();
    drop(rt);

    let db = Archive::at(path).unwrap();
    let mut state = restart(&db);
    assert_eq!(state.annotations()[0].text, "已复核 · checked");
    state.open_replay(second);
    state.select(68);
    assert!(state.annotations().is_empty());
    let mut rt = runtime_state((1568., 900.), state);
    open_presets(&mut rt);
    assert!(
        rt.state
            .research
            .presets
            .iter()
            .any(|saved| saved.name == "G31 与 G16")
    );
    tap(&mut rt, &format!("preset-apply-{preset}"));
    assert_eq!(rt.state.completed_run_id(), Some(second));
    assert_eq!(rt.state.cursor(), 68);
    assert_eq!(rt.state.active_side(), Side::Right);
    assert_eq!(rt.state.analysis(Side::Left).focus_prn, Some(31));
    assert_eq!(rt.state.page, Page::Observations);
    assert!(rt.state.configuration_open);
    open_presets(&mut rt);
    tap(&mut rt, &format!("preset-apply-{updated}"));
    assert_eq!(rt.state.page, Page::Navigation);
    assert!(!rt.state.configuration_open);
    assert_eq!(rt.state.cursor(), 68);
    rt.update(move |s, _| s.open_replay(first));
    frame(&mut rt);
    tap(&mut rt, "timeline-annotations");
    tap(&mut rt, &format!("annotation-jump-{}", note.id));
    assert_eq!(rt.state.cursor(), 41);
    assert_eq!(rt.state.focus_prn, Some(16));
    tap(&mut rt, "timeline-annotations");
    tap(&mut rt, &format!("annotation-delete-{}", note.id));
    tap(&mut rt, "research-cancel-delete");
    assert_eq!(rt.state.annotations().len(), 1);
    tap(&mut rt, &format!("annotation-delete-{}", note.id));
    tap(&mut rt, "research-confirm-delete");
    assert!(db.annotations(first).unwrap().0.is_empty());
    assert_eq!(db.records().unwrap().len(), 2);
    open_presets(&mut rt);
    tap(&mut rt, &format!("preset-delete-{preset}"));
    assert_eq!(db.presets().unwrap().0.len(), 2);
    tap(&mut rt, "research-confirm-delete");
    assert_eq!(
        db.presets()
            .unwrap()
            .0
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        [updated]
    );
}

#[test]
fn damaged_research_rows_and_failed_writes_leave_other_entries_available() {
    let path = archive::test_directory("research-unavailable").join("rune-runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    let id = record(&db);
    let state = restart(&db);
    db.insert_preset("Readable", state.capture_preset())
        .unwrap();
    let native = rusqlite::Connection::open(path).unwrap();
    native
        .execute_batch(
            "INSERT INTO workspace_presets(name,layout) VALUES ('Damaged','{}');
        INSERT INTO run_annotations(run_id,epoch,sample,text) VALUES (1,9000,0,'Bad anchor');
        CREATE TRIGGER annotation_read_only BEFORE INSERT ON run_annotations
        BEGIN SELECT RAISE(ABORT, 'read-only fixture'); END;",
        )
        .unwrap();
    assert_eq!(id, 1);
    let mut rt = runtime_state((540., 520.), restart(&db));
    open_presets(&mut rt);
    assert_eq!(rt.state.research.presets.len(), 1);
    assert_eq!(
        rt.state.research.error,
        Some("Some workspace presets could not be read")
    );
    tap(&mut rt, "timeline-annotations");
    assert_eq!(
        rt.state.research.error,
        Some("Some saved annotations could not be read")
    );
    tap(&mut rt, "research-add");
    send(&mut rt, Key::Text("保留待重试".into()));
    tap(&mut rt, "research-save");
    assert_eq!(
        rt.state.research.error,
        Some("Could not save research changes")
    );
    assert_eq!(rt.state.research.text.text, "保留待重试");
    assert_eq!(db.annotations(id).unwrap().0.len(), 1);
    assert!(rt.state.annotations().is_empty());
}

fn assert_compact_switcher(rt: &Runtime<State>, active: Side, page: &str, close: &str) {
    let strip = find(rt, None, "analysis-pane-switcher").rect;
    assert_eq!(strip[3], 28.);
    let pane = find(rt, None, active.key()).rect;
    assert_eq!(pane[0], strip[0]);
    assert_eq!(pane[2], strip[2]);
    assert_eq!(pane[1], strip[1] + strip[3]);
    assert_eq!(find(rt, Some(active), page).rect[1], pane[1]);
    assert!(rt.find(active.other().key()).is_none());
    let elements = rt.elements();
    for key in [
        "activate-left-pane",
        "activate-right-pane",
        "pane-clear-prn",
        close,
    ] {
        let mut matches = elements.iter().filter(|el| el.key.as_deref() == Some(key));
        let el = matches.next().unwrap_or_else(|| panic!("missing {key}"));
        assert!(matches.next().is_none(), "duplicate {key}");
        assert!(el.path.ends_with(&format!("/analysis-pane-switcher/{key}")));
        let [x, y, w, h] = el.rect;
        assert!(x >= strip[0] && x + w <= strip[0] + strip[2]);
        assert!(y >= strip[1] && y + h <= strip[1] + strip[3]);
    }
}

#[test]
fn split_routes_pointer_commands_and_inspector_and_survives_resize() {
    for (language, palette, scheme) in [
        (
            preferences::Language::English,
            preferences::Palette::Graphite,
            preferences::Scheme::Dark,
        ),
        (
            preferences::Language::Chinese,
            preferences::Palette::ClassicBlue,
            preferences::Scheme::Light,
        ),
    ] {
        let mut rt = runtime(
            (1568., 900.),
            preferences::Preferences {
                language,
                palette,
                scheme,
                ..Default::default()
            },
        );
        tap(&mut rt, "view-tracking");
        tap(&mut rt, "tracking-prn-g31");
        tap(&mut rt, "tracking-single-toggle");
        send(&mut rt, Key::Command('\\'));
        assert_eq!(rt.state.active_side(), Side::Right);
        tap(&mut rt, "commands");
        send(&mut rt, Key::Text("G16 PLL".into()));
        send(&mut rt, Key::Enter);
        tap(&mut rt, "view-observations");
        tap(&mut rt, "next-epoch");
        assert_eq!(rt.state.cursor_ms(), 4100);
        assert_eq!(rt.state.analysis(Side::Left).focus_prn, Some(31));
        assert_eq!(rt.state.analysis(Side::Right).focus_prn, Some(16));
        assert_eq!(
            find(&rt, None, "inspector-prn").text.as_deref(),
            Some("G16")
        );
        let left = find(&rt, None, "analysis-left").rect;
        let right = find(&rt, None, "analysis-right").rect;
        assert!((left[2] - right[2]).abs() <= 1. && left[0] + left[2] <= right[0]);
        assert!(find(&rt, Some(Side::Left), "tracking-single-canvas").visible[3] > 0.);
        assert!(find(&rt, Some(Side::Right), "satellite-table").visible[3] > 0.);
        assert_eq!(
            rt.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some("time-ruler"))
                .count(),
            1
        );
        tap(&mut rt, "navigation-back");
        assert_eq!(rt.state.cursor_ms(), 4000);
        send(&mut rt, Key::Command(']'));
        assert_eq!(rt.state.cursor_ms(), 4100);
        tap(&mut rt, "activate-left-pane");
        assert_eq!(
            find(&rt, None, "inspector-prn").text.as_deref(),
            Some("G31")
        );

        rt.set_viewport((540., 520.), 1.);
        frame(&mut rt);
        assert_compact_switcher(&rt, Side::Left, "Tracking", "close-left-pane");
        tap(&mut rt, "analysis-pane-switcher/activate-right-pane");
        assert_compact_switcher(&rt, Side::Right, "Observations", "close-right-pane");
        assert_eq!(rt.state.focus_prn, Some(16));
        assert_eq!(rt.state.cursor_ms(), 4100);
        for key in [
            "split-analysis",
            "navigation-back",
            "navigation-forward",
            "analysis-pane-switcher",
        ] {
            let e = find(&rt, None, key);
            assert!(e.rect[0] >= 0. && e.rect[0] + e.rect[2] <= 541., "{e:?}");
        }
        tap(&mut rt, "analysis-pane-switcher/pane-clear-prn");
        assert_eq!(rt.state.focus_prn, None);
        assert_eq!(rt.state.analysis(Side::Left).focus_prn, Some(31));
        send(&mut rt, Key::Command('['));
        assert_eq!(rt.state.focus_prn, Some(16));
        tap(&mut rt, "analysis-pane-switcher/close-right-pane");
        assert!(!rt.state.split());
        assert_eq!(rt.state.focus_prn, Some(31));
        send(&mut rt, Key::Command('['));
        rt.set_viewport((1568., 900.), 1.);
        frame(&mut rt);
        assert!(rt.find("analysis-pane-switcher").is_none());
        assert_eq!(find(&rt, None, "analysis-left").rect, left);
        assert_eq!(find(&rt, None, "analysis-right").rect, right);
        tap(&mut rt, "close-right-pane");
        assert!(!rt.state.split());
        assert!(rt.state.diagnostics.single_tracking());
        assert_eq!(rt.state.focus_prn, Some(31));
        send(&mut rt, Key::Command('['));
        assert!(rt.state.split());
        assert_eq!(rt.state.active_side(), Side::Right);
    }
}

#[test]
fn context_menu_keeps_system_titlebar_clear_and_dismisses_in_app_regions() {
    let mut rt = runtime((540., 520.), Default::default());
    let mut chrome = rune::ChromeInsets::default();
    chrome.leading = rune::Chrome {
        traffic_lights: Some((16., 15.)),
        ..Default::default()
    }
    .titlebar_inset();
    chrome.height = workbench::TITLEBAR_HEIGHT;
    rt.set_chrome_insets(chrome);
    frame(&mut rt);
    let target = find(&rt, None, "view-position");
    right_click(&mut rt, &target, true);
    let title = find(&rt, None, "dismiss-context-menu-titlebar");
    assert_eq!(title.rect, [80., 0., 460., 44.]);
    assert_eq!(
        find(&rt, None, "dismiss-context-menu").rect,
        [0., 44., 540., 476.]
    );
    let [x, y, w, h] = find(&rt, None, "workbench-context-menu").rect;
    assert!(x >= 0. && x + w <= 540. && y >= 44. && y + h <= 520.);
    rt.pointer_down(23., 22.);
    rt.pointer_up(23., 22.);
    frame(&mut rt);
    assert!(rt.find("workbench-context-menu").is_some());
    tap_element(&mut rt, &title);
    assert!(rt.find("workbench-context-menu").is_none());

    right_click(&mut rt, &target, true);
    // An already open menu must move when the OS changes the titlebar insets.
    chrome.top = 96.;
    chrome.leading = 0.;
    chrome.trailing = 93.;
    rt.set_chrome_insets(chrome);
    frame(&mut rt);
    let title = find(&rt, None, "dismiss-context-menu-titlebar");
    assert_eq!(title.rect, [0., 96., 443., 44.]);
    assert_eq!(find(&rt, None, "dismiss-context-menu").rect[1], 140.);
    assert!(find(&rt, None, "workbench-context-menu").rect[1] >= 140.);
    tap(&mut rt, "dismiss-context-menu");
    assert!(rt.find("workbench-context-menu").is_none());
}

#[test]
fn context_menu_accepts_secondary_clicks_keyboard_and_outside_dismissal() {
    let mut rt = runtime((540., 520.), Default::default());
    let target = find(&rt, None, "view-position");
    right_click(&mut rt, &target, true);
    let menu = find(&rt, None, "workbench-context-menu");
    assert_eq!(menu.role, "menu");
    assert!(menu.rect[0] + menu.rect[2] <= 540. && menu.rect[1] + menu.rect[3] <= 520.);
    send(&mut rt, Key::Escape);
    assert!(rt.find("workbench-context-menu").is_none());
    assert_eq!(rt.state.page, Page::Overview);
    right_click(&mut rt, &target, false);
    tap(&mut rt, "dismiss-context-menu");
    assert!(rt.find("workbench-context-menu").is_none());
    tap(&mut rt, "view-observations");
    let sat = find(&rt, None, "sat-g16");
    right_click(&mut rt, &sat, false);
    tap(&mut rt, "context-other-pane");
    assert!(rt.state.diagnostics.single_tracking());
    assert_eq!(rt.state.focus_prn, Some(16));
    assert_eq!(rt.state.analysis(Side::Left).page, Page::Observations);

    tap(&mut rt, "events");
    let event = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.visible[3] > 4.
                && e.key.as_deref().is_some_and(|k| {
                    k.strip_prefix("event-")
                        .is_some_and(|suffix| suffix.parse::<usize>().is_ok())
                })
        })
        .expect("visible event");
    right_click(&mut rt, &event, false);
    assert_eq!(
        find(&rt, None, "context-primary").label.as_deref(),
        Some("Jump to snapshot")
    );
    tap(&mut rt, "context-primary");
    assert!(!rt.state.transport.event_log);
    send(&mut rt, Key::Command('['));
    assert!(rt.state.transport.event_log);
}

#[test]
fn duplicate_tracking_pages_keep_marker_input_and_satellite_focus_local() {
    let mut rt = runtime((1568., 900.), Default::default());
    tap(&mut rt, "view-tracking");
    tap(&mut rt, "tracking-prn-g31");
    let tracking = find(&rt, None, "view-tracking");
    right_click(&mut rt, &tracking, false);
    send(&mut rt, Key::Down);
    send(&mut rt, Key::Enter);
    assert_eq!(rt.state.active_side(), Side::Right);

    let mark = find(&rt, Some(Side::Right), "tracking-history-mark-a");
    tap_element(&mut rt, &mark);
    assert_eq!(rt.presented_focus_key(), Some("right-tracking-history"));
    send(&mut rt, Key::Enter);
    find(&rt, Some(Side::Right), "tracking-history-measure-a-value");
    assert!(!rt.elements().iter().any(|element| {
        element.path.contains("/analysis-left/")
            && element.key.as_deref() == Some("tracking-history-measure-a-value")
    }));

    let satellite = find(&rt, Some(Side::Left), "tracking-prn-g16");
    tap_element(&mut rt, &satellite);
    assert_eq!(rt.state.active_side(), Side::Left);
    assert_eq!(rt.state.focus_prn, Some(16));
    assert_eq!(rt.state.analysis(Side::Right).focus_prn, Some(31));
    assert_eq!(rt.state.cursor_ms(), 4000);
}

#[test]
fn history_deduplicates_branches_ignores_playback_and_commits_a_drag_once() {
    let mut rt = runtime((1568., 900.), Default::default());
    tap(&mut rt, "view-position");
    tap(&mut rt, "view-position");
    assert_eq!(rt.state.workspace.back.len(), 1);
    let initial = rt.state.cursor();
    let [x, y, w, h] = find(&rt, None, "timeline-scrub").rect;
    rt.pointer_down(x + w * 0.2, y + h / 2.);
    for fraction in [0.3, 0.5, 0.6] {
        rt.pointer_move(x + w * fraction, y + h / 2.);
        frame(&mut rt);
        assert_eq!(rt.state.workspace.back.len(), 1);
    }
    rt.pointer_up(x + w * 0.6, y + h / 2.);
    frame(&mut rt);
    assert_ne!(rt.state.cursor(), initial);
    assert_eq!(rt.state.workspace.back.len(), 2);
    send(&mut rt, Key::Command('['));
    assert_eq!(rt.state.cursor(), initial);
    tap(&mut rt, "commands");
    send(&mut rt, Key::Command('['));
    assert!(rt.state.shortcuts && rt.state.can_navigate(true));
    send(&mut rt, Key::Text("8.1".into()));
    send(&mut rt, Key::Enter);
    assert_eq!(rt.state.cursor_ms(), 8100);
    assert!(!rt.state.can_navigate(true));
    let back = rt.state.workspace.back.clone();
    rt.update(|s, tx| {
        s.play();
        actions::poll(s, 0., tx);
        actions::poll(s, 1., tx);
    });
    assert_eq!(rt.state.cursor_ms(), 9100);
    assert_eq!(rt.state.workspace.back, back);
    rt.update(|s, _| {
        for epoch in 0..100 {
            s.select(epoch);
        }
    });
    assert_eq!(rt.state.workspace.back.len(), HISTORY_LIMIT);
}

fn record(db: &Archive) -> i64 {
    let run = demo::run();
    let mut record = Record {
        id: 0,
        source: Source::Demo,
        settings: demo::settings(),
        outcome: Outcome::Complete,
        started_at: 0,
        samples: run.samples,
        scans: run.scans,
        detected: run.detection.is_some(),
        message: None,
    };
    db.save(&mut record, Some(&run)).unwrap();
    record.id
}

fn restart(db: &Archive) -> State {
    let mut state = State {
        archive: Some(db.clone()),
        ui: preferences::Preferences::load(Some(db)),
        ..State::default()
    };
    state.refresh_archive();
    state.restore_session();
    state
}

fn run_headless(path: &Path, events: &str, tree_name: &str, extra: &[&str]) -> serde_json::Value {
    let dir = path.parent().unwrap();
    let script = dir.join(format!("{tree_name}.script.json"));
    let tree = dir.join(format!("{tree_name}.tree.json"));
    std::fs::write(&script, events).unwrap();
    let db = Archive::at(path.to_owned()).unwrap();
    workbench_app(Some(db))
        .args(
            [
                "--tree",
                tree.to_str().unwrap(),
                "--script",
                script.to_str().unwrap(),
                "--at",
                "2.4",
                "--scale",
                "1",
                "--settle",
            ]
            .into_iter()
            .chain(extra.iter().copied())
            .map(str::to_owned),
        )
        .try_run()
        .unwrap();
    serde_json::from_slice(&std::fs::read(tree).unwrap()).unwrap()
}

#[test]
fn headless_close_and_restart_restore_the_completed_workspace() {
    let path = archive::test_directory("workspace-headless").join("rune-runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    db.remember("interface", r#"{"startup_animation":false}"#)
        .unwrap();
    let older = record(&db);
    let newer = record(&db);
    // Open the older run and leave the cursor advancing until the close callback.
    let script = format!(
        r#"[
        {{"t":0.12,"type":"tap","key":"record-{older}"}},
        {{"t":0.30,"type":"tap","key":"view-tracking"}},
        {{"t":0.48,"type":"tap","key":"tracking-prn-g31"}},
        {{"t":0.66,"type":"tap","key":"tracking-single-toggle"}},
        {{"t":0.84,"type":"tap","key":"split-analysis"}},
        {{"t":1.12,"type":"tap","key":"sat-g16"}},
        {{"t":1.35,"type":"tap","key":"play"}},
        {{"t":2.10,"close_request":true}}
    ]"#
    );
    run_headless(&path, &script, "before-close", &[]);
    let saved: Session =
        serde_json::from_str(&db.preference(PREFERENCE).unwrap().unwrap()).unwrap();
    assert_eq!(saved.run_id, older);
    assert!(saved.location.cursor > 40);
    assert_eq!(saved.location.active, Side::Right);
    assert_eq!(
        saved.location.left,
        View {
            page: Page::Tracking,
            prn: Some(31),
            single_tracking: true,
            loss: None,
        }
    );
    assert_eq!(saved.location.right.unwrap().prn, Some(16));

    let after = run_headless(&path, "[]", "after-reopen", &[]);
    let elements = after["elements"].as_array().unwrap();
    let by_key = |id| elements.iter().find(|el| el["key"] == id).unwrap();
    assert_eq!(by_key("tracking-single-prn-value")["text"], "G31");
    assert_eq!(by_key("inspector-prn")["text"], "G16");
    assert_eq!(by_key("play")["label"], "Play replay");
    assert_eq!(
        by_key("cursor-time")["text"],
        format!("T + {:.3} s", saved.location.cursor as f64 / 10.)
    );
    assert_eq!(db.records().unwrap().len(), 2);

    #[cfg(target_os = "macos")]
    {
        let snap = path.with_file_name("chrome-menu.png");
        let open = run_headless(
            &path,
            r#"[{"t":0.3,"type":"secondary-click","key":"view-position"}]"#,
            "chrome-menu",
            &[
                "--size",
                "540x520",
                "--chrome",
                "--snap",
                snap.to_str().unwrap(),
            ],
        );
        let elements = open["elements"].as_array().unwrap();
        let rect = |key: &str| {
            serde_json::from_value::<[f32; 4]>(
                elements.iter().find(|el| el["key"] == key).unwrap()["rect"].clone(),
            )
            .unwrap()
        };
        assert_eq!(rect("dismiss-context-menu-titlebar"), [80., 0., 460., 44.]);
        assert_eq!(rect("dismiss-context-menu"), [0., 44., 540., 476.]);
        assert!(rect("workbench-context-menu")[1] >= 44.);
    }

    db.remember(
        PREFERENCE,
        &serde_json::to_string(&Session {
            run_id: newer + 100,
            ..saved
        })
        .unwrap(),
    )
    .unwrap();
    let fallback = restart(&db);
    assert_eq!(fallback.history().unwrap().entry.id, newer);
    assert_eq!(fallback.cursor_ms(), 4000);
    assert!(!fallback.split() && !fallback.transport.playing);
    db.remember(PREFERENCE, "{\"version\":99}").unwrap();
    assert_eq!(restart(&db).history().unwrap().entry.id, newer);
    let mut switched = restart(&db);
    switched.select(2);
    switched.toggle_split();
    assert!(switched.can_navigate(false));
    switched.open_replay(older);
    assert!(!switched.can_navigate(false) && !switched.can_navigate(true));
    assert!(!switched.split());
    db.remember("interface", r#"{"restore_run":false}"#)
        .unwrap();
    assert!(restart(&db).preview);
}

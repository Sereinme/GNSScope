use crate::preferences::{Language, Scheme, Section, SettingsWindow};
use crate::{Page, State, workbench};
use rune::{Env, Key, KeyEvent, Runtime};

fn send<S: 'static>(rt: &mut Runtime<S>, key: Key) {
    let event = KeyEvent {
        key,
        mods: Default::default(),
    };
    rt.key(event.clone());
    rt.key_up(event);
    rt.frame(0.25);
}

fn focus<S: 'static>(rt: &mut Runtime<S>, key: &'static str) {
    rt.update(move |_, tx| tx.focus(key, true));
    rt.frame(0.25);
    assert_eq!(rt.presented_focus_key(), Some(key));
}

#[test]
fn page_tab_stop_and_keyboard_selection_preserve_satellite_and_epoch() {
    for (size, language, scheme, scale, reduced) in [
        ((540., 520.), Language::Chinese, Scheme::Light, 2., true),
        ((1568., 900.), Language::English, Scheme::Dark, 1., false),
    ] {
        let mut s = State::default();
        s.ui.language = language;
        s.ui.scheme = scheme;
        s.show_example();
        s.set_focus_prn(Some(16));
        s.choose_page(Page::Tracking);
        let cursor = s.cursor();
        let mut rt = Runtime::new(s, workbench::view, size, Env::new(true, scale));
        rt.set_full_keyboard_access(true);
        rt.set_system_reduced_motion(reduced);
        rt.on_key = Some(crate::actions::on_key);
        rt.frame(0.25);
        focus(&mut rt, "view-tracking");
        send(&mut rt, Key::End);
        assert_eq!(rt.presented_focus_key(), Some("view-compare"));
        assert_eq!(rt.state.page, Page::Tracking);
        send(&mut rt, Key::Tab);
        assert!(
            !Page::ALL
                .iter()
                .any(|(_, k, _)| rt.presented_focus_key() == Some(*k))
        );
        let back = KeyEvent {
            key: Key::Tab,
            mods: rune::Mods {
                shift: true,
                ..Default::default()
            },
        };
        rt.key(back.clone());
        rt.key_up(back);
        rt.frame(0.25);
        assert_eq!(rt.presented_focus_key(), Some("view-tracking"));
        for (i, (page, key, _)) in Page::ALL.into_iter().enumerate() {
            let before = rt.state.page;
            send(&mut rt, if i == 0 { Key::Home } else { Key::Right });
            assert_eq!(rt.presented_focus_key(), Some(key));
            assert_eq!(rt.state.page, before);
            send(
                &mut rt,
                if i % 2 == 0 {
                    Key::Enter
                } else {
                    Key::Text(" ".into())
                },
            );
            assert_eq!(rt.state.page, page);
            assert_eq!(rt.presented_focus_key(), Some(key));
            assert_eq!(rt.state.focus_prn, Some(16));
            assert_eq!(rt.state.cursor(), cursor);
            assert!(!rt.state.transport.playing);
            assert_eq!(rect(&rt, &format!("{key}-selection")), rect(&rt, key));
        }
        send(&mut rt, Key::Command('3'));
        assert_eq!(rt.state.page, Page::Acquisition);
        assert!(rt.accessibility_action("view-overview", rune::accesskit::Action::Click, None));
        rt.frame(0.25);
        assert_eq!(rt.state.page, Page::Overview);
        assert_eq!(rt.state.cursor(), cursor);
    }
}

#[test]
fn table_paging_keeps_whole_columns_and_the_shared_replay_position() {
    for (page, table, next, previous) in [
        (
            Page::Navigation,
            "navigation-table",
            "navigation-table-next",
            "navigation-table-prev",
        ),
        (
            Page::Tracking,
            "tracking-table",
            "tracking-table-next",
            "tracking-table-prev",
        ),
        (
            Page::Compare,
            "compare-table",
            "compare-table-next",
            "compare-table-prev",
        ),
        (
            Page::Observations,
            "satellite-table",
            "satellite-table-next",
            "satellite-table-prev",
        ),
    ] {
        for (width, language) in [
            (540., Language::English),
            (1080., Language::Chinese),
            (1081., Language::English),
            (1500., Language::English),
        ] {
            let mut s = State {
                width,
                ..State::default()
            };
            s.ui.language = language;
            s.show_example();
            s.set_focus_prn(Some(16));
            s.choose_page(page);
            if width == 1500. {
                // Exactly 1000 pt remain for two panes with both default docks.
                s.open_other(Page::Signal, Some(31), false, None);
                s.activate_side(crate::workspace::Side::Left);
            }
            let cursor = s.cursor();
            let mut rt = Runtime::new(s, workbench::view, (width, 700.), Env::new(true, 1.5));
            rt.set_system_reduced_motion(true);
            rt.set_full_keyboard_access(true);
            rt.on_key = Some(crate::actions::on_key);
            rt.frame(0.25);
            rt.settle_all();
            rt.frame(0.25);
            let check = |rt: &Runtime<State>, last: bool| {
                let elements = rt.elements();
                for (key, enabled) in [(previous, last), (next, !last)] {
                    let button = elements
                        .iter()
                        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                        .unwrap();
                    assert_eq!(button.focusable, enabled, "{key} at {width}");
                    assert_eq!(button.inert, !enabled, "{key} at {width}");
                }
                let [x, _, w, _] = rect(rt, &format!("{table}-scroll"));
                let [start, _, full, _] = rect(rt, table);
                assert!(full > w, "{table} at {width}");
                let edge = if last {
                    start + full - x - w
                } else {
                    start - x
                };
                assert!(
                    edge.abs() < 0.5,
                    "{table} at {width}, last {last}, edge {edge}"
                );
                if width == 1500. {
                    assert!((w - 475.5).abs() < 0.5, "{table} viewport {w}");
                }
                let mut visible = std::collections::HashSet::new();
                for e in elements.iter().filter(|e| {
                    !e.exiting && e.text.is_some() && e.path.split('/').any(|part| part == table)
                }) {
                    let [left, _, size, _] = e.rect;
                    let right = left + size;
                    if right > x + 0.5 && left < x + w - 0.5 {
                        assert!(
                            left >= x - 0.5 && right <= x + w + 0.5,
                            "{table} at {width}, {:?} crosses a column boundary",
                            e.text
                        );
                        visible.insert(e.path.clone());
                    }
                }
                assert!(visible.len() > 3);
                assert_eq!(rt.state.cursor(), cursor);
                assert_eq!(rt.state.focus_prn, Some(16));
                assert!(!rt.state.transport.playing);
                visible
            };
            let first = check(&rt, false);
            for (key, press, last) in [
                (next, Key::Enter, true),
                (previous, Key::Text(" ".into()), false),
            ] {
                focus(&mut rt, key);
                send(&mut rt, press);
                rt.settle_all();
                rt.frame(0.25);
                let visible = check(&rt, last);
                if last {
                    for e in rt.elements().into_iter().filter(|e| {
                        !e.exiting
                            && e.text.is_some()
                            && e.path.split('/').any(|part| part == table)
                    }) {
                        assert!(
                            first.contains(&e.path) || visible.contains(&e.path),
                            "{table} at {width} skipped {:?}",
                            e.text
                        );
                    }
                } else {
                    assert_eq!(visible, first);
                }
                assert_eq!(
                    rt.presented_focus_key(),
                    Some(if last { previous } else { next })
                );
            }
        }
    }
}

#[test]
fn draft_radio_navigation_waits_for_confirmation_before_editing() {
    use crate::config::Signal;
    let mut s = State::default();
    s.open_draft();
    let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
    rt.on_key = Some(crate::actions::on_key);
    rt.set_full_keyboard_access(true);
    rt.frame(0.25);
    focus(&mut rt, "signal-l1ca");
    for (key, target) in [
        (Key::End, "signal-b1i"),
        (Key::Left, "signal-l5"),
        (Key::Up, "signal-l2c"),
    ] {
        send(&mut rt, key);
        assert_eq!(rt.presented_focus_key(), Some(target));
        assert_eq!(rt.state.draft.options.signal, Signal::L1);
    }
    send(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.draft.options.signal, Signal::L2c);
    focus(&mut rt, "l2c-positioning");
    send(&mut rt, Key::Down);
    assert_eq!(rt.state.draft.options.signal, Signal::L2c);
    send(&mut rt, Key::Enter);
    assert_eq!(rt.state.draft.options.signal, Signal::Cm);
    assert!(!rt.state.transport.playing);
    assert!(rt.find("signal-l2c-selection").is_some());
    assert!(rt.find("l2c-cm-diagnostic-selection").is_some());
}

#[test]
fn chart_toolbars_and_axis_text_editing_do_not_move_replay() {
    let mut s = State::default();
    s.show_example();
    s.choose_page(Page::Tracking);
    let cursor = s.cursor();
    let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
    rt.on_key = Some(crate::actions::on_key);
    rt.set_full_keyboard_access(true);
    rt.frame(0.25);
    focus(&mut rt, "tracking-history-box-zoom");
    send(&mut rt, Key::Right);
    assert_eq!(rt.presented_focus_key(), Some("tracking-history-axis"));
    assert!(rt.find("tracking-history-y-min").is_none());
    send(&mut rt, Key::Text(" ".into()));
    focus(&mut rt, "tracking-history-y-min");
    for key in [
        Key::Command('a'),
        Key::Text("25".into()),
        Key::Home,
        Key::Right,
        Key::Text(".".into()),
        Key::End,
        Key::Left,
    ] {
        send(&mut rt, key);
    }
    let text = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("tracking-history-y-min"))
        .unwrap();
    assert_eq!(text.text.as_deref(), Some("2.5"));
    focus(&mut rt, "tracking-history-mark-a");
    send(&mut rt, Key::End);
    assert_eq!(rt.presented_focus_key(), Some("tracking-history-mark-b"));
    send(&mut rt, Key::Enter);
    assert_eq!(rt.presented_focus_key(), Some("tracking-history"));
    send(&mut rt, Key::Enter);
    assert!(rt.find("tracking-history-measure-b-value").is_some());
    assert_eq!(rt.state.cursor(), cursor);
    assert!(!rt.state.transport.playing);
}

#[test]
fn settings_rail_switches_immediately_but_appearance_waits_for_confirmation() {
    use crate::preferences::Accent;
    let mut rt = Runtime::new(
        SettingsWindow::new(),
        workbench::preferences_view::view,
        (490., 400.),
        Env::new(true, 2.),
    );
    rt.set_full_keyboard_access(true);
    rt.frame(0.25);
    focus(&mut rt, "settings-general");
    send(&mut rt, Key::Down);
    assert_eq!(rt.state.section, Section::Appearance);
    send(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("scheme-dark"));
    send(&mut rt, Key::Left);
    assert_eq!(rt.presented_focus_key(), Some("scheme-light"));
    assert_eq!(rt.state.prefs.scheme, Scheme::Dark);
    send(&mut rt, Key::Enter);
    assert_eq!(rt.state.prefs.scheme, Scheme::Light);
    send(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("palette-graphite"));
    send(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("accent-teal"));
    send(&mut rt, Key::End);
    assert_eq!(rt.state.prefs.accent, Accent::Teal);
    send(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.prefs.accent, Accent::Rose);
}

fn press<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.);
}

fn rect<S: 'static>(rt: &Runtime<S>, key: &str) -> [f32; 4] {
    let (bounds, opacity) = rt.presented(key).unwrap_or_else(|| panic!("missing {key}"));
    assert_eq!(opacity, 1., "{key}");
    bounds
}

fn assert_near(actual: [f32; 4], expected: [f32; 4]) {
    for (a, b) in actual.into_iter().zip(expected) {
        assert!((a - b).abs() < 0.6, "{actual:?} vs {expected:?}");
    }
}

#[test]
fn page_selection_retargets_from_the_drawn_frame_without_moving_the_buttons() {
    for (size, language, scheme) in [
        ((540., 520.), Language::Chinese, Scheme::Light),
        ((1568., 900.), Language::English, Scheme::Dark),
    ] {
        let mut s = State::default();
        s.ui.language = language;
        s.ui.scheme = scheme;
        s.show_example();
        let mut rt = Runtime::new(s, workbench::view, size, Env::new(true, 2.));
        rt.frame(0.);
        let buttons = |rt: &Runtime<State>| Page::ALL.map(|(_, key, _)| rect(rt, key));
        let fixed = buttons(&rt);
        let origin = rect(&rt, "view-overview-selection");
        assert_eq!(origin, fixed[0]);
        let cursor = rt.state.cursor();
        let mut drawn = origin;
        for (page, key, _) in [Page::ALL[7], Page::ALL[0], Page::ALL[5], Page::ALL[1]] {
            let indicator = format!("{key}-selection");
            let target = rect(&rt, key);
            press(&mut rt, key);
            assert_eq!(rt.state.page, page);
            assert_near(rect(&rt, &indicator), drawn);
            assert_eq!(
                Page::ALL
                    .iter()
                    .filter(|(_, k, _)| rt.presented(&format!("{k}-selection")).is_some())
                    .count(),
                1
            );
            for _ in 0..4 {
                let previous = (target[0] - drawn[0]).abs();
                rt.frame(1. / 60.);
                drawn = rect(&rt, &indicator);
                let remaining = (target[0] - drawn[0]).abs();
                assert!(
                    remaining > 0. && remaining < previous,
                    "{key} {previous} -> {remaining}"
                );
                assert_eq!(fixed, buttons(&rt));
            }
        }
        rt.frame(0.25);
        assert_eq!(rt.state.cursor(), cursor);
        for key in ["view-iq", "next-epoch"] {
            press(&mut rt, key);
            assert!(rt.matched_handovers().is_empty());
            assert_eq!(rect(&rt, "view-iq-selection"), fixed[1]);
        }
    }
}

#[test]
fn variable_width_choices_slide_even_inside_instant_layouts() {
    for reduced in [false, true] {
        let mut s = State::default();
        s.show_example();
        s.choose_page(Page::Acquisition);
        let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.);
        for (left, right) in [
            ("acquisition-view-2d", "acquisition-view-overview"),
            ("inspector-tab", "configuration-tab"),
        ] {
            let start = rect(&rt, left);
            let end = rect(&rt, right);
            let key = format!("{right}-selection");
            press(&mut rt, right);
            assert_near(rect(&rt, &key), if reduced { end } else { start });
            rt.frame(0.06);
            let mid = rect(&rt, &key);
            if reduced {
                assert_eq!(mid, end);
            } else {
                for axis in [0, 2] {
                    assert!(
                        start[axis] < mid[axis] && mid[axis] < end[axis],
                        "{start:?} {mid:?} {end:?}"
                    );
                }
            }
            rt.frame(0.25);
            assert_eq!(rect(&rt, &key), end);
        }
    }
}

#[test]
fn draft_switch_moves_inside_its_track_without_resizing_the_form() {
    let mut s = State::default();
    s.open_draft();
    let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
    rt.frame(0.);
    rt.update(|_, tx| tx.scroll_to_instant("draft-scroll", 0., 2000.));
    rt.frame(0.25);
    let key = "config-parallel-tracking";
    let thumb = "parallel-tracking-thumb";
    let fixed = |rt: &Runtime<State>| {
        [key, "parallel-tracking-track", "start-analysis"].map(|k| rect(rt, k))
    };
    let layout = fixed(&rt);
    let enabled = rt.state.draft.options.parallel_tracking;
    let start = rect(&rt, thumb);
    press(&mut rt, key);
    assert_ne!(rt.state.draft.options.parallel_tracking, enabled);
    assert_eq!(rect(&rt, thumb), start);
    let mut moved = 0.;
    for _ in 0..7 {
        rt.frame(1. / 60.);
        let distance = (rect(&rt, thumb)[0] - start[0]).abs();
        assert!(moved < distance && distance < 14.);
        moved = distance;
        assert_eq!(fixed(&rt), layout);
    }
    rt.frame(0.1);
    assert_eq!((rect(&rt, thumb)[0] - start[0]).abs(), 14.);
}

#[test]
fn settings_switch_reverses_and_keyboard_navigation_keeps_one_visible_indicator() {
    for reduced in [false, true] {
        let mut settings = SettingsWindow::new();
        settings.section = Section::General;
        settings.prefs.restore_run = true;
        let mut rt = Runtime::new(
            settings,
            workbench::preferences_view::view,
            (744., 488.),
            Env::default(),
        );
        rt.set_full_keyboard_access(true);
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.);
        let thumb = "pref-restore-thumb";
        let start = rect(&rt, thumb);
        let track = rect(&rt, "pref-restore-track");
        assert_eq!(start[0], track[0] + 17.);
        press(&mut rt, "pref-restore");
        assert!(!rt.state.prefs.restore_run);
        rt.frame(0.05);
        let mid = rect(&rt, thumb);
        assert_eq!(mid[1..], start[1..]);
        if reduced {
            assert_eq!(mid[0], track[0] + 3.);
        } else {
            assert!(track[0] + 3. < mid[0] && mid[0] < start[0]);
        }
        press(&mut rt, "pref-restore");
        assert!(rt.state.prefs.restore_run);
        assert_near(rect(&rt, thumb), if reduced { start } else { mid });
        rt.update(|_, tx| tx.focus("settings-general", true));
        rt.frame(0.25);
        assert_eq!(rect(&rt, thumb), start);
        assert_eq!(rect(&rt, "pref-restore-track"), track);
        let origin = rect(&rt, "settings-general");
        let end = rect(&rt, "settings-about");
        rt.key(KeyEvent {
            key: Key::End,
            mods: Default::default(),
        });
        rt.frame(0.);
        assert_eq!(rt.state.section, Section::About);
        assert_eq!(rt.presented_focus_key(), Some("settings-about"));
        assert_near(
            rect(&rt, "settings-about-selection"),
            if reduced { end } else { origin },
        );
        rt.frame(0.07);
        let y = rect(&rt, "settings-about-selection")[1];
        assert!(if reduced {
            y == end[1]
        } else {
            origin[1] < y && y < end[1]
        });
        rt.frame(0.2);
        assert_eq!(rect(&rt, "settings-about-selection"), end);
    }
}

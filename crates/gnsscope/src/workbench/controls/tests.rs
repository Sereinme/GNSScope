use crate::preferences::{Language, Scheme, Section, SettingsWindow};
use crate::{Page, State, workbench};
use rune::{Env, Key, KeyEvent, Runtime};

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

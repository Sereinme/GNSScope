use super::*;
use crate::Replay;
use crate::archive::{Outcome, Record};
use rune::{Env, Key, KeyEvent, Mods, Runtime, runtime::ElementInfo};

fn history(language: Language) -> State {
    let mut state = State::default();
    state.show_example();
    state.ui.language = language;
    let settings = state.shown_settings();
    let mut run = state.run.take().unwrap();
    let mut end = run.epochs.last().unwrap().clone();
    end.start_sample = settings.samples_per_ms() * 46_999;
    end.telemetry.events.clear();
    run.epochs.push(end);
    state.selection = Selection::History(Box::new(Replay {
        entry: Record {
            id: 73,
            source: Source::Demo,
            settings,
            outcome: Outcome::Complete,
            started_at: 0,
            samples: run.samples,
            scans: run.scans,
            detected: run.detection.is_some(),
            message: None,
        },
        data: Some(run),
        cursor: state.selected,
    }));
    state
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..45 {
        if !rt.frame(1. / 60.) {
            break;
        }
    }
}

fn press_key(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn type_command(rt: &mut Runtime<State>, value: &str) {
    rt.update(|s, tx| {
        assert!(crate::actions::on_key(
            s,
            &KeyEvent {
                key: Key::Command('k'),
                mods: Mods::default()
            },
            tx
        ));
    });
    settle(rt);
    assert_eq!(rt.presented_focus_key(), Some("command-query"));
    press_key(rt, Key::Text(value.into()));
}

fn jump(rt: &mut Runtime<State>, value: &str) {
    type_command(rt, value);
    let row = element(rt, "command-jump");
    assert_eq!(row.role, "button");
    assert!(row.visible[2] > 0. && row.visible[3] >= row.rect[3] - 0.5);
    press_key(rt, Key::Enter);
    assert!(!rt.state.shortcuts, "{value}");
}

#[test]
fn quick_commands_submit_on_the_current_history_in_a_compact_workbench() {
    let mut rt = Runtime::new(
        history(Language::Chinese),
        crate::workbench::view,
        (540., 520.),
        Env::default(),
    );
    settle(&mut rt);
    let help = element(&rt, "nav-config").help.unwrap();
    assert!(help.contains("检查器") && help.contains("配置") && help.contains(&command_key('I')));

    jump(&mut rt, "G31");
    assert!(rt.state.page == Page::Tracking);
    assert_eq!(rt.state.focus_prn, Some(31));
    jump(&mut rt, "g16");
    assert_eq!(rt.state.focus_prn, Some(16));
    for (query, prn, metric) in [
        ("G31 PLL", 31, 2),
        ("G16 DLL", 16, 3),
        ("G31 C/N0", 31, 0),
        ("G31 Doppler", 31, 1),
    ] {
        jump(&mut rt, query);
        assert!(rt.state.page == Page::Tracking);
        assert_eq!(rt.state.focus_prn, Some(prn));
        let active = element(&rt, &format!("tracking-metric-{metric}"));
        assert_eq!(
            active.fill,
            selection_fill(theme(rt.state.ui, false), true),
            "{query}"
        );
    }
    for query in ["46.999", "46.999 s"] {
        jump(&mut rt, query);
        assert_eq!(rt.state.cursor_ms(), 46_999);
    }
    jump(&mut rt, "PDOP");
    assert!(rt.state.page == Page::Position);
    assert_eq!(rt.state.cursor_ms(), 46_999);
    for query in ["loss", "失锁"] {
        jump(&mut rt, query);
        assert_eq!(rt.state.cursor_ms(), 5200);
        assert_eq!(rt.state.focus_prn, Some(16));
        assert!(rt.state.transport.event_log);
        assert_eq!(rt.state.transport.events.kind.as_deref(), Some("LOSS"));
        assert!(rt.find("event-list").is_some());
    }
    for (query, ms, filter) in [
        ("confirmed loss of lock", 5200, "confirmed-loss"),
        ("lock-restored", 6400, "lock-restored"),
    ] {
        jump(&mut rt, query);
        assert_eq!(rt.state.cursor_ms(), ms);
        assert_eq!(rt.state.transport.events.kind.as_deref(), Some(filter));
        assert_eq!(rt.state.focus_prn, Some(16));
    }
    assert_eq!(rt.state.history().unwrap().entry.id, 73);
}

#[test]
fn invalid_or_unavailable_targets_keep_the_palette_and_cursor() {
    for (value, expected) in [
        ("G33", "G01 to G32"),
        ("G31 unknown", "Use C/N0"),
        ("G01", "No matching confirmed tracking data"),
        ("-1 s", "nonnegative"),
        ("99s", "outside this run"),
        ("loss", "No recorded LOSS"),
        ("confirmed-loss", "No matching events"),
    ] {
        let mut state = history(Language::English);
        let Selection::History(replay) = &mut state.selection else {
            unreachable!()
        };
        for epoch in &mut replay.data.as_mut().unwrap().epochs {
            for event in &mut epoch.telemetry.events {
                if event_kind(event) == "LOSS" {
                    *event = "TRK G16 weak".into();
                }
            }
        }
        replay.data.as_mut().unwrap().epochs[0]
            .telemetry
            .events
            .push("FIX lost".into());
        let from = state.cursor_ms();
        let mut rt = Runtime::new(state, crate::workbench::view, (540., 520.), Env::default());
        settle(&mut rt);
        type_command(&mut rt, value);
        press_key(&mut rt, Key::Enter);
        let feedback = element(&rt, "command-feedback");
        assert!(
            feedback
                .text
                .as_deref()
                .is_some_and(|text| text.contains(expected)),
            "{value}: {feedback:?}"
        );
        assert!(feedback.visible[3] >= feedback.rect[3] - 0.5);
        assert!(rt.state.shortcuts && !rt.state.transport.event_log);
        assert_eq!(rt.presented_focus_key(), Some("command-query"));
        assert_eq!(rt.state.cursor_ms(), from);
        assert!(rt.state.focus_prn.is_none());
    }
}

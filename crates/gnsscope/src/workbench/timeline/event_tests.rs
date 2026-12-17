use super::*;
use crate::{preferences::Language, receiver::Epoch, telemetry::Telemetry};
use rune::{Env, Key, KeyEvent, Mods, Runtime, WheelEvent, runtime::ElementInfo};

const FIX_EPOCH: usize = 46;
const FIX_MS: usize = 46_999;
const FIRST_FIX_ROW: usize = FIX_EPOCH * 11;
const FIX_ROW: usize = FIRST_FIX_ROW + 10;
const NEXT_ROW: usize = FIX_ROW + 1;
const LAST_EPOCH: usize = 96;
const FIRST_LAST_ROW: usize = LAST_EPOCH * 11;

fn workbench(language: Language, size: (f32, f32)) -> Runtime<State> {
    let mut state = State::default();
    state.ui.language = language;
    state.show_example();
    let samples_per_ms = state.shown_settings().samples_per_ms();
    let run = state.run.as_mut().unwrap();
    run.detection = None;
    run.epochs = (0..=LAST_EPOCH)
        .map(|i| {
            let ms = if i == FIX_EPOCH { FIX_MS } else { i * 1000 };
            let count = if i == LAST_EPOCH { 16 } else { 11 };
            let mut events: Vec<_> = (1..=count)
                .map(|prn| format!("NAV G{prn:02} decoded navigation data"))
                .collect();
            if i == FIX_EPOCH {
                events[10] = "FIX First position solution".into();
            }
            Epoch {
                start_sample: ms * samples_per_ms,
                samples: samples_per_ms,
                rms_dbfs: -25.,
                spectrum_dbfs: None,
                telemetry: Telemetry {
                    events,
                    ..Telemetry::default()
                },
            }
        })
        .collect();
    state.select(0);
    let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
    settle(&mut rt);
    rt
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        if !rt.frame(1. / 60.) {
            break;
        }
    }
}

fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .unwrap_or_else(|| panic!("missing {key}"))
}

fn visible(rt: &Runtime<State>, key: &str) -> ElementInfo {
    let e = element(rt, key);
    assert!(
        e.opacity > 0.99 && e.visible[2] > 0. && e.visible[3] >= e.rect[3] - 0.5,
        "{key} at {:?} is clipped to {:?}",
        e.rect,
        e.visible
    );
    e
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let [x, y, w, h] = visible(rt, key).visible;
    rt.pointer_down(x + w / 2., y + h / 2.);
    rt.pointer_up(x + w / 2., y + h / 2.);
    settle(rt);
}

fn event(rt: &Runtime<State>, row: usize) -> ElementInfo {
    visible(rt, &format!("event-{row}"))
}

#[test]
fn event_log_opens_on_landmark_and_final_epoch() {
    let mut rt = workbench(Language::English, (1568., 900.));
    tap(&mut rt, "jump-FIX");
    assert_eq!(rt.state.cursor_ms(), FIX_MS);
    tap(&mut rt, "events");
    for row in FIRST_FIX_ROW..=FIX_ROW {
        event(&rt, row);
    }
    visible(&rt, "jump-seconds");

    tap(&mut rt, "events");
    tap(&mut rt, "last-epoch");
    tap(&mut rt, "events");
    for row in FIRST_LAST_ROW..FIRST_LAST_ROW + 16 {
        event(&rt, row);
    }
    visible(&rt, "jump-seconds");
}

#[test]
fn event_log_reveals_jumps_and_steps_without_moving_the_controls() {
    for (language, size) in [
        (Language::English, (1568., 900.)),
        (Language::Chinese, (540., 520.)),
    ] {
        let mut rt = workbench(language, size);
        tap(&mut rt, "events");
        let input = visible(&rt, "jump-seconds").rect;
        tap(&mut rt, "jump-seconds");
        for key in [Key::Text("46.999".into()), Key::Enter] {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            settle(&mut rt);
        }
        assert_eq!(rt.state.cursor_ms(), FIX_MS);
        assert_eq!(rt.presented_focus_key(), Some("jump-seconds"));
        let [x, y, w, h] = event(&rt, FIX_ROW).visible;
        let rows: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.key.as_deref().is_some_and(|key| {
                        key.strip_prefix("event-")
                            .is_some_and(|n| n.parse::<usize>().is_ok())
                    })
            })
            .collect();
        assert_eq!(rows.len(), 120);
        assert!(
            rows.windows(2)
                .all(|pair| pair[0].rect[1] < pair[1].rect[1])
        );
        let row_pitch = element(&rt, &format!("event-{NEXT_ROW}")).rect[1] - y;
        for (dy, row) in [
            (20. * row_pitch, FIRST_FIX_ROW - 15),
            (-40. * row_pitch, FIRST_FIX_ROW + 24),
        ] {
            rt.wheel_event(WheelEvent::new(0., dy).at(x + w / 2., y + h / 2.));
            settle(&mut rt);
            event(&rt, row);
            assert_eq!(visible(&rt, "jump-seconds").rect, input);
            assert_eq!(rt.presented_focus_key(), Some("jump-seconds"));
        }
        rt.update(|_, _| {});
        settle(&mut rt);
        event(&rt, FIRST_FIX_ROW + 24);
        assert_eq!(rt.state.cursor_ms(), FIX_MS);
        tap(&mut rt, "jump");
        event(&rt, FIX_ROW);

        tap(&mut rt, "next-event");
        assert_eq!(rt.state.cursor_ms(), 47_000);
        event(&rt, NEXT_ROW);
        assert_eq!(visible(&rt, "jump-seconds").rect, input);
        tap(&mut rt, "prev-event");
        assert_eq!(rt.state.cursor_ms(), FIX_MS);
        event(&rt, FIX_ROW);

        rt.wheel_event(WheelEvent::new(0., -20. * row_pitch).at(x + w / 2., y + h / 2.));
        settle(&mut rt);
        tap(&mut rt, &format!("event-{}", FIRST_FIX_ROW + 24));
        assert_eq!(rt.state.cursor_ms(), 48_000);
        assert_eq!(rt.state.focus_prn, Some(3));
        assert!(!rt.state.transport.event_log);
    }
}

#[test]
fn final_snapshot_groups_filters_and_reveals_saved_events_in_order() {
    let mut rt = workbench(Language::English, (1568., 900.));
    // The real last snapshot alternates channel state within one stored epoch.
    let prns = [
        10, 10, 10, 10, 10, 10, 10, 10, 16, 16, 16, 16, 10, 16, 10, 16,
    ];
    let messages: Vec<_> = prns
        .into_iter()
        .enumerate()
        .map(|(n, prn)| {
            format!(
                "TRK G{prn:02} {}",
                if [1, 3, 5, 7, 9, 11, 14, 15].contains(&n) {
                    "recovered"
                } else {
                    "weak"
                }
            )
        })
        .collect();
    let saved = messages.clone();
    rt.update(move |s, _| {
        let rate = s.shown_settings().samples_per_ms();
        let run = s.run.as_mut().unwrap();
        run.epochs[LAST_EPOCH - 1]
            .telemetry
            .events
            .push("TRK G16 weak".into());
        let end = run.epochs.last_mut().unwrap();
        end.start_sample = 109_662 * rate;
        end.telemetry.events = saved;
        s.set_focus_prn(Some(3));
    });
    settle(&mut rt);
    let g10 = FIRST_LAST_ROW + 1;
    let g16 = g10 + 8;
    tap(&mut rt, "last-epoch");
    tap(&mut rt, "events");
    assert_eq!(rt.state.cursor_ms(), 109_662);
    let text = |rt: &Runtime<State>, key: &str| element(rt, key).text.unwrap();
    for (id, prn, count, types) in [
        (g10, "G10", 10, "TRK ×5 · Lock unconfirmed ×5"),
        (g16, "G16", 6, "TRK ×3 · Lock unconfirmed ×3"),
    ] {
        event(&rt, id);
        assert_eq!(text(&rt, &format!("event-satellite-{id}")), prn);
        assert_eq!(text(&rt, &format!("event-types-{id}")), types);
        assert_eq!(
            text(&rt, &format!("event-count-{id}")),
            format!("{count} events")
        );
    }
    let fill = |rt: &Runtime<State>, id| element(rt, &format!("event-group-{id}")).fill;
    assert_eq!(fill(&rt, g10), fill(&rt, g16));
    assert_ne!(fill(&rt, g10), fill(&rt, g10 - 1));
    assert!(rt.find(&format!("event-{}", g10 + 1)).is_none());
    tap(&mut rt, &format!("event-expand-{g16}"));
    let mut previous_y = 0.;
    for ordinal in [8, 9, 10, 11, 13, 15] {
        let detail = element(&rt, &format!("event-detail-{}", g10 + ordinal));
        assert_eq!(detail.text.as_deref(), Some(messages[ordinal].as_str()));
        assert!(detail.rect[1] > previous_y);
        previous_y = detail.rect[1];
    }
    tap(&mut rt, "event-raw-order");
    for (ordinal, message) in messages.iter().enumerate() {
        assert_eq!(
            text(&rt, &format!("event-original-{}", g10 + ordinal)),
            format!("{}  {message}", ordinal + 1)
        );
    }
    tap(&mut rt, "event-raw-order");
    tap(&mut rt, "event-type-filter");
    tap(&mut rt, "event-type-filter-trk");
    tap(&mut rt, "event-satellite-filter");
    tap(&mut rt, "event-satellite-filter-g16");
    assert_eq!(rt.state.focus_prn, Some(3));
    assert!(rt.find(&format!("event-{g10}")).is_none());
    tap(&mut rt, "prev-event");
    assert_eq!(rt.state.cursor_ms(), 95_000);
    tap(&mut rt, "next-event");
    assert_eq!(rt.state.cursor_ms(), 109_662);
    tap(&mut rt, &format!("event-{g16}"));
    assert_eq!(rt.state.cursor_ms(), 109_662);
    assert_eq!(rt.state.focus_prn, Some(16));
    assert!(!rt.state.transport.event_log);
}

#[test]
fn row_jump_selects_exact_snapshot_even_when_the_printed_times_match() {
    let mut rt = workbench(Language::English, (1568., 900.));
    rt.update(|s, _| {
        let sample = 109_662 * s.shown_settings().samples_per_ms();
        let run = s.run.as_mut().unwrap();
        for (delta, events) in [vec!["FIX Kalman 6 sats"], vec!["TRK G16 recovered"]]
            .into_iter()
            .enumerate()
        {
            let epoch = &mut run.epochs[LAST_EPOCH - 1 + delta];
            epoch.start_sample = sample + delta;
            epoch.telemetry.events = events.into_iter().map(str::to_owned).collect();
        }
        s.set_focus_prn(Some(3));
    });
    settle(&mut rt);
    tap(&mut rt, "last-epoch");
    tap(&mut rt, "events");
    let earlier = FIRST_LAST_ROW - 11;
    assert_eq!(rt.state.cursor_ms(), 109_662);
    assert_ne!(
        element(&rt, &format!("event-group-{earlier}")).fill,
        element(&rt, &format!("event-group-{}", earlier + 1)).fill
    );
    tap(&mut rt, &format!("event-{earlier}"));
    assert_eq!(rt.state.cursor(), LAST_EPOCH - 1);
    assert_eq!(rt.state.cursor_ms(), 109_662);
    assert_eq!(rt.state.focus_prn, Some(3));
}

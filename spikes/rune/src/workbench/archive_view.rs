use super::{
    BODY, CAPTION, Icon, MONO, TITLE, Theme, button, command_key, divider, dot, icon_button, label,
    panel,
};
use super::{literal, source_title};
use crate::archive::{Outcome, Record};
use crate::i18n;
use crate::{ARCHIVE_PAGE_SIZE, Dock, Selection, State, Status};
use rune::tok::TextStyle;
use rune::{Color, Cursor, El, col, el, row, text_input};
use std::sync::atomic::Ordering;

pub(super) fn view(state: &State, t: Theme) -> El {
    let mut list = panel(t).key("runs-panel").child(
        row()
            .center_y()
            .justify_between()
            .child(label("Runs", TITLE, t.ink))
            .child(
                icon_button(t, "new-analysis", "New analysis", Icon::New, false, false)
                    .help_keys([command_key('N')])
                    .on_press(State::open_draft),
            ),
    );
    if let Some(source) = &state.source {
        let stopping = state.busy()
            && state
                .cancellation
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed));
        let (title, ink) = match state.status {
            Status::Running if stopping => ("Stopping", t.amber),
            Status::Running if state.paused => ("Paused", t.amber),
            Status::Running => ("Running", t.cyan),
            Status::Complete => ("Complete", t.cyan),
            Status::Cancelled => ("Cancelled", t.muted),
            Status::Error(_) => ("Failed", t.danger),
            Status::Ready => ("Preview", t.cyan),
        };
        let selected = matches!(state.selection, Selection::Latest);
        let mut latest = card(t, selected)
            .key("latest-run")
            .label(format!("{title}, {}", source.name()))
            .child(
                row()
                    .center_y()
                    .justify_between()
                    .child(label(
                        if state.busy() { "ACTIVE" } else { "LATEST" },
                        CAPTION,
                        t.quiet,
                    ))
                    .child(status(title, ink)),
            )
            .child(literal(source_title(source), BODY, t.ink).truncate())
            .on_press(|s: &mut State| {
                if !matches!(s.selection, Selection::Latest) {
                    s.reset_cursor();
                }
                s.selection = Selection::Latest;
                s.dock = Dock::Analysis;
            });
        if state.busy() {
            let fraction =
                state.processed.min(state.total_samples) as f32 / state.total_samples.max(1) as f32;
            let elapsed =
                state.processed as f64 / state.active_settings.sample_rate_hz.max(1) as f64;
            let progress = if state.total_samples == 0 {
                "Starting…".into()
            } else {
                format!("{:.1}%", 100.0 * fraction)
            };
            latest = latest
                .child(
                    row()
                        .center_y()
                        .justify_between()
                        .child(label(format!("{elapsed:.2} s IQ"), MONO, t.muted))
                        .child(label(progress, MONO, ink).key("runs-progress")),
                )
                .child(
                    row()
                        .w_full()
                        .h(3.0)
                        .fill(t.grid)
                        .child(el().w(0.0).grow(fraction).h(3.0).fill(ink))
                        .child(el().w(0.0).grow(1.0 - fraction).h(3.0)),
                );
        }
        list = list.child(latest);
        if state.busy() {
            list = list.child(
                row()
                    .gap(5.0)
                    .child(
                        icon_button(
                            t,
                            "runs-pause",
                            if state.paused {
                                "Resume analysis"
                            } else {
                                "Pause analysis"
                            },
                            if state.paused {
                                Icon::Play
                            } else {
                                Icon::Pause
                            },
                            false,
                            stopping,
                        )
                        .on_press(State::pause_toggle),
                    )
                    .child(
                        icon_button(
                            t,
                            "cancel",
                            if stopping {
                                "Stopping"
                            } else {
                                "Cancel analysis"
                            },
                            Icon::Stop,
                            false,
                            stopping,
                        )
                        .on_press(State::cancel),
                    ),
            );
        }
    }
    if !state.queue.is_empty() {
        let closed = state.panels.queue_closed;
        list = list.child(divider(t)).child(
            heading(
                t,
                "queue-toggle",
                "QUEUE",
                state.queue.len().to_string(),
                closed,
            )
            .on_press(|s: &mut State| s.panels.queue_closed = !s.panels.queue_closed),
        );
        if !closed {
            for (index, (source, settings)) in state.queue.iter().enumerate() {
                let selected = matches!(state.selection,Selection::Queued(i) if i==index);
                list = list.child(
                    row()
                        .center_y()
                        .gap(2.)
                        .child(
                            card(t, selected)
                                .key(format!("queue-open-{index}"))
                                .label(format!(
                                    "{} {} · {} · {} ms",
                                    i18n::tr("Queued"),
                                    index + 1,
                                    source_title(source),
                                    settings.duration_ms
                                ))
                                .grow(1.)
                                .min_w(0.)
                                .child(
                                    literal(
                                        format!("{:02}  {}", index + 1, source_title(source)),
                                        BODY,
                                        t.ink,
                                    )
                                    .truncate(),
                                )
                                .child(
                                    label(format!("{} ms", settings.duration_ms), MONO, t.muted)
                                        .truncate(),
                                )
                                .on_press(move |s: &mut State| s.open_queue(index)),
                        )
                        .child(
                            icon_button(
                                t,
                                format!("queue-up-{index}"),
                                "Move queued analysis up",
                                Icon::Up,
                                false,
                                index == 0,
                            )
                            .on_press(move |s: &mut State| s.move_queued(index, true)),
                        )
                        .child(
                            icon_button(
                                t,
                                format!("queue-down-{index}"),
                                "Move queued analysis down",
                                Icon::Down,
                                false,
                                index + 1 == state.queue.len(),
                            )
                            .on_press(move |s: &mut State| s.move_queued(index, false)),
                        )
                        .child(
                            icon_button(
                                t,
                                format!("queue-remove-{index}"),
                                "Remove queued analysis",
                                Icon::Close,
                                false,
                                false,
                            )
                            .on_press(move |s: &mut State| s.remove_queued(index)),
                        ),
                );
            }
        }
    }
    let query = state.archive_query.text.trim().to_lowercase();
    let entries: Vec<_> = state
        .records
        .iter()
        .filter(|entry| {
            state.archive_filter.is_none_or(|o| o == entry.outcome)
                && (query.is_empty()
                    || entry.matches(&query)
                    || i18n::tr(entry.outcome.label()).contains(&query)
                    || source_title(&entry.source).contains(&query)
                    || format!("#{}", entry.id) == query)
        })
        .collect();
    let total = state.records.len();
    let summary = if total == entries.len() {
        format!("{total} saved")
    } else {
        format!("{} of {total}", entries.len())
    };
    list = list.child(divider(t)).child(
        heading(
            t,
            "archive-toggle",
            "HISTORY",
            summary,
            state.panels.history_closed,
        )
        .on_press(|s: &mut State| s.panels.history_closed = !s.panels.history_closed),
    );
    if state.panels.history_closed {
        return list;
    }
    let search = text_input(&state.archive_query, BODY)
        .key("archive-search")
        .label(i18n::tr("Search runs"))
        .single_line()
        .w_full()
        .color(t.ink)
        .padding(6.0)
        .radius(6.)
        .pl(27.)
        .fill(t.field)
        .border(1.0, t.border)
        .focus_ring(1.0, 1.0, t.cyan)
        .placeholder(i18n::tr("Search name, date or #ID"), t.quiet)
        .on_edit(|s: &mut State| &mut s.archive_query)
        .on_input_change(|s: &mut State, _| s.archive_limit = ARCHIVE_PAGE_SIZE);
    let mut filters = row()
        .gap(1.)
        .flex_wrap()
        .padding(2.)
        .fill(t.field)
        .radius(7.);
    for (outcome, key, title) in [
        (None, "archive-all", "All"),
        (Some(Outcome::Complete), "archive-complete", "Done"),
        (Some(Outcome::Cancelled), "archive-cancelled", "Cancelled"),
        (Some(Outcome::Failed), "archive-failed", "Failed"),
    ] {
        let active = outcome == state.archive_filter;
        filters = filters.child(
            button(t, key, title, active, false)
                .px(4.)
                .h(22.)
                .grow(1.)
                .role("radio")
                .checked(active)
                .on_press(move |s: &mut State| {
                    s.archive_filter = outcome;
                    s.archive_limit = ARCHIVE_PAGE_SIZE;
                }),
        );
    }
    list = list
        .child(
            el().child(search)
                .child(super::Icon::Search.draw(14., t.quiet).absolute(8., 7.)),
        )
        .child(filters);
    let mut last_day = String::new();
    for record in entries.iter().take(state.archive_limit) {
        let date = record.date();
        let (day, time) = date.split_once(" · ").unwrap_or((&date, ""));
        if day != last_day {
            list = list.child(label(day, MONO, t.quiet).py(2.0));
            last_day = day.to_owned();
        }
        list = list.child(record_row(
            record,
            time,
            state.history().is_some_and(|r| r.entry.id == record.id),
            t,
        ));
    }
    if entries.is_empty() {
        list = list.child(
            label(
                if total == 0 {
                    "No saved runs yet."
                } else {
                    "No matching runs."
                },
                BODY,
                t.muted,
            )
            .key("archive-empty"),
        );
    } else if entries.len() > state.archive_limit {
        list = list.child(
            button(t, "archive-more", "Show more", false, false)
                .on_press(|s: &mut State| s.archive_limit += ARCHIVE_PAGE_SIZE),
        );
    }
    if let Some(run) = state.display_run() {
        let settings = state.shown_settings();
        let mut jumps = Vec::new();
        for (code, title) in [
            ("ACQ", "First acquisition"),
            ("TRK", "First track"),
            ("NAV", "Navigation"),
            ("FIX", "First fix"),
            ("LOSS", "Loss of lock"),
            ("REACQ", "Reacquisition"),
        ] {
            if let Some((idx, event)) = run.epochs.iter().enumerate().find_map(|(i, e)| {
                e.telemetry
                    .events
                    .iter()
                    .find(|ev| crate::telemetry::event_kind(ev) == code)
                    .map(|ev| (i, ev))
            }) {
                jumps.push((idx, code, title, crate::telemetry::event_prn(event)));
            }
        }
        if !jumps.is_empty() {
            jumps.sort_by_key(|j| j.0);
            list = list
                .child(divider(t))
                .child(label("RUN LANDMARKS", CAPTION, t.quiet).py(4.));
            for (idx, kind, title, prn) in jumps {
                let ms = run.epoch_ms(idx, settings);
                let selected = state.cursor() == idx;
                list = list.child(
                    row()
                        .key(format!("jump-{kind}"))
                        .role("button")
                        .focusable(true)
                        .label(format!("{title} at {ms} ms"))
                        .focus_ring(1., 1., t.cyan)
                        .cursor(Cursor::Pointer)
                        .center_y()
                        .gap(7.)
                        .px(6.)
                        .py(5.)
                        .radius(3.)
                        .fill(if selected {
                            t.cyan.alpha(0.11)
                        } else {
                            t.field
                        })
                        .hover(t.cyan.alpha(0.15))
                        .child(dot(super::timeline::ink(kind, t)))
                        .child(
                            label(title, BODY, if selected { t.cyan } else { t.muted })
                                .grow(1.)
                                .min_w(0.)
                                .truncate(),
                        )
                        .child(label(super::time_readout(ms), MONO, t.ink))
                        .on_press(move |s: &mut State| {
                            s.select(idx);
                            s.focus_prn = prn;
                            s.dock = Dock::Analysis;
                            s.transport.event_log = false;
                            s.shortcuts = false;
                        }),
                );
            }
        }
    }
    list
}

fn heading(t: Theme, key: &'static str, title: &'static str, count: String, closed: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(format!("Toggle {title}"))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(1.0, 1.0, t.cyan)
        .hover(t.cyan.alpha(0.08))
        .center_y()
        .gap(6.0)
        .py(2.0)
        .child(label(title, CAPTION, t.cyan).grow(1.0))
        .child(label(count, MONO, t.muted).key(if title == "HISTORY" {
            "archive-count"
        } else {
            "queue-count"
        }))
        .expanded(!closed)
        .child(super::icons::disclosure(closed, t))
}
fn card(t: Theme, selected: bool) -> El {
    col()
        .role("button")
        .a11y_value(if selected { "Selected" } else { "" })
        .focusable(true)
        .focus_ring(1.0, 1.0, t.cyan)
        .cursor(Cursor::Pointer)
        .gap(4.0)
        .px(7.0)
        .py(5.0)
        .radius(7.)
        .fill(if selected {
            t.cyan.alpha(0.09)
        } else {
            t.field
        })
        .hover(t.cyan.alpha(0.12))
        .border(
            1.0,
            if selected {
                t.cyan.alpha(0.27)
            } else {
                Color::TRANSPARENT
            },
        )
}
fn status(name: &str, ink: Color) -> El {
    row()
        .center_y()
        .gap(4.0)
        .child(dot(ink))
        .child(label(name, MONO, ink))
}
fn record_row(record: &Record, time: &str, selected: bool, t: Theme) -> El {
    let id = record.id;
    let source = source_title(&record.source);
    card(t, selected)
        .key(format!("record-{id}"))
        .label(format!("{source}, run {id}, {}", record.outcome.label()))
        .child(literal(source, TextStyle::new(12.5, 610.0), t.ink).truncate())
        .child(
            row()
                .center_y()
                .justify_between()
                .child(label(format!("{time}  #{id}"), MONO, t.muted).truncate())
                .child(status(
                    record.outcome.label(),
                    outcome_ink(record.outcome, t),
                )),
        )
        .on_press(move |s: &mut State| s.open_replay(id))
}
pub(super) fn outcome_ink(outcome: Outcome, t: Theme) -> Color {
    match outcome {
        Outcome::Complete => t.cyan,
        Outcome::Cancelled => t.amber,
        Outcome::Failed => t.danger,
    }
}

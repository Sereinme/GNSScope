use super::{
    CONTROL_RADIUS, CONTROL_SIZE, ITEM_GAP, Icon, MONO, NAV_ACTIVE, NAV_DETAIL, NAV_LABEL,
    RELATED_GAP, SECTION, TITLE, Theme, UI_BODY, UI_DETAIL, button, divider, dot, icon_button,
    label, sidebar_panel,
};
use super::{ReplayFeedback, activate_button, literal, source_title};
use crate::archive::{Outcome, Record, SnapshotSize};
use crate::i18n;
use crate::preferences::Language;
use crate::{ARCHIVE_PAGE_SIZE, Dock, Selection, State, Status};
use rune::tok::TextStyle;
use rune::{Color, Cursor, El, col, el, row, text_input};
use std::sync::atomic::Ordering;

mod controls;
pub(crate) use controls::open_search;
mod landmarks;
mod library;
mod menu;
pub(crate) use menu::RunMenu;
pub(super) use menu::overlay;
mod organizer;

pub(super) fn view(state: &State, t: Theme) -> El {
    let mut list = sidebar_panel()
        .key("runs-panel")
        .gap(RELATED_GAP)
        .on_key_preview(controls::search_key)
        .child(controls::header(state, t));
    // Search results stay next to their query, even with a long queue.
    let searching = controls::searching(state);
    if searching {
        list = list.child(history(state, t));
    }
    // Saved jobs already have a row. Keep an independent entry for live jobs,
    // previews and results that could not be saved.
    if let Some(source) = &state.source
        && (state.busy() || state.latest_record.is_none())
    {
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
        let mut latest = run_row(t, selected)
            .key("latest-run")
            .help(library::source_detail(source))
            .label(format!("{}, {}", i18n::tr(title), source_title(source)))
            .child(
                row()
                    .center_y()
                    .justify_between()
                    .child(label(
                        if state.busy() { "ACTIVE" } else { "LATEST" },
                        SECTION,
                        t.muted,
                    ))
                    .child(status(title, ink)),
            )
            .child(
                literal(
                    state
                        .latest_record
                        .and_then(|id| state.projects.run_name(id))
                        .map_or_else(|| run_title(source, state.active_settings), str::to_owned),
                    entry_style(selected),
                    t.ink,
                )
                .truncate_middle(),
            );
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
                        .child(label(format!("{elapsed:.2} s"), NAV_DETAIL, t.muted))
                        .child(label(progress, NAV_DETAIL, ink).key("runs-progress")),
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
        let latest = activate_button(latest, |s, _| {
            s.cancel_replay();
            if !matches!(s.selection, Selection::Latest) {
                s.reset_cursor();
            }
            s.selection = Selection::Latest;
            s.dock = Dock::Analysis;
        });
        let mut active = col().gap(ITEM_GAP).child(latest);
        if state.busy() {
            active = active.child(
                row()
                    .gap(ITEM_GAP)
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
        list = list.child(active);
    }
    if !state.queue.is_empty() {
        let closed = state.panels.queue_closed;
        let mut queue = col().gap(ITEM_GAP).child(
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
            let mut items = col();
            for (index, (source, settings)) in state.queue.iter().enumerate() {
                let span = if settings.cnav() {
                    settings.signal.title().to_owned()
                } else if settings.cm() {
                    format!("L2C CM · G{:02}", settings.prn)
                } else {
                    format!("{} ms", settings.duration_ms)
                };
                let selected = matches!(state.selection,Selection::Queued(i) if i==index);
                items = items.child(
                    entry_row(t, selected)
                        .child(
                            run_row(t, false)
                                .key(format!("queue-open-{index}"))
                                .help(library::source_detail(source))
                                .a11y_value(if selected {
                                    i18n::tr("Selected")
                                } else {
                                    String::new()
                                })
                                .label(format!(
                                    "{} {} · {} · {}",
                                    i18n::tr("Queued"),
                                    index + 1,
                                    source_title(source),
                                    span
                                ))
                                .grow(1.)
                                .min_w(0.)
                                .child(
                                    literal(
                                        format!("{:02}  {}", index + 1, source_title(source)),
                                        entry_style(selected),
                                        t.ink,
                                    )
                                    .truncate_middle(),
                                )
                                .child(label(span, NAV_DETAIL, t.quiet).truncate())
                                .on_press(move |s: &mut State| s.open_queue(index)),
                        )
                        .child(RunMenu::Queue(index).trigger(state, t, selected)),
                );
            }
            queue = queue.child(items);
        }
        list = list.child(queue);
    }
    if !searching {
        list = list.child(history(state, t));
    }
    if state.panels.history_closed || searching {
        return list;
    }
    landmarks_view(state, t, list)
}

fn history(state: &State, t: Theme) -> El {
    let query = state.archive_query.text.trim().to_lowercase();
    let entries: Vec<_> = state
        .records
        .iter()
        .filter(|entry| {
            state.archive_filter.is_none_or(|o| o == entry.outcome)
                && state.projects.matches(entry, &query)
        })
        .collect();
    let total = state.records.len();
    let summary = if total == entries.len() && state.ui.language == Language::Chinese {
        format!("{total} 条")
    } else if total == entries.len() {
        format!("{total} saved")
    } else if state.ui.language == Language::Chinese {
        format!("{} / {total} 条", entries.len())
    } else {
        format!("{} of {total}", entries.len())
    };
    let mut history = col()
        .key("run-history")
        .gap(ITEM_GAP)
        .child(controls::tools(state, t, summary));
    if state.panels.history_closed {
        return history;
    }
    history = history.children(organizer::view(state, t));
    if entries.is_empty() {
        history = history.child(
            label(
                if total == 0 {
                    "No saved runs yet."
                } else {
                    "No matching runs."
                },
                UI_BODY,
                t.muted,
            )
            .px(RELATED_GAP)
            .key("archive-empty"),
        );
        if total > 0 {
            history = history.child(organizer::reset_filters(state, t));
        }
    } else {
        history = history.child(library::view(state, t, &entries));
        if entries.len() > state.archive_limit {
            history = history.child(
                button(t, "archive-more", "Show more", false, false)
                    .on_press(|s: &mut State| s.archive_limit += ARCHIVE_PAGE_SIZE),
            );
        }
    }
    history
}

fn landmarks_view(state: &State, t: Theme, mut list: El) -> El {
    if let Some(run) = state.display_run() {
        let settings = state.shown_settings();
        let jumps = landmarks::for_run(run);
        if !jumps.is_empty() {
            let heading = col()
                .pt(RELATED_GAP)
                .gap(ITEM_GAP)
                .child(label("RUN LANDMARKS", SECTION, t.muted).px(RELATED_GAP));
            let mut items = col();
            for landmarks::Jump { idx, kind, prn } in jumps {
                let (key, title) = kind.display();
                let visible_title = match kind {
                    landmarks::Kind::Loss => crate::loss::Incident::ConfirmedLoss.short(),
                    landmarks::Kind::TrialFailure => crate::loss::Incident::TrialFailed.short(),
                    _ => title,
                };
                let ms = run.epoch_ms(idx, settings);
                let time = super::time_readout(ms);
                let target = prn.map_or_else(|| time.clone(), |prn| format!("G{prn:02} · {time}"));
                let selected = state.cursor() == idx;
                items = items.child(
                    row()
                        .key(key)
                        .role("button")
                        .focusable(true)
                        .label(format!("{} · {target}", i18n::tr(title)))
                        .focus_ring(1., 1., t.cyan)
                        .cursor(Cursor::Pointer)
                        .center_y()
                        .gap(RELATED_GAP)
                        .px(RELATED_GAP)
                        .h(CONTROL_SIZE)
                        .radius(CONTROL_RADIUS)
                        .fill(selection_fill(t, selected))
                        .hover(if selected {
                            t.cyan.alpha(0.17)
                        } else {
                            t.ink.alpha(0.08)
                        })
                        .child(
                            label(
                                visible_title,
                                NAV_DETAIL,
                                if selected { t.cyan } else { t.muted },
                            )
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                        )
                        .child(label(time, NAV_DETAIL, t.quiet))
                        .on_press(move |s: &mut State| {
                            s.navigate(|s| {
                                s.locate_event(idx, prn);
                                s.set_focus_prn(prn);
                                s.shortcuts = false;
                            })
                        }),
                );
            }
            list = list.child(heading.child(items));
        }
    }
    list
}

fn heading(t: Theme, key: &'static str, title: &'static str, count: String, closed: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(i18n::tr(title))
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(1.0, 1.0, t.cyan)
        .radius(CONTROL_RADIUS)
        .hover(t.ink.alpha(0.08))
        .center_y()
        .gap(RELATED_GAP)
        .h(CONTROL_SIZE)
        .px(RELATED_GAP)
        .child(label(title, SECTION, t.muted).grow(1.0))
        .child(label(count, NAV_DETAIL, t.quiet).key("queue-count"))
        .expanded(!closed)
        .child(super::icons::disclosure(closed, t))
}
fn selection_fill(t: Theme, selected: bool) -> Color {
    if selected {
        t.cyan.alpha(0.12)
    } else {
        Color::TRANSPARENT
    }
}

fn entry_row(t: Theme, selected: bool) -> El {
    row()
        .center_y()
        .hover_group()
        .radius(CONTROL_RADIUS)
        .fill(selection_fill(t, selected))
}

fn entry_style(selected: bool) -> TextStyle {
    if selected { NAV_ACTIVE } else { NAV_LABEL }
}

fn run_row(t: Theme, selected: bool) -> El {
    col()
        .role("button")
        .a11y_value(if selected {
            i18n::tr("Selected")
        } else {
            String::new()
        })
        .focusable(true)
        .focus_ring(1.0, 1.0, t.cyan)
        .cursor(Cursor::Pointer)
        .gap(3.)
        .px(RELATED_GAP)
        .py(6.)
        .radius(CONTROL_RADIUS)
        .fill(selection_fill(t, selected))
        .hover(if selected {
            t.cyan.alpha(0.17)
        } else {
            t.ink.alpha(0.08)
        })
        .press(t.ink.alpha(0.13))
}
fn status(name: &str, ink: Color) -> El {
    row()
        .center_y()
        .gap(ITEM_GAP)
        .child(dot(ink))
        .child(label(name, UI_DETAIL, ink))
}
fn run_title(source: &crate::Source, settings: crate::Settings) -> String {
    if settings.cnav() {
        format!("{} · {}", settings.signal.title(), source_title(source))
    } else if settings.cm() {
        format!("L2C CM · G{:02} · {}", settings.prn, source_title(source))
    } else if matches!(source, crate::Source::File { .. }) {
        format!("L1 C/A · {}", source_title(source))
    } else {
        source_title(source)
    }
}

fn record_row(state: &State, record: &Record, time: &str, t: Theme) -> El {
    let id = record.id;
    let feedback = ReplayFeedback::current(state).filter(|feedback| feedback.id() == id);
    let selected = state.history().is_some_and(|r| r.entry.id == id)
        || (matches!(state.selection, Selection::Latest) && state.latest_record == Some(id));
    let size = state
        .archive
        .as_ref()
        .map_or(SnapshotSize::Unknown, |archive| archive.snapshot_size(id));
    let lang = state.ui.language;
    let source = state
        .projects
        .run_name(id)
        .map_or_else(|| run_title(&record.source, record.settings), str::to_owned);
    let size_label = snapshot_size_text(size, lang);
    let bytes = match size {
        SnapshotSize::Bytes(bytes) => Some(bytes),
        _ => None,
    };
    let mut help = library::run_help(state, record);
    help.push_str(&format!("\n{size_label}"));
    if let Some(bytes) = bytes {
        help.push_str(&format!(" ({bytes} {})", lang.choose("bytes", "字节")));
    }
    let (title, ink) = feedback.map_or_else(
        || (record.outcome.label(), outcome_ink(record.outcome, t)),
        |feedback| feedback.status(t),
    );
    let control = run_row(t, selected)
        .fill(Color::TRANSPARENT)
        .min_w(0.)
        .grow(1.)
        .w(0.)
        .key(format!("record-{id}"))
        .help(help)
        .help_delay(super::HELP_DELAY)
        .label(format!(
            "{source}, {} {id}, {} · {size_label}",
            lang.choose("run", "任务"),
            i18n::tr(title),
        ))
        .child(
            literal(source, entry_style(selected), t.ink)
                .key(format!("record-name-{id}"))
                .min_w(0.)
                .truncate_middle(),
        )
        .child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(
                    label(format!("#{id}  {time}"), NAV_DETAIL, t.quiet)
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .children(state.projects.favorite(id).then(|| {
                    let title = lang.choose("Favorite", "已收藏");
                    Icon::Star
                        .draw(13., t.cyan)
                        .key(format!("run-starred-{id}"))
                        .label(title)
                        .help(title)
                }))
                .child(label(title, NAV_DETAIL, ink).key(format!("record-status-{id}"))),
        )
        .keyboard_focus_only()
        .preserve_focus_on_press(true);
    entry_row(t, selected)
        .child(activate_button(control, move |s, _| {
            if matches!(s.selection, Selection::Latest) && s.latest_record == Some(id) {
                s.cancel_replay();
                s.dock = Dock::Analysis;
            } else {
                s.open_replay(id);
            }
        }))
        .child(RunMenu::History(id).trigger(state, t, selected))
}

fn snapshot_size_text(size: SnapshotSize, lang: Language) -> String {
    let title = lang.choose("Snapshot", "快照");
    match size {
        SnapshotSize::Bytes(bytes) => storage_text(title, Some(bytes), lang),
        SnapshotSize::Absent => lang.choose("No saved snapshot", "无已保存快照").into(),
        SnapshotSize::Unknown => storage_text(title, None, lang),
    }
}

fn storage_text(title: &str, bytes: Option<u64>, lang: Language) -> String {
    let value = bytes.map_or_else(
        || lang.choose("size unavailable", "大小未知").into(),
        |bytes| {
            for (unit, scale) in [
                ("TiB", 1_u64 << 40),
                ("GiB", 1 << 30),
                ("MiB", 1 << 20),
                ("KiB", 1 << 10),
            ] {
                if bytes >= scale {
                    return format!("{:.1} {unit}", bytes as f64 / scale as f64);
                }
            }
            format!("{bytes} B")
        },
    );
    format!("{title} · {value}")
}

fn storage_help(bytes: Option<u64>, lang: Language, detail: &str) -> String {
    bytes.map_or_else(
        || detail.into(),
        |bytes| format!("{bytes} {} · {detail}", lang.choose("bytes", "字节")),
    )
}
pub(super) fn outcome_ink(outcome: Outcome, t: Theme) -> Color {
    match outcome {
        Outcome::Complete => t.cyan,
        Outcome::Cancelled => t.amber,
        Outcome::Failed => t.danger,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storage_labels_distinguish_zero_absent_and_unknown_in_both_languages() {
        use Language::{Chinese, English};
        assert_eq!(
            snapshot_size_text(SnapshotSize::Bytes(0), English),
            "Snapshot · 0 B"
        );
        assert_eq!(
            snapshot_size_text(SnapshotSize::Bytes(1024), Chinese),
            "快照 · 1.0 KiB"
        );
        assert_eq!(
            snapshot_size_text(SnapshotSize::Absent, English),
            "No saved snapshot"
        );
        assert_eq!(
            snapshot_size_text(SnapshotSize::Absent, Chinese),
            "无已保存快照"
        );
        assert_eq!(
            snapshot_size_text(SnapshotSize::Unknown, English),
            "Snapshot · size unavailable"
        );
        assert_eq!(
            storage_text("库文件占用", None, Chinese),
            "库文件占用 · 大小未知"
        );
        assert!(storage_help(Some(1024), Chinese, "说明").starts_with("1024 字节"));
    }
}

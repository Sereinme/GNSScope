use super::{
    CONTROL_RADIUS, CONTROL_SIZE, ITEM_GAP, Icon, MONO, NAV_DETAIL, RELATED_GAP, TITLE, Theme,
    UI_BODY, UI_DETAIL, button, divider, dot, icon_button, label, scroll_pane,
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

const SCROLL: &str = "runs-scroll";
const NAV_RADIUS: f32 = 6.;
const CHEVRON_SIZE: f32 = 12.;
const ROW_GAP: f32 = 3.;
const SECTION_GAP: f32 = 18.;
const ROW_LABEL: TextStyle = UI_BODY.lh(16.);
const SECONDARY: TextStyle = TextStyle::new(12., 400.).lh(16.).features("'tnum' 1");

pub(super) fn view(state: &State, t: Theme, guide: Option<El>) -> El {
    let items = col().child(list(state, t)).children(guide);
    col()
        .transition(rune::Transition::none())
        .min_h(0.)
        .grow(1.)
        .role("navigation")
        .label(i18n::tr("Runs"))
        .on_key_preview(controls::search_key)
        .child(controls::header(state, t))
        .child(scroll_pane(SCROLL, items))
}

fn list(state: &State, t: Theme) -> El {
    let mut list = col()
        .key("runs-panel")
        .padding(RELATED_GAP)
        .gap(if state.compact() {
            RELATED_GAP
        } else {
            SECTION_GAP
        });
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
        let mut latest = navigation(col().gap(ROW_GAP).px(RELATED_GAP).py(6.), t, selected)
            .key("latest-run")
            .a11y_value(if selected {
                i18n::tr("Selected")
            } else {
                String::new()
            })
            .help(library::source_detail(source))
            .label(format!("{}, {}", i18n::tr(title), source_title(source)))
            .child(status(title, ink))
            .child(
                literal(
                    state
                        .latest_record
                        .and_then(|id| state.projects.run_name(id))
                        .map_or_else(|| run_title(source, state.active_settings), str::to_owned),
                    ROW_LABEL,
                    row_ink(t, selected),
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
        let head = heading(
            t,
            "queue-toggle",
            state.ui.language.choose("Queue", "等待队列"),
            closed,
        )
        .child(label(state.queue.len().to_string(), NAV_DETAIL, t.quiet).key("queue-count"));
        let mut queue = col().gap(ROW_GAP).child(activate_button(head, |s, _| {
            s.panels.queue_closed = !s.panels.queue_closed;
        }));
        if !closed {
            let mut items = col().gap(ROW_GAP);
            for (index, (source, settings)) in state.queue.iter().enumerate() {
                let span = if settings.cnav() {
                    settings.signal.title().to_owned()
                } else if settings.cm() {
                    format!("L2C CM · G{:02}", settings.prn)
                } else {
                    format!("{} ms", settings.duration_ms)
                };
                let selected = matches!(state.selection, Selection::Queued(i) if i == index);
                let name = source_title(source);
                let item = entry_button(t, selected)
                    .key(format!("queue-open-{index}"))
                    .help(format!("{}\n{span}", library::source_detail(source)))
                    .label(format!(
                        "{} {} · {name} · {span}",
                        i18n::tr("Queued"),
                        index + 1
                    ))
                    .child(label(format!("{:02}", index + 1), NAV_DETAIL, t.quiet))
                    .child(
                        literal(name, ROW_LABEL, row_ink(t, selected))
                            .group_color(t.ink)
                            .min_w(0.)
                            .grow(1.)
                            .truncate_middle(),
                    );
                items = items.child(
                    entry_row(t, selected)
                        .child(activate_button(item, move |s, _| s.open_queue(index)))
                        .child(RunMenu::Queue(index).trigger(state, t)),
                );
            }
            queue = queue.child(items);
        }
        list = list.child(queue);
    }
    if searching {
        return list;
    }
    landmarks_view(state, t, list.child(history(state, t)))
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
        .gap(ROW_GAP)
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
                ROW_LABEL,
                t.quiet,
            )
            .px(RELATED_GAP)
            .py(6.)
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
            let closed = state.panels.landmarks_closed;
            let head = heading(
                t,
                "landmarks-toggle",
                state.ui.language.choose("Key events", "关键事件"),
                closed,
            );
            let section = col().gap(ROW_GAP).child(activate_button(head, |s, _| {
                s.panels.landmarks_closed = !s.panels.landmarks_closed;
            }));
            if closed {
                return list.child(section);
            }
            let mut items = col();
            let count = jumps.len();
            for (i, landmarks::Jump { idx, kind, prn }) in jumps.into_iter().enumerate() {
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
                let marker = event_marker(t, selected, i == 0, i + 1 == count);
                let jump = navigation(row(), t, false)
                    .key(key)
                    .label(format!("{} · {target}", i18n::tr(title)))
                    .help(format!("{} · {target}", i18n::tr(title)))
                    .center_y()
                    .gap(RELATED_GAP)
                    .px(RELATED_GAP)
                    .h(CONTROL_SIZE)
                    .child(marker.a11y_hidden())
                    .child(
                        label(
                            visible_title,
                            ROW_LABEL,
                            if selected { t.cyan } else { t.muted },
                        )
                        .group_color(t.ink)
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                    )
                    .child(label(time, SECONDARY, t.quiet));
                items = items.child(activate_button(jump, move |s, _| {
                    s.navigate(|s| {
                        s.locate_event(idx, prn);
                        s.set_focus_prn(prn);
                        s.shortcuts = false;
                    })
                }));
            }
            list = list.child(section.child(items));
        }
    }
    list
}

fn event_marker(t: Theme, selected: bool, first: bool, last: bool) -> El {
    let half = CONTROL_SIZE / 2.;
    let line = el().w(1.).fill(t.ink.alpha(0.15)).pin(
        Some(7.5),
        Some(if first { half } else { 0. }),
        None,
        Some(if last { half } else { 0. }),
    );
    let point = el()
        .size(6., 6.)
        .radius(3.)
        .fill(if selected { t.cyan } else { t.sidebar })
        .border(1., if selected { t.cyan } else { t.quiet });
    el().size(16., CONTROL_SIZE)
        .center()
        .child(line)
        .child(point)
}

fn chevron(closed: bool, t: Theme) -> El {
    let icon = if closed { Icon::Next } else { Icon::Down };
    icon.draw(CHEVRON_SIZE, t.quiet)
}

fn heading(t: Theme, key: &'static str, title: &'static str, closed: bool) -> El {
    navigation(row(), t, false)
        .key(key)
        .label(title)
        .center_y()
        .gap(ITEM_GAP)
        .h(CONTROL_SIZE)
        .px(RELATED_GAP)
        .child(literal(title, SECONDARY, t.quiet).group_color(t.ink))
        .expanded(!closed)
        .child(chevron(closed, t))
        .child(el().grow(1.))
}

fn selection_fill(t: Theme, selected: bool) -> Color {
    if selected {
        t.ink.alpha(if t.light { 0.075 } else { 0.10 })
    } else {
        Color::TRANSPARENT
    }
}

fn entry_row(t: Theme, selected: bool) -> El {
    row()
        .center_y()
        .hover_group()
        .radius(NAV_RADIUS)
        .hover(t.ink.alpha(0.055))
        .fill(selection_fill(t, selected))
}

fn row_ink(t: Theme, selected: bool) -> Color {
    if selected { t.ink } else { t.muted }
}

fn navigation(control: El, t: Theme, selected: bool) -> El {
    control
        .role("button")
        .focusable(true)
        .focus_ring(1., 0., t.cyan)
        .cursor(Cursor::Pointer)
        .hover_group()
        .radius(NAV_RADIUS)
        .fill(selection_fill(t, selected))
        .hover(t.ink.alpha(0.055))
        .press(t.ink.alpha(0.10))
}

fn nav_action(t: Theme, icon: Icon, name: &str, selected: bool) -> El {
    navigation(row(), t, selected)
        .label(name)
        .help(name)
        .help_delay(super::HELP_DELAY)
        .h(CONTROL_SIZE)
        .px(RELATED_GAP)
        .gap(RELATED_GAP)
        .center_y()
        .child(icon.draw(16., t.muted))
        .child(
            literal(name, ROW_LABEL, t.ink)
                .min_w(0.)
                .grow(1.)
                .truncate(),
        )
}

fn entry_button(t: Theme, selected: bool) -> El {
    row()
        .center_y()
        .min_w(0.)
        .w(0.)
        .grow(1.)
        .role("button")
        .a11y_value(if selected {
            i18n::tr("Selected")
        } else {
            String::new()
        })
        .focusable(true)
        .focus_ring(1.0, 0., t.cyan)
        .cursor(Cursor::Pointer)
        .gap(RELATED_GAP)
        .pl(RELATED_GAP)
        .h(CONTROL_SIZE)
        .radius(NAV_RADIUS)
        .press(t.ink.alpha(0.10))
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

fn record_row(
    state: &State,
    record: &Record,
    name: &str,
    show_id: bool,
    stamp: Option<String>,
    t: Theme,
) -> El {
    let id = record.id;
    let feedback = ReplayFeedback::current(state).filter(|feedback| feedback.id() == id);
    let selected = state.history().is_some_and(|r| r.entry.id == id)
        || (matches!(state.selection, Selection::Latest) && state.latest_record == Some(id));
    let size = state
        .archive
        .as_ref()
        .map_or(SnapshotSize::Unknown, |archive| archive.snapshot_size(id));
    let lang = state.ui.language;
    let size_label = snapshot_size_text(size, lang);
    let bytes = match size {
        SnapshotSize::Bytes(bytes) => Some(bytes),
        _ => None,
    };
    let date = record.date();
    let mut help = library::run_help(state, record, &date);
    help.push_str(&format!("\n{size_label}"));
    if let Some(bytes) = bytes {
        help.push_str(&format!(" ({bytes} {})", lang.choose("bytes", "字节")));
    }
    let (title, ink) = feedback.map_or_else(
        || (record.outcome.label(), outcome_ink(record.outcome, t)),
        |feedback| feedback.status(t),
    );
    let mark = match feedback {
        Some(ReplayFeedback::Loading(_)) => Some(Icon::Clock),
        Some(ReplayFeedback::Failed(_)) => Some(Icon::Failed),
        None => match record.outcome {
            Outcome::Complete => None,
            Outcome::Cancelled => Some(Icon::Cancelled),
            Outcome::Failed => Some(Icon::Failed),
        },
    };
    let favorite = state.projects.favorite(id);
    let starred = lang.choose("Favorite", "已收藏");
    let mut status = i18n::tr(title);
    if favorite {
        status.push_str(&format!(" · {starred}"));
    }
    help.push_str(&format!("\n{status}"));
    let menu = RunMenu::History(id);
    let display_name = if show_id {
        format!("{name} · #{id}")
    } else {
        name.to_owned()
    };
    // The last 28 pt belong to the actions button. Reveal it in place of the
    // timestamp, keeping the name and its markers still under the pointer.
    let control = entry_button(t, selected)
        .gap(ITEM_GAP)
        .key(format!("record-{id}"))
        .help(help)
        .help_delay(super::HELP_DELAY)
        .label(format!(
            "{name}, {} {id}, {date} · {status} · {size_label}",
            lang.choose("run", "任务"),
        ))
        .child(
            literal(display_name, ROW_LABEL, row_ink(t, selected))
                .key(format!("record-name-{id}"))
                .group_color(t.ink)
                .grow(1.)
                .min_w(0.)
                .truncate_middle(),
        )
        .children((favorite || mark.is_none()).then(|| {
            el().size(16., 16.).center().children(favorite.then(|| {
                Icon::Star
                    .draw(14., t.muted)
                    .key(format!("run-starred-{id}"))
                    .label(starred)
                    .help(starred)
            }))
        }))
        .children(mark.map(|icon| {
            icon.draw(15., ink)
                .key(format!("record-status-{id}"))
                .label(i18n::tr(title))
                .help(i18n::tr(title))
        }))
        .keyboard_focus_only()
        .preserve_focus_on_press(true);
    entry_row(t, selected)
        .key(format!("record-row-{id}"))
        .child(activate_button(control, move |s, _| {
            if matches!(s.selection, Selection::Latest) && s.latest_record == Some(id) {
                s.cancel_replay();
                s.dock = Dock::Analysis;
            } else {
                s.open_replay(id);
            }
        }))
        .children(
            stamp
                .filter(|_| !favorite && mark.is_none() && state.run_menu.as_ref() != Some(&menu))
                .map(|time| {
                    literal(time, SECONDARY, t.quiet)
                        .key(format!("record-time-{id}"))
                        .pin(None, Some(6.), Some(RELATED_GAP), None)
                        .inert()
                        .a11y_hidden()
                        .group_opacity(1., 0.)
                }),
        )
        .child(menu.trigger(state, t))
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

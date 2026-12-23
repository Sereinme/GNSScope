use super::{
    CONTROL_RADIUS, ITEM_GAP, Icon, MONO, RELATED_GAP, SECTION, TITLE, Theme, UI_BODY, UI_DETAIL,
    button, divider, dot, icon_button, label, sidebar_panel,
};
use super::{ReplayFeedback, activate_button, literal, source_title};
use crate::archive::{Outcome, Record, SnapshotSize};
use crate::i18n;
use crate::preferences::Language;
use crate::{ARCHIVE_PAGE_SIZE, Dock, Selection, State, Status};
use rune::tok::TextStyle;
use rune::{Color, Cursor, El, col, el, row, text_input};
use std::sync::atomic::Ordering;

mod landmarks;
mod library;
mod menu;
pub(crate) use menu::RunMenu;
pub(super) use menu::overlay;
mod organizer;

pub(super) fn view(state: &State, t: Theme) -> El {
    let mut commands = row().gap(ITEM_GAP).center_y();
    if state.displayed_source().is_some() {
        commands = commands.child(activate_button(
            icon_button(
                t,
                "runs-copy-settings",
                "Copy to draft",
                Icon::Copy,
                false,
                false,
            ),
            |s, _| s.copy_to_draft(),
        ));
    }
    let mut top = col().gap(RELATED_GAP).child(
        row()
            .center_y()
            .justify_between()
            .child(label("Runs", TITLE, t.ink))
            .child(
                commands.child(activate_button(super::icons::new_analysis(t), |s, _| {
                    s.open_draft()
                })),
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
                    UI_BODY,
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
                        .child(label(format!("{elapsed:.2} s"), MONO, t.muted))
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
        top = top.child(active);
    }
    let mut list = sidebar_panel().key("runs-panel").child(top);
    if !state.queue.is_empty() {
        let closed = state.panels.queue_closed;
        let mut queue = col().gap(RELATED_GAP).child(divider(t)).child(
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
                    row()
                        .center_y()
                        .pr(2.)
                        .radius(CONTROL_RADIUS)
                        .fill(selection_fill(t, selected))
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
                                        UI_BODY,
                                        t.ink,
                                    )
                                    .truncate_middle(),
                                )
                                .child(label(span, MONO, t.muted).truncate())
                                .on_press(move |s: &mut State| s.open_queue(index)),
                        )
                        .child(RunMenu::Queue(index).trigger(state, t)),
                );
            }
            queue = queue.child(items);
        }
        list = list.child(queue);
    }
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
    let mut history = col().gap(RELATED_GAP).child(divider(t)).child(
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
        return list.child(history);
    }
    let lang = state.ui.language;
    history = history.child(organizer::view(state, t));
    let file_bytes = state
        .archive
        .as_ref()
        .and_then(|archive| archive.file_bytes());
    let total_size = storage_text(lang.choose("Library files", "库文件占用"), file_bytes, lang);
    let total_help = lang.choose(
        "Combined database, WAL and shared-memory file sizes when history was last loaded or changed. Original recordings are stored separately.",
        "上次读取或更改历史记录时，数据库、WAL 和共享内存文件的大小之和。原始录制文件单独存放。",
    );
    let search = text_input(&state.archive_query, UI_BODY)
        .key("archive-search")
        .label(i18n::tr("Search runs"))
        .single_line()
        .w_full()
        .color(t.ink)
        .padding(6.0)
        .radius(CONTROL_RADIUS)
        .pl(27.)
        .hover(t.ink.alpha(0.08))
        .border(1.0, t.border)
        .focus_ring(1.0, 1.0, t.cyan)
        .placeholder(
            lang.choose("Name, note, path or #ID", "名称、备注、路径或编号"),
            t.quiet,
        )
        .help(lang.choose(
            "Search project, recording, run, notes, date or #ID",
            "搜索项目、录制、运行、备注、日期或编号",
        ))
        .on_edit(|s: &mut State| &mut s.archive_query)
        .on_input_change(|s: &mut State, _| {
            s.archive_limit = ARCHIVE_PAGE_SIZE;
            s.projects.collapsed.clear();
        });
    let mut filters = row()
        .gap(1.)
        .padding(2.)
        .radius(CONTROL_RADIUS + 2.)
        .fill(t.ink.alpha(0.045))
        .flex_wrap();
    for (outcome, key, title) in [
        (None, "archive-all", "All"),
        (Some(Outcome::Complete), "archive-complete", "Done"),
        (Some(Outcome::Cancelled), "archive-cancelled", "Cancelled"),
        (Some(Outcome::Failed), "archive-failed", "Failed"),
    ] {
        let active = outcome == state.archive_filter;
        filters = filters.child(
            button(t, key, title, active, false)
                .px(3.)
                .h(24.)
                .grow(1.)
                .fill(if active { t.panel } else { Color::TRANSPARENT })
                .border(1., if active { t.border } else { Color::TRANSPARENT })
                .role("radio")
                .checked(active)
                .on_press(move |s: &mut State| {
                    s.archive_filter = outcome;
                    s.archive_limit = ARCHIVE_PAGE_SIZE;
                    s.projects.collapsed.clear();
                }),
        );
    }
    history = history
        .child(
            el().child(search)
                .child(Icon::Search.draw(16., t.quiet).absolute(8., 6.)),
        )
        .child(filters);
    if !entries.is_empty() {
        history = history.child(library::view(state, t, &entries));
    }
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
            .key("archive-empty"),
        );
        if total > 0 {
            history = history.child(organizer::reset_filters(state, t));
        }
    } else if entries.len() > state.archive_limit {
        history = history.child(
            button(t, "archive-more", "Show more", false, false)
                .on_press(|s: &mut State| s.archive_limit += ARCHIVE_PAGE_SIZE),
        );
    }
    list = list.child(
        history.child(
            literal(total_size, UI_DETAIL, t.quiet)
                .key("archive-file-size")
                .help(storage_help(file_bytes, lang, total_help)),
        ),
    );
    if let Some(run) = state.display_run() {
        let settings = state.shown_settings();
        let jumps = landmarks::for_run(run);
        if !jumps.is_empty() {
            let heading = col().gap(RELATED_GAP).child(divider(t)).child(label(
                "RUN LANDMARKS",
                SECTION,
                t.muted,
            ));
            let mut items = col();
            for landmarks::Jump { idx, kind, prn } in jumps {
                let (key, title, ink) = kind.display(t);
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
                        .py(5.)
                        .radius(CONTROL_RADIUS)
                        .fill(selection_fill(t, selected))
                        .hover(if selected {
                            t.cyan.alpha(0.17)
                        } else {
                            t.ink.alpha(0.08)
                        })
                        .child(dot(ink))
                        .child(
                            label(
                                visible_title,
                                UI_BODY,
                                if selected { t.cyan } else { t.ink },
                            )
                            .grow(1.)
                            .min_w(0.)
                            .truncate(),
                        )
                        .child(label(time, MONO, t.ink))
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
        .py(ITEM_GAP)
        .child(label(title, SECTION, t.muted).grow(1.0))
        .child(
            label(count, UI_DETAIL.features("'tnum' 1"), t.muted).key(if title == "HISTORY" {
                "archive-count"
            } else {
                "queue-count"
            }),
        )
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
        .gap(ITEM_GAP)
        .px(RELATED_GAP)
        .py(7.0)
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
    let size_help = lang.choose(
        "Saved snapshot payload only. Older runs and some scans may have no acquisition matrix. Run metadata and SQLite overhead count toward library files.",
        "仅计已保存快照的负载。早期任务与部分扫描可能缺少捕获矩阵。任务元数据与 SQLite 开销计入库文件占用。",
    );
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
        .help(library::run_help(state, record))
        .help_delay(super::HELP_DELAY)
        .label(format!(
            "{source}, {} {id}, {} · {size_label}",
            lang.choose("run", "任务"),
            i18n::tr(title),
        ))
        .child(
            literal(
                source,
                if selected {
                    TextStyle::new(13., 520.)
                } else {
                    UI_BODY
                },
                t.ink,
            )
            .truncate_middle(),
        )
        .child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(
                    label(
                        format!("#{id}  {time}"),
                        UI_DETAIL.features("'tnum' 1"),
                        t.muted,
                    )
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
                )
                .child(status(title, ink).key(format!("record-status-{id}"))),
        )
        .child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(
                    literal(size_label, UI_DETAIL, t.muted)
                        .min_w(0.)
                        .grow(1.)
                        .truncate()
                        .key(format!("record-snapshot-size-{id}"))
                        .help(storage_help(bytes, lang, size_help)),
                )
                .children(state.projects.favorite(id).then(|| {
                    let title = lang.choose("Favorite", "已收藏");
                    Icon::Flag
                        .draw(13., t.cyan)
                        .key(format!("run-starred-{id}"))
                        .label(title)
                        .help(title)
                })),
        )
        .keyboard_focus_only()
        .preserve_focus_on_press(true);
    row()
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(selection_fill(t, selected))
        .pr(2.)
        .child(activate_button(control, move |s, _| s.open_replay(id)))
        .child(RunMenu::History(id).trigger(state, t))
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

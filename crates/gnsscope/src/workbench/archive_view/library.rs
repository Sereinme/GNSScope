use super::*;
use crate::Source;
use crate::projects::{Editor, Recording, Scope};
use chrono::{Local, TimeZone};
use std::collections::BTreeMap;

pub(super) fn source_detail(source: &Source) -> String {
    match source {
        Source::File { path, .. } => format!("{} · {}", path.display(), source.format()),
        _ => source_title(source),
    }
}

pub(super) fn run_help(s: &State, record: &Record, date: &str) -> String {
    let id = record.id;
    let mut help = format!(
        "{} #{id} · {}\n{} · {date}",
        i18n::tr("Open replay"),
        record.settings.signal.title(),
        source_detail(&record.source),
    );
    if let Some(name) = s.projects.run_name(id) {
        help.push_str(&format!("\n{name}"));
    }
    if let Some(details) = s.projects.catalog.details.get(&id)
        && !details.note.is_empty()
    {
        help.push('\n');
        help.extend(
            details
                .note
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(120),
        );
    }
    help
}

// Keep each page's newest run first even when project IDs and paths sort differently.
struct Group<'a> {
    project: Option<i64>,
    recording: Recording,
    runs: Vec<&'a Record>,
}

fn groups<'a>(s: &State, entries: &[&'a Record]) -> Vec<Group<'a>> {
    let mut projects = Vec::<Vec<Group<'a>>>::new();
    let mut by_project = BTreeMap::new();
    let mut by_recording = BTreeMap::new();
    for &record in entries.iter().take(s.archive_limit) {
        let project = s.projects.project(record);
        let key = Recording::of(&record.source);
        let &mut index = by_project.entry(project).or_insert_with(|| {
            projects.push(Vec::new());
            projects.len() - 1
        });
        let recordings = &mut projects[index];
        let &mut index = by_recording
            .entry((project, key.clone()))
            .or_insert_with(|| {
                recordings.push(Group {
                    project,
                    recording: key,
                    runs: Vec::new(),
                });
                recordings.len() - 1
            });
        recordings[index].runs.push(record);
    }
    projects.into_iter().flatten().collect()
}

pub(super) fn view(s: &State, t: Theme, entries: &[&Record]) -> El {
    if !s.projects.group_recordings {
        return rows(s, t, &entries[..entries.len().min(s.archive_limit)]);
    }
    let mut list = col().key("recording-groups").gap(RELATED_GAP);
    let mut last = None;
    for group in groups(s, entries) {
        if s.projects.scope == Scope::All
            && !s.projects.catalog.names.is_empty()
            && last != Some(group.project)
        {
            let name = organizer::project_name(s, group.project);
            list = list.child(
                row()
                    .center_y()
                    .pl(RELATED_GAP)
                    .gap(ITEM_GAP)
                    .child(Icon::Folder.draw(16., t.muted))
                    .child(
                        literal(name, UI_BODY, t.ink)
                            .truncate()
                            .min_w(0.)
                            .help(name),
                    ),
            );
            last = Some(group.project);
        }
        let first = group.runs[0];
        let id = first.id;
        let key = (group.project, group.recording);
        let closed = s.projects.collapsed.contains(&key);
        let lang = s.ui.language;
        let detail = source_detail(&first.source);
        let title = match &first.source {
            Source::File { path, .. } => {
                let parent = path.parent().and_then(|p| p.file_name());
                parent.map_or_else(
                    || first.source.name(),
                    |dir| format!("{}/{}", dir.to_string_lossy(), first.source.name()),
                )
            }
            _ => source_title(&first.source),
        };
        let mut toggle = navigation(row(), t, false)
            .key(format!("recording-toggle-{id}"))
            .label(&detail)
            .help(&detail)
            .expanded(!closed)
            .center_y()
            .pl(RELATED_GAP)
            .gap(ITEM_GAP)
            .min_w(0.)
            .grow(1.)
            .w(0.)
            .h(CONTROL_SIZE)
            .child(chevron(closed, t))
            .child(
                literal(title, ROW_LABEL, t.ink)
                    .min_w(0.)
                    .grow(1.)
                    .truncate_middle(),
            );
        if matches!(first.source, Source::File { .. }) {
            toggle = toggle.child(literal(
                first
                    .source
                    .format()
                    .split_whitespace()
                    .next()
                    .unwrap_or_default(),
                UI_DETAIL,
                t.muted,
            ));
        }
        let toggle = toggle.child(literal(group.runs.len().to_string(), SECONDARY, t.quiet));
        let toggle = activate_button(toggle, move |s, _| {
            if !s.projects.collapsed.remove(&key) {
                s.projects.collapsed.insert(key.clone());
            }
        });
        let move_recording = organizer::edit_button(
            s,
            t,
            format!("recording-project-{id}"),
            lang.choose("Move recording to project", "移动录制到项目"),
            Icon::Folder,
            Editor::Recording(id),
        );
        let header = row()
            .hover_group()
            .center_y()
            .gap(ITEM_GAP)
            .child(toggle)
            .child(move_recording.group_opacity(
                if s.projects.adding_to.is_some() {
                    1.
                } else {
                    0.
                },
                1.,
            ));
        list = list.child(
            col()
                .gap(ROW_GAP)
                .child(header)
                .children((!closed).then(|| rows(s, t, &group.runs).pl(CHEVRON_SIZE + ITEM_GAP))),
        );
    }
    list
}

fn rows(s: &State, t: Theme, records: &[&Record]) -> El {
    // Only compare rendered names on this page, including user overrides.
    let names: Vec<_> = records
        .iter()
        .map(|record| {
            s.projects
                .run_name(record.id)
                .map_or_else(|| run_title(&record.source, record.settings), str::to_owned)
        })
        .collect();
    let mut counts = BTreeMap::new();
    for name in &names {
        *counts.entry(name).or_insert(0) += 1;
    }
    let by_id = s.archive_query.text.trim().starts_with('#');
    let today = Local::now().date_naive();
    let mut list = col().gap(ROW_GAP);
    for (&record, name) in records.iter().zip(&names) {
        let stamp = Local
            .timestamp_millis_opt(record.started_at)
            .single()
            .map(|when| {
                if when.date_naive() == today {
                    when.format("%H:%M").to_string()
                } else {
                    when.format("%m/%d").to_string()
                }
            });
        list = list.child(record_row(
            s,
            record,
            name,
            by_id || counts[name] > 1,
            stamp,
            t,
        ));
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{Archive, test_directory};
    use rune::{Env, Runtime, TextEdit};

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.2);
    }

    #[test]
    fn runs_sidebar_projects_keep_replay_and_metadata_actions_distinct() {
        for (language, dark) in [(Language::Chinese, true), (Language::English, false)] {
            let db =
                Archive::at(test_directory("project-controls").join("library.sqlite3")).unwrap();
            let mut entry = Record {
                id: 0,
                source: Source::Demo,
                settings: crate::demo::settings(),
                outcome: Outcome::Failed,
                started_at: 10,
                samples: 0,
                scans: 0,
                detected: false,
                message: None,
            };
            db.save(&mut entry, None).unwrap();
            db.save(&mut entry, None).unwrap();
            let mut s = State {
                archive: Some(db.clone()),
                records: db.records().unwrap(),
                ..State::default()
            };
            s.ui.language = language;
            s.load_projects();
            let mut rt = Runtime::new(
                s,
                |s: &State, cx| {
                    let t = crate::workbench::theme(s.ui, cx.system_dark());
                    i18n::render(s.ui.language, || {
                        el().w_full()
                            .h_full()
                            .child(super::super::view(s, t, None).w_full().key("runs-dock"))
                            .children(super::super::overlay(s, t, cx))
                    })
                },
                (222., 1100.),
                Env::new(dark, 1.),
            );
            rt.frame(0.);
            assert!(rt.find("project-editor").is_none());
            assert!(rt.find("project-switch").is_none());
            assert!(rt.find("project-clear").is_none());
            assert!(rt.find("new-analysis").is_some());
            assert!(rt.find("archive-search").is_none());
            assert!(rt.find("recording-groups").is_none());
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "archive-group");
            assert!(rt.find("recording-toggle-2").is_some());
            assert!(rt.find("recording-toggle-1").is_none());
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "project-new");
            rt.update(|s, _| s.projects.name = TextEdit::new("北站"));
            rt.frame(0.02);
            tap(&mut rt, "project-save");
            assert_eq!(rt.state.projects.catalog.names[&1], "北站");
            tap(&mut rt, "recording-project-2");
            tap(&mut rt, "project-target-1");
            tap(&mut rt, "project-save");
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "project-select-1");
            assert!(rt.find("record-1").is_some());
            tap(&mut rt, "project-add-recording");
            tap(&mut rt, "run-more-1");
            tap(&mut rt, "run-edit-1");
            assert_eq!(rt.state.projects.destination, Some(1));
            tap(&mut rt, "project-save");
            assert!(rt.state.projects.scope == Scope::Project(1));
            tap(&mut rt, "run-more-2");
            tap(&mut rt, "run-favorite-2");
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "archive-favorites");
            assert!(rt.find("record-1").is_none());
            tap(&mut rt, "run-more-2");
            tap(&mut rt, "run-edit-2");
            rt.update(|s, _| {
                s.projects.name = TextEdit::new("Signal");
                s.projects.note = TextEdit::new("Test note");
            });
            rt.frame(0.02);
            tap(&mut rt, "project-save");
            assert_eq!(rt.state.projects.run_name(2), Some("Signal"));
            assert!(rt.state.history().is_none());
            tap(&mut rt, "archive-find");
            for key in [
                "record-2",
                "run-more-2",
                "run-starred-2",
                "record-status-2",
                "record-time-2",
                "archive-search",
                "project-clear",
                "archive-clear-filters",
            ] {
                let elements = rt.elements();
                let mut matching = elements.iter().filter(|el| el.key.as_deref() == Some(key));
                let [x, _, width, _] = matching.next().unwrap().rect;
                assert!(matching.next().is_none(), "duplicate {key}");
                assert!(
                    x >= 0. && width > 0. && x + width <= 222.5,
                    "{key} {x} {width}"
                );
            }
            let elements = rt.elements();
            let mut end = 0.;
            for key in [
                "record-name-2",
                "run-starred-2",
                "record-status-2",
                "record-time-2",
                "run-more-2",
            ] {
                let e = elements
                    .iter()
                    .find(|el| el.key.as_deref() == Some(key))
                    .unwrap();
                assert!(
                    e.rect[0] >= end && e.visible[2] == e.rect[2],
                    "{key}: {e:?}"
                );
                end = e.rect[0] + e.rect[2];
            }
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "archive-group");
            assert!(rt.find("recording-groups").is_none());
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "archive-failed");
            rt.update(|s, _| s.archive_query = TextEdit::new("Signal"));
            rt.frame(0.2);
            tap(&mut rt, "project-clear");
            assert!(rt.state.projects.scope == Scope::All);
            assert!(rt.state.projects.favorites);
            assert_eq!(rt.state.archive_filter, Some(Outcome::Failed));
            assert_eq!(rt.state.archive_query.text, "Signal");
            assert!(rt.find("project-clear").is_none());
            assert!(rt.find("record-1").is_none());
            tap(&mut rt, "record-2");
            assert_eq!(rt.state.history().unwrap().entry.id, 2);
            assert!(rt.find("runs-copy-settings").is_none());
        }
    }
}

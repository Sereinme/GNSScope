use super::*;
use crate::Source;
use crate::projects::{Editor, Recording, Scope};
use std::collections::BTreeMap;

pub(super) fn source_detail(source: &Source) -> String {
    match source {
        Source::File { path, .. } => format!("{} · {}", path.display(), source.format()),
        _ => source_title(source),
    }
}

pub(super) fn run_help(s: &State, record: &Record) -> String {
    let id = record.id;
    let mut help = format!(
        "{} #{id} · {}\n{} · {}",
        i18n::tr("Open replay"),
        record.settings.signal.title(),
        source_detail(&record.source),
        record.date()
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
        return dated(s, t, &entries[..entries.len().min(s.archive_limit)]);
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
        let mut toggle = row()
            .key(format!("recording-toggle-{id}"))
            .role("button")
            .label(&detail)
            .help(&detail)
            .expanded(!closed)
            .focusable(true)
            .focus_ring(1., 0., t.cyan)
            .cursor(Cursor::Pointer)
            .radius(CONTROL_RADIUS)
            .hover(t.ink.alpha(0.08))
            .center_y()
            .gap(ITEM_GAP)
            .min_w(0.)
            .grow(1.)
            .w(0.)
            .h(CONTROL_SIZE)
            .child(super::super::icons::disclosure(closed, t))
            .child(
                literal(title, UI_DETAIL, t.ink)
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
        let toggle = toggle.child(
            literal(
                group.runs.len().to_string(),
                UI_DETAIL.features("'tnum' 1"),
                t.muted,
            )
            .px(ITEM_GAP)
            .h(16.)
            .radius(CONTROL_RADIUS)
            .fill(t.ink.alpha(0.06)),
        );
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
        list = list.child(
            col().gap(ITEM_GAP).child(
                row()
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
                    )),
            ),
        );
        if !closed {
            list = list.child(dated(s, t, &group.runs));
        }
    }
    list
}

fn dated(s: &State, t: Theme, records: &[&Record]) -> El {
    let mut list = col();
    let mut last_day = String::new();
    for record in records {
        let date = record.date();
        let (day, time) = date.split_once(" · ").unwrap_or((&date, ""));
        if day != last_day {
            list = list.child(
                literal(day, NAV_DETAIL, t.quiet)
                    .px(RELATED_GAP)
                    .pt(if last_day.is_empty() {
                        ITEM_GAP
                    } else {
                        RELATED_GAP
                    })
                    .pb(ITEM_GAP),
            );
            last_day = day.to_owned();
        }
        list = list.child(record_row(s, record, time, t));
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
                            .child(super::super::view(s, t).w_full().key("runs-dock"))
                            .children(super::super::overlay(s, t, cx))
                    })
                },
                (222., 1100.),
                Env::new(dark, 1.),
            );
            rt.frame(0.);
            assert!(rt.find("project-editor").is_none());
            assert!(rt.find("new-analysis").is_some());
            assert!(rt.find("archive-search").is_none());
            assert!(rt.find("recording-groups").is_none());
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "archive-group");
            assert!(rt.find("recording-toggle-2").is_some());
            assert!(rt.find("recording-toggle-1").is_none());
            tap(&mut rt, "project-switch");
            tap(&mut rt, "project-new");
            rt.update(|s, _| s.projects.name = TextEdit::new("北站"));
            rt.frame(0.02);
            tap(&mut rt, "project-save");
            assert_eq!(rt.state.projects.catalog.names[&1], "北站");
            tap(&mut rt, "recording-project-2");
            tap(&mut rt, "project-target-1");
            tap(&mut rt, "project-save");
            tap(&mut rt, "project-switch");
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
                "archive-search",
                "project-switch",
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
            tap(&mut rt, "archive-filters");
            tap(&mut rt, "archive-group");
            assert!(rt.find("recording-groups").is_none());
            tap(&mut rt, "record-2");
            assert_eq!(rt.state.history().unwrap().entry.id, 2);
            assert!(rt.find("runs-copy-settings").is_none());
        }
    }
}

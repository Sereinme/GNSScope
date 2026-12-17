use super::*;
use crate::archive::{Outcome, test_directory};
use gnss_core::io::IqFormat;
use rusqlite::Connection;

fn record(source: Source) -> Record {
    Record {
        id: 0,
        source,
        settings: crate::demo::settings(),
        outcome: Outcome::Cancelled,
        started_at: 1000,
        samples: 0,
        scans: 0,
        detected: false,
        message: None,
    }
}

fn fixture() -> (State, Connection) {
    let path = test_directory("projects").join("library.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    let file = |path: &str, format| Source::File {
        path: path.into(),
        format,
    };
    for source in [
        file("/north/pass.iq", IqFormat::Int8),
        file("/north/pass.iq", IqFormat::Int8),
        file("/south/pass.iq", IqFormat::Int8),
        file("/north/pass.iq", IqFormat::Int16),
        Source::Reference,
        Source::Zero,
        Source::Demo,
    ] {
        db.save(&mut record(source), None).unwrap();
    }
    let run = crate::demo::run();
    let mut demo = record(Source::Demo);
    demo.outcome = Outcome::Complete;
    demo.samples = run.samples;
    demo.scans = run.scans;
    db.save(&mut demo, Some(&run)).unwrap();
    let mut state = State {
        records: db.records().unwrap(),
        archive: Some(db),
        ..State::default()
    };
    state.load_projects();
    (state, Connection::open(path).unwrap())
}

fn save(s: &mut State, editor: Editor, name: &str, project: Option<i64>) {
    s.edit_project_item(editor);
    s.projects.name = TextEdit::new(name.to_owned());
    s.projects.destination = project;
    s.save_project_item();
    assert!(s.projects.failure.is_none(), "{:?}", s.projects.failure);
}

fn assignment(s: &State, id: i64) -> Option<i64> {
    s.projects
        .project(s.records.iter().find(|r| r.id == id).unwrap())
}

#[test]
fn project_recording_and_run_edits_round_trip_without_touching_history() {
    let (mut s, db) = fixture();
    let snapshot = || {
        db.query_row(
            "SELECT settings, snapshot FROM analysis_runs WHERE id=8",
            [],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .unwrap()
    };
    let before = snapshot();
    db.execute_batch("CREATE TRIGGER immutable_runs BEFORE UPDATE ON analysis_runs BEGIN SELECT RAISE(ABORT,'immutable'); END;").unwrap();
    save(&mut s, Editor::Project(None), "Trial", None);
    save(&mut s, Editor::Project(Some(1)), "北站", None);
    save(&mut s, Editor::Project(None), "Other", None);
    save(&mut s, Editor::Recording(1), "", Some(1));
    assert_eq!(assignment(&s, 2), Some(1));
    for id in 3..=8 {
        assert_eq!(assignment(&s, id), None);
    }
    let mut later = s.records.iter().find(|r| r.id == 1).unwrap().clone();
    later.id = 99;
    assert_eq!(s.projects.project(&later), Some(1));
    save(&mut s, Editor::Run(2), "pass B", Some(2));
    save(&mut s, Editor::Recording(8), "", Some(1));
    assert_eq!(assignment(&s, 7), Some(1));
    assert_eq!(assignment(&s, 5), None);
    assert_eq!(assignment(&s, 6), None);
    s.edit_project_item(Editor::Run(8));
    s.projects.name.text = "  Settings  ".into();
    s.projects.note = TextEdit::new("Antenna B\n雨天");
    s.save_project_item();
    s.toggle_run_favorite(8);
    s.projects = Projects::default();
    s.load_projects();
    assert_eq!(assignment(&s, 1), Some(1));
    assert_eq!(assignment(&s, 2), Some(2));
    assert_eq!(s.projects.run_name(8), Some("Settings"));
    assert_eq!(s.projects.run_name(7), None);
    s.project_scope(Scope::Project(1));
    s.projects.favorites = true;
    for q in ["北站", "settings", "antenna", "雨天", "#8"] {
        assert!(s.projects.matches(&s.records[0], q));
    }
    assert!(!s.projects.matches(&s.records[1], ""));
    s.projects.favorites = false;
    assert!(s.projects.matches(s.records.last().unwrap(), "/north/"));
    save(&mut s, Editor::Run(8), "", None);
    assert_eq!(assignment(&s, 8), None);
    assert_eq!(s.projects.run_name(8), None);
    save(&mut s, Editor::Recording(1), "", None);
    s.load_projects();
    for id in [1, 2, 8] {
        assert_eq!(assignment(&s, id), None);
    }
    assert_eq!(assignment(&s, 7), Some(1));
    assert_eq!(snapshot(), before);
    assert_eq!(s.archive.as_ref().unwrap().records().unwrap().len(), 8);
}

#[test]
fn bad_metadata_is_isolated_and_failed_saves_retain_the_editor() {
    let (mut s, db) = fixture();
    save(&mut s, Editor::Project(None), "Testing", None);
    s.edit_project_item(Editor::Project(None));
    for name in ["  ", "TESTING", "line\nbreak"] {
        s.projects.name = TextEdit::new(name);
        s.save_project_item();
        assert!(s.projects.failure.is_some());
        assert_eq!(s.projects.name.text, name);
    }
    save(&mut s, Editor::Run(2), "valid", Some(1));
    db.execute_batch("INSERT INTO run_details VALUES (1, X'FF', '', 0);")
        .unwrap();
    s.load_projects();
    assert_eq!(s.projects.catalog.skipped, 1);
    assert_eq!(s.projects.run_name(2), Some("valid"));
    s.toggle_run_favorite(1);
    assert!(!s.projects.favorite(1));
    s.edit_project_item(Editor::Run(2));
    s.projects.name.text = "unsaved".into();
    s.projects.destination = Some(9999);
    s.save_project_item();
    assert!(s.projects.failure.is_some());
    assert!(s.projects.editor.is_some());
    assert_eq!(s.projects.name.text, "unsaved");
    s.load_projects();
    assert_eq!(s.projects.run_name(2), Some("valid"));
    assert_eq!(assignment(&s, 2), Some(1));
}

#[test]
fn existing_library_gains_empty_project_tables_without_rewriting_runs() {
    let path = test_directory("pre-projects").join("library.sqlite3");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let old = Connection::open(&path).unwrap();
    old.execute_batch(
        "CREATE TABLE analysis_runs (id INTEGER PRIMARY KEY, source TEXT, outcome TEXT,
         started_at INTEGER, samples INTEGER, scans INTEGER, detected INTEGER, message TEXT,
         snapshot TEXT, settings TEXT);
         INSERT INTO analysis_runs VALUES (27, '\"Demo\"', 'Failed', 0, 0, 0, 0, 'legacy', NULL, NULL);
         CREATE TRIGGER no_rewrite BEFORE UPDATE ON analysis_runs BEGIN SELECT RAISE(ABORT,'immutable'); END;",
    ).unwrap();
    let schema = || {
        old.query_row(
            "SELECT sql FROM sqlite_schema WHERE name='analysis_runs'",
            [],
            |r| r.get::<_, String>(0),
        )
        .unwrap()
    };
    let before = schema();
    let archive = Archive::at(path.clone()).unwrap();
    assert!(archive.project_catalog().unwrap().names.is_empty());
    let details = Details {
        favorite: true,
        ..Details::default()
    };
    archive.write_run_details(27, &details, None).unwrap();
    let reopened = Archive::at(path).unwrap();
    assert_eq!(schema(), before);
    assert_eq!(reopened.project_catalog().unwrap().details[&27], details);
    let records = reopened.records().unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].message.as_deref(), Some("legacy"));
}

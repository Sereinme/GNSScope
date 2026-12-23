use super::*;

fn library() -> (Archive, [i64; 3]) {
    let db = Archive::at(archive::test_directory("run-tabs").join("runs.sqlite3")).unwrap();
    let ids = std::array::from_fn(|_| record(&db));
    (db, ids)
}

fn ids(s: &State) -> Vec<i64> {
    s.run_tab_ids().collect()
}

#[test]
fn run_names_disambiguate_visible_duplicates_and_survive_keyboard_menu_focus() {
    let (db, [a, b, c]) = library();
    for (id, name) in [(a, "北站"), (b, "北站"), (c, "Antenna check")] {
        db.write_run_details(
            id,
            &crate::projects::Details {
                name: name.into(),
                ..Default::default()
            },
            None,
        )
        .unwrap();
    }
    let mut s = restart(&db);
    s.load_projects();
    s.test_open_replay(a);
    s.select(40);
    let mut rt = runtime_state((1568., 900.), s);
    let title =
        |rt: &Runtime<State>, id| find(rt, None, &format!("record-name-{id}")).text.unwrap();
    assert_eq!(title(&rt, a), "北站 · #1");
    assert_eq!(title(&rt, b), "北站 · #2");
    assert_eq!(title(&rt, c), "Antenna check");
    let help = find(&rt, None, "record-1").help.unwrap();
    assert!(help.contains("#1") && help.contains(&rt.state.history().unwrap().entry.date()));
    let before = find(&rt, None, "record-name-1").rect;
    assert_eq!(find(&rt, None, "run-more-1").opacity, 0.);
    rt.update(|_, tx| tx.focus("record-1", true));
    frame(&mut rt);
    assert_eq!(find(&rt, None, "run-more-1").opacity, 1.);
    assert_eq!(find(&rt, None, "record-time-1").opacity, 0.);
    send(&mut rt, Key::Tab);
    assert_eq!(rt.presented_focus_key(), Some("run-more-1"));
    send(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.presented_focus_key(), Some("run-favorite-1"));
    send(&mut rt, Key::Enter);
    assert!(rt.state.projects.favorite(a));
    assert_eq!(find(&rt, None, "record-name-1").rect, before);
    assert!(!rt.state.transport.playing);
    tap(&mut rt, "archive-filters");
    tap(&mut rt, "archive-favorites");
    assert_eq!(title(&rt, a), "北站");
    send(&mut rt, Key::Command('f'));
    send(&mut rt, Key::Text("#1".into()));
    assert_eq!(title(&rt, a), "北站 · #1");
    assert_eq!(
        (rt.state.completed_run_id(), rt.state.cursor()),
        (Some(a), 40)
    );
}

#[test]
fn sidebar_sections_collapse_independently_and_keyboard_jumps_keep_the_satellite() {
    let (db, [a, _, _]) = library();
    let mut s = restart(&db);
    s.test_open_replay(a);
    s.select(40);
    s.queue.push_back((Source::Demo, demo::settings()));
    let mut rt = runtime_state((1568., 900.), s);
    tap(&mut rt, "queue-toggle");
    tap(&mut rt, "archive-toggle");
    assert!(rt.find("queue-open-0").is_none() && rt.find("record-1").is_none());
    assert!(rt.find("jump-LOSS").is_some());
    rt.update(|_, tx| tx.focus("landmarks-toggle", true));
    frame(&mut rt);
    send(&mut rt, Key::Text(" ".into()));
    assert!(rt.find("jump-LOSS").is_none() && !rt.state.transport.playing);
    send(&mut rt, Key::Command('f'));
    assert!(rt.find("record-1").is_some());
    send(&mut rt, Key::Escape);
    assert!(rt.find("queue-open-0").is_none() && rt.find("jump-LOSS").is_none());
    assert_eq!(rt.state.cursor_ms(), 4000);
    tap(&mut rt, "landmarks-toggle");
    for (jump, key, ms) in [
        ("jump-LOSS", Key::Enter, 5200),
        ("jump-REACQ", Key::Text(" ".into()), 6400),
    ] {
        rt.update(move |_, tx| tx.focus(jump, true));
        frame(&mut rt);
        send(&mut rt, key);
        assert_eq!((rt.state.cursor_ms(), rt.state.focus_prn), (ms, Some(16)));
        assert!(!rt.state.transport.playing);
    }
    assert_eq!(rt.state.completed_run_id(), Some(a));
    assert_eq!(rt.state.queue.len(), 1);
    tap(&mut rt, "queue-toggle");
    rt.update(|_, tx| tx.focus("queue-open-0", true));
    frame(&mut rt);
    send(&mut rt, Key::Text(" ".into()));
    assert!(matches!(rt.state.selection, Selection::Queued(0)));
    assert!(!rt.state.transport.playing);
}

#[test]
fn search_opens_from_a_hidden_sidebar_and_escape_keeps_filters_and_replay() {
    for (width, height) in [(540., 520.), (1080., 760.), (1568., 900.)] {
        let (db, [a, b, _]) = library();
        let mut s = restart(&db);
        s.test_open_replay(a);
        s.select(25);
        s.toggle_run_favorite(b);
        s.projects.favorites = true;
        s.archive_filter = Some(Outcome::Complete);
        s.panels.history_closed = true;
        s.runs_open = false;
        if width == 1568. {
            s.toggle_focus_layout();
        }
        let mut rt = runtime_state((width, height), s);
        assert!(rt.find("archive-search").is_none());
        send(&mut rt, Key::Command('f'));
        assert_eq!(rt.presented_focus_key(), Some("archive-search"));
        assert!(rt.find("archive-find").is_none());
        assert!(rt.find("record-2").is_some());
        send(&mut rt, Key::Text("#1".into()));
        assert!(rt.find("archive-empty").is_some());
        tap(&mut rt, "archive-filters");
        send(&mut rt, Key::Escape);
        assert_eq!(rt.presented_focus_key(), Some("archive-filters"));
        assert_eq!(rt.state.archive_query.text, "#1");
        send(&mut rt, Key::Escape);
        assert_eq!(rt.presented_focus_key(), Some("archive-find"));
        assert!(rt.state.archive_query.text.is_empty());
        assert!(rt.find("archive-search").is_none());
        assert!(rt.find("record-1").is_none() && rt.find("record-2").is_some());
        assert!(rt.state.projects.favorites);
        assert_eq!(rt.state.archive_filter, Some(Outcome::Complete));
        send(&mut rt, Key::Text(" ".into()));
        assert_eq!(rt.presented_focus_key(), Some("archive-search"));
        tap(&mut rt, "archive-close-search");
        tap(&mut rt, "archive-clear-filters");
        assert!(rt.find("record-1").is_some());
        assert!(!rt.state.transport.playing);
        assert_eq!(
            (rt.state.completed_run_id(), rt.state.cursor()),
            (Some(a), 25)
        );
    }
}

#[test]
fn searching_and_pausing_replay_leave_the_background_job_under_its_own_control() {
    let (db, [a, _, _]) = library();
    let mut s = restart(&db);
    s.test_open_replay(a);
    s.select(25);
    s.source = Some(Source::Zero);
    s.status = crate::Status::Running;
    let mut rt = runtime_state((1568., 900.), s);
    tap(&mut rt, "play");
    send(&mut rt, Key::Command('f'));
    send(&mut rt, Key::Text("#2".into()));
    assert!(rt.state.transport.playing && !rt.state.paused);
    send(&mut rt, Key::Escape);
    tap(&mut rt, "runs-pause");
    assert!(rt.state.transport.playing && rt.state.paused);
    tap(&mut rt, "play");
    assert!(!rt.state.transport.playing && rt.state.paused);
    tap(&mut rt, "runs-pause");
    assert!(!rt.state.transport.playing && !rt.state.paused);
    assert!(rt.state.busy() && rt.state.completed_run_id() == Some(a));
}

#[test]
fn run_search_and_menus_yield_to_project_edits_and_stay_out_of_an_empty_library() {
    let mut empty = runtime_state((1568., 900.), preview());
    send(&mut empty, Key::Command('f'));
    for key in [
        "archive-find",
        "archive-filters",
        "archive-search",
        "archive-toggle",
    ] {
        assert!(empty.find(key).is_none());
    }
    let (db, _) = library();
    let mut rt = runtime_state((1568., 900.), restart(&db));
    tap(&mut rt, "archive-find");
    send(&mut rt, Key::Text("#2".into()));
    tap(&mut rt, "project-switch");
    send(&mut rt, Key::Up);
    assert_eq!(rt.presented_focus_key(), Some("project-new"));
    send(&mut rt, Key::Enter);
    assert_eq!(rt.presented_focus_key(), Some("config-project-name"));
    send(&mut rt, Key::Command('f'));
    assert_eq!(rt.presented_focus_key(), Some("config-project-name"));
    send(&mut rt, Key::Escape);
    assert!(rt.find("project-editor").is_none());
    assert_eq!(rt.state.archive_query.text, "#2");
    assert_eq!(rt.presented_focus_key(), Some("project-switch"));
    send(&mut rt, Key::Escape);
    assert!(rt.find("archive-search").is_none());
    rt.update(|_, tx| tx.focus("archive-filters", true));
    frame(&mut rt);
    send(&mut rt, Key::Enter);
    send(&mut rt, Key::Down);
    assert_eq!(rt.presented_focus_key(), Some("archive-complete"));
    send(&mut rt, Key::Enter);
    assert_eq!(rt.state.archive_filter, Some(Outcome::Complete));
    assert_eq!(rt.presented_focus_key(), Some("archive-filters"));
}

#[test]
fn queued_draft_has_one_copy_action_and_one_file_picker_in_each_layout() {
    let toggle_config = |rt: &mut Runtime<State>| {
        tap(rt, "nav-config");
        // The closing dock stays mounted and inert until its last drawn frame.
        for _ in 0..45 {
            rt.frame(1. / 60.);
        }
    };
    for (width, right) in [(540., false), (540., true), (1080., false), (1568., true)] {
        let mut s = preview();
        s.queue.push_back((Source::Demo, demo::settings()));
        s.dock = Dock::Runs;
        let mut rt = runtime_state((width, 760.), s);
        tap(&mut rt, "queue-open-0");
        if !right {
            toggle_config(&mut rt);
        }
        assert!(rt.find("runs-copy-settings").is_none());
        assert_eq!(rt.find("copy-config").is_some(), right, "width={width}");
        assert_eq!(rt.find("edit-copy").is_some(), !right);
        tap(&mut rt, if right { "copy-config" } else { "edit-copy" });
        assert!(matches!(rt.state.selection, Selection::Draft));
        assert_eq!(rt.state.queue.len(), 1);
        assert_eq!(rt.find("open-iq").is_some(), width < 1080.);
        assert_eq!(rt.find("choose-data").is_some(), width >= 1080.);
        rt.update(|s, _| s.draft_path = Some("recording.iq".into()));
        frame(&mut rt);
        assert!(rt.find("open-iq").is_some() && rt.find("choose-data").is_none());
        assert!(rt.find("start-analysis").is_some() && rt.find("launch-file").is_none());
        toggle_config(&mut rt);
        assert!(rt.find("choose-data").is_some() && rt.find("open-iq").is_none());
        assert!(rt.find("launch-file").is_some() && rt.find("start-analysis").is_none());
    }
}

#[test]
fn delete_record_menu_is_modal_keyboard_safe_and_keeps_the_other_tab() {
    for (width, height, language) in [
        (540., 520., preferences::Language::Chinese),
        (1568., 900., preferences::Language::English),
    ] {
        let (db, [a, b, c]) = library();
        db.remember("experiments.v1", r#"{"ids":[1,2],"base":1}"#)
            .unwrap();
        let mut s = restart(&db);
        s.restore_experiments();
        s.test_open_replay(b);
        s.select(31);
        s.test_open_replay(a);
        s.ui.language = language;
        s.dock = Dock::Runs;
        s.archive_query = rune::TextEdit::new("#1");
        s.projects.group_recordings = width != 540.;
        let mut rt = runtime_state((width, height), s);
        assert!(rt.find("run-delete-1").is_none());
        rt.update(|_, tx| tx.focus("run-more-1", true));
        frame(&mut rt);
        send(&mut rt, Key::Enter);
        assert_eq!(rt.presented_focus_key(), Some("run-favorite-1"));
        send(&mut rt, Key::Escape);
        assert_eq!(rt.presented_focus_key(), Some("run-more-1"));
        send(&mut rt, Key::Enter);
        assert!(find(&rt, None, "record-1").inert);
        let [x, y, w, h] = find(&rt, None, "run-actions").rect;
        assert!(x >= 0. && y >= 44. && x + w <= width && y + h <= height);
        send(&mut rt, Key::Up);
        assert_eq!(rt.presented_focus_key(), Some("run-delete-1"));
        send(&mut rt, Key::Enter);
        assert_eq!(rt.presented_focus_key(), Some("run-delete-cancel"));
        assert!(find(&rt, None, "record-1").inert);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref().is_some_and(|text| text.contains("IQ")) && !e.inert)
        );
        send(&mut rt, Key::Enter);
        assert_eq!(rt.presented_focus_key(), Some("run-more-1"));
        tap(&mut rt, "run-more-1");
        tap(&mut rt, "run-delete-1");
        send(&mut rt, Key::Escape);
        assert_eq!(rt.state.completed_run_id(), Some(a));
        assert!(rt.state.loading_replay().is_none());
        assert_eq!(db.records().unwrap().len(), 3);
        tap(&mut rt, "run-more-1");
        tap(&mut rt, "run-delete-1");
        tap(&mut rt, "run-delete-confirm");
        assert!(rt.state.run_menu.is_none());
        assert_eq!(rt.state.archive_query.text, "#1");
        assert_eq!(ids(&rt.state), [c, b]);
        assert_eq!(db.records().unwrap().len(), 2);
        let prefs: serde_json::Value =
            serde_json::from_str(&db.preference("experiments.v1").unwrap().unwrap()).unwrap();
        assert_eq!(prefs["ids"], serde_json::json!([b]));
        assert_eq!(prefs["base"], b);
        rt.state.finish_session();
        let restored = restart(&db);
        assert_eq!(ids(&restored), [c, b]);
        assert_eq!(restored.completed_run_id(), Some(b));
        assert_eq!(restored.cursor(), 31);
    }
}

#[test]
fn deleting_the_last_run_clears_search_and_returns_focus_to_a_visible_control() {
    for width in [540., 1568.] {
        let db =
            Archive::at(archive::test_directory("delete-search").join("runs.sqlite3")).unwrap();
        let id = record(&db);
        let mut s = restart(&db);
        s.test_open_replay(id);
        s.toggle_run_favorite(id);
        s.projects.favorites = true;
        s.archive_filter = Some(Outcome::Complete);
        s.dock = Dock::Runs;
        let mut rt = runtime_state((width, 760.), s);
        tap(&mut rt, "archive-find");
        send(&mut rt, Key::Text("#1".into()));
        tap(&mut rt, "run-more-1");
        tap(&mut rt, "run-delete-1");
        tap(&mut rt, "run-delete-confirm");
        assert!(rt.state.records.is_empty() && rt.state.archive_query.text.is_empty());
        assert!(rt.state.archive_filter.is_none() && !rt.state.projects.favorites);
        if width == 540. {
            assert_eq!(rt.presented_focus_key(), Some("nav-runs"));
            tap(&mut rt, "nav-runs");
        } else {
            assert_eq!(rt.presented_focus_key(), Some("new-analysis"));
        }
        assert!(rt.find("archive-empty").is_some());
        assert!(rt.find("archive-search").is_none() && rt.find("archive-filters").is_none());
    }
}

#[test]
fn delete_record_retries_after_a_busy_write_without_switching_replay() {
    let path = archive::test_directory("delete-retry").join("runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    let a = record(&db);
    let b = record(&db);
    let mut s = restart(&db);
    s.test_open_replay(a);
    let mut rt = runtime_state((1568., 900.), s);
    tap(&mut rt, "view-compare");
    tap(&mut rt, "pin-baseline");
    rt.update(move |s, _| {
        s.test_open_replay(b);
        s.select(18);
    });
    frame(&mut rt);
    let writer = rusqlite::Connection::open(path).unwrap();
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    tap(&mut rt, "run-more-1");
    tap(&mut rt, "run-delete-1");
    tap(&mut rt, "run-delete-confirm");
    assert!(rt.find("run-delete-error").is_some());
    assert_eq!(rt.presented_focus_key(), Some("run-delete-cancel"));
    assert!(rt.state.reference.is_some());
    assert_eq!(rt.state.completed_run_id(), Some(b));
    assert_eq!(db.records().unwrap().len(), 2);
    writer.execute_batch("ROLLBACK").unwrap();
    tap(&mut rt, "run-delete-confirm");
    assert!(rt.state.archive_error.is_none() && rt.state.run_menu.is_none());
    assert!(rt.state.reference.is_none());
    assert_eq!(rt.state.completed_run_id(), Some(b));
    assert_eq!(rt.state.cursor(), 18);
    assert_eq!(ids(&rt.state), [b]);
    assert_eq!(db.records().unwrap().len(), 1);
}

#[test]
fn delete_record_while_busy_keeps_receiver_and_queue_selection_independent() {
    let (db, [a, _, _]) = library();
    let mut s = restart(&db);
    s.test_open_replay(a);
    s.source = Some(Source::Zero);
    s.status = crate::Status::Running;
    s.processed = 1234;
    s.queue.push_back((Source::Demo, demo::settings()));
    s.queue.push_back((Source::Reference, demo::settings()));
    s.archive_query = rune::TextEdit::new("#1");
    let mut rt = runtime_state((1568., 900.), s);
    tap(&mut rt, "queue-more-1");
    assert!(!find(&rt, None, "queue-down-1").focusable);
    tap(&mut rt, "queue-up-1");
    assert!(matches!(rt.state.queue[0].0, Source::Reference));
    assert_eq!(rt.state.completed_run_id(), Some(a));
    tap(&mut rt, "queue-more-1");
    tap(&mut rt, "queue-remove-1");
    assert_eq!(rt.state.queue.len(), 1);
    tap(&mut rt, "run-more-1");
    tap(&mut rt, "run-delete-1");
    tap(&mut rt, "run-delete-confirm");
    assert_eq!(db.records().unwrap().len(), 2);
    assert!(rt.state.busy());
    assert_eq!(rt.state.processed, 1234);
    assert!(matches!(rt.state.source, Some(Source::Zero)));
    assert!(matches!(rt.state.queue[0].0, Source::Reference));
    assert_eq!(rt.state.queue.len(), 1);
    tap(&mut rt, "queue-more-0");
    rt.update(|s, _| {
        s.status = crate::Status::Complete;
        s.next_job();
    });
    frame(&mut rt);
    assert!(rt.state.run_menu.is_none() && rt.find("queue-remove-0").is_none());
}

#[test]
fn delete_record_clears_latest_even_for_a_summary_and_leaves_a_draft() {
    for outcome in [Outcome::Complete, Outcome::Cancelled, Outcome::Failed] {
        let db =
            Archive::at(archive::test_directory("latest-remove").join("runs.sqlite3")).unwrap();
        let run = demo::run();
        let mut record = Record {
            id: 0,
            source: Source::Demo,
            settings: demo::settings(),
            outcome,
            started_at: 0,
            samples: run.samples,
            scans: run.scans,
            detected: false,
            message: None,
        };
        let data = (outcome == Outcome::Complete).then_some(run);
        db.save(&mut record, data.as_ref()).unwrap();
        let mut s = State {
            archive: Some(db.clone()),
            records: db.records().unwrap(),
            source: Some(Source::Demo),
            latest_record: Some(record.id),
            run: data,
            selection: Selection::Latest,
            status: match outcome {
                Outcome::Complete => crate::Status::Complete,
                Outcome::Cancelled => crate::Status::Cancelled,
                Outcome::Failed => crate::Status::Error("oops".into()),
            },
            ..Default::default()
        };
        s.save_workspace();
        db.delete_record(&record).unwrap();
        s.forget_record(record.id);
        assert!(s.latest_record.is_none() && s.source.is_none() && s.run.is_none());
        assert!(s.records.is_empty() && ids(&s).is_empty());
        assert!(matches!(s.selection, Selection::Draft));
        assert!(restart(&db).preview);
    }
}

#[test]
fn update_aborts_before_quit_if_saving_the_current_view_fails() {
    let path = archive::test_directory("update-save-failure").join("runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    record(&db);
    let mut s = restart(&db);
    s.select(10);
    s.save_workspace();
    let writer = rusqlite::Connection::open(path).unwrap();
    writer
        .execute_batch(
            "CREATE TRIGGER fail_save BEFORE INSERT ON workbench_preferences
        BEGIN SELECT RAISE(ABORT, 'full disk'); END;",
        )
        .unwrap();
    // An in-progress scrub has moved the cursor without committing navigation.
    s.seek(24);
    assert!(s.archive_error.is_none());
    assert!(!s.can_restart());
    assert!(s.archive_error.is_some() && !s.replays.closed);
    assert_eq!(s.cursor(), 24);
    writer.execute_batch("DROP TRIGGER fail_save").unwrap();
    s.archive_error = None;
    assert!(s.can_restart());
    assert_eq!(restart(&db).cursor(), 24);
}

#[test]
fn tab_changes_during_a_snapshot_commit_flush_the_latest_view() {
    let path = archive::test_directory("tabs-during-commit").join("runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    record(&db);
    let mut s = restart(&db);
    let mut writer = rusqlite::Connection::open(path).unwrap();
    let tx = writer
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .unwrap();
    s.status = crate::Status::Running;
    for cursor in [12, 24] {
        s.select(cursor);
        s.save_workspace();
        assert!(s.archive_error.is_none());
    }
    tx.commit().unwrap();
    s.status = crate::Status::Complete;
    s.flush_deferred_tabs();
    assert_eq!(restart(&db).cursor(), 24);
}

#[test]
fn three_tabs_restore_in_order_with_independent_panes_events_and_transport() {
    let (db, [a, b, c]) = library();
    let mut s = restart(&db);
    assert_eq!(ids(&s), [c]);
    s.select(54);
    s.open_single_tracking(31);
    s.open_other(Page::Position, Some(16), false, None);
    s.diagnostics.set_tracking_metric(1);
    s.pane_diagnostics_mut(Side::Left).set_tracking_metric(2);
    s.transport.level = 4;
    s.transport.metric = actions::Metric::Cn0;
    s.transport.anchor = Some(3100);
    s.transport.events.kind = Some("LOSS".into());
    s.transport.events.satellite = actions::EventSatellite::Prn(16);
    s.transport.events.raw = true;
    s.set_event_log(true);
    let expected = s.capture_session(c);
    assert_ne!(expected.measurement.right, Some(expected.measurement.left));
    s.test_open_replay(a);
    assert_eq!(s.page, Page::Overview);
    assert!(!s.split() && !s.transport.event_log && !s.transport.events.raw);
    assert_eq!(s.capture_session(a).measurement, Measurement::default());
    s.open_single_tracking(16);
    s.select(19);
    let other = s.capture_session(a);
    s.test_open_replay(b);
    s.choose_page(Page::Acquisition);
    s.select(66);
    s.test_open_replay(c);
    assert_eq!(s.capture_session(c), expected);
    assert_eq!(s.transport.events.kind.as_deref(), Some("LOSS"));
    assert_eq!(
        s.transport.events.satellite,
        actions::EventSatellite::Prn(16)
    );
    assert!(s.transport.events.raw);
    s.test_open_replay(a);
    s.open_replay(a);
    assert_eq!(s.capture_session(a), other);
    assert_eq!(ids(&s), [c, a, b]);
    s.finish_session();
    let mut restored = restart(&db);
    assert_eq!(ids(&restored), [c, a, b]);
    assert_eq!(restored.completed_run_id(), Some(a));
    assert_eq!(restored.capture_session(a), other);
    restored.test_open_replay(c);
    assert_eq!(restored.capture_session(c), expected);
    assert!(restored.transport.events.raw && !restored.transport.playing);
    restored.test_open_replay(b);
    assert_eq!((restored.page, restored.cursor()), (Page::Acquisition, 66));
    assert!(!restored.can_navigate(false));
}

#[test]
fn closing_tabs_chooses_right_then_left_and_remembers_an_empty_strip() {
    let (db, [a, b, c]) = library();
    let mut s = restart(&db);
    s.test_open_replay(a);
    s.test_open_replay(b);
    s.test_open_replay(a);
    s.close_run_tab(a);
    assert_eq!(ids(&s), [c, b]);
    assert_eq!(s.loading_replay(), Some(b));
    s.finish_session();
    let mut s = restart(&db);
    assert_eq!(s.completed_run_id(), Some(b));
    s.close_run_tab(b);
    assert_eq!(s.loading_replay(), Some(c));
    s.finish_session();
    let mut s = restart(&db);
    assert_eq!(s.completed_run_id(), Some(c));
    s.close_run_tab(c);
    assert!(s.display_run().is_none());
    assert!(ids(&s).is_empty());
    s.finish_session();
    let mut s = restart(&db);
    assert!(ids(&s).is_empty() && s.preview);
    assert_eq!(db.records().unwrap().len(), 3);
    s.test_open_replay(a);
    assert_eq!(ids(&s), [a]);
}

#[test]
fn pending_switch_can_be_cancelled_or_closed_and_draft_keeps_tabs_without_persistence() {
    let (db, [a, b, c]) = library();
    db.remember("interface", r#"{"restore_run":false}"#)
        .unwrap();
    let mut s = restart(&db);
    assert!(s.preview && ids(&s).is_empty());
    s.test_open_replay(a);
    s.select(23);
    s.test_open_replay(b);
    s.select(33);
    s.open_replay(a);
    s.open_replay(b);
    assert_eq!(s.loading_replay(), None);
    s.open_replay(a);
    s.close_run_tab(a);
    assert_eq!(s.loading_replay(), None);
    assert_eq!(s.completed_run_id(), Some(b));
    assert_eq!(ids(&s), [b]);
    s.open_replay(c);
    s.open_draft();
    assert!(matches!(s.selection, Selection::Draft));
    assert_eq!(ids(&s), [b]);
    s.test_open_replay(b);
    assert_eq!(s.cursor(), 33);
    s.finish_session();
    assert!(db.preference(PREFERENCE).unwrap().is_none());
}

#[test]
fn legacy_session_and_partial_tab_damage_keep_only_matching_views() {
    let path = archive::test_directory("damaged-tabs").join("runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    let [a, b, c]: [i64; 3] = std::array::from_fn(|_| record(&db));
    let mut s = restart(&db);
    s.select(73);
    let legacy = s.capture_session(c);
    db.remember(PREFERENCE, &serde_json::to_string(&legacy).unwrap())
        .unwrap();
    let mut s = restart(&db);
    assert_eq!(s.cursor(), 73);
    s.test_open_replay(a);
    s.select(11);
    s.test_open_replay(b);
    s.select(22);
    s.test_open_replay(a);
    s.finish_session();
    let mut json: serde_json::Value =
        serde_json::from_str(&db.preference(PREFERENCE).unwrap().unwrap()).unwrap();
    let tabs = json["tabs"].as_array_mut().unwrap();
    tabs.push(tabs[0].clone());
    let mut missing = tabs[0].clone();
    missing["run_id"] = 88.into();
    tabs.push(missing);
    tabs.push(serde_json::Value::Null);
    db.remember(PREFERENCE, &json.to_string()).unwrap();
    let connection = rusqlite::Connection::open(path).unwrap();
    connection
        .execute("UPDATE analysis_runs SET snapshot='{' WHERE id=?1", [a])
        .unwrap();
    let s = restart(&db);
    assert_eq!(ids(&s), [c, b]);
    assert_eq!(s.completed_run_id(), Some(b));
    assert_eq!(s.cursor(), 22);
}

#[test]
fn completed_latest_reuses_its_tab_after_queue_and_direct_sidebar_selection() {
    let (db, [a, _, c]) = library();
    let mut s = State {
        archive: Some(db.clone()),
        records: db.records().unwrap(),
        selection: Selection::Latest,
        latest_record: Some(c),
        source: Some(Source::Demo),
        active_settings: demo::settings(),
        run: Some(demo::run()),
        status: crate::Status::Complete,
        ..Default::default()
    };
    s.open_single_tracking(31);
    s.select(39);
    s.transport.level = 3;
    s.save_workspace();
    let latest = s.capture_session(c);
    s.queue.push_back((Source::Demo, demo::settings()));
    s.open_queue(0);
    s.remove_queued(0);
    assert_eq!(s.capture_session(c), latest);
    s.test_open_replay(a);
    s.select(75);
    s.cancel_replay();
    s.reset_cursor();
    s.selection = Selection::Latest;
    assert!(s.resume_latest_tab());
    assert!(!s.resume_latest_tab());
    assert_eq!(s.capture_session(c), latest);
    s.save_workspace();
    assert_eq!(ids(&s), [c, a]);
    s.test_open_replay(a);
    assert_eq!(s.cursor(), 75);
}

#[test]
fn overflow_controls_switch_to_a_cached_run_without_reordering() {
    let (db, [a, b, c]) = library();
    let d = record(&db);
    let mut s = restart(&db);
    for id in [a, b, c] {
        s.test_open_replay(id);
    }
    s.ui.language = preferences::Language::Chinese;
    s.source = Some(Source::Demo);
    s.active_settings = demo::settings();
    s.run = Some(demo::run());
    s.latest_record = Some(d);
    s.status = crate::Status::Complete;
    let mut rt = runtime_state((540., 520.), s);
    assert_eq!(
        find(&rt, None, "run-tabs-next").label.as_deref(),
        Some("下一个运行标签")
    );
    tap(&mut rt, "run-tabs-next");
    assert_eq!(ids(&rt.state), [d, a, b, c]);
    assert_eq!(rt.state.completed_run_id(), Some(d));
    assert!(rt.state.loading_replay().is_none());
    assert!(rt.state.history().unwrap().data.is_none());
    find(&rt, None, &format!("run-tab-active-{d}"));
    assert_eq!(rt.state.cursor_ms(), 4000);
}

#[test]
fn compact_run_tabs_keep_focus_navigation_separate_from_replay() {
    let (db, [a, b, c]) = library();
    let mut s = restart(&db);
    s.test_open_replay(a);
    s.test_open_replay(b);
    s.select(27);
    let mut rt = runtime_state((540., 520.), s);
    find(&rt, None, "analysis-views");
    find(&rt, None, "run-tabs");
    for id in [c, a, b] {
        for key in [format!("run-tab-{id}"), format!("run-tab-close-{id}")] {
            let element = find(&rt, None, &key);
            assert!(element.focusable && element.visible[2] > 0.);
        }
    }
    rt.update(|_, tx| tx.focus(format!("run-tab-{c}"), true));
    frame(&mut rt);
    send(&mut rt, Key::Right);
    let key = format!("run-tab-{a}");
    assert_eq!(rt.presented_focus_key(), Some(key.as_str()));
    assert_eq!(rt.state.cursor(), 27);
    send(&mut rt, Key::Text(" ".into()));
    assert_eq!(rt.state.loading_replay(), Some(a));
    assert!(!rt.state.transport.playing);
    tap(&mut rt, &format!("run-tab-{b}"));
    assert_eq!(rt.state.loading_replay(), None);
    tap(&mut rt, &format!("run-tab-close-{a}"));
    assert_eq!(ids(&rt.state), [c, b]);
    assert_eq!(rt.state.cursor(), 27);
}

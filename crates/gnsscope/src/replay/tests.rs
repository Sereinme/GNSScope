use super::*;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15);

#[test]
fn l5_failed_history_preserves_prior_view_and_retries_the_original_row() {
    use crate::l2c::{Epoch, Snapshot};
    use gnss_core::l5::{
        FS,
        archive::{DEFAULT_SPAN, Writer},
    };
    let (mut state, db) = fixture();
    let owner = state.archive.clone().unwrap();
    let library = std::path::PathBuf::from(db.path().unwrap());
    let archive_id = 42u64;
    let mut dir = library.as_os_str().to_owned();
    dir.push(format!(".l5-{archive_id}"));
    let dir = std::path::PathBuf::from(dir);
    let sample = FS / 5 + 3;
    let row = |t| Epoch {
        l5_health_policy: None,
        candidates: None,
        profile_grid: None,
        sample: t,
        processed_samples: t,
        status: "tracking".into(),
        channels: vec![],
        receiver_time: None,
        gps_time: None,
        solution: None,
        velocity: None,
    };
    let write_pair = |dir: &std::path::Path| {
        let mut events = Writer::create(dir, DEFAULT_SPAN).unwrap();
        let mut epochs = Writer::create(&dir.join("epochs"), DEFAULT_SPAN).unwrap();
        for t in [FS / 5, sample] {
            events
                .push(t, format!("{t},epoch,0,false\n").as_bytes())
                .unwrap();
            epochs
                .push(t, &serde_json::to_vec(&row(t)).unwrap())
                .unwrap();
        }
        events.finish(sample).unwrap();
        epochs.finish(sample).unwrap();
    };
    write_pair(&dir);
    let seal = |dir: &std::path::Path| {
        let bytes = std::fs::read(dir.join("complete")).unwrap();
        u64::from_le_bytes(bytes[40..].try_into().unwrap())
    };
    let mut run = Run {
        samples: sample as usize,
        l2c: Some(Box::new(Snapshot {
            l5: true,
            archive_id: Some(archive_id),
            seals: Some([seal(&dir), seal(&dir.join("epochs"))]),
            epochs: vec![row(sample)],
            ..Default::default()
        })),
        ..Default::default()
    };
    let mut record = Record {
        id: 0,
        source: Source::File {
            path: "offline.dat".into(),
            format: gnss_core::io::IqFormat::Int8,
        },
        settings: Settings {
            signal: crate::config::Signal::L5,
            sample_rate_hz: FS as usize,
            intermediate_frequency_hz: 0.,
            prn: 0,
            duration_ms: 0,
            auto_discover_colocated_nav: false,
            use_rinex_nav_environment: false,
            ..Default::default()
        },
        samples: sample as usize,
        started_at: 42,
        scans: 0,
        detected: false,
        outcome: Outcome::Complete,
        message: None,
    };
    assert!(!Archive::can_reuse(&run));
    run.l2c.as_mut().unwrap().epochs[0].sample -= 1;
    assert!(owner.save(&mut record, Some(&run)).is_err());
    run.l2c.as_mut().unwrap().epochs[0].sample = sample;
    run.l2c.as_mut().unwrap().epochs[0].status = "cnav".into();
    assert!(owner.save(&mut record, Some(&run)).is_err());
    run.l2c.as_mut().unwrap().epochs[0].status = "tracking".into();
    owner.save(&mut record, Some(&run)).unwrap();
    assert!(owner.save(&mut record, Some(&run)).is_err());
    state.refresh_archive();
    assert_eq!(state.records.len(), 4);
    state.test_open_replay(2);
    state.select(52);
    let rx = state.controlled_worker();
    // Simulate a temporarily unavailable sidecar without modifying its contents.
    let offline = dir.with_extension("offline");
    std::fs::rename(&dir, &offline).unwrap();
    assert!(owner.delete_record(&record).is_err());
    for _ in 0..2 {
        state.open_replay(record.id);
        state.drain_replays(&rx);
        assert_eq!(state.failed_replay(), Some(record.id));
        assert_eq!(state.completed_run_id(), Some(2));
        assert_eq!(state.cursor(), 52);
    }
    // Identical data and timestamps, but two independently completed files.
    write_pair(&dir);
    assert!(owner.delete_record(&record).is_err());
    assert!(dir.join("epochs/complete").is_file());
    assert!(owner.load(record.id).is_err());
    assert!(
        owner
            .read_experiment(record.id, &AtomicBool::new(false))
            .is_err()
    );
    std::fs::rename(&dir, dir.with_extension("other")).unwrap();
    std::fs::rename(offline, &dir).unwrap();
    state.open_replay(record.id);
    state.drain_replays(&rx);
    assert_eq!(state.failed_replay(), None);
    assert_eq!(state.completed_run_id(), Some(record.id));
    let data = state.display_run().unwrap().l2c.as_ref().unwrap();
    assert_eq!(data.at(1).unwrap().sample, sample);
    assert!(data.at(2).is_none());
    assert!(
        owner
            .read_experiment(record.id, &AtomicBool::new(false))
            .unwrap()
            .is_some()
    );
    assert!(owner.load(record.id).unwrap().is_some());
    assert!(owner.delete_record(&record).unwrap().is_none());
    assert!(!dir.exists());
    assert!(dir.with_extension("other").join("complete").is_file());
    assert_eq!(owner.records().unwrap().len(), 3);
    assert_eq!(
        db.query_row("SELECT count(*) FROM l5_run_archives", [], |row| row
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

impl State {
    fn controlled_worker(&mut self) -> mpsc::Receiver<()> {
        let (tx, rx) = mpsc::channel();
        self.replays.worker = Some(
            Worker::new(move || {
                let _ = tx.send(());
            })
            .unwrap(),
        );
        rx
    }

    fn drain_replays(&mut self, rx: &mpsc::Receiver<()>) {
        while self.loading_replay().is_some() {
            rx.recv_timeout(TIMEOUT).expect("replay notification");
            self.receive_replay();
        }
    }

    pub(crate) fn test_open_replay(&mut self, id: i64) {
        let rx = self.controlled_worker();
        self.open_replay(id);
        self.drain_replays(&rx);
        assert_eq!(self.history().unwrap().entry.id, id);
    }

    pub(crate) fn test_restore_session(&mut self) {
        let rx = self.controlled_worker();
        self.restore_session();
        self.drain_replays(&rx);
    }
}

fn fixture() -> (State, rusqlite::Connection) {
    let path = archive::test_directory("async-replay").join("runs.sqlite3");
    let db = Archive::at(path.clone()).unwrap();
    let run = demo::run();
    let mut record = Record {
        id: 0,
        source: Source::Demo,
        settings: demo::settings(),
        outcome: Outcome::Complete,
        started_at: 1,
        samples: run.samples,
        scans: run.scans,
        detected: run.detection.is_some(),
        message: None,
    };
    for _ in 0..3 {
        db.save(&mut record, Some(&run)).unwrap();
    }
    let records = db.records().unwrap();
    (
        State {
            archive: Some(db),
            records,
            ..State::default()
        },
        rusqlite::Connection::open(path).unwrap(),
    )
}

#[test]
fn favorite_keeps_its_timestamp_through_replay_load_failure_and_retry() {
    let (mut state, db) = fixture();
    state
        .archive
        .as_ref()
        .unwrap()
        .write_run_details(
            3,
            &crate::projects::Details {
                favorite: true,
                ..Default::default()
            },
            None,
        )
        .unwrap();
    state.load_projects();
    state.test_open_replay(1);
    let rx = state.controlled_worker();
    db.execute("UPDATE analysis_runs SET snapshot='bad' WHERE id=3", [])
        .unwrap();
    let mut rt = rune::Runtime::new(
        state,
        crate::workbench::view,
        (1568., 900.),
        rune::Env::new(true, 2.),
    );
    let mut initial = None;
    for step in 0..4 {
        match step {
            1 | 3 => rt.state.open_replay(3),
            2 => rt.state.drain_replays(&rx),
            _ => {}
        }
        rt.frame(0.1);
        assert_eq!(
            rt.state.loading_replay(),
            matches!(step, 1 | 3).then_some(3)
        );
        assert_eq!(rt.state.failed_replay(), (step == 2).then_some(3));
        let elements = rt.elements();
        let find = |key| elements.iter().find(|e| e.key.as_deref() == Some(key));
        let stamp = find("record-time-3").unwrap();
        assert_eq!(stamp.opacity, 1.);
        assert_eq!(stamp.rect, *initial.get_or_insert(stamp.rect));
        assert!(find("run-starred-3").is_some());
        assert_eq!(find("record-status-3").is_some(), step != 0);
    }
}

#[test]
fn delete_record_drops_a_completed_but_unapplied_replay() {
    let (mut s, _) = fixture();
    s.test_open_replay(1);
    s.select(23);
    let rx = s.controlled_worker();
    s.open_replay(2);
    rx.recv_timeout(TIMEOUT).unwrap();
    let record = s.records.iter().find(|r| r.id == 2).unwrap();
    s.archive.as_ref().unwrap().delete_record(record).unwrap();
    s.forget_record(2);
    s.receive_replay();
    assert_eq!(s.completed_run_id(), Some(1));
    assert_eq!(s.cursor(), 23);
    assert_eq!(s.loading_replay(), None);
    assert_eq!(s.failed_replay(), None);
}

#[test]
fn startup_animation_and_replay_restoration_are_independent() {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    for (skip, reduced, fail) in [
        (true, false, false),
        (false, false, true),
        (false, true, false),
    ] {
        let (mut s, db) = fixture();
        let rx = s.controlled_worker();
        if fail {
            db.execute("UPDATE analysis_runs SET snapshot='{'", [])
                .unwrap();
        }
        s.restore_session();
        s.launch = workbench::Launch::animation();
        let mut rt = Runtime::new(s, workbench::view, (540., 520.), Env::default());
        rt.on_key = Some(actions::on_key);
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.);
        assert_eq!(rt.find("launch-screen").is_some(), !reduced);
        assert_eq!(rt.find("replay-cancel-3").is_some(), reduced);
        if skip {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            rt.frame(0.02);
            assert!(rt.find("launch-screen").is_none());
            assert!(rt.find("replay-cancel-3").is_some());
        }
        assert_eq!(rt.state.loading_replay(), Some(3));
        rt.update(|s, _| s.drain_replays(&rx));
        rt.frame(0.02);
        if fail {
            assert!(rt.find("launch-screen").is_some());
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            rt.frame(0.02);
            assert!(rt.find("replay-retry-1").is_some());
        } else {
            assert_eq!(rt.state.completed_run_id(), Some(3));
            assert_eq!(rt.state.cursor(), 40);
        }
        assert!(rt.state.launch.is_none());
    }
}

#[test]
fn startup_close_or_opt_out_suppresses_ready_restore_and_fallback() {
    for close in [true, false] {
        let (mut state, db) = fixture();
        let rx = state.controlled_worker();
        db.execute("UPDATE analysis_runs SET snapshot='{' WHERE id=3", [])
            .unwrap();
        state.restore_session();
        assert_eq!(state.loading_replay(), Some(3));
        assert!(state.display_run().is_none() && !state.preview);
        rx.recv_timeout(TIMEOUT).unwrap();
        if close {
            state.finish_session();
        } else {
            state.ui.restore_run = false;
        }
        state.receive_replay();
        assert!(state.loading_replay().is_none() && state.failed_replay().is_none());
        assert!(state.display_run().is_none() && !state.preview);
        assert!(
            state
                .archive
                .unwrap()
                .preference("analysis_workspace")
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn experiment_preserves_the_stored_cn0_bits_and_replay_keeps_legacy_csv() {
    // These readings changed by one ULP with the default fast JSON parser.
    let mut run = demo::run();
    let readings = [46.748320495152484_f64, 46.432128118344636];
    for (epoch, value) in run.epochs.iter_mut().zip(readings) {
        epoch.telemetry.satellites[0].cn0 = Some(value);
    }
    let json = serde_json::to_string(&run).unwrap();
    let cancel = AtomicBool::new(false);
    let legacy = decode(&json, &cancel).unwrap();
    assert_eq!(
        legacy.epochs[0].telemetry.satellites[0].cn0,
        Some(46.74832049515248)
    );
    let replay = super::decode_experiment(&json, &cancel).unwrap();
    for (index, value) in readings.into_iter().enumerate() {
        let saved = replay.epochs[index].telemetry.satellites[0].cn0.unwrap();
        assert_eq!(saved.to_bits(), value.to_bits());
    }
}

#[test]
fn snapshot_decoder_retains_serde_compatibility_and_rejects_partial_data() {
    let cancel = AtomicBool::new(false);
    let raw = serde_json::to_string(&demo::run()).unwrap();
    let direct: Run = serde_json::from_str(&raw).unwrap();
    let replay = decode(&raw, &cancel).unwrap();
    assert_eq!(
        serde_json::to_string(&direct).unwrap(),
        serde_json::to_string(&replay).unwrap()
    );
    for text in [
        r#"{"epochs":[],"scans":2,"samples":3,"future":{}}"#,
        r#"{"samples":3,"samples":4,"epochs":[],"scans":2}"#,
        r#"{"scans":2,"samples":3}"#,
        r#"{"epochs":[],"samples":3,"scans":0}{}"#,
    ] {
        assert_eq!(
            decode(text, &cancel).is_ok(),
            serde_json::from_str::<Run>(text).is_ok()
        );
    }
    cancel.store(true, Ordering::Release);
    assert!(
        decode(&raw, &cancel)
            .unwrap_err()
            .to_string()
            .contains("cancelled")
    );
}

#[test]
fn malformed_metadata_cannot_hide_valid_history() {
    let (mut s, db) = fixture();
    db.execute("UPDATE analysis_runs SET settings='broken' WHERE id=3", [])
        .unwrap();
    s.refresh_archive();
    assert!(s.archive_error.is_some());
    s.test_restore_session();
    assert_eq!(s.completed_run_id(), Some(2));
    assert_eq!(s.records.len(), 2);
}

#[test]
fn stale_success_and_error_cannot_win_even_on_same_id_retry() {
    let (mut s, db) = fixture();
    s.test_open_replay(1);
    let rx = s.controlled_worker();
    s.open_replay(2);
    rx.recv_timeout(TIMEOUT).unwrap();
    let success = s.replays.worker.as_ref().unwrap().take().unwrap();
    db.execute("UPDATE analysis_runs SET snapshot='bad' WHERE id=3", [])
        .unwrap();
    s.open_replay(3);
    rx.recv_timeout(TIMEOUT).unwrap();
    let failed = s.replays.worker.as_ref().unwrap().take().unwrap();
    assert!(failed.result.is_err());
    s.open_replay(2);
    s.select(52);
    assert!(!s.complete_replay(success));
    assert!(!s.complete_replay(failed));
    assert_eq!(s.completed_run_id(), Some(1));
    assert_eq!(s.cursor(), 52);
    assert_eq!(s.failed_replay(), None);
    assert_eq!(s.loading_replay(), Some(2));
    s.drain_replays(&rx);
    assert_eq!(s.completed_run_id(), Some(2));
    s.open_replay(3);
    s.drain_replays(&rx);
    assert_eq!(s.failed_replay(), Some(3));
    assert_eq!(s.completed_run_id(), Some(2));
    db.execute("UPDATE analysis_runs SET snapshot=(SELECT snapshot FROM analysis_runs WHERE id=1) WHERE id=3",[]).unwrap();
    s.open_replay(3);
    s.drain_replays(&rx);
    assert_eq!(s.failed_replay(), None);
    assert_eq!(s.completed_run_id(), Some(3));
}

#[test]
fn one_worker_coalesces_requests_and_receiver_cancel_is_independent() {
    let (mut s, _) = fixture();
    let (notify, rx) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let first = AtomicBool::new(true);
    s.replays.worker = Some(
        Worker::new(move || {
            notify.send(std::thread::current().id()).unwrap();
            if first.swap(false, Ordering::Relaxed) {
                gate.recv_timeout(TIMEOUT).unwrap();
            }
        })
        .unwrap(),
    );
    s.open_replay(1);
    let thread = rx.recv_timeout(TIMEOUT).unwrap();
    assert_ne!(thread, std::thread::current().id());
    let receiver = Arc::new(AtomicBool::new(false));
    s.status = Status::Running;
    s.cancellation = Some(receiver.clone());
    for id in (1..=3).cycle().take(300) {
        s.open_replay(id);
    }
    assert_eq!(
        s.replays
            .worker
            .as_ref()
            .unwrap()
            .slots
            .lock()
            .unwrap()
            .next
            .as_ref()
            .unwrap()
            .id,
        3
    );
    assert!(!s.receive_replay());
    assert!(!receiver.load(Ordering::Acquire));
    s.cancel();
    assert_eq!(s.loading_replay(), Some(3));
    release.send(()).unwrap();
    assert_eq!(rx.recv_timeout(TIMEOUT).unwrap(), thread);
    assert!(s.receive_replay());
    assert_eq!(s.completed_run_id(), Some(3));
    assert!(receiver.load(Ordering::Acquire));
}

#[test]
fn restore_falls_back_in_order_without_applying_another_runs_location() {
    let (mut s, db) = fixture();
    s.test_open_replay(2);
    s.select(77);
    s.open_single_tracking(31);
    s.toggle_split();
    let mut restart = State {
        archive: s.archive.clone(),
        records: s.records.clone(),
        ..Default::default()
    };
    db.execute("UPDATE analysis_runs SET snapshot='{' WHERE id>1", [])
        .unwrap();
    let rx = restart.controlled_worker();
    restart.restore_session();
    for id in [2, 3, 1] {
        assert_eq!(restart.loading_replay(), Some(id));
        assert!(!restart.preview && restart.display_run().is_none());
        rx.recv_timeout(TIMEOUT).unwrap();
        assert!(restart.receive_replay());
    }
    assert_eq!(restart.completed_run_id(), Some(1));
    assert!(!restart.split());
    assert_eq!(restart.cursor_ms(), 4000);
    assert!(restart.failed_replay().is_none());
    db.execute("UPDATE analysis_runs SET snapshot=''", [])
        .unwrap();
    let mut empty = State {
        archive: s.archive,
        records: s.records,
        ..Default::default()
    };
    empty.test_restore_session();
    assert!(empty.failed_replay().is_some());
    assert!(empty.preview && empty.display_run().is_some());
    assert_eq!(empty.completed_run_id(), None);
    assert_eq!(empty.loading_replay(), None);
    assert!(matches!(empty.source, Some(Source::Demo)));
}

#[test]
fn selections_and_close_invalidate_pending_callbacks_and_preserve_preferences() {
    let (mut s, _) = fixture();
    s.test_open_replay(1);
    let rx = s.controlled_worker();
    s.open_replay(2);
    s.open_replay(1);
    assert_eq!(s.loading_replay(), None);
    s.open_replay(2);
    s.open_draft();
    assert_eq!(s.loading_replay(), None);
    s.queue.push_back((Source::Demo, demo::settings()));
    s.open_replay(1);
    s.open_queue(0);
    assert_eq!(s.loading_replay(), None);
    s.open_replay(3);
    s.remove_queued(0);
    assert_eq!(s.loading_replay(), None);
    s.open_replay(1);
    s.drain_replays(&rx);
    let db = s.archive.clone().unwrap();
    let before = db.preference("analysis_workspace").unwrap();
    s.open_replay(2);
    s.select(55);
    rx.recv_timeout(TIMEOUT).unwrap();
    let late = s.replays.worker.as_ref().unwrap().take().unwrap();
    s.finish_session();
    s.finish_session();
    assert!(!s.complete_replay(late));
    s.open_replay(3);
    assert_eq!(s.loading_replay(), None);
    assert_eq!(s.completed_run_id(), Some(1));
    assert_eq!(db.preference("analysis_workspace").unwrap(), before);
}

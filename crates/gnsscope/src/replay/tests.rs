use super::*;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15);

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

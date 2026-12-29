use super::*;
use crate::{config::Signal, preferences::Language};
use rune::{Env, Runtime};
use std::{fs, sync::mpsc, thread};

// Keep Rune's mailbox unpumped. Deliver observations explicitly so the tests
// can pause a read across UI actions and complete requests in reverse order.
fn deferred() -> State {
    let app = App::new(AppSpec::new(
        "Recording test",
        (540., 520.),
        State::default,
        workbench::view,
    ));
    State {
        handle: Some(app.handle()),
        ..State::default()
    }
}

#[track_caller]
fn pending(s: &State) -> Arc<Operation> {
    let request = s.inspection.pending.as_ref().unwrap().clone();
    // The real worker releases its slot before posting a result. Do the same
    // before injecting a result, even if the test thread outruns the workers.
    let deadline = Instant::now() + Duration::from_secs(10);
    while Arc::strong_count(&s.recording_reads) > 1 {
        assert!(Instant::now() < deadline, "recording worker still reading");
        thread::park_timeout(Duration::from_millis(1));
    }
    request
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.2);
    rt.frame(0.2);
}

#[test]
fn blocked_reads_are_bounded_and_do_not_hold_the_window_open() {
    let timeout = Duration::from_secs(10);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("slow.iq");
    fs::write(&path, [0; 128]).unwrap();
    let mut s = deferred();
    s.draft_path = Some(path);
    let (entered, started) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let mut gates = Vec::new();
    for _ in 0..MAX_READS {
        let (release, gate) = mpsc::channel();
        gates.push(release);
        let entered = entered.clone();
        let done = done.clone();
        s.inspect_with(Operation::Copy, move |path| {
            entered.send(thread::current().id()).unwrap();
            let released = gate.recv_timeout(timeout).is_ok();
            let info = RecordingInfo::read(path);
            done.send(released).unwrap();
            info
        });
        assert_ne!(
            started.recv_timeout(timeout).unwrap(),
            thread::current().id()
        );
        assert!(s.inspection.checking());
    }
    s.reset_recording();
    assert_eq!(s.recording_details().unwrap_err(), FAILED);
    s.start_file();
    assert!(s.inspection.pending.is_none() && s.queue.is_empty() && !s.busy());
    s.clear_recording();
    s.close_workbench();
    for gate in gates {
        gate.send(()).unwrap();
        assert!(finished.recv_timeout(timeout).unwrap());
    }
}

#[test]
fn pending_copy_can_be_replaced_cleared_or_closed_without_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pending.iq");
    fs::write(&path, [0; 128]).unwrap();
    for (size, language, message) in [
        ((540., 520.), Language::Chinese, "正在检查录制文件…"),
        ((1568., 900.), Language::English, CHECKING),
    ] {
        let mut s = deferred();
        s.width = size.0;
        s.ui.language = language;
        s.status = Status::Running;
        s.source = Some(Source::File {
            path: path.clone(),
            format: IqFormat::Int8,
        });
        s.selection = Selection::Latest;
        s.queue.push_back((Source::Demo, demo::settings()));
        let queue = s.queue.clone();
        s.copy_to_draft();
        let copy = pending(&s);
        let mut rt = Runtime::new(s, workbench::view, size, Env::default());
        rt.frame(0.2);
        for (button, status) in [
            ("start-analysis", "draft-error"),
            ("launch-file", "recording-check-error"),
        ] {
            let elements = rt.elements();
            let find = |key: &str| {
                elements
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                    .unwrap()
            };
            assert!(!find(button).focusable);
            assert_eq!(find(status).text.as_deref(), Some(message));
            assert!(!find(status).text_cut);
            assert!(find("open-iq").focusable && find("clear-draft").focusable);
            for key in [
                "run-signal",
                "run-sample-rate",
                "save-settings",
                "load-settings",
            ] {
                assert!(
                    !elements
                        .iter()
                        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
                );
            }
            rt.state.start_file();
            assert!(rt.state.inspection.owns(&copy));
            tap(&mut rt, "nav-config");
        }
        tap(&mut rt, "open-iq");
        rt.resolve_file_dialog(None).unwrap();
        rt.frame(0.2);
        assert!(rt.state.inspection.owns(&copy));
        tap(&mut rt, "preset-recording");
        let reset = pending(&rt.state);
        assert!(
            !rt.state
                .receive_recording(&copy, RecordingInfo::read(&path))
        );
        assert!(rt.state.inspection.owns(&reset));
        tap(&mut rt, "clear-draft");
        tap(&mut rt, "clear-draft-confirm");
        assert!(rt.state.draft_path.is_none());
        assert!(
            !rt.state
                .receive_recording(&reset, RecordingInfo::read(&path))
        );
        assert!(rt.state.busy() && rt.state.queue == queue);
        rt.update(|s, tx| s.choose_recording(path.clone(), tx));
        let last = pending(&rt.state);
        rt.state.close_workbench();
        assert!(
            !rt.state
                .receive_recording(&last, RecordingInfo::read(&path))
        );
    }
}

#[test]
fn same_path_reselection_and_saved_drafts_have_independent_results() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("same.dat");
    fs::write(&path, [0; 128]).unwrap();
    let mut s = deferred();
    s.draft_path = Some(path.clone());
    s.reset_recording();
    let old = pending(&s);
    let old_info = RecordingInfo::read(&path);
    s.reset_recording();
    let saved = pending(&s);
    s.set_aside_draft();
    s.draft_path = Some(path.clone());
    s.reset_recording();
    let current = pending(&s);
    fs::write(
        path.with_extension("ini"),
        "#LABSAT3W\nCHN=1\nQUA=3\nSMP=10230000\nCFA=1575520000",
    )
    .unwrap();
    assert!(s.receive_recording(&current, RecordingInfo::read(&path)));
    assert!(!s.receive_recording(&old, old_info));
    assert!(s.draft.has_metadata() && !s.draft.allows_signal(Signal::L5));
    assert!(s.unfinished[0].inspection.owns(&saved));
    fs::remove_file(&path).unwrap();
    assert!(!s.receive_recording(&saved, RecordingInfo::read(&path)));
    assert!(s.recording_details().is_ok());
    let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
    rt.update(State::resume_draft);
    assert!(
        rt.state
            .recording_details()
            .unwrap_err()
            .contains("Change file")
    );
    assert!(!rt.state.inspection.checking());
    rt.update(State::resume_draft);
    rt.state.inspect_recording(Operation::Refresh);
    let refresh = pending(&rt.state);
    rt.state
        .receive_recording(&refresh, RecordingInfo::refresh(&path));
    assert!(
        rt.state
            .recording_details()
            .unwrap_err()
            .contains("Change file")
    );
}

#[test]
fn restored_file_clears_the_submission_error_in_a_saved_draft() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recover.iq");
    fs::write(&path, [0; 128]).unwrap();
    let mut s = deferred();
    s.draft_path = Some(path.clone());
    s.reset_recording();
    s.receive_recording(&pending(&s), RecordingInfo::read(&path));
    s.start_file();
    fs::remove_file(&path).unwrap();
    s.receive_recording(&pending(&s), RecordingInfo::read(&path));
    assert!(s.draft_error.as_ref().unwrap().contains("Change file"));
    fs::write(&path, [0; 128]).unwrap();
    s.inspect_recording(Operation::Refresh);
    let refresh = pending(&s);
    s.set_aside_draft();
    s.draft_error = Some("Unrelated edit".into());
    assert!(!s.receive_recording(&refresh, RecordingInfo::refresh(&path)));
    assert_eq!(s.draft_error.as_deref(), Some("Unrelated edit"));
    let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
    rt.update(State::resume_draft);
    assert!(rt.state.draft_error.is_none() && rt.state.recording_details().is_ok());
    assert!(!rt.state.busy() && rt.state.queue.is_empty());
}

#[test]
fn late_submission_never_starts_another_draft_or_enqueues_twice() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("original.iq");
    fs::write(&path, [0; 128]).unwrap();
    let mut s = deferred();
    s.status = Status::Running;
    s.draft_path = Some(path.clone());
    s.reset_recording();
    let select = pending(&s);
    s.receive_recording(&select, RecordingInfo::read(&path));
    s.start_file();
    let obsolete = pending(&s);
    let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
    rt.update(State::new_analysis);
    rt.update(State::resume_draft);
    let s = &mut rt.state;
    assert!(!s.receive_recording(&obsolete, RecordingInfo::read(&path)));
    assert!(s.queue.is_empty() && !s.inspection.checking());
    s.start_file();
    let submit = pending(s);
    s.start_file();
    assert!(s.inspection.owns(&submit));
    fs::rename(&path, dir.path().join("moved.iq")).unwrap();
    s.receive_recording(&submit, RecordingInfo::read(&path));
    assert!(s.queue.is_empty() && s.draft_path.as_ref() == Some(&path));
    assert!(s.draft_error.as_ref().unwrap().contains("Change file"));
    fs::rename(dir.path().join("moved.iq"), &path).unwrap();
    s.inspect_recording(Operation::Refresh);
    let refresh = pending(s);
    assert!(s.receive_recording(&refresh, RecordingInfo::refresh(&path)));
    assert!(s.draft_error.is_none() && s.recording_details().is_ok());
    s.start_file();
    let retry = pending(s);
    assert!(s.receive_recording(&retry, RecordingInfo::read(&path)));
    assert!(!s.receive_recording(&retry, RecordingInfo::read(&path)));
    assert_eq!(s.queue.len(), 1);
    assert!(s.draft_path.is_none() && s.inspection.checked.is_none());
}

#[test]
fn packed_drop_and_submission_use_separate_ini_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pair.LS4");
    let ini = path.with_extension("INI");
    let layout = "#LS4 config file\n[config]\nOP_MODE=LS4\nCHN=1\nQUA=8\nQUAN_A=8\nSFT=16\n\
                  SMP=10230000\nSMP_OFFSET=0\nBW_DIV_A=1\n[channel A]\nCFA=1575420000\nBUF_SIZE_A=64\n\
                  [notes]\nUTC=2026-12-18T02:32:40Z\n";
    fs::write(&path, [0; 128]).unwrap();
    fs::write(&ini, layout).unwrap();
    let mut s = deferred();
    s.status = Status::Running;
    let mut rt = Runtime::new(s, workbench::view, (1568., 900.), Env::default());
    rt.frame(0.2);
    rt.drop_files(vec![ini.clone(), path.clone()], Some((500., 300.)));
    rt.frame(0.2);
    let s = &mut rt.state;
    assert_eq!(s.draft_path.as_ref(), Some(&path));
    let select = pending(s);
    assert_eq!(s.recording_details().unwrap_err(), CHECKING);
    assert!(s.receive_recording(&select, RecordingInfo::read(&path)));
    let (settings, size) = s.recording_details().unwrap();
    assert_eq!(size, Some(128));
    assert_eq!(s.draft.format, IqFormat::Ls4Int8);
    assert_eq!(settings.reference_week(), Some(2449));
    s.inspect_recording(Operation::Refresh);
    let refresh = pending(s);
    s.start_file();
    let submit = pending(s);
    fs::write(&ini, layout.replace("12-18", "09-07")).unwrap();
    assert!(!s.receive_recording(&refresh, RecordingInfo::refresh(&path)));
    assert!(s.receive_recording(&submit, RecordingInfo::read(&path)));
    assert!(
        s.draft_error
            .as_ref()
            .unwrap()
            .contains("Recording time changed")
    );
    assert_eq!(s.draft.settings().unwrap(), settings);
    assert!(s.queue.is_empty());
}

#[test]
fn changing_the_selection_or_settings_invalidates_a_pending_submission() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("original.iq");
    fs::write(&path, [0; 128]).unwrap();
    for turn in 0..3 {
        let mut s = deferred();
        s.status = Status::Running;
        s.queue.push_back((Source::Demo, demo::settings()));
        let queue = s.queue.clone();
        s.draft_path = Some(path.clone());
        s.reset_recording();
        s.receive_recording(&pending(&s), RecordingInfo::read(&path));
        s.start_file();
        let submit = pending(&s);
        match turn {
            0 => s.open_queue(0),
            1 => s.request_replay(42), // Failure leaves the draft visible.
            _ => s.draft.set_format(IqFormat::Int8),
        }
        s.receive_recording(&submit, RecordingInfo::read(&path));
        assert!(s.queue == queue && s.busy());
        assert!(s.draft_path.as_ref() == Some(&path) && !s.inspection.checking());
    }
}

//! Single-owner receiver queue. The GUI receives only new snapshots, at most ten times per second.
use super::*;
use std::time::Duration;

fn sample_count(source: &Source, settings: Settings) -> usize {
    if let Source::File { path, format } = source
        && let Ok(meta) = path.metadata()
    {
        settings.file_samples(meta.len() / format.bytes_per_sample())
    } else {
        settings
            .samples_per_ms()
            .saturating_mul(settings.duration_ms)
    }
}

impl State {
    pub(super) fn restore_session(&mut self) {
        if let Some(db) = &self.archive {
            if let Ok(Some(json)) = db.preference("pending") {
                match serde_json::from_str(&json) {
                    Ok(queue) => self.queue = queue,
                    Err(e) => {
                        self.archive_error = Some(format!("Could not restore pending jobs: {e}"))
                    }
                }
            }
            if let Ok(Some(json)) = db.preference("layout")
                && let Ok((left, right, _, lw, rw)) =
                    serde_json::from_str::<(bool, bool, bool, f32, f32)>(&json)
            {
                self.runs_open = left;
                self.configuration_open = right;
                self.runs_width = lw.clamp(222., 360.);
                self.config_width = rw.clamp(250., 380.);
            }
        }
        self.restore_workspace();
        if self.display_run().is_none()
            && self.loading_replay().is_none()
            && self.failed_replay().is_none()
        {
            self.show_example();
        }
    }

    pub(super) fn show_example(&mut self) {
        if self.busy() || self.replays.closed {
            return;
        }
        self.cancel_replay();
        let settings = demo::settings();
        let run = demo::run();
        self.reset_cursor();
        self.latest_record = None;
        self.preview = true;
        self.selected = run.index_at_ms(4000, settings);
        self.source = Some(Source::Demo);
        self.active_settings = settings;
        self.run = Some(run);
        self.selection = Selection::Latest;
        self.dock = Dock::Analysis;
        self.page = Page::Overview;
        self.status = Status::Ready;
    }

    fn remember<T: serde::Serialize>(&mut self, key: &str, value: T) {
        if let Some(db) = &self.archive
            && let Ok(json) = serde_json::to_string(&value)
            && let Err(e) = db.remember(key, &json)
        {
            self.archive_error = Some(format!("Could not save {key}: {e}"));
        }
    }
    pub(super) fn save_layout(&mut self) {
        self.remember(
            "layout",
            (
                self.runs_open,
                self.configuration_open,
                self.ui.scheme == crate::preferences::Scheme::Light,
                self.runs_width,
                self.config_width,
            ),
        );
    }
    fn persist_queue(&mut self) {
        self.remember("pending", self.queue.clone());
    }
    pub(super) fn reset_cursor(&mut self) {
        self.inspection.cancel_submission();
        self.reset_workspace();
        self.retire_replay();
        self.reset_research();
        self.shortcuts = false;
        self.experiments_open = false;
        self.paper.close();
        self.focus_prn = None;
        self.transport = Default::default();
        self.diagnostics = Default::default();
        self.overview = Default::default();
        self.notice = None;
    }
    pub(super) fn open_queue(&mut self, index: usize) {
        if index >= self.queue.len() {
            return;
        }
        self.cancel_replay();
        self.reset_cursor();
        self.selection = Selection::Queued(index);
        self.show_configuration();
    }
    pub(super) fn move_queued(&mut self, index: usize, up: bool) {
        let to = if up {
            index.saturating_sub(1)
        } else {
            index.saturating_add(1)
        };
        if index >= self.queue.len() || to >= self.queue.len() || index == to {
            return;
        }
        self.queue.swap(index, to);
        if let Selection::Queued(i) = &mut self.selection {
            if *i == index {
                *i = to;
            } else if *i == to {
                *i = index;
            }
        }
        self.persist_queue();
    }
    pub(super) fn remove_queued(&mut self, index: usize) {
        if self.queue.remove(index).is_none() {
            return;
        }
        if let Selection::Queued(i) = &mut self.selection {
            if *i == index {
                self.cancel_replay();
                self.selection = if self.source.is_some() {
                    Selection::Latest
                } else {
                    Selection::Draft
                };
                if !self.resume_latest_view() {
                    self.refresh_annotations();
                }
                self.save_workspace();
            } else if *i > index {
                *i -= 1;
            }
        }
        self.persist_queue();
    }
    pub(super) fn pause_toggle(&mut self) {
        if !self.busy() {
            return;
        }
        self.paused = !self.paused;
        self.pause_flag.store(self.paused, Ordering::Release);
    }
    /// Return whether the job took ownership of the submitted settings.
    pub(super) fn start(&mut self, source: Source, settings: Settings) -> bool {
        if self.replays.closed || (!self.busy() && self.handle.is_none()) {
            return false;
        }
        self.cancel_replay();
        let settings = settings.resolved();
        if self.busy() || !self.queue.is_empty() {
            self.queue.push_back((source, settings));
            self.persist_queue();
            self.notice = Some(format!("Added to queue · {} waiting", self.queue.len()));
            if !self.compact() {
                self.runs_open = true;
            }
            if !self.busy() {
                self.next_job();
            }
        } else {
            self.launch(source, settings, true);
        }
        true
    }
    pub(super) fn next_job(&mut self) {
        if !self.busy() && !self.queue.is_empty() {
            self.cancel_replay();
        }
        self.advance_queue();
    }

    // An automatic handoff is not a selection intent. A concurrent request
    // to inspect history must survive the receiver finishing in the background.
    fn advance_queue(&mut self) {
        if self.replays.closed || self.busy() {
            return;
        }
        if let Some((source, settings)) = self.queue.pop_front() {
            // Every queue index now names a different job.
            if matches!(self.run_menu, Some(workbench::RunMenu::Queue(_))) {
                self.run_menu = None;
            }
            let show = matches!(self.selection, Selection::Latest | Selection::Queued(0));
            if let Selection::Queued(i) = &mut self.selection {
                *i = i.saturating_sub(1);
            }
            self.persist_queue();
            self.launch(source, settings.resolved(), show);
        }
    }
    fn release_latest(&mut self) {
        // A queued job can start while the user stays in History. Move the
        // entire saved run before the first progress update can replace it.
        if let Selection::History(replay) = &mut self.selection
            && replay.uses_latest(self.latest_record)
        {
            replay.data = self.run.take();
        }
        self.latest_record = None;
        self.run = None;
    }

    fn launch(&mut self, source: Source, settings: Settings, show: bool) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.save_workspace();
        self.release_latest();
        let cancel = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        self.paused = false;
        self.pause_flag = pause.clone();
        self.cancellation = Some(cancel.clone());
        self.total_samples = 0;
        self.source = Some(source.clone());
        self.active_settings = settings;
        self.status = Status::Running;
        self.preview = false;
        self.follow = true;
        self.processed = 0;
        self.cm_progress = None;
        self.started = Some(Instant::now());
        self.selected = 0;
        if show {
            self.reset_cursor();
            self.selection = Selection::Latest;
            self.dock = Dock::Analysis;
            self.page = if matches!(source, Source::Reference | Source::Zero) {
                Page::Signal
            } else {
                Page::Overview
            };
        }
        let started_at = chrono::Utc::now().timestamp_millis();
        let archive = self.archive.clone();
        let result = std::thread::Builder::new()
            .name("gnsscope-receiver".into())
            .spawn(move || {
                let total = sample_count(&source, settings);
                handle.update(move |s, _| s.total_samples = total);
                let mut processed = 0;
                let mut delivered = 0;
                let mut report = Instant::now();
                let pending = Arc::new(AtomicBool::new(false));
                let processing = DesktopTimer::start();
                let result =
                    receiver::process_live(source.clone(), settings, &cancel, |samples, run| {
                        processed = samples;
                        while pause.load(Ordering::Acquire) && !cancel.load(Ordering::Relaxed) {
                            std::thread::park_timeout(Duration::from_millis(25));
                        }
                        if report.elapsed() < Duration::from_millis(100) {
                            return;
                        }
                        report = Instant::now();
                        if let Some(data) = &run.components {
                            if !pending.swap(true, Ordering::AcqRel) {
                                let pending = pending.clone();
                                let epochs = data.epochs[delivered..].to_vec();
                                delivered = data.epochs.len();
                                handle.update(move |s, _| {
                                    if s.replays.closed {
                                        return;
                                    }
                                    s.processed = samples;
                                    let partial = s.run.get_or_insert_with(Run::default);
                                    partial.samples = samples;
                                    let snapshot = partial.components.get_or_insert_with(|| {
                                        Box::new(crate::components::Snapshot::new(settings))
                                    });
                                    snapshot.epochs.extend(epochs);
                                    if s.follow {
                                        s.selected = snapshot.epochs.len().saturating_sub(1);
                                    }
                                    pending.store(false, Ordering::Release);
                                });
                            }
                            return;
                        }
                        if let Some(data) = &run.l2c {
                            if !pending.swap(true, Ordering::AcqRel) {
                                let pending = pending.clone();
                                let epochs = if data.l5 {
                                    data.epochs.clone()
                                } else {
                                    data.epochs[delivered..].to_vec()
                                };
                                let l5 = data.l5;
                                let output_ms = data.output_ms;
                                let rate_hz = data.rate_hz;
                                delivered = data.epochs.len();
                                handle.update(move |s, _| {
                                    if s.replays.closed {
                                        return;
                                    }
                                    s.processed = samples;
                                    let partial = s.run.get_or_insert_with(Run::default);
                                    partial.samples = samples;
                                    let data = partial.l2c.get_or_insert_with(Box::default);
                                    data.l5 = l5;
                                    data.output_ms = output_ms;
                                    data.rate_hz = rate_hz;
                                    if l5 {
                                        data.epochs.clear();
                                    }
                                    data.epochs.extend(epochs);
                                    if s.follow {
                                        s.selected = data.epochs.len().saturating_sub(1);
                                    }
                                    pending.store(false, Ordering::Release);
                                });
                            }
                            return;
                        }
                        if let Some(cm) = &run.cm {
                            // Keep at most one progress notification in Rune's queue.
                            // All events and epochs stay on the worker until completion.
                            if !pending.swap(true, Ordering::AcqRel) {
                                let pending = pending.clone();
                                let current = (cm.epoch_count, cm.state);
                                handle.update(move |s, _| {
                                    if s.replays.closed {
                                        return;
                                    }
                                    s.processed = samples;
                                    s.cm_progress = Some(current);
                                    pending.store(false, Ordering::Release);
                                });
                            }
                            return;
                        }
                        // Keep one live update queued. The next delta starts at
                        // the last enqueued epoch, even when Rune is busy.
                        if pending.swap(true, Ordering::AcqRel) {
                            return;
                        }
                        let pending = pending.clone();
                        let epochs = run.epochs[delivered..].to_vec();
                        delivered = run.epochs.len();
                        let (detection, scans) = (run.detection, run.scans);
                        handle.update(move |s, _| {
                            if s.replays.closed {
                                return;
                            }
                            s.processed = samples;
                            let partial = s.run.get_or_insert_with(Run::default);
                            partial.samples = samples;
                            partial.detection = detection;
                            partial.scans = scans;
                            partial.epochs.extend(epochs);
                            if s.follow {
                                s.selected = partial.epochs.len().saturating_sub(1);
                            }
                            pending.store(false, Ordering::Release);
                        });
                    });
                let (status, outcome, run, message) = match result {
                    Ok(Some(run)) => (Status::Complete, Outcome::Complete, Some(run), None),
                    Ok(None) => (Status::Cancelled, Outcome::Cancelled, None, None),
                    Err(e) => (Status::Error(e.clone()), Outcome::Failed, None, Some(e)),
                };
                let mut record = Record {
                    id: 0,
                    source,
                    settings,
                    outcome,
                    started_at,
                    samples: run.as_ref().map_or(processed, |r| r.samples),
                    scans: run.as_ref().map_or(0, |r| r.scans),
                    detected: run.as_ref().is_some_and(|r| {
                        r.detection.is_some()
                            || r.components.as_ref().is_some_and(|d| {
                                d.epochs.iter().any(|e| {
                                    e.sats.iter().any(crate::components::Satellite::locked)
                                })
                            })
                            || r.cm.as_ref().is_some_and(|cm| cm.candidates > 0)
                            || r.l2c.as_ref().is_some_and(|d| {
                                d.epochs.iter().any(|e| {
                                    e.channels.iter().any(|c| c.cm_locked || c.pilot.is_some())
                                })
                            })
                    }),
                    message,
                };
                let saved = archive
                    .ok_or_else(|| "Library unavailable".to_string())
                    .and_then(|db| {
                        db.save(&mut record, run.as_ref())
                            .map_err(|e| e.to_string())
                    });
                let id = record.id;
                let result = if saved.is_ok() {
                    outcome.label()
                } else {
                    "save_error"
                };
                processing.finish("receiver_to_saved", id, result);
                // Return the potentially large preview to this worker for
                // destruction. The UI never waits for the worker to receive it.
                let (retire, preview) = std::sync::mpsc::sync_channel(1);
                handle.update(move |s, _| {
                    if s.replays.closed {
                        return;
                    }
                    let callback = DesktopTimer::start();
                    s.cancellation = None;
                    s.paused = false;
                    s.started = None;
                    s.status = status;
                    s.processed = record.samples;
                    s.cm_progress = None;
                    if s.follow {
                        s.selected = run.as_ref().map_or(0, |r| match record.source {
                            Source::Demo => r.index_at_ms(4000, settings),
                            Source::File { .. } => r.len().saturating_sub(1),
                            _ => r.detection.map_or(0, |hit| hit.epoch),
                        });
                    }
                    let previous = std::mem::replace(&mut s.run, run);
                    let _ = retire.send(previous);
                    if let Err(e) = saved {
                        s.archive_error = Some(format!("Run was not saved: {e}"));
                    } else {
                        s.latest_record = Some(record.id);
                        s.records.retain(|entry| entry.id != record.id);
                        s.records.insert(0, record);
                        if matches!(s.selection, Selection::Latest) {
                            s.refresh_annotations();
                            s.save_workspace();
                        }
                    }
                    s.flush_deferred_workspace();
                    s.advance_queue();
                    callback.finish("ui_final_callback", id, result);
                });
                drop(preview.recv());
            });
        if let Err(error) = result {
            self.cancellation = None;
            self.started = None;
            self.status = Status::Error(error.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gnss_core::io::IqFormat;

    #[test]
    fn component_queue_and_offline_replay_isolate_the_same_prn_and_partial_tail()
    -> archive::Result<()> {
        use crate::config::Signal;
        let dir = archive::test_directory("component-replay");
        let open = || -> archive::Result<State> {
            Ok(State {
                archive: Some(Archive::at(dir.join("runs.sqlite3"))?),
                ..Default::default()
            })
        };
        let mut state = open()?;
        let path = dir.join("same.iq");
        let samples = 1_004_096;
        std::fs::write(&path, vec![0; 2 * samples])?;
        let source = Source::File {
            path: path.clone(),
            format: IqFormat::Int8,
        };
        for signal in [Signal::B1i, Signal::L1c] {
            let cfg = Settings {
                sample_rate_hz: 5_000_000,
                prn: 6,
                doppler_max_hz: 500.,
                ..Settings::component_defaults(signal)
            };
            state.queue.push_back((source.clone(), cfg));
        }
        state.persist_queue();
        drop(state);
        let mut state = open()?;
        state.restore_session();
        assert_eq!(state.queue.len(), 2);
        for index in 0..2 {
            let (source, cfg) = state.queue[index].clone();
            state.open_queue(index);
            state.copy_to_draft();
            assert_eq!(state.draft.file_settings(Some(&path))?, cfg);
            let cancel = AtomicBool::new(false);
            let mut progress = vec![];
            let mut run =
                receiver::process(source.clone(), cfg, &cancel, |count| progress.push(count))?
                    .unwrap();
            assert_eq!(progress, [1_000_000, samples]);
            assert_eq!((run.len(), run.duration_ms(cfg)), (2, 201));
            assert_eq!(run.epoch_ms(1, cfg), 201);
            assert_eq!(run.index_at_ms(200, cfg), 0);
            assert_eq!(run.index_at_ms(201, cfg), 1);
            let mut record = Record {
                id: 0,
                source,
                settings: cfg,
                outcome: Outcome::Complete,
                started_at: 1,
                samples,
                scans: 0,
                detected: false,
                message: None,
            };
            let db = state.archive.as_ref().unwrap();
            db.save(&mut record, Some(&run))?;
            let d = run.components.as_mut().unwrap();
            assert!(
                d.epochs
                    .iter()
                    .all(|e| e.stage() == 0 && e.receiver.is_none())
            );
            let csv = d.csv(cfg);
            assert_eq!(csv.lines().count(), 3);
            assert!(csv.contains(if index == 0 {
                ",C06,BDS-B1I-D1,"
            } else {
                ",G06,GPS-L1CD,"
            }));
            assert_eq!(
                db.load(record.id)?.unwrap().components.unwrap().csv(cfg),
                csv
            );
            d.epochs[1].sats[0].used = true;
            assert!(!d.valid(cfg, samples));
            d.epochs[1].sats[0].used = false;
            d.epochs[1].sats[0].data.component = "GPS-L1CA".into();
            assert!(db.save(&mut record, Some(&run)).is_err());
            cancel.store(true, Ordering::Release);
            assert!(receiver::process(record.source, cfg, &cancel, |_| panic!())?.is_none());
        }
        drop(state);
        std::fs::remove_file(&path)?;
        let mut state = open()?;
        state.refresh_archive();
        for (id, bds, cursor) in [(1, true, 1), (2, false, 1), (1, true, 0)] {
            state.test_open_replay(id);
            assert_eq!(state.shown_settings().bds(), bds);
            assert_eq!(state.display_run().unwrap().len(), 2);
            assert_eq!(state.cursor(), cursor);
            assert_eq!(state.focus_prn, (cursor == 0).then_some(6));
            state.set_focus_prn(Some(6));
            state.select(0);
            state.save_workspace();
        }
        drop(state);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn component_replay_preserves_version_12_and_new_int16_clocks() -> archive::Result<()> {
        use crate::config::Signal;
        let dir = archive::test_directory("component-clocks");
        std::fs::create_dir_all(&dir)?;
        let db = Archive::at(dir.join("runs.sqlite3"))?;
        let count = 5_000 * 403 + 1;
        for signal in [Signal::L1c, Signal::B1i] {
            for legacy in [false, true] {
                let mut cfg = Settings {
                    sample_rate_hz: 5_000_000,
                    prn: 6,
                    ..Settings::component_defaults(signal)
                };
                let format = if legacy {
                    cfg.component_tuning = None;
                    cfg.min_cn0 = 15.;
                    cfg.prns_per_scan = 2;
                    IqFormat::Int8
                } else {
                    cfg.pvt_output_rate_ms = 140;
                    cfg.parallel_tracking = false;
                    cfg.profile_grid = crate::config::ProfileGrid::Fine;
                    IqFormat::Int16
                };
                let path = dir.join(format!("{signal:?}-{legacy}.iq"));
                std::fs::write(&path, vec![0; count * format.bytes_per_sample() as usize])?;
                let source = Source::File {
                    path: path.clone(),
                    format,
                };
                let mut times = vec![];
                let run = receiver::process(source.clone(), cfg, &AtomicBool::new(false), |at| {
                    times.push(at)
                })?
                .unwrap();
                let step = cfg.pvt_output_rate_ms as usize * 5000;
                assert_eq!(times, [step, 2 * step, count]);
                assert_eq!(run.samples, count);
                let mut record = Record {
                    id: 0,
                    source,
                    settings: cfg,
                    outcome: Outcome::Complete,
                    started_at: 1,
                    samples: count,
                    scans: 0,
                    detected: false,
                    message: None,
                };
                db.save(&mut record, Some(&run))?;
                std::fs::remove_file(path)?;
                let restored = db.load(record.id)?.unwrap();
                assert_eq!(restored.epoch_ms(2, cfg), 404);
                assert_eq!(restored.index_at_ms(2 * step / 5000, cfg), 1);
                let snapshot = restored.components.unwrap();
                let csv = snapshot.csv(cfg);
                assert_eq!(csv.contains("data_profile"), !legacy);
                assert_eq!(csv, run.components.unwrap().csv(cfg));
                assert!(!snapshot.valid(
                    Settings {
                        pvt_output_rate_ms: 100,
                        ..cfg
                    },
                    count
                ));
            }
        }
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn packed_ls4_survives_queue_restart_replay_and_draft_copy() -> archive::Result<()> {
        let dir = archive::test_directory("ls4-restart");
        std::fs::create_dir_all(&dir)?;
        let db = dir.join("runs.sqlite3");
        let path = dir.join("test.LS4");
        std::fs::write(&path, vec![0; 40 * 2 * 5000])?;
        std::fs::write(
            path.with_extension("ini"),
            "#LS4 config file\n[config]\nOP_MODE=LS4\nCHN=1\nQUA=8\nQUAN_A=8\nSFT=16\nSMP=5000000\nSMP_OFFSET=0\nBW_DIV_A=1\n[channel A]\nCFA=1575420000\nBUF_SIZE_A=8\n",
        )?;
        let open = || -> archive::Result<State> {
            Ok(State {
                archive: Some(Archive::at(db.clone())?),
                ..State::default()
            })
        };
        let mut state = open()?;
        state.draft.select_file(&path);
        let settings = state.draft.file_settings(Some(&path))?;
        let source = Source::File {
            path: path.clone(),
            format: state.draft.format,
        };
        state.queue.push_back((source.clone(), settings));
        state.persist_queue();
        drop(state);
        let mut state = open()?;
        state.restore_session();
        assert_eq!(state.queue[0], (source.clone(), settings));
        state.open_queue(0);
        state.copy_to_draft();
        assert_eq!(state.draft.format, IqFormat::Ls4Int8);
        let mut progress = 0;
        let run = receiver::process(source.clone(), settings, &AtomicBool::new(false), |n| {
            progress = n
        })?
        .unwrap();
        assert_eq!((progress, run.samples), (200_000, 200_000));
        let mut record = Record {
            id: 0,
            source,
            settings,
            outcome: Outcome::Complete,
            started_at: 1,
            samples: progress,
            scans: run.scans,
            detected: false,
            message: None,
        };
        state
            .archive
            .as_ref()
            .unwrap()
            .save(&mut record, Some(&run))?;
        drop(state);
        let mut state = open()?;
        state.refresh_archive();
        state.test_open_replay(record.id);
        assert_eq!(state.displayed_source(), Some(&record.source));
        state.copy_to_draft();
        assert_eq!(state.draft.format, IqFormat::Ls4Int8);
        assert_eq!(
            state.draft.file_settings(state.draft_path.as_deref())?,
            settings
        );
        drop(state);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn real_recording_past_three_minutes_keeps_queue_progress_and_history() -> archive::Result<()> {
        let dir = archive::test_directory("long-real");
        let db = Archive::at(dir.join("runs.sqlite3"))?;
        let path = dir.join("real.bin");
        let source = Source::File {
            path: path.clone(),
            format: IqFormat::RealInt8,
        };
        let settings = Settings {
            sample_rate_hz: 1_023_000,
            duration_ms: 180_002,
            cold_interval_ms: 600_000,
            acquisition_window_ms: 1,
            doppler_max_hz: 500.,
            auto_discover_colocated_nav: false,
            ..Settings::default()
        };
        let samples = 180_001 * settings.samples_per_ms() + 17;
        std::fs::File::create_new(&path)?.set_len(samples as u64)?;
        assert_eq!(sample_count(&source, settings), samples);
        let shorter = Settings {
            duration_ms: 180_001,
            ..settings
        };
        assert_eq!(sample_count(&source, shorter), samples - 17);
        let mut state = State {
            archive: Some(db.clone()),
            ..State::default()
        };
        state.queue.push_back((source.clone(), settings));
        state.persist_queue();
        state.queue.clear();
        state.restore_session();
        state.open_queue(0);
        state.copy_to_draft();
        assert_eq!(state.draft.format, IqFormat::RealInt8);
        assert_eq!(
            state.draft.file_settings(state.draft_path.as_deref())?,
            settings
        );
        let mut progress = 0;
        let run = receiver::process(source.clone(), settings, &AtomicBool::new(false), |n| {
            assert!(n > progress && n <= samples);
            progress = n;
        })?
        .unwrap();
        assert_eq!((progress, run.samples), (samples, samples));
        assert_eq!(run.duration_ms(settings), 180_002);
        let last = run.index_at_ms(180_001, settings);
        assert_eq!(last + 1, run.epochs.len());
        assert_eq!(run.epochs[last].samples, settings.samples_per_ms());
        assert_eq!(
            run.epochs[last].start_sample + run.epochs[last].samples,
            samples - 17
        );
        assert_eq!(run.epoch_ms(last, settings), 180_000);
        let mut entry = Record {
            id: 0,
            source,
            settings,
            outcome: Outcome::Complete,
            started_at: 10,
            samples,
            scans: run.scans,
            detected: false,
            message: None,
        };
        db.save(&mut entry, Some(&run))?;
        std::fs::remove_file(&path)?;
        state.refresh_archive();
        state.test_open_replay(entry.id);
        let restored = state.display_run().unwrap();
        assert_eq!(restored.samples, samples);
        assert_eq!(restored.duration_ms(settings), 180_002);
        assert_eq!(restored.epoch_ms(last, settings), 180_000);
        assert_eq!(
            state.displayed_source().unwrap().encoding(),
            IqFormat::RealInt8
        );
        state.copy_to_draft();
        assert_eq!(state.draft.format, IqFormat::RealInt8);
        assert_eq!(state.draft.settings()?, settings);
        assert_eq!(state.draft_path, Some(path));
        drop(state);
        drop(db);
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    fn saved_demo(run: Run) -> archive::Result<State> {
        let db = Archive::at(archive::test_directory("desktop-replay").join("runs.sqlite3"))?;
        let mut entry = Record {
            id: 0,
            source: Source::Demo,
            settings: demo::settings(),
            outcome: Outcome::Complete,
            started_at: 10,
            samples: run.samples,
            scans: run.scans,
            detected: run.detection.is_some(),
            message: None,
        };
        db.save(&mut entry, Some(&run))?;
        Ok(State {
            archive: Some(db),
            latest_record: Some(entry.id),
            records: vec![entry],
            run: Some(run),
            status: Status::Complete,
            source: Some(Source::Demo),
            active_settings: demo::settings(),
            selection: Selection::Latest,
            selected: 1,
            ..State::default()
        })
    }

    #[test]
    fn desktop_replay_reuses_epochs_and_survives_next_job() -> archive::Result<()> {
        let mut s = saved_demo(demo::run())?;
        let id = s.latest_record.unwrap();
        let run = s.display_run().unwrap();
        let epochs = run.epochs.as_ptr();
        let initial = run.index_at_ms(4000, demo::settings());
        s.archive.as_ref().unwrap().write_annotation(
            id,
            &research::Annotation {
                id: 0,
                epoch: 2,
                sample: run.epochs[2].start_sample,
                prn: None,
                text: "saved note".into(),
            },
        )?;
        s.open_replay(id);
        assert_eq!(s.history().unwrap().entry.id, id);
        assert_eq!(s.display_run().unwrap().epochs.as_ptr(), epochs);
        assert_eq!(s.cursor(), initial);
        assert_eq!(s.annotations()[0].text, "saved note");
        s.seek(2);
        assert_eq!(s.selected, 1);
        assert!(s.follow);
        s.open_replay(id);
        assert_eq!(s.cursor(), 2);

        s.release_latest();
        s.status = Status::Running;
        s.run = Some(Run::default());
        assert_eq!(s.display_run().unwrap().epochs.as_ptr(), epochs);
        s.run = None;
        for status in [Status::Cancelled, Status::Error("failed".into())] {
            s.status = status;
            assert_eq!(s.completed_run_id(), Some(id));
            assert_eq!(s.cursor(), 2);
            assert_eq!(s.annotations()[0].text, "saved note");
            assert_eq!(s.display_run().unwrap().epochs.as_ptr(), epochs);
        }
        Ok(())
    }

    #[test]
    fn desktop_replay_falls_back_for_other_records_and_missing_run() -> archive::Result<()> {
        let mut s = saved_demo(demo::run())?;
        let id = s.latest_record.unwrap();
        let db = s.archive.clone().unwrap();
        let mut entry = s.records[0].clone();
        entry.samples = 17;
        let other = Run {
            samples: 17,
            ..Run::default()
        };
        db.save(&mut entry, Some(&other))?;
        let other_id = entry.id;
        for outcome in [Outcome::Cancelled, Outcome::Failed] {
            entry.outcome = outcome;
            db.save(&mut entry, None)?;
            s.refresh_archive();
            s.open_replay(entry.id);
            assert_eq!(s.history().unwrap().entry.outcome, outcome);
            assert!(s.display_run().is_none());
            assert!(s.completed_run_id().is_none());
        }
        s.test_open_replay(other_id);
        assert_eq!(s.display_run().unwrap().samples, 17);
        let samples = s.run.take().unwrap().samples;
        s.test_open_replay(id);
        assert_eq!(s.display_run().unwrap().samples, samples);
        s.release_latest();
        assert_eq!(s.display_run().unwrap().samples, samples);
        Ok(())
    }

    #[test]
    fn desktop_replay_filters_duplicate_grids_without_mutating_latest() -> archive::Result<()> {
        let mut run = demo::run();
        let index = run
            .epochs
            .iter()
            .position(|epoch| !epoch.telemetry.acq_grids.is_empty())
            .unwrap();
        let grids = &mut run.epochs[index].telemetry.acq_grids;
        let count = grids.len();
        grids.push(grids[0].clone());
        let mut s = saved_demo(run)?;
        s.test_open_replay(s.latest_record.unwrap());
        let grid_count = |run: &Run| run.epochs[index].telemetry.acq_grids.len();
        assert_eq!(grid_count(s.display_run().unwrap()), count);
        assert_eq!(grid_count(s.run.as_ref().unwrap()), count + 1);
        Ok(())
    }

    #[test]
    fn cnav_queue_survives_restart_copy_and_rerun_without_sharing_draft_edits()
    -> archive::Result<()> {
        use crate::config::{Field, Signal};
        let dir = tempfile::tempdir()?;
        let db = Archive::at(dir.path().join("runs.sqlite3"))?;
        let path = dir.path().join("sample.iq");
        std::fs::write(&path, [0; 4])?;
        let mut s = State {
            status: Status::Running,
            archive: Some(db.clone()),
            ..State::default()
        };
        s.open_draft();
        let mut expected = Vec::new();
        for (signal, inputs) in [
            (
                Signal::L2c,
                [
                    "1450", "10230", "0", "7", "60", "750", "10", "18.25", "3200", "480", "4",
                    "0.15", "0.33", "3", "0.5", "3", "20", "0.67", "5", "1", "7.25", "32", "5",
                    "3.75", "140",
                ],
            ),
            (
                Signal::L5,
                [
                    "2310", "30690", "0", "3", "16", "1500", "250", "6.5", "3000", "2000", "6",
                    "0.22", "0.5", "2", "0.44", "5", "17", "0.48", "5", "2", "12", "28", "7",
                    "1.5", "460",
                ],
            ),
        ] {
            s.draft_path = Some(path.clone());
            s.reset_recording();
            s.draft.select_signal(signal);
            for (field, value) in Field::CNAV.into_iter().zip(inputs) {
                s.draft.inputs[field as usize] = TextEdit::new(value);
            }
            expected.push(s.draft.settings()?);
            s.start_file();
            assert!(s.draft_path.is_none() && s.unfinished.is_empty());
        }
        let mut restored = State {
            archive: Some(db),
            ..State::default()
        };
        restored.restore_session();
        assert_eq!(restored.queue.len(), 2);
        restored.status = Status::Running;
        for (index, cfg) in expected.into_iter().enumerate() {
            restored.open_queue(index);
            assert_eq!(restored.shown_settings(), cfg);
            restored.copy_to_draft();
            assert_eq!(restored.draft.settings()?, cfg);
            restored.draft.inputs[Field::Threshold as usize] = TextEdit::new("80");
            restored.draft.inputs[Field::RangeCn0 as usize] = TextEdit::new("55");
            assert_eq!(restored.queue[index].1, cfg);
            restored.selection = Selection::Latest;
            restored.source = Some(restored.queue[index].0.clone());
            restored.active_settings = cfg;
            restored.rerun();
            assert_eq!(restored.queue.len(), 3 + index);
            assert_eq!(restored.queue.back().unwrap().1, cfg);
        }
        Ok(())
    }

    #[test]
    fn queue_selection_tracks_its_snapshot() {
        let mut s = State {
            queue: VecDeque::from([
                (Source::Zero, Settings::default()),
                (Source::Demo, demo::settings()),
            ]),
            ..State::default()
        };
        s.open_queue(1);
        s.move_queued(1, true);
        assert!(matches!(s.displayed_source(), Some(Source::Demo)));
        s.copy_to_draft();
        assert_eq!(s.draft.settings().unwrap().duration_ms, 12000);
        s.open_queue(0);
        s.remove_queued(0);
        assert!(matches!(s.selection, Selection::Draft));
        assert_eq!(s.queue.len(), 1);
    }
}

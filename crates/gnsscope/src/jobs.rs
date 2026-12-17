//! Single-owner receiver queue. The GUI receives only new snapshots, at most ten times per second.
use super::*;
use gnss_core::io::IqFormat;
use std::time::Duration;

fn sample_count(source: &Source, settings: Settings) -> usize {
    let requested = settings
        .samples_per_ms()
        .saturating_mul(settings.duration_ms);
    if let Source::File { path, format } = source
        && let Ok(meta) = path.metadata()
    {
        let bytes = if matches!(format, IqFormat::Int8) {
            2
        } else {
            4
        };
        requested.min((meta.len() / bytes) as usize)
    } else {
        requested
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
        if self.display_run().is_none() {
            self.show_example();
        }
    }

    pub(super) fn show_example(&mut self) {
        if self.busy() {
            return;
        }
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
        self.reset_workspace();
        self.reset_research();
        self.shortcuts = false;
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
                self.selection = if self.source.is_some() {
                    Selection::Latest
                } else {
                    Selection::Draft
                };
                self.refresh_annotations();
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
    pub(super) fn start(&mut self, source: Source, settings: Settings) {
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
    }
    pub(super) fn next_job(&mut self) {
        if self.busy() {
            return;
        }
        if let Some((source, settings)) = self.queue.pop_front() {
            let show = matches!(self.selection, Selection::Latest | Selection::Queued(0));
            if let Selection::Queued(i) = &mut self.selection {
                *i = i.saturating_sub(1);
            }
            self.persist_queue();
            self.launch(source, settings, show);
        }
    }
    fn launch(&mut self, source: Source, settings: Settings, show: bool) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.save_workspace();
        self.latest_record = None;
        let cancel = Arc::new(AtomicBool::new(false));
        let pause = Arc::new(AtomicBool::new(false));
        self.paused = false;
        self.pause_flag = pause.clone();
        self.cancellation = Some(cancel.clone());
        self.total_samples = sample_count(&source, settings);
        self.source = Some(source.clone());
        self.active_settings = settings;
        self.status = Status::Running;
        self.preview = false;
        self.follow = true;
        self.processed = 0;
        self.started = Some(Instant::now());
        self.run = None;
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
                let mut processed = 0;
                let mut delivered = 0;
                let mut report = Instant::now();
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
                        let epochs = run.epochs[delivered..].to_vec();
                        delivered = run.epochs.len();
                        let (detection, scans) = (run.detection, run.scans);
                        handle.update(move |s, _| {
                            s.processed = samples;
                            let partial = s.run.get_or_insert_with(Run::default);
                            partial.samples = samples;
                            partial.detection = detection;
                            partial.scans = scans;
                            partial.epochs.extend(epochs);
                            if s.follow {
                                s.selected = partial.epochs.len().saturating_sub(1);
                            }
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
                    detected: run.as_ref().is_some_and(|r| r.detection.is_some()),
                    message,
                };
                let saved = archive
                    .ok_or_else(|| "Library unavailable".to_string())
                    .and_then(|db| {
                        db.save(&mut record, run.as_ref())
                            .map_err(|e| e.to_string())
                    });
                handle.update(move |s, _| {
                    s.cancellation = None;
                    s.paused = false;
                    s.started = None;
                    s.status = status;
                    s.processed = record.samples;
                    if s.follow {
                        s.selected = run.as_ref().map_or(0, |r| match record.source {
                            Source::Demo => r.index_at_ms(4000, settings),
                            Source::File { .. } => r.epochs.len().saturating_sub(1),
                            _ => r.detection.map_or(0, |hit| hit.epoch),
                        });
                    }
                    s.run = run;
                    if let Err(e) = saved {
                        s.archive_error = Some(format!("Run was not saved: {e}"));
                    } else {
                        s.latest_record =
                            (record.outcome == Outcome::Complete).then_some(record.id);
                        s.records.retain(|entry| entry.id != record.id);
                        s.records.insert(0, record);
                        if matches!(s.selection, Selection::Latest) {
                            s.refresh_annotations();
                            s.save_workspace();
                        }
                    }
                    s.next_job();
                });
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

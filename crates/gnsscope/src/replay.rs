//! The worker owns expensive reads. Rune receives a wakeup, never a queue of snapshots.
use super::*;
use std::cell::Cell;
use std::sync::{Mutex, mpsc};

mod decode;
mod precision;
pub(super) use decode::decode;
pub(super) use precision::decode_experiment;

#[cfg(test)]
mod tests;

struct Request {
    db: Archive,
    id: i64,
    generation: Arc<AtomicBool>,
}

struct Response {
    generation: Arc<AtomicBool>,
    result: archive::Result<Option<Run>>,
}

#[derive(Default)]
struct Slots {
    next: Option<Request>,
    ready: Option<Response>,
    retired: Option<Run>,
    notified: bool,
}

struct Worker {
    slots: Arc<Mutex<Slots>>,
    wake: mpsc::SyncSender<()>,
}

impl Worker {
    fn new(notify: impl Fn() + Send + 'static) -> std::io::Result<Self> {
        let (wake, rx) = mpsc::sync_channel(1);
        let slots = Arc::new(Mutex::new(Slots::default()));
        let shared = slots.clone();
        std::thread::Builder::new()
            .name("gnsscope-replay".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    let (job, obsolete, retired) = {
                        let mut slots = shared.lock().unwrap();
                        let obsolete = if slots
                            .ready
                            .as_ref()
                            .is_some_and(|r| r.generation.load(Ordering::Acquire))
                        {
                            slots.ready.take()
                        } else {
                            None
                        };
                        (slots.next.take(), obsolete, slots.retired.take())
                    };
                    drop((obsolete, retired));
                    let Some(Request { db, id, generation }) = job else {
                        continue;
                    };
                    let timer = DesktopTimer::start();
                    let result = db.read_replay(id, &generation);
                    let mut slots = shared.lock().unwrap();
                    if generation.load(Ordering::Acquire) {
                        drop(slots);
                        timer.finish("replay_load", id, "cancelled");
                        continue;
                    }
                    let outcome = match &result {
                        Ok(Some(_)) => "sqlite",
                        Ok(None) => "missing",
                        Err(_) => "error",
                    };
                    let previous = slots.ready.replace(Response { generation, result });
                    let send = !std::mem::replace(&mut slots.notified, true);
                    drop(slots);
                    timer.finish("replay_load", id, outcome);
                    drop(previous);
                    if send {
                        notify();
                    }
                }
            })?;
        Ok(Self { slots, wake })
    }

    fn signal(&self) -> std::io::Result<()> {
        match self.wake.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(_)) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(_)) => {
                Err(std::io::Error::other("Replay worker stopped"))
            }
        }
    }

    fn take(&self) -> Option<Response> {
        let mut slots = self.slots.lock().unwrap();
        slots.notified = false;
        // Cancellation already woke the worker to free this potentially large result.
        if slots
            .ready
            .as_ref()
            .is_some_and(|r| r.generation.load(Ordering::Acquire))
        {
            return None;
        }
        slots.ready.take()
    }
}

struct Pending {
    entry: Record,
    // Identity stays unique across A → B → A, including after window recreation.
    generation: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct Loader {
    worker: Option<Worker>,
    pending: Option<Pending>,
    failed: Option<i64>,
    feedback: Cell<Option<(i64, DesktopTimer)>>,
    pub(super) closed: bool,
}

impl Drop for Loader {
    fn drop(&mut self) {
        if let Some(p) = &self.pending {
            p.generation.store(true, Ordering::Release);
        }
    }
}

impl Loader {
    pub(super) fn shutdown(&mut self) {
        self.worker = None;
    }
}

impl State {
    pub(crate) fn loading_replay(&self) -> Option<i64> {
        self.replays.pending.as_ref().map(|p| p.entry.id)
    }

    pub(crate) fn failed_replay(&self) -> Option<i64> {
        self.replays.failed
    }

    pub(crate) fn mark_replay_feedback(&self) {
        if let Some((id, timer)) = self.replays.feedback.take() {
            timer.finish("replay_feedback", id, "view");
        }
    }

    pub(crate) fn cancel_replay(&mut self) {
        if self.workspace.restoring() && !self.ui.restore_run {
            self.workspace.discard_startup();
        }
        self.workspace.cancel_restore();
        self.replays.feedback.set(None);
        self.replays.failed = None;
        if let Some(p) = self.replays.pending.take() {
            p.generation.store(true, Ordering::Release);
            if let Some(worker) = &self.replays.worker {
                worker.slots.lock().unwrap().next = None;
                let _ = worker.signal();
            }
        }
    }

    pub(crate) fn open_replay(&mut self, id: i64) {
        crate::presentation::scripted_request(id);
        if self.replays.closed {
            return;
        }
        self.cancel_replay();
        // A finished job can have the same ID as the requested history row.
        // Only an actual replay has already loaded and checked the archive.
        if self.history().is_some_and(|r| r.entry.id == id) {
            self.experiments_open = false;
            self.shortcuts = false;
            self.close_research();
            self.dock = Dock::Analysis;
            self.save_workspace();
            return;
        }
        self.request_replay(id);
    }

    pub(super) fn request_replay(&mut self, id: i64) {
        // Loading can fail or be cancelled while the draft is still visible.
        self.inspection.cancel_submission();
        let timer = DesktopTimer::start();
        let Some(entry) = self.records.iter().find(|e| e.id == id).cloned() else {
            self.skip_bad_checkpoint(id);
            return;
        };
        self.replays.feedback.set(Some((id, DesktopTimer(timer.0))));
        if entry.outcome != Outcome::Complete {
            self.skip_bad_checkpoint(id);
            timer.finish("replay_request", id, "summary");
            self.apply_replay(entry, None);
            return;
        }
        if matches!(self.status, Status::Complete)
            && self.latest_record == Some(id)
            && self.active_settings == entry.settings
            && self
                .run
                .as_ref()
                .is_some_and(|run| run.samples == entry.samples && Archive::can_reuse(run))
        {
            DesktopTimer(timer.0).finish("replay_load", id, "memory");
            timer.finish("replay_request", id, "memory");
            self.apply_replay(entry, None);
            return;
        }
        let generation = Arc::new(AtomicBool::new(false));
        match self.enqueue_replay(id, generation.clone()) {
            Ok(()) => {
                self.replays.pending = Some(Pending { entry, generation });
                timer.finish("replay_request", id, "queued");
            }
            Err(error) => {
                timer.finish("replay_request", id, "error");
                self.workspace.cancel_restore();
                self.replays.failed = Some(id);
                self.replays.worker = None;
                eprintln!("Could not schedule replay {id}: {error}");
            }
        }
    }

    fn enqueue_replay(&mut self, id: i64, generation: Arc<AtomicBool>) -> archive::Result<()> {
        let db = self.archive.clone().ok_or("Library unavailable")?;
        if self.replays.worker.is_none() {
            let handle = self.handle.clone().ok_or("Missing Rune handle")?;
            self.replays.worker = Some(Worker::new(move || {
                handle.update_if(|s, _| s.receive_replay());
            })?);
        }
        let worker = self.replays.worker.as_ref().unwrap();
        worker.slots.lock().unwrap().next = Some(Request { db, id, generation });
        worker.signal()?;
        Ok(())
    }

    fn receive_replay(&mut self) -> bool {
        if self.workspace.restoring() && !self.ui.restore_run {
            self.cancel_replay();
            // Consume the outstanding notification even when the read was disabled.
            if let Some(worker) = &self.replays.worker {
                worker.take();
            }
            return true;
        }
        let Some(response) = self.replays.worker.as_ref().and_then(Worker::take) else {
            return false;
        };
        self.complete_replay(response)
    }

    fn complete_replay(&mut self, response: Response) -> bool {
        if self.replays.closed
            || !self
                .replays
                .pending
                .as_ref()
                .is_some_and(|p| Arc::ptr_eq(&response.generation, &p.generation))
        {
            return false;
        }
        let entry = self.replays.pending.take().unwrap().entry;
        let result = if self
            .records
            .iter()
            .any(|e| e.id == entry.id && e.outcome == Outcome::Complete)
        {
            response.result
        } else {
            // Metadata may have disappeared during an archive refresh.
            Ok(None)
        };
        match result {
            Ok(Some(run)) => self.apply_replay(entry, Some(run)),
            error => {
                if let Err(error) = error {
                    eprintln!("Could not replay run {}: {error}", entry.id);
                }
                let restoring = self.workspace.restoring();
                self.skip_bad_checkpoint(entry.id);
                if !self.next_restore() {
                    // Only an exhausted launch may fall back to the built-in example.
                    // Retain the failed row and retry action alongside the preview.
                    if restoring && self.display_run().is_none() && !self.busy() {
                        self.show_example();
                    }
                    self.replays.failed = Some(entry.id);
                }
            }
        }
        true
    }

    pub(super) fn retire_replay(&mut self) {
        if let Selection::History(old) = &mut self.selection
            && let Some(worker) = &self.replays.worker
            && let Some(data) = old.data.take()
        {
            let previous = worker.slots.lock().unwrap().retired.replace(data);
            let _ = worker.signal();
            drop(previous);
        }
    }

    fn apply_replay(&mut self, entry: Record, data: Option<Run>) {
        let timer = DesktopTimer::start();
        let id = entry.id;
        let mut replay = Replay {
            entry,
            data,
            cursor: 0,
        };
        replay.cursor = self.replay_run(&replay).map_or(0, |run| {
            if matches!(replay.entry.source, Source::Demo) {
                run.index_at_ms(4000, replay.entry.settings)
            } else if run.l2c.is_some() || run.components.is_some() {
                run.len().saturating_sub(1)
            } else {
                run.detection
                    .map_or(0, |hit| hit.epoch.min(run.len().saturating_sub(1)))
            }
        });
        // The reset can checkpoint a just-finished live run. On its first
        // history open keep the normal replay starting point.
        let resume = self.has_checkpoint(id);
        self.reset_cursor();
        self.selection = Selection::History(Box::new(replay));
        self.page = Page::default();
        self.refresh_annotations();
        self.dock = Dock::Analysis;
        if resume {
            self.finish_restore(id);
        } else {
            self.workspace.cancel_restore();
        }
        self.save_workspace();
        timer.finish("replay_apply", id, "ok");
    }
}

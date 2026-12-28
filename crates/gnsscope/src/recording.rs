//! The file system can wait indefinitely for a volume or a directory permission.
//! Keep those calls off the window thread, including the check just before launch.
use super::*;
use config::RecordingInfo;
use gnss_core::io::IqFormat;
use std::{path::Path, time::Duration};

const MAX_READS: usize = 4;
const CHECKING: &str = "Checking recording…";
const FAILED: &str = "Cannot check recording. Use “Change file” to retry.";

#[cfg(test)]
mod tests;

pub(super) enum Operation {
    Select,
    Copy,
    Refresh,
    Submit(Box<(Settings, IqFormat)>),
}

#[derive(Default)]
pub(super) struct Inspection {
    // The same path can be opened twice, or in more than one saved draft.
    pending: Option<Arc<Operation>>,
    checked: Option<(Instant, RecordingInfo)>,
}

impl Inspection {
    pub(super) fn checking(&self) -> bool {
        matches!(
            self.pending.as_deref(),
            Some(Operation::Select | Operation::Copy | Operation::Submit(_))
        )
    }

    pub(super) fn cancel_submission(&mut self) {
        if matches!(self.pending.as_deref(), Some(Operation::Submit(_))) {
            self.pending = None;
        }
    }

    fn owns(&self, request: &Arc<Operation>) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| Arc::ptr_eq(p, request))
    }

    fn apply(
        &mut self,
        draft: &mut Draft,
        error: &mut Option<String>,
        path: &Path,
        info: RecordingInfo,
    ) -> bool {
        match self.pending.take().as_deref() {
            Some(Operation::Select) => draft.select_info(path, &info),
            Some(Operation::Copy) => draft.bind_info(&info),
            // A file can return after a failed submission, even while this
            // draft is set aside. Keep unrelated editor errors intact.
            Some(Operation::Refresh)
                if let (Some(message), Some((_, before))) = (error.as_ref(), &self.checked)
                    && draft.recording_details(path, before).as_ref().err() == Some(message) =>
            {
                *error = None;
            }
            _ => {}
        }
        let changed = self
            .checked
            .as_ref()
            .is_none_or(|(_, before)| *before != info);
        self.checked = Some((Instant::now(), info));
        changed
    }
}

impl State {
    // Until the first read succeeds, the editor can still contain the previous
    // file's INI. Keep it hidden even if we could not schedule the read.
    pub(super) fn waiting_for_recording(&self) -> bool {
        self.draft_path.is_some()
            && (self.inspection.checked.is_none() || self.inspection.checking())
    }

    pub(super) fn recording_details(&self) -> Result<(Settings, Option<u64>), String> {
        let Some(path) = self.draft_path.as_deref() else {
            return Ok((self.draft.settings()?, None));
        };
        if self.inspection.checking() {
            return Err(CHECKING.into());
        }
        let (_, info) = self.inspection.checked.as_ref().ok_or(FAILED)?;
        let (settings, size) = self.draft.recording_details(path, info)?;
        Ok((settings, Some(size)))
    }

    pub(super) fn reset_recording(&mut self) {
        self.draft = Draft::default();
        self.draft_error = None;
        self.panels.calendar = None;
        self.panels.config_menu_open = false;
        self.inspect_recording(Operation::Select);
    }

    pub(super) fn clear_recording(&mut self) {
        self.draft_path = None;
        self.reset_recording();
    }

    pub(super) fn start_file(&mut self) {
        if !matches!(self.selection, Selection::Draft)
            || self.waiting_for_recording()
            || self.draft_path.is_none()
            || self.loading_replay().is_some()
        {
            return;
        }
        self.draft_error = None;
        match self.draft.settings() {
            Ok(settings) => {
                self.inspect_recording(Operation::Submit(Box::new((settings, self.draft.format))))
            }
            Err(error) => self.draft_error = Some(error),
        }
    }

    // Refresh visible drafts on interaction without performing IO on every paint
    // or waking an idle window. A new selection or submission supersedes this read.
    pub(super) fn refresh_recording(&mut self) {
        if matches!(self.selection, Selection::Draft)
            && self.handle.is_some()
            && self.inspection.pending.is_none()
            && self
                .inspection
                .checked
                .as_ref()
                .is_some_and(|(at, _)| at.elapsed() >= Duration::from_secs(1))
        {
            self.inspect_recording(Operation::Refresh);
        }
    }

    pub(super) fn inspect_recording(&mut self, operation: Operation) {
        let read = match operation {
            Operation::Refresh => RecordingInfo::refresh,
            _ => RecordingInfo::read,
        };
        self.inspect_with(operation, read);
    }

    fn inspect_with(
        &mut self,
        operation: Operation,
        read: impl FnOnce(&Path) -> RecordingInfo + Send + 'static,
    ) {
        if matches!(operation, Operation::Select | Operation::Copy) {
            self.inspection = Inspection::default();
        }
        let Some(path) = self.draft_path.clone() else {
            return;
        };
        if self.replays.closed {
            return;
        }
        let request = Arc::new(operation);
        self.inspection.pending = Some(request.clone());
        // A standalone Rune Runtime in unit tests has no window mailbox.
        #[cfg(test)]
        if self.handle.is_none() {
            self.receive_recording(&request, read(&path));
            return;
        }
        // One reference belongs to this window. Only the UI can create more,
        // one per outstanding read, including superseded requests stuck in IO.
        if let Some(handle) = self.handle.clone()
            && Arc::strong_count(&self.recording_reads) <= MAX_READS
        {
            let lease = self.recording_reads.clone();
            if std::thread::Builder::new()
                .name("gnsscope-recording".into())
                .spawn(move || {
                    let info = read(&path);
                    drop(lease);
                    handle.update_if(move |s, _| s.receive_recording(&request, info));
                })
                .is_ok()
            {
                return;
            }
        }
        if !matches!(
            self.inspection.pending.take().as_deref(),
            Some(Operation::Refresh)
        ) {
            self.draft_error = Some(FAILED.into());
        }
    }

    fn receive_recording(&mut self, request: &Arc<Operation>, info: RecordingInfo) -> bool {
        if self.replays.closed {
            return false;
        }
        if !self.inspection.owns(request) {
            if let Some(saved) = self
                .unfinished
                .iter_mut()
                .find(|d| d.inspection.owns(request))
                && let Some(path) = &saved.path
            {
                saved
                    .inspection
                    .apply(&mut saved.draft, &mut saved.error, path, info);
            }
            return false;
        }
        let Some(path) = self.draft_path.as_deref() else {
            return false;
        };
        let changed = self
            .inspection
            .apply(&mut self.draft, &mut self.draft_error, path, info);
        if let Operation::Submit(snapshot) = &**request {
            self.submit_checked(snapshot.0, snapshot.1);
        }
        !matches!(**request, Operation::Refresh) || changed
    }

    fn submit_checked(&mut self, settings: Settings, format: IqFormat) {
        if !matches!(self.selection, Selection::Draft)
            || self.loading_replay().is_some()
            || self.draft.format != format
            || self.draft.settings().ok() != Some(settings)
        {
            return;
        }
        let (Some(path), Some((_, info))) = (&self.draft_path, &self.inspection.checked) else {
            return;
        };
        if let Err(error) = info.validate(path, settings, format) {
            self.draft_error = Some(error);
            return;
        }
        let source = Source::File {
            path: path.clone(),
            format,
        };
        if self.start(source, settings) {
            self.clear_recording();
        }
    }
}

//! Remember how to resume each record. Only Selection owns a replay.
use super::*;
use crate::actions::EventSatellite;
use std::collections::HashSet;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Events {
    kind: Option<String>,
    satellite: EventSatellite,
    raw: bool,
    expanded: Option<usize>,
}

impl Events {
    fn empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Checkpoint {
    #[serde(flatten)]
    session: Session,
    #[serde(
        default,
        skip_serializing_if = "Events::empty",
        deserialize_with = "read_events"
    )]
    event_view: Events,
}

fn read_events<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Events, D::Error> {
    let raw = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value(raw).unwrap_or_default())
}

impl Checkpoint {
    fn id(&self) -> i64 {
        self.session.run_id
    }

    fn capture(s: &State, id: i64) -> Self {
        let events = &s.transport.events;
        Self {
            session: s.capture_session(id),
            event_view: Events {
                kind: events.kind.clone(),
                satellite: events.satellite,
                raw: events.raw,
                expanded: events.expanded,
            },
        }
    }

    fn apply(self, s: &mut State) {
        if !s.shown_settings().l1ca() {
            if s.shown_settings().components() {
                s.focus_prn = self
                    .session
                    .location
                    .left
                    .prn
                    .filter(|p| s.shown_settings().prns().contains(p));
            }
            s.seek(self.session.location.cursor);
            return;
        }
        s.apply_session(self.session);
        let events = &mut s.transport.events;
        events.kind = self
            .event_view
            .kind
            .filter(|k| !k.is_empty() && k.len() <= 64 && !k.contains(char::is_whitespace));
        events.satellite = match self.event_view.satellite {
            EventSatellite::Prn(p) if !(1..=32).contains(&p) => EventSatellite::All,
            satellite => satellite,
        };
        events.raw = self.event_view.raw;
        events.expanded = self.event_view.expanded;
    }
}

#[derive(Default)]
pub(super) struct Checkpoints {
    // Most recently viewed analysis last, including while editing a draft.
    views: Vec<Checkpoint>,
    dirty: bool,
    deferred: bool,
}

pub(super) struct Restore {
    candidates: VecDeque<i64>,
    pub(super) startup: bool,
}

impl Checkpoints {
    fn get(&self, id: i64) -> Option<&Checkpoint> {
        self.views.iter().rev().find(|view| view.id() == id)
    }

    fn update(&mut self, view: Checkpoint) {
        if self.views.last() == Some(&view) {
            return;
        }
        if let Some(current) = self.views.last_mut().filter(|v| v.id() == view.id()) {
            *current = view;
        } else {
            self.remove(view.id());
            self.views.push(view);
        }
        self.dirty = true;
    }

    fn remove(&mut self, id: i64) {
        if let Some(i) = self.views.iter().rposition(|v| v.id() == id) {
            self.views.remove(i);
            self.dirty = true;
        }
    }

    // Older readers can still resume the single v1 session at the root.
    fn encode(&self) -> serde_json::Result<String> {
        let Some((current, earlier)) = self.views.split_last() else {
            return Ok(serde_json::json!({"version": VERSION, "closed": true}).to_string());
        };
        let mut value = serde_json::to_value(current)?;
        if !earlier.is_empty() {
            value["checkpoints"] = serde_json::to_value(earlier)?;
        }
        serde_json::to_string(&value)
    }

    // Respect an explicitly empty workspace from an earlier version.
    fn decode(raw: &str, available: &HashSet<i64>) -> Option<Self> {
        let mut value: serde_json::Value = serde_json::from_str(raw).ok()?;
        if value.get("version")?.as_u64()? != u64::from(VERSION) {
            return None;
        }
        if value["closed"].as_bool() == Some(true) {
            return Some(Self::default());
        }
        let object = value.as_object_mut()?;
        let legacy = object.remove("tabs");
        let migrating = legacy.is_some();
        let earlier = object.remove("checkpoints").or(legacy);
        let read = |value| {
            serde_json::from_value::<Checkpoint>(value)
                .ok()
                .filter(|view| view.session.version == VERSION && available.contains(&view.id()))
        };
        let current = read(value);
        let mut seen = HashSet::new();
        if let Some(view) = &current {
            seen.insert(view.id());
        }
        let mut dirty = migrating || current.is_none();
        let mut views = Vec::new();
        if let Some(serde_json::Value::Array(values)) = earlier {
            for value in values {
                if let Some(view) = read(value)
                    && seen.insert(view.id())
                {
                    views.push(view);
                } else {
                    dirty = true;
                }
            }
        }
        views.extend(current);
        (!views.is_empty()).then_some(Self {
            views,
            dirty,
            deferred: false,
        })
    }

    fn candidates(&self) -> VecDeque<i64> {
        self.views.iter().rev().map(Checkpoint::id).collect()
    }
}

impl State {
    // The Runs sidebar can return directly to Selection::Latest, bypassing the
    // replay loader. Rebind once after the selection changes, never on a live tick.
    pub(crate) fn resume_latest_view(&mut self) -> bool {
        let Some(id) = self.workspace.latest_to_resume else {
            return false;
        };
        if !matches!(self.selection, Selection::Latest)
            || self.completed_run_id() != Some(id)
            || self.workspace.restore.is_some()
            || self.replays.closed
        {
            return false;
        }
        self.workspace.latest_to_resume = None;
        self.refresh_annotations();
        self.finish_restore(id);
        true
    }

    pub(crate) fn has_checkpoint(&self, id: i64) -> bool {
        self.workspace.checkpoints.get(id).is_some()
    }

    pub fn save_workspace(&mut self) {
        if self.replays.closed || self.workspace.restore.is_some() {
            return;
        }
        self.resume_latest_view();
        if let Some(id) = self.completed_run_id()
            && self.display_run().is_some()
        {
            let view = Checkpoint::capture(self, id);
            self.workspace.checkpoints.update(view);
            // A pending read is not a committed selection. The current view remains
            // editable and is captured again immediately before replacing it.
            if self.loading_replay().is_none() {
                self.persist_workspace();
            }
        }
    }

    fn persist_workspace(&mut self) {
        self.write_workspace(self.busy());
    }

    pub(crate) fn flush_deferred_workspace(&mut self) {
        if self.workspace.checkpoints.deferred {
            self.write_workspace(false);
        }
    }

    fn write_workspace(&mut self, defer_busy: bool) {
        let checkpoints = &mut self.workspace.checkpoints;
        if !self.ui.restore_run || !checkpoints.dirty || self.replays.closed {
            return;
        }
        let Some(db) = &self.archive else { return };
        let json = checkpoints.encode().expect("serializable workspace");
        match db.write_preference(PREFERENCE, &json, defer_busy) {
            Ok(saved) => {
                checkpoints.dirty = !saved;
                checkpoints.deferred = !saved;
            }
            Err(error) => {
                self.archive_error = Some(format!("Could not save analysis workspace: {error}"))
            }
        }
    }

    /// Call only after the library has committed the deletion. A summary or a
    /// still-loading replay may have no checkpoint.
    pub(crate) fn forget_record(&mut self, id: i64) {
        self.records.retain(|record| record.id != id);
        self.remove_checkpoint(id);
        if self.workspace.latest_to_resume == Some(id) {
            self.workspace.latest_to_resume = None;
        }
        if self.latest_record == Some(id) {
            self.latest_record = None;
            self.run = None;
            self.source = None;
            self.status = crate::Status::Ready;
            self.processed = 0;
            self.total_samples = 0;
            self.selected = 0;
        }
        self.load_projects();
        self.projects.saved = None;
        self.forget_comparison_record(id);
    }

    fn remove_checkpoint(&mut self, id: i64) {
        if self.replays.closed {
            return;
        }
        let active = self.history().is_some_and(|r| r.entry.id == id)
            || (matches!(self.selection, Selection::Latest) && self.latest_record == Some(id));
        let replacing = self.workspace.restore.is_some() && self.loading_replay() == Some(id);
        if active || self.loading_replay() == Some(id) || self.failed_replay() == Some(id) {
            self.cancel_replay();
        }
        if active {
            self.reset_cursor();
            self.selection = if self.busy() {
                Selection::Latest
            } else {
                Selection::Draft
            };
            self.page = Page::default();
            self.dock = Dock::Analysis;
        } else if let Some(restore) = &mut self.workspace.restore {
            restore.candidates.retain(|&candidate| candidate != id);
        }
        self.workspace.checkpoints.remove(id);
        self.persist_workspace();
        if (active || replacing) && !self.workspace.checkpoints.views.is_empty() {
            self.workspace.restore = Some(Restore {
                candidates: self.workspace.checkpoints.candidates(),
                startup: false,
            });
            self.next_restore();
        }
    }

    pub fn restore_workspace(&mut self) {
        if self.replays.closed || !self.ui.restore_run {
            return;
        }
        self.cancel_replay();
        let available: HashSet<_> = self
            .records
            .iter()
            .filter(|e| e.outcome == Outcome::Complete)
            .map(|e| e.id)
            .collect();
        let saved = self
            .archive
            .as_ref()
            .and_then(|db| db.preference(PREFERENCE).ok().flatten())
            .and_then(|raw| Checkpoints::decode(&raw, &available));
        if saved.as_ref().is_some_and(|saved| saved.views.is_empty()) {
            return;
        }
        self.workspace.checkpoints = saved.unwrap_or_default();
        let mut candidates = self.workspace.checkpoints.candidates();
        let mut seen: HashSet<_> = candidates.iter().copied().collect();
        candidates.extend(
            self.records
                .iter()
                .map(|e| e.id)
                .filter(|id| available.contains(id) && seen.insert(*id)),
        );
        self.workspace.restore = Some(Restore {
            candidates,
            startup: true,
        });
        self.next_restore();
    }

    pub(crate) fn next_restore(&mut self) -> bool {
        let Some(restore) = &mut self.workspace.restore else {
            return false;
        };
        while let Some(id) = restore.candidates.pop_front() {
            if self
                .records
                .iter()
                .any(|e| e.id == id && e.outcome == Outcome::Complete)
            {
                self.request_replay(id);
                return true;
            }
            self.workspace.checkpoints.remove(id);
        }
        self.workspace.cancel_restore();
        false
    }

    pub(crate) fn skip_bad_checkpoint(&mut self, id: i64) {
        if self.workspace.restore.is_some()
            || !self
                .records
                .iter()
                .any(|e| e.id == id && e.outcome == Outcome::Complete)
        {
            self.workspace.checkpoints.remove(id);
            if !self.workspace.restoring() {
                self.persist_workspace();
            }
        }
    }

    pub(crate) fn finish_restore(&mut self, id: i64) {
        self.workspace.cancel_restore();
        if self.completed_run_id() == Some(id)
            && let Some(view) = self.workspace.checkpoints.get(id)
        {
            view.clone().apply(self);
        }
    }
}

//! One small checkpoint per open record. Only Selection owns the displayed replay.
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
struct Tab {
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

impl Tab {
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
        if s.shown_settings().l2() {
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
pub(super) struct RunTabs {
    open: Vec<Tab>,
    // Also identifies the last analysis while a draft, queue item or summary is selected.
    last: Option<i64>,
    dirty: bool,
    deferred: bool,
}

pub(super) struct Restore {
    candidates: VecDeque<i64>,
    pub(super) startup: bool,
}

impl RunTabs {
    fn index(&self, id: i64) -> Option<usize> {
        self.open.iter().position(|tab| tab.id() == id)
    }

    fn update(&mut self, tab: Tab) {
        let id = tab.id();
        match self.index(id) {
            Some(i) if self.last == Some(id) && self.open[i] == tab => return,
            Some(i) => self.open[i] = tab,
            None => self.open.push(tab),
        }
        self.last = Some(id);
        self.dirty = true;
    }

    fn remove(&mut self, id: i64) {
        if let Some(i) = self.index(id) {
            self.open.remove(i);
            if self.last == Some(id) {
                self.last = self.open.get(i).or_else(|| self.open.last()).map(Tab::id);
            }
            self.dirty = true;
        }
    }

    // Keep the active Session at the v1 root for older readers. The inactive
    // checkpoints, in strip order, omit the root so it cannot diverge from a copy.
    fn encode(&self) -> serde_json::Result<String> {
        let Some(index) = self.last.and_then(|id| self.index(id)) else {
            return Ok(serde_json::json!({"version": VERSION, "closed": true}).to_string());
        };
        let mut value = serde_json::to_value(&self.open[index])?;
        if self.open.len() > 1 {
            value["active_index"] = index.into();
            value["tabs"] = serde_json::to_value(
                self.open
                    .iter()
                    .filter(|t| Some(t.id()) != self.last)
                    .collect::<Vec<_>>(),
            )?;
        }
        serde_json::to_string(&value)
    }

    // A missing preference means first launch. An explicit empty strip means
    // the user closed the last tab and should not get it back on next launch.
    fn decode(raw: &str, available: &HashSet<i64>) -> Option<Self> {
        let mut value: serde_json::Value = serde_json::from_str(raw).ok()?;
        if value.get("version")?.as_u64()? != u64::from(VERSION) {
            return None;
        }
        if value["closed"].as_bool() == Some(true) {
            return Some(Self::default());
        }
        let index = value["active_index"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        let inactive = value.as_object_mut()?.remove("tabs");
        let read = |value| {
            serde_json::from_value::<Tab>(value)
                .ok()
                .filter(|tab| tab.session.version == VERSION && available.contains(&tab.id()))
        };
        let current = read(value);
        let mut seen = HashSet::new();
        if let Some(tab) = &current {
            seen.insert(tab.id());
        }
        let mut dirty = current.is_none();
        let mut open = Vec::new();
        let mut position = 0;
        if let Some(serde_json::Value::Array(values)) = inactive {
            for (i, value) in values.into_iter().enumerate() {
                if let Some(tab) = read(value)
                    && seen.insert(tab.id())
                {
                    position += usize::from(i < index);
                    open.push(tab);
                } else {
                    dirty = true;
                }
            }
        }
        if let Some(tab) = current {
            open.insert(position, tab);
        }
        let last = open.get(position).or_else(|| open.last())?.id();
        Some(Self {
            open,
            last: Some(last),
            dirty,
            deferred: false,
        })
    }

    fn candidates(&self) -> VecDeque<i64> {
        let i = self.last.and_then(|id| self.index(id)).unwrap_or_default();
        self.open[i..]
            .iter()
            .chain(self.open[..i].iter().rev())
            .map(Tab::id)
            .collect()
    }
}

impl State {
    // The Runs sidebar can return directly to Selection::Latest, bypassing the
    // replay loader. Rebind once after the selection changes, never on a live tick.
    pub(crate) fn resume_latest_tab(&mut self) -> bool {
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

    pub(crate) fn run_tab_ids(&self) -> impl ExactSizeIterator<Item = i64> + '_ {
        self.workspace.tabs.open.iter().map(Tab::id)
    }

    pub fn save_workspace(&mut self) {
        if self.replays.closed || self.workspace.restore.is_some() {
            return;
        }
        self.resume_latest_tab();
        if let Some(id) = self.completed_run_id()
            && self.display_run().is_some()
        {
            let tab = Tab::capture(self, id);
            self.workspace.tabs.update(tab);
            // A pending read is not a committed selection. The current view remains
            // editable and is captured again immediately before replacing it.
            if self.loading_replay().is_none() {
                self.persist_tabs();
            }
        }
    }

    fn persist_tabs(&mut self) {
        self.write_tabs(self.busy());
    }

    pub(crate) fn flush_deferred_tabs(&mut self) {
        if self.workspace.tabs.deferred {
            self.write_tabs(false);
        }
    }

    fn write_tabs(&mut self, defer_busy: bool) {
        let tabs = &mut self.workspace.tabs;
        if !self.ui.restore_run || !tabs.dirty || self.replays.closed {
            return;
        }
        let Some(db) = &self.archive else { return };
        let json = tabs.encode().expect("serializable workspace");
        match db.write_preference(PREFERENCE, &json, defer_busy) {
            Ok(saved) => {
                tabs.dirty = !saved;
                tabs.deferred = !saved;
            }
            Err(error) => {
                self.archive_error = Some(format!("Could not save analysis workspace: {error}"))
            }
        }
    }

    pub(crate) fn close_run_tab(&mut self, id: i64) {
        self.remove_tab(id, false);
    }

    /// Call only after the library has committed the deletion. A summary or a
    /// still-loading replay can be selected without ever having opened a tab.
    pub(crate) fn forget_record(&mut self, id: i64) {
        self.records.retain(|record| record.id != id);
        self.remove_tab(id, true);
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

    fn remove_tab(&mut self, id: i64, deleted: bool) {
        if self.replays.closed || (!deleted && self.workspace.tabs.index(id).is_none()) {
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
        self.workspace.tabs.remove(id);
        self.persist_tabs();
        if (active || replacing) && !self.workspace.tabs.open.is_empty() {
            self.workspace.restore = Some(Restore {
                candidates: self.workspace.tabs.candidates(),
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
            .and_then(|raw| RunTabs::decode(&raw, &available));
        if saved.as_ref().is_some_and(|tabs| tabs.open.is_empty()) {
            return;
        }
        self.workspace.tabs = saved.unwrap_or_default();
        let mut candidates = self.workspace.tabs.candidates();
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
            self.workspace.tabs.remove(id);
        }
        self.workspace.cancel_restore();
        false
    }

    pub(crate) fn skip_bad_tab(&mut self, id: i64) {
        if self.workspace.restore.is_some()
            || !self
                .records
                .iter()
                .any(|e| e.id == id && e.outcome == Outcome::Complete)
        {
            self.workspace.tabs.remove(id);
            if !self.workspace.restoring() {
                self.persist_tabs();
            }
        }
    }

    pub(crate) fn finish_restore(&mut self, id: i64) {
        self.workspace.cancel_restore();
        if self.completed_run_id() == Some(id)
            && let Some(i) = self.workspace.tabs.index(id)
        {
            let tab = self.workspace.tabs.open[i].clone();
            tab.apply(self);
        }
    }
}

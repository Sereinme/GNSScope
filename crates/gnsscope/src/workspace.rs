//! Analysis panes share the selected run and transport. Only their view state is local.
use crate::{Dock, Outcome, Page, Selection, State, workbench};
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, ops::Deref};
use workbench::diagnostics::Measurements;

mod checkpoints;
use checkpoints::{Checkpoints, Restore};

#[cfg(test)]
mod tests;

const PREFERENCE: &str = "analysis_workspace";
const VERSION: u32 = 1;
const PRESET_VERSION: u32 = 1;
const HISTORY_LIMIT: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Side {
    #[default]
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Left => "analysis-left",
            Self::Right => "analysis-right",
        }
    }
}

#[derive(Default)]
struct Pane {
    page: Page,
    focus_prn: Option<u8>,
    diagnostics: workbench::diagnostics::DiagnosticsState,
    overview: workbench::observations::OverviewState,
    tracking_viewport_height: f32,
}

/// A render borrows the selected pane plus the shared state, including the run itself.
pub(crate) struct Analysis<'a> {
    shared: &'a State,
    pub side: Side,
    pub page: Page,
    pub focus_prn: Option<u8>,
    pub diagnostics: &'a workbench::diagnostics::DiagnosticsState,
    pub overview: &'a workbench::observations::OverviewState,
    pub tracking_viewport_height: f32,
}

impl<'a> Analysis<'a> {
    pub fn shared(&self) -> &'a State {
        self.shared
    }

    pub fn control_key(&self, key: &str) -> String {
        self.shared.control_key(self.side, key)
    }
}

impl Deref for Analysis<'_> {
    type Target = State;

    fn deref(&self) -> &State {
        self.shared
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct View {
    page: Page,
    prn: Option<u8>,
    single_tracking: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    loss: Option<crate::loss::Loss>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Location {
    cursor: usize,
    active: Side,
    left: View,
    right: Option<View>,
    events: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Session {
    version: u32,
    run_id: i64,
    location: Location,
    #[serde(
        default,
        skip_serializing_if = "Measurement::empty",
        deserialize_with = "read_measurement"
    )]
    measurement: Measurement,
}

// Discard malformed optional anchors without losing the run or the pane layout.
fn read_measurement<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Measurement, D::Error> {
    let raw = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value(raw).unwrap_or_default())
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Measurement {
    anchor_ms: Option<usize>,
    level: u32,
    metric: crate::actions::Metric,
    left: Measurements,
    right: Option<Measurements>,
}

impl Measurement {
    fn empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(crate) struct Preset {
    version: u32,
    left: View,
    right: Option<View>,
    active: Side,
    sidebars: crate::layout::SidebarLayout,
    focused: bool,
}

impl Preset {
    pub(crate) fn decode(json: &str) -> Option<Self> {
        let preset: Self = serde_json::from_str(json).ok()?;
        (preset.version == PRESET_VERSION
            && (preset.right.is_some() || preset.active == Side::Left)
            && [Some(preset.left), preset.right]
                .into_iter()
                .flatten()
                .all(|view| {
                    view.loss.is_none() && view.prn.is_none_or(|prn| (1..=32).contains(&prn))
                })
            && preset.sidebars.runs_width.is_finite()
            && preset.sidebars.config_width.is_finite())
        .then_some(preset)
    }
}

#[derive(Default)]
pub(crate) struct Workspace {
    active: Side,
    inactive: Option<Pane>,
    back: VecDeque<Location>,
    forward: VecDeque<Location>,
    navigating: bool,
    checkpoints: Checkpoints,
    latest_to_resume: Option<i64>,
    restore: Option<Restore>,
}

impl Workspace {
    pub(super) fn restoring(&self) -> bool {
        self.restore.as_ref().is_some_and(|r| r.startup)
    }

    pub(super) fn discard_startup(&mut self) {
        self.checkpoints = Checkpoints::default();
        self.cancel_restore();
    }

    pub(super) fn cancel_restore(&mut self) {
        self.restore = None;
    }
}

fn push(history: &mut VecDeque<Location>, location: Location) {
    if history.back() == Some(&location) {
        return;
    }
    if history.len() == HISTORY_LIMIT {
        history.pop_front();
    }
    history.push_back(location);
}

impl State {
    pub fn split(&self) -> bool {
        self.workspace.inactive.is_some()
    }

    pub fn active_side(&self) -> Side {
        self.workspace.active
    }

    pub fn analysis(&self, side: Side) -> Analysis<'_> {
        if side != self.active_side()
            && let Some(pane) = &self.workspace.inactive
        {
            return Analysis {
                shared: self,
                side,
                page: pane.page,
                focus_prn: pane.focus_prn,
                diagnostics: &pane.diagnostics,
                overview: &pane.overview,
                tracking_viewport_height: pane.tracking_viewport_height,
            };
        }
        Analysis {
            shared: self,
            side,
            page: self.page,
            focus_prn: self.focus_prn,
            diagnostics: &self.diagnostics,
            overview: &self.overview,
            tracking_viewport_height: self.tracking_viewport_height,
        }
    }

    fn swap_panes(&mut self) {
        let Some(other) = &mut self.workspace.inactive else {
            return;
        };
        std::mem::swap(&mut self.page, &mut other.page);
        std::mem::swap(&mut self.focus_prn, &mut other.focus_prn);
        std::mem::swap(&mut self.diagnostics, &mut other.diagnostics);
        std::mem::swap(&mut self.overview, &mut other.overview);
        std::mem::swap(
            &mut self.tracking_viewport_height,
            &mut other.tracking_viewport_height,
        );
        self.workspace.active = self.workspace.active.other();
    }

    /// Route layout, hover and wheel callbacks to their owning pane without changing focus.
    pub fn in_pane<R>(&mut self, side: Side, f: impl FnOnce(&mut Self) -> R) -> R {
        let swap = self.split() && side != self.active_side();
        if swap {
            self.swap_panes();
        }
        let result = f(self);
        if swap {
            self.swap_panes();
        }
        result
    }

    pub fn pane_diagnostics_mut(
        &mut self,
        side: Side,
    ) -> &mut workbench::diagnostics::DiagnosticsState {
        if side != self.workspace.active
            && let Some(pane) = &mut self.workspace.inactive
        {
            &mut pane.diagnostics
        } else {
            &mut self.diagnostics
        }
    }

    /// Rune focus requests use element keys, with no ancestor selector.
    pub fn control_key(&self, side: Side, key: &str) -> String {
        if self.split() && side == Side::Right {
            format!("right-{key}")
        } else {
            key.to_owned()
        }
    }

    pub fn activate_side(&mut self, side: Side) {
        if self.split() && side != self.active_side() {
            self.navigate(|s| {
                s.transport.event_log = false;
                s.swap_panes();
            });
        }
    }

    pub fn toggle_split(&mut self) {
        if self.split() {
            self.close_side(self.active_side().other());
        } else {
            let page = if self.page == Page::Observations {
                Page::Tracking
            } else {
                Page::Observations
            };
            self.open_other(page, self.focus_prn, false, None);
        }
    }

    pub fn close_side(&mut self, side: Side) {
        if self.split() {
            self.navigate(|s| {
                if s.active_side() == side {
                    s.swap_panes();
                    s.transport.event_log = false;
                }
                s.workspace.inactive = None;
                s.workspace.active = Side::Left;
            });
        }
    }

    pub fn open_other(&mut self, page: Page, prn: Option<u8>, single: bool, epoch: Option<usize>) {
        if self.display_run().is_none() {
            return;
        }
        self.navigate(|s| {
            s.workspace.inactive.get_or_insert_with(Pane::default);
            s.swap_panes();
            s.choose_page(page);
            s.set_focus_prn(prn);
            if page == Page::Tracking {
                s.diagnostics.set_single_tracking(single && prn.is_some());
            }
            if let Some(epoch) = epoch {
                s.seek(epoch);
            }
        });
    }

    pub fn open_single_tracking(&mut self, prn: u8) {
        self.navigate(|s| {
            s.choose_page(Page::Tracking);
            s.set_focus_prn(Some(prn));
            s.diagnostics.set_single_tracking(true);
        });
    }

    fn location(&self) -> Location {
        let view = |side| {
            let pane = self.analysis(side);
            View {
                page: pane.page,
                prn: pane.focus_prn,
                single_tracking: pane.diagnostics.single_tracking(),
                loss: pane.diagnostics.loss,
            }
        };
        Location {
            cursor: self.cursor(),
            active: self.active_side(),
            left: view(Side::Left),
            right: self.split().then(|| view(Side::Right)),
            events: self.transport.event_log,
        }
    }

    fn apply_views(&mut self, location: Location) {
        fn apply(s: &mut State, view: View) {
            if s.page != view.page {
                s.diagnostics.leave_page();
            }
            s.page = view.page;
            s.set_focus_prn(view.prn.filter(|prn| {
                let cfg = s.shown_settings();
                if cfg.components() {
                    cfg.prns().contains(prn)
                } else {
                    (1..=32).contains(prn)
                }
            }));
            s.diagnostics.set_single_tracking(
                view.page == Page::Tracking && s.focus_prn.is_some() && view.single_tracking,
            );
            let loss = view.loss.filter(|loss| {
                s.diagnostics.single_tracking()
                    && Some(loss.prn) == s.focus_prn
                    && s.display_run()
                        .is_some_and(|run| loss.evidence(run).is_some())
            });
            s.diagnostics.review_loss(loss);
        }
        let navigating = std::mem::replace(&mut self.workspace.navigating, true);
        if self.active_side() == Side::Right {
            self.swap_panes();
        }
        apply(self, location.left);
        if let Some(right) = location.right {
            self.workspace.inactive.get_or_insert_with(Pane::default);
            self.swap_panes();
            apply(self, right);
            if location.active == Side::Left {
                self.swap_panes();
            }
        } else {
            self.workspace.inactive = None;
        }
        self.transport.event_log = location.events;
        self.transport.event_reveal = self.transport.event_reveal.wrapping_add(1);
        self.dock = Dock::Analysis;
        self.shortcuts = false;
        self.workspace.navigating = navigating;
    }

    fn apply_location(&mut self, location: Location) {
        self.apply_views(location);
        self.seek(location.cursor);
    }

    pub(crate) fn capture_preset(&self) -> Preset {
        let loc = self.location();
        let portable = |view| View { loss: None, ..view };
        let (sidebars, focused) = self.preset_sidebars();
        Preset {
            version: PRESET_VERSION,
            left: portable(loc.left),
            right: loc.right.map(portable),
            active: loc.active,
            sidebars,
            focused,
        }
    }

    pub(crate) fn apply_preset(&mut self, preset: Preset) {
        if self.display_run().is_none() {
            return;
        }
        self.navigate(|s| {
            s.apply_views(Location {
                left: preset.left,
                right: preset.right,
                active: preset.active,
                events: false,
                ..s.location()
            });
            s.apply_preset_sidebars(preset.sidebars, preset.focused);
        });
    }

    pub fn navigate(&mut self, act: impl FnOnce(&mut Self)) {
        if self.workspace.navigating || self.display_run().is_none() {
            act(self);
            return;
        }
        let before = self.location();
        self.workspace.navigating = true;
        act(self);
        self.workspace.navigating = false;
        self.record_navigation(before);
    }

    fn record_navigation(&mut self, before: Location) {
        if before != self.location() {
            push(&mut self.workspace.back, before);
            self.workspace.forward.clear();
            self.save_workspace();
        }
    }

    /// A completed scrub records its origin once. Intermediate seeks only move the transport.
    pub fn finish_seek(&mut self, origin: usize) {
        self.record_navigation(Location {
            cursor: origin,
            ..self.location()
        });
    }

    pub fn can_navigate(&self, forward: bool) -> bool {
        let stack = if forward {
            &self.workspace.forward
        } else {
            &self.workspace.back
        };
        let current = self.location();
        stack.iter().any(|location| *location != current)
    }

    pub fn navigate_history(&mut self, forward: bool) {
        let current = self.location();
        let (from, to) = if forward {
            (&mut self.workspace.forward, &mut self.workspace.back)
        } else {
            (&mut self.workspace.back, &mut self.workspace.forward)
        };
        while let Some(location) = from.pop_back() {
            if location != current {
                push(to, current);
                self.apply_location(location);
                self.close_research();
                self.save_workspace();
                return;
            }
        }
    }

    pub fn reset_workspace(&mut self) {
        self.save_workspace();
        self.workspace.latest_to_resume = self.latest_record;
        self.context_menu = None;
        self.workspace.active = Side::Left;
        self.workspace.inactive = None;
        self.workspace.back.clear();
        self.workspace.forward.clear();
    }

    pub fn set_event_log(&mut self, open: bool) {
        self.navigate(|s| {
            if open {
                s.close_research();
            }
            s.transport.event_log = open;
        });
    }

    fn capture_session(&self, run_id: i64) -> Session {
        Session {
            version: VERSION,
            run_id,
            location: self.location(),
            measurement: Measurement {
                anchor_ms: self.transport.anchor,
                level: self.transport.level,
                metric: self.transport.metric,
                left: self.analysis(Side::Left).diagnostics.measurements(),
                right: self
                    .split()
                    .then(|| self.analysis(Side::Right).diagnostics.measurements())
                    .filter(|m| *m != Measurements::default()),
            },
        }
    }

    pub(crate) fn completed_run_id(&self) -> Option<i64> {
        match &self.selection {
            Selection::History(replay) if replay.entry.outcome == Outcome::Complete => {
                Some(replay.entry.id)
            }
            // Failed and cancelled jobs have a history ID but no replay data.
            Selection::Latest if self.run.is_some() => self.latest_record,
            _ => None,
        }
    }

    fn apply_session(&mut self, saved: Session) {
        self.apply_location(saved.location);
        for (side, anchors) in [
            (Side::Left, Some(saved.measurement.left)),
            (Side::Right, saved.measurement.right),
        ] {
            if side == Side::Right && !self.split() {
                continue;
            }
            if let Some(anchors) = anchors.filter(|m| *m != Measurements::default()) {
                let mut diagnostics = std::mem::take(self.pane_diagnostics_mut(side));
                if let Some(run) = self.display_run() {
                    diagnostics.restore_measurements(anchors, run);
                }
                *self.pane_diagnostics_mut(side) = diagnostics;
            }
        }
        self.transport.level = saved.measurement.level.min(8);
        self.transport.metric = saved.measurement.metric;
        self.transport.anchor = saved.measurement.anchor_ms.filter(|ms| {
            self.display_run()
                .is_some_and(|r| *ms <= r.epoch_ms(self.last(), self.shown_settings()))
        });
    }

    pub fn finish_session(&mut self) {
        if self.replays.closed {
            return;
        }
        self.save_workspace();
        self.flush_deferred_workspace();
        self.replays.closed = true;
        self.cancel_replay();
        self.replays.shutdown();
        self.cancel();
    }
}

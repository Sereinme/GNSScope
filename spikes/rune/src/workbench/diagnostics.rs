//! Signal, Acquisition, Tracking, Navigation, Position and Compare pages.
//!
//! Every value is read from the stored epoch under the shared timeline cursor, so each page
//! shows the same instant. Missing measurements stay missing and say why.
use super::Theme;
use crate::State;
use data::{AcqSort, Basis, Metric, Reference};
use rune::{El, col};

mod acquisition;
mod chart;
mod compare;
mod data;
mod navigation;
mod position;
mod signal;
mod tracking;
mod widgets;

/// Interaction state of the diagnostic pages. Never persisted.
#[derive(Default)]
pub(crate) struct DiagnosticsState {
    metric: Metric,
    raw_tracking: bool,
    charts: chart::Charts,
    acq_sort: AcqSort,
    acq_descending: bool,
    reference: Reference,
    /// Epoch index chosen as the position reference when [`Reference::Pinned`] is active.
    pinned: Option<usize>,
    basis: Basis,
}

pub(super) fn view(state: &State, t: Theme, stacked: bool) -> El {
    let page = match state.page {
        crate::Page::Signal => signal::view(state, t, stacked, None),
        crate::Page::Acquisition => acquisition::view(state, t, stacked),
        crate::Page::Tracking => tracking::view(state, t, stacked, None),
        crate::Page::Navigation => navigation::view(state, t, stacked),
        crate::Page::Position => position::view(state, t, stacked, None),
        crate::Page::Compare => compare::view(state, t, stacked, None),
        #[allow(unreachable_patterns)]
        _ => unreachable!("diagnostics::view serves only the six diagnostic pages"),
    };
    let mut content = col().key("diagnostics-page").min_w(0.0).gap(8.0);
    // The compact title bar already identifies the example as simulated.
    if !(state.page == crate::Page::Tracking && stacked)
        && let Some(notice) = widgets::simulated_notice(state, t)
    {
        content = content.child(notice);
    }
    content.child(page)
}

pub(super) fn expanded(state: &State, t: Theme, chrome: f32) -> Option<El> {
    let id = state.diagnostics.charts.expanded?;
    let content = match state.page {
        crate::Page::Signal => signal::view(state, t, false, Some(id)),
        crate::Page::Tracking => tracking::view(state, t, false, Some(id)),
        crate::Page::Position => position::view(state, t, false, Some(id)),
        crate::Page::Compare => compare::view(state, t, false, Some(id)),
        _ => return None,
    };
    Some(chart::expanded(state, content, t, chrome, id))
}

pub(crate) fn close_expanded(state: &mut State, tx: &mut rune::Tx) -> bool {
    chart::close(state, tx)
}

impl DiagnosticsState {
    pub(crate) fn leave_page(&mut self) {
        self.charts.expanded = None;
    }
}

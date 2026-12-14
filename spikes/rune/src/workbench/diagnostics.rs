//! Signal, Acquisition, Tracking, Navigation, Position and Compare pages.
//!
//! Every value is read from the stored epoch under the shared timeline cursor, so each page
//! shows the same instant. Missing measurements stay missing and say why.
use super::Theme;
use crate::State;
use data::{AcqSort, Basis, Metric, Reference};
use rune::{El, col};

mod acquisition;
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
    acq_sort: AcqSort,
    acq_descending: bool,
    reference: Reference,
    /// Epoch index chosen as the position reference when [`Reference::Pinned`] is active.
    pinned: Option<usize>,
    basis: Basis,
}

pub(super) fn view(state: &State, t: Theme, stacked: bool) -> El {
    let page = match state.page {
        crate::Page::Signal => signal::view(state, t, stacked),
        crate::Page::Acquisition => acquisition::view(state, t, stacked),
        crate::Page::Tracking => tracking::view(state, t, stacked),
        crate::Page::Navigation => navigation::view(state, t, stacked),
        crate::Page::Position => position::view(state, t, stacked),
        crate::Page::Compare => compare::view(state, t, stacked),
        #[allow(unreachable_patterns)]
        _ => unreachable!("diagnostics::view serves only the six diagnostic pages"),
    };
    let mut content = col().key("diagnostics-page").min_w(0.0).gap(8.0);
    if let Some(notice) = widgets::simulated_notice(state, t) {
        content = content.child(notice);
    }
    content.child(page)
}

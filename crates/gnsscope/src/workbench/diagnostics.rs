//! Signal, Acquisition, Tracking, Navigation, Position and Compare pages.
//!
//! Diagnostics use the shared timeline cursor. Acquisition can also inspect an earlier
//! saved scan. Missing measurements stay missing and say why.
use super::Theme;
use crate::State;
use crate::workspace::Analysis;
pub(crate) use data::Metric as TrackingMetric;
use data::{AcqSort, Basis, Metric, Reference};
pub(crate) use measurements::Measurements;
use rune::{El, col, el};

mod acquisition;
mod chart;
mod compare;
mod data;
pub(super) mod inspector;
mod measurements;
mod navigation;
mod position;
mod signal;
mod tracking;
mod widgets;

/// Live page state. Only [`Measurements`] crosses a session boundary.
#[derive(Default)]
pub(crate) struct DiagnosticsState {
    pub(crate) loss: Option<crate::loss::Loss>,
    pub(super) choose_tracking_peer: bool,
    metric: Metric,
    raw_tracking: bool,
    correlators: tracking::CorrelatorCache,
    single_tracking: chart::single::Interaction,
    charts: chart::Charts,
    acquisition: acquisition::Explorer,
    acq_sort: AcqSort,
    acq_descending: bool,
    reference: Reference,
    /// Epoch index chosen as the position reference when [`Reference::Pinned`] is active.
    pinned: Option<usize>,
    basis: Basis,
    // This follows the same reset as the chart interactions when the selected run changes.
    pub(super) inspector: inspector::Inspector,
}

pub(super) fn view(state: &Analysis<'_>, t: Theme, stacked: bool) -> El {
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
    let content = col().key("diagnostics-page").min_w(0.0).fill(t.panel);
    let mut content = match state.page {
        crate::Page::Acquisition | crate::Page::Tracking => content.gap(8.0),
        _ => content,
    };
    // The compact title bar already identifies the example as simulated.
    if !(state.page == crate::Page::Tracking && stacked)
        && !(state.page == crate::Page::Acquisition && state.diagnostics.acquisition.shows_matrix())
        && let Some(notice) = widgets::simulated_notice(state, t)
    {
        content = content.child(notice);
    }
    let content = content.child(page);
    if state.page == crate::Page::Tracking && state.diagnostics.single_tracking.active {
        let plot_height = chart::single::plot_height(state);
        let side = state.side;
        content.on_layout_tx(move |s: &mut State, [_, _, _, height], tx| {
            s.in_pane(side, |s| {
                s.diagnostics
                    .single_tracking
                    .measure_controls(height - plot_height, tx);
            });
        })
    } else {
        content
    }
}

fn section_rule(t: Theme) -> El {
    el().w_full().h(1.0).fill(t.grid)
}

pub(super) fn tracking_scroll(state: &Analysis<'_>, scroll: El) -> El {
    if state.page == crate::Page::Tracking {
        let side = state.side;
        scroll.on_layout_tx(move |s: &mut State, [_, _, _, height], tx| {
            s.in_pane(side, |s| {
                chart::single::measure_height(&mut s.tracking_viewport_height, height, tx);
            });
        })
    } else {
        scroll
    }
}

pub(crate) fn chart_expanded(state: &State) -> bool {
    state.diagnostics.charts.expanded.is_some()
}

pub(super) fn expanded(state: &State, t: Theme, chrome: f32) -> Option<El> {
    let id = state.diagnostics.charts.expanded?;
    let pane = &state.analysis(state.active_side());
    let content = match state.page {
        crate::Page::Signal => signal::view(pane, t, false, Some(id)),
        crate::Page::Tracking => tracking::view(pane, t, false, Some(id)),
        crate::Page::Position => position::view(pane, t, false, Some(id)),
        crate::Page::Compare => compare::view(pane, t, false, Some(id)),
        _ => return None,
    };
    Some(chart::expanded(state, content, t, chrome, id))
}

pub(crate) fn close_expanded(state: &mut State, tx: &mut rune::Tx) -> bool {
    chart::close(state, tx)
}

pub(super) fn compare_tracking(s: &mut State, prn: u8) {
    let Some(run) = s.display_run() else {
        return;
    };
    if !s.diagnostics.single_tracking() || s.focus_prn == Some(prn) || !(1..=32).contains(&prn) {
        return;
    }
    if let Some(loss) = s.diagnostics.loss {
        let Some(evidence) = loss.evidence(run) else {
            return;
        };
        let rate = s.shown_settings().sample_rate_hz.max(1) as f64;
        if !loss
            .comparisons(run, loss.interval(run, &evidence, rate), rate)
            .contains(&prn)
        {
            return;
        }
    } else if !super::locked::prns(&run.epochs)[usize::from(prn)] {
        return;
    }
    s.navigate(|s| {
        let side = s.active_side();
        s.open_other(crate::Page::Tracking, Some(prn), true, None);
        s.diagnostics.review_loss(None);
        s.activate_side(side);
        chart::single::sync_peer(s);
    });
}

impl DiagnosticsState {
    pub(crate) fn rewind_spectrum(&mut self, cursor: usize) {
        self.charts.spectrum.rewind(cursor)
    }
    pub(crate) fn review_loss(&mut self, loss: Option<crate::loss::Loss>) {
        if self.loss != loss {
            self.loss = loss;
            self.choose_tracking_peer = false;
            self.reset_single_range();
        }
    }

    pub(crate) fn reset_single_range(&mut self) {
        self.single_tracking.reset_range();
    }
    pub(crate) fn single_tracking(&self) -> bool {
        self.single_tracking.active
    }

    pub(crate) fn set_single_tracking(&mut self, active: bool) {
        if self.single_tracking.active != active {
            self.choose_tracking_peer = false;
            if !active {
                self.review_loss(None);
            }
            self.single_tracking = Default::default();
            self.single_tracking.active = active;
            self.charts.expanded = None;
        }
    }

    pub(crate) fn set_tracking_metric(&mut self, index: usize) {
        let Some(&metric) = Metric::ALL.get(index) else {
            return;
        };
        if self.metric != metric {
            self.charts.reset_tracking_axis();
            self.metric = metric;
        }
        self.single_tracking = Default::default();
        self.review_loss(None);
        self.charts.expanded = None;
    }

    pub(crate) fn leave_page(&mut self) {
        self.choose_tracking_peer = false;
        self.review_loss(None);
        self.charts.expanded = None;
        self.single_tracking = Default::default();
        self.acquisition.clear_gesture();
    }

    pub(crate) fn change_tracking_focus(&mut self, selected: bool) {
        self.choose_tracking_peer = false;
        self.loss = None;
        self.acquisition.follow_focus();
        if selected {
            self.single_tracking.clear_pointer();
        } else {
            self.single_tracking = Default::default();
        }
    }
}

//! Small, per-pane anchors into an immutable L1 snapshot.
use super::chart::{Id, spectrum::Bin};
use super::{Basis, DiagnosticsState, Metric, Reference, acquisition, data, inspector};
use crate::receiver::Run;
use crate::telemetry::Telemetry;
use crate::workbench::locked;
use serde::{Deserialize, Serialize};

type Markers = [Option<usize>; 2];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Measurements {
    tracking: Markers,
    metric: Metric,
    iq_level: Markers,
    iq_dc: Markers,
    position: Markers,
    reference: Reference,
    pinned: Option<usize>,
    compare: Markers,
    basis: Basis,
    spectrum: [Option<Bin>; 2],
    frequency: Option<Bin>,
    inspector: Option<inspector::Context>,
    acquisition: acquisition::Selection,
}

fn valid_fix(t: &Telemetry) -> bool {
    data::is_new_pvt(t)
        && t.position.as_ref().is_some_and(|p| {
            (-90.0..=90.0).contains(&p.latitude_deg)
                && (-180.0..=180.0).contains(&p.longitude_deg)
                && p.altitude_m.is_finite()
                && p.ecef.is_none_or(|xyz| xyz.into_iter().all(f64::is_finite))
        })
}

fn has_metric(t: &Telemetry, metric: Metric) -> bool {
    locked::satellites(&t.satellites).any(|sat| {
        (1..=32).contains(&sat.prn)
            && metric
                .value(sat, t.tracks.iter().find(|v| v.prn == sat.prn))
                .is_some()
    })
}

fn has_comparison(t: &Telemetry, basis: Basis) -> bool {
    data::is_new_pvt(t)
        && basis.pick(&t.candidates).is_some_and(|base| {
            t.candidates.iter().any(|c| {
                matches!(c.kind.as_str(), "Raw" | "Smoothed" | "Kalman")
                    && data::delta(c, base).is_some_and(|d| (d.horizontal() as f32).is_finite())
            })
        })
}

impl DiagnosticsState {
    pub(crate) fn measurements(&self) -> Measurements {
        Measurements {
            tracking: self.charts.markers(Id::Tracking),
            metric: self.metric,
            iq_level: self.charts.markers(Id::IqLevel),
            iq_dc: self.charts.markers(Id::IqDc),
            position: self.charts.markers(Id::Position),
            reference: self.reference,
            pinned: self.pinned,
            compare: self.charts.markers(Id::Compare),
            basis: self.basis,
            spectrum: self.charts.spectrum.markers,
            frequency: self.charts.spectrum.cursor,
            inspector: self.inspector.pinned,
            acquisition: self.acquisition.selection(),
        }
    }

    pub(crate) fn restore_measurements(&mut self, saved: Measurements, run: &Run) {
        let saved = if run.cm.is_some() || run.epochs.is_empty() {
            Measurements::default()
        } else {
            saved
        };
        let any = |test: &dyn Fn(&Telemetry) -> bool| run.epochs.iter().any(|e| test(&e.telemetry));
        self.metric = saved.metric;
        self.basis = saved.basis;
        self.pinned = saved
            .pinned
            .filter(|&i| run.epochs.get(i).is_some_and(|e| valid_fix(&e.telemetry)));
        self.reference = match saved.reference {
            Reference::Pinned if self.pinned.is_none() => Reference::default(),
            other => other,
        };
        // An interval may span gaps, including missing samples at either end.
        // Require a source series somewhere in the run, not at every endpoint.
        let mut restore = |id, pair: Markers, available: &dyn Fn(&Telemetry) -> bool| {
            let indices = pair.map(|i| i.filter(|&i| i < run.epochs.len()));
            let valid = indices != [None; 2] && any(available);
            self.charts
                .set_markers(id, if valid { indices } else { [None; 2] });
        };
        restore(Id::Tracking, saved.tracking, &|t| {
            has_metric(t, saved.metric)
        });
        restore(Id::IqLevel, saved.iq_level, &|t| t.iq.is_some());
        restore(Id::IqDc, saved.iq_dc, &|t| t.iq.is_some());
        restore(Id::Position, saved.position, &|t| {
            self.reference == saved.reference && valid_fix(t)
        });
        restore(Id::Compare, saved.compare, &|t| {
            has_comparison(t, saved.basis)
        });
        self.charts.spectrum.markers = saved.spectrum.map(|b| b.filter(|b| b.valid(run)));
        self.charts.spectrum.cursor = saved.frequency.filter(|b| b.valid(run));
        self.inspector.pinned = saved.inspector.filter(|c| {
            c.index < run.epochs.len()
                && c.prn.is_none_or(|prn| {
                    (1..=32).contains(&prn)
                        && any(&|t| {
                            t.satellites.iter().any(|s| s.prn == prn)
                                || t.acquisitions.iter().any(|a| a.prn == prn)
                                || t.acq_grids.iter().any(|g| g.prn == prn)
                                || t.nav.iter().any(|n| n.prn == prn)
                                || t.tracks.iter().any(|v| v.prn == prn)
                        })
                })
        });
        self.acquisition.restore_selection(saved.acquisition, run);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::diagnostics::Measurements;

    #[test]
    fn pane_round_trip_preserves_distinct_time_markers_and_dimensions() {
        let run = crate::demo::run();
        let fix = run
            .epochs
            .iter()
            .position(|e| valid_fix(&e.telemetry))
            .unwrap();
        let prn = run
            .epochs
            .iter()
            .flat_map(|e| &e.telemetry.satellites)
            .next()
            .unwrap()
            .prn;
        let mut left = DiagnosticsState {
            metric: Metric::Doppler,
            basis: Basis::Raw,
            reference: Reference::Pinned,
            pinned: Some(fix),
            ..Default::default()
        };
        left.inspector.pinned = Some(inspector::Context {
            index: 0,
            prn: Some(prn),
        });
        for (i, id) in [
            Id::Tracking,
            Id::IqLevel,
            Id::IqDc,
            Id::Position,
            Id::Compare,
        ]
        .into_iter()
        .enumerate()
        {
            left.charts.set_markers(id, [Some(i + 5), Some(i)]);
        }
        let saved = left.measurements();
        left.charts.expanded = Some(Id::Position);
        left.inspector.configuration = true;
        left.choose_tracking_peer = true;
        assert_eq!(left.measurements(), saved);
        let json = serde_json::to_string(&saved).unwrap();
        let mut restored = DiagnosticsState::default();
        restored.restore_measurements(serde_json::from_str(&json).unwrap(), &run);
        assert_eq!(restored.measurements(), saved);
        assert!(!restored.inspector.configuration && !restored.choose_tracking_peer);
        assert_eq!(restored.charts.expanded, None);
        restored.restore_measurements(Measurements::default(), &run);
        assert_eq!(restored.measurements(), Measurements::default());
        assert_eq!(left.measurements(), saved);
    }

    #[test]
    fn held_fixes_are_valid_interval_endpoints_but_not_reference_sources() {
        let run = data::tests::labsat_pvt_replay();
        let fix = run
            .epochs
            .iter()
            .position(|e| valid_fix(&e.telemetry))
            .unwrap();
        let held = fix + 1;
        let saved = Measurements {
            tracking: [Some(1), None],
            iq_level: [None, Some(1)],
            iq_dc: [Some(1); 2],
            position: [Some(fix), Some(held)],
            pinned: Some(fix),
            reference: Reference::Pinned,
            compare: [Some(usize::MAX), Some(held)],
            inspector: Some(inspector::Context {
                index: held,
                prn: None,
            }),
            ..Default::default()
        };
        let mut state = DiagnosticsState::default();
        state.restore_measurements(saved, &run);
        let filtered = state.measurements();
        assert_eq!(filtered.position, saved.position);
        assert_eq!(filtered.compare, [None, Some(held)]);
        assert_eq!(filtered.inspector, saved.inspector);
        assert_eq!(
            [filtered.tracking, filtered.iq_level, filtered.iq_dc],
            [[None; 2]; 3]
        );
        for (index, prn) in [
            (run.epochs.len(), None),
            (0, Some(0)),
            (0, Some(33)),
            (0, Some(17)),
        ] {
            state.restore_measurements(
                Measurements {
                    pinned: Some(held),
                    inspector: Some(inspector::Context { index, prn }),
                    ..saved
                },
                &run,
            );
            assert_eq!(state.pinned, None);
            assert_eq!(state.reference, Reference::Median);
            assert_eq!(state.measurements().position, [None; 2]);
            assert!(!state.inspector.pinned());
        }
    }

    #[test]
    fn cm_and_empty_runs_clear_even_previously_valid_l1_anchors() {
        let mut run = crate::demo::run();
        let saved = Measurements {
            tracking: [Some(0), Some(1)],
            metric: Metric::Doppler,
            inspector: Some(inspector::Context {
                index: 0,
                prn: None,
            }),
            ..Default::default()
        };
        let mut state = DiagnosticsState::default();
        state.restore_measurements(saved, &run);
        assert_eq!(state.measurements(), saved);
        run.cm = Some(
            serde_json::from_value(serde_json::json!({
                "signal":"GPS-L2CM", "prn":1, "state":"Searching", "epoch_count":0,
                "locked_epochs":0, "candidates":0, "trial_failures":0, "losses":0,
                "reacquisition_candidates":0, "reacquisitions":0, "event_count":0,
                "epochs":[], "events":[]
            }))
            .unwrap(),
        );
        state.restore_measurements(saved, &run);
        assert_eq!(state.measurements(), Measurements::default());
        state.restore_measurements(saved, &Run::default());
        assert_eq!(state.measurements(), Measurements::default());
    }
}

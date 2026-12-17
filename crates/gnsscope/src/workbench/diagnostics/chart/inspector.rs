//! Read-only A/B summaries for the diagnostics inspector.
use super::{Id, controls, spectrum, time_text};
use crate::receiver::Run;
use crate::workbench::diagnostics::{
    data::{Timebase, delta_series, error_track, fixes, metric_history},
    signal, tracking,
};
use crate::{Page, State, i18n};

pub(in crate::workbench::diagnostics) fn inspector_rows(state: &State) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    if state.transport.event_log || state.shortcuts {
        return rows;
    }
    let Some(run) = state.display_run() else {
        return rows;
    };
    let ids: &[Id] = match state.page {
        Page::Tracking if !state.diagnostics.single_tracking.active => &[Id::Tracking],
        Page::Signal => &[Id::IqLevel, Id::IqDc],
        Page::Position => &[Id::Position],
        Page::Compare => &[Id::Compare],
        _ => return rows,
    };
    let expanded = state.diagnostics.charts.expanded;
    if state.page == Page::Signal && expanded.is_none() {
        rows.extend(spectrum::rows(state));
    }
    let base = Timebase::of(run, state.shown_settings());
    let rate = state.shown_settings().sample_rate_hz.max(1) as f64;
    for &id in ids
        .iter()
        .filter(|&&id| expanded.is_none_or(|expanded| id == expanded))
    {
        let markers = id
            .state(state)
            .markers
            .map(|i| i.filter(|&i| i < run.epochs.len()));
        if markers == [None; 2] {
            continue;
        }
        let Some(series) = reference(state, run, base, id) else {
            continue;
        };
        let value = |i: usize| series.values.get(i).copied().flatten();
        let title = i18n::translated(state.ui.language, &series.label);
        for (tag, index) in ["A", "B"].into_iter().zip(markers) {
            if let Some(index) = index {
                let time = run.epochs[index].start_sample as f64 / rate;
                rows.push((
                    format!("{title} · {tag}"),
                    format!(
                        "{}  ·  {}",
                        time_text(time),
                        controls::endpoint_text(value(index), series.decimals, series.unit)
                    ),
                ));
            }
        }
        if let [Some(a), Some(b)] = markers {
            let start = rows.len();
            let elapsed =
                run.epochs[b].start_sample as f64 / rate - run.epochs[a].start_sample as f64 / rate;
            rows.push(("Δt".into(), time_text(elapsed)));
            let (delta, stats) = controls::interval(a, b, value);
            append_stats(
                &mut rows,
                state,
                delta,
                stats.as_ref(),
                series.decimals,
                series.unit,
            );
            if state.page == Page::Signal && expanded.is_none() {
                for (label, _) in &mut rows[start..] {
                    *label = format!("{title} · {label}");
                }
            }
        }
    }
    rows
}

pub(super) fn append_stats(
    rows: &mut Vec<(String, String)>,
    state: &State,
    delta: Option<f64>,
    stats: Option<&controls::Stats>,
    decimals: usize,
    unit: &str,
) {
    let tr = |text| i18n::translated(state.ui.language, text);
    rows.push((tr("Δ value"), controls::delta_text(delta, decimals, unit)));
    rows.push((
        tr("Valid samples"),
        stats.map_or(0, |s| s.count).to_string(),
    ));
    let values = controls::interval_text(stats, decimals);
    let values = if stats.is_some() && !unit.is_empty() {
        format!("{values} {unit}")
    } else {
        values
    };
    rows.push((tr("Min / Max / Mean"), values));
}

struct Series {
    label: String,
    values: Vec<Option<f64>>,
    unit: &'static str,
    decimals: usize,
}

fn reference(state: &State, run: &Run, base: Timebase, id: Id) -> Option<Series> {
    let values = |points: super::super::data::Points| {
        points
            .into_iter()
            .map(|point| point.map(|[_, value]| f64::from(value)))
            .collect()
    };
    match id {
        Id::Correlator => None, // E, |P| and L are read together in their chart.
        Id::Tracking => {
            let metric = state.diagnostics.metric;
            let mut history = metric_history(run, metric, base);
            if !history
                .values()
                .any(|points| points.iter().any(Option::is_some))
            {
                return None;
            }
            let prn =
                tracking::selected_metric_prn(&state.analysis(state.active_side()), run, |prn| {
                    history.contains_key(&prn)
                });
            let points = prn.and_then(|prn| history.remove(&prn));
            Some(Series {
                label: prn.map_or("Tracking history".into(), |prn| format!("G{prn:02}")),
                values: points.map_or_else(Vec::new, values),
                unit: metric.unit(),
                decimals: metric
                    .decimals()
                    .max(usize::from(metric == super::super::data::Metric::Cn0)),
            })
        }
        Id::IqLevel | Id::IqDc => {
            if !run.epochs.iter().any(|epoch| epoch.telemetry.iq.is_some()) {
                return None;
            }
            let level = id == Id::IqLevel;
            let values = run
                .epochs
                .iter()
                .map(|epoch| {
                    let iq = epoch.telemetry.iq.as_ref()?;
                    if level {
                        signal::level_db(iq.rms_i).map(|db| f64::from(db as f32))
                    } else {
                        Some(f64::from(iq.mean_i * 100.0))
                    }
                })
                .collect();
            Some(Series {
                label: if level {
                    "RMS LEVEL · dBFS"
                } else {
                    "DC OFFSET · % FS"
                }
                .into(),
                values,
                unit: if level { "dBFS" } else { "% FS" },
                decimals: if level { 1 } else { 2 },
            })
        }
        Id::Position => {
            let fixes = fixes(run, base);
            let track = error_track(
                &fixes,
                state.diagnostics.reference,
                state.diagnostics.pinned,
            );
            let mut values = vec![None; run.epochs.len()];
            let mut reach = 0.0_f64;
            if let Some(track) = track {
                for point in track.points {
                    reach = reach
                        .max(point.east.abs())
                        .max(point.north.abs())
                        .max(point.up.abs());
                    values[point.epoch] = Some(f64::from(point.east as f32));
                }
            } else if fixes.is_empty()
                && run.epochs.get(state.cursor())?.telemetry.position.is_none()
            {
                return None;
            }
            Some(Series {
                label: "East".into(),
                values,
                unit: "m",
                decimals: usize::from(super::super::position::axis_step(reach as f32) < 1.0),
            })
        }
        Id::Compare => {
            let basis = state.diagnostics.basis;
            // The comparison chart measures its first plotted candidate in this order.
            let mut available = ["Raw", "Smoothed", "Kalman"]
                .into_iter()
                .map(|kind| (kind, delta_series(run, kind, basis, base)))
                .filter(|(_, points)| points.iter().any(Option::is_some));
            let (label, points) = available.next()?;
            let top = points
                .iter()
                .copied()
                .chain(available.flat_map(|(_, points)| points))
                .flatten()
                .map(|point| point[1])
                .fold(0.0_f32, f32::max);
            Some(Series {
                label: label.into(),
                values: values(points),
                unit: "m",
                decimals: usize::from(super::super::position::axis_step(top) < 1.0),
            })
        }
    }
}

//! Compare page: Raw, Smoothed and Kalman solutions of the same PVT epoch, side by side.
use super::chart::{self, Chart, Id, Line};
use super::data::{Basis, Delta, Timebase, delta, delta_series, nice_range, series_stats};
use super::position::{axis_step, scatter_reach};
use super::widgets::{
    Action, Column, Table, TableRow, card, cell, circle, diamond, event_log, heading, legend,
    missing, number, segmented, split, stat, table,
};
use crate::State;
use crate::telemetry::Candidate;
use crate::workbench::{CAPTION, MONO, PLOT_PAD, Theme, grid, label};
use rune::{Color, El, canvas_with, col, row};

const KINDS: [&str; 3] = ["Raw", "Smoothed", "Kalman"];

fn kind_ink(kind: &str) -> Color {
    let hue = match kind {
        "Raw" => 62.0,
        "Smoothed" => 150.0,
        _ => 235.0,
    };
    rune::color::oklch(0.8, 0.13, hue)
}

pub(super) fn view(state: &State, t: Theme, stacked: bool, expanded: Option<Id>) -> El {
    let Some(run) = state.display_run() else {
        return card(t, "compare-empty")
            .child(heading(t, "Candidate comparison", "NO DATA"))
            .child(missing(t, "Open a recording or run the example"));
    };
    let base = Timebase::of(run, state.shown_settings());
    let cursor = state.cursor();
    let epoch = run.epochs.get(cursor);
    let telemetry = epoch.map(|epoch| &epoch.telemetry);
    let any = run
        .epochs
        .iter()
        .any(|epoch| !epoch.telemetry.candidates.is_empty());
    if !any {
        return card(t, "compare-empty")
            .child(heading(t, "Candidate comparison", "NO PVT CANDIDATES"))
            .child(missing(
                t,
                "No PVT epoch produced candidate solutions in this run, or it was saved before candidates were recorded.",
            ))
            .child(event_log(state, t, "compare-events", &["FIX", "LOSS"]));
    }
    let basis = state.diagnostics.basis;
    let series = series_card(state, run, base, basis, t, expanded == Some(Id::Compare));
    if expanded == Some(Id::Compare) {
        return series;
    }
    let candidates: &[Candidate] =
        telemetry.map_or(&[], |telemetry| telemetry.candidates.as_slice());
    let reference = basis
        .pick(candidates)
        .filter(|candidate| candidate.geodetic.is_some());

    let controls = row()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(label("DIFFERENCES FROM", CAPTION, t.quiet))
        .child(segmented(
            t,
            "compare-basis",
            Basis::ALL
                .into_iter()
                .map(|candidate| {
                    (
                        candidate.label(),
                        Action::Basis(candidate),
                        candidate == basis,
                    )
                })
                .collect(),
        ));
    let selected = candidates
        .iter()
        .find(|candidate| candidate.selected)
        .map_or("none", |candidate| candidate.kind.as_str());
    let table_card = card(t, "compare-table-panel")
        .child(heading(t, "Candidates at cursor", format!("SELECTED · {}", selected.to_uppercase())))
        .child(controls)
        .child(candidate_table(candidates, reference, basis, t))
        .child(
            label(
                if candidates.is_empty() {
                    "No PVT epoch is current at this cursor.".to_owned()
                } else if reference.is_none() {
                    format!("{} is not available at this epoch, so differences cannot be computed.", basis.label())
                } else {
                    "Offsets use the selected reference. Only eligible candidates can supply the receiver fix.".to_owned()
                },
                MONO,
                t.quiet,
            )
            .wrap(),
        );

    let offsets = offsets_card(candidates, reference, t);
    let events = event_log(state, t, "compare-events", &["FIX"]);
    if stacked {
        col()
            .gap(8.0)
            .child(table_card)
            .child(offsets)
            .child(series)
            .child(events)
    } else {
        col()
            .gap(8.0)
            .child(table_card)
            .child(split(false, series, offsets))
            .child(events)
    }
}

fn candidate_table(
    candidates: &[Candidate],
    reference: Option<&Candidate>,
    basis: Basis,
    t: Theme,
) -> El {
    let rows: Vec<_> = candidates
        .iter()
        .map(|candidate| {
            let difference: Option<Delta> = reference
                .filter(|base| base.kind != candidate.kind)
                .and_then(|base| delta(candidate, base));
            let is_base = reference.is_some_and(|base| base.kind == candidate.kind);
            let signed = |value: Option<f64>| {
                if is_base {
                    "base".to_owned()
                } else {
                    value.map_or("—".to_owned(), |value| format!("{value:+.2}"))
                }
            };
            let geodetic = candidate.geodetic;
            TableRow {
                key: format!("candidate-{}", candidate.kind.to_lowercase()),
                cells: vec![
                    cell(candidate.kind.clone()).ink(kind_ink(&candidate.kind)),
                    cell(candidate.status.clone()).ink(if candidate.selected {
                        t.amber
                    } else if candidate.converged {
                        t.ink
                    } else {
                        t.danger
                    }),
                    cell(geodetic.map_or("—".into(), |g| format!("{:.7}", g[0]))),
                    cell(geodetic.map_or("—".into(), |g| format!("{:.7}", g[1]))),
                    cell(geodetic.map_or("—".into(), |g| format!("{:.2}", g[2]))),
                    cell(signed(difference.map(|d| d.east))),
                    cell(signed(difference.map(|d| d.north))),
                    cell(signed(difference.map(|d| d.up))),
                    cell(signed(difference.map(|d| d.horizontal()))),
                    cell(signed(difference.map(|d| d.distance()))),
                    cell(number(candidate.pdop, 2, "")),
                    cell(candidate.used.to_string()),
                    cell(number(candidate.residual_rms_m, 2, "")),
                ],
                action: Action::Basis(match candidate.kind.as_str() {
                    "Raw" => Basis::Raw,
                    "Smoothed" => Basis::Smoothed,
                    "Kalman" => Basis::Kalman,
                    _ => basis,
                }),
                selected: is_base,
            }
        })
        .collect();
    let columns = [
        Column::left("KIND", 72.0),
        Column::left("STATUS", 92.0),
        Column::right("LAT °", 88.0),
        Column::right("LON °", 92.0),
        Column::right("H m", 62.0),
        Column::right("ΔE m", 58.0),
        Column::right("ΔN m", 58.0),
        Column::right("ΔU m", 58.0),
        Column::right("ΔH m", 58.0),
        Column::right("Δ3D m", 58.0),
        Column::right("PDOP", 46.0),
        Column::right("SATS", 42.0),
        Column::right("RMS m", 54.0),
    ];
    table(
        t,
        Table {
            key: "compare-table",
            caption: "PVT candidate solutions",
            columns: &columns,
            rows,
            max_height: 200.0,
            empty: "No candidate solutions at this cursor. A PVT epoch needs at least four usable satellites.",
            sorted: None,
        },
    )
}

fn offsets_card(candidates: &[Candidate], reference: Option<&Candidate>, t: Theme) -> El {
    let card = card(t, "compare-offsets").child(heading(t, "Relative offsets", "EAST / NORTH · m"));
    let Some(base) = reference else {
        return card.child(missing(
            t,
            "Choose an available basis to see where the other solutions fall around it.",
        ));
    };
    let offsets: Vec<(String, Delta)> = candidates
        .iter()
        .filter(|candidate| candidate.kind != base.kind)
        .filter_map(|candidate| Some((candidate.kind.clone(), delta(candidate, base)?)))
        .collect();
    if offsets.is_empty() {
        return card.child(missing(
            t,
            "No other candidate has converged at this epoch.",
        ));
    }
    let extent = offsets
        .iter()
        .map(|(_, delta)| delta.horizontal())
        .fold(0.0, f64::max);
    let reach = scatter_reach(extent, 0.5);
    let basis_kind = base.kind.clone();
    let marks: Vec<_> = offsets
        .iter()
        .map(|(kind, delta)| {
            (
                (delta.east / reach) as f32,
                (delta.north / reach) as f32,
                kind_ink(kind),
            )
        })
        .collect();
    let plot = canvas_with(move |[width, height], _| {
        let size = width.min(height);
        let (cx, cy) = (width * 0.5, height * 0.5);
        let radius = size * 0.5 - PLOT_PAD;
        let mut shape = grid(width, height, 8, 4, t)
            .stroke(vec![[cx - radius, cy], [cx + radius, cy]], 1.0, t.border)
            .stroke(vec![[cx, cy - radius], [cx, cy + radius]], 1.0, t.border)
            .stroke(circle(cx, cy, radius), 1.0, t.border)
            .stroke(circle(cx, cy, radius * 0.5), 1.0, t.grid)
            .fill(circle(cx, cy, 4.5), kind_ink(&basis_kind));
        for &(east, north, ink) in &marks {
            let (x, y) = (cx + east * radius, cy - north * radius);
            shape = shape
                .stroke(vec![[cx, cy], [x, y]], 1.0, ink.alpha(0.5))
                .fill(diamond(x, y, 5.5), ink);
        }
        shape
    })
    .key("compare-offset-plot")
    .w_full()
    .h(190.0)
    .radius(8.0);
    card.child(plot)
        .child(label(
            format!(
                "Centre is {} · outer ring {reach:.1} m · north up",
                base.kind
            ),
            MONO,
            t.quiet,
        ))
        .child(legend(
            t,
            std::iter::once((base.kind.clone(), kind_ink(&base.kind)))
                .chain(
                    offsets
                        .iter()
                        .map(|(kind, _)| (kind.clone(), kind_ink(kind))),
                )
                .collect(),
        ))
}

fn series_card(
    state: &State,
    run: &crate::receiver::Run,
    base: Timebase,
    basis: Basis,
    t: Theme,
    large: bool,
) -> El {
    let card =
        card(t, "compare-series").child(heading(t, "Difference over time", "HORIZONTAL · m"));
    let series: Vec<_> = KINDS
        .into_iter()
        .filter(|kind| {
            basis != Basis::Selected && basis.label() == *kind
                || basis == Basis::Selected
                || basis.label() != *kind
        })
        .map(|kind| (kind, delta_series(run, kind, basis, base)))
        .filter(|(_, points)| points.iter().any(Option::is_some))
        .collect();
    if series.is_empty() {
        return card.child(missing(
            t,
            format!(
                "No epoch has both a {} basis and another converged candidate.",
                basis.label().to_lowercase()
            ),
        ));
    }
    let top = series
        .iter()
        .flat_map(|(_, points)| points.iter().flatten().map(|point| point[1]))
        .fold(0.0_f32, f32::max);
    let step = axis_step(top);
    let (_, high) = nice_range(0.0, top.max(step), step);
    let stats: Vec<_> = series
        .iter()
        .map(|(kind, points)| (*kind, series_stats(points)))
        .collect();
    let mut summary = row().gap(8.0).flex_wrap();
    for (kind, stat_values) in stats {
        summary = summary.child(stat(
            t,
            &format!("{} · MEAN / MAX", kind.to_uppercase()),
            stat_values.map_or("—".into(), |(mean, max, count)| {
                format!("{mean:.2} / {max:.2} m · {count} ep")
            }),
        ));
    }
    let lines = series
        .into_iter()
        .map(|(kind, points)| Line {
            id: KINDS
                .iter()
                .position(|&name| name == kind)
                .unwrap_or_default() as u8,
            name: kind.to_owned(),
            ink: kind_ink(kind),
            width: 1.5,
            points,
        })
        .collect();
    card.child(chart::view(
        state,
        t,
        Chart {
            id: Id::Compare,
            title: "Difference over time",
            unit: "m",
            lines,
            range: (0.0, high),
            decimals: if step < 1.0 { 1 } else { 0 },
            height: 130.0,
            selected_line: None,
            marks: Vec::new(),
        },
        large,
    ))
    .child(summary)
}

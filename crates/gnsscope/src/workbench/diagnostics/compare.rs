//! Compare page: Raw, Smoothed and Kalman solutions of the same PVT epoch, side by side.
use super::chart::{self, Chart, Id, Line};
use super::data::{Basis, Delta, Timebase, delta, delta_series, nice_range, pvt_age, series_stats};
use super::position::{axis_step, scatter_reach};
use super::widgets::{
    Action, Column, Table, TableRow, card, cell, circle, diamond, event_log, heading, legend,
    missing, number, segmented, stat, table,
};
#[cfg(test)]
use crate::State;
use crate::telemetry::Candidate;
use crate::workbench::{CAPTION, Icon, MONO, PLOT_PAD, Theme, grid, label, section_title};
use crate::workbench::{section_pair, section_stack};
use rune::{Color, El, canvas_with, row};

const KINDS: [&str; 3] = ["Raw", "Smoothed", "Kalman"];

fn kind_ink(kind: &str, t: Theme) -> Color {
    let hue = match kind {
        "Raw" => 62.0,
        "Smoothed" => 150.0,
        _ => 235.0,
    };
    let (lightness, chroma) = if t.light { (0.48, 0.14) } else { (0.8, 0.13) };
    rune::color::oklch(lightness, chroma, hue)
}

pub(super) fn view(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    stacked: bool,
    expanded: Option<Id>,
) -> El {
    let Some(run) = state.display_run() else {
        return card("compare-empty")
            .child(heading(t, Icon::Compare, "Candidate comparison", "NO DATA"))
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
        let empty = card("compare-empty")
            .child(heading(t, Icon::Compare, "Candidate comparison", "NO PVT CANDIDATES"))
            .child(missing(
                t,
                "No PVT epoch produced candidate solutions in this run, or it was saved before candidates were recorded.",
            ));
        return section_stack(
            t,
            [
                empty,
                event_log(state, t, "compare-events", &["FIX", "LOSS"]),
            ],
        );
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
        .filter(|candidate| candidate.geodetic.is_some() && candidate.ecef.is_some());

    let mut controls = row()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(label("DIFFERENCES FROM", CAPTION, t.quiet))
        .child(segmented(
            t,
            state.side.key(),
            "compare-basis",
            "DIFFERENCES FROM",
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
    if !candidates.is_empty() && reference.is_none() {
        controls =
            controls.child(label("Unavailable", CAPTION, t.amber).key("compare-basis-unavailable"));
    }
    let selected = candidates
        .iter()
        .find(|candidate| candidate.selected)
        .map_or("none", |candidate| candidate.kind.as_str());
    let mut status = row().center_y().flex_wrap().gap(8.0).child(label(
        format!("SELECTED · {}", selected.to_uppercase()),
        CAPTION,
        t.quiet,
    ));
    if !candidates.is_empty() {
        let age = telemetry
            .and_then(pvt_age)
            .map_or("—".into(), |age| format!("{age} ms"));
        let caption = state.ui.language.choose("PVT epoch age", "PVT 历元时龄");
        status = status.child(
            label(format!("{caption} · {age}"), CAPTION, t.quiet).key("compare-candidate-age"),
        );
    }
    let table_card = card("compare-table-panel").child(
        row()
            .center_y()
            .flex_wrap()
            .justify_between()
            .gap(8.0)
            .child(section_title(t, Icon::Table, "Candidates at cursor"))
            .child(status),
    );
    let table_card = candidate_table(candidates, reference, basis, t, state, table_card, controls);

    let offsets = offsets_card(candidates, reference, t);
    let events = event_log(state, t, "compare-events", &["FIX"]);
    if stacked {
        section_stack(t, [table_card, series, offsets, events])
    } else {
        let columns = section_pair(t, series.w(0.0).grow(1.6), offsets.w(0.0).grow(1.0));
        section_stack(t, [table_card, columns, events])
    }
}

fn candidate_table(
    candidates: &[Candidate],
    reference: Option<&Candidate>,
    basis: Basis,
    t: Theme,
    pane: &crate::workspace::Analysis<'_>,
    panel: El,
    controls: El,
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
                    cell(candidate.kind.clone()).ink(kind_ink(&candidate.kind, t)),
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
        pane,
        panel,
        controls,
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
    let card = card("compare-offsets").child(heading(
        t,
        Icon::Scatter,
        "Relative offsets",
        "EAST / NORTH · m",
    ));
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
                kind_ink(kind, t),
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
            .fill(circle(cx, cy, 4.5), kind_ink(&basis_kind, t));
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
    .h(156.0)
    .fill(t.field);
    card.child(plot)
        .child(
            label(
                format!(
                    "Centre is {} · outer ring {reach:.1} m · north up",
                    base.kind
                ),
                MONO,
                t.quiet,
            )
            .wrap(),
        )
        .child(legend(
            t,
            std::iter::once((base.kind.clone(), kind_ink(&base.kind, t)))
                .chain(
                    offsets
                        .iter()
                        .map(|(kind, _)| (kind.clone(), kind_ink(kind, t))),
                )
                .collect(),
        ))
}

fn series_card(
    state: &crate::workspace::Analysis<'_>,
    run: &crate::receiver::Run,
    base: Timebase,
    basis: Basis,
    t: Theme,
    large: bool,
) -> El {
    let title = "Difference over time";
    let units = "HORIZONTAL · m";
    let card = card("compare-series");
    let series: Vec<_> = KINDS
        .into_iter()
        .map(|kind| (kind, delta_series(run, kind, basis, base)))
        .filter(|(_, points)| points.iter().any(Option::is_some))
        .collect();
    if series.is_empty() {
        return card
            .child(heading(t, Icon::Trace, title, units))
            .child(missing(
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
            ink: kind_ink(kind, t),
            width: 1.5,
            points,
        })
        .collect();
    card.child(chart::view_with_controls(
        state,
        t,
        Chart {
            id: Id::Compare,
            title,
            unit: "m",
            lines,
            range: (0.0, high),
            decimals: if step < 1.0 { 1 } else { 0 },
            height: 130.0,
            selected_line: None,
            marks: Vec::new(),
        },
        large,
        Some(heading(t, Icon::Trace, title, units)),
    ))
    .child(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Page;
    use rune::{Env, Runtime};

    #[test]
    fn candidate_age_and_basis_availability_follow_the_cursor_snapshot() {
        let mut state = State {
            width: 1568.0,
            ..State::default()
        };
        state.show_example();
        state.page = Page::Compare;
        state.diagnostics.basis = Basis::Raw;
        let cursor = state.cursor();
        let telemetry = &mut state.run.as_mut().unwrap().epochs[cursor].telemetry;
        telemetry.pvt_age_ms = None;
        telemetry.position.as_mut().unwrap().age_ms = Some(41);
        telemetry
            .candidates
            .iter_mut()
            .find(|candidate| candidate.kind == "Raw")
            .unwrap()
            .ecef = None;
        let mut rt = Runtime::new(
            state,
            crate::workbench::view,
            (1568.0, 900.0),
            Env::default(),
        );
        rt.frame(0.4);
        let age = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some("compare-candidate-age"))
            .unwrap();
        assert_eq!(age.text.as_deref(), Some("PVT epoch age · 41 ms"));
        assert!(rt.find("compare-basis-unavailable").is_some());
        rt.update(|s, _| s.diagnostics.basis = Basis::Selected);
        rt.frame(0.3);
        assert!(rt.find("compare-basis-unavailable").is_none());
        assert_eq!(rt.state.cursor(), cursor);
        assert!(
            rt.state.display_run().unwrap().epochs[cursor]
                .telemetry
                .candidates
                .iter()
                .any(|candidate| candidate.selected && candidate.kind == "Kalman")
        );
    }
}

//! Acquisition page: what the PCPS search found, how strongly, and when.
use super::data::{AcqRow, AcqSort, acquisition_rows, sort_acquisitions};
use super::widgets::{
    Action, Column, Table, TableRow, card, cell, circle, diamond, event_log, heading, missing,
    number, stat, table, table_width,
};
use crate::workbench::{
    BODY, ITEM_GAP, MONO, PANEL_GAP, PANEL_INSET, RELATED_GAP, SatelliteFocus, Theme, dot, grid,
    label, scale_x, scale_y,
};
use rune::{El, Shape, canvas_with, col, el, row};

mod explorer;
mod matrix;
mod plots;
mod surface;
#[cfg(test)]
mod tests;

pub(super) use explorer::{Explorer, Selection};

const PLOT_RADIUS: f32 = 2.0;

pub(super) fn inspector_rows(state: &crate::State) -> Vec<(String, String)> {
    explorer::inspector_rows(state)
}

pub(super) fn view(state: &crate::workspace::Analysis<'_>, t: Theme, stacked: bool) -> El {
    col()
        .min_w(0.0)
        .gap(PANEL_GAP)
        .child(explorer::view(state, t, stacked))
        .child(overview(state, t, stacked))
}

fn overview(state: &crate::workspace::Analysis<'_>, t: Theme, stacked: bool) -> El {
    let run = state.display_run();
    let settings = state.shown_settings();
    let cursor = state.cursor();
    let mut rows = run.map_or_else(Vec::new, |run| acquisition_rows(run, cursor));
    let sort = (state.diagnostics.acq_sort, state.diagnostics.acq_descending);
    sort_acquisitions(&mut rows, sort.0, sort.1);
    let threshold = settings.acquisition_threshold;

    let summary = card(t, "acquisition-summary")
        .gap(RELATED_GAP)
        .child(heading(t, "PCPS search", "RUN SETTINGS"))
        .child(
            row()
                .gap(RELATED_GAP)
                .child(stat(t, "THRESHOLD", format!("{threshold:.2}× mean")))
                .child(stat(
                    t,
                    "INTEGRATION",
                    format!("{} ms", settings.acquisition_window_ms),
                )),
        )
        .child(
            row()
                .gap(RELATED_GAP)
                .child(stat(
                    t,
                    "DOPPLER",
                    format!(
                        "±{:.0} Hz · {:.0} Hz step",
                        settings.doppler_max_hz, settings.doppler_step_hz
                    ),
                ))
                // The example has per-PRN observations but no receiver scan counter.
                .children(
                    (!matches!(
                        state.displayed_source(),
                        Some(crate::receiver::Source::Demo)
                    ))
                    .then(|| {
                        stat(
                            t,
                            "SCANS (RUN)",
                            run.map_or("—".into(), |run| run.scans.to_string()),
                        )
                    }),
                ),
        );

    let channel_at_cursor = |prn: u8| {
        run.and_then(|run| run.epochs.get(cursor))
            .and_then(|epoch| epoch.telemetry.satellites.iter().find(|sat| sat.prn == prn))
            .map_or("—", |sat| sat.channel.label())
    };
    let table_focus = SatelliteFocus::among(state.focus_prn, rows.iter().map(|entry| entry.prn));
    let table_rows: Vec<_> = rows
        .iter()
        .map(|entry| {
            let best = entry.best;
            TableRow {
                key: format!("acq-g{:02}", entry.prn),
                cells: vec![
                    cell(format!("G{:02}", entry.prn)),
                    cell(number(Some(f64::from(best.peak_ratio)), 2, "×")).ink(table_focus.text(
                        entry.prn,
                        if best.detected { t.cyan } else { t.muted },
                        t,
                    )),
                    cell(format!("{:+.0}", best.doppler_hz)),
                    cell(format!("{:.1}", best.code_phase)),
                    cell(format!("{:.3}", f64::from(entry.latest.at_ms) / 1_000.0)),
                    cell(entry.scans.to_string()),
                    cell(if best.detected { "Detected" } else { "No peak" })
                        .ink(if best.detected { t.cyan } else { t.quiet }),
                    cell(channel_at_cursor(entry.prn)),
                ],
                action: Action::Toggle(entry.prn),
                selected: state.focus_prn == Some(entry.prn),
            }
        })
        .collect();
    let mut columns = [
        Column::left("PRN", 38.).sortable(AcqSort::Prn),
        Column::right("PEAK/MEAN", 82.).sortable(AcqSort::Ratio),
        Column::right("DOPPLER Hz", 86.).sortable(AcqSort::Doppler),
        Column::right("CODE chip", 62.),
        Column::right("LATEST s", 68.).sortable(AcqSort::Time),
        Column::right("SCANS", 46.),
        Column::right("RESULT", 60.),
        Column::right("CHANNEL", 82.),
    ];
    if table_width(&columns) > t.content_width - 2. * PANEL_INSET {
        columns[1].abbreviate("RATIO", 60.);
        columns[4].abbreviate("TIME s", 54.);
    }
    // Leave room for long recordings and high peaks, even if a very narrow
    // pane then needs horizontal scrolling. Keep the stored precision.
    for row in &table_rows {
        for index in [1, 4, 5] {
            let width = row.cells[index].text.chars().count() as f32 * 7.5;
            columns[index].width = columns[index].width.max(width);
        }
    }
    // Fit the complete log beside the plots. A two-column card must not
    // inherit the minimum table width of the entire analysis pane.
    let min_log = table_width(&columns) + 2. * PANEL_INSET;
    let room = t.content_width - PANEL_GAP;
    let stacked = stacked || room < min_log + 350.;
    let log_width = if stacked {
        t.content_width
    } else {
        min_log.max(room / 2.)
    };
    let detected = rows.iter().filter(|row| row.best.detected).count();
    let log = card(t, "acquisition-log")
        .gap(RELATED_GAP)
        .child(heading(
            t,
            "Acquisition log",
            format!("{detected} / {} DETECTED · UP TO CURSOR", rows.len()),
        ))
        .child(table(
            Theme { content_width: log_width, ..t },
            Table {
                key: "acquisition-table",
                caption: "Acquisition results by satellite",
                columns: &columns,
                rows: table_rows,
                max_height: 300.0,
                empty: if run.is_some() {
                    "No acquisition record at or before the cursor. Runs saved before diagnostics, and epochs between scans, carry none."
                } else {
                    "Open a recording or run the example"
                },
                sorted: Some(sort),
            },
        ));

    let bars = peak_bars(&rows, threshold, state.focus_prn, t);
    let map = search_map(&rows, settings.doppler_max_hz as f32, state.focus_prn, t);
    let events = event_log(state, t, "acquisition-events", &["ACQ", "REACQ"]);
    if stacked {
        col()
            .gap(PANEL_GAP)
            .child(summary)
            .child(log)
            .child(bars)
            .child(map)
            .child(events)
    } else {
        col()
            .gap(PANEL_GAP)
            .child(
                row()
                    .gap(PANEL_GAP)
                    .child(
                        col()
                            .gap(PANEL_GAP)
                            .w(log_width)
                            .min_w(log_width)
                            .child(summary)
                            .child(log),
                    )
                    .child(
                        col()
                            .gap(PANEL_GAP)
                            .w(0.)
                            .min_w(0.0)
                            .grow(1.0)
                            .child(bars)
                            .child(map),
                    ),
            )
            .child(events)
    }
}

/// Peak-to-mean of every searched PRN against the detection threshold.
fn peak_bars(rows: &[AcqRow], threshold: f64, focus: Option<u8>, t: Theme) -> El {
    let focus = SatelliteFocus::among(
        focus,
        rows.iter()
            .filter(|r| r.best.peak_ratio.is_finite())
            .map(|r| r.prn),
    );
    let top = rows
        .iter()
        .map(|row| f64::from(row.best.peak_ratio))
        .fold(threshold * 1.4, f64::max) as f32;
    let threshold = threshold as f32;
    let mut list = col().gap(ITEM_GAP);
    for entry in rows {
        let (ratio, detected, prn) = (entry.best.peak_ratio, entry.best.detected, entry.prn);
        let base = if detected { t.cyan } else { t.quiet };
        let ink = focus.ink(prn, base, t);
        let reach = if focus.selected(prn) {
            5.0
        } else if focus.muted(prn) {
            3.0
        } else {
            4.0
        };
        let bar = canvas_with(move |[width, height], _| {
            let end = scale_x((ratio / top).clamp(0.0, 1.0), width);
            let start = scale_x(0.0, width);
            let mid = height * 0.5;
            let mut shape = Shape::new()
                .stroke(vec![[start, mid], [scale_x(1., width), mid]], 4., t.grid)
                .fill(
                    vec![
                        [start, mid - reach],
                        [end.max(start + 1.0), mid - reach],
                        [end.max(start + 1.0), mid + reach],
                        [start, mid + reach],
                    ],
                    ink.alpha(if focus.muted(prn) && !detected {
                        0.66
                    } else {
                        0.85
                    }),
                );
            let line = scale_x(threshold / top, width);
            shape = shape.stroke(vec![[line, 1.0], [line, height - 1.0]], 1.4, t.amber);
            shape
        })
        .key(format!("acq-bar-g{prn:02}"))
        .h(14.0)
        .grow(1.0)
        .min_w(0.0);
        list = list.child(
            row()
                .center_y()
                .gap(RELATED_GAP)
                .child(
                    label(
                        format!("G{prn:02}"),
                        MONO,
                        if focus.selected(prn) {
                            t.amber
                        } else {
                            focus.text(prn, base, t)
                        },
                    )
                    .w(30.0),
                )
                .child(bar)
                .child(row().w(52.0).justify_between().child(el()).child(label(
                    format!("{ratio:.2}×"),
                    MONO,
                    focus.text(prn, t.ink, t),
                ))),
        );
    }
    if rows.is_empty() {
        list = list.child(missing(t, "No searched PRNs yet"));
    }
    card(t, "acquisition-bars")
        .gap(RELATED_GAP)
        .child(heading(
            t,
            "Peak vs threshold",
            format!("THRESHOLD {threshold:.2}×"),
        ))
        .child(list)
        .child(
            row()
                .gap(RELATED_GAP)
                .center_y()
                .child(
                    row()
                        .gap(ITEM_GAP)
                        .center_y()
                        .child(dot(t.cyan))
                        .child(label("detected", MONO, t.muted)),
                )
                .child(
                    row()
                        .gap(ITEM_GAP)
                        .center_y()
                        .child(dot(t.quiet))
                        .child(label("below threshold", MONO, t.muted)),
                )
                .child(label("│ threshold", MONO, t.amber)),
        )
}

/// Doppler against code phase of each satellite's best peak.
fn search_map(rows: &[AcqRow], doppler_max: f32, focus: Option<u8>, t: Theme) -> El {
    let mut marks: Vec<_> = rows
        .iter()
        .filter(|r| r.best.doppler_hz.is_finite() && r.best.code_phase.is_finite())
        .map(|entry| {
            (
                entry.prn,
                entry.best.doppler_hz,
                entry.best.code_phase,
                entry.best.detected,
            )
        })
        .collect();
    let focus = SatelliteFocus::among(focus, marks.iter().map(|mark| mark.0));
    marks.sort_by_key(|mark| focus.selected(mark.0));
    let span = doppler_max.max(500.0);
    let map = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 4, t);
        for &(prn, doppler, phase, detected) in &marks {
            let x = scale_x(((doppler / span) * 0.5 + 0.5).clamp(0.0, 1.0), width);
            let y = scale_y(phase.clamp(0.0, 1023.0), 0.0, 1023.0, height);
            let ink = focus.ink(prn, crate::workbench::satellite_color(prn, t), t);
            shape = if detected {
                shape.fill(diamond(x, y, 4.6), ink)
            } else {
                shape.stroke(circle(x, y, 3.2), 1.2, ink.alpha(0.7))
            };
            if focus.selected(prn) {
                shape = shape.stroke(circle(x, y, 8.0), 1.0, ink.alpha(0.7));
            }
        }
        shape
    })
    .key("acquisition-map")
    .w_full()
    .h(150.0)
    .radius(PLOT_RADIUS);
    card(t, "acquisition-map-panel")
        .gap(RELATED_GAP)
        .child(heading(t, "Search plane", "DOPPLER × CODE PHASE"))
        .child(map)
        .child(
            row()
                .justify_between()
                .child(label(format!("{:+.0} Hz", -span), MONO, t.quiet))
                .child(label("0", MONO, t.quiet))
                .child(label(format!("{span:+.0} Hz"), MONO, t.quiet)),
        )
        .child(
            label(
                "Vertical: 0–1023 chips. Filled = detected, ring = best noise peak.",
                BODY,
                t.muted,
            )
            .wrap(),
        )
}

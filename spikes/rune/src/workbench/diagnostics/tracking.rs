//! Tracking page: per-satellite loop health, correlators and prompt phase.
use super::data::{
    Metric, Timebase, event_marks, has_metric, in_phase_fraction, metric_series, prompt_trail,
    tracked_prns,
};
use super::widgets::{
    Action, Chart, Column, Line, Table, TableRow, card, cell, chart, circle, event_ink, heading,
    legend, missing, number, prn_chips, segmented, signal_color, stat, table,
};
use crate::State;
use crate::telemetry::{Channel, TrackDiag};
use crate::workbench::{MONO, PLOT_PAD, Theme, grid, label, scale_x, scale_y};
use rune::{El, canvas_with, col, row};

const TRAIL: usize = 48;

pub(super) fn view(state: &State, t: Theme, stacked: bool) -> El {
    let Some(run) = state.display_run() else {
        return card(t, "tracking-empty")
            .child(heading(t, "Tracking", "NO DATA"))
            .child(missing(t, "Open a recording or run the example"));
    };
    let settings = state.shown_settings();
    let base = Timebase::of(run, settings);
    let cursor = state.cursor();
    let epoch = run.epochs.get(cursor);
    let prns = tracked_prns(run);
    let selected = state
        .focus_prn
        .filter(|prn| prns.contains(prn))
        .or_else(|| {
            epoch.and_then(|epoch| {
                epoch
                    .telemetry
                    .satellites
                    .iter()
                    .find(|sat| sat.cn0.is_some())
                    .map(|sat| sat.prn)
            })
        })
        .or_else(|| prns.first().copied());
    if prns.is_empty() {
        return card(t, "tracking-empty")
            .child(heading(t, "Tracking", "NO TRACKED SATELLITES"))
            .child(missing(
                t,
                "No channel reached tracking in this run. Acquisition may not have found a signal; see the Acquisition page.",
            ));
    }

    let metric = state.diagnostics.metric;
    let options = Metric::ALL
        .into_iter()
        .map(|candidate| {
            (
                candidate.label(),
                Action::Metric(candidate),
                candidate == metric,
            )
        })
        .collect();
    let controls = row()
        .flex_wrap()
        .center_y()
        .justify_between()
        .gap(8.0)
        .child(segmented(t, "tracking-metric", options))
        .child(prn_chips(state, t, "tracking-prn", &prns));

    let focus = state.focus_prn;
    let lines: Vec<_> = prns
        .iter()
        .map(|&prn| Line {
            ink: signal_color(prn).alpha(if focus.is_some_and(|id| id != prn) {
                0.22
            } else {
                0.9
            }),
            width: if focus == Some(prn) { 2.2 } else { 1.2 },
            points: metric_series(run, prn, metric, base),
        })
        .collect();
    let values = lines
        .iter()
        .flat_map(|line| line.points.iter().flatten().map(|point| point[1]));
    let range = metric.range(values);
    let marks = event_marks(run, base, &["LOSS", "REACQ", "ACQ"], focus)
        .into_iter()
        .map(|(x, kind)| (x, event_ink(&kind, t)))
        .collect();
    let history = if has_metric(run, metric) {
        let at_cursor: Vec<_> = epoch
            .map(|epoch| {
                prns.iter()
                    .filter_map(|&prn| {
                        let value = metric.value(epoch, prn)?;
                        Some((
                            format!(
                                "G{prn:02} {:.*}",
                                metric
                                    .decimals()
                                    .max(if metric == Metric::Cn0 { 1 } else { 0 }),
                                value
                            ),
                            signal_color(prn),
                        ))
                    })
                    .take(12)
                    .collect()
            })
            .unwrap_or_default();
        col()
            .gap(6.0)
            .child(chart(
                t,
                Chart {
                    key: "tracking-history",
                    lines,
                    range,
                    decimals: metric.decimals(),
                    height: 150.0,
                    cursor_x: epoch.map(|epoch| base.x(epoch)),
                    selected: Some(cursor),
                    marks,
                    duration_ms: base.duration_ms,
                },
            ))
            .child(if at_cursor.is_empty() {
                missing(
                    t,
                    format!("No channel reports {} at this cursor", metric.label()),
                )
            } else {
                legend(t, at_cursor)
            })
    } else {
        missing(
            t,
            format!(
                "This run has no {} values. Runs saved before diagnostics carry only C/N₀ and Doppler.",
                metric.label()
            ),
        )
    };
    let history = card(t, "tracking-history-panel")
        .child(heading(
            t,
            metric.label(),
            format!(
                "{} · TICKS: ACQ / REACQ / LOSS",
                metric.unit().to_uppercase()
            ),
        ))
        .child(controls)
        .child(history);

    let rows = table_rows(state, t);
    let columns = [
        Column::left("PRN", 38.0),
        Column::left("STATE", 82.0),
        Column::right("dB-Hz", 50.0),
        Column::right("DOPPLER Hz", 84.0),
        Column::right("LOCK", 46.0),
        Column::right("DLL chip", 64.0),
        Column::right("E−L %", 58.0),
        Column::right("CODE chip", 74.0),
        Column::right("BIT ms", 50.0),
    ];
    let channels = card(t, "tracking-channels")
        .child(heading(t, "Channels", "AT CURSOR"))
        .child(table(
            t,
            Table {
                key: "tracking-table",
                caption: "Tracking channels at the cursor",
                columns: &columns,
                rows,
                max_height: 250.0,
                empty: "No channel is searching or tracking at this cursor",
                sorted: None,
            },
        ));

    let track = selected.and_then(|prn| {
        epoch.and_then(|epoch| epoch.telemetry.tracks.iter().find(|track| track.prn == prn))
    });
    let correlator = correlator_card(
        selected,
        track,
        t,
        state.shown_settings().spacing_chips as f32,
    );
    let trail = selected.map_or_else(Vec::new, |prn| prompt_trail(run, prn, cursor, TRAIL));
    let constellation = constellation_card(selected, trail, t);
    let events = super::widgets::event_log(state, t, "tracking-events", &["TRK", "LOSS", "REACQ"]);
    if stacked {
        col()
            .gap(8.0)
            .child(history)
            .child(channels)
            .child(correlator)
            .child(constellation)
            .child(events)
    } else {
        col()
            .gap(8.0)
            .child(history)
            .child(channels)
            .child(
                row()
                    .gap(8.0)
                    .child(correlator.min_w(0.0).grow(1.0))
                    .child(constellation.min_w(0.0).grow(1.0)),
            )
            .child(events)
    }
}

fn table_rows(state: &State, t: Theme) -> Vec<TableRow> {
    let Some(epoch) = state
        .display_run()
        .and_then(|run| run.epochs.get(state.cursor()))
    else {
        return Vec::new();
    };
    epoch
        .telemetry
        .satellites
        .iter()
        .filter(|sat| sat.channel != Channel::Searching || sat.cn0.is_some())
        .map(|sat| {
            let track = epoch
                .telemetry
                .tracks
                .iter()
                .find(|track| track.prn == sat.prn);
            let discriminator = track.and_then(|track| {
                let total = track.early + track.late;
                (total > 0.0)
                    .then(|| f64::from(track.early - track.late) / f64::from(total) * 100.0)
            });
            let state_ink = match sat.channel {
                Channel::Healthy => t.cyan,
                Channel::Lost | Channel::Suspect => t.danger,
                Channel::Reacquiring | Channel::Tracking => t.amber,
                _ => t.quiet,
            };
            TableRow {
                key: format!("track-g{:02}", sat.prn),
                cells: vec![
                    cell(format!("G{:02}", sat.prn)),
                    cell(sat.channel.label()).ink(state_ink),
                    cell(number(sat.cn0, 1, "")),
                    cell(
                        sat.doppler
                            .map_or("—".into(), |value| format!("{value:+.0}")),
                    ),
                    cell(number(track.map(|track| f64::from(track.pll_lock)), 2, "")),
                    cell(track.map_or("—".into(), |track| format!("{:+.3}", track.dll_error))),
                    cell(discriminator.map_or("—".into(), |value| format!("{value:+.1}"))),
                    cell(number(
                        track.map(|track| f64::from(track.code_phase_chips)),
                        1,
                        "",
                    )),
                    cell(track.map_or("—".into(), |track| track.ms_in_bit.to_string())),
                ],
                action: Action::Toggle(sat.prn),
                selected: state.focus_prn == Some(sat.prn),
            }
        })
        .collect()
}

fn correlator_card(prn: Option<u8>, track: Option<&TrackDiag>, t: Theme, spacing: f32) -> El {
    let title = prn.map_or("—".into(), |prn| format!("G{prn:02}"));
    let card = card(t, "tracking-correlator").child(heading(t, "Correlators", title));
    let Some(track) = track else {
        return card.child(missing(
            t,
            "No correlator output for this satellite at the cursor. The channel was not tracking, or the run predates diagnostics.",
        ));
    };
    let prompt = f64::from(track.prompt[0]).hypot(f64::from(track.prompt[1])) as f32;
    let scale = prompt
        .max(track.early)
        .max(track.late)
        .max(f32::MIN_POSITIVE);
    let (early, late) = (track.early / scale, track.late / scale);
    let apex = prompt / scale;
    let plot = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 4, t);
        let x = |chips: f32| scale_x((chips + 1.0) * 0.5, width);
        let y = |value: f32| scale_y(value, 0.0, 1.05, height);
        let ideal = vec![[x(-1.0), y(0.0)], [x(0.0), y(1.0)], [x(1.0), y(0.0)]];
        let mut area = ideal.clone();
        area.extend([[x(1.0), y(0.0)], [x(-1.0), y(0.0)]]);
        shape = shape
            .fill(area, t.cyan.alpha(0.07))
            .stroke(ideal, 1.0, t.quiet);
        for offset in [-spacing, spacing] {
            shape = shape.stroke(
                vec![[x(offset), PLOT_PAD], [x(offset), height - PLOT_PAD]],
                1.0,
                t.border,
            );
        }
        let points = [
            (-spacing, early, t.amber),
            (0.0, apex, t.cyan),
            (spacing, late, t.amber),
        ];
        shape = shape.stroke(
            points
                .iter()
                .map(|&(c, v, _)| [x(c), y(v)])
                .collect::<Vec<_>>(),
            1.5,
            t.ink.alpha(0.8),
        );
        for (chips, value, ink) in points {
            shape = shape.fill(circle(x(chips), y(value), 4.0), ink);
        }
        shape
    })
    .key("correlator-plot")
    .w_full()
    .h(130.0)
    .radius(8.0);
    let total = track.early + track.late;
    card.child(plot)
        .child(
            row()
                .justify_between()
                .px(7.0)
                .child(label("−1 chip", MONO, t.quiet))
                .child(label("E ← 0 → L", MONO, t.quiet))
                .child(label("+1 chip", MONO, t.quiet)),
        )
        .child(
            row()
                .gap(8.0)
                .child(stat(t, "PROMPT", format!("{prompt:.0}")))
                .child(stat(t, "EARLY", format!("{:.0}", track.early)))
                .child(stat(t, "LATE", format!("{:.0}", track.late))),
        )
        .child(
            row()
                .gap(8.0)
                .child(stat(
                    t,
                    "(E−L)/(E+L)",
                    if total > 0.0 {
                        format!("{:+.3}", (track.early - track.late) / total)
                    } else {
                        "—".into()
                    },
                ))
                .child(stat(t, "DLL ERROR", format!("{:+.3} chip", track.dll_error)))
                .child(stat(t, "PLL LOCK", format!("{:.2}", track.pll_lock))),
        )
        .child(label(
            format!("Normalized E/P/L · ±{spacing:.2} chip spacing. Grey line shows ideal correlation."),
            MONO,
            t.quiet,
        ).wrap())
}

fn constellation_card(prn: Option<u8>, trail: Vec<[f32; 2]>, t: Theme) -> El {
    let title = prn.map_or("—".into(), |prn| format!("G{prn:02}"));
    let card = card(t, "tracking-constellation").child(heading(t, "Prompt phase", title));
    if trail.is_empty() {
        return card.child(missing(
            t,
            "No prompt samples at or before the cursor for this satellite.",
        ));
    }
    let in_phase = in_phase_fraction(&trail).map_or("—".into(), |share| {
        format!("{:.0} %", f64::from(share) * 100.0)
    });
    let count = trail.len();
    let plot = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 4, t);
        let size = width.min(height);
        let (cx, cy) = (width * 0.5, height * 0.5);
        let reach = size * 0.5 - PLOT_PAD;
        shape = shape
            .stroke(vec![[cx - reach, cy], [cx + reach, cy]], 1.0, t.border)
            .stroke(vec![[cx, cy - reach], [cx, cy + reach]], 1.0, t.border)
            .stroke(circle(cx, cy, reach), 1.0, t.border);
        for (index, [i, q]) in trail.iter().enumerate() {
            let age = (index + 1) as f32 / count as f32;
            let newest = index + 1 == count;
            shape = shape.fill(
                circle(
                    cx + i * reach,
                    cy - q * reach,
                    if newest { 4.4 } else { 2.6 },
                ),
                if newest {
                    t.amber
                } else {
                    t.cyan.alpha(0.18 + 0.6 * age)
                },
            );
        }
        shape
    })
    .key("constellation-plot")
    .w_full()
    .h(150.0)
    .radius(8.0);
    card.child(plot)
        .child(
            row()
                .gap(8.0)
                .child(stat(t, "IN-PHASE ENERGY", in_phase))
                .child(stat(t, "SAMPLES", format!("{count} epochs"))),
        )
        .child(
            label(
                "Costas PLL puts the data signal on the I axis (either sign). A cloud that smears towards Q means carrier phase noise.",
                MONO,
                t.quiet,
            )
            .wrap(),
        )
}

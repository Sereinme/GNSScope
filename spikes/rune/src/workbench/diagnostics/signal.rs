//! Signal page: spectrum, front-end (IQ) health and receiver acquisition summary.
use super::chart::{self, Chart, Id, Line};
use super::data::{Timebase, nice_range, spectrum_summary};
use super::widgets::{card, heading, legend, missing, number, signed, stat};
use crate::State;
use crate::telemetry::IqStats;
use crate::workbench::{
    BODY, CAPTION, MONO, PLOT_PAD, Theme, dot, grid, inspector_panel, label, readout_row, scale_x,
    scale_y, spectrum_panel,
};
use rune::{El, canvas_with, col, row};

pub(super) fn view(state: &State, t: Theme, stacked: bool, expanded: Option<Id>) -> El {
    let history = history_card(state, t, expanded);
    if expanded.is_some() {
        return history;
    }
    let spectrum = spectrum_panel(state, t, stacked);
    let front_end = front_end_card(state, t);
    let summary = spectrum_card(state, t);
    let inspector = inspector_panel(state, t);
    if stacked {
        col()
            .gap(8.0)
            .child(spectrum)
            .child(front_end)
            .child(history)
            .child(summary)
            .child(inspector)
    } else {
        row()
            .gap(8.0)
            .child(
                col()
                    .gap(8.0)
                    .min_w(0.0)
                    .grow(1.5)
                    .child(spectrum)
                    .child(history),
            )
            .child(
                col()
                    .gap(8.0)
                    .min_w(250.0)
                    .grow(1.0)
                    .child(front_end)
                    .child(summary)
                    .child(inspector),
            )
    }
}

fn level_db(rms: f32) -> Option<f64> {
    (rms > 0.0).then(|| (20.0 * f64::from(rms).log10()).max(-120.0))
}

/// Heuristic front-end checks: `(name, reading, healthy)`.
fn checks(iq: &IqStats) -> Vec<(&'static str, String, bool)> {
    let imbalance = iq.gain_imbalance_db();
    vec![
        (
            "Clipping",
            format!("{:.2} %", f64::from(iq.clipped) * 100.0),
            iq.clipped < 0.005,
        ),
        (
            "DC offset",
            format!(
                "{:+.2} / {:+.2} % FS",
                f64::from(iq.mean_i) * 100.0,
                f64::from(iq.mean_q) * 100.0
            ),
            iq.mean_i.abs().max(iq.mean_q.abs()) < 0.02,
        ),
        (
            "I/Q gain",
            imbalance.map_or("—".into(), |db| format!("{db:+.2} dB")),
            imbalance.is_some_and(|db| db.abs() < 1.0),
        ),
        (
            "Quadrature",
            format!("{:+.1}°", iq.phase_skew_deg()),
            iq.phase_skew_deg().abs() < 5.0,
        ),
    ]
}

fn front_end_card(state: &State, t: Theme) -> El {
    let epoch = state
        .display_run()
        .and_then(|run| run.epochs.get(state.cursor()));
    let card = card(t, "iq-front-end").child(heading(t, "IQ front end", "AT CURSOR"));
    let Some(epoch) = epoch else {
        return card.child(missing(t, "Open a recording or run the example"));
    };
    let Some(iq) = &epoch.telemetry.iq else {
        return card.child(missing(
            t,
            "No front-end statistics were stored for this epoch (older saved runs omit them)",
        ));
    };
    let mut card = card
        .child(readout_row(
            "RMS I / Q",
            format!(
                "{} / {} dBFS",
                number(level_db(iq.rms_i), 1, ""),
                number(level_db(iq.rms_q), 1, "")
            ),
            t,
        ))
        .child(readout_row(
            "Peak",
            format!("{:.1} % FS", f64::from(iq.peak) * 100.0),
            t,
        ))
        .child(readout_row("Block", format!("{} samples", iq.samples), t));
    for (name, reading, healthy) in checks(iq) {
        card = card.child(
            row()
                .center_y()
                .justify_between()
                .gap(8.0)
                .child(
                    row()
                        .center_y()
                        .gap(6.0)
                        .child(dot(if healthy { t.cyan } else { t.amber }))
                        .child(label(name, BODY, t.muted)),
                )
                .child(label(reading, MONO, if healthy { t.ink } else { t.amber })),
        );
    }
    card.child(histogram(iq, t)).child(
        row()
            .center_y()
            .gap(10.0)
            .child(legend(t, vec![("I".into(), t.cyan), ("Q".into(), t.amber)]))
            .child(label("AMPLITUDE HISTOGRAM · −FS → +FS", CAPTION, t.quiet)),
    )
}

fn histogram(iq: &IqStats, t: Theme) -> El {
    let (hist_i, hist_q) = (iq.hist_i.clone(), iq.hist_q.clone());
    canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 4, 2, t);
        let peak = hist_i
            .iter()
            .chain(&hist_q)
            .copied()
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        for (bins, ink, width_scale) in [(&hist_i, t.cyan, 1.0), (&hist_q, t.amber, 0.45)] {
            for (index, &count) in bins.iter().enumerate() {
                let left = scale_x(index as f32 / bins.len() as f32, width);
                let right = scale_x((index as f32 + width_scale) / bins.len() as f32, width);
                let top = scale_y(f32::from(count), 0.0, peak, height);
                let floor = height - PLOT_PAD;
                shape = shape.fill(
                    vec![[left, top], [right, top], [right, floor], [left, floor]],
                    ink.alpha(if width_scale < 1.0 { 0.9 } else { 0.35 }),
                );
            }
        }
        shape
    })
    .key("iq-histogram")
    .w_full()
    .h(86.0)
    .radius(6.0)
}

fn history_card(state: &State, t: Theme, expanded: Option<Id>) -> El {
    let card = card(t, "iq-history").child(heading(t, "Front-end history", "I / Q"));
    let (Some(run), settings) = (state.display_run(), state.shown_settings()) else {
        return card.child(missing(t, "Process a recording to see front-end history"));
    };
    let base = Timebase::of(run, settings);
    let with_iq = run
        .epochs
        .iter()
        .filter(|epoch| epoch.telemetry.iq.is_some())
        .count();
    if with_iq == 0 {
        return card.child(missing(
            t,
            "No front-end statistics in this run (older saved runs omit them)",
        ));
    }
    let series = |value: fn(&IqStats) -> Option<f32>| {
        run.epochs
            .iter()
            .map(|epoch| {
                let stats = epoch.telemetry.iq.as_ref()?;
                Some([base.x(epoch), value(stats)?])
            })
            .collect::<Vec<_>>()
    };
    let panel_chart = |id,
                       title,
                       unit,
                       a: Vec<Option<[f32; 2]>>,
                       b: Vec<Option<[f32; 2]>>,
                       range: (f32, f32),
                       decimals: usize| {
        chart::view(
            state,
            t,
            Chart {
                id,
                title,
                unit,
                lines: vec![
                    Line {
                        id: 0,
                        name: "I".into(),
                        ink: t.cyan,
                        width: 1.4,
                        points: a,
                    },
                    Line {
                        id: 1,
                        name: "Q".into(),
                        ink: t.amber,
                        width: 1.4,
                        points: b,
                    },
                ],
                range,
                decimals,
                height: 116.0,
                selected_line: Some(0),
                marks: Vec::new(),
            },
            expanded == Some(id),
        )
    };
    let level_i = series(|iq| level_db(iq.rms_i).map(|db| db as f32));
    let level_q = series(|iq| level_db(iq.rms_q).map(|db| db as f32));
    let levels: Vec<f32> = level_i
        .iter()
        .chain(&level_q)
        .flatten()
        .map(|p| p[1])
        .collect();
    let level_range = levels
        .iter()
        .copied()
        .fold(None, |range: Option<(f32, f32)>, value| {
            Some(range.map_or((value, value), |(lo, hi)| (lo.min(value), hi.max(value))))
        });
    let level_range = level_range.map_or((-30.0, 0.0), |(lo, hi)| nice_range(lo, hi, 5.0));
    let dc_i = series(|iq| Some(iq.mean_i * 100.0));
    let dc_q = series(|iq| Some(iq.mean_q * 100.0));
    let reach = dc_i
        .iter()
        .chain(&dc_q)
        .flatten()
        .fold(0.5_f32, |reach, p| reach.max(p[1].abs()));
    let dc_range = nice_range(-reach, reach, 0.5);
    let level = || {
        panel_chart(
            Id::IqLevel,
            "RMS LEVEL · dBFS",
            "dBFS",
            level_i,
            level_q,
            level_range,
            1,
        )
    };
    let dc = || {
        panel_chart(
            Id::IqDc,
            "DC OFFSET · % FS",
            "% FS",
            dc_i,
            dc_q,
            dc_range,
            2,
        )
    };
    match expanded {
        Some(Id::IqLevel) => card.child(level()),
        Some(Id::IqDc) => card.child(dc()),
        _ => card.child(level()).child(dc()),
    }
}

fn spectrum_card(state: &State, t: Theme) -> El {
    let card = card(t, "spectrum-summary").child(heading(t, "Spectrum summary", "AT CURSOR"));
    let epoch = state
        .display_run()
        .and_then(|run| run.epochs.get(state.cursor()));
    let nyquist = state.shown_settings().sample_rate_hz as f64 / 2_000_000.0;
    let summary = epoch
        .and_then(|epoch| epoch.spectrum_dbfs.as_deref())
        .and_then(|bins| spectrum_summary(bins, nyquist));
    let Some(summary) = summary else {
        return card.child(missing(
            t,
            if epoch.is_some() {
                "No FFT at this epoch"
            } else {
                "Open a recording or run the example"
            },
        ));
    };
    card.child(
        row()
            .gap(8.0)
            .child(stat(
                t,
                "NOISE FLOOR",
                format!("{:.1} dBFS", summary.floor_db),
            ))
            .child(stat(t, "PEAK", format!("{:.1} dBFS", summary.peak_db))),
    )
    .child(
        row()
            .gap(8.0)
            .child(stat(
                t,
                "PEAK OFFSET",
                signed(Some(f64::from(summary.peak_mhz)), 3, " MHz"),
            ))
            .child(stat(
                t,
                "DC SPUR",
                signed(Some(f64::from(summary.dc_spur_db)), 1, " dB"),
            )),
    )
    .child(label(
        "Floor is the median bin; spur is the centre bin above that floor.",
        MONO,
        t.quiet,
    ))
}

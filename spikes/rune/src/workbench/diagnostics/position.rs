//! Position page: where the receiver thinks it is, and how steady that estimate is.
use super::chart::{self, Chart, Id, Line};
use super::data::{
    ErrorPoint, ErrorStats, Reference, Timebase, error_stats, error_track, event_marks, fixes,
    last_fix_before, nice_range,
};
use super::widgets::{
    Action, card, circle, diamond, event_ink, event_log, heading, missing, number, segmented,
    signed, stat,
};
use crate::State;
use crate::telemetry::{SatResidual, Telemetry};
use crate::workbench::{CAPTION, MONO, PLOT_PAD, SatelliteFocus, Theme, grid, label, scale_x};
use rune::{El, Shape, canvas_with, col, el, row};

pub(super) fn view(state: &State, t: Theme, stacked: bool, expanded: Option<Id>) -> El {
    let Some(run) = state.display_run() else {
        return card(t, "position-empty")
            .child(heading(t, "Position", "NO DATA"))
            .child(missing(t, "Open a recording or run the example"));
    };
    let settings = state.shown_settings();
    let base = Timebase::of(run, settings);
    let cursor = state.cursor();
    let epoch = run.epochs.get(cursor);
    let telemetry = epoch.map(|epoch| &epoch.telemetry);
    let all_fixes = fixes(run, base);
    if all_fixes.is_empty() {
        return card(t, "position-empty")
            .child(heading(t, "Position", "NO FIX IN THIS RUN"))
            .child(missing(
                t,
                "A fix needs at least four healthy channels with decoded ephemeris and time. Check the Tracking and Navigation pages for what is missing.",
            ))
            .child(event_log(state, t, "position-events", &["FIX", "LOSS"]));
    }
    let mode = state.diagnostics.reference;
    let pinned = state
        .diagnostics
        .pinned
        .filter(|&epoch| epoch < run.epochs.len());
    let track = error_track(&all_fixes, mode, pinned);
    let points: Vec<ErrorPoint> = track
        .as_ref()
        .map_or_else(Vec::new, |track| track.points.clone());
    let stats = error_stats(&points);
    let reference = track
        .as_ref()
        .map_or(String::new(), |track| track.reference.clone());
    let here = points.iter().find(|point| point.epoch == cursor).copied();

    let controls = row()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(segmented(
            t,
            "position-reference",
            Reference::ALL
                .into_iter()
                .map(|candidate| {
                    (
                        candidate.label(),
                        Action::Reference(candidate),
                        candidate == mode,
                    )
                })
                .collect(),
        ))
        .child(segmented(
            t,
            "position-pin",
            vec![
                ("Pin cursor", Action::Pin, pinned == Some(cursor)),
                ("Clear pin", Action::Unpin, false),
            ],
        ));

    let epochs = run.epochs.len();
    let aligned = |value: fn(&ErrorPoint) -> f64| {
        let mut series = vec![None; epochs];
        for point in &points {
            series[point.epoch] = Some([point.x, value(point) as f32]);
        }
        series
    };
    let reach = points
        .iter()
        .flat_map(|point| [point.east.abs(), point.north.abs(), point.up.abs()])
        .fold(0.0_f64, f64::max) as f32;
    let step = axis_step(reach);
    let range = nice_range(-reach.max(step), reach.max(step), step);
    let marks = event_marks(run, &["FIX"], |_| true)
        .into_iter()
        .map(|(x, kind)| (x, event_ink(&kind, t)))
        .collect();
    let series = card(t, "position-series")
        .child(heading(t, "Error over time", "ENU · m"))
        .child(controls)
        .child(chart::view(
            state,
            t,
            Chart {
                id: Id::Position,
                title: "Error over time",
                unit: "m",
                lines: vec![
                    Line { id: 0, name: "East".into(), ink: t.cyan, width: 1.5, points: aligned(|p| p.east) },
                    Line { id: 1, name: "North".into(), ink: t.amber, width: 1.5, points: aligned(|p| p.north) },
                    Line { id: 2, name: "Up".into(), ink: t.muted, width: 1.3, points: aligned(|p| p.up) },
                ],
                range,
                decimals: if step < 1.0 { 1 } else { 0 },
                height: 150.0,
                selected_line: Some(0),
                marks,
            },
            expanded == Some(Id::Position),
        ))
        .child(
            label(
                format!("Relative to {reference}. No ground truth is available, so this shows scatter and drift, not absolute accuracy."),
                MONO,
                t.quiet,
            )
            .wrap(),
        );
    if expanded == Some(Id::Position) {
        return series;
    }

    let scatter = scatter_card(&points, stats.as_ref(), here, cursor, t);
    let readout = cursor_card(telemetry, here, &all_fixes, cursor, t);
    let summary = stats_card(stats.as_ref(), t);
    let residuals = residual_card(telemetry, t, state.focus_prn);
    let events = event_log(state, t, "position-events", &["FIX", "LOSS", "REACQ"]);
    if stacked {
        col()
            .gap(8.0)
            .child(readout)
            .child(series)
            .child(scatter)
            .child(summary)
            .child(residuals)
            .child(events)
    } else {
        col()
            .gap(8.0)
            .child(
                row()
                    .gap(8.0)
                    .child(
                        col()
                            .gap(8.0)
                            .min_w(0.0)
                            .grow(1.5)
                            .child(series)
                            .child(summary),
                    )
                    .child(
                        col()
                            .gap(8.0)
                            .min_w(250.0)
                            .grow(1.0)
                            .child(readout)
                            .child(scatter),
                    ),
            )
            .child(residuals)
            .child(events)
    }
}

/// Grid step that keeps roughly four ticks across ±`reach`.
pub(super) fn axis_step(reach: f32) -> f32 {
    [
        0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 25.0, 50.0, 100.0, 250.0, 500.0, 1_000.0,
    ]
    .into_iter()
    .find(|step| reach / step <= 4.0)
    .unwrap_or(5_000.0)
}

/// Round a horizontal extent up to 1, 2 or 5 times a power of ten, never below `floor`.
pub(super) fn scatter_reach(extent: f64, floor: f64) -> f64 {
    let extent = extent.max(floor);
    let power = 10_f64.powf(extent.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|factor| factor * power)
        .find(|reach| *reach >= extent)
        .unwrap_or(10.0 * power)
}

fn scatter_card(
    points: &[ErrorPoint],
    stats: Option<&ErrorStats>,
    here: Option<ErrorPoint>,
    cursor: usize,
    t: Theme,
) -> El {
    let extent = points
        .iter()
        .map(ErrorPoint::horizontal)
        .fold(0.0, f64::max);
    let reach = scatter_reach(extent, 1.0);
    let cloud: Vec<(f32, f32, bool)> = points
        .iter()
        .map(|point| {
            (
                (point.east / reach) as f32,
                (point.north / reach) as f32,
                point.epoch <= cursor,
            )
        })
        .collect();
    let rings = stats.map(|stats| ((stats.cep50 / reach) as f32, (stats.cep95 / reach) as f32));
    let now = here.map(|point| ((point.east / reach) as f32, (point.north / reach) as f32));
    let plot = canvas_with(move |[width, height], _| {
        let size = width.min(height);
        let (cx, cy) = (width * 0.5, height * 0.5);
        let radius = size * 0.5 - PLOT_PAD;
        let mut shape = grid(width, height, 8, 4, t)
            .stroke(vec![[cx - radius, cy], [cx + radius, cy]], 1.0, t.border)
            .stroke(vec![[cx, cy - radius], [cx, cy + radius]], 1.0, t.border)
            .stroke(circle(cx, cy, radius), 1.0, t.border);
        if let Some((cep50, cep95)) = rings {
            shape = shape
                .stroke(circle(cx, cy, cep50 * radius), 1.2, t.cyan.alpha(0.8))
                .stroke(circle(cx, cy, cep95 * radius), 1.2, t.amber.alpha(0.8));
        }
        for &(east, north, seen) in &cloud {
            shape = shape.fill(
                circle(cx + east * radius, cy - north * radius, 2.2),
                if seen {
                    t.ink.alpha(0.55)
                } else {
                    t.quiet.alpha(0.28)
                },
            );
        }
        if let Some((east, north)) = now {
            let (x, y) = (cx + east * radius, cy - north * radius);
            shape = shape.fill(diamond(x, y, 6.0), t.amber).stroke(
                circle(x, y, 9.0),
                1.0,
                t.amber.alpha(0.7),
            );
        }
        shape
    })
    .key("position-scatter")
    .w_full()
    .h(190.0)
    .radius(8.0);
    card(t, "position-scatter-panel")
        .child(heading(t, "Horizontal scatter", format!("± {reach:.0} m")))
        .child(plot)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(label("○ CEP50", MONO, t.cyan))
                .child(label("○ CEP95", MONO, t.amber))
                .child(label("◆ cursor", MONO, t.amber)),
        )
        .child(
            label(
                "North up, east right. Bright dots are fixes up to the cursor.",
                CAPTION,
                t.quiet,
            )
            .wrap(),
        )
}

fn cursor_card(
    telemetry: Option<&Telemetry>,
    here: Option<ErrorPoint>,
    all: &[super::data::Fix],
    cursor: usize,
    t: Theme,
) -> El {
    let card = card(t, "position-cursor").child(heading(t, "Fix at cursor", "AT CURSOR"));
    let Some(fix) = telemetry.and_then(|telemetry| telemetry.position.as_ref()) else {
        let earlier = last_fix_before(all, cursor).map_or_else(
            || "The first fix comes later in this run.".to_owned(),
            |last| {
                format!(
                    "The last fix was {} epochs earlier, at {:.3} s.",
                    cursor - last.epoch,
                    last.ms as f64 / 1_000.0
                )
            },
        );
        return card.child(missing(
            t,
            format!("No current fix at this epoch. {earlier} A fix is only shown while its PVT epoch is still current."),
        ));
    };
    let age = fix
        .age_ms
        .or_else(|| telemetry.and_then(|telemetry| telemetry.pvt_age_ms));
    card.child(
        row()
            .gap(8.0)
            .child(stat(t, "SOLUTION", fix.kind.clone()))
            .child(stat(
                t,
                "PVT AGE",
                age.map_or("—".into(), |age| format!("{age} ms")),
            )),
    )
    .child(
        row()
            .gap(8.0)
            .child(stat(t, "LATITUDE", format!("{:.7}°", fix.latitude_deg)))
            .child(stat(t, "LONGITUDE", format!("{:.7}°", fix.longitude_deg))),
    )
    .child(
        row()
            .gap(8.0)
            .child(stat(t, "HEIGHT", format!("{:.2} m", fix.altitude_m)))
            .child(stat(t, "SPEED", number(fix.speed_mps, 2, " m/s"))),
    )
    .child(row().gap(8.0).child(stat(
        t,
        "E / N / U",
        here.map_or("—".into(), |point| {
            format!(
                "{:+.2} / {:+.2} / {:+.2} m",
                point.east, point.north, point.up
            )
        }),
    )))
    .child(
        row()
            .gap(8.0)
            .child(stat(t, "PDOP", number(fix.pdop, 2, "")))
            .child(stat(t, "HDOP", number(fix.hdop, 2, "")))
            .child(stat(t, "VDOP", number(fix.vdop, 2, ""))),
    )
    .child(
        row()
            .gap(8.0)
            .child(stat(
                t,
                "σ H / V",
                format!(
                    "{} / {} m",
                    number(fix.horizontal_sigma_m, 1, ""),
                    number(fix.vertical_sigma_m, 1, "")
                ),
            ))
            .child(stat(t, "RESIDUAL RMS", number(fix.residual_rms_m, 2, " m"))),
    )
    .child(
        row()
            .gap(8.0)
            .child(stat(t, "SATELLITES", fix.used.to_string()))
            .child(stat(
                t,
                "CLOCK BIAS",
                signed(fix.clock_bias_s.map(|bias| bias * 1.0e6), 2, " µs"),
            )),
    )
    .child(stat(
        t,
        "GPS / UTC",
        format!(
            "{} · {}",
            match (fix.gps_week, fix.gps_time) {
                (Some(week), Some(sow)) => format!("wk {week} {sow:.3} s"),
                (None, Some(sow)) => format!("SOW {sow:.3} s"),
                _ => "—".into(),
            },
            fix.utc.as_deref().unwrap_or("—")
        ),
    ))
}

fn stats_card(stats: Option<&ErrorStats>, t: Theme) -> El {
    let card = card(t, "position-stats").child(heading(t, "Run statistics", "ALL FIXES"));
    let Some(stats) = stats else {
        return card.child(missing(t, "No fixes to summarise"));
    };
    card.child(
        row()
            .gap(8.0)
            .child(stat(t, "FIXES", stats.count.to_string()))
            .child(stat(t, "RMS H", format!("{:.2} m", stats.rms_horizontal)))
            .child(stat(t, "RMS V", format!("{:.2} m", stats.rms_vertical))),
    )
    .child(
        row()
            .gap(8.0)
            .child(stat(t, "CEP50", format!("{:.2} m", stats.cep50)))
            .child(stat(t, "CEP95", format!("{:.2} m", stats.cep95)))
            .child(stat(t, "MAX H", format!("{:.2} m", stats.max_horizontal))),
    )
    .child(stat(
        t,
        "MEAN E / N / U",
        format!(
            "{:+.2} / {:+.2} / {:+.2} m",
            stats.mean[0], stats.mean[1], stats.mean[2]
        ),
    ))
}

fn residual_card(telemetry: Option<&Telemetry>, t: Theme, selected: Option<u8>) -> El {
    let card =
        card(t, "position-residuals").child(heading(t, "Pseudorange residuals", "AT CURSOR · m"));
    let residuals: Vec<SatResidual> =
        telemetry.map_or_else(Vec::new, |telemetry| telemetry.residuals.clone());
    if residuals.is_empty() {
        return card.child(missing(
            t,
            "No residuals at this epoch. They exist only while a current fix was computed from tracked satellites.",
        ));
    }
    let reach = residuals
        .iter()
        .map(|residual| residual.residual_m.abs().max(residual.sigma_m))
        .fold(1.0_f32, f32::max);
    let focus = SatelliteFocus::among(
        selected,
        residuals
            .iter()
            .filter(|r| r.residual_m.is_finite() && r.sigma_m.is_finite())
            .map(|r| r.prn),
    );
    let mut list = col().gap(3.0);
    for residual in residuals {
        let base = if residual.excluded {
            t.danger
        } else if residual.used {
            t.cyan
        } else {
            t.quiet
        };
        let prn = residual.prn;
        let ink = focus.ink(prn, base, t);
        let thickness = if focus.selected(prn) {
            4.0
        } else if focus.muted(prn) {
            2.0
        } else {
            3.0
        };
        let bar = canvas_with(move |[width, height], _| {
            let mid = scale_x(0.5, width);
            let value = scale_x(0.5 + residual.residual_m / (2.0 * reach), width);
            let band = residual.sigma_m / (2.0 * reach) * (width - 2.0 * PLOT_PAD);
            let centre = height * 0.5;
            Shape::new()
                .fill(
                    vec![
                        [mid - band, centre - 6.0],
                        [mid + band, centre - 6.0],
                        [mid + band, centre + 6.0],
                        [mid - band, centre + 6.0],
                    ],
                    t.border.alpha(0.55),
                )
                .stroke(vec![[mid, 1.0], [mid, height - 1.0]], 1.0, t.quiet)
                .fill(
                    vec![
                        [mid.min(value), centre - thickness],
                        [mid.max(value), centre - thickness],
                        [mid.max(value), centre + thickness],
                        [mid.min(value), centre + thickness],
                    ],
                    ink,
                )
        })
        .key(format!("residual-bar-g{:02}", residual.prn))
        .h(16.0)
        .grow(1.0)
        .min_w(0.0);
        list = list.child(
            row()
                .center_y()
                .gap(6.0)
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
                    .w(32.0),
                )
                .child(bar)
                .child(row().w(120.0).justify_between().child(el()).child(label(
                    format!(
                        "{:+.1} m · {:+.1}σ{}",
                        residual.residual_m,
                        residual.standardized,
                        if residual.excluded { " ✕" } else { "" }
                    ),
                    MONO,
                    focus.text(prn, t.ink, t),
                ))),
        );
    }
    card.child(list).child(label(
        "Grey band is the pseudorange sigma. ✕ marks a satellite excluded by RAIM; unfilled satellites were not used.",
        CAPTION,
        t.quiet,
    ).wrap())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_step_keeps_about_four_divisions() {
        assert_eq!(axis_step(0.0), 0.1);
        assert_eq!(axis_step(1.9), 0.5);
        assert_eq!(axis_step(4.0), 1.0);
        assert_eq!(axis_step(17.0), 5.0);
        assert_eq!(axis_step(1.0e9), 5_000.0);
    }

    #[test]
    fn scatter_reach_rounds_up_to_one_two_five() {
        assert_eq!(scatter_reach(0.3, 1.0), 1.0);
        assert_eq!(scatter_reach(1.2, 1.0), 2.0);
        assert_eq!(scatter_reach(2.0, 1.0), 2.0);
        assert_eq!(scatter_reach(4.4, 1.0), 5.0);
        assert_eq!(scatter_reach(5.1, 1.0), 10.0);
        assert_eq!(scatter_reach(73.0, 1.0), 100.0);
        assert_eq!(scatter_reach(0.0, 1.0), 1.0);
    }
}

//! Position page: where the receiver thinks it is, and how steady that estimate is.
use super::chart::{self, Chart, Id, Line};
use super::data::{
    ErrorPoint, ErrorStats, Reference, Timebase, error_stats, error_track, event_marks, fix_source,
    fixes, last_fix_before, nice_range, pvt_age,
};
use super::widgets::{
    Action, card, circle, diamond, event_ink, event_log, heading, missing, number, segmented,
    signed, stat,
};
#[cfg(test)]
use crate::State;
use crate::i18n;
use crate::preferences::Language;
use crate::telemetry::{SatResidual, Telemetry};
use crate::workbench::{
    CAPTION, Icon, MONO, PLOT_PAD, RELATED_GAP, SatelliteFocus, Theme, grid, label, scale_x,
    section_pair, section_stack, section_title,
};
use rune::{Align, El, Shape, canvas_with, col, row};

pub(super) fn view(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    stacked: bool,
    expanded: Option<Id>,
) -> El {
    let Some(run) = state.display_run() else {
        return card("position-empty")
            .child(heading(t, Icon::Position, "Position", "NO DATA"))
            .child(missing(t, "Open a recording or run the example"));
    };
    let settings = state.shown_settings();
    let base = Timebase::of(run, settings);
    let cursor = state.cursor();
    let epoch = run.epochs.get(cursor);
    let telemetry = epoch.map(|epoch| &epoch.telemetry);
    let all_fixes = fixes(run, base);
    if all_fixes.is_empty() && telemetry.is_none_or(|telemetry| telemetry.position.is_none()) {
        let empty = card("position-empty")
            .child(heading(t, Icon::Position, "Position", "NO FIX IN THIS RUN"))
            .child(missing(
                t,
                "A fix needs at least four healthy channels with decoded ephemeris and time. Check the Tracking and Navigation pages for what is missing.",
            ));
        return section_stack(
            t,
            [
                empty,
                event_log(state, t, "position-events", &["FIX", "LOSS"]),
            ],
        );
    }
    let mode = state.diagnostics.reference;
    let pinned = state.diagnostics.pinned;
    let source = fix_source(run, base, cursor);
    let track = error_track(&all_fixes, mode, pinned);
    let points = track
        .as_ref()
        .map_or(&[][..], |track| track.points.as_slice());
    let stats = error_stats(points);
    let here = source.and_then(|index| points.iter().find(|point| point.epoch == index).copied());

    let mut pins = vec![(
        "Pin cursor",
        if source.is_some() {
            Action::Pin
        } else {
            Action::None
        },
        source.is_some() && pinned == source,
    )];
    if pinned.is_some() {
        pins.push(("Clear pin", Action::Unpin, false));
    }
    let scope = if expanded.is_some() {
        "expanded"
    } else {
        state.side.key()
    };
    let controls = row()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(segmented(
            t,
            scope,
            &state.control_key("position-reference"),
            "Position reference",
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
            scope,
            &state.control_key("position-pin"),
            "Pin cursor",
            pins,
        ));

    let epochs = run.epochs.len();
    let aligned = |value: fn(&ErrorPoint) -> f64| {
        let mut series = vec![None; epochs];
        for point in points {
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
    let title = "Error over time";
    let series = card("position-series")
        .child(heading(t, Icon::Route, title, "ENU · m"))
        .child(chart::view_with_controls(
            state,
            t,
            Chart {
                id: Id::Position,
                title,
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
            Some(controls),
        ))
        .child(if let Some(track) = &track {
            let reference = match (state.ui.language, track.reference.strip_prefix("fix pinned at ")) {
                (Language::Chinese, Some(time)) => format!("{} · {time}", i18n::tr("Pinned")),
                _ => i18n::tr(&track.reference),
            };
            label(
                format!("{} · {reference}", i18n::tr("DIFFERENCES FROM")),
                MONO,
                t.quiet,
            )
            .key("position-series-reference")
            .help(i18n::tr(&format!("Relative to {}. No ground truth is available, so this shows scatter and drift, not absolute accuracy.", track.reference)))
            .focusable(true)
            .wrap()
        } else if mode == Reference::Pinned {
            missing(t, "Move the cursor to a fix and pin it to set the reference.")
        } else {
            missing(t, "No fixes to summarise")
        });
    if expanded == Some(Id::Position) {
        return series;
    }

    let scatter = scatter_card(points, stats.as_ref(), here, cursor, t);
    let source_ms = source.map(|index| base.ms(&run.epochs[index]));
    let readout = cursor_card(telemetry, here, source_ms, &all_fixes, cursor, t);
    let summary = stats_card(all_fixes.len(), stats.as_ref(), t);
    let residuals = residual_card(telemetry, t, state.focus_prn);
    let measurements = section_stack(t, [series, summary, residuals]);
    let events = event_log(state, t, "position-events", &["FIX", "LOSS", "REACQ"]);
    if stacked {
        section_stack(t, [readout, measurements, scatter, events])
    } else {
        let columns = section_pair(
            t,
            measurements.grow(1.5),
            section_stack(t, [readout, scatter]).min_w(250.0).grow(1.0),
        );
        section_stack(t, [columns, events])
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
    .fill(t.field);
    card("position-scatter-panel")
        .child(
            heading(
                t,
                Icon::Scatter,
                "Horizontal scatter",
                format!("N ↑ · E → · r = {reach:.0} m"),
            )
            .help(i18n::tr(
                "North up, east right. Bright dots are fixes up to the cursor.",
            ))
            .focusable(true),
        )
        .child(plot)
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .center_y()
                .child(label("○ CEP50", MONO, t.cyan))
                .child(label("○ CEP95", MONO, t.amber))
                .child(label("◆ cursor", MONO, t.amber)),
        )
}

fn cursor_card(
    telemetry: Option<&Telemetry>,
    here: Option<ErrorPoint>,
    source_ms: Option<usize>,
    all: &[super::data::Fix],
    cursor: usize,
    t: Theme,
) -> El {
    let card = card("position-cursor").child(section_title(t, Icon::Position, "Fix at cursor"));
    let Some(fix) = telemetry.and_then(|telemetry| telemetry.position.as_ref()) else {
        let earlier = last_fix_before(all, cursor).map_or_else(
            || "The first fix comes later in this run.".to_owned(),
            |last| format!("NO FIX · LAST T+{:.3} s", last.ms as f64 / 1_000.0),
        );
        return card.child(missing(t, earlier));
    };
    let age = telemetry.and_then(pvt_age);
    // Reserve 23 monospaced characters for UTC and up to 26 for a GPS
    // reading with an explicit 10-bit week marker.
    const TIME_WIDTH: f32 = 176.;
    let time = crate::workbench::fix_time::FixTime::at(telemetry);
    let gps_width = if time.gps.chars().count() > 23 {
        200.
    } else {
        TIME_WIDTH
    };
    card.child(
        row()
            .gap(8.0)
            .child(stat(t, "SOLUTION", fix.kind.clone()))
            .child(
                stat(
                    t,
                    "PVT AGE",
                    age.map_or("—".into(), |age| format!("{age} ms")),
                )
                .key("position-fix-age"),
            )
            .child(
                stat(
                    t,
                    "FIX SOURCE",
                    source_ms.map_or("—".into(), |ms| format!("{:.3} s", ms as f64 / 1_000.0)),
                )
                .key("position-fix-source"),
            ),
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
    .child(
        row()
            .flex_wrap()
            .gap(RELATED_GAP)
            .child(
                stat(t, "GPS", time.gps)
                    .key("position-gps")
                    .min_w(gps_width),
            )
            .child(
                stat(t, "UTC", time.utc)
                    .help(time.help)
                    .key("position-utc")
                    .min_w(TIME_WIDTH),
            ),
    )
}

fn stats_card(count: usize, stats: Option<&ErrorStats>, t: Theme) -> El {
    let card =
        card("position-stats").child(heading(t, Icon::Overview, "Run statistics", "ALL FIXES"));
    let Some(stats) = stats else {
        return card.child(stat(t, "FIXES", count.to_string()));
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
    let card = card("position-residuals").child(heading(
        t,
        Icon::Signal,
        "Pseudorange residuals",
        "AT CURSOR · m",
    ));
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
    // All bars share the same zero and scale, including rows marked as excluded.
    let values: Vec<_> = residuals
        .iter()
        .map(|residual| {
            format!(
                "{:+.1} m · {:+.1}σ{}",
                residual.residual_m,
                residual.standardized,
                if residual.excluded { " ✕" } else { "" }
            )
        })
        .collect();
    let width = values
        .iter()
        .map(|v| v.chars().count())
        .max()
        .unwrap_or_default() as f32
        * 7.5;
    let mut list = col().key("position-residual-list").gap(4.0);
    for (residual, value) in residuals.into_iter().zip(values) {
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
                .gap(8.0)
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
                .child(
                    label(value, MONO, focus.text(prn, t.ink, t))
                        .w(width.max(128.))
                        .align(Align::End),
                ),
        );
    }
    card.child(list)
        .child(label("±1σ · ✕ RAIM", CAPTION, t.quiet))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Page;
    use crate::i18n;
    use crate::preferences::{Language, Scheme};
    use rune::{Env, Runtime};

    #[test]
    fn cursor_times_wrap_as_complete_readings_at_the_two_column_breakpoint() {
        for language in [Language::English, Language::Chinese] {
            for (width, wrapped) in [(1268., false), (1269., true), (1368., true), (1568., false)] {
                let mut state = State {
                    width,
                    ..State::default()
                };
                state.show_example();
                state.page = Page::Position;
                state.ui.language = language;
                let mut rt = Runtime::new(
                    state,
                    crate::workbench::view,
                    (width, 1100.),
                    Env::default(),
                );
                rt.frame(0.3);
                rt.settle_all();
                rt.frame(0.3);
                let elements = rt.elements();
                let reading = |key: &str, expected: &str| {
                    let text = elements
                        .iter()
                        .find(|el| {
                            !el.exiting
                                && el.path.contains(key)
                                && el.text.as_deref() == Some(expected)
                        })
                        .unwrap();
                    let [w, h] = text.text_size.unwrap();
                    assert!(
                        w <= text.visible[2] + 0.5 && h <= text.visible[3] + 0.5 && !text.text_cut,
                        "{language:?} {width}: {expected} needs {w} × {h}, got {:?}",
                        text.visible
                    );
                    text.rect
                };
                let gps = reading("position-gps/", "wk 2447 172804.000 s");
                let utc = reading("position-utc/", "2026-11-30 23:59:46.000");
                if wrapped {
                    assert_eq!(gps[0], utc[0]);
                    assert!(gps[1] + gps[3] <= utc[1]);
                } else {
                    assert_eq!(gps[1], utc[1]);
                    assert!(gps[0] + gps[2] + RELATED_GAP <= utc[0] + 0.5);
                }
            }
        }
    }

    #[test]
    fn positioning_keeps_residual_bars_in_the_first_screen_with_docks_open() {
        for (size, language, scheme, docked) in [
            ((1568.0, 900.0), Language::Chinese, Scheme::Light, true),
            ((1568.0, 900.0), Language::English, Scheme::Dark, false),
            ((540.0, 520.0), Language::Chinese, Scheme::Dark, true),
        ] {
            let mut state = State {
                width: size.0,
                ..State::default()
            };
            state.show_example();
            state.page = Page::Position;
            state.ui.language = language;
            state.ui.scheme = scheme;
            state.runs_open = docked;
            state.configuration_open = docked;
            let cursor = state.cursor();
            state.run.as_mut().unwrap().epochs[cursor]
                .telemetry
                .simulated = false;
            let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
            rt.frame(0.4);
            rt.settle_all();
            rt.frame(0.3);
            let elements = rt.elements();
            let node = |key: &str| {
                elements
                    .iter()
                    .find(|el| !el.exiting && el.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("missing {key}"))
            };
            let residuals = node("position-residual-list");
            let readout = node("position-cursor");
            let scatter = node("position-scatter");
            let bars = elements.iter().filter(|el| {
                !el.exiting
                    && el
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with("residual-bar-g"))
            });
            assert!(residuals.rect[1] > node("position-stats").rect[1]);
            let excluded = elements
                .iter()
                .find(|e| {
                    e.path.starts_with(&residuals.path)
                        && e.text.as_deref().is_some_and(|s| s.ends_with('✕'))
                })
                .unwrap();
            assert!(excluded.text_size.unwrap()[0] <= excluded.rect[2] + 0.5);
            assert!(
                (excluded.rect[0] + excluded.rect[2] - residuals.rect[0] - residuals.rect[2]).abs()
                    < 0.5
            );
            if size.0 > 540.0 {
                let bottom = node("timeline-panel").rect[1];
                assert!(residuals.rect[0] + residuals.rect[2] <= readout.rect[0]);
                assert!(scatter.visible[3] + 0.5 >= scatter.rect[3]);
                assert!(
                    bars.filter(
                        |el| el.rect[1] + el.rect[3] <= bottom && el.visible[3] + 0.5 >= el.rect[3]
                    )
                    .count()
                        >= 3
                );
            } else {
                assert!(residuals.rect[0] + residuals.rect[2] <= size.0);
                assert!(scatter.rect[1] >= residuals.rect[1] + residuals.rect[3]);
            }
            assert!(node("position-fix-age").visible[3] > 0.0);
            assert!(node("position-fix-source").visible[3] > 0.0);
        }
    }

    #[test]
    fn position_and_compare_show_one_localized_chart_title_in_each_view() {
        for language in [Language::English, Language::Chinese] {
            for (page, id, section, plot, title, units) in [
                (
                    Page::Position,
                    Id::Position,
                    "position-series",
                    "position-enu",
                    "Error over time",
                    "ENU · m",
                ),
                (
                    Page::Compare,
                    Id::Compare,
                    "compare-series",
                    "compare-differences",
                    "Difference over time",
                    "HORIZONTAL · m",
                ),
            ] {
                let mut state = State {
                    width: 1568.0,
                    ..State::default()
                };
                state.show_example();
                state.page = page;
                state.ui.language = language;
                let mut rt = Runtime::new(
                    state,
                    crate::workbench::view,
                    (1568.0, 1000.0),
                    Env::default(),
                );
                let title = i18n::translated(language, title);
                let units = i18n::translated(language, units);
                let toolbar = format!("{plot}-toolbar");
                for expanded in [false, true] {
                    rt.update(|s, _| s.diagnostics.charts.expanded = expanded.then_some(id));
                    rt.frame(0.3);
                    rt.settle_all();
                    rt.frame(0.3);
                    let elements = rt.elements();
                    let mut chart = elements.iter().filter(|element| {
                        !element.exiting
                            && element.path.split('/').any(|part| part == section)
                            && element.path.contains("diagnostic-chart-expanded") == expanded
                    });
                    let titled: Vec<_> = chart
                        .clone()
                        .filter(|element| element.text.as_deref() == Some(title.as_str()))
                        .collect();
                    assert_eq!(titled.len(), 1, "{id:?} {language:?} expanded={expanded}");
                    let heading = titled[0];
                    assert_eq!(heading.role, "heading");
                    assert!(titled[0].visible[3] + 0.5 >= titled[0].rect[3]);
                    let detail = chart
                        .clone()
                        .find(|element| element.text.as_deref() == Some(units.as_str()))
                        .unwrap();
                    assert!(detail.rect[0] >= heading.rect[0] + heading.rect[2]);
                    assert!(
                        (detail.rect[1] + detail.rect[3] / 2.
                            - heading.rect[1]
                            - heading.rect[3] / 2.)
                            .abs()
                            <= 0.5
                    );
                    let bar = chart
                        .clone()
                        .find(|element| element.key.as_deref() == Some(toolbar.as_str()))
                        .unwrap();
                    if page == Page::Position {
                        assert!(heading.rect[1] + heading.rect[3] <= bar.rect[1]);
                    } else {
                        assert!(heading.path.contains(&toolbar));
                    }
                    let control = format!("{plot}-mark-a");
                    assert!(chart.any(|element| element.path.contains(&toolbar)
                        && element.key.as_deref() == Some(control.as_str())));
                }
            }
        }
    }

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

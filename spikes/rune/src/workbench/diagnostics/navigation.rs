//! Navigation page: bit sync, subframes, ephemeris and the time they provide.
use super::data::{Timebase, subframe_arrivals};
use super::widgets::{
    Action, Column, Table, TableRow, card, cell, event_log, heading, missing, prn_chips,
    scrubbable, signal_color, stat, table,
};
use crate::State;
use crate::telemetry::{NavDiag, Telemetry};
use crate::workbench::{CAPTION, MONO, PLOT_PAD, Theme, grid, label, scale_x};
use rune::{El, Shape, canvas_with, col, row};

pub(super) fn view(state: &State, t: Theme, stacked: bool) -> El {
    let Some(run) = state.display_run() else {
        return card(t, "navigation-empty")
            .child(heading(t, "Navigation", "NO DATA"))
            .child(missing(t, "Open a recording or run the example"));
    };
    let base = Timebase::of(run, state.shown_settings());
    let cursor = state.cursor();
    let epoch = run.epochs.get(cursor);
    let telemetry = epoch.map(|epoch| &epoch.telemetry);

    let global = global_card(telemetry, t);
    let rows = rows(state, telemetry, t);
    let columns = [
        Column::left("PRN", 38.0),
        Column::left("STATUS", 118.0),
        Column::right("SYNC ms", 58.0),
        Column::right("SF #", 40.0),
        Column::right("LAST SF", 54.0),
        Column::right("TOW s", 70.0),
        Column::right("AGE s", 54.0),
        Column::right("IODE", 44.0),
        Column::right("TOE s", 64.0),
        Column::left("HEALTH", 70.0),
    ];
    let status = card(t, "navigation-channels")
        .child(heading(t, "Navigation message", "AT CURSOR"))
        .child(table(
            t,
            Table {
                key: "navigation-table",
                caption: "Navigation decoding per satellite",
                columns: &columns,
                rows,
                max_height: 260.0,
                empty: "No channel is tracking at this cursor, so nothing is being decoded",
                sorted: None,
            },
        ))
        .child(label(
            "Bit sync starts after about two seconds of tracking. Each subframe lasts 6 s, and the ephemeris needs subframes 1–3, so a first complete set takes at least 18 s of lock.",
            MONO,
            t.quiet,
        ).wrap());

    let with_symbols: Vec<u8> = telemetry
        .into_iter()
        .flat_map(|telemetry| &telemetry.nav)
        .filter(|nav| !nav.symbols.is_empty())
        .map(|nav| nav.prn)
        .collect();
    let selected = state
        .focus_prn
        .filter(|prn| with_symbols.contains(prn))
        .or_else(|| with_symbols.first().copied());
    let symbols = symbols_card(state, t, selected, telemetry, &with_symbols);

    let arrivals = subframe_arrivals(run, base);
    let timeline = timeline_card(
        state,
        t,
        &arrivals,
        epoch.map(|epoch| base.x(epoch)),
        base.duration_ms,
    );
    let events = event_log(state, t, "navigation-events", &["NAV"]);
    if stacked {
        col()
            .gap(8.0)
            .child(global)
            .child(status)
            .child(symbols)
            .child(timeline)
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
                            .child(status)
                            .child(timeline),
                    )
                    .child(
                        col()
                            .gap(8.0)
                            .min_w(250.0)
                            .grow(1.0)
                            .child(global)
                            .child(symbols),
                    ),
            )
            .child(events)
    }
}

/// One-line description of how far navigation decoding has progressed.
pub(super) fn nav_status(tracking: bool, nav: Option<&NavDiag>) -> &'static str {
    match nav {
        None if tracking => "Awaiting bit sync",
        None => "Not tracking",
        Some(nav) if nav.ephemeris.is_some() => "Ephemeris decoded",
        Some(nav) if nav.subframes > 0 => "Decoding subframes",
        Some(nav) if nav.bit_sync.is_some() => "Bit synchronised",
        Some(_) => "Awaiting bit sync",
    }
}

fn rows(state: &State, telemetry: Option<&Telemetry>, t: Theme) -> Vec<TableRow> {
    let Some(telemetry) = telemetry else {
        return Vec::new();
    };
    let mut prns: Vec<u8> = telemetry
        .satellites
        .iter()
        .filter(|sat| sat.cn0.is_some())
        .map(|sat| sat.prn)
        .chain(telemetry.nav.iter().map(|nav| nav.prn))
        .collect();
    prns.sort_unstable();
    prns.dedup();
    prns.into_iter()
        .map(|prn| {
            let nav = telemetry.nav.iter().find(|nav| nav.prn == prn);
            let tracking = telemetry
                .satellites
                .iter()
                .any(|sat| sat.prn == prn && sat.cn0.is_some());
            let status = nav_status(tracking, nav);
            let ephemeris = nav.and_then(|nav| nav.ephemeris.as_ref());
            TableRow {
                key: format!("nav-g{prn:02}"),
                cells: vec![
                    cell(format!("G{prn:02}")),
                    cell(status).ink(match status {
                        "Ephemeris decoded" => t.cyan,
                        "Not tracking" | "Awaiting bit sync" => t.quiet,
                        _ => t.ink,
                    }),
                    cell(
                        nav.and_then(|nav| nav.bit_sync)
                            .map_or("—".into(), |sync| sync.to_string()),
                    ),
                    cell(nav.map_or("—".into(), |nav| nav.subframes.to_string())),
                    cell(
                        nav.and_then(|nav| nav.last_subframe)
                            .map_or("—".into(), |id| id.to_string()),
                    ),
                    cell(
                        nav.and_then(|nav| nav.tow_sow)
                            .map_or("—".into(), |tow| format!("{tow:.0}")),
                    ),
                    cell(nav.and_then(|nav| nav.age_ms).map_or("—".into(), |age| {
                        format!("{:.1}", f64::from(age) / 1_000.0)
                    })),
                    cell(ephemeris.map_or("—".into(), |eph| eph.iode.to_string())),
                    cell(ephemeris.map_or("—".into(), |eph| format!("{:.0}", eph.toe))),
                    match ephemeris {
                        Some(eph) if eph.health == 0 => cell("OK").ink(t.cyan),
                        Some(eph) => cell(format!("0x{:02X}", eph.health)).ink(t.danger),
                        None => cell("—"),
                    },
                ],
                action: Action::Toggle(prn),
                selected: state.focus_prn == Some(prn),
            }
        })
        .collect()
}

fn global_card(telemetry: Option<&Telemetry>, t: Theme) -> El {
    let card = card(t, "navigation-global").child(heading(t, "Decoded parameters", "AT CURSOR"));
    let Some(telemetry) = telemetry else {
        return card.child(missing(t, "Open a recording or run the example"));
    };
    let Some(global) = &telemetry.nav_global else {
        return card.child(missing(
            t,
            "This run was saved before navigation diagnostics were recorded",
        ));
    };
    let position = telemetry.position.as_ref();
    let clock = match position {
        Some(fix) => {
            let week = fix.gps_week.map_or("—".into(), |week| week.to_string());
            let sow = fix.gps_time.map_or("—".into(), |sow| format!("{sow:.3} s"));
            format!("Week {week} · {sow}")
        }
        None => "Needs a position fix".into(),
    };
    card.child(
        row()
            .gap(8.0)
            .child(stat(t, "EPHEMERIDES", global.ephemerides.to_string()))
            .child(stat(
                t,
                "IONOSPHERE",
                if global.ionosphere {
                    "Klobuchar valid"
                } else {
                    "Not decoded"
                },
            )),
    )
    .child(stat(
        t,
        "IONO SOURCE",
        global
            .ionosphere_source
            .clone()
            .unwrap_or_else(|| "—".into()),
    ))
    .child(stat(
        t,
        "RINEX NAV",
        global.rinex_source.clone().unwrap_or_else(|| "none".into()),
    ))
    .child(stat(t, "GPS TIME", clock))
    .child(stat(
        t,
        "UTC",
        position
            .and_then(|fix| fix.utc.clone())
            .unwrap_or_else(|| "—".into()),
    ))
    .child(stat(
        t,
        "PVT AGE",
        telemetry
            .pvt_age_ms
            .map_or("no current fix".into(), |age| format!("{age} ms")),
    ))
}

fn symbols_card(
    state: &State,
    t: Theme,
    selected: Option<u8>,
    telemetry: Option<&Telemetry>,
    candidates: &[u8],
) -> El {
    let nav = selected.and_then(|prn| {
        telemetry.and_then(|telemetry| telemetry.nav.iter().find(|nav| nav.prn == prn))
    });
    let title = selected.map_or("—".into(), |prn| format!("G{prn:02}"));
    let card = card(t, "navigation-symbols").child(heading(t, "Soft symbols", title));
    let Some(nav) = nav else {
        return card.child(missing(
            t,
            "No navigation symbols yet. Symbols appear once a channel has bit synchronised.",
        ));
    };
    let symbols = nav.symbols.clone();
    let ink = signal_color(nav.prn);
    let plot = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 2, t);
        let count = symbols.len().max(1) as f32;
        let mid = height * 0.5;
        let half = height * 0.5 - PLOT_PAD;
        for (index, &value) in symbols.iter().enumerate() {
            let left = scale_x(index as f32 / count, width) + 1.0;
            let right = scale_x((index as f32 + 0.8) / count, width);
            let reach = f32::from(value) / 127.0 * half;
            shape = shape.fill(
                vec![
                    [left, mid],
                    [right, mid],
                    [right, mid - reach],
                    [left, mid - reach],
                ],
                if value >= 0 { ink } else { t.amber },
            );
        }
        shape.stroke(
            vec![[PLOT_PAD, mid], [width - PLOT_PAD, mid]],
            1.0,
            t.border,
        )
    })
    .key("symbol-plot")
    .w_full()
    .h(96.0)
    .radius(8.0);
    let sign_changes = nav
        .symbols
        .windows(2)
        .filter(|pair| (pair[0] >= 0) != (pair[1] >= 0))
        .count();
    let mean = nav
        .symbols
        .iter()
        .map(|value| f32::from(value.abs()))
        .sum::<f32>()
        / nav.symbols.len().max(1) as f32;
    card.child(prn_chips(state.focus_prn, t, "navigation-prn", candidates))
        .child(plot)
        .child(
            row()
                .gap(8.0)
                .child(stat(t, "SYMBOLS", nav.symbols.len().to_string()))
                .child(stat(t, "SIGN CHANGES", sign_changes.to_string()))
                .child(stat(t, "MEAN LEVEL", format!("{:.0} %", mean / 127.0 * 100.0))),
        )
        .child(label(
            "Each bar is one 20 ms symbol, newest on the right, scaled to the strongest symbol shown. Sign flips are data bit transitions.",
            MONO,
            t.quiet,
        ).wrap())
}

fn timeline_card(
    state: &State,
    t: Theme,
    arrivals: &std::collections::BTreeMap<u8, Vec<(f32, u8)>>,
    cursor_x: Option<f32>,
    duration_ms: usize,
) -> El {
    let card =
        card(t, "navigation-timeline").child(heading(t, "Subframe arrivals", "DRAG TO SCRUB"));
    if arrivals.is_empty() {
        return card.child(missing(
            t,
            "No subframe has been decoded in this run. A subframe takes 6 s; short recordings may end before one completes.",
        ));
    }
    let mut lanes = col().gap(3.0);
    for (&prn, ticks) in arrivals.iter().take(16) {
        let ticks = ticks.clone();
        let ink = signal_color(prn);
        let focused = state.focus_prn == Some(prn);
        let lane = canvas_with(move |[width, height], _| {
            let mut shape = Shape::new().stroke(
                vec![[PLOT_PAD, height * 0.5], [width - PLOT_PAD, height * 0.5]],
                1.0,
                t.grid,
            );
            for &(x, id) in &ticks {
                let x = scale_x(x, width);
                let reach = 3.0 + f32::from(id) * 1.6;
                shape = shape.stroke(
                    vec![[x, height * 0.5 - reach], [x, height * 0.5 + reach]],
                    2.0,
                    ink,
                );
            }
            if let Some(fraction) = cursor_x {
                let x = scale_x(fraction, width);
                shape = shape.stroke(vec![[x, 0.0], [x, height]], 1.4, t.amber);
            }
            shape
        })
        .key(format!("subframe-lane-g{prn:02}"))
        .h(20.0)
        .grow(1.0)
        .min_w(0.0);
        lanes = lanes.child(
            row()
                .center_y()
                .gap(6.0)
                .child(
                    label(
                        format!("G{prn:02}"),
                        MONO,
                        if focused { t.amber } else { ink },
                    )
                    .w(32.0),
                )
                .child(scrubbable(lane, duration_ms)),
        );
    }
    card.child(lanes).child(label(
        "Tick height grows with subframe number (1–5). Amber line is the cursor.",
        CAPTION,
        t.quiet,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::EphemerisInfo;

    fn nav(subframes: u32, bit_sync: Option<u16>, ephemeris: bool) -> NavDiag {
        NavDiag {
            prn: 3,
            subframes,
            last_subframe: None,
            tow_sow: None,
            age_ms: None,
            bit_sync,
            ephemeris: ephemeris.then_some(EphemerisInfo {
                iode: 1,
                iodc: 1,
                toe: 0.0,
                week: 0,
                health: 0,
                accuracy: 0,
            }),
            symbols: Vec::new(),
        }
    }

    #[test]
    fn status_reports_how_far_decoding_has_progressed() {
        assert_eq!(nav_status(false, None), "Not tracking");
        assert_eq!(nav_status(true, None), "Awaiting bit sync");
        assert_eq!(
            nav_status(true, Some(&nav(0, None, false))),
            "Awaiting bit sync"
        );
        assert_eq!(
            nav_status(true, Some(&nav(0, Some(4), false))),
            "Bit synchronised"
        );
        assert_eq!(
            nav_status(true, Some(&nav(2, Some(4), false))),
            "Decoding subframes"
        );
        assert_eq!(
            nav_status(true, Some(&nav(3, Some(4), true))),
            "Ephemeris decoded"
        );
    }
}

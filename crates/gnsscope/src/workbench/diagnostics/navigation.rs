//! Navigation page: bit sync, subframes, ephemeris and the time they provide.
use super::data::{Timebase, subframe_arrivals};
use super::section_rule;
use super::widgets::{
    Action, Column, Table, TableRow, card, cell, event_log, heading, missing, prn_chips,
    scrubbable, stat, table,
};
#[cfg(test)]
use crate::State;
use crate::i18n;
use crate::telemetry::{NavDiag, Telemetry};
use crate::workbench::{
    CONTROL_RADIUS, GROUP_GAP, ITEM_GAP, Icon, MONO, NAV_DETAIL, PANEL_INSET, PLOT_PAD,
    RELATED_GAP, SatelliteFocus, TITLE, Theme, grid, icon_button, label, locked, scale_x,
};
use rune::{El, Shape, canvas_with, col, el, row};
use std::collections::BTreeMap;

const COLUMN_RULE: f32 = 1.0;

pub(super) fn view(state: &crate::workspace::Analysis<'_>, t: Theme, stacked: bool) -> El {
    let Some(run) = state.display_run() else {
        return card(t, "navigation-empty")
            .child(heading(t, "Navigation", "NO DATA"))
            .child(missing(t, "Open a recording or run the example"));
    };
    let base = Timebase::of(run, state.shown_settings());
    let cursor = state.cursor();
    let epoch = run.epochs.get(cursor);
    let telemetry = epoch.map(|epoch| &epoch.telemetry);
    let channels = current_channels(telemetry);

    let global = global_card(telemetry, t);
    let rows = rows(state.focus_prn, &channels, t);
    let columns = [
        Column::left("PRN", 38.0),
        Column::left("STATUS", 136.0),
        Column::right("SYNC ms", 58.0),
        Column::right("SF #", 40.0),
        Column::right("LAST SF", 54.0),
        Column::right("TOW s", 70.0),
        Column::right("AGE s", 54.0),
        Column::right("IODE", 44.0),
        Column::right("TOE s", 64.0),
        Column::right("HEALTH", 70.0),
    ];
    // Allow for the table's gutters and a little room beyond the minimum columns.
    let min_status_width =
        super::widgets::table_width(&columns) + 2.0 * (RELATED_GAP + PANEL_INSET) + GROUP_GAP;
    let side_width = (t.content_width * 0.32).clamp(304.0, 420.0);
    let status_width = t.content_width - COLUMN_RULE - side_width;
    let stacked = stacked || status_width < min_status_width;
    let table_theme = Theme {
        content_width: if stacked {
            t.content_width
        } else {
            status_width
        },
        ..t
    };
    let status = card(t, "navigation-channels")
        .child(
            row()
                .key("navigation-channels-heading")
                .center_y()
                .justify_between()
                .flex_wrap()
                .gap(RELATED_GAP)
                .child(label("Navigation message", TITLE, t.ink))
                .child(
                    row()
                        .center_y()
                        .gap(ITEM_GAP)
                        .child(
                            label(format!("{} locked", channels.len()), MONO, t.muted)
                                .key("navigation-lock-summary"),
                        )
                        .child(
                            icon_button(t, "navigation-message-info", "Navigation decoding help", Icon::Info, false, false)
                                .radius(CONTROL_RADIUS)
                                .role("img")
                                .help(i18n::tr("Bit sync starts after about two seconds of tracking. Each subframe lasts 6 s, and the ephemeris needs subframes 1–3, so a first complete set takes at least 18 s of lock.")),
                        ),
                ),
        )
        .child(table(
            table_theme,
            Table {
                key: "navigation-table",
                caption: "Navigation decoding per satellite",
                columns: &columns,
                rows,
                max_height: 260.0,
                empty: locked::NO_LOCK_AT_CURSOR,
                sorted: None,
            },
        ));

    let symbols = symbols_card(state.side, state.focus_prn, t, &channels);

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
            .child(status)
            .child(section_rule(t))
            .child(global)
            .child(section_rule(t))
            .child(symbols)
            .child(section_rule(t))
            .child(timeline)
            .child(section_rule(t))
            .child(events)
    } else {
        col()
            .child(
                row()
                    .child(
                        col()
                            .min_w(0.0)
                            .grow(1.0)
                            .child(status)
                            .child(section_rule(t))
                            .child(timeline),
                    )
                    .child(el().w(COLUMN_RULE).fill(t.grid))
                    .child(
                        col()
                            .w(side_width)
                            .min_w(side_width)
                            .child(global)
                            .child(section_rule(t))
                            .child(symbols),
                    ),
            )
            .child(section_rule(t))
            .child(events)
    }
}

/// One-line description of how far navigation decoding has progressed.
fn nav_status(nav: Option<&NavDiag>) -> &'static str {
    match nav {
        Some(nav) if nav.ephemeris.is_some() => "Ephemeris decoded",
        Some(nav) if nav.subframes > 0 => "Decoding subframes",
        Some(nav) if nav.bit_sync.is_some() => "Bit synchronised",
        _ => "Awaiting bit sync",
    }
}

fn current_channels(telemetry: Option<&Telemetry>) -> BTreeMap<u8, Option<&NavDiag>> {
    let Some(telemetry) = telemetry else {
        return BTreeMap::new();
    };
    locked::satellites(&telemetry.satellites)
        .map(|sat| (sat.prn, telemetry.nav.iter().find(|nav| nav.prn == sat.prn)))
        .collect()
}

fn rows(
    focus_prn: Option<u8>,
    channels: &BTreeMap<u8, Option<&NavDiag>>,
    t: Theme,
) -> Vec<TableRow> {
    channels
        .iter()
        .map(|(&prn, &nav)| {
            let status = nav_status(nav);
            let ephemeris = nav.and_then(|nav| nav.ephemeris.as_ref());
            TableRow {
                key: format!("nav-g{prn:02}"),
                cells: vec![
                    cell(format!("G{prn:02}")),
                    cell(status).ink(match status {
                        "Ephemeris decoded" => t.cyan,
                        "Awaiting bit sync" => t.quiet,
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
                selected: focus_prn == Some(prn),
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
    let parameter = |key, name, value: String| {
        row()
            .gap(RELATED_GAP)
            .child(label(name, NAV_DETAIL, t.quiet).w(116.0).wrap())
            .child(
                label(value, MONO, t.ink)
                    .key(key)
                    .min_w(0.0)
                    .grow(1.0)
                    .wrap(),
            )
    };
    card.child(
        col()
            .gap(ITEM_GAP)
            .child(parameter(
                "navigation-ephemerides",
                "EPHEMERIDES",
                global.ephemerides.to_string(),
            ))
            .child(parameter(
                "navigation-ionosphere",
                "IONOSPHERE",
                if global.ionosphere {
                    "Klobuchar valid"
                } else {
                    "Not decoded"
                }
                .into(),
            ))
            .child(parameter(
                "navigation-iono-source",
                "IONO SOURCE",
                global
                    .ionosphere_source
                    .clone()
                    .unwrap_or_else(|| "—".into()),
            ))
            .child(parameter(
                "navigation-rinex-source",
                "RINEX NAV",
                global.rinex_source.clone().unwrap_or_else(|| "none".into()),
            )),
    )
    .child(section_rule(t))
    .child(
        col()
            .gap(ITEM_GAP)
            .child(parameter("navigation-gps-time", "GPS TIME", clock))
            .child(parameter(
                "navigation-utc",
                "UTC",
                position
                    .and_then(|fix| fix.utc.clone())
                    .unwrap_or_else(|| "—".into()),
            ))
            .child(parameter(
                "navigation-pvt-age",
                "PVT AGE",
                telemetry
                    .pvt_age_ms
                    .map_or("no current fix".into(), |age| format!("{age} ms")),
            )),
    )
}

fn soft_symbols<'a>(
    channels: &BTreeMap<u8, Option<&'a NavDiag>>,
    focus_prn: Option<u8>,
) -> (Vec<u8>, Option<&'a NavDiag>) {
    let candidates: Vec<u8> = channels
        .iter()
        .filter_map(|(&prn, nav)| nav.filter(|nav| !nav.symbols.is_empty()).map(|_| prn))
        .collect();
    let nav = focus_prn
        .filter(|prn| candidates.contains(prn))
        .or_else(|| candidates.first().copied())
        .and_then(|prn| channels[&prn]);
    (candidates, nav)
}

fn symbols_card(
    side: crate::workspace::Side,
    focus_prn: Option<u8>,
    t: Theme,
    channels: &BTreeMap<u8, Option<&NavDiag>>,
) -> El {
    let (candidates, nav) = soft_symbols(channels, focus_prn);
    let title = nav.map_or("—".into(), |nav| format!("G{:02}", nav.prn));
    let card = card(t, "navigation-symbols").child(heading(t, "Soft symbols", title));
    let Some(nav) = nav else {
        return card.child(missing(
            t,
            "No navigation symbols yet. Symbols appear once a channel has bit synchronised.",
        ));
    };
    let symbols = nav.symbols.clone();
    let ink = crate::workbench::satellite_color(nav.prn, t);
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
    .fill(t.field);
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
    card.child(prn_chips(side, focus_prn, t, "navigation-prn", &candidates, |_| t.amber))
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
            NAV_DETAIL,
            t.quiet,
        ).wrap())
}

fn timeline_card(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    arrivals: &BTreeMap<u8, Vec<(f32, u8)>>,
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
    let mut lanes = col().gap(ITEM_GAP);
    let focus = SatelliteFocus::among(
        state.focus_prn,
        arrivals
            .iter()
            .take(16)
            .filter(|(_, ticks)| !ticks.is_empty())
            .map(|(&prn, _)| prn),
    );
    for (&prn, ticks) in arrivals.iter().take(16) {
        let ticks = ticks.clone();
        let base = crate::workbench::satellite_color(prn, t);
        let ink = focus.ink(prn, base, t);
        let focused = focus.selected(prn);
        let tick_width = if focused {
            2.7
        } else if focus.muted(prn) {
            1.2
        } else {
            2.0
        };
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
                    tick_width,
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
                .gap(RELATED_GAP)
                .child(
                    label(
                        format!("G{prn:02}"),
                        MONO,
                        if focused {
                            t.amber
                        } else {
                            focus.text(prn, base, t)
                        },
                    )
                    .w(32.0),
                )
                .child(scrubbable(lane, duration_ms)),
        );
    }
    card.child(lanes).child(
        label(
            "Tick height grows with subframe number (1–5). Amber line is the cursor.",
            NAV_DETAIL,
            t.quiet,
        )
        .wrap(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Language;
    use crate::telemetry::{Channel, EphemerisInfo, Satellite};
    use rune::{Env, Runtime, runtime::ElementInfo};

    #[test]
    fn navigation_table_fits_its_viewport_at_workbench_sizes() {
        for language in [Language::English, Language::Chinese] {
            for (size, focus, stacked) in [
                ((1568.0, 960.0), false, false),
                ((1568.0, 960.0), true, false),
                ((1280.0, 900.0), false, true),
                ((540.0, 520.0), false, true),
            ] {
                let mut state = State {
                    width: size.0,
                    ..State::default()
                };
                state.ui.language = language;
                state.show_example();
                state.page = crate::Page::Navigation;
                if focus {
                    state.toggle_focus_layout();
                }
                let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
                rt.frame(0.2);
                let elements = rt.elements();
                let by_key = |key| {
                    elements
                        .iter()
                        .find(|element| element.key.as_deref() == Some(key))
                        .unwrap()
                };
                let context = (language, size, focus);
                let assert_text_visible = |element: &ElementInfo| {
                    let [text_width, text_height] = element.text_size.unwrap();
                    assert!(
                        (element.rect[0] - element.visible[0]).abs() <= 0.5
                            && element.visible[2] + 0.5 >= text_width
                            && element.visible[3] + 0.5 >= text_height,
                        "{context:?}: {:?} clipped to {:?}",
                        element.text,
                        element.visible
                    );
                };

                let viewport = by_key("navigation-table-scroll");
                let table = by_key("navigation-table");
                let nav_row = by_key("nav-g03");
                let row_prefix = format!("{}/", nav_row.path);
                let tow = elements
                    .iter()
                    .find(|element| {
                        element.path.starts_with(&row_prefix)
                            && element.text.as_deref() == Some("172800")
                    })
                    .unwrap();
                assert_text_visible(tow);
                let status = elements
                    .iter()
                    .find(|element| {
                        element.path.starts_with(&row_prefix)
                            && element.text.as_deref()
                                == Some(language.choose("Decoding subframes", "正在解码子帧"))
                    })
                    .unwrap();
                assert_text_visible(status);

                if size.0 > 540.0 {
                    assert!(table.rect[2] <= viewport.rect[2] + 0.5, "{context:?}");
                    let header = elements
                        .iter()
                        .find(|element| {
                            element.role == "row"
                                && element.path.starts_with(&table.path)
                                && element.key.is_none()
                        })
                        .unwrap();
                    let prefix = format!("{}/", header.path);
                    let cells = elements.iter().filter(|element| {
                        element.text.is_some() && element.path.starts_with(&prefix)
                    });
                    assert_eq!(cells.clone().count(), 10, "{context:?}");
                    for cell in cells {
                        assert_text_visible(cell);
                    }
                } else {
                    assert!(viewport.scroll_axes[0] && table.rect[2] > viewport.rect[2]);
                }

                let status = by_key("navigation-channels").rect;
                let parameters = by_key("navigation-global").rect;
                let gps = by_key("navigation-gps-time").rect;
                let utc = by_key("navigation-utc").rect;
                let age = by_key("navigation-pvt-age").rect;
                for parameter in [gps, utc, age] {
                    assert!(parameter[0] + parameter[2] <= parameters[0] + parameters[2] + 0.5);
                }
                assert!(gps[1] < utc[1] && utc[1] < age[1], "{context:?}");
                let symbols = by_key("symbol-plot").rect;
                assert!(symbols[2] >= 280.0, "{context:?}");
                if stacked {
                    assert!(symbols[1] >= status[1] + status[3], "{context:?}");
                } else {
                    assert!(symbols[0] >= status[0] + status[2], "{context:?}");
                }
            }
        }
    }

    fn satellite(prn: u8, channel: Channel, cn0: Option<f64>) -> Satellite {
        Satellite {
            prn,
            channel,
            cn0,
            doppler: None,
            pseudorange: None,
            angles: None,
        }
    }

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
        assert_eq!(nav_status(None), "Awaiting bit sync");
        assert_eq!(nav_status(Some(&nav(0, None, false))), "Awaiting bit sync");
        assert_eq!(
            nav_status(Some(&nav(0, Some(4), false))),
            "Bit synchronised"
        );
        assert_eq!(
            nav_status(Some(&nav(2, Some(4), false))),
            "Decoding subframes"
        );
        assert_eq!(
            nav_status(Some(&nav(3, Some(4), true))),
            "Ephemeris decoded"
        );
    }

    #[test]
    fn cursor_rows_require_confirmed_lock_and_are_sorted_and_unique() {
        let telemetry = Telemetry {
            satellites: vec![
                satellite(10, Channel::Healthy, Some(39.0)),
                satellite(1, Channel::Searching, Some(38.0)),
                satellite(2, Channel::Acquiring, Some(38.0)),
                satellite(4, Channel::Tracking, Some(38.0)),
                satellite(5, Channel::Suspect, Some(38.0)),
                satellite(23, Channel::Lost, Some(38.0)),
                satellite(24, Channel::Reacquiring, Some(38.0)),
                satellite(3, Channel::Healthy, None),
                satellite(10, Channel::Healthy, None),
            ],
            nav: vec![
                NavDiag {
                    prn: 23,
                    ..nav(3, Some(4), true)
                },
                NavDiag {
                    prn: 10,
                    ..nav(0, Some(7), false)
                },
            ],
            ..Telemetry::default()
        };
        let t = crate::workbench::theme(crate::preferences::Preferences::default(), true);
        let rows = rows(Some(10), &current_channels(Some(&telemetry)), t);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].cells[0].text, "G03");
        assert_eq!(rows[0].cells[1].text, "Awaiting bit sync");
        assert!(!rows[0].selected);
        assert_eq!(rows[1].cells[0].text, "G10");
        assert_eq!(rows[1].cells[1].text, "Bit synchronised");
        assert_eq!(rows[1].cells[2].text, "7");
        assert_eq!(rows[1].action, Action::Toggle(10));
        assert!(rows[1].selected);
    }

    #[test]
    fn no_lock_excludes_cached_navigation_diagnostics() {
        let telemetry = Telemetry {
            satellites: vec![satellite(23, Channel::Tracking, Some(42.0))],
            nav: vec![
                nav(0, None, true),
                NavDiag {
                    prn: 5,
                    ..nav(0, Some(4), false)
                },
                NavDiag {
                    prn: 24,
                    symbols: vec![100],
                    ..nav(0, None, false)
                },
            ],
            ..Telemetry::default()
        };
        let t = crate::workbench::theme(crate::preferences::Preferences::default(), true);
        for telemetry in [None, Some(&telemetry)] {
            let channels = current_channels(telemetry);
            assert!(rows(Some(24), &channels, t).is_empty());
            let (candidates, selected) = soft_symbols(&channels, Some(24));
            assert!(candidates.is_empty());
            assert!(selected.is_none());
        }
    }

    #[test]
    fn soft_symbols_follow_cursor_lock_and_keep_satellite_focus() {
        let mut telemetry = Telemetry {
            satellites: vec![
                satellite(10, Channel::Healthy, None),
                satellite(3, Channel::Healthy, None),
                satellite(16, Channel::Healthy, None),
            ],
            nav: vec![
                NavDiag {
                    prn: 10,
                    symbols: vec![10, -20],
                    ..nav(0, Some(4), false)
                },
                NavDiag {
                    symbols: vec![30],
                    ..nav(0, Some(4), false)
                },
                NavDiag {
                    prn: 16,
                    ..nav(0, Some(4), false)
                },
            ],
            ..Telemetry::default()
        };
        let focus_prn = Some(10);
        let channels = current_channels(Some(&telemetry));
        let (candidates, selected) = soft_symbols(&channels, focus_prn);
        assert_eq!(candidates, [3, 10]);
        assert_eq!(selected.unwrap().symbols, [10, -20]);
        let (_, selected) = soft_symbols(&channels, Some(16));
        assert_eq!(selected.unwrap().prn, 3);

        telemetry.satellites[0].channel = Channel::Lost;
        let channels = current_channels(Some(&telemetry));
        assert!(!channels.contains_key(&10));
        let (candidates, selected) = soft_symbols(&channels, focus_prn);
        assert_eq!(candidates, [3]);
        assert_eq!(selected.unwrap().symbols, [30]);

        telemetry.satellites[0].channel = Channel::Healthy;
        telemetry.nav.retain(|nav| nav.prn != 10);
        let channels = current_channels(Some(&telemetry));
        assert!(matches!(channels.get(&10), Some(None)));
        let (candidates, selected) = soft_symbols(&channels, focus_prn);
        assert_eq!(candidates, [3]);
        assert_eq!(selected.unwrap().prn, 3);

        telemetry.nav.push(NavDiag {
            prn: 10,
            symbols: vec![-40],
            ..nav(0, Some(7), false)
        });
        let channels = current_channels(Some(&telemetry));
        let (candidates, selected) = soft_symbols(&channels, focus_prn);
        assert_eq!(candidates, [3, 10]);
        assert_eq!(selected.unwrap().symbols, [-40]);
    }
}

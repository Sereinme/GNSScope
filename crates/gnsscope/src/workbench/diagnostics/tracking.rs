//! Tracking page: per-satellite loop health, correlators and prompt phase.
use super::chart::{self, Chart, Id, Line, single};
use super::data::{Metric, Timebase, event_marks, in_phase_fraction, metric_history, prompt_trail};
use super::widgets::{
    Action, Column, Table, TableRow, card, cell, circle, event_ink, heading, missing, number,
    segmented, signed, split, stat, table,
};
use crate::receiver::{Epoch, Run};
use crate::telemetry::{Channel, TrackDiag};
use crate::workbench::activate_button;
use crate::workbench::{
    ITEM_GAP as CONTROL_GAP, Icon, KEY_READING, MONO, NAV_DETAIL, PANEL_INSET, PLOT_PAD, READING,
    READING_LABEL, RELATED_GAP, SECTION_RULE, Theme, badge, grid, icon_button, label, locked,
    satellite_color, scale_x, scale_y, section_pair, section_stack, section_title,
};
use rune::{El, canvas_with, col, el, row};

const TRAIL: usize = 48;
mod correlators;
pub(super) use correlators::CorrelatorCache;

// A single row of satellite controls, time axis, peak metadata and Δ ratio
// take about 290 pt. On shorter panes retain readable plots and allow scrolling.
fn plot_heights(viewport: f32, stacked: bool) -> (f32, f32) {
    let max_history = if stacked { 174. } else { 220. };
    let available = viewport - 290.;
    if available < 144. + 116. {
        return (max_history, 158.);
    }
    let peak = (available - 144.).min(158.);
    ((available - peak).min(max_history), peak)
}

pub(super) fn selected_metric_prn(
    state: &crate::workspace::Analysis<'_>,
    run: &Run,
    has_history: impl FnOnce(u8) -> bool,
) -> Option<u8> {
    state.focus_prn.filter(|&prn| has_history(prn)).or_else(|| {
        locked::satellites(&run.epochs.get(state.cursor())?.telemetry.satellites)
            .map(|sat| sat.prn)
            .min()
    })
}

pub(super) fn view(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    stacked: bool,
    expanded: Option<Id>,
) -> El {
    let Some(run) = state.display_run() else {
        return card("tracking-empty")
            .child(heading(t, Icon::Trace, "Tracking", "NO DATA"))
            .child(missing(t, "Open a recording or run the example"));
    };
    let peak_width = (t.content_width * 0.36).clamp(340., 480.);
    let left_width = t.content_width - SECTION_RULE - peak_width;
    if expanded.is_none()
        && state.diagnostics.single_tracking.active
        && let Some(prn) = state.focus_prn
    {
        let peak = profile_at(state, t, run, Some(prn), false);
        if !stacked && left_width >= 430. && state.diagnostics.loss.is_none() {
            let chart = single::view(
                state,
                Theme {
                    content_width: left_width,
                    ..t
                },
                run,
                prn,
            );
            return section_pair(t, col().w(left_width).child(chart), peak.w(peak_width));
        }
        return section_stack(t, [single::view(state, t, run, prn), peak]);
    }
    let settings = state.shown_settings();
    let base = Timebase::of(run, settings);
    let cursor = state.cursor();
    let epoch = run.epochs.get(cursor);
    let metric = state.diagnostics.metric;
    let series = metric_history(run, metric, base);
    let prns: Vec<_> = series.keys().copied().collect();
    let focus = state.focus_prn.filter(|prn| series.contains_key(prn));
    let selected = selected_metric_prn(state, run, |prn| series.contains_key(&prn));
    let raw = state.diagnostics.raw_tracking;
    let raw_toggle = icon_button(
        t,
        "tracking-raw-toggle",
        if raw {
            "Show tracked channels only"
        } else {
            "Show raw channels"
        },
        Icon::Table,
        raw,
        false,
    )
    .checked(raw);
    let raw_toggle = activate_button(raw_toggle, |state, _| {
        state.diagnostics.raw_tracking = !state.diagnostics.raw_tracking
    });
    let events = super::widgets::event_log(state, t, "tracking-events", &["TRK", "LOSS", "REACQ"]);
    let no_lock = || {
        card("tracking-empty")
            .child(
                row()
                    .center_y()
                    .justify_between()
                    .flex_wrap()
                    .gap(RELATED_GAP)
                    .child(heading(t, Icon::Trace, "Tracking", locked::NO_LOCK))
                    .child(single::toggle(state, t)),
            )
            .child(missing(
                t,
                "Inspect acquisition results or raw diagnostics for channel activity.",
            ))
    };
    if prns.is_empty() && !raw {
        return section_stack(t, [no_lock().child(raw_toggle), events]).key("tracking-sections");
    }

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
    let shadowed = expanded.is_none() && state.diagnostics.charts.expanded == Some(Id::Tracking);
    let metrics = segmented(
        t,
        if expanded.is_some() {
            "expanded"
        } else {
            state.side.key()
        },
        if shadowed {
            "tracking-inline-metric"
        } else {
            "tracking-metric"
        },
        options,
    );
    let marks = event_marks(run, &["LOSS", "REACQ", "ACQ"], |id| {
        id.is_none_or(|prn| series.contains_key(&prn) && focus.is_none_or(|focus| focus == prn))
    })
    .into_iter()
    .map(|(x, kind)| (x, event_ink(&kind, t)))
    .collect();
    let active = focus.and_then(|prn| {
        epoch?
            .telemetry
            .satellites
            .iter()
            .find(|sat| sat.prn == prn)
            .map(|sat| sat.channel)
    });
    let current_value = focus.and_then(|prn| {
        series
            .get(&prn)?
            .get(cursor)
            .copied()
            .flatten()
            .map(|point| point[1])
    });
    let decimals = metric.decimals().max(usize::from(metric == Metric::Cn0));
    let lines: Vec<_> = series
        .into_iter()
        .filter(|(_, points)| points.iter().any(Option::is_some))
        .map(|(prn, points)| Line {
            id: prn,
            name: format!("G{prn:02}"),
            ink: crate::workbench::satellite_color(prn, t),
            width: if focus == Some(prn) { 2.15 } else { 1.55 },
            points,
        })
        .collect();
    let chips = chart::tracking_legend(state, t, &prns, &lines, decimals, shadowed);
    let values = lines
        .iter()
        .flat_map(|line| line.points.iter().flatten().map(|point| point[1]));
    let range = metric.range(values);
    let history = if !lines.is_empty() {
        chart::view_with_controls(
            state,
            t,
            Chart {
                id: Id::Tracking,
                title: metric.unit(),
                unit: metric.unit(),
                lines,
                range,
                decimals,
                height: plot_heights(state.tracking_viewport_height, stacked).0,
                selected_line: selected,
                marks,
            },
            expanded == Some(Id::Tracking),
            Some(metrics),
        )
    } else {
        col()
            .gap(RELATED_GAP)
            .child(metrics)
            .child(missing(t, "No locked samples for this metric in the run"))
    };
    let count = epoch.map_or(0, |epoch| {
        locked::satellites(&epoch.telemetry.satellites).count()
    });
    let lock_ink = if count == 0 { t.amber } else { t.cyan };
    let mut readout = row().gap(RELATED_GAP).center_y().h(19.0).child(
        badge(
            t,
            lock_ink,
            label(format!("{count} locked"), NAV_DETAIL, lock_ink).key("tracking-lock-summary"),
        )
        .key("tracking-lock-badge"),
    );
    if let Some(prn) = focus {
        let status = match active {
            Some(Channel::Tracking) => "Trial",
            Some(Channel::Suspect) => "Weak tracking",
            Some(channel) => channel.label(),
            None => "NOT REPORTED",
        };
        let ink = match active {
            Some(Channel::Lost) => t.danger,
            Some(Channel::Suspect) => t.amber,
            Some(Channel::Healthy) => t.cyan,
            _ => t.quiet,
        };
        readout = readout.child(
            row()
                .key("tracking-selected-status")
                .center_y()
                .gap(CONTROL_GAP)
                .child(el().size(1.0, 12.0).fill(t.border))
                .child(label(
                    format!("G{prn:02}"),
                    READING,
                    satellite_color(prn, t),
                ))
                .child(badge(t, ink, label(status, NAV_DETAIL, ink)))
                .child(
                    label(
                        number(current_value.map(f64::from), decimals, ""),
                        KEY_READING,
                        if current_value.is_some() {
                            t.ink
                        } else {
                            t.quiet
                        },
                    )
                    .key("tracking-selected-value"),
                )
                .children(current_value.is_some().then(|| {
                    label(metric.unit(), READING_LABEL, t.quiet).key("tracking-selected-unit")
                })),
        );
    }
    let title = section_title(t, Icon::Trace, "Tracking history");
    let history =
        if prns.is_empty() {
            no_lock()
        } else {
            card("tracking-history-panel")
                .gap(if stacked { CONTROL_GAP } else { RELATED_GAP })
                .child(
                    row()
                        .key("tracking-history-heading")
                        .center_y()
                        .justify_between()
                        .flex_wrap()
                        .gap(RELATED_GAP)
                        .child(title)
                        .child(if expanded.is_none() && !shadowed {
                            row().center_y().gap(CONTROL_GAP).child(readout).child(
                                single::toggle(state, t).h(crate::workbench::controls::HEIGHT),
                            )
                        } else {
                            readout
                        }),
                )
                .child(chips)
                .child(history)
        };
    if expanded == Some(Id::Tracking) {
        return history;
    }

    let rows = table_rows(run, cursor, t, raw, state.focus_prn);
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
    let paired = !stacked
        && left_width >= super::widgets::table_width(&columns) + 2. * (PANEL_INSET + CONTROL_GAP);
    let channels = card("tracking-channels")
        .child(
            row()
                .center_y()
                .justify_between()
                .flex_wrap()
                .gap(RELATED_GAP)
                .child(heading(
                    t,
                    Icon::Table,
                    if raw {
                        "Raw channel diagnostics"
                    } else {
                        "Channels"
                    },
                    "AT CURSOR",
                ))
                .child(raw_toggle),
        )
        .child(table(
            Theme {
                content_width: if paired { left_width } else { t.content_width },
                ..t
            },
            Table {
                key: "tracking-table",
                caption: "Tracking channels at the cursor",
                columns: &columns,
                rows,
                max_height: 250.0,
                empty: if raw {
                    "No channel diagnostics at this cursor"
                } else {
                    locked::NO_LOCK_AT_CURSOR
                },
                sorted: None,
            },
        ));

    let selected = if raw {
        epoch.and_then(|epoch| {
            state
                .focus_prn
                .filter(|prn| {
                    epoch.telemetry.satellites.iter().any(|sat| sat.prn == *prn)
                        || epoch.telemetry.tracks.iter().any(|track| track.prn == *prn)
                })
                .or_else(|| epoch.telemetry.tracks.iter().map(|track| track.prn).min())
        })
    } else {
        selected
    };
    let selected = state.focus_prn.or(selected);
    if expanded == Some(Id::Sqm) {
        return correlators::sqm_view(state, t, run, selected, true);
    }
    let time_series = correlators::view(
        state,
        t,
        run,
        selected,
        raw,
        expanded == Some(Id::Correlator),
    );
    if expanded == Some(Id::Correlator) {
        return time_series;
    }
    let correlator = profile_at(state, t, run, selected, raw);
    let trail = selected.map_or_else(Vec::new, |prn| prompt_trail(run, prn, cursor, TRAIL, raw));
    let constellation = constellation_card(selected, trail, t);
    let details = if paired {
        section_pair(
            t,
            section_stack(t, [channels, constellation]).w(left_width),
            correlator.w(peak_width),
        )
    } else {
        section_stack(t, [split(t, stacked, correlator, constellation), channels])
    };
    let sqm = correlators::sqm_view(state, t, run, selected, false);
    section_stack(t, [history, details, sqm, time_series, events]).key("tracking-sections")
}

fn profile_at(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    run: &Run,
    prn: Option<u8>,
    raw: bool,
) -> El {
    let cursor = state.cursor();
    let selected = prn.zip(run.epochs.get(cursor));
    let raw = raw
        || selected.is_some_and(|(p, e)| {
            e.telemetry
                .satellites
                .iter()
                .any(|s| s.prn == p && locked::weak_track(&run.epochs, cursor, s))
        });
    let track = selected.and_then(|(p, e)| {
        if raw {
            e.telemetry.tracks.iter().find(|track| track.prn == p)
        } else {
            locked::track_at(e, p)
        }
    });
    correlator_card(
        state,
        prn,
        track,
        t,
        state.shown_settings().spacing_chips as f32,
    )
    .children(selected.map(|(p, e)| correlators::taps(state, t, e, p, raw)))
}

fn table_rows(run: &Run, cursor: usize, t: Theme, raw: bool, focus: Option<u8>) -> Vec<TableRow> {
    let Some(epoch) = run.epochs.get(cursor) else {
        return Vec::new();
    };
    let sats = &epoch.telemetry.satellites;
    let mut tracks = [None; 256];
    for track in &epoch.telemetry.tracks {
        tracks[usize::from(track.prn)] = Some(track);
    }
    sats.iter()
        .filter(|sat| raw || locked::is_locked(sat) || locked::weak_track(&run.epochs, cursor, sat))
        .map(|sat| {
            let track = tracks[usize::from(sat.prn)];
            let discriminator = track.and_then(|track| {
                let total = track.early + track.late;
                (total > 0.0)
                    .then(|| f64::from(track.early - track.late) / f64::from(total) * 100.0)
            });
            let state_ink = match sat.channel {
                Channel::Healthy => t.cyan,
                Channel::Lost => t.danger,
                Channel::Reacquiring | Channel::Tracking | Channel::Suspect => t.amber,
                _ => t.quiet,
            };
            TableRow {
                key: if raw {
                    format!("track-raw-g{:02}", sat.prn)
                } else {
                    format!("track-g{:02}", sat.prn)
                },
                cells: vec![
                    cell(format!("G{:02}", sat.prn)),
                    cell(if raw && sat.channel == Channel::Tracking {
                        "Trial"
                    } else if sat.channel == Channel::Suspect {
                        "Weak tracking"
                    } else {
                        sat.channel.label()
                    })
                    .ink(state_ink),
                    cell(number(sat.cn0.filter(|v| v.is_finite() && *v > 0.), 1, "")),
                    cell(
                        sat.doppler
                            .filter(|v| v.is_finite())
                            .map_or("—".into(), |value| format!("{value:+.0}")),
                    ),
                    cell(number(
                        track
                            .map(|track| f64::from(track.pll_lock))
                            .filter(|v| v.is_finite()),
                        2,
                        "",
                    )),
                    cell(
                        track
                            .filter(|track| track.dll_error.is_finite())
                            .map_or("—".into(), |track| format!("{:+.3}", track.dll_error)),
                    ),
                    cell(
                        discriminator
                            .filter(|v| v.is_finite())
                            .map_or("—".into(), |value| format!("{value:+.1}")),
                    ),
                    cell(number(
                        track
                            .map(|track| f64::from(track.code_phase_chips))
                            .filter(|v| v.is_finite()),
                        1,
                        "",
                    )),
                    cell(track.map_or("—".into(), |track| track.ms_in_bit.to_string())),
                ],
                action: Action::Toggle(sat.prn),
                selected: focus == Some(sat.prn),
            }
        })
        .collect()
}

fn correlator_card(
    state: &crate::workspace::Analysis<'_>,
    prn: Option<u8>,
    track: Option<&TrackDiag>,
    t: Theme,
    spacing: f32,
) -> El {
    use crate::workbench::{UI_DETAIL, controls::text_toggle, literal};
    let lang = state.ui.language;
    let epoch = state
        .display_run()
        .and_then(|r| r.epochs.get(state.cursor()));
    let locked = epoch
        .zip(prn)
        .and_then(|(e, p)| locked::track_at(e, p))
        .is_some();
    let simulated = epoch.is_some_and(|e| e.telemetry.simulated)
        || matches!(
            state.displayed_source(),
            Some(crate::receiver::Source::Reference)
        );
    let title = prn.map_or("—".into(), |prn| format!("G{prn:02}"));
    let mut card = card("tracking-correlator").gap(CONTROL_GAP).child(heading(
        t,
        Icon::Signal,
        "Tracking correlation peak",
        title,
    ));
    if let Some(e) = epoch {
        let secs = e.start_sample as f64 / state.shown_settings().sample_rate_hz.max(1) as f64;
        card = card.child(
            literal(
                format!(
                    "{secs:.6} s  ·  {} {}",
                    lang.choose("sample", "样本"),
                    e.start_sample
                ),
                MONO,
                t.muted,
            )
            .wrap()
            .key("profile-time"),
        );
    }
    let Some(track) = track.filter(|track| {
        [track.prompt[0], track.prompt[1], track.early, track.late]
            .into_iter()
            .all(f32::is_finite)
    }) else {
        let excluded = epoch
            .zip(prn)
            .is_some_and(|(e, p)| e.telemetry.tracks.iter().any(|v| v.prn == p));
        return card.child(
            literal(
                if excluded {
                    lang.choose(
                        "No confirmed lock. Raw channels can show the unqualified taps.",
                        "此历元未确认锁定。选择原始通道可查看未通过筛选的相关点。",
                    )
                } else {
                    lang.choose(
                        "No correlator samples at this epoch.",
                        "该历元没有可用的相关器采样。",
                    )
                },
                UI_DETAIL,
                t.muted,
            )
            .wrap()
            .key("profile-gap"),
        );
    };
    let profile = track.measured();
    let radius = profile.map_or(1., |p| p.grid.radius() as f32);
    let measured: Vec<_> = profile
        .into_iter()
        .flat_map(|p| p.grid.delays().zip(&p.iq))
        .map(|(d, [i, q])| (d as f32, i.hypot(*q)))
        .collect();
    let ideal = state.diagnostics.ideal_profile;
    let source = if simulated {
        lang.choose("Simulation", "模拟")
    } else {
        lang.choose("Measured", "实测")
    };
    let legend = if let Some(p) = profile {
        format!(
            "{source} · {} × {:.2} chip · 1 ms",
            p.iq.len(),
            p.grid.step()
        )
    } else {
        format!(
            "{source} · {}",
            lang.choose("E / P / L only", "仅 E / P / L")
        )
    };
    let reference = text_toggle(t, "profile-ideal", lang.choose("Ideal", "理想峰"), ideal);
    card = card.child(
        row()
            .center_y()
            .flex_wrap()
            .gap(RELATED_GAP)
            .child(
                literal(legend, UI_DETAIL, t.cyan)
                    .key("profile-legend")
                    .grow(1.),
            )
            .child(activate_button(reference, |s, _| {
                s.diagnostics.ideal_profile = !s.diagnostics.ideal_profile
            })),
    );
    // Keep the plot and Δ ratio stationary through weak/healthy transitions.
    let notice = (profile.is_none() || !locked).then(|| {
        let reason = if !locked {
            lang.choose(
                "Unconfirmed lock · SQM unavailable",
                "未确认锁定 · SQM 不可用",
            )
        } else if track.profile_limited {
            lang.choose(
                "Three taps only · 32 MiB profile limit reached",
                "仅有三点 · 峰形已达 32 MiB 保存上限",
            )
        } else if simulated {
            lang.choose(
                "This example stores three simulated taps.",
                "此示例仅保存三个模拟相关点。",
            )
        } else if state.shown_settings().profile_grid.off() {
            lang.choose(
                "Reprocess with ±1 chip and a 0.10 chip step to see the measured peak.",
                "将相关峰采样设为 ±1 码片、步长 0.10 码片，重新处理即可查看实测峰形。",
            )
        } else {
            lang.choose(
                "No profile for this integration window",
                "本积分窗的峰形缺测",
            )
        };
        literal(reason, UI_DETAIL, t.muted)
            .wrap()
            .key("profile-reason")
    });
    let prompt = f64::from(track.prompt[0]).hypot(f64::from(track.prompt[1])) as f32;
    let scale = measured
        .iter()
        .map(|v| v.1)
        .fold(prompt, f32::max)
        .max(track.early)
        .max(track.late)
        .max(f32::MIN_POSITIVE);
    let (early, late) = (track.early / scale, track.late / scale);
    let apex = prompt / scale;
    let plot = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 4, t);
        let x = |chips: f32| scale_x((chips / radius + 1.0) * 0.5, width);
        let y = |value: f32| scale_y(value, 0.0, 1.05, height);
        if ideal {
            for i in -20..20 {
                let a = i as f32 * 0.05;
                let b = a + 0.028;
                shape = shape.stroke(
                    [[x(a), y(1. - a.abs())], [x(b), y(1. - b.abs())]],
                    1.3,
                    t.muted,
                );
            }
        }
        if !measured.is_empty() {
            let line: Vec<_> = measured
                .iter()
                .map(|&(d, m)| [x(d), y(m / scale)])
                .collect();
            let mut area = line.clone();
            area.extend([[x(radius), y(0.)], [x(-radius), y(0.)]]);
            shape = shape
                .fill(area, t.cyan.alpha(0.09))
                .stroke(line.clone(), 1.65, t.cyan);
            for [a, b] in line {
                shape = shape.fill(circle(a, b, 1.9), t.cyan);
            }
        }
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
        for (chips, value, ink) in points {
            shape = shape
                .fill(circle(x(chips), y(value), 6.0), t.panel)
                .fill(circle(x(chips), y(value), 4.0), ink);
        }
        shape
    })
    .key("correlator-plot")
    .w_full()
    .h(if state.diagnostics.single_tracking.active {
        158.
    } else {
        plot_heights(state.tracking_viewport_height, t.stacked()).1
    });
    let total = track.early + track.late;
    let [delta_ratio, delta, ratio] = if locked { track.sqm() } else { [None; 3] };
    let normalization = lang.choose("Magnitude / peak", "幅度 / 峰值");
    let reference = if ideal {
        lang.choose(" · dashed ideal", " · 虚线为理想峰")
    } else {
        ""
    };
    card.child(plot)
        .child(
            row()
                .justify_between()
                .px(7.0)
                .child(label(format!("−{radius} chip"), MONO, t.muted))
                .child(label("E ← 0 → L", MONO, t.quiet))
                .child(label(format!("+{radius} chip"), MONO, t.muted)),
        )
        .child(
            row()
                .gap(RELATED_GAP)
                .child(stat(t, "Δ ratio", signed(delta_ratio, 4, "")).key("profile-delta-ratio"))
                .child(stat(t, "Delta (I)", signed(delta, 4, "")))
                .child(stat(t, "Ratio (I)", signed(ratio, 4, ""))),
        )
        .children(notice)
        .child(
            literal(
                format!("{normalization} · E/L ±{spacing:.2} chip{reference}"),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
        .child(
            row()
                .gap(RELATED_GAP)
                .child(stat(t, "PROMPT", format!("{prompt:.0}")))
                .child(stat(t, "EARLY", format!("{:.0}", track.early)))
                .child(stat(t, "LATE", format!("{:.0}", track.late))),
        )
        .child(
            row()
                .gap(RELATED_GAP)
                .child(stat(
                    t,
                    "(E−L)/(E+L)",
                    if total > 0.0 {
                        format!("{:+.3}", (track.early - track.late) / total)
                    } else {
                        "—".into()
                    },
                ))
                .child(stat(
                    t,
                    "DLL ERROR",
                    signed(
                        Some(f64::from(track.dll_error)).filter(|v| v.is_finite()),
                        3,
                        " chip",
                    ),
                ))
                .child(stat(
                    t,
                    "PLL LOCK",
                    number(
                        Some(f64::from(track.pll_lock)).filter(|v| v.is_finite()),
                        2,
                        "",
                    ),
                )),
        )
        .child(
            literal(
                if locked && delta_ratio.is_none() {
                    lang.choose(
                        "Δ ratio unavailable · Prompt missing or near zero",
                        "Δ ratio 不可用 · Prompt 缺测或接近零",
                    )
                } else {
                    "Δ ratio = (|E| − |L|) / |P|"
                },
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
}

fn constellation_card(prn: Option<u8>, trail: Vec<[f32; 2]>, t: Theme) -> El {
    let title = prn.map_or("—".into(), |prn| format!("G{prn:02}"));
    let card =
        card("tracking-constellation").child(heading(t, Icon::Scatter, "Prompt phase", title));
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
    .h(150.0);
    card.child(plot)
        .child(
            row()
                .gap(RELATED_GAP)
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

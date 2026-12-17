use super::interaction::Tool;
use super::{Data, Id, Interaction, Viewport, marker_inks, show, time_text, value_text};
use crate::State;
use crate::i18n;
use crate::workbench::{
    CAPTION, CONTROL_RADIUS, GROUP_GAP as SECTION_GAP, ITEM_GAP as CONTROL_GAP, Icon, MONO,
    RELATED_GAP, SatelliteFocus, Theme, dot, icon_button, icons::marker_button, label,
};
use rune::{Align, Color, Cursor, El, Phase, col, el, row, text_input};

pub(super) fn toolbar(
    t: Theme,
    id: Id,
    pane: &crate::workspace::Analysis<'_>,
    viewport: Viewport,
    leading: El,
    large: bool,
    shadowed: bool,
) -> El {
    let state = &pane.diagnostics.charts.plots[id as usize];
    let key = |part: &str| {
        let element = id.element(&if shadowed {
            format!("inline-{part}")
        } else {
            part.into()
        });
        if part == "expand" {
            pane.control_key(&element)
        } else {
            element
        }
    };
    let y = viewport.y;
    let group = |part: &str| row().key(key(part)).center_y().gap(CONTROL_GAP);
    let zoom = group("zoom-tools")
        .child(
            icon_button(
                t,
                key("box-zoom"),
                "Drag a zoom box",
                Icon::BoxZoom,
                state.tool == Tool::Box,
                false,
            )
            .checked(state.tool == Tool::Box)
            .on_press(move |s: &mut State| id.edit(s).choose_tool(Tool::Box)),
        )
        .child(
            icon_button(
                t,
                key("reset"),
                "Reset chart view",
                Icon::Reset,
                false,
                false,
            )
            .on_press(move |s: &mut State| id.edit(s).reset_view()),
        )
        .child(
            icon_button(
                t,
                key("axis"),
                "Y-axis limits",
                Icon::Axis,
                state.show_axis || state.y.is_some(),
                false,
            )
            .expanded(state.show_axis)
            .on_press(move |s: &mut State| {
                let chart = id.edit(s);
                chart.show_axis = !chart.show_axis;
                if chart.show_axis {
                    chart.seed_y(chart.y.unwrap_or(y));
                }
            }),
        );
    let mut markers = group("marker-tools");
    for ((index, tool, glyph, name, part), ink) in [
        (0, Tool::A, Icon::MarkerA, "Place cursor A", "mark-a"),
        (1, Tool::B, Icon::MarkerB, "Place cursor B", "mark-b"),
    ]
    .into_iter()
    .zip(marker_inks(t))
    {
        let active = state.tool == tool;
        let placed = state.markers[index].is_some();
        markers = markers.child(
            marker_button(t, key(part), name, glyph, ink, placed, active)
                .a11y_value(i18n::tr(if active {
                    "Awaiting placement"
                } else if placed {
                    "Placed"
                } else {
                    "Unset"
                }))
                .help_row(i18n::tr("Click the plot or use the current snapshot"))
                .help_keys(["Enter"])
                .on_press_tx(move |s: &mut State, tx| {
                    id.edit(s).choose_tool(tool);
                    tx.focus(s.control_key(s.active_side(), id.key()), false);
                }),
        );
    }
    markers = markers.child(
        icon_button(
            t,
            key("clear-markers"),
            "Clear A and B",
            Icon::Close,
            false,
            state.markers == [None; 2],
        )
        .on_press(move |s: &mut State| {
            let chart = id.edit(s);
            chart.markers = [None; 2];
            chart.tool = Tool::Seek;
        }),
    );
    let mut commands = row()
        .center_y()
        .flex_wrap()
        .gap(SECTION_GAP)
        .child(zoom)
        .child(markers);
    if !large {
        commands = commands.child(
            group("expand-tools").child(
                icon_button(t, key("expand"), "Expand chart", Icon::Focus, false, false)
                    .on_press_tx(move |s: &mut State, tx| show(s, id, tx)),
            ),
        );
    }
    let mut header = col().gap(CONTROL_GAP).child(
        row()
            .key(key("toolbar"))
            .justify_between()
            .center_y()
            .flex_wrap()
            .gap(RELATED_GAP)
            .child(leading)
            .child(commands),
    );
    if state.show_axis {
        header = header.child(axis(t, id, pane, viewport, &key));
    }
    header
}

pub(super) fn tool_hint(t: Theme, id: Id, tool: Tool) -> Option<El> {
    let [a, b] = marker_inks(t);
    let (hint, ink) = match tool {
        Tool::Seek => return None,
        Tool::Box => ("Drag a zoom box", t.cyan),
        Tool::A => ("Click a snapshot for cursor A", a),
        Tool::B => ("Click a snapshot for cursor B", b),
    };
    Some(
        label(hint, super::axis::FONT, ink)
            .key(id.element("tool"))
            .role("status")
            .inert()
            .pin(
                Some(RELATED_GAP),
                None,
                Some(RELATED_GAP),
                Some(RELATED_GAP),
            )
            .px(CONTROL_GAP)
            .truncate()
            .fill(t.panel),
    )
}

fn axis(
    t: Theme,
    id: Id,
    pane: &crate::workspace::Analysis<'_>,
    viewport: Viewport,
    key: &impl Fn(&str) -> String,
) -> El {
    let state = &pane.diagnostics.charts.plots[id as usize];
    let side = pane.side;
    let mut fields = row().gap(RELATED_GAP).center_y().flex_wrap().child(
        icon_button(
            t,
            key("y-auto"),
            "Auto Y-axis",
            Icon::Reset,
            state.y.is_none(),
            false,
        )
        .checked(state.y.is_none())
        .on_press(move |s: &mut State| id.edit(s).auto_y()),
    );
    for (low, part, title, edit) in [
        (true, "y-min", "Y minimum", &state.lower),
        (false, "y-max", "Y maximum", &state.upper),
    ] {
        fields = fields.child(
            row()
                .gap(CONTROL_GAP)
                .center_y()
                .child(label(title, CAPTION, t.muted))
                .child(
                    text_input(edit, MONO)
                        .key(key(part))
                        .label(i18n::tr(title))
                        .single_line()
                        .w(86.0)
                        .min_w(76.0)
                        .padding(CONTROL_GAP)
                        .color(t.ink)
                        .fill(t.panel)
                        .border(1.0, t.border)
                        .radius(CONTROL_RADIUS)
                        .on_edit(move |s: &mut State| {
                            let chart = &mut s.pane_diagnostics_mut(side).charts.plots[id as usize];
                            if low {
                                &mut chart.lower
                            } else {
                                &mut chart.upper
                            }
                        })
                        .on_submit(move |s: &mut State, _| {
                            s.pane_diagnostics_mut(side).charts.plots[id as usize].apply_y();
                        }),
                ),
        );
    }
    let range = viewport.y;
    fields = fields.child(
        icon_button(
            t,
            key("y-apply"),
            "Apply manual limits",
            Icon::Check,
            state.y.is_some(),
            false,
        )
        .on_press(move |s: &mut State| id.edit(s).apply_y()),
    );
    fields = fields.child(
        label(
            if state.y.is_none() { "Auto" } else { "Manual" },
            CAPTION,
            t.muted,
        )
        .key(key("y-mode"))
        .a11y_value(format!("{} … {}", range.low, range.high)),
    );
    if state.invalid_y {
        fields = fields.child(
            label(
                "Enter finite limits with minimum below maximum.",
                CAPTION,
                t.danger,
            )
            .key(key("y-error"))
            .role("status")
            .wrap(),
        );
    }
    fields
}

pub(super) fn legend(
    t: Theme,
    id: Id,
    data: &Data,
    cursor: usize,
    pane: &crate::workspace::Analysis<'_>,
    shadowed: bool,
    focus: SatelliteFocus,
) -> El {
    let state = &pane.diagnostics.charts.plots[id as usize];
    let side = pane.side;
    let mut list = row().center_y().flex_wrap().gap(CONTROL_GAP);
    const TRACKING_VALUE_WIDTH: f32 = 86.0;
    const FEW_TRACES: usize = 3;
    let tracking = id == Id::Tracking;
    let count = data.lines.len();
    let annotated_width =
        count as f32 * TRACKING_VALUE_WIDTH + count.saturating_sub(1) as f32 * CONTROL_GAP;
    let crowded = tracking
        && count > FEW_TRACES
        && state.legend_width > 0.0
        && annotated_width > state.legend_width;
    let few_visible = data.visible.len() <= FEW_TRACES;
    if tracking && !shadowed {
        list = list
            .w_full()
            .min_w(0.0)
            .on_layout_tx(move |s: &mut State, [_, _, width, _], tx| {
                s.in_pane(side, |s| {
                    let previous = &mut id.edit(s).legend_width;
                    let width = width.floor();
                    if *previous == width {
                        tx.live_only();
                    } else {
                        *previous = width;
                        tx.instant();
                    }
                });
            });
    }
    for line in &data.lines {
        let series = line.id;
        let visible = state.visible(series);
        let compact = crowded && !(visible && (few_visible || focus.selected(series)));
        let name = i18n::tr(&line.name);
        let suffix = if tracking {
            format!("g{series:02}")
        } else {
            series.to_string()
        };
        let key = id.element(&format!(
            "{}legend-{suffix}",
            if shadowed { "inline-" } else { "" }
        ));
        let button = row();
        let button = if tracking {
            let width = if compact { 46.0 } else { TRACKING_VALUE_WIDTH };
            button.w(width).min_w(width)
        } else {
            button
        };
        let readout = if compact {
            name.clone()
        } else {
            format!("{} {}", name, value_text(line.value(cursor), data.decimals))
        };
        let swatch = if visible {
            focus.ink(series, line.ink, t)
        } else {
            t.quiet.alpha(0.35)
        };
        list = list.child(
            button
                .key(key)
                .role("button")
                .label(&name)
                .checked(visible)
                .help(i18n::tr(
                    "Click to toggle · Double-click to isolate or restore all",
                ))
                .focusable(true)
                .focus_ring(1.0, 0.0, t.cyan)
                .cursor(Cursor::Pointer)
                .center_y()
                .gap(CONTROL_GAP)
                .pr(CONTROL_GAP)
                .py(CONTROL_GAP)
                .radius(CONTROL_RADIUS)
                .fill(if focus.selected(series) {
                    line.ink.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                })
                .hover_fill(t.cyan.alpha(0.10))
                .child(if tracking {
                    el().size(8.0, 2.0).min_w(8.0).fill(swatch)
                } else {
                    dot(swatch)
                })
                .child(
                    label(
                        readout,
                        super::axis::FONT,
                        if visible {
                            focus.text(
                                series,
                                if focus.selected(series) {
                                    line.ink
                                } else {
                                    t.ink
                                },
                                t,
                            )
                        } else {
                            t.quiet
                        },
                    )
                    .truncate(),
                )
                .on_press_tx(move |s: &mut State, tx| {
                    if tx.press_point().is_none() {
                        id.edit(s).toggle_line(series);
                    }
                })
                .on_drag(move |s: &mut State, drag, _| {
                    if drag.phase != Phase::Up
                        || drag.cancelled()
                        || drag.dx.abs() > 4.0
                        || drag.dy.abs() > 4.0
                        || !(0.0..=drag.w).contains(&drag.x)
                        || !(0.0..=drag.h).contains(&drag.y)
                    {
                        return;
                    }
                    // Rune counts the whole press run. Each even click completes a pair.
                    if drag.clicks.is_multiple_of(2) {
                        id.edit(s).isolate_line(series);
                    } else {
                        id.edit(s).toggle_line(series);
                    }
                }),
        );
    }
    list
}

#[derive(Debug, PartialEq)]
pub(super) struct Stats {
    pub count: usize,
    min: f64,
    max: f64,
    mean: f64,
}

fn stats(values: impl Iterator<Item = f64>) -> Option<Stats> {
    let (count, min, max, sum) = values.fold(
        (0, f64::INFINITY, f64::NEG_INFINITY, 0.0),
        |(count, min, max, sum), value| (count + 1, min.min(value), max.max(value), sum + value),
    );
    (count > 0).then(|| Stats {
        count,
        min,
        max,
        mean: sum / count as f64,
    })
}

pub(super) fn interval(
    a: usize,
    b: usize,
    value: impl Fn(usize) -> Option<f64>,
) -> (Option<f64>, Option<Stats>) {
    let value = |i| value(i).filter(|v| v.is_finite());
    let delta = value(b).zip(value(a)).map(|(b, a)| b - a);
    (delta, stats((a.min(b)..=a.max(b)).filter_map(value)))
}

pub(super) fn interval_text(stats: Option<&Stats>, decimals: usize) -> String {
    stats.map_or("— / — / —".into(), |s| {
        [s.min, s.max, s.mean]
            .map(|v| value_text(Some(v), decimals))
            .join(" / ")
    })
}

pub(super) fn endpoint_text(value: Option<f64>, decimals: usize, unit: &str) -> String {
    let value = value.filter(|v| v.is_finite());
    let text = value_text(value, decimals);
    if value.is_some() && !unit.is_empty() {
        format!("{text} {unit}")
    } else {
        text
    }
}

pub(super) fn delta_text(delta: Option<f64>, decimals: usize, unit: &str) -> String {
    let Some(delta) = delta.filter(|v| v.is_finite()) else {
        return "—".into();
    };
    let digits = decimals.max(3);
    let value = if delta == 0.0 {
        "0".to_string()
    } else if delta.abs() < 10_f64.powi(-(digits as i32)) {
        format!("{delta:.2e}")
    } else {
        format!("{delta:.digits$}")
    };
    match unit {
        "dB-Hz" | "dBFS" => format!("{value} dB"),
        "" => value,
        _ => format!("{value} {unit}"),
    }
}

pub(super) fn measurements(
    t: Theme,
    id: Id,
    data: &Data,
    chart: &Interaction,
    shadowed: bool,
) -> El {
    let key = |part: &str| {
        id.element(&if shadowed {
            format!("inline-{part}")
        } else {
            part.into()
        })
    };
    let reference = data
        .selected()
        .or_else(|| (id != Id::Tracking).then(|| data.lines.first()).flatten());
    let point = |marker: Option<usize>| {
        marker.and_then(|index| data.times.get(index).map(|&time| (index, time)))
    };
    let [a, b] = chart.markers.map(point);
    let group = |part: &str| row().key(key(part)).gap(RELATED_GAP);
    let [a_ink, b_ink] = marker_inks(t);
    let endpoint_value = |point: Option<(usize, f64)>| {
        let value = point.and_then(|(index, _)| reference.and_then(|line| line.value(index)));
        endpoint_text(value, data.decimals, data.unit)
    };
    let column = || col().gap(CONTROL_GAP);
    let value =
        |text: String, part: &str| label(text, MONO, t.ink).align(Align::End).key(key(part));
    let stamp = |p: Option<(usize, f64)>| p.map_or_else(|| "—".into(), |(_, time)| time_text(time));
    let mut endpoints = group("measure-endpoints")
        .child(
            column()
                .child(label("A", MONO, a_ink))
                .child(label("B", MONO, b_ink)),
        )
        .child(
            column()
                .child(value(stamp(a), "measure-a"))
                .child(value(stamp(b), "measure-b")),
        )
        .child(
            column()
                .child(value(endpoint_value(a), "measure-a-value"))
                .child(value(endpoint_value(b), "measure-b-value")),
        );
    if let Some(line) = reference {
        endpoints = endpoints.child(label(&line.name, MONO, t.muted));
    }
    let mut summary = row()
        .key(key("measurements"))
        .gap(SECTION_GAP)
        .flex_wrap()
        .child(endpoints);
    if let (Some((a, ta)), Some((b, tb))) = (a, b) {
        let (value_delta, stats) =
            interval(a, b, |index| reference.and_then(|line| line.value(index)));
        let min_max_mean = interval_text(stats.as_ref(), data.decimals);
        summary = summary
            .child(
                group("measure-deltas")
                    .child(
                        column()
                            .child(label("Δt", MONO, t.muted))
                            .child(label("Δ value", MONO, t.muted)),
                    )
                    .child(
                        column()
                            .child(value(time_text(tb - ta), "delta-time"))
                            .child(value(
                                delta_text(value_delta, data.decimals, data.unit),
                                "delta-value",
                            )),
                    ),
            )
            .child(
                group("measure-stats")
                    .child(
                        column()
                            .child(label("Valid samples", MONO, t.muted))
                            .child(label("Min / Max / Mean", MONO, t.muted)),
                    )
                    .child(
                        column()
                            .child(value(
                                stats.map_or("0".into(), |s| s.count.to_string()),
                                "interval-count",
                            ))
                            .child(value(min_max_mean, "interval-stats")),
                    ),
            );
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_differences_keep_their_sign_and_use_relative_units() {
        assert_eq!(delta_text(Some(-0.02556), 1, "dB-Hz"), "-0.026 dB");
        assert_eq!(delta_text(Some(0.0001), 2, "Hz"), "1.00e-4 Hz");
        assert_eq!(delta_text(Some(-0.0), 1, "dBFS"), "0 dB");
        assert_eq!(delta_text(None, 2, "Hz"), "—");
    }

    #[test]
    fn interval_stats_count_only_samples_supplied_by_the_series() {
        assert_eq!(
            stats([Some(38.), None, Some(42.)].into_iter().flatten()),
            Some(Stats {
                count: 2,
                min: 38.,
                max: 42.,
                mean: 40.
            })
        );
        assert_eq!(stats(std::iter::empty()), None);
    }
}

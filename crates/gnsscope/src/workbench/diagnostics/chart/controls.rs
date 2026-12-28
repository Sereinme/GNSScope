use super::interaction::Tool;
use super::{Data, Id, Interaction, Viewport, marker_inks, show, time_text, value_text};
use crate::State;
use crate::i18n;
use crate::workbench::{
    CAPTION, GROUP_GAP as SECTION_GAP, ITEM_GAP as CONTROL_GAP, Icon, MONO, READING, RELATED_GAP,
    SatelliteFocus, Theme, activate_button, choice_chip, choice_frame,
    controls::choice_target,
    icon_button,
    icons::{grouped_icon, marker_button},
    label, segment_bar, value_input,
};
use rune::{Align, El, Phase, col, el, row};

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
    let zoom = segment_bar(t)
        .key(key("zoom-tools"))
        .role("toolbar")
        .label(i18n::tr("Chart range"))
        .children((state.x.is_some() || state.y.is_some()).then(|| {
            activate_button(
                grouped_icon(
                    t,
                    key("reset"),
                    "Reset chart view",
                    Icon::Reset,
                    false,
                    false,
                ),
                move |s, tx| {
                    id.edit(s).reset_view();
                    tx.focus(s.control_key(s.active_side(), id.key()), tx.by_keys());
                },
            )
        }))
        .child(activate_button(
            grouped_icon(
                t,
                key("box-zoom"),
                "Drag a zoom box",
                Icon::BoxZoom,
                state.tool == Tool::Box,
                false,
            )
            .checked(state.tool == Tool::Box)
            .focus_selected(state.tool == Tool::Box),
            move |s, _| id.edit(s).choose_tool(Tool::Box),
        ))
        .child(activate_button(
            grouped_icon(
                t,
                key("axis"),
                "Y-axis limits",
                Icon::Axis,
                state.show_axis || state.y.is_some(),
                false,
            )
            .expanded(state.show_axis)
            .focus_selected(state.show_axis),
            move |s, _| {
                let chart = id.edit(s);
                chart.show_axis = !chart.show_axis;
                if chart.show_axis {
                    chart.seed_y(chart.y.unwrap_or(y));
                }
            },
        ));
    let mut markers = group("marker-tools")
        .role("toolbar")
        .label(i18n::tr("Chart cursors"))
        .focus_group()
        .children((state.markers != [None; 2]).then(|| {
            activate_button(
                icon_button(
                    t,
                    key("clear-markers"),
                    "Clear A and B",
                    Icon::Close,
                    false,
                    false,
                ),
                move |s, tx| {
                    let chart = id.edit(s);
                    chart.markers = [None; 2];
                    chart.tool = Tool::Seek;
                    tx.focus(s.control_key(s.active_side(), id.key()), tx.by_keys());
                },
            )
        }));
    for ((index, tool, glyph, name, part), ink) in [
        (0, Tool::A, Icon::MarkerA, "Place cursor A", "mark-a"),
        (1, Tool::B, Icon::MarkerB, "Place cursor B", "mark-b"),
    ]
    .into_iter()
    .zip(marker_inks(t))
    {
        let active = state.tool == tool;
        let placed = state.markers[index].is_some();
        markers = markers.child(activate_button(
            marker_button(t, key(part), name, glyph, ink, placed, active)
                .focus_selected(active)
                .a11y_value(i18n::tr(if active {
                    "Awaiting placement"
                } else if placed {
                    "Placed"
                } else {
                    "Unset"
                }))
                .help_row(i18n::tr("Click the plot or use the current snapshot"))
                .help_keys(["Enter"]),
            move |s, tx| {
                id.edit(s).choose_tool(tool);
                tx.focus(s.control_key(s.active_side(), id.key()), tx.by_keys());
            },
        ));
    }
    let mut commands = row()
        .center_y()
        .flex_wrap()
        .gap(SECTION_GAP)
        .child(zoom)
        .child(markers);
    if !large {
        commands = commands.child(group("expand-tools").child(activate_button(
            icon_button(t, key("expand"), "Expand chart", Icon::Focus, false, false),
            move |s, tx| show(s, id, tx),
        )));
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
    let mut fields = row()
        .gap(RELATED_GAP)
        .center_y()
        .flex_wrap()
        .child(activate_button(
            icon_button(
                t,
                key("y-auto"),
                "Auto Y-axis",
                Icon::Reset,
                state.y.is_none(),
                false,
            )
            .checked(state.y.is_none()),
            move |s, _| id.edit(s).auto_y(),
        ));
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
                    value_input(t, edit)
                        .key(key(part))
                        .label(i18n::tr(title))
                        .align(Align::End)
                        .w(86.0)
                        .min_w(76.0)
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
    fields = fields.child(activate_button(
        icon_button(
            t,
            key("y-apply"),
            "Apply manual limits",
            Icon::Check,
            state.y.is_some(),
            false,
        ),
        move |s, _| id.edit(s).apply_y(),
    ));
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

pub(in crate::workbench::diagnostics) fn tracking_legend(
    pane: &crate::workspace::Analysis<'_>,
    t: Theme,
    prns: &[u8],
    lines: &[super::Line],
    decimals: usize,
    shadowed: bool,
) -> El {
    use crate::workbench::diagnostics::widgets::prn_button;
    let id = Id::Tracking;
    let state = &pane.diagnostics.charts.plots[id as usize];
    let side = pane.side;
    let prefix = if shadowed {
        "tracking-inline-prn"
    } else {
        "tracking-prn"
    };
    let focus = SatelliteFocus::among(pane.focus_prn, prns.iter().copied());
    let trace_focus = SatelliteFocus::among(
        pane.focus_prn,
        lines.iter().filter(|l| state.visible(l.id)).map(|l| l.id),
    );
    // Size the whole row together so a first click never moves the second target.
    const SWATCH: f32 = crate::workbench::controls::HEIGHT;
    const WITH_VALUE: f32 = 78.;
    let needed = (SWATCH + WITH_VALUE + CONTROL_GAP) * prns.len() as f32 - CONTROL_GAP;
    let show_values = t.content_width - 2. * crate::workbench::PANEL_INSET >= needed;
    let width = if show_values { WITH_VALUE } else { 32. };
    let mut list = row()
        .key(prefix)
        .w_full()
        .min_w(0.)
        .center_y()
        .flex_wrap()
        .gap(CONTROL_GAP);
    for &prn in prns {
        let line = lines.iter().find(|line| line.id == prn);
        let active = focus.selected(prn);
        let visible = state.visible(prn);
        let color = crate::workbench::satellite_color(prn, t);
        let ink = if active {
            color
        } else {
            focus.text(prn, t.ink, t)
        };
        let reading = line.and_then(|l| l.value(pane.cursor()));
        let weak = reading.is_some()
            && pane.display_run().is_some_and(|r| {
                crate::workbench::locked::weak_cn0_at(&r.epochs, pane.cursor(), prn).is_some()
            });
        let value = value_text(reading, decimals);
        let name = format!("G{prn:02}");
        let mut detail = format!("{name}  {value} {}", pane.diagnostics.metric.unit());
        if weak {
            detail.push_str(" · ");
            detail.push_str(&i18n::tr("Weak tracking"));
        }
        let mut select = prn_button(side, t, prefix, prn, active)
            .w(width)
            .min_w(width)
            .px(CONTROL_GAP)
            .help(&detail)
            .help_row(i18n::tr("Select this satellite across pages"))
            .description(&detail)
            .child(label(name, if active { READING } else { MONO }, ink));
        if show_values {
            select = select.child(
                label(
                    if weak { format!("{value}*") } else { value },
                    super::axis::FONT,
                    if weak {
                        t.amber
                    } else if visible && active {
                        ink
                    } else if visible {
                        t.muted
                    } else {
                        t.quiet
                    },
                )
                .key(format!("{prefix}-value-g{prn:02}"))
                .align(Align::End)
                .grow(1.)
                .min_w(0.)
                .truncate(),
            );
        }
        // A satellite without this metric can still be selected for inspection.
        let toggle = if line.is_some() {
            let suffix = if shadowed { "inline-" } else { "" };
            let mark = trace_mark(t, trace_focus.ink(prn, color, t), visible);
            trace_button(
                choice_target(t, visible)
                    .key(id.element(&format!("{suffix}legend-g{prn:02}")))
                    .label(format!(
                        "{} G{prn:02}",
                        i18n::tr(if visible { "Hide trace" } else { "Show trace" })
                    ))
                    .center()
                    .child(mark),
                id,
                prn,
            )
        } else {
            el().center().child(label("—", super::axis::FONT, t.quiet))
        };
        list = list.child(
            choice_frame(row(), t, active)
                .key(format!("{prefix}-group-g{prn:02}"))
                .child(toggle.w(SWATCH).min_w(SWATCH).h(SWATCH))
                .child(select),
        );
    }
    list
}

fn trace_mark(t: Theme, ink: rune::Color, visible: bool) -> El {
    let mark = el().size(16., 8.).center();
    if visible {
        mark.child(el().size(16., 1.5).radius(0.75).fill(ink))
            .child(el().size(6., 6.).radius(3.).fill(ink).absolute(5., 1.))
    } else {
        mark.child(el().size(7., 7.).radius(3.5).border(1., t.quiet))
    }
}

pub(super) fn legend(
    t: Theme,
    data: &Data,
    cursor: usize,
    state: &Interaction,
    shadowed: bool,
) -> El {
    let mut list = row().center_y().flex_wrap().gap(CONTROL_GAP);
    let prefix = if shadowed { "inline-" } else { "" };
    for line in &data.lines {
        let visible = state.visible(line.id);
        let name = i18n::tr(&line.name);
        let value = value_text(line.value(cursor), data.decimals);
        let control = choice_chip(t, false)
            .key(data.id.element(&format!("{prefix}legend-{}", line.id)))
            .label(&name)
            .checked(visible)
            .child(trace_mark(t, line.ink, visible))
            .child(
                label(
                    format!("{name} {value}"),
                    super::axis::FONT,
                    if visible { t.ink } else { t.quiet },
                )
                .truncate(),
            );
        list = list.child(trace_button(control, data.id, line.id));
    }
    list
}

fn trace_button(control: El, id: Id, series: u8) -> El {
    activate_button(control, move |s, tx| {
        if tx.press_point().is_none() {
            id.edit(s).toggle_line(series);
        }
    })
    .help(i18n::tr(
        "Click to toggle · Double-click to isolate or restore all",
    ))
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
    })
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

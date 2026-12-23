use super::*;
use crate::actions::Metric;
use rune::text_input;
mod event_log;
mod markers;
use markers::Markers;
mod ruler;
use ruler::Ruler;
mod scrub;
pub(crate) use scrub::Scrub;
#[cfg(test)]
mod event_tests;

pub(super) const NARROW_CONTROLS_WIDTH: f32 = 700.;

pub(super) fn follow_button(s: &State, t: Theme) -> El {
    icon_button(
        t,
        "follow",
        if s.follow {
            "Stop following latest epoch"
        } else {
            "Follow latest epoch"
        },
        Icon::Follow,
        s.follow,
        false,
    )
    .checked(s.follow)
    .on_press(|s: &mut State| {
        s.follow = !s.follow;
        if s.follow {
            s.transport.playing = false;
            s.set_index(s.last());
        }
    })
}

pub(super) fn ink(kind: &str, t: Theme) -> Color {
    match kind {
        "LOSS" | "NOFIX" | "LOST" | "DROP" | "confirmed-loss" => t.danger,
        "FIX" | "RECOVERY" | "lock-restored" => {
            if t.light {
                color("#098049")
            } else {
                color("#71e3a3")
            }
        }
        "NAV" | "BIT" | "EPH" | "trial-failed" => t.amber,
        "unconfirmed-loss" | "lock-unconfirmed" | "reacq-unconfirmed" => t.muted,
        "ACQ" | "REACQ" | "reacquiring" | "reacq-detected" => {
            if t.light {
                color("#5367c3")
            } else {
                color("#94aaff")
            }
        }
        _ => t.cyan,
    }
}
fn window(duration: usize, cursor: usize, level: u32) -> (usize, usize) {
    let span = duration.div_ceil(1 << level.min(8)).max(1);
    let start = cursor
        .saturating_sub(span / 2)
        .min(duration.saturating_sub(span));
    (start, span)
}
fn metric_value(e: &crate::receiver::Epoch, metric: Metric, prn: Option<u8>) -> Option<f32> {
    let svs = &e.telemetry.satellites;
    match metric {
        Metric::Power => Some(e.rms_dbfs),
        Metric::Tracking => locked::count(svs).map(|count| count as f32),
        Metric::Pdop => e.telemetry.position.as_ref()?.pdop.map(|p| p as f32),
        Metric::Cn0 => locked::mean_cn0(svs, prn)
            .map(|v| v as f32)
            .filter(|v| v.is_finite()),
    }
}
pub(super) fn event_log_action(s: &State) -> &'static str {
    if s.transport.event_log {
        "Hide event log"
    } else {
        "View event log"
    }
}
pub(super) fn view(s: &State, t: Theme, width: f32) -> El {
    let Some(run) = s.display_run() else {
        return el();
    };
    let cfg = s.shown_settings();
    let n = run.epochs.len();
    let selected = s.cursor();
    let ms = s.cursor_ms();
    let tr = &s.transport;
    let duration = run.duration_ms(cfg);
    let visible = tr
        .scrub
        .range()
        .unwrap_or_else(|| window(duration, ms, tr.level));
    let (start, span) = visible;
    let metric = tr.metric;
    let locked_prns =
        matches!(metric, Metric::Tracking | Metric::Cn0).then(|| locked::prns(&run.epochs));
    let locked_focus = s.focus_prn.filter(|&prn| {
        locked_prns
            .as_ref()
            .is_some_and(|prns| prns[usize::from(prn)])
    });
    let no_lock = n > 0
        && locked_prns
            .as_ref()
            .is_some_and(|prns| !prns.contains(&true));
    let pts: Vec<_> = run
        .epochs
        .iter()
        .enumerate()
        .filter_map(|(i, e)| {
            let time = run.epoch_ms(i, cfg);
            if time < start || time > start + span {
                return None;
            }
            Some((
                (time - start) as f32 / span as f32,
                metric_value(e, metric, locked_focus),
            ))
        })
        .collect();
    let samples: Vec<_> = pts.iter().filter_map(|p| p.1).collect();
    let (low, high) = if samples.is_empty() {
        (0., 1.)
    } else if metric == Metric::Power {
        timeline_range(&samples)
    } else {
        let lo = samples.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = samples.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let pad = ((hi - lo) * 0.12).max(if metric == Metric::Pdop { 0.1 } else { 0.5 });
        ((lo - pad).max(0.), hi + pad)
    };
    let marks = Markers::new(
        run,
        cfg,
        visible,
        locked_prns.as_ref(),
        s.ui.timeline_events,
        s.ui.language,
    );
    let focus = (start..=start + span)
        .contains(&ms)
        .then(|| (ms - start) as f32 / span as f32);
    let mark = tr
        .anchor
        .filter(|a| (start..=start + span).contains(a))
        .map(|a| (a - start) as f32 / span as f32);
    let plot_width = (width - 2. * PANEL_INSET).max(1.);
    let ruler = Ruler::new(start, span, plot_width);
    let graph_height = if width < 720. { 42. } else { 54. };
    let painted_marks = marks.clone();
    let annotations = s
        .annotations()
        .iter()
        .map(|note| run.epoch_ms(note.epoch, cfg))
        .filter(|ms| (start..=start + span).contains(ms))
        .map(|ms| (ms - start) as f32 / span as f32)
        .collect::<Vec<_>>();
    let graph = canvas_with(move |[w, h], _| {
        if w < 2. * PLOT_PAD || h < 24. {
            return Shape::new();
        }
        let baseline = h - 10.;
        let y0 = if painted_marks.is_empty() { 3. } else { 11. };
        let y1 = baseline - 3.;
        let mut shape = ruler.draw(t, w, baseline);
        for segment in pts.split(|(_, v)| v.is_none()) {
            let trace = segment
                .iter()
                .filter_map(|(f, value)| {
                    value.map(|z| {
                        let level = ((z - low) / (high - low)).clamp(0., 1.);
                        [scale_x(*f, w), y1 - (y1 - y0) * level]
                    })
                })
                .collect();
            shape = profile(shape, trace, baseline + PLOT_PAD, t.cyan);
        }
        shape = painted_marks.draw(shape, t, w);
        for &fraction in &annotations {
            let x = scale_x(fraction, w);
            shape = shape.stroke(
                [
                    [x - 3., baseline - 7.],
                    [x - 3., baseline - 3.],
                    [x + 3., baseline - 3.],
                    [x + 3., baseline - 7.],
                    [x - 3., baseline - 7.],
                ],
                1.4,
                t.amber,
            );
        }
        if let Some(f) = mark {
            let x = scale_x(f, w);
            shape = shape
                .rect([x - 0.75, 4., 1.5, baseline - 4.], t.amber)
                .rounded_rect([x - 4., 1., 8., 5.], 1.5, t.amber);
        }
        let Some(focus) = focus else { return shape };
        let x = scale_x(focus, w);
        shape
            .rect([PLOT_PAD, baseline, x - PLOT_PAD, 1.], t.cyan.alpha(0.63))
            .rect([x - 1.5, 6., 3., baseline], t.field.alpha(0.62))
            .rect([x - 0.75, 6., 1.5, baseline], t.ink)
            .rounded_rect([x - 5., 0., 10., 5.], 1.6, t.ink)
            .fill([[x - 5., 4.], [x + 5., 4.], [x, 9.]], t.ink)
    })
    .key("timeline")
    .w_full()
    .h(graph_height)
    .fill(t.field)
    .a11y_hidden();
    let graph = if no_lock {
        graph.child(
            label(locked::NO_LOCK, CAPTION, t.muted)
                .key("timeline-lock-empty")
                .inert()
                .absolute(12., 13.),
        )
    } else {
        graph
    };
    let scrub = tr
        .scrub
        .view(t, visible, n > 0, marks)
        .a11y_value(format!("{ms} milliseconds"))
        .range_value(selected as f64, 0., n.saturating_sub(1) as f64)
        .child(graph)
        .child(ruler.labels(t, plot_width))
        .child(tr.scrub.overlay(t, graph_height));
    let speed = ["1×", "2×", "4×", "¼×", "½×"][tr.speed % 5];
    let narrow = width < NARROW_CONTROLS_WIDTH;
    let readout_style = TextStyle::new(if narrow { 11. } else { 12. }, 620.)
        .mono()
        .lh(13.);
    let cursor_time =
        literal(format!("T + {}", time_readout(ms)), readout_style, t.cyan).key("cursor-time");
    let mut delta = tr.anchor.map(|a| {
        literal(
            format!("Δt {:+.3} s", (ms as f64 - a as f64) / 1000.),
            if narrow { readout_style } else { MONO },
            t.amber,
        )
        .key("reference-delta")
        .transition(Transition::none())
    });
    // Keep the millisecond readouts aligned as the cursor crosses 1000 s.
    let long_window = duration >= 1_000_000;
    let readout = if narrow {
        let mut stack = col()
            .min_w(if long_window { 112. } else { 98. })
            .px(3.)
            .child(cursor_time);
        if let Some(delta) = delta.take() {
            stack = stack.child(delta);
        }
        stack
    } else {
        row().child(cursor_time)
    }
    .key("timeline-readout");
    // The minimum window keeps all replay controls on one row.
    let (control_gap, related_gap, group_gap) = if narrow {
        (0., 0., 0.)
    } else if width < 780. {
        (2., ITEM_GAP, RELATED_GAP)
    } else {
        (ITEM_GAP, RELATED_GAP, GROUP_GAP)
    };
    let replay = row()
        .key("timeline-replay")
        .center_y()
        .gap(control_gap)
        .child(
            icon_button(
                t,
                "first-epoch",
                "First epoch",
                Icon::First,
                false,
                selected == 0,
            )
            .help_keys(["Home"])
            .on_press(|s: &mut State| s.select(0)),
        )
        .child(
            icon_button(
                t,
                "prev-epoch",
                "Previous epoch",
                Icon::Previous,
                false,
                selected == 0,
            )
            .help_keys(["←"])
            .on_press(|s: &mut State| s.select(s.cursor().saturating_sub(1))),
        )
        .child(icons::replay_button(t, tr.playing, n < 2).on_press(State::play))
        .child(
            icon_button(
                t,
                "next-epoch",
                "Next epoch",
                Icon::Next,
                false,
                selected + 1 >= n,
            )
            .help_keys(["→"])
            .on_press(|s: &mut State| s.select(s.cursor() + 1)),
        )
        .child(
            icon_button(
                t,
                "last-epoch",
                "Last epoch",
                Icon::Last,
                false,
                selected + 1 >= n,
            )
            .help_keys(["End"])
            .on_press(|s: &mut State| s.select(s.last())),
        );
    let mut bar = row()
        .center_y()
        .gap(related_gap)
        .child(replay)
        .child(
            button(t, "play-rate", speed, false, false)
                .label(i18n::tr("Replay speed"))
                .a11y_value(speed)
                .help(i18n::tr("Replay speed"))
                .help_delay(HELP_DELAY)
                .fill(Color::TRANSPARENT)
                .min_w(if narrow { 32. } else { 36. })
                .on_press(|s: &mut State| s.transport.speed = (s.transport.speed + 1) % 5),
        )
        .child(readout);
    let extra = if tr.anchor.is_some() { 100. } else { 0. } + if s.busy() { 30. } else { 0. };
    let mut spacer = el()
        .key("timeline-spacer")
        .grow(1.)
        .min_w(0.)
        .self_stretch();
    if s.ui.timeline_events && width >= 942. + extra {
        // Reveal the legend within the space between controls as the timeline widens.
        let mut legend = row()
            .key("timeline-event-legend")
            .pin(Some(0.), Some(0.), None, Some(0.))
            .center_y()
            .gap(ITEM_GAP)
            .transition(Transition::none())
            .instant_changes()
            .child(el().key("event-legend").w(1.).h(14.).fill(t.separator));
        for kind in [
            "ACQ",
            "TRK",
            "NAV",
            "FIX",
            "confirmed-loss",
            "trial-failed",
            "lock-restored",
        ] {
            legend = legend.child(
                row()
                    .center_y()
                    .gap(ITEM_GAP)
                    .px(2.)
                    .child(
                        if matches!(
                            kind,
                            "ACQ" | "FIX" | "confirmed-loss" | "trial-failed" | "lock-restored"
                        ) {
                            canvas(
                                Shape::new()
                                    .fill([[4., 0.], [8., 4.], [4., 8.], [0., 4.]], ink(kind, t)),
                            )
                            .size(8., 8.)
                        } else {
                            dot(ink(kind, t)).size(5., 5.)
                        },
                    )
                    .child(literal(
                        match kind {
                            "confirmed-loss" => "LOSS",
                            "trial-failed" => "TRIAL",
                            "lock-restored" => "LOCK",
                            _ => kind,
                        },
                        CAPTION,
                        t.muted,
                    ))
                    .help(i18n::tr(
                        crate::loss::Incident::filter(kind)
                            .map_or(kind, crate::loss::Incident::label),
                    )),
            );
        }
        spacer = spacer.clip_soft(0.).child(legend);
    }
    if s.completed_run_id().is_some() && n > 0 {
        let open = s.research.panel == Some(crate::research::Panel::Notes);
        bar = bar.child(
            icon_button(
                t,
                "timeline-annotations",
                "Annotations",
                Icon::Note,
                open || !s.annotations().is_empty(),
                false,
            )
            .expanded(open)
            .a11y_value(s.annotations().len().to_string())
            .on_press(|s: &mut State| {
                if s.research.panel == Some(crate::research::Panel::Notes) {
                    s.close_research();
                } else {
                    s.show_research(crate::research::Panel::Notes);
                }
            }),
        );
    }
    bar = bar.child(spacer);
    if !narrow && s.busy() && matches!(s.selection, Selection::Latest) {
        bar = bar.child(follow_button(s, t));
    }
    let mut reference = row()
        .key("timeline-reference")
        .center_y()
        .gap(control_gap)
        .child(
            icon_button(
                t,
                "reference-time",
                if tr.anchor.is_some() {
                    "Clear A"
                } else {
                    "Set A"
                },
                Icon::MarkerA,
                tr.anchor.is_some(),
                false,
            )
            .checked(tr.anchor.is_some())
            .on_press(|s: &mut State| {
                s.transport.anchor = if s.transport.anchor.is_some() {
                    None
                } else {
                    Some(s.cursor_ms())
                }
            }),
        );
    if let Some(delta) = delta {
        reference = reference.child(delta);
    }
    let metric_label = if narrow && long_window {
        match metric {
            Metric::Tracking => s.ui.language.choose("Tracked", "跟踪星数"),
            Metric::Power => "dBFS",
            Metric::Cn0 => "C/N₀",
            Metric::Pdop => metric.title(),
        }
    } else {
        metric.title()
    };
    bar = bar.child(reference).child(
        button(t, "metric", metric_label, false, false)
            .px(4.)
            .label(i18n::tr("Cycle timeline measurement"))
            .a11y_value(i18n::tr(metric.title()))
            .help(i18n::tr("Cycle timeline measurement"))
            .help_delay(HELP_DELAY)
            .on_press(|s: &mut State| s.transport.metric = s.transport.metric.next()),
    );
    let zoom = row()
        .key("timeline-zoom")
        .center_y()
        .gap(control_gap)
        .ml(group_gap - related_gap)
        .child(
            icon_button(t, "zoom-out", "Zoom out", Icon::Minus, false, tr.level == 0)
                .on_press(|s: &mut State| s.transport.level = s.transport.level.saturating_sub(1)),
        )
        .child(
            label(format!("{}×", 1u32 << tr.level), MONO, t.muted)
                .key("zoom-level")
                .w(if narrow { 30. } else { 34. })
                .align(rune::Align::Center),
        )
        .child(
            icon_button(
                t,
                "zoom-in",
                "Zoom in",
                Icon::Plus,
                false,
                tr.level >= 8 || span < 4,
            )
            .on_press(|s: &mut State| s.transport.level = (s.transport.level + 1).min(8)),
        );
    bar = bar
        .child(
            icon_button(
                t,
                "events",
                event_log_action(s),
                Icon::Events,
                tr.event_log,
                false,
            )
            .expanded(tr.event_log)
            .controls("event-list")
            .on_press(|s: &mut State| s.set_event_log(!s.transport.event_log)),
        )
        .child(zoom);
    col()
        .key("timeline-panel")
        .fill(t.chrome)
        .border_sides([1., 0., 0., 0.], t.separator)
        .gap(ITEM_GAP)
        .px(PANEL_INSET)
        .py(RELATED_GAP)
        .child(bar.key("timeline-controls"))
        .child(scrub)
}

pub(super) fn events(s: &State, t: Theme, cx: &Cx<State>) -> El {
    let input = text_input(&s.transport.jump, MONO)
        .key("jump-seconds")
        .label(i18n::tr("Time in seconds"))
        .single_line()
        .w(92.)
        .padding(6.)
        .fill(t.field)
        .border(1., t.border)
        .color(t.ink)
        .placeholder(i18n::tr("Seconds"), t.quiet)
        .on_edit(|s: &mut State| &mut s.transport.jump)
        .on_submit(|s: &mut State, _| s.jump_input());
    let list = col()
        .key("event-list")
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .fill(t.panel)
        .px(PANEL_INSET)
        .py(RELATED_GAP)
        .transition(Transition::none())
        .instant_changes()
        .gap(ITEM_GAP)
        .child(
            row()
                .gap(ITEM_GAP)
                .center_y()
                .flex_wrap()
                .child(label("Receiver events", TITLE, t.ink))
                .child(el().grow(1.))
                .child(
                    icon_button(
                        t,
                        "prev-event",
                        "Previous event",
                        Icon::Previous,
                        false,
                        false,
                    )
                    .help_keys(["Shift", "←"])
                    .on_press(|s: &mut State| s.step_event(false)),
                )
                .child(
                    icon_button(t, "next-event", "Next event", Icon::Next, false, false)
                        .help_keys(["Shift", "→"])
                        .on_press(|s: &mut State| s.step_event(true)),
                )
                .child(input)
                .child(
                    icon_button(
                        t,
                        "jump",
                        "Jump to entered time",
                        Icon::Follow,
                        false,
                        false,
                    )
                    .on_press(State::jump_input),
                ),
        );
    event_log::body(s, t, cx, list)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_anchors_and_clamps() {
        assert_eq!(window(12000, 4000, 1), (1000, 6000));
        assert_eq!(window(12000, 11900, 2), (9000, 3000));
        assert_eq!(window(12000, 0, 5), (0, 375));
    }
}

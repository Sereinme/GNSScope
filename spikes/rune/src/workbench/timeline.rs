use super::*;
use crate::{
    actions::Metric,
    telemetry::{event_kind, event_prn},
};
use rune::text_input;
mod ruler;
use ruler::Ruler;
mod scrub;
pub(crate) use scrub::Scrub;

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
        "LOSS" | "NOFIX" | "LOST" | "DROP" => t.danger,
        "FIX" | "RECOVERY" => {
            if t.light {
                color("#098049")
            } else {
                color("#71e3a3")
            }
        }
        "NAV" | "BIT" | "EPH" => t.amber,
        "ACQ" | "REACQ" => {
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
fn marker_kind<'a>(
    events: &'a [String],
    locked_prns: Option<&[bool; 256]>,
    first_detection: bool,
) -> Option<&'a str> {
    events
        .iter()
        .filter(|event| {
            !matches!(event_kind(event), "ACQ" | "LOSS" | "TRK" | "REACQ")
                || locked_prns
                    .is_none_or(|prns| event_prn(event).is_none_or(|prn| prns[usize::from(prn)]))
        })
        .map(|event| event_kind(event))
        .max_by_key(|kind| match *kind {
            "LOSS" => 5,
            "FIX" => 4,
            "REACQ" => 3,
            "NAV" => 2,
            _ => 1,
        })
        // The legacy first-detection summary carries no PRN to verify against lock history.
        .or_else(|| (first_detection && locked_prns.is_none()).then_some("ACQ"))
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
    let mut marks = Vec::new();
    if s.ui.timeline_events {
        for (i, e) in run.epochs.iter().enumerate() {
            let time = run.epoch_ms(i, cfg);
            if !(start..=start + span).contains(&time) {
                continue;
            }
            let f = (time - start) as f32 / span as f32;
            let first_detection = run.detection.is_some_and(|d| d.epoch == i);
            if let Some(kind) =
                marker_kind(&e.telemetry.events, locked_prns.as_ref(), first_detection)
            {
                marks.push((
                    f,
                    ink(kind, t),
                    matches!(kind, "LOSS" | "FIX" | "REACQ" | "ACQ"),
                ));
            }
        }
    }
    let focus = (start..=start + span)
        .contains(&ms)
        .then(|| (ms - start) as f32 / span as f32);
    let mark = tr
        .anchor
        .filter(|a| (start..=start + span).contains(a))
        .map(|a| (a - start) as f32 / span as f32);
    const PAD: f32 = 8.;
    let plot_width = (width - 2. * PAD).max(1.);
    let ruler = Ruler::new(start, span, plot_width);
    let graph_height = if width < 720. { 42. } else { 54. };
    let graph = canvas_with(move |[w, h], _| {
        if w < 2. * PLOT_PAD || h < 24. {
            return Shape::new();
        }
        let baseline = h - 10.;
        let y0 = if marks.is_empty() { 3. } else { 11. };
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
        // Keep incident markers above the samples. Dense navigation updates
        // remain visible without drawing a fence through the measured signal.
        for &(f, c, landmark) in &marks {
            let x = scale_x(f, w);
            shape = if landmark {
                shape.fill([[x, 1.], [x + 3.6, 4.6], [x, 8.2], [x - 3.6, 4.6]], c)
            } else {
                shape.rounded_rect([x - 2., 2.5, 4., 4.], 2., c)
            };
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
    .radius(5.)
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
        .view(t, visible, n > 0)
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
    });
    // Reserve one column for both readouts, including their three-digit seconds.
    let readout = if narrow {
        let mut stack = col().min_w(98.).px(3.).child(cursor_time);
        if let Some(delta) = delta.take() {
            stack = stack.child(delta);
        }
        stack
    } else {
        cursor_time.px(4.)
    };
    let mut bar = row()
        .center_y()
        .gap(if narrow { 0. } else { 2. })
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
        )
        .child(
            button(t, "play-rate", speed, false, false)
                .label(i18n::tr("Replay speed"))
                .a11y_value(speed)
                .help(i18n::tr("Replay speed"))
                .help_delay(HELP_DELAY)
                .fill(t.field)
                .min_w(if narrow { 32. } else { 36. })
                .on_press(|s: &mut State| s.transport.speed = (s.transport.speed + 1) % 5),
        )
        .child(readout);
    let extra = if tr.anchor.is_some() { 100. } else { 0. } + if s.busy() { 30. } else { 0. };
    if s.ui.timeline_events && width >= 942. + extra {
        bar = bar.child(el().key("event-legend").w(1.).h(14.).fill(t.border));
        for kind in ["ACQ", "TRK", "NAV", "FIX", "LOSS"] {
            bar = bar.child(
                row()
                    .center_y()
                    .gap(4.)
                    .px(4.)
                    .child(if matches!(kind, "ACQ" | "FIX" | "LOSS") {
                        canvas(
                            Shape::new()
                                .fill([[4., 0.], [8., 4.], [4., 8.], [0., 4.]], ink(kind, t)),
                        )
                        .size(8., 8.)
                    } else {
                        dot(ink(kind, t)).size(5., 5.)
                    })
                    .child(literal(kind, CAPTION, t.muted)),
            );
        }
    }
    bar = bar.child(el().grow(1.));
    if !narrow && s.busy() && matches!(s.selection, Selection::Latest) {
        bar = bar.child(follow_button(s, t));
    }
    let mut reference = row().center_y().gap(2.).child(
        icon_button(
            t,
            "reference-time",
            if tr.anchor.is_some() {
                "Clear A"
            } else {
                "Set A"
            },
            Icon::Flag,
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
    bar = bar.child(reference).child(
        button(t, "metric", metric.title(), false, false)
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
        .fill(t.field)
        .radius(7.)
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
            .on_press(|s: &mut State| s.transport.event_log = !s.transport.event_log),
        )
        .child(zoom);
    panel(t)
        .key("timeline-panel")
        .gap(3.)
        .px(PAD)
        .py(5.)
        .child(bar.key("timeline-controls"))
        .child(scrub)
}

pub(super) fn events(s: &State, t: Theme) -> El {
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
    let mut list = panel(t)
        .key("event-list")
        .gap(3.)
        .child(
            row()
                .gap(6.)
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
        )
        .child(divider(t));
    let Some(r) = s.display_run() else {
        return list;
    };
    let total = r
        .epochs
        .iter()
        .map(|e| e.telemetry.events.len())
        .sum::<usize>();
    if total == 0 {
        return list.child(
            label(
                "No receiver events saved for this recording.",
                BODY,
                t.quiet,
            )
            .py(10.),
        );
    }
    let before = r
        .epochs
        .iter()
        .take(s.cursor())
        .map(|e| e.telemetry.events.len())
        .sum::<usize>();
    let skip = before.saturating_sub(40).min(total.saturating_sub(120));
    if total > 120 {
        list = list.child(label(
            format!(
                "{}–{} of {total} events around the cursor",
                skip + 1,
                skip + 120
            ),
            MONO,
            t.quiet,
        ));
    }
    let entries = r
        .epochs
        .iter()
        .enumerate()
        .flat_map(|(i, e)| e.telemetry.events.iter().map(move |ev| (i, ev)))
        .skip(skip)
        .take(120);
    for (idx, (i, ev)) in entries.enumerate() {
        let kind = event_kind(ev);
        let prn = event_prn(ev);
        let active = i == s.cursor();
        list = list.child(
            row()
                .key(format!("event-{}", idx + skip))
                .role("button")
                .focusable(true)
                .focus_ring(1., 0., t.cyan)
                .cursor(Cursor::Pointer)
                .center_y()
                .gap(8.)
                .px(8.)
                .py(6.)
                .fill(if active { t.cyan.alpha(0.13) } else { t.field })
                .hover(t.cyan.alpha(0.1))
                .child(
                    label(
                        time_readout(r.epoch_ms(i, s.shown_settings())),
                        MONO,
                        t.muted,
                    )
                    .w(98.),
                )
                .child(label(kind, CAPTION, ink(kind, t)).w(72.))
                .child(
                    label(ev.strip_prefix(kind).unwrap_or(ev).trim(), MONO, t.ink)
                        .truncate()
                        .min_w(0.)
                        .grow(1.),
                )
                .on_press(move |s: &mut State| {
                    s.select(i);
                    s.focus_prn = prn;
                    s.transport.event_log = false;
                }),
        );
    }
    list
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

    #[test]
    fn lock_metrics_filter_markers_before_priority_and_skip_unverified_detection() {
        let mut prns = [false; 256];
        for kind in ["ACQ", "LOSS", "TRK", "REACQ"] {
            let events = [format!("{kind} G16")];
            assert_eq!(marker_kind(&events, Some(&prns), true), None);
            assert_eq!(marker_kind(&events, None, true), Some(kind));
        }
        assert_eq!(marker_kind(&[], Some(&prns), true), None);
        assert_eq!(marker_kind(&[], None, true), Some("ACQ"));
        for event in ["NAV G16 SF1", "FIX Kalman"] {
            let events = ["LOSS G16".into(), event.into()];
            assert_eq!(
                marker_kind(&events, Some(&prns), true),
                Some(event_kind(event))
            );
        }
        prns[16] = true;
        assert_eq!(
            marker_kind(&["ACQ G16".into()], Some(&prns), true),
            Some("ACQ")
        );
        assert_eq!(
            marker_kind(&["LOSS G16".into()], Some(&prns), false),
            Some("LOSS")
        );
    }
}

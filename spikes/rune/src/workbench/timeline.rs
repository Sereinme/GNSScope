use super::*;
use crate::{
    actions::Metric,
    telemetry::{event_kind, event_prn},
};
use rune::text_input;

pub(super) fn ink(kind: &str, t: Theme) -> Color {
    match kind {
        "LOSS" | "NOFIX" | "LOST" | "DROP" => t.danger,
        "FIX" | "RECOVERY" => {
            if t.base == color("#e6edf3") {
                color("#098049")
            } else {
                color("#71e3a3")
            }
        }
        "NAV" | "BIT" | "EPH" => t.amber,
        "ACQ" | "REACQ" => color("#859cfa"),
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
fn time_label(ms: usize) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else if ms < 60_000 {
        format!("{:.2} s", ms as f64 / 1000.)
    } else {
        format!("{:02}:{:04.1}", ms / 60_000, (ms % 60_000) as f64 / 1000.)
    }
}
fn metric_value(e: &crate::receiver::Epoch, metric: Metric, prn: Option<u8>) -> Option<f32> {
    let svs = &e.telemetry.satellites;
    match metric {
        Metric::Power => Some(e.rms_dbfs),
        Metric::Tracking => Some(svs.iter().filter(|sv| sv.doppler.is_some()).count() as f32),
        Metric::Pdop => e.telemetry.position.as_ref()?.pdop.map(|p| p as f32),
        Metric::Cn0 => {
            let (sum, n) = svs
                .iter()
                .filter(|sv| prn.is_none_or(|p| p == sv.prn))
                .filter_map(|sv| sv.cn0)
                .fold((0., 0), |(sum, n), v| (sum + v, n + 1));
            (n > 0).then(|| (sum / n as f64) as f32)
        }
    }
}
fn transport_button(
    t: Theme,
    key: &'static str,
    name: &'static str,
    icon: usize,
    disabled: bool,
) -> El {
    let c = if disabled {
        t.quiet.alpha(0.5)
    } else if icon == 2 || icon == 5 {
        t.cyan
    } else {
        t.muted
    };
    let mut shape = Shape::new();
    if icon == 5 {
        for x in [6., 11.] {
            shape = shape.stroke(vec![[x, 3.], [x, 14.]], 2.4, c);
        }
    } else if icon == 2 {
        shape = shape.fill(vec![[5., 2.], [15., 8.5], [5., 15.]], c);
    } else {
        let dir = if icon < 2 { -1. } else { 1. };
        let x = if matches!(icon, 0 | 4) {
            8.5 - dir * 1.5
        } else {
            8.5
        };
        shape = shape.stroke(
            vec![
                [x - dir * 2.5, 3.5],
                [x + dir * 2.5, 8.5],
                [x - dir * 2.5, 13.5],
            ],
            1.6,
            c,
        );
        if matches!(icon, 0 | 4) {
            let end = 8.5 + dir * 5.;
            shape = shape.stroke(vec![[end, 3.], [end, 14.]], 1.5, c);
        }
    }
    el().key(key)
        .label(i18n::tr(name))
        .role("button")
        .focusable(!disabled)
        .disabled(disabled)
        .cursor(if disabled {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .radius(3.)
        .size(26., 24.)
        .center()
        .hover(t.cyan.alpha(0.14))
        .press(t.cyan.alpha(0.2))
        .focus_ring(1., 1., t.cyan)
        .child(canvas(shape).size(17., 17.))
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
    let (start, span) = window(duration, ms, tr.level);
    let metric = tr.metric;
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
                metric_value(e, metric, s.focus_prn),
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
            if let Some(event) = e
                .telemetry
                .events
                .iter()
                .max_by_key(|ev| match event_kind(ev) {
                    "LOSS" => 5,
                    "FIX" => 4,
                    "REACQ" => 3,
                    "NAV" => 2,
                    _ => 1,
                })
            {
                marks.push((f, ink(event_kind(event), t)));
            } else if run.detection.is_some_and(|d| d.epoch == i) {
                marks.push((f, ink("ACQ", t)));
            }
        }
    }
    let focus = ms.saturating_sub(start) as f32 / span as f32;
    let mark = tr
        .anchor
        .filter(|a| (start..=start + span).contains(a))
        .map(|a| (a - start) as f32 / span as f32);
    let ticks = if width >= 850. { 8 } else { 4 };
    let graph = canvas_with(move |[w, h], _| {
        let mut shape = Shape::new();
        let y = h - 2.;
        shape = shape.stroke(vec![[PLOT_PAD, y], [w - PLOT_PAD, y]], 1., t.border);
        for i in 0..=ticks * 10 {
            let x = scale_x(i as f32 / (ticks * 10) as f32, w);
            let tick = if i % 10 == 0 {
                h - 3.
            } else if i % 5 == 0 {
                7.
            } else {
                3.
            };
            shape = shape.stroke(
                vec![[x, y - tick], [x, y]],
                1.,
                if i % 10 == 0 { t.border } else { t.grid },
            );
        }
        for segment in pts.split(|(_, v)| v.is_none()) {
            let trace = segment
                .iter()
                .filter_map(|(f, v)| {
                    v.map(|z| [scale_x(*f, w), scale_y(z, low, high, h - 3.) + 3.])
                })
                .collect();
            shape = profile(shape, trace, h + 4., t.cyan.alpha(0.85));
        }
        for &(f, c) in &marks {
            let x = scale_x(f, w);
            shape = shape
                .stroke(vec![[x, 5.], [x, y]], 1., c.alpha(0.47))
                .fill(vec![[x, 1.], [x + 3.6, 4.6], [x, 8.2], [x - 3.6, 4.6]], c);
        }
        if let Some(f) = mark {
            let x = scale_x(f, w);
            shape = shape.stroke(vec![[x, 0.], [x, y]], 1.7, t.amber);
        }
        let x = scale_x(focus, w);
        shape
            .stroke(vec![[x, 0.], [x, h]], 1.6, t.ink)
            .fill(vec![[x - 5., 0.], [x + 5., 0.], [x, 7.]], t.ink)
    })
    .key("timeline")
    .w_full()
    .h(if width < 720. { 34. } else { 45. })
    .fill(t.field)
    .role("slider")
    .label(i18n::tr("Time cursor"))
    .a11y_value(format!("{ms} milliseconds"))
    .range_value(selected as f64, 0., n.saturating_sub(1) as f64)
    .focusable(true)
    .focus_ring(1., 1., t.cyan)
    .cursor(Cursor::Crosshair)
    .on_drag(move |s: &mut State, d, _| {
        if d.phase == Phase::Down {
            d.data = s.cursor() as f32;
        }
        if d.cancelled() {
            s.select(d.data as usize);
            return;
        }
        if d.clicks == 2 {
            s.transport.level = 0;
            return;
        }
        let f = ((d.x - PLOT_PAD) / (d.w - 2. * PLOT_PAD).max(1.)).clamp(0., 1.);
        // Keep a zoomed drag anchored to its original sample, even as the display recentres.
        let origin = s
            .display_run()
            .map_or(0, |r| r.epoch_ms(d.data as usize, s.shown_settings()));
        let (offset, len) = window(duration, origin, s.transport.level);
        s.goto_ms(offset + (f * len as f32).round() as usize);
    });
    let mut bar = row()
        .center_y()
        .gap(2.)
        .child(
            transport_button(t, "first-epoch", "First epoch", 0, selected == 0)
                .on_press(|s: &mut State| s.select(0)),
        )
        .child(
            transport_button(t, "prev-epoch", "Previous epoch", 1, selected == 0)
                .on_press(|s: &mut State| s.select(s.cursor().saturating_sub(1))),
        )
        .child(
            transport_button(
                t,
                "play",
                if tr.playing {
                    "Pause replay"
                } else {
                    "Play replay"
                },
                if tr.playing { 5 } else { 2 },
                n < 2,
            )
            .on_press(State::play),
        )
        .child(
            transport_button(t, "next-epoch", "Next epoch", 3, selected + 1 >= n)
                .on_press(|s: &mut State| s.select(s.cursor() + 1)),
        )
        .child(
            transport_button(t, "last-epoch", "Last epoch", 4, selected + 1 >= n)
                .on_press(|s: &mut State| s.select(s.last())),
        )
        .child(
            button(
                t,
                "play-rate",
                ["1×", "2×", "4×", "¼×", "½×"][tr.speed % 5],
                false,
                false,
            )
            .label(i18n::tr("Replay speed"))
            .on_press(|s: &mut State| s.transport.speed = (s.transport.speed + 1) % 5),
        )
        .child(
            label(format!("T + {}", time_readout(ms)), MONO, t.cyan)
                .key("cursor-time")
                .px(7.),
        );
    if s.ui.timeline_events && width >= 900. {
        bar = bar.child(el().key("event-legend").w(1.).h(14.).fill(t.border));
        for kind in ["ACQ", "TRK", "NAV", "FIX", "LOSS"] {
            bar = bar.child(
                row()
                    .center_y()
                    .gap(4.)
                    .px(4.)
                    .child(dot(ink(kind, t)))
                    .child(literal(kind, CAPTION, t.muted)),
            );
        }
    }
    bar = bar.child(el().grow(1.));
    if s.busy() && matches!(s.selection, Selection::Latest) {
        bar = bar.child(button(t, "follow", "Follow", s.follow, false).on_press(
            |s: &mut State| {
                s.follow = !s.follow;
                if s.follow {
                    s.transport.playing = false;
                    s.set_index(s.last());
                }
            },
        ));
    }
    if width >= 1060. {
        bar = bar.child(
            button(
                t,
                "reference-time",
                if tr.anchor.is_some() {
                    "Clear A"
                } else {
                    "Set A"
                },
                tr.anchor.is_some(),
                false,
            )
            .on_press(|s: &mut State| {
                s.transport.anchor = if s.transport.anchor.is_some() {
                    None
                } else {
                    Some(s.cursor_ms())
                }
            }),
        );
        if let Some(a) = tr.anchor {
            bar = bar.child(
                label(
                    format!("Δ {:+.3} s", (ms as f64 - a as f64) / 1000.),
                    MONO,
                    t.amber,
                )
                .px(5.),
            );
        }
    }
    if width > 650. {
        bar = bar.child(
            button(t, "metric", metric.title(), false, false)
                .label(i18n::tr("Cycle timeline measurement"))
                .on_press(|s: &mut State| s.transport.metric = s.transport.metric.next()),
        );
    }
    bar = bar
        .child(
            button(t, "events", "Events", tr.event_log, false)
                .on_press(|s: &mut State| s.transport.event_log = !s.transport.event_log),
        )
        .child(
            button(t, "zoom-out", "−", false, tr.level == 0)
                .label(i18n::tr("Zoom out"))
                .on_press(|s: &mut State| s.transport.level = s.transport.level.saturating_sub(1)),
        )
        .child(label(format!("{}×", 1u32 << tr.level), MONO, t.muted).px(4.))
        .child(
            button(t, "zoom-in", "+", false, tr.level >= 8 || span < 4)
                .label(i18n::tr("Zoom in"))
                .on_press(|s: &mut State| s.transport.level = (s.transport.level + 1).min(8)),
        );
    let mut axis = row().px(PLOT_PAD).justify_between();
    for k in 0..=ticks {
        axis = axis.child(label(
            time_label(start + span * k / ticks),
            TextStyle::new(10.5, 520.).mono(),
            t.quiet,
        ));
    }
    panel(t)
        .key("timeline-panel")
        .gap(3.)
        .px(8.)
        .py(5.)
        .child(bar)
        .child(graph)
        .child(axis)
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
                    button(t, "prev-event", "Previous", false, false)
                        .on_press(|s: &mut State| s.step_event(false)),
                )
                .child(
                    button(t, "next-event", "Next", false, false)
                        .on_press(|s: &mut State| s.step_event(true)),
                )
                .child(input)
                .child(button(t, "jump", "Go", true, false).on_press(State::jump_input)),
        )
        .child(
            label(
                "Select an event to inspect the same instant across every analysis view.",
                BODY,
                t.muted,
            )
            .wrap(),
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
}

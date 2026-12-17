//! CM diagnostics use absolute code origins, including across gaps in tracking.
use super::*;
use crate::cm::{Epoch, Preview};
use gnss_core::l2cm::{EventKind, SAMPLE_RATE, State as Channel};

pub(super) fn limits(s: &State, t: Theme) -> El {
    literal(
        s.ui.language.choose(
            "One satellite · Full recording · CM only. No CL, CNAV, pseudoranges or PVT.",
            "单星整段预览，仅跟踪 CM。不支持 CL、CNAV、伪距或 PVT。",
        ),
        UI_BODY,
        t.muted,
    )
    .wrap()
    .key("cm-limits")
}

pub(super) fn status(s: &State, state: Channel) -> &'static str {
    let l = s.ui.language;
    match state {
        Channel::Searching => l.choose("Searching", "搜索中"),
        Channel::PullIn => l.choose("Trial tracking", "试跟踪"),
        Channel::Locked => l.choose("Locked", "已锁定"),
        Channel::Weak => l.choose("Weak", "弱信号"),
        Channel::Lost => l.choose("Lost", "失锁"),
    }
}

pub(super) fn summary(s: &State, cm: &Preview, t: Theme) -> El {
    let l = s.ui.language;
    let mut body = col()
        .gap(RELATED_GAP)
        .child(divider(t))
        .child(label(l.choose("Full recording", "整段统计"), TITLE, t.ink))
        .child(
            readout_row(l.choose("Final state", "结束状态"), status(s, cm.state), t)
                .key("cm-final-state"),
        );
    for (key, title, count) in [
        ("cm-epochs", l.choose("Epochs", "历元数"), cm.epoch_count),
        (
            "cm-locked",
            l.choose("Locked epochs", "锁定历元"),
            cm.locked_epochs,
        ),
        (
            "cm-candidates",
            l.choose("All candidates", "全部候选"),
            cm.candidates.into(),
        ),
        (
            "cm-trials",
            l.choose("Failed trials", "试跟踪失败"),
            cm.trial_failures.into(),
        ),
        (
            "cm-losses",
            l.choose("Lock losses", "失锁"),
            cm.losses.into(),
        ),
        (
            "cm-reacq-candidates",
            l.choose("Reacquisition candidates", "重捕候选"),
            cm.reacquisition_candidates.into(),
        ),
        (
            "cm-recovered",
            l.choose("Confirmed recoveries", "确认恢复"),
            cm.reacquisitions.into(),
        ),
    ] {
        body = body.child(readout_row(title, count.to_string(), t).key(key));
    }
    body
}

fn seconds(n: u64) -> f64 {
    n as f64 / SAMPLE_RATE as f64
}

fn plot(
    cm: &Preview,
    selected: &Epoch,
    key: &'static str,
    value: fn(&Epoch) -> f64,
    t: Theme,
) -> El {
    let first = cm.epochs[0].sample;
    let span = (cm.epochs.back().unwrap().sample - first).max(1);
    let fraction = move |n| (n - first) as f32 / span as f32;
    let cursor = fraction(selected.sample);
    let mut traces = Vec::new();
    let mut last = None;
    let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
    for e in &cm.epochs {
        if last.is_none_or(|sample| e.sample - sample > SAMPLE_RATE * 3 / 100) {
            traces.push(Vec::new());
        }
        let y = value(e) as f32;
        lo = lo.min(y);
        hi = hi.max(y);
        traces.last_mut().unwrap().push((fraction(e.sample), y));
        last = Some(e.sample);
    }
    if hi == lo {
        lo -= 0.5;
        hi += 0.5;
    }
    let chart = canvas_with(move |[w, h], _| {
        let mut shape = grid(w, h, 6, 2, t);
        for trace in &traces {
            // Draw each pixel's extrema in original time order. Avoid tessellating
            // a filled polygon with thousands of subpixel edges on every seek.
            let mut points = Vec::new();
            for bin in trace.chunk_by(|a, b| scale_x(a.0, w) as i32 == scale_x(b.0, w) as i32) {
                let mut low = bin[0];
                let mut high = low;
                for &point in bin {
                    if point.1 < low.1 {
                        low = point;
                    }
                    if point.1 > high.1 {
                        high = point;
                    }
                }
                if low.0 > high.0 {
                    std::mem::swap(&mut low, &mut high);
                }
                points.push([scale_x(low.0, w), scale_y(low.1, lo, hi, h)]);
                if low != high {
                    points.push([scale_x(high.0, w), scale_y(high.1, lo, hi, h)]);
                }
            }
            shape = if points.len() == 1 {
                profile(shape, points, h, t.cyan)
            } else {
                shape.stroke(points, 1.25, t.cyan)
            };
        }
        let x = scale_x(cursor, w);
        shape.stroke(vec![[x, 0.], [x, h]], 1., t.ink)
    })
    .key(key)
    .h(104.)
    .min_w(0.)
    .grow(1.)
    .cursor(Cursor::Crosshair)
    .on_drag(move |s: &mut State, d, _| {
        if d.phase == Phase::Down {
            d.data = s.cursor() as f32;
        }
        if d.cancelled() {
            s.seek(d.data as usize);
            return;
        }
        let f = ((d.x - PLOT_PAD) / (d.w - 2. * PLOT_PAD).max(1.)).clamp(0., 1.);
        if let Some(cm) = s.display_run().and_then(|r| r.cm.as_deref()) {
            s.seek(cm.index(first + (span as f64 * f as f64).round() as u64));
        }
        if d.phase == Phase::Up {
            s.finish_seek(d.data as usize);
        }
    });
    row()
        .gap(ITEM_GAP)
        .child(
            col()
                .w(78.)
                .justify_between()
                .child(literal(format!("{hi:.2}"), MONO, t.muted))
                .child(literal(format!("{lo:.2}"), MONO, t.muted)),
        )
        .child(chart)
}

pub(super) fn view(s: &State, cm: &Preview, t: Theme) -> El {
    let l = s.ui.language;
    let mut body = panel(t)
        .gap(RELATED_GAP)
        .key("cm-diagnostics")
        .child(
            row()
                .center_y()
                .gap(RELATED_GAP)
                .flex_wrap()
                .child(
                    literal(format!("GPS L2C CM   /   G{:02}", cm.prn), TITLE, t.ink)
                        .key("cm-identity"),
                )
                .child(literal(cm.key(), MONO, t.muted).key("cm-key"))
                .child(el().grow(1.))
                .child(
                    button(
                        t,
                        "cm-export",
                        l.choose("Diagnostics CSV", "诊断 CSV"),
                        false,
                        false,
                    )
                    .on_press_tx(State::export_csv),
                ),
        )
        .child(limits(s, t))
        .child(divider(t));
    if cm.epoch_count > cm.epochs.len() as u64 || cm.event_count > cm.events.len() as u64 {
        body = body.child(
            literal(
                format!(
                    "{}   {} / {}   ·   {} / {}",
                    l.choose(
                        "Recent epochs and events retained for replay and CSV",
                        "回放及 CSV 保留的最近历元和事件"
                    ),
                    cm.epochs.len(),
                    cm.epoch_count,
                    cm.events.len(),
                    cm.event_count
                ),
                UI_BODY,
                t.amber,
            )
            .wrap(),
        );
    }
    if let Some(e) = cm.epochs.get(s.cursor()) {
        let i = s.cursor();
        let index = cm.epoch_count - cm.epochs.len() as u64 + i as u64 + 1;
        let ink = match e.state {
            Channel::Locked => t.cyan,
            Channel::Lost => t.danger,
            _ => t.amber,
        };
        body = body.child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .flex_wrap()
                .child(
                    icon_button(t, "first-epoch", "First epoch", Icon::First, false, i == 0)
                        .on_press(|s: &mut State| s.select(0)),
                )
                .child(
                    icon_button(
                        t,
                        "previous-epoch",
                        "Previous epoch",
                        Icon::Previous,
                        false,
                        i == 0,
                    )
                    .on_press(|s: &mut State| s.select(s.cursor().saturating_sub(1))),
                )
                .child(
                    icons::replay_button(t, s.transport.playing, s.last() == 0)
                        .on_press(State::play),
                )
                .child(
                    icon_button(
                        t,
                        "next-epoch",
                        "Next epoch",
                        Icon::Next,
                        false,
                        i == s.last(),
                    )
                    .on_press(|s: &mut State| s.select(s.cursor() + 1)),
                )
                .child(
                    icon_button(
                        t,
                        "last-epoch",
                        "Last epoch",
                        Icon::Last,
                        false,
                        i == s.last(),
                    )
                    .on_press(|s: &mut State| s.select(s.last())),
                )
                .child(
                    literal(
                        format!("{} {index} / {}", l.choose("Epoch", "历元"), cm.epoch_count),
                        MONO,
                        t.muted,
                    )
                    .key("receiver-status"),
                )
                .child(el().grow(1.))
                .child(literal(status(s, e.state), TITLE, ink).key("cm-state"))
                .child(
                    literal(format!("T + {:.6} s", seconds(e.sample)), MONO, t.ink)
                        .key("cursor-time"),
                ),
        );
        let mut readings = row().gap(GROUP_GAP).flex_wrap().py(ITEM_GAP);
        for (key, title, value) in [
            (
                "cm-sample",
                l.choose("Code origin · sample", "码起点 · 样本"),
                e.sample.to_string(),
            ),
            (
                "cm-delay",
                l.choose("Delay · samples", "码延迟 · 样本"),
                e.delay_samples.to_string(),
            ),
            (
                "cm-doppler",
                l.choose("Doppler", "多普勒"),
                format!("{:+.2} Hz", e.doppler_hz),
            ),
            (
                "cm-ratio",
                l.choose("Prompt ratio", "提示相关功率比"),
                format!("{:.3}", e.ratio),
            ),
            (
                "cm-coherence",
                l.choose("Coherence", "相干度"),
                format!("{:.4}", e.coherence),
            ),
            (
                "cm-phase",
                l.choose("Phase residual", "相位残差"),
                format!("{:+.4} rad", e.phase_error_rad),
            ),
        ] {
            readings = readings.child(
                col()
                    .grow(1.)
                    .gap(ITEM_GAP)
                    .child(literal(title, UI_DETAIL, t.muted))
                    .child(literal(value, MONO, t.ink).key(key)),
            );
        }
        body = body
            .child(readings)
            .child(divider(t))
            .child(label(l.choose("Doppler · Hz", "多普勒 · Hz"), TITLE, t.ink))
            .child(plot(cm, e, "cm-doppler-chart", |e| e.doppler_hz, t))
            .child(label(
                l.choose("Prompt power ratio · linear", "提示相关功率比 · 线性"),
                TITLE,
                t.ink,
            ))
            .child(plot(cm, e, "cm-ratio-chart", |e| e.ratio, t))
            .child(
                row()
                    .justify_between()
                    .pl(82.)
                    .child(literal(
                        format!("{:.3} s", seconds(cm.epochs[0].sample)),
                        MONO,
                        t.muted,
                    ))
                    .child(literal(
                        format!("{:.3} s", seconds(cm.epochs.back().unwrap().sample)),
                        MONO,
                        t.muted,
                    )),
            );
    } else {
        body = body
            .child(literal(status(s, cm.state), TITLE, t.amber).key("cm-state"))
            .child(literal(
                l.choose("No complete tracking epochs.", "没有完整跟踪历元。"),
                UI_BODY,
                t.muted,
            ));
    }
    let timing = l.choose(
        "Code origin → decision end (exclusive) · Absolute IQ samples. Candidates require three valid epochs for lock.",
        "码起点 → 判决终点（不含） · 绝对 IQ 样本。连续三个有效历元后才确认锁定。",
    );
    body = body
        .child(divider(t))
        .child(label(l.choose("Events", "事件"), TITLE, t.ink))
        .child(literal(timing, UI_DETAIL, t.muted).wrap());
    for (i, event) in cm.events.iter().enumerate() {
        let (title, ink) = match event.kind {
            EventKind::Acquired => (l.choose("Candidate", "捕获候选"), t.amber),
            EventKind::Reacquired => (l.choose("Reacquisition candidate", "重捕候选"), t.amber),
            EventKind::Locked => (l.choose("Confirmed lock", "确认锁定"), t.cyan),
            EventKind::TrialFailed => (l.choose("Trial failed", "试跟踪失败"), t.amber),
            EventKind::Lost => (l.choose("Lock lost", "失锁"), t.danger),
        };
        let index = cm.index(event.sample);
        let ratio = if matches!(event.kind, EventKind::Acquired | EventKind::Reacquired) {
            l.choose("Peak / mean", "峰均比")
        } else {
            l.choose("Prompt ratio", "提示相关功率比")
        };
        let item = row()
            .py(RELATED_GAP)
            .gap(RELATED_GAP)
            .flex_wrap()
            .center_y()
            .key(format!("cm-event-{i}"))
            .child(literal(title, UI_BODY, ink).min_w(130.))
            .child(literal(
                format!("{} → {}", event.sample, event.decision_sample_exclusive),
                MONO,
                t.ink,
            ))
            .child(literal(
                format!(
                    "{:.6} → {:.6} s",
                    seconds(event.sample),
                    seconds(event.decision_sample_exclusive)
                ),
                MONO,
                t.muted,
            ))
            .child(el().grow(1.))
            .child(literal(
                format!("{:+.1} Hz   {ratio} {:.2}", event.doppler_hz, event.ratio),
                MONO,
                t.muted,
            ));
        body = body.child(
            if cm
                .epochs
                .get(index)
                .is_some_and(|e| e.sample.abs_diff(event.sample) <= 3)
            {
                item.role("button")
                    .focusable(true)
                    .hover(t.field)
                    .cursor(Cursor::Pointer)
                    .on_press(move |s: &mut State| s.select(index))
            } else {
                item
            },
        );
    }
    if s.compact() || !s.configuration_open {
        body = body.child(summary(s, cm, t));
    }
    body
}

use super::*;
use crate::loss::{Evidence, Loss, PriorSnapshot};
use crate::receiver::Run;
use crate::telemetry::Channel;
use crate::workspace::Analysis;

pub(super) fn view(
    pane: &Analysis<'_>,
    t: Theme,
    run: &Run,
    loss: Loss,
    evidence: &Evidence<'_>,
) -> El {
    let rate = pane.shown_settings().sample_rate_hz.max(1) as f64;
    let elapsed = |i: usize| format!("{:.3} s", run.epochs[i].start_sample as f64 / rate);
    let duration = |i: usize| {
        format!(
            "{:.3} s",
            run.epochs[i]
                .start_sample
                .saturating_sub(run.epochs[loss.epoch].start_sample) as f64
                / rate
        )
    };
    let choices = loss.comparisons(run, loss.interval(run, evidence, rate), rate);
    let step = |key, title, icon, target: Option<Loss>| {
        let button = icon_button(
            t,
            pane.control_key(key),
            title,
            icon,
            false,
            target.is_none(),
        );
        match target {
            Some(target) => button.on_press(move |s: &mut State| {
                s.investigate_loss(target);
            }),
            None => button,
        }
    };
    let jump = |key, title: &'static str, epoch: usize, time: String| {
        button(t, key, title, false, false)
            .key(pane.control_key(key))
            .help(format!("{} · {time}", i18n::tr(title)))
            .child(label(time, MONO, t.ink))
            .on_press(move |s: &mut State| s.select(epoch))
    };
    let has_choices = !choices.is_empty();
    let picking = has_choices && pane.diagnostics.choose_loss_peer;
    let compare = icon_button(
        t,
        pane.control_key("loss-review-compare"),
        if has_choices {
            "Compare another satellite"
        } else {
            "No satellite has comparable measurements"
        },
        Icon::Split,
        picking,
        !has_choices,
    )
    .expanded(picking);
    let compare = if has_choices {
        compare.on_press(|s: &mut State| {
            s.diagnostics.choose_loss_peer = !s.diagnostics.choose_loss_peer;
        })
    } else {
        compare
    };
    let header = row()
        .center_y()
        .flex_wrap()
        .gap(ITEM_GAP)
        .child(jump(
            "loss-review-event",
            evidence.incident.label(),
            loss.epoch,
            elapsed(loss.epoch),
        ))
        .child(
            label(
                evidence.incident.label(),
                UI_DETAIL,
                super::timeline::ink(evidence.incident.key(), t),
            )
            .key("loss-review-classification")
            .help(evidence.message),
        )
        .child(
            literal(evidence.message, MONO, t.muted)
                .key("loss-review-message")
                .min_w(0.)
                .grow(1.)
                .truncate()
                .help(evidence.message)
                .help_delay(HELP_DELAY),
        )
        .child(step(
            "loss-review-previous",
            "Previous loss for this satellite",
            Icon::Previous,
            evidence.previous,
        ))
        .child(step(
            "loss-review-next",
            "Next loss for this satellite",
            Icon::Next,
            evidence.next,
        ))
        .child(compare);
    let mut snapshots = row().center_y().flex_wrap().gap(RELATED_GAP);
    let prior = evidence.prior.as_ref();
    if let Some(earlier_lock) = evidence
        .before
        .filter(|&i| prior.is_none_or(|prior| prior.epoch != i))
    {
        snapshots = snapshots.child(jump(
            "loss-review-before",
            "Last confirmed lock",
            earlier_lock,
            elapsed(earlier_lock),
        ));
    }
    snapshots = if let Some(i) = evidence.recovery {
        snapshots
            .child(jump("loss-review-recovery", "Lock restored", i, elapsed(i)))
            .child(
                literal(
                    format!("{} · {}", i18n::tr("Observed loss interval"), duration(i)),
                    UI_DETAIL,
                    t.ink,
                )
                .key("loss-review-duration"),
            )
    } else if evidence.incident == crate::loss::Incident::ConfirmedLoss {
        snapshots.child(
            literal(
                format!(
                    "{} · {}",
                    i18n::tr("No confirmed recovery through"),
                    elapsed(evidence.observed_until)
                ),
                UI_DETAIL,
                t.muted,
            )
            .key("loss-review-unrecovered"),
        )
    } else {
        snapshots
    };
    if let Some((i, state)) = evidence.after
        && evidence.recovery != Some(i)
    {
        snapshots = snapshots.child(jump(
            "loss-review-after",
            "Next saved channel state",
            i,
            format!("{} · {}", elapsed(i), i18n::tr(channel_label(state))),
        ));
    }
    col()
        .key("loss-review")
        .gap(ITEM_GAP)
        .min_w(0.)
        .child(header)
        .child(prior.map_or_else(
            || label("No preceding snapshot", UI_DETAIL, t.muted).key("loss-review-prior-missing"),
            |prior| {
                prior_evidence(
                    pane,
                    t,
                    prior,
                    evidence.before == Some(prior.epoch),
                    elapsed(prior.epoch),
                    rate,
                )
            },
        ))
        .child(snapshots)
        .children(picking.then(|| {
            choices
                .into_iter()
                .fold(row().gap(ITEM_GAP).flex_wrap(), |choices, prn| {
                    let key = pane.control_key(&format!("loss-compare-g{prn:02}"));
                    choices.child(
                        row()
                            .key(key)
                            .role("button")
                            .focusable(true)
                            .cursor(Cursor::Pointer)
                            .help(format!(
                                "{} G{prn:02}",
                                i18n::tr("Compare another satellite")
                            ))
                            .focus_ring(1., 0., t.cyan)
                            .hover(t.ink.alpha(0.08))
                            .center()
                            .h(26.)
                            .px(RELATED_GAP)
                            .child(literal(format!("G{prn:02}"), MONO, t.ink))
                            .on_press(move |s: &mut State| {
                                s.compare_loss(prn);
                                s.diagnostics.choose_loss_peer = false;
                            }),
                    )
                })
        }))
        .child(divider(t))
}

fn channel_label(channel: Option<Channel>) -> &'static str {
    match channel {
        Some(Channel::Tracking) => "Trial tracking",
        Some(channel) => channel.label(),
        None => "Satellite unavailable in this snapshot",
    }
}

fn prior_evidence(
    pane: &Analysis<'_>,
    t: Theme,
    prior: &PriorSnapshot,
    same_lock: bool,
    time: String,
    rate: f64,
) -> El {
    let key = if same_lock {
        "loss-review-before"
    } else {
        "loss-review-previous-snapshot"
    };
    let epoch = prior.epoch;
    let state = i18n::tr(channel_label(prior.channel));
    let gap = prior.gap_samples.map_or_else(
        || "—".into(),
        |samples| {
            let milliseconds = samples as f64 * 1_000. / rate;
            let digits = if milliseconds > 0. && milliseconds < 0.001 {
                6
            } else {
                3
            };
            let decimal = format!("{milliseconds:.digits$}");
            format!("{} ms", decimal.trim_end_matches('0').trim_end_matches('.'))
        },
    );
    let summary = row()
        .center_y()
        .flex_wrap()
        .gap(RELATED_GAP)
        .child(
            button(t, key, "Previous snapshot", false, false)
                .key(pane.control_key(key))
                .label(format!(
                    "{} · {time} · {state}",
                    i18n::tr("Previous snapshot")
                ))
                .help(i18n::tr(if same_lock {
                    "Last confirmed lock"
                } else {
                    "Previous snapshot"
                }))
                .child(literal(time, MONO, t.ink).key("loss-review-prior-time"))
                .on_press(move |s: &mut State| s.select(epoch)),
        )
        .child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(label("Δt", UI_DETAIL, t.muted))
                .child(
                    literal(gap, MONO, t.ink)
                        .key("loss-review-prior-gap")
                        .help(i18n::tr("Time before loss")),
                ),
        )
        .child(literal(state, UI_BODY, t.muted).key("loss-review-prior-state"));
    let [cn0, doppler, pll, dll] = prior.values;
    let measurements = [
        (
            "loss-review-prior-cn0",
            "C/N₀",
            cn0.map(|v| format!("{v:.1} dB-Hz")),
        ),
        (
            "loss-review-prior-doppler",
            "Doppler",
            doppler.map(|v| format!("{v:+.0} Hz")),
        ),
        (
            "loss-review-prior-pll",
            "PLL lock",
            pll.map(|v| format!("{v:.3}")),
        ),
        (
            "loss-review-prior-dll",
            "DLL error",
            dll.map(|v| format!("{v:+.3} chip")),
        ),
    ]
    .into_iter()
    .fold(
        row().center_y().flex_wrap().gap(RELATED_GAP).px(ITEM_GAP),
        |strip, (key, label_text, value)| {
            strip.child(
                row()
                    .center_y()
                    .gap(ITEM_GAP)
                    .child(label(label_text, UI_DETAIL, t.muted))
                    .child(literal(value.unwrap_or_else(|| "—".into()), MONO, t.ink).key(key)),
            )
        },
    );
    col()
        .key("loss-review-prior")
        .gap(ITEM_GAP)
        .child(summary)
        .child(measurements)
}

use super::*;
use crate::loss::{Evidence, Loss, PriorSnapshot};
use crate::receiver::Run;
use crate::telemetry::Channel;
use crate::workspace::Analysis;
use rune::{Align, HasPopup, Key, ScrollSpec, Side, Transition, Tx};

fn compare_key(review: bool) -> &'static str {
    if review {
        "loss-review-compare"
    } else {
        "tracking-single-compare"
    }
}
const PEERS: &str = "loss-compare-options";

fn dismiss_peers(s: &mut State, tx: &mut Tx) {
    s.diagnostics.choose_tracking_peer = false;
    tx.return_focus(
        s.control_key(s.active_side(), compare_key(s.diagnostics.loss.is_some())),
        tx.by_keys() || tx.focus_visible(),
    );
}

fn peer_picker(pane: &Analysis<'_>, t: Theme, choices: &[u8]) -> El {
    let columns = choices.len().clamp(1, 5);
    let keys: std::rc::Rc<[_]> = choices
        .iter()
        .map(|prn| pane.control_key(&format!("loss-compare-g{prn:02}")))
        .collect();
    let mut grid = col().gap(ITEM_GAP);
    for (line, chunk) in choices.chunks(columns).enumerate() {
        let mut tiles = row().gap(ITEM_GAP);
        for (column, &prn) in chunk.iter().enumerate() {
            let i = line * columns + column;
            let keys = keys.clone();
            let title = format!("{} G{prn:02}", i18n::tr("Compare another satellite"));
            let select = move |s: &mut State, tx: &mut Tx| {
                super::diagnostics::compare_tracking(s, prn);
                dismiss_peers(s, tx);
            };
            tiles = tiles.child(
                row()
                    .key(keys[i].clone())
                    .role("menuitem")
                    .label(title.clone())
                    .help(title)
                    .focusable(true)
                    .focus_ring(1., 0., t.cyan)
                    .cursor(Cursor::Pointer)
                    .radius(CONTROL_RADIUS)
                    .hover(t.cyan.alpha(0.10))
                    .center()
                    .size(48., 28.)
                    .child(literal(format!("G{prn:02}"), MONO, t.ink))
                    .on_press_tx(select)
                    .on_key_preview(move |s: &mut State, event, tx| {
                        if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
                            return false;
                        }
                        if event.key == Key::Enter
                            || matches!(&event.key, Key::Text(text) if text == " ")
                        {
                            if !tx.key_repeat() {
                                select(s, tx);
                            }
                            return true;
                        }
                        let last = keys.len() - 1;
                        let next = match event.key {
                            Key::Left => i.saturating_sub(1),
                            Key::Right => (i + 1).min(last),
                            Key::Up => i.saturating_sub(columns),
                            Key::Down => (i + columns).min(last),
                            Key::Home => 0,
                            Key::End => last,
                            _ => return false,
                        };
                        tx.focus(keys[next].clone(), true);
                        tx.scroll_into_view_in("loss-compare-scroll", &keys[next]);
                        true
                    }),
            );
        }
        grid = grid.child(tiles);
    }
    col()
        .key(PEERS)
        .role("menu")
        .label(i18n::tr("Compare another satellite"))
        .w(columns as f32 * (48. + ITEM_GAP) - ITEM_GAP + 2. * (RELATED_GAP + 1.))
        .min_h(0.)
        .padding(RELATED_GAP)
        .radius(CONTROL_RADIUS)
        .fill(t.panel)
        .border(1., t.border)
        .anchored_fit(
            pane.control_key(compare_key(pane.diagnostics.loss.is_some())),
            Side::Bottom,
            Align::End,
            ITEM_GAP,
        )
        .anchored_in(if pane.split() {
            pane.side.key()
        } else {
            "Tracking"
        })
        .anchored_round()
        .raise()
        .transition(Transition::none())
        .modal_tx(true, dismiss_peers)
        .modal_secondary_repost(false)
        .modal_wheel_outside(true)
        .child(
            col()
                .key("loss-compare-scroll")
                .min_h(0.)
                .shrink()
                .scroll(ScrollSpec::default())
                .child(grid),
        )
}

pub(super) fn compare_button(pane: &Analysis<'_>, t: Theme, choices: &[u8]) -> El {
    let picking = !choices.is_empty() && pane.diagnostics.choose_tracking_peer;
    let title = if choices.is_empty() {
        "No satellite has comparable measurements"
    } else {
        "Compare another satellite"
    };
    let key = pane.control_key(compare_key(pane.diagnostics.loss.is_some()));
    let button = icon_button(t, key, title, Icon::Split, picking, choices.is_empty())
        .expanded(picking)
        .has_popup(HasPopup::Menu)
        .controls(PEERS);
    let Some(&first) = choices.first() else {
        return button;
    };
    let initial = pane.control_key(&format!("loss-compare-g{first:02}"));
    let button = activate_button(button, move |s, tx| {
        s.diagnostics.choose_tracking_peer = true;
        tx.focus(initial.clone(), tx.by_keys());
    });
    row()
        .child(button)
        .children(picking.then(|| peer_picker(pane, t, choices)))
}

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
            Some(target) => activate_button(button, move |s, _| {
                s.investigate_loss(target);
            }),
            None => button,
        }
    };
    let jump = |key, title: &'static str, epoch: usize, time: String| {
        let control = if matches!(key, "loss-review-event" | "loss-review-after") {
            let icon = match (key, evidence.incident) {
                ("loss-review-after", _) => Icon::Next,
                (_, crate::loss::Incident::TrialFailed) => Icon::Close,
                _ => Icon::Trace,
            };
            row()
                .role("button")
                .label(i18n::tr(title))
                .focusable(true)
                .focus_ring(1., 0., t.cyan)
                .cursor(Cursor::Pointer)
                .center()
                .gap(ITEM_GAP)
                .h(26.)
                .px(ITEM_GAP)
                .radius(CONTROL_RADIUS)
                .hover(t.ink.alpha(0.08))
                .child(icon.draw(12., t.muted))
        } else {
            button(t, key, title, false, false)
        };
        let control = control
            .key(pane.control_key(key))
            .a11y_value(time.clone())
            .help(format!("{} · {time}", i18n::tr(title)))
            .child(label(time, MONO, t.ink));
        activate_button(control, move |s, _| s.select(epoch))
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
        .child(compare_button(pane, t, &choices));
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

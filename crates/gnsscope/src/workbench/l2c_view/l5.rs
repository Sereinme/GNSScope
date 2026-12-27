//! Sample-based seeking for inline and indexed runs, including a partial tail.
use super::*;
use crate::{Settings, receiver::Run};
#[cfg(test)]
use gnss_core::l5::FS;
use rune::{Live, LiveText};
use std::rc::Rc;

// Floor lookup is in milliseconds. Resolve ties and partial tails in samples.
fn nearest(run: &Run, settings: Settings, target: u64) -> Option<(usize, u64)> {
    if let Some(data) = &run.components {
        let i = data.epochs.partition_point(|e| e.sample < target);
        return (i.saturating_sub(1)..=i)
            .filter_map(|j| Some((j, data.epochs.get(j)?.sample)))
            .min_by_key(|&(_, sample)| sample.abs_diff(target));
    }
    let data = run.l2c.as_deref()?;
    let last = data.len().checked_sub(1)?;
    let ms = target as usize / settings.samples_per_ms();
    let i = run.index_at_ms(ms, settings).min(last);
    (i.saturating_sub(1)..=(i + 1).min(last))
        .filter_map(|j| Some((j, data.sample_at(j)?)))
        .min_by_key(|&(_, sample)| sample.abs_diff(target))
}

fn point(s: &State, end: u64, x: f32, width: f32) -> Option<(usize, u64)> {
    if !x.is_finite() || !width.is_finite() || width <= 2. * PLOT_PAD || end == 0 {
        return None;
    }
    let fraction = (f64::from(x - PLOT_PAD) / f64::from(width - 2. * PLOT_PAD)).clamp(0., 1.);
    nearest(
        s.display_run()?,
        s.shown_settings(),
        (fraction * end as f64).round() as u64,
    )
}

const BADGE: f32 = 148.;

// The last publication can be a single sample after the last full step.
// At up to 80 Msps eight decimals distinguish these two positions.
pub(super) fn seconds(sample: u64, rate: u64, step: u64) -> String {
    let remainder = sample % step;
    let precision = if remainder != 0 && remainder * 2000 <= rate {
        8
    } else {
        3
    };
    format!("{:.*}", precision, sample as f64 / rate as f64)
}

fn time_label(s: &State, sample: u64) -> String {
    let rate = s.shown_settings().sample_rate_hz as u64;
    if let Some(data) = s.display_run().and_then(|run| run.l2c.as_ref()) {
        seconds(sample, rate, data.step())
    } else {
        format!("{:.3}", sample as f64 / rate as f64)
    }
}

// Focused timeline keyboard control: step by publication, jump to either end.
fn keyboard_target(key: &rune::Key, current: usize, last: usize) -> Option<usize> {
    match key {
        rune::Key::Left | rune::Key::Up => Some(current.saturating_sub(1)),
        rune::Key::Right | rune::Key::Down => Some((current + 1).min(last)),
        rune::Key::Home => Some(0),
        rune::Key::End => Some(last),
        _ => None,
    }
}

pub(super) fn summary(s: &State, e: &Epoch, t: Theme) -> El {
    let l = s.ui.language;
    // A published Q5 pilot denotes lock. CM/CL flags belong to L2C.
    let mut locks = 0;
    let mut frames = 0u128;
    let mut healthy = 0;
    let mut unhealthy = 0;
    let mut admitted = 0;
    let mut ranges = 0;
    for c in &e.channels {
        let Some(p) = &c.pilot else { continue };
        locks += 1;
        frames += u128::from(c.frames);
        match p.healthy {
            Some(true) => healthy += 1,
            Some(false) => unhealthy += 1,
            None => (),
        }
        if p.admitted(e.policy()) {
            admitted += 1;
            if c.ephemeris && c.pseudorange_m.is_some_and(|n| n.0.is_finite() && n.0 > 0.) {
                ranges += 1;
            }
        }
    }
    let waiting = locks - healthy - unhealthy;
    let min = s.shown_settings().cnav_quality.min_fix_satellites;
    let missing_ranges = format!(
        "{}{}{}",
        l.choose("No fix · At least ", "未定位 · 至少需要 "),
        min,
        l.choose(" qualified pseudoranges are needed.", " 条合格伪距。")
    );
    let reason = if locks == 0 {
        l.choose(
            "No Q5 tracking data at this epoch.",
            "本历元没有 Q5 跟踪数据。",
        )
    } else if admitted == 0 && waiting == 0 && e.policy() == L5Policy::L1Reference {
        l.choose(
            "No fix · MT10 reports unhealthy L1 on every tracked satellite.",
            "未定位 · 所有跟踪卫星的 MT10 均指示 L1 不健康。",
        )
    } else if admitted == 0 && waiting == 0 {
        l.choose(
            "No fix · MT10 excludes all tracked signals from ranging.",
            "未定位 · MT10 将全部跟踪信号标为不健康，无法用于测距。",
        )
    } else if admitted == 0 {
        l.choose(
            "No fix · Waiting for MT10 to confirm signal health.",
            "未定位 · 等待 MT10 确认信号健康状态。",
        )
    } else if e.status == "rejected" {
        l.choose(
            "No fix · The solution failed quality checks.",
            "未定位 · 解未通过质量检查。",
        )
    } else {
        &missing_ranges
    };
    let metric = |key: &'static str, title: &'static str, value: String| {
        row()
            .center_y()
            .gap(RELATED_GAP)
            .child(label(title, UI_DETAIL, t.muted))
            .child(literal(if locks == 0 { "—".into() } else { value }, MONO, t.ink).key(key))
    };
    let mut health = Vec::new();
    for (count, title) in [
        (healthy, l.choose("healthy", "健康")),
        (unhealthy, l.choose("unhealthy", "不健康")),
        (waiting, l.choose("pending", "等待")),
    ] {
        if count > 0 {
            health.push(format!("{count} {title}"));
        }
    }
    let metrics = row()
        .flex_wrap()
        .gap(GROUP_GAP)
        .child(metric(
            "l5-q5-locks",
            l.choose("Q5 locked", "Q5 锁定"),
            locks.to_string(),
        ))
        .child(metric(
            "l5-i5-frames",
            l.choose("I5 CRC-valid frames", "I5 校验通过帧"),
            frames.to_string(),
        ))
        .child(metric("l5-health", "MT10 · L5", health.join(" · ")))
        .child(metric(
            "l5-ranges",
            l.choose("Qualified ranges", "合格伪距"),
            ranges.to_string(),
        ));
    if e.solution.is_some() {
        return metrics;
    }
    let mut missing = row().flex_wrap().gap(GROUP_GAP);
    for (key, name) in [
        ("l2c-position", l.choose("Position", "位置")),
        ("l2c-ecef", "ECEF"),
        ("l2c-velocity", l.choose("Velocity", "速度")),
        ("l2c-time", "GPS"),
        ("l2c-utc", "UTC"),
        ("l2c-clock", l.choose("Clock", "钟差")),
        ("l2c-dop", "DOP"),
        ("l2c-quality", "RMS"),
    ] {
        missing = missing.child(
            row()
                .gap(RELATED_GAP)
                .child(label(name, UI_DETAIL, t.muted))
                .child(literal("—", UI_DETAIL, t.muted).key(key)),
        );
    }
    col()
        .gap(RELATED_GAP)
        .child(
            label(reason, UI_BODY, t.ink)
                .key("l5-reason")
                .role("status")
                .wrap(),
        )
        .child(metrics)
        .child(missing)
}

struct Preview {
    ticks: Live<f32>,
    time: LiveText,
    offset: Live<[f32; 2]>,
    line: Live<[f32; 2]>,
    visible: Live<f32>,
}

impl Preview {
    fn clear(&self) {
        self.visible.set(0.);
        self.ticks.set(1.);
    }

    fn show(&self, s: &State, end: u64, x: f32, width: f32) {
        let Some((_, sample)) = point(s, end, x, width) else {
            self.clear();
            return;
        };
        let x = scale_x((sample as f64 / end as f64) as f32, width);
        self.time.set(format!("{} s", time_label(s, sample)));
        self.offset
            .set([(x - BADGE / 2.).clamp(0., (width - BADGE).max(0.)), 0.]);
        self.line.set([x, 0.]);
        self.ticks.set(0.);
        self.visible.set(1.);
    }
}

pub(in crate::workbench) fn timeline(s: &State, current: u64, end: u64, t: Theme) -> El {
    let l = s.ui.language;
    let preview = Rc::new(Preview {
        ticks: Live::new(1.),
        time: LiveText::new(""),
        offset: Live::new([0., 0.]),
        line: Live::new([0., 0.]),
        visible: Live::new(0.),
    });
    let hover = preview.clone();
    let leave = preview.clone();
    let run_id = s.completed_run_id();
    let rate = s.shown_settings().sample_rate_hz as f64;
    let duration = end as f64 / rate;
    let prefix = if s.shown_settings().components() {
        "component"
    } else if s.shown_settings().l2c() {
        "l2c"
    } else {
        "l5"
    };
    let progress = (current as f64 / end.max(1) as f64).clamp(0., 1.) as f32;
    let graph = canvas_with(move |[w, _], _| {
        let start = PLOT_PAD;
        let width = (w - 2. * start).max(0.);
        let x = start + progress * width;
        let mut shape = Shape::new()
            .rounded_rect([start, 8., width, 4.], 2., t.grid)
            .rounded_rect([start, 8., x - start, 4.], 2., t.cyan);
        for tick in 0..=20 {
            let at = start + width * tick as f32 / 20.;
            let major = tick % 5 == 0;
            shape = shape.rect(
                [at - 0.5, 14., 1., if major { 5. } else { 2. }],
                if major { t.muted } else { t.separator },
            );
        }
        shape
            .rounded_rect([x - 5., 5., 10., 10.], 5., t.cyan)
            .rounded_rect([x - 2., 8., 4., 4.], 2., t.panel)
    })
    .w_full()
    .h(20.);
    let mut ticks = row()
        .center_y()
        .justify_between()
        .live_opacity(&preview.ticks);
    let divisions = if t.content_width >= 640. { 4 } else { 2 };
    for i in 0..=divisions {
        let time = duration * i as f64 / divisions as f64;
        let tick = if i == divisions {
            time_label(s, end)
        } else {
            format!("{time:.3}")
        };
        ticks = ticks.child(literal(format!("{tick} s"), AXIS_LABEL, t.muted));
    }
    let overlay = el()
        .absolute(0., 0.)
        .w_full()
        .h(40.)
        .inert()
        .live_opacity(&preview.visible)
        .child(
            el().absolute(-0.5, 1.)
                .size(1., 19.)
                .fill(t.ink)
                .live_offset(&preview.line),
        )
        .child(
            el().key(format!("{prefix}-preview"))
                .absolute(0., 19.)
                .size(BADGE, 20.)
                .center()
                .radius(CONTROL_RADIUS)
                .fill(t.panel)
                .border(1., t.separator)
                .live_offset(&preview.offset)
                .child(
                    literal("", MONO, t.cyan)
                        .key(format!("{prefix}-preview-time"))
                        .w(BADGE - 12.)
                        .live_text(&preview.time),
                ),
        );
    col()
        .key(format!("{prefix}-timeline"))
        .role("slider")
        .w_full()
        .h(40.)
        .label(l.choose("File time", "文件时间"))
        .description(l.choose(
            "Click or drag to seek · Arrow keys step between epochs",
            "点击或拖动跳到最近历元 · 方向键切换历元",
        ))
        .a11y_value(format!(
            "{} / {} s",
            time_label(s, current),
            time_label(s, end)
        ))
        .focusable(true)
        .focus_ring(1., 1., t.cyan)
        .cursor(Cursor::ResizeEw)
        .child(graph)
        .child(ticks)
        .child(overlay)
        .hover_tracks_bounds()
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
                return false;
            }
            let Some(target) = keyboard_target(&event.key, s.cursor(), s.last()) else {
                return false;
            };
            if target != s.cursor() {
                s.select(target);
            }
            tx.instant();
            true
        })
        .on_pointer_move_local(move |s: &mut State, p, tx| {
            hover.show(s, end, p.x, p.w);
            tx.live_only();
        })
        .on_hover_change(move |_: &mut State, inside, tx| {
            if !inside {
                leave.clear();
            }
            tx.live_only();
        })
        .on_drag(move |s: &mut State, d, tx| {
            if d.cancelled() || s.completed_run_id() != run_id {
                preview.clear();
                tx.live_only();
            } else if d.phase == Phase::Up {
                preview.clear();
                if let Some((index, _)) = point(s, end, d.x, d.w) {
                    s.select(index);
                }
                tx.instant();
            } else {
                preview.show(s, end, d.x, d.w);
                tx.live_only();
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(end: u64, target: u64) -> Option<(usize, u64)> {
        let run = Run {
            samples: end as usize,
            l2c: Some(Box::new(Snapshot {
                l5: true,
                archive_id: Some(1),
                epochs: vec![Epoch {
                    l5_health_policy: None,
                    candidates: None,
                    profile_grid: None,
                    sample: end,
                    processed_samples: end,
                    status: "tracking".into(),
                    receiver_time: None,
                    gps_time: None,
                    solution: None,
                    velocity: None,
                    channels: vec![],
                }],
                ..Default::default()
            })),
            ..Default::default()
        };
        nearest(
            &run,
            Settings {
                signal: crate::config::Signal::L5,
                sample_rate_hz: FS as usize,
                ..Default::default()
            },
            target,
        )
    }

    #[test]
    fn submillisecond_tail_has_a_distinct_readout() {
        let rate = 80_000_000;
        let step = 140 * (rate / 1000);
        assert_eq!(seconds(step, rate, step), "0.140");
        assert_eq!(seconds(step + 1, rate, step), "0.14000001");
        assert_eq!(seconds(step + rate / 1000, rate, step), "0.141");
    }

    #[test]
    fn keyboard_steps_between_publications_and_clamps_ends() {
        use rune::Key;
        assert_eq!(keyboard_target(&Key::Left, 0, 4), Some(0));
        assert_eq!(keyboard_target(&Key::Left, 3, 4), Some(2));
        assert_eq!(keyboard_target(&Key::Up, 2, 4), Some(1));
        assert_eq!(keyboard_target(&Key::Right, 4, 4), Some(4));
        assert_eq!(keyboard_target(&Key::Right, 1, 4), Some(2));
        assert_eq!(keyboard_target(&Key::Down, 1, 4), Some(2));
        assert_eq!(keyboard_target(&Key::Home, 3, 4), Some(0));
        assert_eq!(keyboard_target(&Key::End, 1, 4), Some(4));
        assert_eq!(keyboard_target(&Key::Enter, 1, 4), None);
    }

    #[test]
    fn short_and_single_epoch() {
        assert_eq!(at(0, 0), None);
        for end in [1, FS / 10, FS / 5] {
            for target in [0, end / 2, end, FS] {
                assert_eq!(at(end, target), Some((0, end)));
            }
        }
    }

    #[test]
    fn nearest_including_short_tail_and_submillisecond_boundary() {
        let step = FS / 5;
        let end = 1_840_250_880;
        let mid = (299 * step + end) / 2;
        assert_eq!(at(end, step + step / 2), Some((0, step)));
        assert_eq!(at(end, step + step / 2 + 1), Some((1, 2 * step)));
        assert_eq!(at(end, mid), Some((298, 299 * step)));
        assert_eq!(at(end, mid + 1), Some((299, end)));
        assert_eq!(at(step + 1, step), Some((0, step)));
        assert_eq!(at(step + 1, step + 1), Some((1, step + 1)));
    }
}

//! Per-satellite C/N₀ history: independent micro-curves on a real-time axis,
//! one shared overlay chart, or cursor-value bars.

use super::data::{index_at, nice_step, tick_text};
use super::{
    CAPTION, HEAD, MONO, Mode, Model, dot, empty, label, number, panel as instrument_frame,
};
use super::{tag, toggle_focus};
use crate::State;
use crate::workbench::{
    NAV_DETAIL, SatelliteFocus, activate_button, navigation, satellite_color, selection_fill,
    shade_trace,
};
use rune::{Align, Cursor, Drag, El, ScrollSpec, Shape, Tx, canvas_with, col, el, row};
use std::sync::Arc;

const LABEL: f32 = 36.0;
const READ: f32 = 46.0;
const OVERLAY_H: f32 = 160.0;
const GAP: f32 = 8.0;
const LIST_BUDGET: f32 = 170.0;

fn list_viewport(list: El, count: usize, height: f32) -> El {
    if count as f32 * (height + 1.0) - 1.0 > LIST_BUDGET {
        col()
            .key("cn0-list-scroll")
            .max_h(LIST_BUDGET)
            .scroll(ScrollSpec::default())
            .child(list)
    } else {
        list
    }
}

struct Axis {
    /// (fraction of the axis, text)
    ticks: Vec<(f32, String)>,
}

fn time_axis(duration: f32, width: f32) -> Axis {
    let ms = duration < 2000.0;
    let total = f64::from(duration) / if ms { 1.0 } else { 1000.0 };
    let step = nice_step(total * 72.0 / f64::from(width.max(72.0)));
    let mut ticks = vec![];
    let mut k = 0.0;
    while k * step <= total + 1e-9 {
        ticks.push(((k * step / total) as f32, tick_text(k * step, step)));
        k += 1.0;
    }
    Axis { ticks }
}

fn level_axis(lo: f32, hi: f32) -> Axis {
    let step = if hi - lo <= 20.0 { 5.0 } else { 10.0 };
    let mut ticks = vec![];
    let mut v = (lo / step).ceil() * step;
    while v <= hi + 1e-3 {
        ticks.push(((v - lo) / (hi - lo), format!("{v:.0}")));
        v += step;
    }
    Axis { ticks }
}

fn fractions(axis: &Axis) -> Vec<f32> {
    axis.ticks.iter().map(|(f, _)| *f).collect()
}

fn scrub(times: Arc<Vec<f32>>, duration: f32) -> impl Fn(&mut State, &mut Drag, &mut Tx) + 'static {
    move |state, drag, _| {
        if drag.phase == rune::Phase::Down {
            drag.data = state.cursor() as f32;
        }
        if drag.cancelled() {
            state.seek(drag.data as usize);
            return;
        }
        let ms = (drag.x / drag.w.max(1.0)).clamp(0.0, 1.0) * duration;
        state.seek(index_at(&times, ms));
        if drag.phase == rune::Phase::Up {
            state.finish_seek(drag.data as usize);
        }
    }
}

fn segments(values: &[Option<f32>]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut start = None;
    for k in 0..=values.len() {
        let present = values.get(k).copied().flatten().is_some();
        match (present, start) {
            (true, None) => start = Some(k),
            (false, Some(a)) => {
                out.push((a, k));
                start = None;
            }
            _ => {}
        }
    }
    out
}

pub(super) fn view(m: &Model, stacked: bool) -> El {
    let t = m.t;
    let mode = m.mode;
    let hist = &m.hist;
    let body = if hist.prns.is_empty() {
        el().w_full().h(132.0).fill(t.field).child(
            empty(m.missing_lock().unwrap_or("NO C/N₀ OBSERVATIONS"), t).key("cn0-lock-empty"),
        )
    } else {
        match mode {
            Mode::Rows => rows(m),
            Mode::Overlay => overlay(m),
            Mode::Bars => bars(m),
        }
    };
    let switch = {
        let mut bar = crate::workbench::segment_bar(t);
        for (value, key, title) in [
            (Mode::Rows, "cn0-mode-rows", "Rows"),
            (Mode::Overlay, "cn0-mode-overlay", "Overlay"),
            (Mode::Bars, "cn0-mode-bars", "Bars"),
        ] {
            let active = mode == value;
            bar = bar.child(
                crate::workbench::segment_item(t, active)
                    .key(key)
                    .label(crate::i18n::tr(title))
                    .checked(active)
                    .a11y_value(if active {
                        crate::i18n::tr("Selected")
                    } else {
                        String::new()
                    })
                    .px(8.0)
                    .h(20.)
                    .center_y()
                    .child(
                        label(title, NAV_DETAIL, if active { t.ink } else { t.muted })
                            .group_color(t.ink),
                    )
                    .on_press(move |state: &mut State| state.overview.mode = value),
            );
        }
        bar
    };
    let detail = if stacked {
        "dB-Hz".to_owned()
    } else {
        format!(
            "{} {} dB-Hz",
            crate::i18n::tr("Mean"),
            number(m.mean_cn0(), 1)
        )
    };
    instrument_frame(t)
        .key("cn0-panel")
        .gap(8.0)
        .child(
            row()
                .center_y()
                .justify_between()
                .flex_wrap()
                .gap(8.0)
                .child(
                    row()
                        .center_y()
                        .gap(8.0)
                        .child(label("C/N₀ history", HEAD, t.ink))
                        .child(label(detail, NAV_DETAIL, t.quiet).key("cn0-detail")),
                )
                .child(switch),
        )
        .child(body)
}

fn time_axis_row(m: &Model, axis: &Axis, left: f32, right: f32) -> El {
    let t = m.t;
    let w = m.hist_width;
    let side = m.side;
    let mut strip = el()
        .h(14.0)
        .grow(1.0)
        .min_w(0.0)
        .on_layout::<State>(move |state, rect| {
            state.in_pane(side, |s| {
                if (s.overview.history - rect[2]).abs() > 0.5 {
                    s.overview.history = rect[2];
                }
            });
        });
    let last = axis.ticks.len().saturating_sub(1);
    for (index, (fraction, text)) in axis.ticks.iter().enumerate() {
        let (x, align) = if index == 0 {
            (0.0, Align::Start)
        } else if index == last && *fraction > 0.92 {
            (w - 44.0, Align::End)
        } else {
            ((fraction * w - 22.0).clamp(0.0, w - 44.0), Align::Center)
        };
        strip = strip.child(tag(text.clone(), t.quiet, x, 1.0, 44.0, align));
    }
    let line = row().gap(GAP).child(el().w(left)).child(strip);
    if right > 0.0 {
        line.child(el().w(right))
    } else {
        line
    }
}

fn tag_cell(m: &Model, prn: u8, height: f32, focus: SatelliteFocus) -> El {
    let t = m.t;
    let ink = if m.cn0_focus.selected(prn) {
        t.amber
    } else {
        focus.text(prn, t.ink, t)
    };
    let control = navigation(row(), t, false)
        .key(format!("cn0-label-g{prn:02}"))
        .label(format!("Focus G{prn:02}"))
        .checked(m.cn0_focus.selected(prn))
        .w(LABEL)
        .h(height)
        .center_y()
        .child(label(format!("G{prn:02}"), MONO, ink));
    activate_button(control, move |state, _| toggle_focus(state, prn))
}

fn readout(m: &Model, index: usize, prn: u8, focus: SatelliteFocus) -> El {
    let t = m.t;
    let value = m.hist.series[index].get(m.cursor).copied().flatten();
    let (text, ink) = match value {
        Some(v) => (
            number(Some(f64::from(v)), 1),
            focus.text(prn, satellite_color(prn, t), t),
        ),
        None if m.lost_at_cursor[usize::from(prn)] => ("LOST".to_owned(), t.danger),
        None => ("—".to_owned(), t.quiet),
    };
    label(text, MONO, ink)
        .key(format!("cn0-read-g{prn:02}"))
        .w(READ)
        .align(Align::End)
}

fn rows(m: &Model) -> El {
    let t = m.t;
    let axis = time_axis(m.duration, m.hist_width);
    let grid = fractions(&axis);
    let n = m.hist.prns.len();
    let height = (154.0 / n as f32).clamp(15.0, 24.0);
    let mut list = col().gap(1.0);
    for (index, &prn) in m.hist.prns.iter().enumerate() {
        let focused = m.cn0_focus.selected(prn);
        list = list.child(
            row()
                .key(format!("cn0-g{prn:02}"))
                .h(height)
                .center_y()
                .gap(GAP)
                .child(tag_cell(m, prn, height, m.cn0_focus))
                .child(spark(m, index, prn, height, grid.clone()))
                .child(readout(m, index, prn, m.cn0_focus))
                .fill(selection_fill(t, focused)),
        );
    }
    col()
        .gap(4.0)
        .padding(4.0)
        .fill(t.field)
        .child(list_viewport(list, n, height))
        .child(time_axis_row(m, &axis, LABEL, READ))
}

fn spark(m: &Model, index: usize, prn: u8, height: f32, grid: Vec<f32>) -> El {
    let t = m.t;
    let hist = Arc::clone(&m.hist);
    let times = Arc::clone(&m.times);
    let (duration, lo, hi, cursor) = (m.duration, m.hist.lo, m.hist.hi, m.cursor);
    let dim = m.cn0_focus.muted(prn);
    let focused = m.cn0_focus.selected(prn);
    let ink = m.cn0_focus.ink(prn, satellite_color(prn, t), t);
    canvas_with(move |[w, h], _| {
        if w < 1.0 || h < 1.0 {
            return Shape::new();
        }
        let mut s = Shape::new();
        for f in &grid {
            let x = (f * w).clamp(0.5, w - 0.5);
            s = s.stroke(vec![[x, 0.0], [x, h]], 1.0, t.grid.alpha(0.5));
        }
        s = s.stroke(vec![[0.0, h - 0.5], [w, h - 0.5]], 1.0, t.grid);
        let x_of = |k: usize| (times[k] / duration).clamp(0.0, 1.0) * (w - 1.0) + 0.5;
        let y_of = |v: f32| h - 2.0 - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * (h - 4.0);
        let values = &hist.series[index];
        for (a, b) in segments(values) {
            let line: Vec<[f32; 2]> = (a..b)
                .filter_map(|k| Some([x_of(k), y_of(values[k]?)]))
                .collect();
            match line.as_slice() {
                [] => {}
                [p] => {
                    s = s.fill(
                        vec![
                            [p[0] - 2.0, p[1]],
                            [p[0], p[1] - 2.0],
                            [p[0] + 2.0, p[1]],
                            [p[0], p[1] + 2.0],
                        ],
                        ink,
                    );
                }
                _ => {
                    let width = if focused {
                        1.9
                    } else if dim {
                        0.9
                    } else {
                        1.3
                    };
                    s = shade_trace(s, &line, h - 1., ink.alpha(if dim { 0.07 } else { 0.10 }))
                        .stroke(line, width, ink);
                }
            }
        }
        if cursor < values.len() {
            let x = x_of(cursor);
            s = s.stroke(vec![[x, 0.0], [x, h]], 1.2, t.amber.alpha(0.9));
            if let Some(v) = values[cursor] {
                let y = y_of(v);
                s = s.fill(
                    vec![[x - 2.8, y], [x, y - 2.8], [x + 2.8, y], [x, y + 2.8]],
                    ink,
                );
            }
        }
        s
    })
    .key(format!("cn0-chart-g{prn:02}"))
    .grow(1.0)
    .min_w(0.0)
    .h(height)
    .cursor(Cursor::Crosshair)
    .on_drag(scrub(Arc::clone(&m.times), m.duration))
}

fn overlay(m: &Model) -> El {
    let t = m.t;
    let (lo, hi) = (m.hist.lo, m.hist.hi);
    let time = time_axis(m.duration, m.hist_width);
    let grid = fractions(&time);
    let levels = level_axis(lo, hi);
    let hist = Arc::clone(&m.hist);
    let times = Arc::clone(&m.times);
    let (duration, cursor, focus) = (m.duration, m.cursor, m.cn0_focus);
    let level_lines = fractions(&levels);
    let chart = canvas_with(move |[w, h], _| {
        if w < 1.0 || h < 1.0 {
            return Shape::new();
        }
        let mut s = Shape::new();
        let y_of = |v: f32| h - 3.0 - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * (h - 6.0);
        let x_of = |k: usize| (times[k] / duration).clamp(0.0, 1.0) * (w - 1.0) + 0.5;
        for f in &grid {
            let x = (f * w).clamp(0.5, w - 0.5);
            s = s.stroke(vec![[x, 0.0], [x, h]], 1.0, t.grid.alpha(0.5));
        }
        for f in &level_lines {
            let y = h - 3.0 - f * (h - 6.0);
            s = s.stroke(vec![[0.0, y], [w, y]], 1.0, t.grid);
        }
        let mut order: Vec<_> = hist.prns.iter().zip(&hist.series).collect();
        order.sort_by_key(|(prn, _)| focus.selected(**prn));
        for (prn, values) in order.iter().copied() {
            let prn = *prn;
            let ink = focus.ink(prn, satellite_color(prn, t).alpha(0.92), t);
            let width = if focus.selected(prn) {
                2.2
            } else if focus.muted(prn) {
                0.9
            } else {
                1.2
            };
            for (a, b) in segments(values) {
                let line: Vec<[f32; 2]> = (a..b)
                    .filter_map(|k| Some([x_of(k), y_of(values[k]?)]))
                    .collect();
                match line.as_slice() {
                    [] => {}
                    &[[x, y]] => {
                        s = s.fill([[x - 2., y], [x, y - 2.], [x + 2., y], [x, y + 2.]], ink);
                    }
                    _ => s = s.stroke(line, width, ink),
                }
            }
        }
        if cursor < times.len() {
            let x = x_of(cursor);
            s = s.stroke(vec![[x, 0.0], [x, h]], 1.2, t.amber.alpha(0.9));
            for (prn, values) in order {
                if let Some(v) = values[cursor] {
                    let y = y_of(v);
                    let ink = focus.ink(*prn, satellite_color(*prn, t), t);
                    s = s.fill(
                        vec![[x - 3.0, y], [x, y - 3.0], [x + 3.0, y], [x, y + 3.0]],
                        ink,
                    );
                }
            }
        }
        s
    })
    .key("cn0-overlay")
    .grow(1.0)
    .min_w(0.0)
    .h(OVERLAY_H)
    .cursor(Cursor::Crosshair)
    .on_drag(scrub(Arc::clone(&m.times), m.duration));
    let mut gutter = el().w(LABEL).h(OVERLAY_H);
    for (f, text) in &levels.ticks {
        let y = OVERLAY_H - 3.0 - f * (OVERLAY_H - 6.0);
        gutter = gutter.child(tag(
            text.clone(),
            t.quiet,
            0.0,
            y - 7.0,
            LABEL - 4.0,
            Align::End,
        ));
    }
    let mut chips = row().flex_wrap().gap(4.0);
    for (index, &prn) in m.hist.prns.iter().enumerate() {
        let value = m.hist.series[index].get(m.cursor).copied().flatten();
        let focused = m.cn0_focus.selected(prn);
        let chip = navigation(row(), t, focused)
            .key(format!("cn0-chip-g{prn:02}"))
            .label(format!("Focus G{prn:02}"))
            .checked(focused)
            .center_y()
            .gap(4.0)
            .px(6.0)
            .py(4.0)
            .child(dot(m.cn0_focus.ink(prn, satellite_color(prn, t), t)))
            .child(label(
                format!(
                    "G{prn:02} {}",
                    value.map_or("—".into(), |v| format!("{v:.1}"))
                ),
                MONO,
                if value.is_some() {
                    m.cn0_focus.text(prn, t.ink, t)
                } else {
                    t.quiet
                },
            ));
        chips = chips.child(activate_button(chip, move |state, _| {
            toggle_focus(state, prn)
        }));
    }
    col()
        .gap(8.0)
        .child(
            col()
                .gap(4.0)
                .padding(4.0)
                .fill(t.field)
                .child(row().gap(GAP).child(gutter).child(chart))
                .child(time_axis_row(m, &time, LABEL, 0.0)),
        )
        .child(chips)
}

fn bars(m: &Model) -> El {
    let t = m.t;
    let (lo, hi) = (m.hist.lo, m.hist.hi);
    let axis = level_axis(lo, hi);
    let grid = fractions(&axis);
    let n = m.hist.prns.len();
    let height = (154.0 / n as f32).clamp(15.0, 22.0);
    let focus = SatelliteFocus::among(
        m.focus,
        m.hist
            .prns
            .iter()
            .copied()
            .zip(&m.hist.series)
            .filter_map(|(prn, values)| values.get(m.cursor).copied().flatten().map(|_| prn)),
    );
    let mut list = col().gap(1.0);
    for (index, &prn) in m.hist.prns.iter().enumerate() {
        let value = m.hist.series[index].get(m.cursor).copied().flatten();
        let (mean, peak) = (m.hist.mean[index], m.hist.max[index]);
        let ink = focus.ink(prn, satellite_color(prn, t), t);
        let dim = focus.muted(prn);
        let inset = if focus.selected(prn) {
            3.0
        } else if dim {
            5.0
        } else {
            4.0
        };
        let grid = grid.clone();
        let bar = canvas_with(move |[w, h], _| {
            if w < 1.0 || h < 1.0 {
                return Shape::new();
            }
            let mut s = Shape::new();
            let x_of = |v: f32| ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * (w - 1.0) + 0.5;
            s = s.fill(
                vec![[0.0, 3.0], [w, 3.0], [w, h - 3.0], [0.0, h - 3.0]],
                t.grid.alpha(0.22),
            );
            for f in &grid {
                let x = (f * w).clamp(0.5, w - 0.5);
                s = s.stroke(vec![[x, 0.0], [x, h]], 1.0, t.grid.alpha(0.6));
            }
            if let Some(v) = value {
                let x = x_of(v);
                s = s.fill(
                    vec![[0.0, inset], [x, inset], [x, h - inset], [0.0, h - inset]],
                    ink.alpha(0.85),
                );
            }
            let mean_x = x_of(mean);
            s = s.stroke(
                vec![[mean_x, 1.0], [mean_x, h - 1.0]],
                1.4,
                focus.ink(prn, t.ink, t).alpha(0.85),
            );
            let peak_x = x_of(peak);
            s = s.stroke(
                vec![[peak_x, 3.0], [peak_x, h - 3.0]],
                1.2,
                focus.ink(prn, t.amber, t).alpha(0.9),
            );
            s
        })
        .key(format!("cn0-bar-g{prn:02}"))
        .grow(1.0)
        .min_w(0.0)
        .h(height);
        list = list.child(
            row()
                .key(format!("cn0-g{prn:02}"))
                .h(height)
                .center_y()
                .gap(GAP)
                .fill(selection_fill(t, m.cn0_focus.selected(prn)))
                .child(tag_cell(m, prn, height, focus))
                .child(bar)
                .child(readout(m, index, prn, focus)),
        );
    }
    let key = row()
        .flex_wrap()
        .gap(8.0)
        .child(label("BAR cursor", CAPTION, t.quiet))
        .child(label("│ run mean", CAPTION, t.ink))
        .child(label("│ run peak", CAPTION, t.amber));
    col()
        .gap(8.0)
        .child(
            col()
                .gap(4.0)
                .padding(4.0)
                .fill(t.field)
                .child(list_viewport(list, n, height))
                .child(time_axis_row(m, &axis, LABEL, READ)),
        )
        .child(key)
}

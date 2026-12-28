//! Per-satellite C/N₀ history: independent micro-curves on a real-time axis,
//! one shared overlay chart, or cursor-value bars.

use super::data::{Cn0Series, index_at, nice_step, tick_text};
use super::pvt::BODY_HEIGHT;
use super::{CAPTION, MONO, Mode, Model, analysis_section, dot, empty, label, number};
use super::{tag, toggle_focus};
use crate::State;
use crate::workbench::{
    AXIS_LABEL, ITEM_GAP, Icon, NAV_DETAIL, READING, RELATED_GAP as GAP, SatelliteFocus,
    activate_button, activate_choice, choice_chip, controls, icon_button, navigation,
    satellite_color, segment_bar, selection_fill, text_segment,
};
use crate::workspace::Side;
use rune::{
    Align, Color, Cursor, Drag, El, Live, ScrollSpec, Shape, Tx, canvas_with, col, el, row,
};
use std::sync::Arc;

const LABEL: f32 = 36.0;
const READ: f32 = 46.0;
const AXIS_HEIGHT: f32 = 14.;
const PLOT_HEIGHT: f32 = BODY_HEIGHT - 3. * ITEM_GAP - AXIS_HEIGHT;
const BAR_KEY_HEIGHT: f32 = 16.;
const ROW_GAP: f32 = 1.;
const MIN_ROW_HEIGHT: f32 = 15.;
const CHIP_WIDTH: f32 = 73.;

fn scroll_key(side: Side) -> &'static str {
    match side {
        Side::Left => "cn0-list-scroll",
        Side::Right => "right-cn0-list-scroll",
    }
}

pub(super) fn reveal_focus(state: &State, tx: &mut Tx) {
    if let Some(prn) = state.focus_prn {
        let prefix = if state.overview.mode == Mode::Overlay {
            "chip"
        } else {
            "label"
        };
        tx.scroll_into_view_in(
            scroll_key(state.active_side()),
            format!("cn0-{prefix}-g{prn:02}"),
        );
    }
}

/// Only the PRN rows or the overlay legend scroll. Fit whole rows at both
/// ends of the viewport and leave the axis and the neighboring PVT in place.
struct ListLayout {
    height: f32,
    row_height: f32,
    key: &'static str,
    paging: Option<Paging>,
}

#[derive(Clone)]
struct Paging {
    offset: Live<f32>,
    previous: Live<f32>,
    next: Live<f32>,
}

impl Paging {
    fn new() -> Self {
        Self {
            offset: Live::new(0.),
            previous: Live::new(0.35),
            next: Live::new(1.),
        }
    }
}

impl ListLayout {
    fn new(m: &Model, width: f32) -> Self {
        let count = m.hist.prns.len();
        let key = scroll_key(m.side);
        if m.mode == Mode::Overlay {
            let columns = ((width + ITEM_GAP) / (CHIP_WIDTH + ITEM_GAP)) as usize;
            let rows = count.div_ceil(columns.max(1));
            return Self {
                height: rows.clamp(1, 2) as f32 * (controls::HEIGHT + ITEM_GAP) - ITEM_GAP,
                row_height: controls::HEIGHT,
                paging: (rows > 2).then(Paging::new),
                key,
            };
        }
        let height = if m.mode == Mode::Bars {
            PLOT_HEIGHT - GAP - BAR_KEY_HEIGHT
        } else {
            PLOT_HEIGHT
        };
        let capacity = ((height + ROW_GAP) / (MIN_ROW_HEIGHT + ROW_GAP)) as usize;
        Self {
            height,
            row_height: (height + ROW_GAP) / count.clamp(1, capacity) as f32 - ROW_GAP,
            paging: (count > capacity).then(Paging::new),
            key,
        }
    }

    fn viewport(&self, list: El) -> El {
        if let Some(paging) = self.paging.clone() {
            col()
                .key(self.key)
                .h(self.height)
                .scroll(ScrollSpec::default())
                .scroll_edge_fade(ITEM_GAP)
                .on_scroll_offset(move |pos| {
                    let y = pos.offset[1];
                    paging.offset.set(y);
                    paging.previous.set(if y > 0.5 { 1. } else { 0.35 });
                    paging
                        .next
                        .set(if y < pos.max[1] - 0.5 { 1. } else { 0.35 });
                })
                .child(list)
        } else {
            list
        }
    }

    fn tools(&self, m: &Model, switch: El) -> El {
        let Some(paging) = &self.paging else {
            return switch;
        };
        let mut tools = row().center_y().gap(ITEM_GAP);
        let scroll_key = self.key;
        let gap = if m.mode == Mode::Overlay {
            ITEM_GAP
        } else {
            ROW_GAP
        };
        let stride = self.row_height + gap;
        let page = self.height + gap;
        for (key, title, icon, opacity, down) in [
            (
                "cn0-prev",
                "Previous satellites",
                Icon::Up,
                &paging.previous,
                false,
            ),
            (
                "cn0-next",
                "Next satellites",
                Icon::Down,
                &paging.next,
                true,
            ),
        ] {
            let offset = paging.offset.clone();
            tools = tools.child(activate_button(
                icon_button(m.t, key, title, icon, false, false)
                    .size(controls::HEIGHT, controls::HEIGHT)
                    .min_w(controls::HEIGHT)
                    .live_opacity(opacity)
                    .wheel_scrolls(scroll_key),
                move |_, tx| {
                    // Page by complete rows, including after a partial wheel scroll.
                    let row = offset.get() / stride;
                    let y = if down {
                        row.floor() * stride + page
                    } else {
                        row.ceil() * stride - page
                    };
                    tx.scroll_to_y(scroll_key, y.max(0.));
                },
            ));
        }
        tools.child(switch)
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
        let text = if k == 0. {
            if ms { "0 ms" } else { "0 s" }.to_owned()
        } else {
            tick_text(k * step, step)
        };
        ticks.push(((k * step / total) as f32, text));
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

/// Both views keep the cursor behind the trace. A background-coloured disk
/// around a sample cuts a visible hole in a one-point-wide sparkline.
fn trace(
    mut shape: Shape,
    series: &Cn0Series,
    point: impl Fn(usize, f32) -> [f32; 2],
    cursor: usize,
    ink: Color,
    width: f32,
) -> Shape {
    for span in &series.spans {
        let line: Vec<_> = span
            .clone()
            .filter_map(|i| series.values[i].map(|v| point(i, v)))
            .collect();
        shape = match line.as_slice() {
            &[[x, y]] => shape.fill([[x - 2., y], [x, y - 2.], [x + 2., y], [x, y + 2.]], ink),
            _ => shape.stroke(line, width, ink),
        };
    }
    if let Some(&Some(v)) = series.values.get(cursor) {
        let [x, y] = point(cursor, v);
        let r = 1.65 * width;
        shape = shape.rounded_rect([x - r, y - r, r * 2., r * 2.], r, ink);
    }
    shape
}

#[test]
fn irregular_samples_keep_their_time_and_the_cursor_never_erases_the_line() {
    use rune::shape::Op;
    let times = [0., 2., 2.1, 149., 190., 210., 230.];
    let series = Cn0Series {
        values: vec![None, Some(41.), Some(35.), Some(43.), None, Some(44.), None],
        spans: vec![1..4, 5..6],
    };
    let paint = |cursor| {
        trace(
            Shape::new(),
            &series,
            |i, v| [times[i], v],
            cursor,
            Color::WHITE,
            1.45,
        )
    };
    let gap = paint(4);
    assert_eq!(gap.ops.len(), 2);
    assert!(
        matches!(&gap.ops[0], Op::Stroke { points, .. } if points == &[[2.,41.], [2.1,35.], [149.,43.]])
    );
    assert!(matches!(&gap.ops[1], Op::Fill { points, .. } if points[0] == [208., 44.]));
    let current = paint(2);
    assert_eq!(current.ops[..2], gap.ops);
    assert!(matches!(
        &current.ops[2..],
        [Op::Rect {
            color: Color::WHITE,
            ..
        }]
    ));
}

pub(super) fn view(m: &Model, stacked: bool, width: f32) -> El {
    let t = m.t;
    let mode = m.mode;
    let layout = ListLayout::new(m, width);
    let body = if m.hist.prns.is_empty() {
        el().w_full().h(BODY_HEIGHT).fill(t.field).child(
            empty(m.missing_lock().unwrap_or("NO C/N₀ OBSERVATIONS"), t).key("cn0-lock-empty"),
        )
    } else {
        match mode {
            Mode::Rows => rows(m, &layout),
            Mode::Overlay => overlay(m, &layout),
            Mode::Bars => bars(m, &layout),
        }
    };
    let spacing = if width < 400. { ITEM_GAP } else { GAP };
    let mut switch = segment_bar(t)
        .key("cn0-modes")
        .role("radiogroup")
        .label(crate::i18n::tr("C/N₀ history"));
    let group = format!("{}-cn0-modes", m.side.key());
    for (value, key, title) in [
        (Mode::Rows, "cn0-mode-rows", "Rows"),
        (Mode::Overlay, "cn0-mode-overlay", "Overlay"),
        (Mode::Bars, "cn0-mode-bars", "Bars"),
    ] {
        let item = text_segment(t, &group, key, &crate::i18n::tr(title), mode == value)
            .role("radio")
            .px(spacing);
        switch = switch.child(activate_choice(item, move |state, tx| {
            state.overview.mode = value;
            reveal_focus(state, tx);
        }));
    }
    let detail = if stacked || width < 360. || (width < 440. && layout.paging.is_some()) {
        "dB-Hz".to_owned()
    } else {
        format!(
            "{} {} dB-Hz",
            crate::i18n::tr("Mean"),
            number(m.mean_cn0(), 1)
        )
    };
    analysis_section("cn0-panel")
        .child(
            row()
                .center_y()
                .justify_between()
                .flex_wrap()
                .gap(spacing)
                .child(
                    row()
                        .center_y()
                        .gap(GAP)
                        .child(crate::workbench::section_title(
                            t,
                            super::Icon::Signal,
                            "C/N₀ history",
                        ))
                        .child(label(detail, NAV_DETAIL, t.quiet).key("cn0-detail")),
                )
                .child(layout.tools(m, switch)),
        )
        .child(body.key("cn0-body"))
}

fn time_axis_row(m: &Model, axis: &Axis, left: f32, right: f32) -> El {
    let t = m.t;
    let w = m.hist_width;
    let side = m.side;
    let mut strip =
        el().h(AXIS_HEIGHT)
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
    let line = row()
        .key("cn0-axis")
        .gap(GAP)
        .child(el().w(left))
        .child(strip);
    if right > 0.0 {
        line.child(el().w(right))
    } else {
        line
    }
}

fn tag_cell(m: &Model, prn: u8, height: f32, focus: SatelliteFocus) -> El {
    let t = m.t;
    let ink = if m.cn0_focus.selected(prn) {
        satellite_color(prn, t)
    } else {
        focus.text(prn, t.ink, t)
    };
    let control = navigation(row(), t, false)
        .key(format!("cn0-label-g{prn:02}"))
        .label(format!("{} G{prn:02}", crate::i18n::tr("Satellite")))
        .checked(m.cn0_focus.selected(prn))
        .w(LABEL)
        .h(height)
        .center_y()
        .child(label(
            format!("G{prn:02}"),
            if focus.selected(prn) { READING } else { MONO },
            ink,
        ));
    activate_button(control, move |state, tx| toggle_focus(state, prn, tx))
}

fn readout(m: &Model, index: usize, prn: u8, focus: SatelliteFocus) -> El {
    let t = m.t;
    let value = m.hist.series[index].values[m.cursor];
    let (text, ink) = match value {
        Some(v) if m.sat(prn).is_none() => (format!("{v:.1}*"), t.amber),
        Some(v) => (
            number(Some(f64::from(v)), 1),
            focus.text(prn, satellite_color(prn, t), t),
        ),
        None if m.lost_at_cursor[usize::from(prn)] => ("LOST".to_owned(), t.danger),
        None => ("—".to_owned(), t.quiet),
    };
    let reading = label(text, if focus.muted(prn) { MONO } else { READING }, ink)
        .key(format!("cn0-read-g{prn:02}"))
        .w(READ)
        .align(Align::End);
    if value.is_some() && m.sat(prn).is_none() {
        reading.help(crate::i18n::tr("Weak tracking"))
    } else {
        reading
    }
}

fn rows(m: &Model, layout: &ListLayout) -> El {
    let t = m.t;
    let axis = time_axis(m.duration, m.hist_width);
    let grid = fractions(&axis);
    let height = layout.row_height;
    let mut list = col().gap(ROW_GAP);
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
        .gap(ITEM_GAP)
        .padding(ITEM_GAP)
        .fill(t.field)
        .child(layout.viewport(list))
        .child(time_axis_row(m, &axis, LABEL, READ))
}

fn spark(m: &Model, index: usize, prn: u8, height: f32, grid: Vec<f32>) -> El {
    let t = m.t;
    let hist = Arc::clone(&m.hist);
    let times = Arc::clone(&m.times);
    let (duration, lo, hi, cursor) = (m.duration, m.hist.lo, m.hist.hi, m.cursor);
    let focus = m.cn0_focus;
    let dim = focus.muted(prn);
    let focused = focus.selected(prn);
    let ink = focus.ink(prn, satellite_color(prn, t), t);
    canvas_with(move |[w, h], _| {
        if w < 1.0 || h < 1.0 {
            return Shape::new();
        }
        let mut s = Shape::new();
        for f in &grid {
            let x = (f * w).clamp(0.5, w - 0.5);
            s = s.stroke(vec![[x, 0.0], [x, h]], 0.75, t.plot_grid());
        }
        s = s.stroke(vec![[0.0, h - 0.5], [w, h - 0.5]], 0.75, t.plot_grid());
        let x_of = |k: usize| (times[k] / duration).clamp(0.0, 1.0) * (w - 1.0) + 0.5;
        let y_of = |v: f32| h - 2.0 - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * (h - 4.0);
        if cursor < times.len() {
            let x = x_of(cursor);
            s = s.stroke([[x, 0.], [x, h]], 1.2, t.amber.alpha(0.9));
        }
        // At this scale, shading hundreds of subpixel intervals creates
        // vertical stripes. Keep every measured point in the stroke instead.
        let width = if focused {
            1.9
        } else if dim {
            1.2
        } else {
            1.45
        };
        trace(
            s,
            &hist.series[index],
            |i, v| [x_of(i), y_of(v)],
            cursor,
            ink,
            width,
        )
    })
    .key(format!("cn0-chart-g{prn:02}"))
    .grow(1.0)
    .min_w(0.0)
    .h(height)
    .cursor(Cursor::Crosshair)
    .on_drag(scrub(Arc::clone(&m.times), m.duration))
}

fn overlay(m: &Model, layout: &ListLayout) -> El {
    let t = m.t;
    let height = PLOT_HEIGHT - GAP - layout.height;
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
            s = s.stroke(vec![[x, 0.0], [x, h]], 0.75, t.plot_grid());
        }
        for f in &level_lines {
            let y = h - 3.0 - f * (h - 6.0);
            s = s.stroke(vec![[0.0, y], [w, y]], 1.0, t.plot_grid());
        }
        if cursor < times.len() {
            let x = x_of(cursor);
            s = s.stroke([[x, 0.], [x, h]], 1.2, t.amber.alpha(0.9));
        }
        let mut order: Vec<_> = hist.prns.iter().zip(&hist.series).collect();
        order.sort_by_key(|(prn, _)| focus.selected(**prn));
        for (&prn, series) in order {
            let ink = focus.ink(prn, satellite_color(prn, t).alpha(0.92), t);
            let width = if focus.selected(prn) {
                2.2
            } else if focus.muted(prn) {
                0.9
            } else {
                1.2
            };
            s = trace(s, series, |i, v| [x_of(i), y_of(v)], cursor, ink, width);
        }
        s
    })
    .key("cn0-overlay")
    .grow(1.0)
    .min_w(0.0)
    .h(height)
    .cursor(Cursor::Crosshair)
    .on_drag(scrub(Arc::clone(&m.times), m.duration));
    let mut gutter = el().w(LABEL).h(height);
    for (f, text) in &levels.ticks {
        let y = height - 3.0 - f * (height - 6.0);
        gutter = gutter.child(tag(
            text.clone(),
            t.quiet,
            0.0,
            y - 7.0,
            LABEL - 4.0,
            Align::End,
        ));
    }
    let mut chips = row().flex_wrap().gap(ITEM_GAP);
    for (index, &prn) in m.hist.prns.iter().enumerate() {
        let value = m.hist.series[index].values[m.cursor];
        let focused = m.cn0_focus.selected(prn);
        let level = value.map_or_else(|| "—".to_owned(), |v| format!("{v:.1}"));
        let weak = value.is_some() && m.sat(prn).is_none();
        let ink = m.cn0_focus.prn_text(prn, t.ink, t);
        // Swap the marker with the reading, without a cross-fade or a shift in the digits.
        let marker = if weak {
            label("*", AXIS_LABEL, t.amber)
                .key(format!("cn0-weak-g{prn:02}"))
                .w(7.)
                .align(Align::Center)
        } else {
            dot(m.cn0_focus.ink(prn, satellite_color(prn, t), t))
        };
        let chip = choice_chip(t, focused)
            .key(format!("cn0-chip-g{prn:02}"))
            .label(format!("{} G{prn:02}", crate::i18n::tr("Satellite")))
            .a11y_value(if weak {
                format!("{level} dB-Hz · {}", crate::i18n::tr("Weak tracking"))
            } else {
                format!("{level} dB-Hz")
            })
            .w(CHIP_WIDTH)
            .px(ITEM_GAP)
            .child(marker.transition(rune::Transition::none()))
            .child(label(format!("G{prn:02}"), MONO, ink))
            // Keep the space for a two-digit reading through a loss of lock.
            .child(
                label(
                    level,
                    AXIS_LABEL,
                    if weak {
                        t.amber
                    } else if value.is_some() {
                        ink
                    } else {
                        t.quiet
                    },
                )
                .key(format!("cn0-read-g{prn:02}"))
                .min_w(27.)
                .align(Align::End),
            );
        let chip = if weak {
            chip.help(crate::i18n::tr("Weak tracking"))
        } else {
            chip
        };
        chips = chips.child(activate_button(chip, move |state, tx| {
            toggle_focus(state, prn, tx)
        }));
    }
    col()
        .gap(GAP)
        .child(
            col()
                .gap(ITEM_GAP)
                .padding(ITEM_GAP)
                .fill(t.field)
                .child(row().gap(GAP).child(gutter).child(chart))
                .child(time_axis_row(m, &time, LABEL, 0.0)),
        )
        .child(layout.viewport(chips))
}

fn bars(m: &Model, layout: &ListLayout) -> El {
    let t = m.t;
    let (lo, hi) = (m.hist.lo, m.hist.hi);
    let axis = level_axis(lo, hi);
    let grid = fractions(&axis);
    let height = layout.row_height;
    let focus = SatelliteFocus::among(
        m.focus,
        m.hist
            .prns
            .iter()
            .copied()
            .zip(&m.hist.series)
            .filter_map(|(prn, series)| series.values[m.cursor].map(|_| prn)),
    );
    let mut list = col().gap(ROW_GAP);
    for (index, &prn) in m.hist.prns.iter().enumerate() {
        let value = m.hist.series[index].values[m.cursor];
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
                s = s.stroke(vec![[x, 0.0], [x, h]], 0.75, t.plot_grid());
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
        .h(height.min(22.));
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
        .center_y()
        .min_h(BAR_KEY_HEIGHT)
        .flex_wrap()
        .gap(GAP)
        .child(label("BAR cursor", CAPTION, t.quiet))
        .child(label("│ run mean", CAPTION, t.ink))
        .child(label("│ run peak", CAPTION, t.amber));
    col()
        .gap(GAP)
        .child(
            col()
                .gap(ITEM_GAP)
                .padding(ITEM_GAP)
                .fill(t.field)
                .child(layout.viewport(list))
                .child(time_axis_row(m, &axis, LABEL, READ)),
        )
        .child(key)
}

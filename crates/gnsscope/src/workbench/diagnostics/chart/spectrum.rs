//! Frequency navigation for the recorded, FFT-shifted IQ spectrum.
use super::{
    Hover, Pointer, Span, Tool, axis, controls, crosshair, fraction, marker_inks, nearest_sample,
    paint, set_hover_y, time_window,
};
use crate::State;
use crate::i18n;
use crate::preferences::Language;
use crate::workbench::diagnostics::widgets::card;
use crate::workbench::{
    BODY, ITEM_GAP, Icon, PLOT_PAD, RELATED_GAP, Theme, activate_button, icon_button,
    icons::marker_button, label, literal, scale_x, section_title,
};
use rune::{Cursor, El, Key, Phase, Shape, canvas_with, col, el, row};
use std::rc::Rc;

const AXIS: f32 = 52.0;
mod history;

/// The sample rate belongs to the run settings, not the saved measurement.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub(in crate::workbench::diagnostics) struct Bin {
    index: usize,
    len: usize,
}

impl Bin {
    pub(in crate::workbench::diagnostics) fn valid(self, run: &crate::receiver::Run) -> bool {
        self.index < self.len
            && run.epochs.iter().any(|epoch| {
                epoch
                    .spectrum_dbfs
                    .as_ref()
                    .is_some_and(|bins| bins.len() == self.len && bins[self.index].is_finite())
            })
    }
}

#[derive(Default)]
pub(in crate::workbench::diagnostics) struct Interaction {
    history: history::Controls,
    x: Option<Span>,
    pub(in crate::workbench::diagnostics) markers: [Option<Bin>; 2],
    pub(in crate::workbench::diagnostics) cursor: Option<Bin>,
    tool: Tool,
    hover: Hover,
}

impl Interaction {
    pub(in crate::workbench::diagnostics) fn rewind(&mut self, cursor: usize) {
        self.history.rewind(cursor)
    }
    fn place(&mut self, bin: Bin) {
        match self.tool {
            Tool::A | Tool::B => {
                self.markers[usize::from(self.tool == Tool::B)] = Some(bin);
                self.tool = Tool::Seek;
            }
            _ => self.cursor = Some(bin),
        }
    }
}

struct Data {
    frequencies: Vec<f64>,
    bins: Vec<f32>,
    full: Span,
    y: Span,
}

impl Data {
    fn at(state: &State) -> Option<Self> {
        let bins = state
            .display_run()?
            .epochs
            .get(state.cursor())?
            .spectrum_dbfs
            .as_ref()?;
        Some(Self::new(
            bins.clone(),
            state.shown_settings().sample_rate_hz.max(1) as f64,
        ))
    }

    fn new(bins: Vec<f32>, rate: f64) -> Self {
        let step = rate / bins.len().max(1) as f64;
        let half = (bins.len() / 2) as f64;
        let frequencies = (0..bins.len())
            .map(|index| (index as f64 - half) * step)
            .collect();
        let (low, high) = bins
            .iter()
            .filter(|value| value.is_finite())
            .fold((-100.0_f32, 0.0_f32), |(low, high), &value| {
                (low.min(value), high.max(value))
            });
        Self {
            frequencies,
            bins,
            full: Span::new(-rate / 2.0, rate / 2.0),
            y: axis::Ticks::enclosing(Span::new(f64::from(low), f64::from(high))),
        }
    }

    fn span(&self, view: &Interaction) -> Span {
        view.x
            .and_then(|x| Span::checked(x.low.max(self.full.low), x.high.min(self.full.high)))
            .unwrap_or(self.full)
    }

    fn bin(&self, index: usize) -> Bin {
        Bin {
            index,
            len: self.bins.len(),
        }
    }

    fn index(&self, bin: Bin) -> Option<usize> {
        // Across different FFT sizes only an exact frequency match is meaningful.
        let len = self.bins.len();
        let offset = (bin.index as i128 - (bin.len / 2) as i128) * len as i128;
        if bin.len == 0 || offset % bin.len as i128 != 0 {
            return None;
        }
        let index = (len / 2) as i128 + offset / bin.len as i128;
        (0..len as i128).contains(&index).then_some(index as usize)
    }

    fn at_point(&self, x: Span, point: f32, width: f32) -> Option<usize> {
        (width > 2.0 * PLOT_PAD).then_some(())?;
        nearest_sample(&self.frequencies, x, x.at(fraction(point, width)), |&f| f)
    }

    fn value(&self, index: usize) -> Option<f64> {
        self.bins
            .get(index)
            .copied()
            .filter(|v| v.is_finite())
            .map(f64::from)
    }

    fn zoom(&self, x: Span, anchor: f64, factor: f64) -> Option<Span> {
        let min = 2.0 * self.full.width() / self.bins.len().max(1) as f64;
        let next = x.zoom(self.full, anchor, factor, min);
        (next.width() < self.full.width()).then_some(next)
    }
}

fn frequency_text(hz: f64) -> String {
    let mhz = format!("{:.9}", hz / 1e6);
    format!("{} MHz", mhz.trim_end_matches('0').trim_end_matches('.'))
}

fn endpoint(data: &Data, index: usize) -> String {
    format!(
        "{}  ·  {}",
        frequency_text(data.frequencies[index]),
        controls::endpoint_text(data.value(index), 1, "dBFS")
    )
}

/// Keep each number with its unit. An endpoint can wrap before the separator.
fn measurement_text(text: &str) -> String {
    let unbreakable = |part: &str| part.replace(' ', "\u{a0}");
    match text.split_once("  ·  ") {
        Some((frequency, power)) => {
            format!(
                "{}  ·\u{a0}\u{a0}{}",
                unbreakable(frequency),
                unbreakable(power)
            )
        }
        None => unbreakable(text),
    }
}

fn indices(data: &Data, view: &Interaction) -> [Option<usize>; 2] {
    view.markers.map(|bin| bin.and_then(|b| data.index(b)))
}

pub(super) fn rows(state: &State) -> Vec<(String, String)> {
    let view = &state.diagnostics.charts.spectrum;
    if view.markers == [None; 2] {
        return Vec::new();
    }
    let Some(data) = Data::at(state) else {
        return Vec::new();
    };
    let found = indices(&data, view);
    let mut rows = Vec::new();
    for (tag, index) in ["A", "B"].into_iter().zip(found) {
        if let Some(index) = index {
            rows.push((
                format!(
                    "{} · {tag}",
                    i18n::translated(state.ui.language, "Spectrum")
                ),
                endpoint(&data, index),
            ));
        }
    }
    if let [Some(a), Some(b)] = found {
        let (delta, stats) = controls::interval(a, b, |i| data.value(i));
        rows.push((
            "Δf".into(),
            controls::delta_text(Some(data.frequencies[b] - data.frequencies[a]), 3, "Hz"),
        ));
        super::inspector::append_stats(&mut rows, state, delta, stats.as_ref(), 1, "dBFS");
    }
    rows
}

pub(in crate::workbench::diagnostics) fn view(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    compact: bool,
) -> Option<El> {
    state.display_run()?;
    let view = &state.diagnostics.charts.spectrum;
    let history = view.history.get(state);
    let mut frame = Data::at(state).unwrap_or_else(|| {
        Data::new(
            vec![f32::NAN; 256],
            state.shown_settings().sample_rate_hz.max(1) as f64,
        )
    });
    let peak = view.history.peak && frame.bins.len() == 256;
    if peak {
        history.extend_scale(&mut frame)
    }
    let data = Rc::new(frame);
    let x = data.span(view);
    let height = if compact { 152.0 } else { 180.0 };
    let width = view.hover.size.get()[0];
    let markers = indices(&data, view);
    let selected = view.cursor.and_then(|bin| data.index(bin));
    let disabled = !data.bins.iter().any(|v| v.is_finite());
    update_hover(&data, x, view);

    let mut tools = row().flex_wrap().center_y().gap(ITEM_GAP);
    let measured = view.markers != [None; 2];
    if measured {
        tools = tools.child(activate_button(
            icon_button(
                t,
                "spectrum-clear-markers",
                "Clear A and B",
                Icon::Close,
                false,
                false,
            ),
            |state, tx| {
                let view = &mut state.diagnostics.charts.spectrum;
                view.markers = [None; 2];
                view.tool = Tool::Seek;
                tx.focus(
                    state.control_key(state.active_side(), "spectrum"),
                    tx.by_keys(),
                );
            },
        ));
    }
    for (key, title, icon, factor) in [
        ("spectrum-reset", "Reset chart view", Icon::Reset, None),
        ("spectrum-zoom-out", "Zoom out", Icon::Minus, Some(2.0)),
        ("spectrum-zoom-in", "Zoom in", Icon::Plus, Some(0.5)),
    ] {
        if view.x.is_none() && factor != Some(0.5) {
            continue;
        }
        let data = Rc::clone(&data);
        tools = tools.child(activate_button(
            icon_button(t, key, title, icon, false, disabled),
            move |state, tx| {
                let view = &mut state.diagnostics.charts.spectrum;
                let x = data.span(view);
                let anchor = view
                    .cursor
                    .and_then(|bin| data.index(bin))
                    .map(|i| data.frequencies[i])
                    .filter(|&f| x.contains(f))
                    .map_or(0.5, |f| x.fraction(f));
                view.x = factor.and_then(|scale| data.zoom(x, anchor, scale));
                view.hover.clear();
                if view.x.is_none() {
                    tx.focus(
                        state.control_key(state.active_side(), "spectrum"),
                        tx.by_keys(),
                    );
                }
            },
        ));
    }
    for (index, (tool, icon, key, title)) in [
        (Tool::A, Icon::MarkerA, "spectrum-mark-a", "Place cursor A"),
        (Tool::B, Icon::MarkerB, "spectrum-mark-b", "Place cursor B"),
    ]
    .into_iter()
    .enumerate()
    {
        let ink = marker_inks(t)[index];
        let marker = marker_button(
            t,
            key.into(),
            title,
            icon,
            ink,
            markers[index].is_some(),
            view.tool == tool,
        )
        .help_keys(["Enter"])
        .help_row(if state.ui.language == Language::Chinese {
            "点击频点，或用方向键选择后按 Enter"
        } else {
            "Click a bin, or select one with the arrow keys and press Enter"
        });
        tools = tools.child(if disabled {
            crate::workbench::controls::disable(marker).layer_opacity(0.42)
        } else {
            activate_button(marker, move |state, tx| {
                let view = &mut state.diagnostics.charts.spectrum;
                view.tool = if view.tool == tool { Tool::Seek } else { tool };
                tx.focus(
                    state.control_key(state.active_side(), "spectrum"),
                    tx.by_keys(),
                );
            })
        });
    }
    let paint_data = Rc::clone(&data);
    let layout_data = Rc::clone(&data);
    let side = state.side;
    let overlay = peak.then(|| history.clone());
    let mut plot = canvas_with(move |size, _| {
        let shape = draw(&paint_data, x, size, t, selected, markers);
        if let Some(h) = &overlay {
            h.overlay(shape, &paint_data, x, size, t)
        } else {
            shape
        }
    })
    .key(state.control_key("spectrum"))
    .h(height)
    .min_w(0.0)
    .grow(1.0)
    .w_full()
    .clip_soft(0.0)
    .on_layout_tx(move |state: &mut State, [_, _, width, height], tx| {
        let pane = state.analysis(side);
        let view = &pane.diagnostics.charts.spectrum;
        let changed = view.hover.size.get()[0] != width;
        view.hover.size.set([width, height]);
        update_hover(&layout_data, x, view);
        if changed {
            tx.instant();
        } else {
            tx.live_only();
        }
    });
    if disabled {
        plot = plot.child(
            label("No FFT available at this epoch", BODY, t.muted)
                .pin(Some(PLOT_PAD), Some(height * 0.45), Some(PLOT_PAD), None)
                .inert()
                .wrap(),
        );
    } else {
        plot = bind(plot, Rc::clone(&data), x, t, state.ui.language, side).child(crosshair(
            "spectrum",
            &view.hover,
            t,
        ));
    }

    let displayed = |index: Option<usize>| index.map_or_else(|| "—".into(), |i| endpoint(&data, i));
    let delta = markers[0]
        .zip(markers[1])
        .map(|(a, b)| data.frequencies[b] - data.frequencies[a]);
    let reading = |key, title, text: String, ink, width, grow| {
        col()
            .min_w(width)
            .w(width)
            .grow(grow)
            .child(literal(title, axis::FONT, ink))
            .child(
                literal(measurement_text(&text), axis::FONT, t.ink)
                    .key(key)
                    .a11y_value(text)
                    .wrap()
                    .min_h(30.0),
            )
    };
    let [a_ink, b_ink] = marker_inks(t);
    let measurements = measured.then(|| {
        row()
            .w_full()
            .min_w(0.0)
            .flex_wrap()
            .gap(RELATED_GAP)
            .key("spectrum-measurements")
            .child(reading(
                "spectrum-measure-a",
                "A",
                displayed(markers[0]),
                a_ink,
                192.0,
                1.0,
            ))
            .child(reading(
                "spectrum-measure-b",
                "B",
                displayed(markers[1]),
                b_ink,
                192.0,
                1.0,
            ))
            .child(reading(
                "spectrum-delta-frequency",
                "Δf",
                controls::delta_text(delta, 3, "Hz"),
                t.muted,
                136.0,
                0.0,
            ))
    });
    Some(
        card("spectrum-panel")
            .child(
                row()
                    .justify_between()
                    .center_y()
                    .flex_wrap()
                    .gap(RELATED_GAP)
                    .child(section_title(t, Icon::Signal, "Spectrum"))
                    .child(tools),
            )
            .child(label("Power per FFT bin (dBFS) · MHz", BODY, t.muted))
            .child(
                col()
                    .gap(ITEM_GAP)
                    .child(
                        row()
                            .gap(RELATED_GAP)
                            .child(axis::y_labels(t, data.y, AXIS, height, None))
                            .child(plot),
                    )
                    .child(
                        row()
                            .gap(RELATED_GAP)
                            .child(el().w(AXIS).min_w(AXIS))
                            .child(axis::x_labels(
                                t,
                                x,
                                width,
                                |i| format!("spectrum-tick-{i}"),
                                |hz, step| axis::number(hz / 1e6, step / 1e6),
                            )),
                    ),
            )
            .children(measurements)
            .child(history::view(state, t, history, x, &data)),
    )
}

fn preview(data: &Data, x: Span, view: &Interaction, point: Pointer) -> Option<usize> {
    if !(0.0..=point.width).contains(&point.x) || !(0.0..=point.height).contains(&point.y) {
        view.hover.clear();
        return None;
    }
    data.at_point(x, point.x, point.width)
}

fn update_hover(data: &Data, x: Span, view: &Interaction) {
    let hover = &view.hover;
    let [width, height] = hover.size.get();
    let index = if let Some(point) = hover.pointer.get() {
        preview(
            data,
            x,
            view,
            Pointer {
                width,
                height,
                ..point
            },
        )
    } else {
        view.cursor
            .and_then(|bin| data.index(bin))
            .filter(|&i| x.contains(data.frequencies[i]))
    };
    let Some(index) = index else {
        hover.opacity.set(0.0);
        hover.value_opacity.set(0.0);
        hover.readout.set("");
        return;
    };
    hover.vertical.set([
        scale_x(x.fraction(data.frequencies[index]) as f32, width),
        0.0,
    ]);
    hover.opacity.set(1.0);
    set_hover_y(hover, data.value(index), data.y, height);
    hover.readout.set(endpoint(data, index));
}

fn bind(
    plot: El,
    data: Rc<Data>,
    x: Span,
    t: Theme,
    language: Language,
    side: crate::workspace::Side,
) -> El {
    let hover_data = Rc::clone(&data);
    let wheel = Rc::clone(&data);
    let seek = Rc::clone(&data);
    let leave = Rc::clone(&data);
    plot.cursor(Cursor::Crosshair)
        .hover_tracks_bounds()
        .focusable(true)
        .focus_ring(1.0, 0.0, t.cyan)
        .label(i18n::tr("Spectrum"))
        .description(if language == Language::Chinese {
            "滚轮缩放频率 · 方向键选择频点 · Enter 放置 A/B · W 瀑布图 · P 峰值保持 · R 重置峰值"
        } else {
            "Wheel to zoom frequency · Arrow keys select bins · Enter places A/B · W waterfall · P peak hold · R restart hold"
        })
        .on_pointer_move_local(move |state: &mut State, p, tx| {
            let pane = state.analysis(side);
            let view = &pane.diagnostics.charts.spectrum;
            view.hover.pointer.set(Some(Pointer {
                x: p.x,
                y: p.y,
                width: p.w,
                height: p.h,
            }));
            update_hover(&hover_data, x, view);
            tx.live_only();
        })
        .on_hover_change(move |state: &mut State, inside, tx| {
            if !inside {
                let pane = state.analysis(side);
                let view = &pane.diagnostics.charts.spectrum;
                view.hover.clear();
                update_hover(&leave, x, view);
            }
            tx.live_only();
        })
        .on_wheel(move |state: &mut State, event, tx| {
            state.in_pane(side, |state| {
                let view = &mut state.diagnostics.charts.spectrum;
                let [width, height] = view.hover.size.get();
                if event.touch
                    || event.mods.shift
                    || !event.dy.is_finite()
                    || event.dy == 0.0
                    || width <= 2.0 * PLOT_PAD
                {
                    return false;
                }
                if event.momentum {
                    tx.live_only();
                    return true;
                }
                let scale = (f64::from(event.dy) / 180.0).clamp(-1.0, 1.0).exp();
                view.x = wheel.zoom(wheel.span(view), fraction(event.x, width), scale);
                view.hover.pointer.set(Some(Pointer {
                    x: event.x,
                    y: event.y,
                    width,
                    height,
                }));
                update_hover(&wheel, wheel.span(view), view);
                tx.instant();
                true
            })
        })
        .on_drag(move |state: &mut State, drag, tx| {
            let view = &mut state.diagnostics.charts.spectrum;
            if drag.cancelled()
                || drag.phase == Phase::Down
                || (view.tool != Tool::Seek && drag.phase != Phase::Up)
            {
                return;
            }
            if let Some(index) = seek.at_point(x, drag.x, drag.w) {
                view.place(seek.bin(index));
                tx.instant();
            }
        })
        .on_key(move |state: &mut State, event, tx| {
            let cursor=state.cursor();
            let view = &mut state.pane_diagnostics_mut(side).charts.spectrum;
            if let Key::Text(text)=&event.key && !event.mods.cmd && !event.mods.ctrl && !event.mods.alt && !tx.key_repeat() && view.history.shortcut(text,cursor){
                state.paper.close();tx.instant();return true;
            }
            let window = time_window(&data.frequencies, x, |&f| f);
            if event.key == Key::Escape && view.tool != Tool::Seek {
                view.tool = Tool::Seek;
                return true;
            }
            if window.is_empty() {
                return matches!(
                    event.key,
                    Key::Left | Key::Right | Key::Home | Key::End | Key::Enter
                );
            }
            let first = window.start;
            let last = window.end - 1;
            let current = view
                .cursor
                .and_then(|f| data.index(f))
                .filter(|i| window.contains(i));
            let index = match event.key {
                Key::Left => current.map_or(last, |i| i.saturating_sub(1).max(first)),
                Key::Right => current.map_or(first, |i| (i + 1).min(last)),
                Key::Home => first,
                Key::End => last,
                Key::Enter => current
                    .or_else(|| {
                        view.hover
                            .pointer
                            .get()
                            .and_then(|point| preview(&data, x, view, point))
                    })
                    .unwrap_or(first),
                _ => return false,
            };
            view.hover.clear();
            if event.key == Key::Enter {
                view.place(data.bin(index));
            } else {
                view.cursor = Some(data.bin(index));
            }
            update_hover(&data, x, view);
            tx.instant();
            true
        })
}

fn draw(
    data: &Data,
    x: Span,
    [width, height]: [f32; 2],
    t: Theme,
    selected: Option<usize>,
    markers: [Option<usize>; 2],
) -> Shape {
    if width <= 2.0 * PLOT_PAD || height <= 2.0 * PLOT_PAD {
        return Shape::new();
    }
    let shape = axis::grid(Shape::new(), t, x, Some(data.y), [width, 0.0, height]);
    let pixel = |[f, v]: [f64; 2]| [scale_x(f as f32, width), scale_x((1.0 - v) as f32, height)];
    let values = data.frequencies.iter().enumerate().map(|(i, &frequency)| {
        data.value(i)
            .map(|db| [x.fraction(frequency), data.y.fraction(db)])
    });
    let mut shape = paint::trace(shape, values, pixel, 1.55, t.cyan);
    let inks = marker_inks(t);
    for (index, ink) in [selected, markers[0], markers[1]]
        .into_iter()
        .zip([t.muted, inks[0], inks[1]])
    {
        if let Some(index) = index.filter(|&i| x.contains(data.frequencies[i])) {
            let px = pixel([x.fraction(data.frequencies[index]), 0.0])[0];
            shape = shape.stroke([[px, PLOT_PAD], [px, height - PLOT_PAD]], 1.2, ink);
            shape = shape.rect([px - 1.5, height - PLOT_PAD - 2.0, 3.0, 4.0], ink);
        }
    }
    shape
}

#[cfg(test)]
mod tests;

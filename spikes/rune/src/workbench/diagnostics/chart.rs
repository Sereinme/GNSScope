//! Epoch-aligned time charts. The same viewport maps traces, ticks, event marks and input.
mod controls;
mod interaction;
mod paint;
#[cfg(test)]
mod tests;

use super::data::Points;
use crate::State;
use crate::i18n;
use crate::preferences::Accent;
use crate::workbench::{Icon, MONO, PLOT_PAD, Theme, color, icon_button, label, literal, scale_x};
use interaction::{Gesture, Hover, Interaction, Playback, Pointer, Span, Tool};
use rune::{Align, Color, Cursor, Drag, El, Key, Phase, Tx, canvas_with, col, el, row};
use std::ops::Range;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Id {
    Tracking,
    IqLevel,
    IqDc,
    Position,
    Compare,
}

impl Id {
    fn key(self) -> &'static str {
        match self {
            Self::Tracking => "tracking-history",
            Self::IqLevel => "iq-level",
            Self::IqDc => "iq-dc",
            Self::Position => "position-enu",
            Self::Compare => "compare-differences",
        }
    }

    fn element(self, part: &str) -> String {
        format!("{}-{part}", self.key())
    }
}

#[derive(Default)]
pub(super) struct Charts {
    plots: [Interaction; 5],
    pub(super) expanded: Option<Id>,
    viewport_height: f32,
    controls_height: f32,
}

impl Charts {
    fn expanded_height(&self) -> f32 {
        (self.viewport_height - self.controls_height).max(144.0)
    }

    pub(super) fn reset_tracking_axis(&mut self) {
        let chart = &mut self.plots[Id::Tracking as usize];
        chart.auto_y();
        chart.show_axis = false;
    }
}

impl Id {
    fn state(self, state: &State) -> &Interaction {
        &state.diagnostics.charts.plots[self as usize]
    }

    fn edit(self, state: &mut State) -> &mut Interaction {
        &mut state.diagnostics.charts.plots[self as usize]
    }
}

pub(super) struct Line {
    pub id: u8,
    pub name: String,
    pub ink: Color,
    pub width: f32,
    pub points: Points,
}

impl Line {
    fn value(&self, index: usize) -> Option<f64> {
        let [_, value] = self.points.get(index).copied().flatten()?;
        value.is_finite().then(|| f64::from(value))
    }
}

pub(super) struct Chart {
    pub id: Id,
    pub title: &'static str,
    pub unit: &'static str,
    pub lines: Vec<Line>,
    pub range: (f32, f32),
    pub decimals: usize,
    pub height: f32,
    pub selected_line: Option<u8>,
    pub marks: Vec<(usize, Color)>,
}

struct Data {
    times: Vec<f64>,
    full: Span,
    sample_period: f64,
    lines: Vec<Line>,
    decimals: usize,
    unit: &'static str,
    selected_line: Option<u8>,
    focused_line: Option<usize>,
    visible: Vec<usize>,
}

impl Data {
    fn new(state: &State, spec: Chart, interaction: &Interaction) -> Self {
        let sample_period = 1.0 / state.shown_settings().sample_rate_hz.max(1) as f64;
        let epochs = state
            .display_run()
            .map_or(&[][..], |run| run.epochs.as_slice());
        let times = epochs
            .iter()
            .map(|epoch| epoch.start_sample as f64 * sample_period)
            .collect();
        let end = epochs
            .last()
            .map_or(0, |epoch| epoch.start_sample + epoch.samples);
        let visible: Vec<_> = spec
            .lines
            .iter()
            .enumerate()
            .filter_map(|(index, line)| interaction.visible(line.id).then_some(index))
            .collect();
        // The default readout selection is independent of explicit trace focus.
        let focused_line = if spec.id == Id::Tracking {
            state
                .focus_prn
                .and_then(|prn| visible.iter().copied().find(|&i| spec.lines[i].id == prn))
        } else {
            None
        };
        Self {
            times,
            full: Span::new(0.0, (end as f64 * sample_period).max(0.001)),
            sample_period,
            lines: spec.lines,
            decimals: spec.decimals,
            unit: spec.unit,
            selected_line: spec.selected_line,
            focused_line,
            visible,
        }
    }

    fn between(&self, span: Span) -> Range<usize> {
        self.times.partition_point(|&time| time < span.low)
            ..self.times.partition_point(|&time| time <= span.high)
    }

    fn nearest(&self, span: Span, time: f64) -> Option<usize> {
        let range = self.between(span);
        let times = &self.times[range.clone()];
        if times.is_empty() {
            return None;
        }
        let right = times.partition_point(|&candidate| candidate < time);
        let left = right.saturating_sub(1);
        let right = right.min(times.len() - 1);
        Some(
            range.start
                + if (time - times[left]).abs() <= (times[right] - time).abs() {
                    left
                } else {
                    right
                },
        )
    }

    fn auto_y(&self, x: Span, fallback: Span) -> Span {
        let indices = self.between(x);
        let (min, max) = self
            .visible
            .iter()
            .flat_map(|&line| {
                indices
                    .clone()
                    .filter_map(move |i| self.lines[line].value(i))
            })
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(min, max), value| {
                (min.min(value), max.max(value))
            });
        if !min.is_finite() {
            return fallback;
        }
        let pad = ((max - min) * 0.08).max(10_f64.powi(-(self.decimals as i32)));
        Span::new(min - pad, max + pad)
    }

    fn selected(&self) -> Option<&Line> {
        self.selected_line
            .and_then(|id| self.lines.iter().find(|line| line.id == id))
    }
}

#[derive(Clone, Copy)]
struct Viewport {
    x: Span,
    y: Span,
}

fn fraction(point: f32, size: f32) -> f64 {
    f64::from(((point - PLOT_PAD) / (size - 2.0 * PLOT_PAD).max(1.0)).clamp(0.0, 1.0))
}

fn time_text(time: f64) -> String {
    let seconds = format!("{time:.9}");
    format!("{} s", seconds.trim_end_matches('0').trim_end_matches('.'))
}

fn value_text(value: Option<f64>, decimals: usize) -> String {
    value.map_or_else(|| "—".into(), |value| format!("{value:.decimals$}"))
}

fn marker_inks(t: Theme) -> [Color; 2] {
    [color(Accent::Teal.hex(t.light)), t.danger]
}

fn update_hover(hover: &Hover, data: &Data, viewport: Viewport, point: Pointer) {
    if !(0.0..=point.width).contains(&point.x) || !(0.0..=point.height).contains(&point.y) {
        hover.clear();
        return;
    }
    hover.pointer.set(Some(point));
    let time = viewport.x.at(fraction(point.x, point.width));
    let Some(index) = data.nearest(viewport.x, time) else {
        hover.opacity.set(0.0);
        hover.readout.set("");
        return;
    };
    let x = scale_x(viewport.x.fraction(data.times[index]) as f32, point.width);
    let y = scale_x(fraction(point.y, point.height) as f32, point.height);
    hover.vertical.set([x, 0.0]);
    hover.horizontal.set([0.0, y]);
    hover.opacity.set(1.0);
    let reference = data
        .selected()
        .or_else(|| data.visible.first().map(|&i| &data.lines[i]));
    let mut text = time_text(data.times[index]);
    if let Some(line) = reference {
        text.push_str(&format!(
            "  ·  {} {} {}",
            i18n::tr(&line.name),
            value_text(line.value(index), data.decimals),
            data.unit
        ));
    }
    hover.readout.set(text);
}

fn show(state: &mut State, id: Id, tx: &mut Tx) {
    id.edit(state).hover.clear();
    id.edit(state).gesture = None;
    id.edit(state).clear_seek_pair();
    state.diagnostics.charts.expanded = Some(id);
    tx.focus_when_shown(id.element("collapse"), false);
}

pub(super) fn close(state: &mut State, tx: &mut Tx) -> bool {
    let Some(id) = state.diagnostics.charts.expanded.take() else {
        return false;
    };
    id.edit(state).hover.clear();
    id.edit(state).gesture = None;
    id.edit(state).clear_seek_pair();
    tx.focus_when_shown(id.element("expand"), false);
    true
}

pub(super) fn expanded(state: &State, content: El, t: Theme, chrome: f32, id: Id) -> El {
    // Measure the wrapped legend, controls and statistics separately from the plot.
    // The scroll area remains available when even a minimum-height plot cannot fit.
    let plot_height = state.diagnostics.charts.expanded_height();
    let content = content
        .pt(18.0)
        .on_layout(move |s: &mut State, [_, _, _, total]| {
            s.diagnostics.charts.controls_height = (total - plot_height).max(0.0);
        });
    let scroll = crate::workbench::scroll_pane("expanded-chart-scroll", content).on_layout(
        |s: &mut State, [_, _, _, height]| {
            s.diagnostics.charts.viewport_height = height;
        },
    );
    col()
        .key("diagnostic-chart-expanded")
        .pin(Some(0.0), Some(chrome.max(0.0)), Some(0.0), Some(0.0))
        .raise()
        .fill(t.base)
        .padding(10.0)
        .clip_soft(0.0)
        .role("dialog")
        .label(i18n::tr("Expanded chart"))
        .modal_trap()
        .on_key_preview(|state: &mut State, event, tx| event.key == Key::Escape && close(state, tx))
        .child(scroll)
        .child(
            icon_button(
                t,
                id.element("collapse"),
                "Close expanded chart",
                Icon::Close,
                false,
                false,
            )
            .help_keys(["Esc"])
            .fill(t.panel)
            .pin(None, Some(5.0), Some(14.0), None)
            .raise()
            .on_press_tx(|state: &mut State, tx| {
                close(state, tx);
            }),
        )
}

pub(super) fn view(state: &State, t: Theme, spec: Chart, large: bool) -> El {
    view_with_controls(state, t, spec, large, None)
}

pub(super) fn view_with_controls(
    state: &State,
    t: Theme,
    spec: Chart,
    large: bool,
    leading: Option<El>,
) -> El {
    let id = spec.id;
    let title = spec.title;
    let height = if large {
        state.diagnostics.charts.expanded_height()
    } else {
        spec.height
    };
    let fallback = Span::new(f64::from(spec.range.0), f64::from(spec.range.1));
    let marks = spec.marks.clone();
    let interaction = id.state(state);
    let data = Rc::new(Data::new(state, spec, interaction));
    let x = interaction.x.unwrap_or(data.full);
    let viewport = Viewport {
        x,
        y: interaction.y.unwrap_or_else(|| data.auto_y(x, fallback)),
    };
    let focus = paint::trace_focus(&data, viewport);
    let current = state.cursor();
    let markers = interaction.markers;
    let gesture = interaction.gesture;
    let shadowed = !large && state.diagnostics.charts.expanded == Some(id);
    let plot_data = Rc::clone(&data);
    let plot = canvas_with(move |size, _| {
        paint::plot(
            t,
            size,
            paint::Frame {
                data: &plot_data,
                viewport,
                cursor: current,
                markers,
                events: &marks,
                gesture,
                focus,
            },
        )
    })
    .key(if shadowed {
        id.element("inline")
    } else {
        id.key().into()
    })
    .w_full()
    .h(height)
    .min_w(0.0)
    .clip_soft(0.0);
    let plot = if shadowed {
        plot
    } else {
        bind_plot(plot, id, large, &data, viewport)
            .focus_ring(1.0, 0.0, t.cyan)
            .child(crosshair(id, &interaction.hover, t))
    };
    let y_axis = (0..=4).fold(
        col().w(58.0).min_w(58.0).h(height).justify_between(),
        |axis, index| {
            let value = viewport.y.at(1.0 - f64::from(index) / 4.0);
            axis.child(
                label(axis_value(value, viewport.y, data.decimals), MONO, t.quiet).truncate(),
            )
        },
    );
    let ticks = (0..=2).fold(row().grow(1.0).min_w(0.0).px(PLOT_PAD), |row, i| {
        let time = viewport.x.at(f64::from(i) / 2.0);
        let align = [Align::Start, Align::Center, Align::End][i as usize];
        row.child(
            label(time_tick(time, viewport.x), MONO, t.quiet)
                .key(id.element(&format!(
                    "{}tick-{i}",
                    if shadowed { "inline-" } else { "" }
                )))
                .w(0.0)
                .min_w(0.0)
                .grow(1.0)
                .align(align)
                .truncate(),
        )
    });
    let axis_unit = if id == Id::Tracking {
        label(data.unit, MONO, t.muted)
            .key(id.element(if shadowed { "inline-unit" } else { "unit" }))
            .help(i18n::tr(
                "Event ticks show acquisition, reacquisition and loss of lock.",
            ))
            .help_delay(crate::workbench::HELP_DELAY)
            .focusable(true)
            .focus_ring(1.0, 1.0, t.cyan)
    } else {
        el()
    };
    let tracking = id == Id::Tracking;
    let mut body = col()
        .key(id.element(if shadowed {
            "inline-plot-panel"
        } else {
            "plot-panel"
        }))
        .min_w(0.0)
        .w_full()
        .gap(if tracking { 4.0 } else { 5.0 })
        .padding(if tracking { 6.0 } else { 8.0 })
        .radius(8.0)
        .border(1.0, t.grid)
        .fill(t.field)
        .child(controls::toolbar(
            t,
            id,
            interaction,
            viewport,
            leading.unwrap_or_else(|| label(title, crate::workbench::TITLE, t.ink)),
            large,
            shadowed,
        ))
        .child(row().gap(5.0).child(y_axis).child(plot.grow(1.0)))
        .child(row().gap(5.0).child(axis_unit.w(58.0)).child(ticks))
        .child(controls::legend(
            t,
            id,
            &data,
            current,
            interaction,
            shadowed,
            focus,
        ));
    if interaction.markers != [None; 2] {
        body = body.child(controls::measurements(t, id, &data, interaction, shadowed));
    }
    if shadowed { body.inert() } else { body }
}

fn axis_value(value: f64, range: Span, decimals: usize) -> String {
    let digits = ((4.0 / range.width()).log10().ceil().max(0.0) as usize)
        .max(decimals)
        .min(9);
    if value.abs() >= 100_000.0 || range.width() < 1e-8 {
        format!("{value:.2e}")
    } else {
        format!("{value:.digits$}")
    }
}

fn time_tick(time: f64, range: Span) -> String {
    let digits = ((2.0 / range.width()).log10().ceil().max(0.0) as usize).clamp(3, 9);
    let stamp = format!("{time:.digits$}");
    format!("{} s", stamp.trim_end_matches('0').trim_end_matches('.'))
}

fn crosshair(id: Id, hover: &Hover, t: Theme) -> El {
    el().key(id.element("crosshair"))
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .inert()
        .live_opacity(&hover.opacity)
        .child(
            el().pin(Some(0.0), Some(PLOT_PAD), None, Some(PLOT_PAD))
                .w(1.0)
                .fill(t.ink.alpha(0.50))
                .live_offset(&hover.vertical),
        )
        .child(
            el().pin(Some(PLOT_PAD), Some(0.0), Some(PLOT_PAD), None)
                .h(1.0)
                .fill(t.ink.alpha(0.35))
                .live_offset(&hover.horizontal),
        )
        .child(
            // Live text changes without a layout pass. Reserve space before the first hover.
            literal("", MONO, t.ink)
                .key(id.element("hover-readout"))
                .absolute(PLOT_PAD + 4.0, PLOT_PAD + 11.0)
                .w(240.0)
                .truncate()
                .w(272.0)
                .px(5.0)
                .py(2.0)
                .radius(4.0)
                .fill(t.panel)
                .live_text(&hover.readout),
        )
}

fn bind_plot(plot: El, id: Id, large: bool, data: &Rc<Data>, viewport: Viewport) -> El {
    let preview = Rc::clone(data);
    let layout = Rc::clone(data);
    let zoom = Rc::clone(data);
    let drag_data = Rc::clone(data);
    plot.cursor(Cursor::Crosshair)
        .hover_tracks_bounds()
        .focusable(true)
        .label(i18n::tr("Time chart"))
        .description(i18n::tr(
            "Wheel to zoom · Shift-wheel to scroll · Double-click to expand",
        ))
        .on_pointer_move_local(move |state: &mut State, point, tx| {
            update_hover(
                &id.state(state).hover,
                &preview,
                viewport,
                Pointer {
                    x: point.x,
                    y: point.y,
                    width: point.w,
                    height: point.h,
                },
            );
            tx.live_only();
        })
        .on_layout_tx(move |state: &mut State, [_, _, width, height], tx| {
            let hover = &id.state(state).hover;
            hover.size.set([width, height]);
            if let Some(pointer) = hover.pointer.get() {
                update_hover(
                    hover,
                    &layout,
                    viewport,
                    Pointer {
                        width,
                        height,
                        ..pointer
                    },
                );
            }
            tx.live_only();
        })
        .on_hover_change(move |state: &mut State, inside, tx| {
            if !inside {
                id.state(state).hover.clear();
            }
            tx.live_only();
        })
        .on_wheel(move |state: &mut State, event, tx| {
            if event.dy == 0.0 || !event.dy.is_finite() || event.mods.shift || event.touch {
                return false;
            }
            if event.momentum || id.state(state).gesture.is_some() {
                tx.live_only();
                return true;
            }
            let chart = id.edit(state);
            let [width, height] = chart.hover.size.get();
            if width <= 2.0 * PLOT_PAD {
                return false;
            }
            let factor = (f64::from(event.dy) / 180.0).clamp(-1.0, 1.0).exp();
            let x = chart.x.unwrap_or(zoom.full);
            let next = x.zoom(
                zoom.full,
                fraction(event.x, width),
                factor,
                zoom.sample_period,
            );
            chart.x = (next.width() < zoom.full.width()).then_some(next);
            update_hover(
                &chart.hover,
                &zoom,
                Viewport {
                    x: next,
                    ..viewport
                },
                Pointer {
                    x: event.x,
                    y: event.y,
                    width,
                    height,
                },
            );
            tx.instant();
            true
        })
        .on_key(move |state: &mut State, event, tx| {
            if matches!(event.key, Key::Enter) && matches!(id.state(state).tool, Tool::A | Tool::B)
            {
                let cursor = state.cursor();
                let chart = id.edit(state);
                chart.place(chart.tool, cursor);
                true
            } else if event.key == Key::Escape && id.state(state).tool != Tool::Seek && !large {
                id.edit(state).tool = Tool::Seek;
                tx.instant();
                true
            } else {
                false
            }
        })
        .on_drag(move |state: &mut State, drag, tx| {
            drag_plot(state, id, &drag_data, viewport, drag, tx)
        })
        .on_double_press_tx(move |state: &mut State, tx| {
            // Rune dispatches this after the second release, only for a completed click pair
            // on the same node. Switch views after both seek gestures have finished.
            let Some(origin) = id.edit(state).double_seek_origin.take() else {
                return;
            };
            state.set_index(origin.cursor);
            if origin.playing {
                state.play();
                tx.wake_after(std::time::Duration::from_millis(16));
            }
            state.follow = origin.follow;
            if large {
                close(state, tx);
            } else {
                show(state, id, tx);
            }
        })
}

fn playback(state: &State) -> Playback {
    Playback {
        cursor: state.cursor(),
        playing: state.transport.playing,
        follow: state.follow,
    }
}

fn drag_plot(state: &mut State, id: Id, data: &Data, viewport: Viewport, drag: &Drag, tx: &mut Tx) {
    let point = [fraction(drag.x, drag.w), 1.0 - fraction(drag.y, drag.h)];
    if drag.phase == Phase::Down {
        let tool = id.state(state).tool;
        if tool != Tool::Seek {
            id.edit(state).clear_seek_pair();
        }
        let origin = playback(state);
        id.edit(state).gesture = Some(Gesture {
            tool,
            origin,
            start: point,
            end: point,
        });
        id.state(state).hover.clear();
        return;
    }
    let Some(mut gesture) = id.state(state).gesture else {
        return;
    };
    if drag.cancelled() {
        id.edit(state).gesture = None;
        id.edit(state).clear_seek_pair();
        if gesture.tool == Tool::Seek && state.cursor() != gesture.origin.cursor {
            state.select(gesture.origin.cursor);
        }
        return;
    }
    let time = viewport.x.at(point[0]);
    match gesture.tool {
        Tool::Seek => {
            let at = data
                .times
                .partition_point(|&sample| sample <= time)
                .saturating_sub(1);
            if state.cursor() != at || drag.phase == Phase::Up {
                state.select(at);
            }
            if drag.phase == Phase::Up {
                let after = playback(state);
                id.edit(state).record_seek(gesture.origin, after);
            }
        }
        Tool::Box => {
            gesture.end = point;
            id.edit(state).gesture = Some(gesture);
            if drag.phase == Phase::Up && drag.dx.abs() >= 6.0 {
                let chart = id.edit(state);
                let x0 = viewport.x.at(gesture.start[0]);
                if let Some(x) = Span::checked(x0.min(time), x0.max(time))
                    .filter(|x| x.width() >= data.sample_period)
                {
                    chart.x = Some(x);
                    if drag.dy.abs() >= 6.0 {
                        let y0 = viewport.y.at(gesture.start[1]);
                        let y1 = viewport.y.at(point[1]);
                        if let Some(y) = Span::checked(y0.min(y1), y0.max(y1)) {
                            chart.y = Some(y);
                            chart.seed_y(y);
                            chart.invalid_y = false;
                        }
                    }
                    chart.tool = Tool::Seek;
                }
            }
        }
        Tool::A | Tool::B if drag.phase == Phase::Up => {
            if let Some(index) = data.nearest(viewport.x, time) {
                id.edit(state).place(gesture.tool, index);
            }
        }
        _ => {}
    }
    if drag.phase == Phase::Up {
        id.edit(state).gesture = None;
    }
    tx.instant();
}

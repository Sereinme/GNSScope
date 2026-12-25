use super::{
    Data, Viewport,
    interaction::{Gesture, Tool},
    marker_inks,
};
use crate::workbench::diagnostics::widgets::diamond;
use crate::workbench::{PLOT_PAD, SatelliteFocus, Theme, scale_x};
use rune::{Color, Shape};
use std::ops::Range;

fn inside([x, y]: [f64; 2]) -> bool {
    (0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y)
}

/// Clip the segment in data coordinates, before conversion to pixels. A trace outside the
/// manual axis range disappears instead of sticking to the edge of the plot.
fn clip(a: [f64; 2], b: [f64; 2]) -> Option<[[f64; 2]; 2]> {
    if inside(a) && inside(b) {
        return Some([a, b]);
    }
    let mut lo: f64 = 0.0;
    let mut hi: f64 = 1.0;
    for axis in 0..2 {
        let delta = b[axis] - a[axis];
        if !delta.is_finite() {
            return None;
        }
        if delta == 0.0 {
            if !(0.0..=1.0).contains(&a[axis]) {
                return None;
            }
        } else {
            let p = -a[axis] / delta;
            let q = (1.0 - a[axis]) / delta;
            lo = lo.max(p.min(q));
            hi = hi.min(p.max(q));
            if lo > hi {
                return None;
            }
        }
    }
    let at = |f| std::array::from_fn(|axis| a[axis] + f * (b[axis] - a[axis]));
    Some([at(lo), at(hi)])
}

pub(super) struct Frame<'a> {
    pub data: &'a Data,
    pub viewport: Viewport,
    pub cursor: usize,
    pub markers: [Option<usize>; 2],
    pub events: &'a [(usize, Color)],
    pub gesture: Option<Gesture>,
    pub focus: SatelliteFocus,
}

fn position(data: &Data, viewport: Viewport, index: usize, value: f64) -> [f64; 2] {
    [
        viewport.x.fraction(data.times[index]),
        viewport.y.fraction(value),
    ]
}

// Include the adjacent samples so an unbroken segment can enter from an edge.
fn draw_window(indices: &Range<usize>, len: usize) -> Range<usize> {
    indices.start.saturating_sub(1)..(indices.end + 1).min(len)
}

pub(super) fn trace(
    mut shape: Shape,
    points: impl IntoIterator<Item = Option<[f64; 2]>>,
    pixel: impl Fn([f64; 2]) -> [f32; 2],
    width: f32,
    ink: Color,
) -> Shape {
    let mut path = Vec::new();
    let mut last = None;
    let mut connected = false;
    let flush = |shape: Shape, path: &mut Vec<[f32; 2]>| {
        if path.len() > 1 {
            shape.stroke(std::mem::take(path), width, ink)
        } else {
            path.clear();
            shape
        }
    };
    for point in points {
        let segment = last.zip(point).and_then(|(a, b)| clip(a, b));
        if let Some([a, b]) = segment {
            let a = pixel(a);
            if path.last() != Some(&a) {
                shape = flush(shape, &mut path);
                path.push(a);
            }
            path.push(pixel(b));
        } else {
            shape = flush(shape, &mut path);
            if let Some(p) = last.filter(|&p| !connected && inside(p)) {
                let [x, y] = pixel(p);
                shape = shape.fill(diamond(x, y, 2.5), ink);
            }
        }
        connected = segment.is_some();
        last = point;
    }
    shape = flush(shape, &mut path);
    if let Some(p) = last.filter(|&p| !connected && inside(p)) {
        let [x, y] = pixel(p);
        shape = shape.fill(diamond(x, y, 2.5), ink);
    }
    shape
}

pub(super) fn trace_focus(data: &Data, viewport: Viewport) -> SatelliteFocus {
    let prn = data.focused_line.and_then(|i| {
        let line = &data.lines[i];
        let mut previous = None;
        draw_window(&data.between(viewport.x), data.times.len())
            .any(|index| {
                let point = line
                    .value(index)
                    .map(|value| position(data, viewport, index, value));
                let visible = point.is_some_and(inside)
                    || previous
                        .zip(point)
                        .is_some_and(|(a, b)| clip(a, b).is_some());
                previous = point;
                visible
            })
            .then_some(line.id)
    });
    SatelliteFocus(prn)
}

pub(super) fn plot(t: Theme, [width, height]: [f32; 2], frame: Frame<'_>) -> Shape {
    let Frame {
        data,
        viewport,
        cursor,
        markers,
        events,
        gesture,
        focus,
    } = frame;
    if width <= 2.0 * PLOT_PAD || height <= 2.0 * PLOT_PAD {
        return Shape::new();
    }
    let mut shape = super::axis::grid(
        Shape::new(),
        t,
        viewport.x,
        Some(viewport.y),
        [width, 0.0, height],
    );
    let pixel = |[x, y]: [f64; 2]| [scale_x(x as f32, width), scale_x((1.0 - y) as f32, height)];
    let position = |i, value| position(data, viewport, i, value);
    let indices = data.between(viewport.x);
    let draw = draw_window(&indices, data.times.len());
    let draw_order = || {
        let selected = |i: usize| focus.selected(data.lines[i].id);
        data.visible
            .iter()
            .copied()
            .filter(move |&i| !selected(i))
            .chain(data.focused_line.filter(|&i| selected(i)))
    };
    for i in draw_order() {
        let line = &data.lines[i];
        let width = if focus.selected(line.id) {
            2.5
        } else if focus.muted(line.id) {
            0.9
        } else {
            line.width
        };
        let ink = focus.ink(line.id, line.ink, t);
        let points = draw.clone().map(|i| line.value(i).map(|v| position(i, v)));
        shape = trace(shape, points, pixel, width, ink);
    }
    let mark_x = |i: usize| {
        let &time = data.times.get(i)?;
        viewport
            .x
            .contains(time)
            .then(|| pixel([viewport.x.fraction(time), 0.0])[0])
    };
    let event_start = events.partition_point(|(i, _)| *i < indices.start);
    let event_end = events.partition_point(|(i, _)| *i < indices.end);
    for &(i, ink) in &events[event_start..event_end] {
        if let Some(x) = mark_x(i) {
            shape = shape.stroke([[x, PLOT_PAD], [x, PLOT_PAD + 8.0]], 1.6, ink);
        }
    }
    if let Some(x) = mark_x(cursor) {
        shape = shape.stroke(
            [[x, PLOT_PAD], [x, height - PLOT_PAD]],
            1.2,
            t.amber.alpha(0.82),
        );
        for i in draw_order() {
            let line = &data.lines[i];
            if let Some(value) = line.value(cursor).filter(|&v| viewport.y.contains(v)) {
                let point = pixel(position(cursor, value));
                let ink = focus.ink(line.id, line.ink, t);
                shape = focus.cursor_mark(shape, point, line.id, ink, t.panel, 2.8);
            }
        }
    }
    for (marker, ink) in markers.into_iter().zip(marker_inks(t)) {
        if let Some(x) = marker.and_then(mark_x) {
            shape = shape
                .stroke([[x, PLOT_PAD + 7.0], [x, height - PLOT_PAD]], 1.5, ink)
                .fill(
                    [
                        [x - 4.0, PLOT_PAD],
                        [x + 4.0, PLOT_PAD],
                        [x, PLOT_PAD + 8.0],
                    ],
                    ink,
                );
        }
    }
    if let Some(box_drag) = gesture.filter(|gesture| gesture.tool == Tool::Box) {
        let [x0, y0] = pixel(box_drag.start);
        let [x1, y1] = pixel(box_drag.end);
        let rect = [x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()];
        shape = shape.rect(rect, t.cyan.alpha(0.15)).stroke(
            [[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]],
            1.0,
            t.cyan,
        );
    }
    shape
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::State;
    use crate::preferences::Scheme;
    use crate::workbench::diagnostics::chart::{Chart, Id, Line};
    use crate::workbench::diagnostics::data::{Metric, Timebase, metric_history};
    use rune::shape::Op;

    #[test]
    fn clip_keeps_edges_without_flattening_out_of_range_data() {
        assert_eq!(clip([-1., -1.], [2., 2.]), Some([[0., 0.], [1., 1.]]));
        assert_eq!(clip([0., 2.], [1., 2.]), None);
        assert_eq!(clip([-1., 0.5], [0.5, 0.5]), Some([[0., 0.5], [0.5, 0.5]]));
    }

    #[test]
    fn cursor_ring_tracks_the_sample_and_disappears_in_gaps_or_outside_the_axis() {
        use super::super::Span;
        let mut state = State::default();
        state.show_example();
        state.focus_prn = Some(16);
        let t = crate::workbench::theme(state.ui, true);
        let make_data = |state: &State| {
            Data::new(
                &state.analysis(state.active_side()),
                Chart {
                    id: Id::Tracking,
                    title: "C/N₀",
                    unit: "dB-Hz",
                    decimals: 1,
                    height: 174.,
                    range: (20., 60.),
                    selected_line: Some(16),
                    marks: vec![],
                    lines: vec![Line {
                        id: 16,
                        name: "G16".into(),
                        ink: t.cyan,
                        width: 1.5,
                        points: vec![Some([0., 40.]), None, Some([0.2, 50.])],
                    }],
                },
                Id::Tracking.state(&state),
            )
        };
        let marks = |data: &Data, cursor| {
            let viewport = Viewport {
                x: Span::new(0., 0.4),
                y: Span::new(30., 45.),
            };
            plot(
                t,
                [420., 174.],
                Frame {
                    data,
                    viewport,
                    cursor,
                    markers: [None; 2],
                    events: &[],
                    gesture: None,
                    focus: trace_focus(data, viewport),
                },
            )
            .ops
            .into_iter()
            .filter_map(|op| match op {
                Op::Rect { rect, color, .. } => Some((rect, color)),
                _ => None,
            })
            .collect::<Vec<_>>()
        };
        let data = make_data(&state);
        let ring = marks(&data, 0);
        assert_eq!(
            ring.iter().map(|m| m.1).collect::<Vec<_>>(),
            [t.panel, t.cyan, t.panel]
        );
        for ([x, y, w, h], _) in ring {
            assert!((x + w / 2. - PLOT_PAD).abs() < 0.001);
            assert!((y + h / 2. - scale_x(1. / 3., 174.)).abs() < 0.001);
        }
        assert!(marks(&data, 1).is_empty());
        assert!(marks(&data, 2).is_empty());
        Id::Tracking.edit(&mut state).toggle_line(16);
        assert!(marks(&make_data(&state), 0).is_empty());
    }

    #[test]
    fn explicit_tracking_focus_dulls_other_traces_and_draws_the_target_last() {
        let mut state = State::default();
        state.show_example();
        for scheme in [Scheme::Dark, Scheme::Light] {
            state.ui.scheme = scheme;
            let t = crate::workbench::theme(state.ui, true);
            let muted = crate::workbench::satellite_gray(t);
            for metric in Metric::ALL {
                let traces = |state: &State, id, size: [f32; 2]| {
                    let run = state.display_run().unwrap();
                    let lines =
                        metric_history(run, metric, Timebase::of(run, state.shown_settings()))
                            .into_iter()
                            .filter(|(_, values)| values.iter().any(Option::is_some))
                            .map(|(prn, points)| Line {
                                id: prn,
                                name: format!("G{prn:02}"),
                                ink: crate::workbench::satellite_color(prn, t),
                                width: 1.45,
                                points,
                            })
                            .collect();
                    let data = Data::new(
                        &state.analysis(state.active_side()),
                        Chart {
                            id,
                            title: metric.label(),
                            unit: metric.unit(),
                            lines,
                            range: (0., 1.),
                            decimals: metric.decimals(),
                            height: size[1],
                            selected_line: Some(3),
                            marks: vec![],
                        },
                        id.state(state),
                    );
                    let viewport = Viewport {
                        x: data.full,
                        y: data.auto_y(data.full, super::super::Span::new(0., 1.)),
                    };
                    plot(
                        t,
                        size,
                        Frame {
                            data: &data,
                            viewport,
                            cursor: usize::MAX,
                            markers: [None; 2],
                            events: &[],
                            gesture: None,
                            focus: trace_focus(&data, viewport),
                        },
                    )
                    .ops
                    .into_iter()
                    .filter_map(|op| match op {
                        Op::Stroke {
                            points,
                            width,
                            color,
                            ..
                        } if points.len() > 2 => Some((color, width)),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                };
                for size in [[640., 220.], [960., 450.]] {
                    let baseline = traces(&state, Id::Tracking, size);
                    assert!(
                        baseline.len() > 2
                            && baseline
                                .iter()
                                .all(|&(ink, width)| ink != muted && width == 1.45)
                    );
                    for prn in [31, 3] {
                        state.focus_prn = Some(prn);
                        let focused = traces(&state, Id::Tracking, size);
                        let original = crate::workbench::satellite_color(prn, t);
                        let first_target = focused
                            .iter()
                            .position(|&stroke| stroke == (original, 2.5))
                            .unwrap();
                        assert!(first_target > 0);
                        assert!(
                            focused[..first_target]
                                .iter()
                                .all(|&stroke| stroke == (muted, 0.9))
                        );
                        assert!(
                            focused[first_target..]
                                .iter()
                                .all(|&stroke| stroke == (original, 2.5))
                        );
                        assert_eq!(traces(&state, Id::Position, size), baseline);
                    }
                    Id::Tracking.edit(&mut state).toggle_line(3);
                    let hidden = traces(&state, Id::Tracking, size);
                    assert!(
                        !hidden.is_empty()
                            && hidden
                                .iter()
                                .all(|&(ink, width)| ink != muted && width == 1.45)
                    );
                    Id::Tracking.edit(&mut state).toggle_line(3);
                    state.focus_prn = Some(99);
                    assert_eq!(traces(&state, Id::Tracking, size), baseline);
                    state.focus_prn = None;
                    assert_eq!(traces(&state, Id::Tracking, size), baseline);
                }
            }
        }
    }
}

//! ENU trajectory: local east/north plot, first valid fix as origin, equal
//! scale on both axes, nice 1-2-5 grid with unit-labelled axes.

use super::data::{nice_step, tick_text};
use super::{CAPTION, Model, analysis_section, empty, heading, label, signed, tag};
use crate::State;
use rune::{Align, Cursor, El, Phase, Shape, canvas_with, el};
use std::sync::Arc;

const LEFT: f32 = 46.0;
const RIGHT: f32 = 54.0;
const TOP: f32 = 20.0;
const BOTTOM: f32 = 20.0;
const MIN_SPAN: f64 = 6.0;

/// Equal-scale mapping between metres and canvas pixels.
#[derive(Clone, Copy)]
struct View {
    scale: f64,
    east: f64,
    north: f64,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}

impl View {
    fn new(points: &[Option<[f64; 3]>], w: f32, h: f32) -> Self {
        let (mut e0, mut e1, mut n0, mut n1) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for [e, n, _] in points.iter().flatten() {
            e0 = e0.min(*e);
            e1 = e1.max(*e);
            n0 = n0.min(*n);
            n1 = n1.max(*n);
        }
        let (x0, y0, x1, y1) = (
            LEFT,
            TOP,
            (w - RIGHT).max(LEFT + 20.0),
            (h - BOTTOM).max(TOP + 20.0),
        );
        let span_e = (e1 - e0).max(MIN_SPAN) * 1.16;
        let span_n = (n1 - n0).max(MIN_SPAN) * 1.16;
        let scale = f64::from(x1 - x0) / span_e;
        let scale = scale.min(f64::from(y1 - y0) / span_n);
        Self {
            scale,
            east: (e0 + e1) * 0.5,
            north: (n0 + n1) * 0.5,
            x0,
            y0,
            x1,
            y1,
        }
    }

    fn at(&self, e: f64, n: f64) -> [f32; 2] {
        [
            (f64::from(self.x0 + self.x1) * 0.5 + (e - self.east) * self.scale) as f32,
            (f64::from(self.y0 + self.y1) * 0.5 - (n - self.north) * self.scale) as f32,
        ]
    }

    fn east_at(&self, x: f32) -> f64 {
        (f64::from(x) - f64::from(self.x0 + self.x1) * 0.5) / self.scale + self.east
    }

    fn north_at(&self, y: f32) -> f64 {
        -(f64::from(y) - f64::from(self.y0 + self.y1) * 0.5) / self.scale + self.north
    }
}

pub(super) fn view(m: &Model, h: f32) -> El {
    let t = m.t;
    let w = m.enu_width.max(240.0);
    let view = View::new(&m.track.points, w, h);
    let step = nice_step(40.0 / view.scale);
    let km = step >= 1000.0;
    let unit_div = if km { 1000.0 } else { 1.0 };
    let label_step = step / unit_div;
    let have = m.track.points.iter().any(Option::is_some);
    let cursor_fix = m.track.points.get(m.cursor).copied().flatten();
    let held = if cursor_fix.is_none() {
        m.track
            .last_fix_at_or_before(m.cursor)
            .and_then(|k| m.track.points[k].map(|p| (k, p)))
    } else {
        None
    };
    let points = Arc::clone(&m.track);
    let cursor = m.cursor;
    let focus_point = cursor_fix.or(held.map(|(_, p)| p));
    let canvas_points = Arc::clone(&points);
    let chart = canvas_with(move |[cw, ch], _| {
        let canvas_points = &canvas_points.points;
        let v = View::new(canvas_points, cw, ch);
        let mut shape = Shape::new();
        let (e_lo, e_hi) = (v.east_at(v.x0), v.east_at(v.x1));
        let (n_lo, n_hi) = (v.north_at(v.y1), v.north_at(v.y0));
        // Plot frame.
        shape = shape.stroke(
            vec![
                [v.x0, v.y0],
                [v.x1, v.y0],
                [v.x1, v.y1],
                [v.x0, v.y1],
                [v.x0, v.y0],
            ],
            1.0,
            t.border,
        );
        // Give the reference axes more contrast than the distance grid.
        let mut k = (e_lo / step).ceil();
        while k * step <= e_hi {
            let x = v.at(k * step, 0.0)[0];
            let ink = if k == 0.0 {
                t.plot_axis()
            } else {
                t.plot_grid()
            };
            shape = shape.stroke(vec![[x, v.y0], [x, v.y1]], 0.85, ink);
            shape = shape.stroke(vec![[x, v.y1], [x, v.y1 + 4.0]], 1.0, t.quiet);
            k += 1.0;
        }
        let mut k = (n_lo / step).ceil();
        while k * step <= n_hi {
            let y = v.at(0.0, k * step)[1];
            let ink = if k == 0.0 {
                t.plot_axis()
            } else {
                t.plot_grid()
            };
            shape = shape.stroke(vec![[v.x0, y], [v.x1, y]], 0.85, ink);
            shape = shape.stroke(vec![[v.x0 - 4.0, y], [v.x0, y]], 1.0, t.quiet);
            k += 1.0;
        }
        let projected: Vec<Option<[f32; 2]>> = canvas_points
            .iter()
            .map(|p| p.map(|[e, n, _]| v.at(e, n)))
            .collect();
        let cut = (cursor + 1).min(projected.len());
        for (range, ink, width) in [
            (
                cursor.min(projected.len())..projected.len(),
                t.cyan.alpha(0.26),
                1.2,
            ),
            (0..cut, t.cyan, 1.7),
        ] {
            for line in super::data::runs(projected[range].iter().copied()) {
                if line.len() > 1 {
                    shape = shape.stroke(line, width, ink);
                }
            }
        }
        if projected.len() <= 400 {
            for p in projected.iter().flatten() {
                shape = shape.fill(diamond(*p, 1.4), t.cyan.alpha(0.55));
            }
        }
        // Reference (first fix) at the origin.
        let o = v.at(0.0, 0.0);
        shape = shape.stroke(
            vec![
                [o[0] - 4.5, o[1] - 4.5],
                [o[0] + 4.5, o[1] - 4.5],
                [o[0] + 4.5, o[1] + 4.5],
                [o[0] - 4.5, o[1] + 4.5],
                [o[0] - 4.5, o[1] - 4.5],
            ],
            1.2,
            t.quiet,
        );
        // Current position.
        if let Some([e, n, _]) = focus_point {
            let p = v.at(e, n);
            let live = cursor_fix.is_some();
            let ink = if live { t.amber } else { t.quiet };
            shape = shape
                .stroke(vec![[v.x0, p[1]], [v.x1, p[1]]], 1.0, ink.alpha(0.22))
                .stroke(vec![[p[0], v.y0], [p[0], v.y1]], 1.0, ink.alpha(0.22));
            shape = if live {
                shape
                    .fill(ring(p, 5.6), t.field)
                    .fill(ring(p, 4.2), ink)
                    .fill(ring(p, 1.6), t.field)
                    .stroke(ring(p, 8.0), 1.0, ink.alpha(0.5))
            } else {
                shape
                    .fill(ring(p, 3.6), t.panel)
                    .stroke(ring(p, 3.6), 1.4, ink)
            };
        }
        shape
    })
    .size(w, h);
    let drag_points = Arc::clone(&points);
    let chart = if have {
        chart.key("enu-canvas").cursor(Cursor::Crosshair).on_drag(
            move |state: &mut State, drag, _| {
                if drag.cancelled() || !matches!(drag.phase, Phase::Down | Phase::Move) {
                    return;
                }
                let drag_points = &drag_points.points;
                let v = View::new(drag_points, drag.w, drag.h);
                let best = drag_points
                    .iter()
                    .enumerate()
                    .filter_map(|(k, p)| {
                        let [x, y] = v.at(p.as_ref()?[0], p.as_ref()?[1]);
                        Some((k, (x - drag.x).powi(2) + (y - drag.y).powi(2)))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((k, _)) = best.filter(|&(_, d)| d <= 20.0 * 20.0) {
                    state.select(k);
                }
            },
        )
    } else {
        chart.key("enu-canvas")
    };
    let side = m.side;
    let mut frame = el()
        .w_full()
        .h(h)
        .min_w(0.0)
        .fill(t.field)
        .on_layout::<State>(move |state, rect| {
            state.in_pane(side, |s| {
                if (s.overview.enu - rect[2]).abs() > 0.5 {
                    s.overview.enu = rect[2];
                }
            });
        })
        .child(chart);
    // Tick labels (thinned so they never collide).
    let sx = (48.0 / (step * view.scale)).ceil().max(1.0);
    let sy = (22.0 / (step * view.scale)).ceil().max(1.0);
    let (e_lo, e_hi) = (view.east_at(view.x0), view.east_at(view.x1));
    let (n_lo, n_hi) = (view.north_at(view.y1), view.north_at(view.y0));
    let mut k = (e_lo / step).ceil();
    while k * step <= e_hi {
        if (k / sx).fract() == 0.0 {
            frame = frame.child(tag(
                tick_text(k * label_step, label_step),
                t.quiet,
                view.at(k * step, 0.0)[0] - 22.0,
                view.y1 + 6.0,
                44.0,
                Align::Center,
            ));
        }
        k += 1.0;
    }
    let mut k = (n_lo / step).ceil();
    while k * step <= n_hi {
        if (k / sy).fract() == 0.0 {
            frame = frame.child(tag(
                tick_text(k * label_step, label_step),
                t.quiet,
                0.0,
                view.at(0.0, k * step)[1] - 7.0,
                LEFT - 7.0,
                Align::End,
            ));
        }
        k += 1.0;
    }
    let unit = if km { "km" } else { "m" };
    frame = frame
        .child(label(format!("N ({unit})"), CAPTION, t.quiet).absolute(4.0, 2.0))
        .child(tag(
            format!("E ({unit})"),
            t.quiet,
            w - RIGHT + 8.0,
            h - 15.0,
            RIGHT - 10.0,
            Align::Start,
        ))
        .child(tag(
            format!("GRID {} {unit} · 1:1", tick_text(label_step, label_step)),
            t.quiet,
            view.x1 - 148.0,
            view.y0 + 3.0,
            144.0,
            Align::End,
        ));
    if let Some(note) = m.missing() {
        frame = frame.child(empty(note, t));
    } else if !have {
        frame = frame.child(empty("NO PVT FIX IN THIS RUN", t));
    }
    let readout = match (cursor_fix, held) {
        (Some([e, n, u]), _) => format!(
            "E {} N {} U {} m",
            signed(Some(e), 1),
            signed(Some(n), 1),
            signed(Some(u), 1)
        ),
        (None, Some((k, _))) => format!("NO FIX · LAST T+{}", super::clock(m.times[k])),
        _ if m.has_run && m.telemetry => "NO FIX AT CURSOR".into(),
        _ => "REF = FIRST FIX".into(),
    };
    analysis_section("enu-panel")
        .child(heading(t, super::Icon::Route, "ENU trajectory", readout))
        .child(frame)
}

fn diamond(p: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    vec![
        [p[0] - r, p[1]],
        [p[0], p[1] - r],
        [p[0] + r, p[1]],
        [p[0], p[1] + r],
    ]
}

fn ring(p: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
    (0..=28)
        .map(|k| {
            let a = std::f32::consts::TAU * k as f32 / 28.0;
            [p[0] + radius * a.cos(), p[1] + radius * a.sin()]
        })
        .collect()
}

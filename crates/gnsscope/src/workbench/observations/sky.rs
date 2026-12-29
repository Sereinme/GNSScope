//! Sky view: azimuth/elevation polar plot with elevation rings, satellite
//! paths over the run, and click-to-focus markers.

use super::data::runs;
use super::{CAPTION, Model, analysis_section, kv, label, number, tag, toggle_focus, tone};
use super::{
    HEAD, ITEM_GAP, READING_HEIGHT, SECTION_RULE, SKY_LEGEND_GAP, SKY_LEGEND_WIDTH, empty, heading,
    locked,
};
use crate::State;
use crate::workbench::{NAV_DETAIL, satellite_color};
use rune::{Align, Cursor, El, Phase, Shape, canvas_with, col, el, row};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

const MARGIN: f32 = 19.0;
const LABEL_W: f32 = 24.0;
// `tag` uses MONO at 12 pt with a 1.25 line height.
const LABEL_H: f32 = 15.0;

fn clear(placed: &[[f32; 4]], x: f32, y: f32) -> bool {
    placed
        .iter()
        .all(|p| x >= p[2] || x + LABEL_W <= p[0] || y >= p[3] || y + LABEL_H <= p[1])
}

#[derive(Clone, Copy)]
struct Geo {
    size: f32,
}

impl Geo {
    fn center(self) -> f32 {
        self.size * 0.5
    }
    fn radius(self) -> f32 {
        self.size * 0.5 - MARGIN
    }
    fn at(self, azimuth: f64, elevation: f64) -> [f32; 2] {
        let a = azimuth.to_radians() as f32;
        let r = self.radius() * (90.0 - elevation.clamp(0.0, 90.0) as f32) / 90.0;
        [self.center() + r * a.sin(), self.center() - r * a.cos()]
    }
}

/// Past and future az/el runs of one satellite around the cursor.
type Trail = (u8, Vec<Vec<[f32; 2]>>, Vec<Vec<[f32; 2]>>);

#[derive(Clone, Copy)]
struct Mark {
    prn: u8,
    pos: [f32; 2],
    used: bool,
}

fn circle(c: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
    let steps = (radius * 2.0).clamp(24.0, 96.0) as usize;
    (0..=steps)
        .map(|k| {
            let a = TAU * k as f32 / steps as f32;
            [c[0] + radius * a.cos(), c[1] + radius * a.sin()]
        })
        .collect()
}

pub(super) fn view(m: &Model, size: f32) -> El {
    let t = m.t;
    let geo = Geo { size };
    let marks: Vec<Mark> = {
        let mut marks: Vec<_> = m
            .sats
            .iter()
            .filter_map(|sat| {
                let a = locked::angles(sat)?;
                (0.0..=90.0).contains(&a.elevation_deg).then_some(Mark {
                    prn: sat.prn,
                    pos: geo.at(a.azimuth_deg, a.elevation_deg),
                    used: a.used,
                })
            })
            .collect();
        marks.sort_by_key(|mark| mark.prn);
        marks
    };
    // Whole-run az/el path per satellite, split at the cursor.
    let mut by_prn = BTreeMap::new();
    for (index, epoch) in m.epochs.iter().enumerate() {
        for sat in locked::satellites(&epoch.telemetry.satellites) {
            if let Some(a) = locked::angles(sat).filter(|a| (0.0..=90.0).contains(&a.elevation_deg))
            {
                by_prn
                    .entry(sat.prn)
                    .or_insert_with(|| vec![None; m.epochs.len()])[index] =
                    Some(geo.at(a.azimuth_deg, a.elevation_deg));
            }
        }
    }
    let trails: Vec<Trail> = by_prn
        .into_iter()
        .map(|(prn, points)| {
            let cut = (m.cursor + 1).min(points.len());
            (
                prn,
                runs(points[..cut].iter().copied()),
                runs(points[m.cursor.min(points.len())..].iter().copied()),
            )
        })
        .collect();
    let focus = crate::workbench::SatelliteFocus::among(m.focus, marks.iter().map(|mark| mark.prn));
    let trail_focus =
        crate::workbench::SatelliteFocus::among(m.focus, trails.iter().map(|trail| trail.0));
    let canvas_marks = marks.clone();
    let chart = canvas_with(move |_, _| {
        let c = geo.center();
        let r = geo.radius();
        let mut shape = Shape::new();
        // Frame.
        shape = shape.stroke(
            vec![
                [0.5, 0.5],
                [size - 0.5, 0.5],
                [size - 0.5, size - 0.5],
                [0.5, size - 0.5],
                [0.5, 0.5],
            ],
            1.0,
            t.grid,
        );
        // Elevation rings every 15°, labelled 30°/60°.
        for elevation in [75.0f32, 60.0, 45.0, 30.0, 15.0] {
            let ring = r * (90.0 - elevation) / 90.0;
            let major = elevation % 30.0 == 0.0;
            shape = shape.stroke(
                circle([c, c], ring),
                1.0,
                if major { t.grid } else { t.grid.alpha(0.5) },
            );
        }
        shape = shape.stroke(circle([c, c], r), 1.3, t.border);
        // Azimuth spokes and ring ticks.
        for step in 0..36 {
            let degrees = step as f32 * 10.0;
            let a = degrees.to_radians();
            let (s, k) = (a.sin(), a.cos());
            let cardinal = step % 9 == 0;
            let third = step % 3 == 0;
            if third {
                let inner = if cardinal { 0.0 } else { r * 0.04 };
                shape = shape.stroke(
                    vec![[c + inner * s, c - inner * k], [c + r * s, c - r * k]],
                    1.0,
                    if cardinal { t.grid } else { t.grid.alpha(0.45) },
                );
            }
            let tick = if third { 6.0 } else { 3.0 };
            shape = shape.stroke(
                vec![
                    [c + r * s, c - r * k],
                    [c + (r + tick) * s, c - (r + tick) * k],
                ],
                1.0,
                t.quiet.alpha(if third { 0.8 } else { 0.5 }),
            );
        }
        shape = shape
            .stroke(vec![[c - 3.0, c], [c + 3.0, c]], 1.0, t.quiet)
            .stroke(vec![[c, c - 3.0], [c, c + 3.0]], 1.0, t.quiet);
        // Layer the selected path above other paths, then draw the current markers on top.
        for selected_layer in [false, true] {
            for (prn, past, future) in trails
                .iter()
                .filter(|trail| trail_focus.selected(trail.0) == selected_layer)
            {
                let focused = trail_focus.selected(*prn);
                let ink = trail_focus.ink(*prn, satellite_color(*prn, t), t);
                let (past_ink, future_ink, width) = if focused {
                    (ink.alpha(0.90), ink.alpha(0.45), 1.8)
                } else if trail_focus.muted(*prn) {
                    (ink.alpha(0.8), ink.alpha(0.45), 1.0)
                } else {
                    (ink.alpha(0.34), ink.alpha(0.12), 1.0)
                };
                for (runs, ink) in [(future, future_ink), (past, past_ink)] {
                    for line in runs {
                        shape = match line.as_slice() {
                            &[point] => shape.fill(circle(point, 1.5), ink),
                            _ => shape.stroke(line.clone(), width, ink),
                        };
                    }
                }
            }
        }
        for selected_layer in [false, true] {
            for mark in canvas_marks
                .iter()
                .filter(|mark| focus.selected(mark.prn) == selected_layer)
            {
                let focused = focus.selected(mark.prn);
                let ink = focus.ink(mark.prn, satellite_color(mark.prn, t), t);
                let radius = if focused { 5.6 } else { 4.4 };
                if focused {
                    shape = shape.stroke(circle(mark.pos, radius + 3.5), 1.0, ink.alpha(0.75));
                }
                shape = if mark.used {
                    shape.fill(circle(mark.pos, radius), ink)
                } else {
                    shape.fill(circle(mark.pos, radius), t.field).stroke(
                        circle(mark.pos, radius),
                        1.5,
                        ink,
                    )
                };
            }
        }
        shape
    })
    .size(size, size);
    let hit = marks.clone();
    let chart = chart.key("sky-canvas").cursor(Cursor::Pointer).on_drag(
        move |state: &mut State, drag, tx| {
            if drag.phase != Phase::Down || drag.cancelled() {
                return;
            }
            let nearest = hit
                .iter()
                .map(|mark| {
                    let (dx, dy) = (mark.pos[0] - drag.x, mark.pos[1] - drag.y);
                    (dx * dx + dy * dy, mark.prn)
                })
                .filter(|(distance, _)| *distance <= 15.0 * 15.0)
                .min_by(|a, b| {
                    a.0.total_cmp(&b.0)
                        .then_with(|| focus.selected(b.1).cmp(&focus.selected(a.1)))
                });
            match nearest {
                Some((_, prn)) => toggle_focus(state, prn, tx),
                None => state.set_focus_prn(None),
            }
        },
    );
    let mut frame = el().size(size, size).fill(t.field).child(chart);
    let c = geo.center();
    let r = geo.radius();
    let mut placed: Vec<[f32; 4]> = marks
        .iter()
        .map(|mark| {
            let pad = if focus.selected(mark.prn) { 10. } else { 6. };
            let [x, y] = mark.pos;
            [x - pad, y - pad, x + pad, y + pad]
        })
        .collect();
    for (text, x, y, ink) in [
        ("N", c - 8.0, 1.0, t.cyan),
        ("S", c - 8.0, size - LABEL_H - 1., t.quiet),
        ("E", size - 17.0, c - LABEL_H / 2., t.quiet),
        ("W", 3.0, c - LABEL_H / 2., t.quiet),
    ] {
        frame = frame.child(tag(text, ink, x, y, 16.0, Align::Center));
        placed.push([x, y, x + 16., y + LABEL_H]);
    }
    for elevation in [60.0f32, 30.0] {
        // Keep the tick against its ring. If the north spoke is occupied,
        // try the south spoke before omitting a tick under a satellite.
        let radius = r * (90.0 - elevation) / 90.0;
        let Some((x, y)) = [c - radius - LABEL_H, c + radius]
            .into_iter()
            .flat_map(|y| [c + 3., c - 3. - LABEL_W].map(|x| (x, y)))
            .find(|&(x, y)| clear(&placed, x, y))
        else {
            continue;
        };
        placed.push([x, y, x + LABEL_W, y + LABEL_H]);
        frame = frame.child(tag(
            format!("{elevation:.0}°"),
            t.quiet,
            x,
            y,
            LABEL_W,
            Align::Start,
        ));
    }
    // Prefer the outward side, then try either side before sharing space.
    let mut labels: Vec<_> = marks.iter().collect();
    labels.sort_by_key(|mark| !focus.selected(mark.prn));
    for mark in labels {
        let gap = if focus.selected(mark.prn) { 11. } else { 8. };
        let room_right = mark.pos[0] + gap + LABEL_W <= size - 1.0;
        let room_left = mark.pos[0] - gap - LABEL_W >= 1.0;
        let right = if mark.pos[0] >= c {
            room_right || !room_left
        } else {
            !room_left
        };
        let x_at = |right| {
            (if right {
                mark.pos[0] + gap
            } else {
                mark.pos[0] - gap - LABEL_W
            })
            .clamp(1.0, size - LABEL_W - 1.0)
        };
        let y_at =
            |shift: f32| (mark.pos[1] - LABEL_H * 0.5 + shift).clamp(1.0, size - LABEL_H - 1.0);
        let (x, y, right) = [0., -1., 1., -2., 2., -3., 3., -4., 4.]
            .into_iter()
            .flat_map(|shift| [right, !right].map(|side| (x_at(side), y_at(shift * LABEL_H), side)))
            .find(|&(x, y, _)| clear(&placed, x, y))
            .unwrap_or((x_at(right), y_at(0.0), right));
        placed.push([x, y, x + LABEL_W, y + LABEL_H]);
        let prn = mark.prn;
        let ink = focus.prn_text(prn, t.ink, t);
        let tag = tag(
            format!("G{prn:02}"),
            ink,
            x,
            y,
            LABEL_W,
            if right { Align::Start } else { Align::End },
        )
        .key(format!("sky-g{prn:02}"))
        // The canvas switches epochs immediately. Avoid a fading label at a
        // coordinate that no longer has a confirmed satellite underneath it.
        .transition(rune::Transition::none())
        .on_press_tx(move |state: &mut State, tx| toggle_focus(state, prn, tx));
        frame = frame.child(if focus.selected(prn) {
            tag.raise()
        } else {
            tag
        });
    }
    if let Some(note) = m.missing_lock() {
        frame = frame.child(empty(note, t).key("sky-lock-empty"));
    } else if marks.is_empty() {
        let note = if m.sats.is_empty() {
            locked::NO_LOCK_AT_CURSOR
        } else {
            "NO GEOMETRY AT CURSOR"
        };
        frame = frame.child(empty(note, t).key("sky-lock-empty"));
    }
    let used = marks.iter().filter(|mark| mark.used).count();
    let mean_elevation = {
        let values: Vec<f64> = m
            .sats
            .iter()
            .filter_map(|sat| locked::angles(sat).map(|a| a.elevation_deg))
            .filter(|e| (0.0..=90.0).contains(e))
            .collect();
        (!values.is_empty()).then(|| values.iter().sum::<f64>() / values.len() as f64)
    };
    let legend = |ink, filled: bool, text: &str| {
        let swatch = el().size(9.0, 9.0).radius(4.5).border(1.5, ink);
        let swatch = if filled { swatch.fill(ink) } else { swatch };
        row()
            .center_y()
            .gap(4.0)
            .child(swatch)
            .child(label(text, NAV_DETAIL, t.muted))
    };
    // Reserve the same space with and without a selected PRN. Seven readings,
    // two legend lines and the PRN heading must fit even in the smallest plot.
    let fixed = 2. * 16. + READING_HEIGHT + SECTION_RULE;
    let reading = ((size - fixed - 4. * ITEM_GAP) / 7.).clamp(16., READING_HEIGHT);
    let gap = ((size - fixed - 7. * reading) / 4.).clamp(0., ITEM_GAP);
    let line = |name: &str, value: String| kv(name, value, t.ink, t).h(reading);
    let focus_card = match m.focus {
        None => label("Select a PRN to focus", NAV_DETAIL, t.quiet),
        Some(prn) => {
            let sat = m.sat(prn);
            let angles = sat.and_then(locked::angles);
            let weak = m.weak_cn0(prn);
            let (status, status_ink) = if weak.is_some() {
                ("Weak tracking", t.amber)
            } else {
                (
                    sat.map_or("NOT REPORTED", |s| s.channel.label()),
                    sat.map_or(t.quiet, |s| tone(s.channel, t)),
                )
            };
            col()
                .child(
                    row()
                        .h(READING_HEIGHT)
                        .center_y()
                        .justify_between()
                        .child(
                            label(format!("G{prn:02}"), HEAD, satellite_color(prn, t))
                                .key("sky-focus-prn"),
                        )
                        .child(label(status, CAPTION, status_ink).key("sky-focus-status")),
                )
                .child(line(
                    "Azimuth",
                    angles.map_or("—".into(), |a| format!("{:.1}°", a.azimuth_deg)),
                ))
                .child(line(
                    "Elevation",
                    angles.map_or("—".into(), |a| format!("{:.1}°", a.elevation_deg)),
                ))
                .child(
                    row()
                        .h(reading)
                        .center_y()
                        .justify_between()
                        .child(label("C/N₀", super::super::READING_LABEL, t.quiet))
                        .child(
                            super::super::reading(
                                t,
                                weak.map_or_else(
                                    || format!("{} dB-Hz", number(sat.and_then(|s| s.cn0), 1)),
                                    |value| format!("{value:.1}* dB-Hz"),
                                ),
                                if weak.is_some() { t.amber } else { t.ink },
                            )
                            .key("sky-focus-cn0"),
                        ),
                )
                .child(line(
                    "PVT",
                    angles
                        .map_or("—", |a| if a.used { "USED" } else { "NOT USED" })
                        .into(),
                ))
        }
    };
    let side = col()
        .min_w(SKY_LEGEND_WIDTH)
        .grow(1.0)
        .gap(gap)
        .child(
            col()
                .child(line("Visible", marks.len().to_string()))
                .child(line("Used", used.to_string()))
                .child(line(
                    "Mean el.",
                    mean_elevation.map_or("—".into(), |e| format!("{e:.1}°")),
                )),
        )
        .child(
            col()
                .gap(gap)
                .child(legend(t.cyan, true, "Used in PVT"))
                .child(legend(t.cyan, false, "Visible, not used")),
        )
        .child(el().h(SECTION_RULE).w_full().fill(t.grid))
        .child(focus_card);
    analysis_section("sky-plot")
        .child(heading(
            t,
            super::Icon::Sky,
            "Sky view",
            "Az / El · 15° rings",
        ))
        .child(
            row()
                .flex_wrap()
                .gaps(SKY_LEGEND_GAP, 8.0)
                .child(frame)
                .child(side),
        )
}

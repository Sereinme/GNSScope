//! Delay and magnitude at one integration window. Only recorded grid samples
//! form a curve. The loop taps and the optional ideal reference stand alone.
use super::super::widgets::diamond;
use super::CONTROL_GAP;
use crate::telemetry::TrackDiag;
use crate::workbench::{
    AXIS_LABEL, NAV_DETAIL, PLOT_PAD, READING, Theme, UI_DETAIL, activate_button, choice_chip,
    label, literal, scale_x,
};
use crate::workspace::Analysis;
use rune::{Align, Color, El, Shape, canvas_with, col, el, row};

const GUTTER: f32 = 38.;
const TOP: f32 = 21.;

pub(super) fn legend(state: &Analysis<'_>, t: Theme, title: String, measured: bool) -> El {
    let ideal = state.diagnostics.ideal_profile;
    let name = state.ui.language.choose("Ideal", "理想峰");
    let sample = canvas_with(move |_, _| {
        let shape = if measured {
            Shape::new().stroke([[1., 6.], [17., 6.]], 1.6, t.cyan)
        } else {
            Shape::new()
                .fill(diamond(2., 6., 2.), t.amber)
                .fill(diamond(16., 6., 2.), t.amber)
        };
        disk(shape, 9., 6., 2.5, t.cyan)
    })
    .size(18., 12.);
    let dash = canvas_with(move |_, _| {
        let ink = if ideal { t.ink } else { t.muted };
        Shape::new()
            .stroke([[1., 6.], [6., 6.]], 1.3, ink)
            .stroke([[10., 6.], [15., 6.]], 1.3, ink)
    })
    .size(16., 12.);
    let toggle = choice_chip(t, ideal)
        .key("profile-ideal")
        .label(name)
        .child(dash)
        .child(literal(
            name,
            NAV_DETAIL,
            if ideal { t.ink } else { t.muted },
        ));
    row()
        .center_y()
        .justify_between()
        .flex_wrap()
        .gap(CONTROL_GAP)
        .child(
            row()
                .center_y()
                .gap(CONTROL_GAP)
                .child(sample)
                .child(literal(title, UI_DETAIL, t.muted).key("profile-legend")),
        )
        .child(activate_button(toggle, |s, _| {
            s.diagnostics.ideal_profile = !s.diagnostics.ideal_profile
        }))
}

struct Peak {
    radius: f32,
    samples: Vec<(f32, f32)>,
    taps: [(f32, f32); 3],
}

impl Peak {
    fn new(track: &TrackDiag, spacing: f32) -> Self {
        let profile = track.measured();
        let mut samples: Vec<_> = profile
            .into_iter()
            .flat_map(|p| p.grid.delays().zip(&p.iq))
            .map(|(d, [i, q])| (d as f32, i.hypot(*q)))
            .collect();
        let prompt = track.prompt[0].hypot(track.prompt[1]);
        let scale = samples
            .iter()
            .map(|v| v.1)
            .fold(prompt, f32::max)
            .max(track.early)
            .max(track.late)
            .max(f32::MIN_POSITIVE);
        for (_, magnitude) in &mut samples {
            *magnitude /= scale;
        }
        Self {
            radius: profile.map_or(1., |p| p.grid.radius() as f32),
            samples,
            taps: [
                (-spacing, track.early / scale),
                (0., prompt / scale),
                (spacing, track.late / scale),
            ],
        }
    }

    fn paint(&self, t: Theme, [w, h]: [f32; 2], ideal: bool) -> Shape {
        let x = |delay: f32| scale_x(0.5 + delay / (2. * self.radius), w);
        let y = |value| ordinate(value, h);
        let mut shape = Shape::new();
        let n = (self.radius * 2.) as i32;
        for i in -n..=n {
            let a = x(i as f32 * 0.5);
            shape = shape.stroke(
                [[a, y(0.)], [a, y(1.)]],
                1.,
                if i == 0 { t.plot_axis() } else { t.plot_grid() },
            );
        }
        for i in 0..=4 {
            let b = y(i as f32 * 0.25);
            shape = shape.stroke(
                [[x(-self.radius), b], [x(self.radius), b]],
                1.,
                if i == 0 { t.plot_axis() } else { t.plot_grid() },
            );
        }
        for (d, m) in self.taps {
            if d != 0. {
                let a = x(d);
                shape = shape
                    .stroke([[a, y(1.)], [a, y(m)]], 1., t.amber.alpha(0.22))
                    .stroke([[a, y(m)], [a, y(0.)]], 1., t.amber.alpha(0.7));
            }
        }
        if !self.samples.is_empty() {
            let points: Vec<_> = self.samples.iter().map(|&(d, m)| [x(d), y(m)]).collect();
            let mut area = points.clone();
            area.extend([[x(self.radius), y(0.)], [x(-self.radius), y(0.)]]);
            shape = shape
                .fill(area, t.cyan.alpha(if t.light { 0.07 } else { 0.10 }))
                .stroke(points, 1.8, t.cyan);
            for &(d, m) in &self.samples {
                let r = if self.samples.len() > 31 { 1.45 } else { 2. };
                shape = disk(shape, x(d), y(m), r, t.cyan);
            }
        }
        if ideal {
            // Equal dash lengths for both delay ranges and all panel widths.
            let count = ((x(1.) - x(0.)).hypot(y(0.) - y(1.)) / 9.).round().max(1.);
            for i in 0..count as usize {
                let (a, b) = (i as f32 / count, (i as f32 + 0.55) / count);
                for sign in [-1., 1.] {
                    shape = shape.stroke(
                        [[x(sign * a), y(1. - a)], [x(sign * b), y(1. - b)]],
                        1.2,
                        t.muted,
                    );
                }
            }
        }
        // Small loop spacings can place all three taps within ten pixels.
        let radius = ((x(self.taps[2].0) - x(0.)) * 0.45).clamp(1.75, 5.);
        for (d, m) in self.taps {
            let (a, b) = (x(d), y(m));
            if d == 0. {
                let r = radius.min(4.);
                shape = disk(disk(shape, a, b, r + 1.5, t.panel), a, b, r, t.cyan);
            } else {
                shape = shape
                    .fill(diamond(a, b, radius + 1.5), t.panel)
                    .fill(diamond(a, b, radius), t.amber);
            }
        }
        shape
    }
}

fn disk(shape: Shape, x: f32, y: f32, r: f32, ink: Color) -> Shape {
    shape.rounded_rect([x - r, y - r, 2. * r, 2. * r], r, ink)
}

fn ordinate(value: f32, h: f32) -> f32 {
    TOP + (1. - value) * (h - TOP - PLOT_PAD)
}

// Each zero-width anchor follows the same fractional delay as the canvas,
// even when two panes resize independently.
fn anchor(text: El, x: f32) -> El {
    el().size(0., 0.)
        .child(text.absolute(x - 14., 0.).w(28.).align(Align::Center))
}

pub(super) fn plot(t: Theme, track: &TrackDiag, spacing: f32, height: f32, ideal: bool) -> El {
    let peak = Peak::new(track, spacing);
    let n = (peak.radius * 2.) as i32;
    let mut axis = el().w(GUTTER).h(height);
    for value in [0., 0.5, 1.] {
        axis = axis.child(
            literal(format!("{value:.1}"), AXIS_LABEL, t.quiet)
                .w(GUTTER - CONTROL_GAP)
                .align(Align::End)
                .absolute(0., ordinate(value, height) - 7.),
        );
    }
    let mut ticks = row().grow(1.).px(PLOT_PAD).justify_between();
    for i in -n..=n {
        let text = match i.cmp(&0) {
            std::cmp::Ordering::Less => format!("−{}", -i as f32 * 0.5),
            std::cmp::Ordering::Greater => format!("+{}", i as f32 * 0.5),
            std::cmp::Ordering::Equal => "0".to_owned(),
        };
        ticks = ticks.child(anchor(literal(text, AXIS_LABEL, t.muted), 0.));
    }
    let mut names = row().pin(Some(PLOT_PAD), Some(0.), Some(PLOT_PAD), None);
    let mut last = -peak.radius;
    for ((d, _), name) in peak.taps.into_iter().zip(["E", "P", "L"]) {
        if d > last {
            names = names.child(el().w(0.).grow((d - last) * 100.));
        }
        let shift = if d != 0. && spacing < peak.radius * 0.14 {
            d.signum() * 12.
        } else {
            0.
        };
        let text = label(name, READING, if d == 0. { t.cyan } else { t.amber })
            .key(format!("profile-tap-{name}"));
        names = names.child(anchor(text, shift));
        last = d;
    }
    if last < peak.radius {
        names = names.child(el().w(0.).grow((peak.radius - last) * 100.));
    }
    let canvas = canvas_with(move |size, _| peak.paint(t, size, ideal))
        .key("profile-canvas")
        .grow(1.)
        .min_w(0.)
        .h(height)
        .child(names);
    col()
        .key("correlator-plot")
        .w_full()
        .pr(6.)
        .child(row().child(axis).child(canvas))
        .child(
            row()
                .h(15.)
                .child(literal("chip", AXIS_LABEL, t.quiet).w(GUTTER))
                .child(ticks),
        )
}

#[test]
fn only_complete_iq_grids_produce_a_curve_and_the_maximum_can_be_off_prompt() {
    use crate::{config::ProfileGrid, telemetry::Profile};
    use rune::shape::Op;
    use std::sync::Arc;

    let t = crate::workbench::theme(crate::State::default().ui, true);
    let mut track = crate::demo::run().epochs[51].telemetry.tracks[0].clone();
    track.prompt = [6., 8.];
    track.early = 9.;
    track.late = 3.;
    let curves = |peak: &Peak, ideal| {
        peak.paint(t, [264., 158.], ideal)
            .ops
            .into_iter()
            .filter_map(|op| match op {
                Op::Stroke { points, .. } if points.len() > 2 => Some(points),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for grid in [
        ProfileGrid::Standard,
        ProfileGrid::Fine,
        ProfileGrid::Wide,
        ProfileGrid::WideFine,
    ] {
        let len = grid.delays().len();
        let mut iq = vec![[3., 4.]; len];
        iq[len / 2] = track.prompt;
        iq[len / 2 - 1] = [-12., 9.];
        track.profile = Some(Arc::new(Profile {
            grid,
            sides_i: [0.; 2],
            iq,
        }));
        let peak = Peak::new(&track, 0.05);
        assert_eq!(peak.radius, grid.radius() as f32);
        assert_eq!(peak.taps, [(-0.05, 0.6), (0., 10. / 15.), (0.05, 0.2)]);
        let lines = curves(&peak, false);
        assert_eq!(lines, curves(&peak, true));
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].len(), len);
        assert_eq!(lines[0][0], [PLOT_PAD, ordinate(5. / 15., 158.)]);
        assert_eq!(lines[0][len / 2 - 1][1], TOP);
        assert_eq!(lines[0][len / 2], [132., ordinate(10. / 15., 158.)]);
        assert_eq!(lines[0][len - 1][0], 264. - PLOT_PAD);
        Arc::get_mut(track.profile.as_mut().unwrap())
            .unwrap()
            .iq
            .pop();
        assert!(curves(&Peak::new(&track, 1.), true).is_empty());
    }
    track.profile = None;
    assert!(curves(&Peak::new(&track, 0.5), false).is_empty());
}

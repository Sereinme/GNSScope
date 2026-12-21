//! One integer time base for grid lines, ruler notches and labels. Ticks stay
//! locked to recording time when the replay window recenters around the cursor.
use super::*;
use rune::Align;

#[derive(Clone, Copy)]
pub(super) struct Ruler {
    start: usize,
    span: usize,
    major: usize,
    minor: usize,
}

impl Ruler {
    pub(super) fn new(start: usize, span: usize, width: f32) -> Self {
        let span = span.max(1);
        // At 540 pt the plot still fits six two-second divisions for a 12 s run.
        let slots = ((width - 2. * PLOT_PAD) / 82.).floor().max(1.) as usize;
        let target = span.div_ceil(slots);
        let major = [
            1, 2, 5, 10, 20, 50, 100, 200, 500, 1_000, 2_000, 5_000, 10_000, 15_000, 30_000,
            60_000, 120_000, 300_000, 600_000, 900_000, 1_800_000, 3_600_000, 7_200_000,
        ]
        .into_iter()
        .find(|&step| step >= target)
        .unwrap_or(target);
        let minor = [10, 5, 4, 2, 1]
            .into_iter()
            .find(|&parts| {
                major.is_multiple_of(parts)
                    && width * major as f32 / span as f32 >= 8. * parts as f32
            })
            .map_or(major, |parts| major / parts);
        Self {
            start,
            span,
            major,
            minor,
        }
    }

    fn ticks(self, step: usize) -> impl Iterator<Item = (usize, f32)> {
        let first = self.start.div_ceil(step) * step;
        (first..=self.start + self.span)
            .step_by(step)
            .map(move |ms| (ms, (ms - self.start) as f32 / self.span as f32))
    }

    fn label(self, ms: usize) -> String {
        let end = self.start + self.span;
        if end < 1000 {
            return format!("{ms} ms");
        }
        let secs = ms / 1000;
        let (whole, unit) = if end >= 3_600_000 {
            (
                format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60),
                "",
            )
        } else if end >= 60_000 {
            (format!("{:02}:{:02}", secs / 60, secs % 60), "")
        } else {
            (secs.to_string(), " s")
        };
        let decimals = if self.major.is_multiple_of(1000) {
            0
        } else if self.major.is_multiple_of(100) {
            1
        } else if self.major.is_multiple_of(10) {
            2
        } else {
            3
        };
        let fraction = format!(".{:03}", ms % 1000);
        let suffix = if decimals == 0 {
            ""
        } else {
            &fraction[..decimals + 1]
        };
        format!("{whole}{suffix}{unit}")
    }

    pub(super) fn labels(self, t: Theme, width: f32) -> El {
        const LABEL: f32 = 66.;
        let mut strip = el().key("time-ruler").w_full().h(15.).instant_changes();
        if width < LABEL + PLOT_PAD {
            return strip;
        }
        for (ms, f) in self.ticks(self.major) {
            let x = scale_x(f, width);
            let (left, align) = if x < LABEL / 2. {
                (x, Align::Start)
            } else if x > width - LABEL / 2. {
                (x - LABEL, Align::End)
            } else {
                (x - LABEL / 2., Align::Center)
            };
            strip = strip.child(
                literal(self.label(ms), TextStyle::new(10.5, 510.).mono(), t.muted)
                    .key(format!("ruler-{ms}"))
                    .absolute(left.max(0.), 0.)
                    .w(LABEL)
                    .align(align),
            );
        }
        strip
    }

    pub(super) fn draw(self, t: Theme, w: f32, baseline: f32) -> Shape {
        let mut shape = Shape::new().rect([PLOT_PAD, baseline, w - 2. * PLOT_PAD, 1.], t.border);
        for (ms, f) in self.ticks(self.minor) {
            let x = scale_x(f, w);
            let major = ms.is_multiple_of(self.major);
            let midpoint = (ms % self.major) * 2 == self.major;
            let (length, opacity) = if major {
                (9., 0.88)
            } else if midpoint {
                (6., 0.67)
            } else {
                (3., 0.43)
            };
            if major {
                shape = shape.rect([x - 0.5, 9., 1., baseline - 9.], t.grid.alpha(0.75));
            }
            shape = shape.rect([x - 0.5, baseline, 1., length], t.quiet.alpha(opacity));
        }
        shape
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_demo_has_each_second_and_tenths() {
        let ruler = Ruler::new(0, 12_000, 1296.);
        assert_eq!((ruler.major, ruler.minor), (1000, 100));
        assert_eq!(ruler.ticks(ruler.major).count(), 13);
        assert_eq!(ruler.label(0), "0 s");
        assert_eq!(ruler.label(12_000), "12 s");
    }

    #[test]
    fn subsecond_ticks_have_enough_digits_across_minute_rollover() {
        let r = Ruler::new(59_979, 46, 1100.);
        assert_eq!(r.major, 5);
        assert_eq!(r.ticks(r.major).next().unwrap().0, 59_980);
        assert_eq!(r.label(59_995), "00:59.995");
        assert_eq!(r.label(60_000), "01:00.000");
        assert_eq!(Ruler::new(0, 7_200_000, 1000.).label(7_200_000), "2:00:00");
        assert_eq!(Ruler::new(0, 40, 1000.).label(15), "15 ms");
    }

    #[test]
    fn divisions_stay_aligned_and_readable_at_every_zoom() {
        assert_eq!(Ruler::new(0, 12_000, 512.).major, 2_000);
        for width in [488., 512., 685., 900., 1296., 2400.] {
            for duration in [
                1, 3, 40, 999, 1249, 12000, 120000, 180000, 180001, 1_800_000, 7_200_000,
            ] {
                for level in 0..=8 {
                    let (start, span) = window(duration, duration / 3, level);
                    let r = Ruler::new(start, span, width);
                    let ticks = r.ticks(r.major).collect::<Vec<_>>();
                    assert!(!ticks.is_empty());
                    assert!(r.major.is_multiple_of(r.minor));
                    for pair in ticks.windows(2) {
                        let [(a, x), (b, y)] = [pair[0], pair[1]];
                        assert_ne!(r.label(a), r.label(b));
                        assert!(scale_x(y, width) - scale_x(x, width) >= 82. - 0.01);
                    }
                }
            }
        }
    }
}

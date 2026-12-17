//! Plot scales shared by the time charts and the FFT spectrum.
use super::Span;
use crate::workbench::{PLOT_PAD, RELATED_GAP, Theme, literal, scale_x};
use rune::{Align, El, Shape, el, tok::TextStyle};

pub(super) const FONT: TextStyle = TextStyle::new(10.5, 540.0).mono().tracking(0.08);
const LABEL_HEIGHT: f32 = 15.0;
const X_LABEL: f32 = 74.0;

pub(super) struct Ticks {
    span: Span,
    pub major: f64,
}

impl Ticks {
    fn new(span: Span, divisions: f64) -> Self {
        let target = span.width() / divisions;
        let decade = 10_f64.powf(target.log10().floor());
        let major = [1.0, 2.0, 5.0, 10.0]
            .into_iter()
            .map(|factor| factor * decade)
            .find(|&step| step >= target)
            .unwrap_or(target);
        Self { span, major }
    }

    pub fn horizontal(span: Span, width: f32) -> Self {
        Self::new(
            span,
            f64::from(
                ((width - 2.0 * PLOT_PAD) / X_LABEL)
                    .floor()
                    .clamp(2.0, 16.0),
            ),
        )
    }

    pub fn vertical(span: Span, height: f32) -> Self {
        Self::new(
            span,
            f64::from(((height - 2.0 * PLOT_PAD) / 28.0).floor().clamp(2.0, 16.0)),
        )
    }

    pub fn enclosing(span: Span) -> Span {
        let step = Self::new(span, 4.0).major;
        Span::checked(
            (span.low / step).floor() * step,
            (span.high / step).ceil() * step,
        )
        .unwrap_or(span)
    }

    fn values(&self, subdivisions: u32) -> impl Iterator<Item = (f64, bool)> + '_ {
        let step = self.major / f64::from(subdivisions);
        let first = (self.span.low / step).ceil();
        (0..=80)
            .map(move |i| (first + f64::from(i), subdivisions))
            .take_while(move |(index, _)| index.is_finite() && index * step <= self.span.high)
            .map(move |(index, parts)| (index * step, index.rem_euclid(f64::from(parts)) == 0.0))
    }
}

pub(super) fn number(value: f64, step: f64) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    let decimals = (-step.log10()).ceil().clamp(0.0, 12.0) as usize;
    if value != 0.0 && (value.abs() >= 1e7 || (value.abs() < 1e-4 && step < 1e-8)) {
        return format!("{value:.3e}");
    }
    let text = format!("{value:.decimals$}");
    if decimals == 0 {
        text
    } else {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

pub(super) fn x_labels(
    t: Theme,
    span: Span,
    width: f32,
    mut key: impl FnMut(usize) -> String,
    text: impl Fn(f64, f64) -> String,
) -> El {
    let mut strip = el().grow(1.0).min_w(0.0).h(LABEL_HEIGHT).clip_soft(0.0);
    for (index, label) in horizontal_labels(span, width, text).into_iter().enumerate() {
        strip = strip.child(
            literal(label.text, FONT, t.muted)
                .key(key(index))
                .absolute(label.left, 0.0)
                .w(label.width)
                .align(Align::Center)
                .truncate(),
        );
    }
    strip
}

struct HorizontalLabel {
    text: String,
    left: f32,
    width: f32,
}

fn horizontal_labels(
    span: Span,
    width: f32,
    text: impl Fn(f64, f64) -> String,
) -> Vec<HorizontalLabel> {
    if !width.is_finite() || width <= 2.0 * PLOT_PAD {
        return Vec::new();
    }
    let place = |value, step| {
        let text = text(value, step);
        // Reserve the ink width, independently of the target gap between grid ticks.
        let label_width = text.chars().count() as f32 * 6.6 + 2.0;
        (label_width <= width).then(|| {
            let x = scale_x(span.fraction(value) as f32, width);
            HorizontalLabel {
                text,
                left: (x - label_width / 2.0).clamp(0.0, width - label_width),
                width: label_width,
            }
        })
    };
    let fits = |labels: &[HorizontalLabel]| {
        labels
            .windows(2)
            .all(|pair| pair[0].left + pair[0].width + RELATED_GAP <= pair[1].left)
    };
    let ticks = Ticks::horizontal(span, width);
    // Thin the entire tick sequence together. Clamping the first or last label to
    // the viewport edge must not leave an isolated gap in an otherwise regular ruler.
    for stride in [1, 2, 5, 10] {
        let step = ticks.major * f64::from(stride);
        let labels = Ticks { span, major: step }
            .values(1)
            .map(|(value, _)| place(value, step))
            .collect::<Option<Vec<_>>>();
        if let Some(labels) = labels.filter(|labels| !labels.is_empty() && fits(labels)) {
            return labels;
        }
    }
    let mut labels: Vec<_> = [span.low, span.high]
        .into_iter()
        .filter_map(|value| place(value, ticks.major / 100.0))
        .collect();
    if !fits(&labels) {
        labels.truncate(1);
    }
    labels
}

pub(super) fn y_labels(
    t: Theme,
    span: Span,
    width: f32,
    height: f32,
    endpoints: Option<[String; 2]>,
) -> El {
    let ticks = Ticks::vertical(span, height);
    let limit = (height - LABEL_HEIGHT).max(0.0);
    let mut axis = el().w(width).min_w(width).h(height);
    for (value, key) in [span.high, span.low]
        .into_iter()
        .zip(endpoints.unwrap_or_default())
    {
        let y = scale_x((1.0 - span.fraction(value)) as f32, height);
        let text = literal(number(value, ticks.major), FONT, t.muted)
            .absolute(0.0, (y - LABEL_HEIGHT * 0.5).clamp(0.0, limit))
            .h(LABEL_HEIGHT)
            .w(width)
            .align(Align::End)
            .truncate();
        axis = axis.child(if key.is_empty() { text } else { text.key(key) });
    }
    for (value, _) in ticks.values(1) {
        let y = scale_x((1.0 - span.fraction(value)) as f32, height);
        if y >= LABEL_HEIGHT * 1.5 && y <= height - LABEL_HEIGHT * 1.5 {
            axis = axis.child(
                literal(number(value, ticks.major), FONT, t.muted)
                    .absolute(0.0, y - LABEL_HEIGHT * 0.5)
                    .h(LABEL_HEIGHT)
                    .w(width)
                    .align(Align::End)
                    .truncate(),
            );
        }
    }
    axis
}

pub(super) fn grid(mut shape: Shape, t: Theme, x: Span, y: Option<Span>, rect: [f32; 3]) -> Shape {
    let [width, top, height] = rect;
    if width <= PLOT_PAD * 2.0 || height <= PLOT_PAD * 2.0 {
        return shape;
    }
    let bottom = top + height - PLOT_PAD;
    for (value, major) in Ticks::horizontal(x, width).values(2) {
        let px = scale_x(x.fraction(value) as f32, width);
        shape = shape.stroke(
            [[px, top + PLOT_PAD], [px, bottom]],
            1.0,
            if major { t.border } else { t.grid.alpha(0.55) },
        );
    }
    if let Some(y) = y {
        for (value, major) in Ticks::vertical(y, height).values(2) {
            let py = top + scale_x((1.0 - y.fraction(value)) as f32, height);
            shape = shape.stroke(
                [[PLOT_PAD, py], [width - PLOT_PAD, py]],
                1.0,
                if major { t.border } else { t.grid.alpha(0.55) },
            );
        }
    }
    shape
        .stroke(
            [[PLOT_PAD, top + PLOT_PAD], [PLOT_PAD, bottom]],
            1.0,
            t.border,
        )
        .stroke(
            [[PLOT_PAD, bottom], [width - PLOT_PAD, bottom]],
            1.0,
            t.border,
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_grid_stays_stable_off_origin_and_after_zoom() {
        let wide = Ticks::horizontal(Span::new(-1.3, 3.2), 400.0);
        assert_eq!(wide.major, 1.0);
        assert_eq!(
            wide.values(1).map(|(v, _)| v).collect::<Vec<_>>(),
            [-1., 0., 1., 2., 3.]
        );
        let zoom = Ticks::horizontal(Span::new(54.685, 54.835), 400.0);
        assert_eq!(zoom.major, 0.05);
        assert_eq!(
            zoom.values(1)
                .map(|(v, _)| number(v, zoom.major))
                .collect::<Vec<_>>(),
            ["54.7", "54.75", "54.8"]
        );
    }

    #[test]
    fn clamping_the_first_label_keeps_all_ten_second_ticks() {
        let labels = horizontal_labels(Span::new(0.0, 110.0), 830.0, |value, step| {
            format!("{} s", number(value, step))
        });
        assert_eq!(
            labels
                .iter()
                .map(|label| label.text.as_str())
                .collect::<Vec<_>>(),
            [
                "0 s", "10 s", "20 s", "30 s", "40 s", "50 s", "60 s", "70 s", "80 s", "90 s",
                "100 s", "110 s"
            ]
        );
        assert!(
            labels
                .windows(2)
                .all(|pair| pair[0].left + pair[0].width + RELATED_GAP <= pair[1].left)
        );
    }
}

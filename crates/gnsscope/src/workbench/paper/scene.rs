use super::*;
pub(super) type Ink = [u8; 3];
pub(super) type Pt = [f32; 2];
pub(super) const DASH: [&[f32]; 8] = [
    &[],
    &[7., 3.],
    &[2., 3.],
    &[9., 3., 2., 3.],
    &[12., 4.],
    &[5., 2., 1., 2.],
    &[1., 2.],
    &[11., 3., 4., 3.],
];
const COLORS: [Ink; 8] = [
    [0, 91, 161],
    [204, 75, 15],
    [0, 126, 98],
    [133, 72, 161],
    [172, 113, 0],
    [9, 121, 148],
    [173, 41, 92],
    [66, 76, 98],
];
const TEXT: Ink = [31, 43, 56];
const GRID: Ink = [215, 222, 230];
pub(super) enum Op {
    Rect([f32; 4], Ink),
    Path(Vec<Pt>, Ink, f32, usize),
    Text(Pt, String, f32),
}
pub(super) struct Scene {
    pub text_ink: Ink,
    pub w: f32,
    pub h: f32,
    pub size: [u32; 2],
    pub ops: Vec<Op>,
}
impl Scene {
    fn text(&mut self, x: f32, y: f32, s: impl Into<String>, size: f32) {
        self.ops.push(Op::Text([x, y], s.into(), size))
    }
    fn line(&mut self, a: Pt, b: Pt, color: Ink) {
        self.ops.push(Op::Path(vec![a, b], color, 0.75, 0))
    }
}
pub(in crate::workbench) fn thermal(db: f64, [low, high]: Range) -> Ink {
    const STOPS: [Ink; 6] = [
        [15, 18, 48],
        [57, 56, 128],
        [25, 115, 157],
        [29, 175, 156],
        [157, 213, 102],
        [255, 233, 95],
    ];
    let p = ((db - low) / (high - low)).clamp(0., 1.) * 5.;
    let i = (p as usize).min(4);
    let f = p - i as f64;
    std::array::from_fn(|k| {
        (f64::from(STOPS[i][k]) * (1. - f) + f64::from(STOPS[i + 1][k]) * f).round() as u8
    })
}
fn limits(values: impl Iterator<Item = f64>, manual: Option<Range>, pad: f64) -> Range {
    if let Some(r) = manual {
        return r;
    }
    let [lo, hi] = values.fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], n| {
        [a.min(n), b.max(n)]
    });
    let extra = if lo == hi { 0.5 } else { (hi - lo) * pad };
    [lo - extra, hi + extra]
}
fn ticks(value: f64, step: f64) -> String {
    if value == 0. {
        return "0".into();
    }
    let digits = (1. - step.abs().log10().floor()).clamp(0., 10.) as usize;
    if value.abs() >= 1e7 || step < 1e-6 {
        format!("{value:.4e}")
    } else {
        let text = format!("{value:.digits$}");
        if digits == 0 {
            text
        } else {
            text.trim_end_matches('0').trim_end_matches('.').into()
        }
    }
}
// Plot labels only. Keep the data, selection and pixel transforms in native units.
pub(super) fn axis(unit: &str, [lo, hi]: Range) -> (String, Vec<(f32, String)>) {
    let span = hi - lo;
    let frequency = unit == "Frequency (Hz)";
    let (unit, divisor) = match (frequency, span) {
        (true, s) if s >= 1e6 => ("Frequency (MHz)", 1e6),
        (true, s) if s >= 1e3 => ("Frequency (kHz)", 1e3),
        _ => (unit, 1.),
    };
    // Use local differences even for spans smaller than a few ULPs of the origin.
    let offset = if lo.abs() > span * 1000. { lo } else { 0. };
    let title = if offset == 0. {
        unit.to_owned()
    } else {
        format!("{unit}   (offset {:+})", offset / divisor)
    };
    let start = (lo - offset) / divisor;
    let width = span / divisor;
    let marks = if frequency {
        let target = width / 6.;
        let decade = 10f64.powf(target.log10().floor());
        let step = [1., 2., 2.5, 5., 10.]
            .into_iter()
            .map(|m| m * decade)
            .find(|&d| d >= target)
            .unwrap_or(target);
        let first = (start / step - 1e-10).ceil();
        (0..=7)
            .filter_map(|i| {
                let value = (first + f64::from(i)) * step;
                let pos = (value - start) / width;
                (-1e-9..=1. + 1e-9)
                    .contains(&pos)
                    .then(|| (pos.clamp(0., 1.) as f32, ticks(value, step)))
            })
            .collect()
    } else {
        (0..=5)
            .map(|i| {
                let pos = f64::from(i) / 5.;
                (pos as f32, ticks(start + pos * width, width / 5.))
            })
            .collect()
    };
    (title, marks)
}

// Darken the bright end for printing on paper. The scale bar uses the same ramp.
fn print_ink(db: f64, limits: Range, monochrome: bool) -> Ink {
    if monochrome {
        return [(238. - 210. * scale(limits, db).clamp(0., 1.)) as u8; 3];
    }
    let [r, g, b] = thermal(db, limits);
    [r.saturating_sub(r / 7), g.saturating_sub(g / 4), b]
}
fn scale([a, b]: Range, n: f64) -> f64 {
    (n - a) / (b - a)
}
fn path(ops: &mut Vec<Op>, pts: &mut Vec<Pt>, color: Ink, width: f32, i: usize) {
    match pts.as_slice() {
        [] => (),
        [[x, y]] => ops.push(Op::Rect([x - 1.7, y - 1.7, 3.4, 3.4], color)),
        _ => ops.push(Op::Path(std::mem::take(pts), color, width, i)),
    }
    pts.clear();
}
// Clip in data space before conversion to f32. Never connect across a missing row.
fn clip(a: [f64; 2], b: [f64; 2]) -> Option<[[f64; 2]; 2]> {
    let (mut lo, mut hi) = (0_f64, 1_f64);
    for i in 0..2 {
        let d = b[i] - a[i];
        if d == 0. {
            if !(0.0..=1.).contains(&a[i]) {
                return None;
            }
            continue;
        }
        let p = -a[i] / d;
        let q = (1. - a[i]) / d;
        lo = lo.max(p.min(q));
        hi = hi.min(p.max(q));
    }
    (lo <= hi).then(|| [lo, hi].map(|u| std::array::from_fn(|i| a[i] + u * (b[i] - a[i]))))
}
pub(super) fn layout(doc: &Document, o: Options) -> io::Result<Scene> {
    let color = |i: usize| {
        if o.style.monochrome {
            [32; 3]
        } else {
            COLORS[i]
        }
    };
    let stroke: f32 = if o.style.bold { 2.6 } else { 1.7 };
    let curves: Vec<_> = doc.curves.iter().filter(|c| !c.raw_only).collect();
    let points = || {
        curves
            .iter()
            .flat_map(|c| &c.rows)
            .filter(|d| doc.heat.is_none() || d.power.is_some())
            .filter_map(|d| d.x.zip(d.y))
    };
    if points().next().is_none() {
        return Err(io::Error::other("No measured points"));
    }
    let [mut x0, mut x1] = limits(points().map(|p| p.0), o.x, 0.);
    let [mut y0, mut y1] = limits(points().map(|p| p.1), o.y, 0.055);
    let w = 720.;
    let h = w * o.height as f32 / o.width as f32;
    let mut s = Scene {
        text_ink: if o.style.monochrome { [40; 3] } else { TEXT },
        w,
        h,
        size: [o.width, o.height],
        ops: vec![Op::Rect([0., 0., w, h], [255; 3])],
    };
    let mut title = doc.title.clone();
    if doc.runs.len() == 1
        && let Some(id) = doc.runs[0].id
    {
        title.push_str(&format!("   /   #{id}"));
    }
    if doc.runs.len() == 1 && doc.runs[0].provenance() != "file_unverified" {
        title.push_str("   /   Synthetic data");
    }
    let title_size = (650. / (0.58 * title.len() as f32)).min(17.);
    s.text(24., 27., title, title_size);
    let cols = if curves.len() <= 2 { 2 } else { 3 };
    if doc.heat.is_some() {
        s.text(
            24.,
            49.,
            "Discrete FFT snapshots only. Blank gaps indicate no observations.",
            11.,
        );
    }
    for (i, c) in curves.iter().enumerate().filter(|_| doc.heat.is_none()) {
        let x = 24. + (i % cols) as f32 * (w - 44.) / cols as f32;
        let y = 49. + (i / cols) as f32 * 18.;
        s.ops.push(Op::Path(
            vec![[x, y - 4.], [x + 25., y - 4.]],
            color(i),
            stroke.max(2.),
            i,
        ));
        let mut label = c.label.clone();
        if doc.runs.len() > 1 && doc.runs[c.run].provenance() != "file_unverified" {
            label.push_str(" [sim]")
        }
        let font_size = ((w - 44.) / cols as f32 - 35.) / (label.len() as f32 * 0.58);
        s.text(x + 32., y, label, font_size.min(11.));
    }
    let left = 94.;
    let top = 80. + (curves.len().saturating_sub(1) / cols) as f32 * 18.;
    let width = w - left - if doc.heat.is_some() { 112. } else { 52. };
    let height = h - top - 61.;
    if doc.equal {
        let ratio = f64::from(width / height);
        let dy = (y1 - y0).max((x1 - x0) / ratio);
        let dx = dy * ratio;
        let cx = (x0 + x1) * 0.5;
        let cy = (y0 + y1) * 0.5;
        x0 = cx - dx * 0.5;
        x1 = cx + dx * 0.5;
        y0 = cy - dy * 0.5;
        y1 = cy + dy * 0.5;
    }
    let (xlabel, xticks) = axis(doc.x, [x0, x1]);
    let (ylabel, yticks) = axis(doc.y, [y0, y1]);
    if doc.heat.is_some() {
        s.ops
            .push(Op::Rect([left, top, width, height], [241, 245, 249]));
    }
    s.text(left, top - 8., ylabel, 12.);
    s.text(left, h - 13., xlabel, 12.);
    for (t, xv) in xticks {
        let x = left + t * width;
        if o.style.hide_grid {
            s.line([x, top + height], [x, top + height + 4.], TEXT);
        } else {
            s.line([x, top], [x, top + height], GRID);
        }
        s.text(x - xv.len() as f32 * 3., top + height + 19., xv, 11.);
    }
    for (t, yv) in yticks {
        let y = top + (1. - t) * height;
        if doc.heat.is_some() || o.style.hide_grid {
            s.line([left - 4., y], [left, y], TEXT);
        } else {
            s.line([left, y], [left + width, y], GRID);
        }
        s.text(left - 11. - yv.len() as f32 * 6.2, y + 4., yv, 11.);
    }
    let pixel = |[x, y]: [f64; 2]| [left + width * x as f32, top + height * (1. - y as f32)];
    if let Some(heat) = &doc.heat {
        let bar = left + width + 18.;
        s.text(bar, top - 8., "dBFS", 11.);
        for i in 0..100 {
            let db = heat.limits[1] - (heat.limits[1] - heat.limits[0]) * i as f64 / 100.;
            s.ops.push(Op::Rect(
                [
                    bar,
                    top + height * i as f32 / 100.,
                    12.,
                    height / 100. + 0.2,
                ],
                print_ink(db, heat.limits, o.style.monochrome),
            ));
        }
        for i in 0..=4 {
            let db = heat.limits[1] - (heat.limits[1] - heat.limits[0]) * i as f64 / 4.;
            s.text(
                bar + 18.,
                top + 4. + height * i as f32 / 4.,
                format!("{db:.0}"),
                11.,
            )
        }
        // Marker height is a display size, never an estimate of FFT duration.
        // Include missing snapshots in the spacing constraints to keep gaps open.
        let rows: Vec<_> = curves[0]
            .rows
            .chunk_by(|a, b| a.stamp.sample == b.stamp.sample)
            .collect();
        for (i, row) in rows.iter().enumerate() {
            let Some(time) = row[0].y else { continue };
            let spacing = [i.checked_sub(1), Some(i + 1)]
                .into_iter()
                .flatten()
                .filter_map(|j| rows.get(j)?.first()?.y)
                .map(|t| (t - time).abs())
                .filter(|d| *d > 0.)
                .fold(f64::INFINITY, f64::min);
            let per_point = (y1 - y0) / f64::from(height);
            let marker = (spacing * 0.62).min(heat.height.clamp(2. * per_point, 2.6 * per_point));
            for d in *row {
                let (Some(x), Some(y), Some(z)) = (d.x, d.y, d.power) else {
                    continue;
                };
                let xx = |v| scale([x0, x1], v).clamp(0., 1.);
                let yy = |v| scale([y0, y1], v).clamp(0., 1.);
                let [a, b] = pixel([xx(x - heat.step * 0.5), yy(y + marker * 0.5)]);
                let [c, f] = pixel([xx(x + heat.step * 0.5), yy(y - marker * 0.5)]);
                if c > a && f > b {
                    s.ops.push(Op::Rect(
                        [a, b, c - a, f - b],
                        print_ink(z, heat.limits, o.style.monochrome),
                    ))
                }
            }
        }
    } else {
        for (i, curve) in curves.iter().enumerate() {
            let mut pts = Vec::new();
            let mut prev = None;
            for d in &curve.rows {
                if d.between_fixes {
                    continue;
                }
                let next =
                    d.x.zip(d.y)
                        .map(|(x, y)| [scale([x0, x1], x), scale([y0, y1], y)]);
                if d.split || next.is_none() {
                    path(&mut s.ops, &mut pts, color(i), stroke, i);
                    prev = None
                }
                if let Some(b) = next {
                    if let Some(a) = prev {
                        if let Some([start, end]) = clip(a, b) {
                            let start = pixel(start);
                            if pts.last() != Some(&start) {
                                path(&mut s.ops, &mut pts, color(i), stroke, i);
                                pts.push(start)
                            }
                            let end = pixel(end);
                            if pts.last() != Some(&end) {
                                pts.push(end)
                            }
                        } else {
                            path(&mut s.ops, &mut pts, color(i), stroke, i)
                        }
                    } else if b.iter().all(|n| (0.0..=1.).contains(n)) {
                        pts.push(pixel(b))
                    }
                }
                prev = next;
            }
            path(&mut s.ops, &mut pts, color(i), stroke, i);
        }
    }
    s.line([left, top], [left, top + height], TEXT);
    s.line([left, top + height], [left + width, top + height], TEXT);
    if o.style.monochrome {
        for op in &mut s.ops {
            match op {
                Op::Path(_, ink, ..) | Op::Rect(_, ink) => *ink = [ink[1]; 3],
                Op::Text(..) => (),
            }
        }
    }
    Ok(s)
}

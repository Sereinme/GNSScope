use super::explorer::{Camera, Mode, matches_grid};
use super::matrix::{FLOOR_DB, Scan, Span, level, relative, tiles};
use super::{PLOT_RADIUS, surface};
use crate::telemetry::AcqGrid;
use crate::workbench::{AXIS_LABEL, BODY, GROUP_GAP, ITEM_GAP, MONO, RELATED_GAP, Theme, label};
use crate::{State, i18n};
use rune::{
    Color, Cursor, Drag, El, Key, LineCap, Phase, Shape, Tx, canvas, canvas_with, col, el, row,
};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Weak};

const HEAT_HINT: &str = "Hover to inspect · Click to pin · Drag to pan · Wheel or pinch to zoom";
const SURFACE_HINT: &str = "Drag to rotate · Use the slices to move the cursor";
const SLICE_HINT: &str = "Hover to inspect · Click or drag to pin";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Plot {
    Heat,
    Surface,
    Code,
    Doppler,
}

impl Plot {
    fn key(self) -> &'static str {
        match self {
            Self::Heat => "acquisition-heatmap",
            Self::Surface => "acquisition-surface",
            Self::Code => "acquisition-code-slice",
            Self::Doppler => "acquisition-doppler-slice",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Heat => "PCPS correlation heatmap",
            Self::Surface => "PCPS correlation surface",
            Self::Code => "Code phase slice",
            Self::Doppler => "Doppler slice",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Self::Heat => HEAT_HINT,
            Self::Surface => SURFACE_HINT,
            _ => SLICE_HINT,
        }
    }

    fn slice_axis(self) -> Option<usize> {
        match self {
            Self::Code => Some(1),
            Self::Doppler => Some(0),
            _ => None,
        }
    }

    fn cell(self, scan: &Scan, camera: Camera, xy: [f64; 2]) -> [usize; 2] {
        let [x, y] = xy;
        let mut cell = camera.fixed;
        if let Some(axis) = self.slice_axis() {
            cell[axis] = scan.axes[axis].bin(camera.spans[axis].at(x));
        } else {
            cell = [
                scan.axes[0].bin(camera.spans[0].at(1.0 - y)),
                scan.axes[1].bin(camera.spans[1].at(x)),
            ];
        }
        cell
    }
}

#[derive(Clone)]
pub(super) struct Chart {
    pub t: Theme,
    pub side: crate::workspace::Side,
    pub scan: Rc<Scan>,
    pub camera: Camera,
    pub db: bool,
}

pub(super) struct HeatTiles {
    grid: Weak<AcqGrid>,
    spans: [Span; 2],
    db: bool,
    shape: Rc<Shape>,
}

pub(super) fn view(
    chart: Chart,
    cache: &RefCell<Option<HeatTiles>>,
    mode: Mode,
    stacked: bool,
    language: crate::preferences::Language,
) -> El {
    let Chart {
        t,
        camera,
        db,
        scan,
        ..
    } = &chart;
    let t = *t;
    let wide = t.content_width >= 850.0;
    let panel_width = super::explorer::panel_width(t);
    let height = match (wide, mode, stacked) {
        (true, Mode::Surface, _) => 400.0,
        (true, _, _) => 378.0,
        (false, _, true) => 142.0,
        _ => 245.0,
    };
    let main = if mode == Mode::Surface {
        let scan = Rc::clone(scan);
        let bins = scan.bins(camera.spans);
        let rotation = camera.rotation;
        let cursor = camera.point();
        let db = *db;
        let surface = canvas_with(move |size, _| {
            surface::draw(&scan.grid, size, bins.clone(), cursor, rotation, db, t)
        });
        col()
            .gap(ITEM_GAP)
            .child(attach(
                surface.w_full().clip_rounded(PLOT_RADIUS),
                Plot::Surface,
                &chart,
                height,
            ))
            .child(surface_axes(
                &chart,
                if wide {
                    panel_width * 0.59
                } else {
                    panel_width
                },
            ))
    } else {
        heatmap(&chart, cache, height)
    };
    let slice_height = if wide {
        145.0
    } else if stacked {
        85.0
    } else {
        92.0
    };
    let slices = if wide || stacked { col() } else { row() }
        .key("acquisition-slices")
        .gap(GROUP_GAP)
        .min_w(0.0)
        .child(slice(&chart, Plot::Code, slice_height))
        .child(slice(&chart, Plot::Doppler, slice_height));
    let info = readout(&chart, panel_width, language);
    if wide {
        col().gap(RELATED_GAP).child(info).child(
            row()
                .key("acquisition-chart-layout")
                .gap(GROUP_GAP)
                .items_start()
                .child(main.w_frac(0.59).min_w(0.0))
                .child(slices.grow(1.0)),
        )
    } else {
        col()
            .gap(GROUP_GAP)
            .child(col().gap(RELATED_GAP).child(main).child(info))
            .child(slices)
    }
}

fn surface_axes(chart: &Chart, width: f32) -> El {
    let Chart {
        t,
        scan,
        camera,
        db,
        ..
    } = chart;
    let bins = scan.bins(camera.spans);
    let axis = |name, index: usize| {
        let range = &bins[index];
        let values = scan.values(index);
        let span = camera.spans[index];
        let first = tick(f64::from(values[range.start]), span);
        let last = tick(f64::from(values[range.end - 1]), span);
        let text = format!("{}  {first} → {last}", i18n::tr(name));
        label(&text, BODY, t.muted)
            .truncate()
            .help_when_truncated(text)
    };
    let code = axis("Code phase (chip)", 1).key("acquisition-surface-code-range");
    let doppler = axis("Doppler (Hz)", 0).key("acquisition-surface-doppler-range");
    let height = label(
        if *db {
            "Height (dB)"
        } else {
            "Height (P/Pmax)"
        },
        BODY,
        t.muted,
    );
    let axes = if width < 575.0 {
        col()
            .gap(ITEM_GAP)
            .child(row().gap(RELATED_GAP).center_y().child(code).child(height))
            .child(doppler)
    } else {
        row()
            .gap(RELATED_GAP)
            .center_y()
            .child(code)
            .child(doppler)
            .child(height)
    };
    axes.key("acquisition-surface-axes")
}

fn heatmap(chart: &Chart, cache: &RefCell<Option<HeatTiles>>, height: f32) -> El {
    let Chart {
        t,
        scan,
        camera,
        db,
        ..
    } = chart;
    let t = *t;
    let spans = camera.spans;
    let heat = cached_tiles(cache, scan, spans, *db);
    let peak = (scan.max > 0.0).then(|| location(scan, spans, scan.peak()));
    let cursor = location(scan, spans, camera.point());
    let pinned = camera.hover.is_none();
    let overlay = canvas_with(move |[w, h], _| {
        let mut shape = Shape::new();
        for i in 1..4 {
            let i = i as f32 / 4.0;
            shape = shape
                .line(
                    [w * i, 0.0],
                    [w * i, h],
                    0.8,
                    LineCap::Butt,
                    Color::WHITE.alpha(0.17),
                )
                .line(
                    [0.0, h * i],
                    [w, h * i],
                    0.8,
                    LineCap::Butt,
                    Color::WHITE.alpha(0.17),
                );
        }
        let [x, y] = cursor;
        let ink = if pinned {
            Color::WHITE
        } else {
            Color::WHITE.alpha(0.85)
        };
        if (0.0..=1.0).contains(&x) {
            shape = guide(shape, [x * w, 0.0], [x * w, h], ink, pinned);
        }
        if (0.0..=1.0).contains(&y) {
            shape = guide(shape, [0.0, y * h], [w, y * h], ink, pinned);
        }
        if let Some([x, y]) = peak.filter(|point| point.iter().all(|v| (0.0..=1.0).contains(v))) {
            let (x, y) = (x * w, y * h);
            let mark = [
                [x - 5.0, y],
                [x, y - 5.0],
                [x + 5.0, y],
                [x, y + 5.0],
                [x - 5.0, y],
            ];
            shape = shape
                .stroke(mark, 3.6, Color::BLACK.alpha(0.85))
                .stroke(mark, 1.65, t.amber);
        }
        shape
    });
    let plot = el()
        .min_w(0.0)
        .grow(1.0)
        .h(height)
        .clip_rounded(PLOT_RADIUS)
        .child(
            canvas((*heat).clone())
                .key("acquisition-heatmap-tiles")
                .w_full()
                .h(height),
        )
        .child(
            overlay
                .key("acquisition-heatmap-crosshair")
                .absolute(0.0, 0.0)
                .w_full()
                .h(height),
        );

    col()
        .gap(ITEM_GAP)
        .child(label("Doppler (Hz)", BODY, t.muted))
        .child(
            row()
                .gap(ITEM_GAP)
                .child(y_ticks(
                    t,
                    spans[0],
                    height,
                    58.0,
                    if scan.values(0).len() == 1 { 0 } else { 4 },
                ))
                .child(attach(plot, Plot::Heat, chart, height)),
        )
        .child(row().gap(ITEM_GAP).child(el().w(58.0)).child(x_ticks(
            t,
            spans[1],
            single_tick(scan.values(1)),
            4,
        )))
        .child(label("Code phase (chip)", BODY, t.muted))
}

fn cached_tiles(
    cache: &RefCell<Option<HeatTiles>>,
    scan: &Scan,
    spans: [Span; 2],
    db: bool,
) -> Rc<Shape> {
    let mut cache = cache.borrow_mut();
    if let Some(previous) = cache.as_ref()
        && matches_grid(&previous.grid, &scan.grid)
        && previous.spans == spans
        && previous.db == db
    {
        return Rc::clone(&previous.shape);
    }
    let mut shape = Shape::new();
    if scan.max == 0.0 {
        shape = shape.rect([0.0, 0.0, 1.0, 1.0], surface::color(0.0));
    } else {
        let mut rectangles = Vec::new();
        tiles(scan, scan.bins(spans), [72, 256], |rows, cols, max| {
            let Span(low, high) = scan.axes[0].bounds(rows);
            let y0 = (1.0 - spans[0].fraction(high)).clamp(0.0, 1.0) as f32;
            let y1 = (1.0 - spans[0].fraction(low)).clamp(0.0, 1.0) as f32;
            let Span(low, high) = scan.axes[1].bounds(cols);
            let x0 = spans[1].fraction(low).clamp(0.0, 1.0) as f32;
            let x1 = spans[1].fraction(high).clamp(0.0, 1.0) as f32;
            rectangles.push((
                [x0, y0, x1 - x0, y1 - y0],
                surface::color(level(max, scan.max, db)),
            ));
        });
        for (rect, color) in rectangles {
            shape = shape.rect(rect, color);
        }
    }
    let shape = Rc::new(shape.view_box(1.0, 1.0));
    *cache = Some(HeatTiles {
        grid: Arc::downgrade(&scan.grid),
        spans,
        db,
        shape: Rc::clone(&shape),
    });
    shape
}

fn location(scan: &Scan, spans: [Span; 2], [r, c]: [usize; 2]) -> [f32; 2] {
    [
        spans[1].fraction(f64::from(scan.grid.code_chips[c])) as f32,
        (1.0 - spans[0].fraction(f64::from(scan.grid.doppler_hz[r]))) as f32,
    ]
}

fn guide(shape: Shape, a: [f32; 2], b: [f32; 2], ink: Color, solid: bool) -> Shape {
    if solid {
        return shape
            .line(a, b, 2.2, LineCap::Butt, Color::BLACK.alpha(0.52))
            .line(a, b, 1.0, LineCap::Butt, ink);
    }
    let vertical = a[0] == b[0];
    let length = if vertical { b[1] - a[1] } else { b[0] - a[0] };
    let mut shape = shape;
    for offset in (0..length.ceil() as usize).step_by(8) {
        let start = offset as f32;
        let end = (start + 4.0).min(length);
        let at = |offset| {
            if vertical {
                [a[0], a[1] + offset]
            } else {
                [a[0] + offset, a[1]]
            }
        };
        shape = shape.line(at(start), at(end), 1.0, LineCap::Butt, ink);
    }
    shape
}

pub(super) fn relative_readout(scan: &Scan, point: [usize; 2], db: bool) -> Option<String> {
    relative(scan.power(point), scan.max, db).map(|value| {
        if value == f64::NEG_INFINITY {
            "−∞ dB".into()
        } else if db {
            format!("{value:.2} dB")
        } else {
            format!("{value:.4}")
        }
    })
}

fn readout(chart: &Chart, width: f32, language: crate::preferences::Language) -> El {
    let Chart {
        t,
        scan,
        camera,
        db,
        ..
    } = chart;
    let [r, c] = camera.point();
    let value = relative_readout(scan, [r, c], *db).unwrap_or_else(|| "—".into());
    let mode_label = i18n::tr(if camera.hover.is_some() {
        "Cursor"
    } else {
        "Pinned cursor"
    });
    let readout = format!(
        "{mode_label}  {:+.3} Hz · {:.4} chip · {value}",
        scan.grid.doppler_hz[r], scan.grid.code_chips[c]
    );
    let legend = if *db {
        "Relative power (dB)"
    } else {
        "Relative power (P/Pmax)"
    };
    let [low, high] = if *db { ["−36", "0"] } else { ["0", "1"] };
    let scale = canvas_with(|[w, h], _| {
        (0..48).fold(Shape::new(), |shape, i| {
            shape.rect(
                [w * i as f32 / 48.0, 0.0, w / 48.0, h],
                surface::color(i as f32 / 47.0),
            )
        })
    })
    .size(74.0, 7.0)
    .radius(PLOT_RADIUS);
    let value = label(&readout, MONO, t.ink)
        .key("acquisition-cursor-readout")
        .truncate()
        .help_when_truncated(readout);
    let legend = row()
        .key("acquisition-color-scale")
        .help(i18n::tr(
            "Grouped heatmap cells show their maximum. The cursor reads one saved bin.",
        ))
        .gap(ITEM_GAP)
        .center_y()
        .child(label(legend, BODY, t.muted))
        .child(label(low, AXIS_LABEL, t.muted))
        .child(scale)
        .child(label(high, AXIS_LABEL, t.muted));
    // Budget for the longer pinned label and legend, including the sign, full chip
    // range and dB suffix. Use the same break when the pointer or power scale changes.
    let inline_width = match language {
        crate::preferences::Language::English => 680.0,
        crate::preferences::Language::Chinese => 620.0,
    };
    if width < inline_width {
        col().gap(ITEM_GAP).child(value).child(legend)
    } else {
        row()
            .gap(RELATED_GAP)
            .center_y()
            .justify_between()
            .child(value)
            .child(legend)
    }
}

fn tick(value: f64, span: Span) -> String {
    let digits = (1.0 - span.width().log10().floor()).clamp(0.0, 6.0) as usize;
    let value = if value.abs() < 0.5 * 10_f64.powi(-(digits as i32)) {
        0.0
    } else {
        value
    };
    if value.abs() >= 1e7 || span.width() < 1e-5 {
        format!("{value:.2e}")
    } else {
        format!("{value:.digits$}")
    }
}

fn single_tick(values: &[f32]) -> Option<f64> {
    match values {
        [value] => Some(f64::from(*value)),
        _ => None,
    }
}

fn x_ticks(t: Theme, span: Span, single: Option<f64>, divisions: usize) -> El {
    let mut ticks = row().min_w(0.0).grow(1.0);
    if let Some(value) = single {
        return ticks
            .justify_center()
            .child(label(tick(value, span), AXIS_LABEL, t.muted));
    }
    let step = 1.0 / divisions as f32;
    for i in 0..=divisions {
        let (width, cell) = if i == 0 {
            (step / 2.0, row())
        } else if i == divisions {
            (step / 2.0, row().justify_end())
        } else {
            (step, row().justify_center())
        };
        let value = tick(span.at(i as f64 / divisions as f64), span);
        let text = label(&value, AXIS_LABEL, t.muted);
        let text = if divisions == 2 {
            text.truncate().help_when_truncated(value)
        } else {
            text
        };
        ticks = ticks.child(cell.w_frac(width).min_w(0.0).child(text));
    }
    ticks
}

fn y_ticks(t: Theme, span: Span, height: f32, width: f32, n: usize) -> El {
    let mut ticks = col().w(width).h(height).justify_between().items_end();
    if n == 0 {
        return ticks
            .justify_center()
            .child(label(tick(span.at(0.5), span), AXIS_LABEL, t.muted));
    }
    for i in (0..=n).rev() {
        ticks = ticks.child(label(
            tick(span.at(i as f64 / n as f64), span),
            AXIS_LABEL,
            t.muted,
        ));
    }
    ticks
}

fn slice(chart: &Chart, plot: Plot, height: f32) -> El {
    let Chart {
        t,
        scan,
        camera,
        db,
        ..
    } = chart;
    let t = *t;
    let db = *db;
    let axis = plot.slice_axis().unwrap();
    let point = camera.point();
    let span = camera.spans[axis];
    let fixed_axis = |[r, c]: [usize; 2]| if axis == 0 { c } else { r };
    let fixed = fixed_axis(point);
    let detail = if axis == 1 {
        format!("{:+.3} Hz", scan.grid.doppler_hz[fixed])
    } else {
        format!("{:.4} chip", scan.grid.code_chips[fixed])
    };
    let scan = Rc::clone(scan);
    let crosshair = span.fraction(f64::from(scan.values(axis)[point[axis]]));
    let trace = slice_trace(&scan, axis, fixed, span, db);
    let amplitude = level(scan.power(point), scan.max, db);
    let peak = scan.peak();
    let has_power = scan.max > 0.0;
    let peak_x = (has_power && fixed_axis(peak) == fixed)
        .then(|| span.fraction(f64::from(scan.values(axis)[peak[axis]])))
        .filter(|x| (0.0..=1.0).contains(x));
    let draw = canvas_with(move |[w, h], _| {
        let y = |level: f32| (h - 8.0) * (1.0 - level) + 4.0;
        let points: Vec<_> = trace.iter().map(|&[x, power]| [x * w, y(power)]).collect();
        let mut shape = Shape::new();
        shape = shape.line(
            [w * 0.5, y(1.0)],
            [w * 0.5, y(0.0)],
            0.8,
            LineCap::Butt,
            t.plot_grid(),
        );
        for power in [0.0, 0.5, 1.0] {
            let ink = if power == 0. {
                t.plot_axis()
            } else {
                t.plot_grid()
            };
            shape = shape.line([0.0, y(power)], [w, y(power)], 1., LineCap::Butt, ink);
        }
        if let Some(&[x, y]) = points.first().filter(|_| points.len() == 1) {
            shape = shape.rect([x - 1.5, y - 1.5, 3.0, 3.0], t.cyan);
        } else {
            shape = shape.stroke(points, 1.65, t.cyan);
        }
        if (0.0..=1.0).contains(&crosshair) {
            let x = crosshair as f32 * w;
            shape = shape.line([x, 0.0], [x, h], 0.8, LineCap::Butt, t.ink.alpha(0.52));
            if has_power {
                let y = y(amplitude);
                shape = shape
                    .rounded_rect([x - 3., y - 3., 6., 6.], 3., t.panel)
                    .rounded_rect([x - 1.8, y - 1.8, 3.6, 3.6], 1.8, t.ink);
            }
        }
        if let Some(x) = peak_x {
            let (x, y) = (x as f32 * w, y(1.0));
            shape = shape.stroke(
                [
                    [x - 3.5, y],
                    [x, y - 3.5],
                    [x + 3.5, y],
                    [x, y + 3.5],
                    [x - 3.5, y],
                ],
                1.4,
                t.amber,
            );
        }
        shape
    });
    let width = 24.0;
    let mut vertical = col()
        .w(width)
        .min_w(width)
        .h(height)
        .justify_between()
        .items_end();
    let powers = if db {
        [0.0, FLOOR_DB / 2.0, FLOOR_DB]
    } else {
        [1.0, 0.5, 0.0]
    };
    for value in powers {
        vertical = vertical.child(label(
            value.to_string().replace('-', "−"),
            AXIS_LABEL,
            t.muted,
        ));
    }
    col()
        .min_w(0.0)
        .grow(1.0)
        .gap(ITEM_GAP)
        .child(
            row()
                .gap(RELATED_GAP)
                .justify_between()
                .center_y()
                .child(
                    label(
                        if axis == 1 {
                            "Code phase (chip)"
                        } else {
                            "Doppler (Hz)"
                        },
                        BODY,
                        t.ink,
                    )
                    .truncate(),
                )
                .child(label(detail, MONO, t.muted)),
        )
        .child(row().gap(ITEM_GAP).child(vertical).child(attach(
            draw.w_full().clip_rounded(PLOT_RADIUS),
            plot,
            chart,
            height,
        )))
        .child(row().gap(ITEM_GAP).child(el().w(width)).child(x_ticks(
            t,
            span,
            single_tick(scan.values(axis)),
            2,
        )))
}

fn slice_trace(scan: &Scan, axis: usize, fixed: usize, span: Span, db: bool) -> Vec<[f32; 2]> {
    let values = scan.values(axis);
    let start = values
        .partition_point(|&v| f64::from(v) < span.0)
        .saturating_sub(1);
    let end = (values.partition_point(|&v| f64::from(v) <= span.1) + 1).min(values.len());
    let count = end - start;
    let step = count.div_ceil(320).max(1);
    let sample = |k| {
        if axis == 0 {
            scan.power([k, fixed])
        } else {
            scan.power([fixed, k])
        }
    };
    let point = |k: usize| {
        [
            span.fraction(f64::from(values[k])) as f32,
            level(sample(k), scan.max, db),
        ]
    };
    let mut trace = Vec::new();
    for from in (start..end).step_by(step) {
        let until = (from + step).min(end);
        let mut min = from;
        let mut max = from;
        for k in from + 1..until {
            if sample(k) < sample(min) {
                min = k;
            }
            if sample(k) > sample(max) {
                max = k;
            }
        }
        trace.push(point(min.min(max)));
        if min != max {
            trace.push(point(min.max(max)));
        }
    }
    // Clip the first and last segments to the visible physical range.
    let interpolate = |[x0, y0]: [f32; 2], [x1, y1]: [f32; 2], x: f32| {
        if x0 == x1 {
            [x, y1]
        } else {
            [x, y0 + (y1 - y0) * (x - x0) / (x1 - x0)]
        }
    };
    if trace.len() >= 2 && trace[0][0] < 0.0 {
        trace[0] = interpolate(trace[0], trace[1], 0.0);
    }
    if trace.len() >= 2
        && let Some(i) = trace.len().checked_sub(1)
        && trace[i][0] > 1.0
    {
        trace[i] = interpolate(trace[i - 1], trace[i], 1.0);
    }
    trace
}

fn fractions(x: f32, y: f32, [w, h]: [f32; 2]) -> Option<[f64; 2]> {
    (w > 0.0 && h > 0.0 && x.is_finite() && y.is_finite()).then(|| {
        [
            f64::from((x / w).clamp(0.0, 1.0)),
            f64::from((y / h).clamp(0.0, 1.0)),
        ]
    })
}

fn attach(canvas: El, plot: Plot, chart: &Chart, height: f32) -> El {
    let scan = Rc::clone(&chart.scan);
    let hover_scan = Rc::clone(&scan);
    let key_scan = Rc::clone(&scan);
    let wheel_scan = Rc::clone(&scan);
    let pinch_scan = Rc::clone(&scan);
    let leave_scan = Rc::clone(&scan);
    let camera = chart.camera;
    let side = chart.side;
    canvas
        .key(plot.key())
        .h(height)
        .min_h(height)
        .grow(1.0)
        .min_w(0.0)
        .cursor(if plot == Plot::Surface {
            Cursor::Grab
        } else {
            Cursor::Crosshair
        })
        .focusable(true)
        .focus_ring(1.0, 1.0, chart.t.cyan)
        .hover_tracks_bounds()
        .label(i18n::tr(plot.name()))
        .description(i18n::tr(plot.hint()))
        .on_layout_tx(move |s: &mut State, [_, _, w, h], tx| {
            s.in_pane(side, |s| {
                s.diagnostics.acquisition.plot_sizes[plot as usize] = [w, h]
            });
            tx.live_only();
        })
        .on_pointer_move_local(move |s: &mut State, point, tx| {
            s.in_pane(side, |s| {
                let explorer = &mut s.diagnostics.acquisition;
                if plot == Plot::Surface || explorer.drag.is_some() {
                    tx.live_only();
                    return;
                }
                if let Some(xy) = fractions(point.x, point.y, [point.w, point.h]) {
                    let camera = explorer.edit(&hover_scan);
                    let next = Some((plot, plot.cell(&hover_scan, *camera, xy)));
                    if camera.hover != next {
                        camera.hover = next;
                        tx.instant();
                        return;
                    }
                }
                tx.live_only();
            })
        })
        .on_hover_change(move |s: &mut State, inside, tx| {
            s.in_pane(side, |s| {
                if !inside && s.diagnostics.acquisition.exit_plot(&leave_scan, plot) {
                    tx.instant();
                } else {
                    tx.live_only();
                }
            })
        })
        .on_drag(move |s: &mut State, drag, tx| gesture(s, plot, &scan, drag, tx))
        .on_key(move |s: &mut State, event, tx| {
            let camera = s.diagnostics.acquisition.edit(&key_scan);
            let handled = keyboard(plot, &key_scan, camera, &event.key);
            if handled {
                tx.instant();
            }
            handled
        })
        .on_wheel(move |s: &mut State, event, tx| {
            if plot == Plot::Surface
                || event.dy == 0.0
                || !event.dy.is_finite()
                || event.mods.shift
                || event.precise
                || event.touch
            {
                return false;
            }
            if event.momentum {
                tx.live_only();
                return true;
            }
            let factor = (f64::from(event.dy) / 165.0).clamp(-1.0, 1.0).exp();
            s.in_pane(side, |s| {
                zoom(s, plot, &wheel_scan, [event.x, event.y], factor, tx)
            })
        })
        .on_magnify(move |s: &mut State, event, tx| {
            if plot == Plot::Surface || event.delta == 0.0 || !event.delta.is_finite() {
                return false;
            }
            let factor = 1.0 / (1.0 + f64::from(event.delta)).clamp(0.25, 4.0);
            s.in_pane(side, |s| {
                zoom(s, plot, &pinch_scan, [event.x, event.y], factor, tx)
            })
        })
        .a11y_value({
            let [r, c] = camera.point();
            format!(
                "{:+.3} Hz · {:.4} chip",
                chart.scan.grid.doppler_hz[r], chart.scan.grid.code_chips[c]
            )
        })
}

fn zoom(
    s: &mut State,
    plot: Plot,
    scan: &Scan,
    [x, y]: [f32; 2],
    factor: f64,
    tx: &mut Tx,
) -> bool {
    let explorer = &mut s.diagnostics.acquisition;
    if explorer.drag.is_some() {
        tx.live_only();
        return true;
    }
    let Some([x, y]) = fractions(x, y, explorer.plot_sizes[plot as usize]) else {
        return false;
    };
    let camera = explorer.edit(scan);
    let full = scan.full();
    let anchors = if plot == Plot::Heat {
        [1.0 - y, x]
    } else {
        [x, x]
    };
    for axis in 0..2 {
        if plot.slice_axis().is_none_or(|a| a == axis) {
            camera.spans[axis] =
                camera.spans[axis].zoom(full[axis], anchors[axis], factor, scan.axes[axis].minimum);
        }
    }
    camera.hover = Some((plot, plot.cell(scan, *camera, [x, y])));
    tx.instant();
    true
}

pub(super) struct Gesture {
    grid: Weak<AcqGrid>,
    plot: Plot,
    origin: Camera,
    moved: bool,
}

fn rotate(from: [f32; 2], x: f32, y: f32) -> [f32; 2] {
    [
        (from[0] + x).rem_euclid(std::f32::consts::TAU),
        (from[1] + y).clamp(0.12, 1.42),
    ]
}

fn gesture(state: &mut State, plot: Plot, scan: &Scan, drag: &Drag, tx: &mut Tx) {
    let explorer = &mut state.diagnostics.acquisition;
    if drag.phase == Phase::Down {
        let origin = *explorer.edit(scan);
        explorer.drag = Some(Gesture {
            grid: Arc::downgrade(&scan.grid),
            plot,
            origin,
            moved: false,
        });
        tx.focus(plot.key(), false);
        return;
    }
    let Some(mut gesture) = explorer.drag.take() else {
        return;
    };
    if gesture.plot != plot || !matches_grid(&gesture.grid, &scan.grid) {
        return;
    }
    let camera = explorer.edit(scan);
    if drag.cancelled() {
        *camera = gesture.origin;
        camera.hover = None;
        tx.instant();
        return;
    }
    let Some(xy) = fractions(drag.x, drag.y, [drag.w, drag.h]) else {
        return;
    };
    let offset = [drag.x - drag.start_x, drag.y - drag.start_y];
    gesture.moved |= offset[0].hypot(offset[1]) >= 4.0;
    let released = drag.phase == Phase::Up;
    if gesture.moved && plot == Plot::Heat {
        let [rows, cols] = scan.full();
        camera.spans[0] = gesture.origin.spans[0].pan(rows, f64::from(offset[1] / drag.h));
        camera.spans[1] = gesture.origin.spans[1].pan(cols, -f64::from(offset[0] / drag.w));
        camera.hover = None;
    } else if gesture.moved && plot == Plot::Surface {
        camera.rotation = rotate(
            gesture.origin.rotation,
            offset[0] * 0.012,
            -offset[1] * 0.009,
        );
    } else if plot != Plot::Surface && (released || gesture.moved) {
        camera.fixed = plot.cell(scan, *camera, xy);
        camera.hover = None;
    }
    if !released {
        explorer.drag = Some(gesture);
    }
    tx.instant();
}

fn keyboard(plot: Plot, scan: &Scan, camera: &mut Camera, key: &Key) -> bool {
    match key {
        Key::Home => {
            camera.spans = scan.full();
            camera.rotation = super::matrix::DEFAULT_ROTATION;
            camera.hover = None;
        }
        Key::Enter if plot != Plot::Surface => {
            camera.fixed = camera.point();
            camera.hover = None;
        }
        Key::Escape if camera.hover.is_some() => camera.hover = None,
        Key::Left | Key::Right | Key::Up | Key::Down => {
            let horizontal = matches!(key, Key::Left | Key::Right);
            let increment = matches!(key, Key::Right | Key::Up);
            let delta = if increment { 1 } else { -1 };
            if plot == Plot::Surface {
                let (x, y) = if horizontal {
                    (0.12 * delta as f32, 0.0)
                } else {
                    (0.0, 0.10 * delta as f32)
                };
                camera.rotation = rotate(camera.rotation, x, y);
            } else {
                if !horizontal && plot.slice_axis().is_some() {
                    return false;
                }
                let axis = plot.slice_axis().unwrap_or(usize::from(horizontal));
                let bins = scan.axes[axis].visible(camera.spans[axis]);
                camera.fixed[axis] = camera.point()[axis]
                    .saturating_add_signed(delta)
                    .clamp(bins.start, bins.end - 1);
                camera.hover = None;
            }
        }
        _ => return false,
    }
    true
}

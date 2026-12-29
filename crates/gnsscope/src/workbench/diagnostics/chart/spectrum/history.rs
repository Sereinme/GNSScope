//! A window of stored FFTs, never a synthesized uniformly sampled spectrogram.
use super::*;
use crate::{
    receiver::Epoch,
    workbench::{MONO, UI_DETAIL, activate_button, icons::grouped_icon, paper, segment_bar},
    workspace::Analysis,
};
use rune::Color;
use std::{cell::RefCell, sync::Arc};

const N: usize = 256;
const LENGTHS: [usize; 4] = [64, 128, 16, 32];
const SCALES: [[f64; 2]; 3] = [[-100., -20.], [-120., 0.], [-85., -45.]];
#[derive(Default)]
pub(super) struct Controls {
    pub peak: bool,
    water: bool,
    length: usize,
    scale: usize,
    reset: usize,
    cache: RefCell<Option<Arc<History>>>,
    hover: Hover,
}
impl Controls {
    fn action(&mut self, action: usize, cursor: usize) {
        match action {
            0 => self.water = !self.water,
            1 => {
                self.peak = !self.peak;
                self.reset = 0
            }
            2 => self.reset = cursor,
            3 => self.length = (self.length + 1) % LENGTHS.len(),
            _ => self.scale = (self.scale + 1) % SCALES.len(),
        }
        self.hover.clear();
    }
    pub(super) fn shortcut(&mut self, text: &str, cursor: usize) -> bool {
        let action = match text {
            "w" => 0,
            "p" => 1,
            "r" if self.peak => 2,
            _ => return false,
        };
        self.action(action, cursor);
        true
    }
    pub fn rewind(&mut self, cursor: usize) {
        self.reset = self.reset.min(cursor);
        self.hover.clear()
    }
    pub fn get(&self, s: &Analysis<'_>) -> Arc<History> {
        let run = s.display_run().unwrap();
        let rate = s.shown_settings().sample_rate_hz.max(1);
        let end = (s.cursor() + 1).min(run.epochs.len());
        let count = if self.peak || self.water {
            LENGTHS[self.length]
        } else {
            1
        };
        let start = end.saturating_sub(count);
        let peak_start = self.reset.min(end.saturating_sub(1)).max(start);
        let key = [start, end, peak_start, rate];
        let mut cache = self.cache.borrow_mut();
        let run_id = s.completed_run_id();
        let epochs = &run.epochs[start..end];
        if let Some(h) = cache.as_ref().filter(|h| {
            h.key == key
                && h.run_id == run_id
                && (run_id.is_some() || h.frames.iter().zip(epochs).all(|(f, e)| f.matches(e)))
        }) {
            return h.clone();
        }
        let h = Arc::new(History::new(epochs, key, run_id));
        self.hover.clear();
        *cache = Some(h.clone());
        h
    }
}
struct Frame {
    stamp: paper::Stamp,
    bins: Option<Box<[f32; N]>>,
}
impl Frame {
    // Live and unsaved runs may have no archive ID. Compare only the bounded
    // visible window, including the bit patterns of missing bins.
    fn matches(&self, e: &Epoch) -> bool {
        if self.stamp.sample != e.start_sample as u64 {
            return false;
        }
        match (
            self.bins.as_deref(),
            e.spectrum_dbfs.as_deref().filter(|v| v.len() == N),
        ) {
            (None, None) => true,
            (Some(a), Some(b)) => a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()),
            _ => false,
        }
    }
    fn value(&self, i: usize) -> Option<f64> {
        self.bins
            .as_ref()
            .map(|v| f64::from(v[i]))
            .filter(|v| v.is_finite())
    }
}
pub(super) struct History {
    run_id: Option<i64>,
    key: [usize; 4],
    frames: Vec<Frame>,
    peak: [Option<(usize, f64)>; N],
    step: f64,
    band: f64,
    span: Span,
}
impl History {
    fn new(epochs: &[Epoch], key: [usize; 4], run_id: Option<i64>) -> Self {
        let [start, _, reset, rate] = key;
        let frames: Vec<_> = epochs
            .iter()
            .map(|e| Frame {
                stamp: paper::Stamp {
                    sample: e.start_sample as u64,
                    elapsed: e.start_sample as f64 / rate as f64,
                    gps: None,
                },
                bins: e
                    .spectrum_dbfs
                    .as_deref()
                    .and_then(|b| <&[f32; N]>::try_from(b).ok())
                    .copied()
                    .map(Box::new),
            })
            .collect();
        let mut peak: [Option<(usize, f64)>; N] = [None; N];
        for (j, f) in frames.iter().enumerate().skip(reset - start) {
            for (i, v) in peak.iter_mut().enumerate() {
                if let Some(db) = f.value(i)
                    && v.is_none_or(|(_, p)| db > p)
                {
                    *v = Some((j, db))
                }
            }
        }
        // Glyph height is bounded by observed spacing. A long pause never
        // stretches a single FFT over unobserved time.
        let mut steps: Vec<_> = frames
            .windows(2)
            .map(|p| p[1].stamp.elapsed - p[0].stamp.elapsed)
            .filter(|d| *d > 0.)
            .collect();
        steps.sort_by(f64::total_cmp);
        let band = steps.first().copied().unwrap_or(0.001).min(0.25);
        let first = frames.first().map_or(0., |f| f.stamp.elapsed);
        let last = frames.last().map_or(first, |f| f.stamp.elapsed);
        Self {
            run_id,
            key,
            frames,
            peak,
            step: rate as f64 / N as f64,
            band,
            span: Span::new(first - band / 2., last + band / 2.),
        }
    }
    fn freq(&self, i: usize) -> f64 {
        (i as f64 - 128.) * self.step
    }
    pub fn extend_scale(&self, frame: &mut Data) {
        for &(_, p) in self.peak.iter().flatten() {
            frame.y.low = frame.y.low.min(p);
            frame.y.high = frame.y.high.max(p)
        }
    }
    pub fn overlay(&self, shape: Shape, data: &Data, x: Span, [w, h]: [f32; 2], t: Theme) -> Shape {
        let points = self
            .peak
            .iter()
            .enumerate()
            .map(|(i, p)| p.map(|(_, v)| [x.fraction(self.freq(i)), data.y.fraction(v)]));
        paint::trace(
            shape,
            points,
            |[u, v]| [scale_x(u as f32, w), scale_x((1. - v) as f32, h)],
            1.2,
            t.amber,
        )
    }
    fn document(
        &self,
        id: paper::Identity,
        water: bool,
        peak: bool,
        limits: paper::Range,
    ) -> paper::Document {
        use paper::{Curve, Datum, Document, Heat};
        let mut curves = vec![];
        let mut rows = vec![];
        for (j, f) in self.frames.iter().enumerate() {
            if !water && j + 1 < self.frames.len() {
                continue;
            }
            for i in 0..N {
                let power = f.value(i);
                rows.push(Datum {
                    stamp: f.stamp,
                    x: Some(self.freq(i)),
                    y: if water { Some(f.stamp.elapsed) } else { power },
                    power,
                    bin: Some(i),
                    status: if f.bins.is_none() { "not_sampled" } else { "" },
                    ..Datum::default()
                })
            }
        }
        curves.push(Curve {
            run: 0,
            label: if water {
                "Stored FFT snapshots"
            } else {
                "Current FFT"
            }
            .into(),
            rows,
            raw_only: false,
        });
        if peak && !water {
            let rows = self
                .peak
                .iter()
                .enumerate()
                .map(|(i, p)| Datum {
                    stamp: p.map_or_else(
                        || self.frames.last().unwrap().stamp,
                        |(j, _)| self.frames[j].stamp,
                    ),
                    x: Some(self.freq(i)),
                    y: p.map(|v| v.1),
                    power: p.map(|v| v.1),
                    bin: Some(i),
                    status: if p.is_some() { "maximum" } else { "missing" },
                    ..Datum::default()
                })
                .collect();
            curves.push(Curve {
                run: 0,
                label: "Peak hold".into(),
                rows,
                raw_only: false,
            });
            let mut raw = vec![];
            for f in self.frames.iter().skip(self.key[2] - self.key[0]) {
                for i in 0..N {
                    raw.push(Datum {
                        stamp: f.stamp,
                        x: Some(self.freq(i)),
                        y: f.value(i),
                        power: f.value(i),
                        bin: Some(i),
                        status: if f.bins.is_none() { "not_sampled" } else { "" },
                        ..Datum::default()
                    })
                }
            }
            curves.push(Curve {
                run: 0,
                label: "Peak input".into(),
                rows: raw,
                raw_only: true,
            });
        }
        Document {
            title: format!(
                "GPS L1 C/A   /   {}",
                if water {
                    "Time-frequency snapshots"
                } else if id.source.encoding().is_real() {
                    "Real input spectrum"
                } else {
                    "IQ spectrum"
                }
            ),
            x: "Frequency (Hz)",
            y: if water {
                "Elapsed time (s)"
            } else {
                "Power per bin (dBFS)"
            },
            clock: "recording_elapsed",
            runs: vec![id],
            curves,
            baseline: None,
            heat: water.then_some(Heat {
                step: self.step,
                height: self.band,
                limits,
            }),
            equal: false,
            details: serde_json::json!({"fft_size":N,"fft_shifted":true,"bin_width_hz":self.step,"snapshot_range_half_open":&self.key[..2],"peak_start_epoch":(peak&&!water).then_some(self.key[2]),"row_glyph_seconds":self.band,"color_limits_dbfs":water.then_some(limits),"note":"Discrete snapshots only. Peak stamps identify the winning sample per bin."}),
        }
    }
}

fn color(db: f64, limits: paper::Range) -> Color {
    let [r, g, b] =
        paper::thermal(db, limits).map(|v| rune::color::srgb_decode(f32::from(v) / 255.));
    Color { r, g, b, a: 1. }
}
fn waterfall(s: &Analysis<'_>, t: Theme, h: Arc<History>, x: Span, limits: paper::Range) -> El {
    let l = s.ui.language;
    let side = s.side;
    let y = h.span;
    let height = 190.;
    let hover = &s.diagnostics.charts.spectrum.history.hover;
    let draw = h.clone();
    let read = h.clone();
    let width = hover.size.get()[0];
    let plot = canvas_with(move |[w, height], _| {
        let mut shape = Shape::new();
        let px = |f| scale_x(x.fraction(f).clamp(0., 1.) as f32, w);
        let dy = ((height - 2. * PLOT_PAD) * (draw.band / y.width()) as f32).max(1.);
        for f in &draw.frames {
            let top = scale_x((1. - y.fraction(f.stamp.elapsed)) as f32, height) - dy * 0.5;
            for i in 0..N {
                let center = draw.freq(i);
                if !x.contains(center) {
                    continue;
                }
                if let Some(v) = f.value(i) {
                    let a = px(center - draw.step / 2.);
                    let b = px(center + draw.step / 2.);
                    shape = shape.rect([a, top, b - a, dy], color(v, limits))
                }
            }
        }
        shape
    })
    .key(s.control_key("spectrum-waterfall-plot"))
    .cursor(Cursor::Crosshair)
    .w(0.)
    .min_w(0.)
    .grow(1.)
    .h(height)
    .fill(t.field)
    .clip_soft(0.)
    .on_layout_tx(move |s: &mut State, [_, _, w, h], tx| {
        let hover = &s.analysis(side).diagnostics.charts.spectrum.history.hover;
        if hover.size.replace([w, h])[0] == w {
            tx.live_only()
        }
    })
    .on_pointer_move_local(move |s: &mut State, p, tx| {
        let hover = &s.analysis(side).diagnostics.charts.spectrum.history.hover;
        let time = y.at(1. - fraction(p.y, p.h));
        let freq = x.at(fraction(p.x, p.w));
        let bin = (freq / read.step + 128.).round().clamp(0., 255.) as usize;
        let radius =
            (read.band * 0.5).max(y.width() / f64::from((p.h - 2. * PLOT_PAD).max(1.)) * 0.5);
        let nearest = read.frames.iter().min_by(|a, b| {
            (a.stamp.elapsed - time)
                .abs()
                .total_cmp(&(b.stamp.elapsed - time).abs())
        });
        if let Some(f) = nearest.filter(|f| {
            (f.stamp.elapsed - time).abs() <= radius
                && x.contains(read.freq(bin))
                && (freq - read.freq(bin)).abs() <= read.step / 2.
        }) {
            let value = f
                .value(bin)
                .map_or_else(|| "—".to_owned(), |v| format!("{v:.4} dBFS"));
            hover.readout.set(format!(
                "#{} · {:.9} s · {} Hz · {value}",
                f.stamp.sample,
                f.stamp.elapsed,
                read.freq(bin)
            ));
            hover
                .vertical
                .set([scale_x(x.fraction(read.freq(bin)) as f32, p.w), 0.]);
            hover
                .horizontal
                .set([0., scale_x((1. - y.fraction(f.stamp.elapsed)) as f32, p.h)]);
            hover.opacity.set(1.);
        } else {
            hover.opacity.set(0.);
            hover
                .readout
                .set(l.choose("No snapshot here", "此处未采样"));
        }
        tx.live_only();
    })
    .on_hover_change(move |s: &mut State, inside, tx| {
        if !inside {
            s.analysis(side)
                .diagnostics
                .charts
                .spectrum
                .history
                .hover
                .clear()
        }
        tx.live_only()
    })
    .on_wheel(move |s: &mut State, event, tx| {
        if event.touch || event.mods.shift || !event.dy.is_finite() || event.dy == 0. {
            return false;
        }
        let view = &mut s.pane_diagnostics_mut(side).charts.spectrum;
        let full = Span::new(-128. * h.step, 128. * h.step);
        let width = view.history.hover.size.get()[0];
        let next = view.x.unwrap_or(full).zoom(
            full,
            fraction(event.x, width),
            (f64::from(event.dy) / 180.).clamp(-1., 1.).exp(),
            2. * h.step,
        );
        view.x = (next.width() < full.width()).then_some(next);
        view.history.hover.clear();
        tx.instant();
        true
    })
    .child(
        el().pin(Some(0.), Some(0.), None, Some(0.))
            .w(1.)
            .fill(t.ink)
            .live_offset(&hover.vertical)
            .live_opacity(&hover.opacity)
            .inert(),
    )
    .child(
        el().pin(Some(0.), Some(0.), Some(0.), None)
            .h(1.)
            .fill(t.ink)
            .live_offset(&hover.horizontal)
            .live_opacity(&hover.opacity)
            .inert(),
    );
    let bar = canvas_with(move |[w, h], _| {
        let mut a = Shape::new();
        for i in 0..80 {
            let u = i as f32 / 80.;
            a = a.rect(
                [u * w, 0., w / 80. + 0.25, h],
                color(limits[0] + f64::from(u) * (limits[1] - limits[0]), limits),
            )
        }
        a
    })
    .h(8.)
    .grow(1.);
    col()
        .gap(4.)
        .child(
            literal(
                l.choose(
                    "Elapsed (s) · FFT centers (MHz) · gaps unobserved",
                    "录制时间 (s) · 频点 (MHz) · 空白未采样",
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
        .child(
            row()
                .gap(8.)
                .child(axis::y_labels(t, y, AXIS, height, None))
                .child(plot),
        )
        .child(row().gap(8.).child(el().w(AXIS)).child(axis::x_labels(
            t,
            x,
            width,
            |i| format!("waterfall-tick-{i}"),
            |v, d| axis::number(v / 1e6, d / 1e6),
        )))
        .child(
            row()
                .center_y()
                .gap(8.)
                .child(literal(format!("{}", limits[0]), MONO, t.muted))
                .child(bar)
                .child(literal(format!("{} dBFS", limits[1]), MONO, t.muted)),
        )
        .child(
            literal("", axis::FONT, t.ink)
                .key("waterfall-readout")
                .min_h(16.)
                .live_text(&hover.readout)
                .wrap(),
        )
}

pub(super) fn view(s: &Analysis<'_>, t: Theme, h: Arc<History>, x: Span, data: &Data) -> El {
    let side = s.side;
    let l = s.ui.language;
    let c = &s.diagnostics.charts.spectrum.history;
    let (water, peak) = (c.water, c.peak);
    let limits = SCALES[c.scale];
    let available = h.frames.iter().any(|f| {
        f.bins
            .as_ref()
            .is_some_and(|b| b.iter().any(|v| v.is_finite()))
    });
    let mut history_tools = segment_bar(t)
        .key(s.control_key("spectrum-history-tools"))
        .role("toolbar")
        .label(l.choose("Spectrum history", "频谱历史"));
    for (i, (key, icon, title, active)) in [
        (
            "spectrum-waterfall",
            Icon::Table,
            l.choose("Toggle waterfall", "切换瀑布图"),
            water,
        ),
        (
            "spectrum-peak",
            Icon::Trace,
            l.choose(
                "Peak hold · maximum per bin in history",
                "峰值保持 · 历史范围内逐频点取最大值",
            ),
            peak,
        ),
        (
            "spectrum-peak-reset",
            Icon::Reset,
            l.choose("Restart hold at cursor", "从游标重新保持峰值"),
            false,
        ),
        (
            "spectrum-history",
            Icon::Clock,
            l.choose(
                "History limit · 16 / 32 / 64 / 128 snapshots",
                "历史上限 · 16 / 32 / 64 / 128 个快照",
            ),
            false,
        ),
        (
            "waterfall-scale",
            Icon::Axis,
            l.choose("Cycle dBFS color range", "切换 dBFS 色标范围"),
            false,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if (i == 2 && !peak) || (i == 4 && !water) || (i == 3 && !water && !peak) {
            continue;
        }
        let button = grouped_icon(t, s.control_key(key), title, icon, active, false);
        let button = if i < 2 {
            button.checked(active)
        } else {
            button
        };
        let button = if i < 3 {
            button.help_keys([["W", "P", "R"][i]])
        } else {
            button
        };
        history_tools = history_tools.child(activate_button(button, move |s, _| {
            let cursor = s.cursor();
            let v = &mut s.pane_diagnostics_mut(side).charts.spectrum.history;
            v.action(i, cursor);
            s.paper.close();
        }));
    }
    let mut tools = row()
        .gap(ITEM_GAP)
        .center_y()
        .flex_wrap()
        .child(history_tools);
    if water || peak {
        tools = tools.child(literal(
            format!(
                "{} / {} {}",
                h.frames.len(),
                LENGTHS[c.length],
                l.choose("frames", "帧")
            ),
            MONO,
            t.muted,
        ))
    }
    if peak {
        tools = tools.child(literal(
            format!(
                "{} · {}",
                l.choose("Peak hold", "峰值保持"),
                h.key[1] - h.key[2]
            ),
            UI_DETAIL,
            t.amber,
        ))
    }
    let mut block = col().gap(8.);
    let mut has_detail = !available || water;
    if !available {
        block = block.child(
            literal(
                l.choose(
                    "No stored 256-bin FFT in this interval",
                    "此区间无 256 点频谱快照",
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
    }
    if peak
        && let Some(i) = s
            .diagnostics
            .charts
            .spectrum
            .cursor
            .and_then(|b| data.index(b))
        && let Some(&(j, db)) = h.peak.get(i).and_then(Option::as_ref)
    {
        let stamp = h.frames[j].stamp;
        has_detail = true;
        block = block.child(
            literal(
                format!(
                    "{} · {} Hz · {db:.4} dBFS · #{:} · {:.9} s",
                    l.choose("Peak", "峰值"),
                    h.freq(i),
                    stamp.sample,
                    stamp.elapsed
                ),
                MONO,
                t.amber,
            )
            .key(s.control_key("spectrum-peak-value"))
            .wrap(),
        );
    }
    if water && available {
        block = block.child(waterfall(s, t, h.clone(), x, limits))
    }
    let current = data.bins.len() == N && data.bins.iter().any(|v| v.is_finite());
    let mut actions = row()
        .center_y()
        .gap(4.)
        .child(rune::el().w(1.).h(16.).fill(t.separator));
    let mut editor = None;
    for heat in [false, true] {
        if heat && !water {
            continue;
        }
        let copy = h.clone();
        let units = if heat {
            "X · Hz   Y · s"
        } else {
            "X · Hz   Y · dBFS"
        };
        let owner = s.control_key(if heat { "waterfall" } else { "spectrum" });
        let enabled = if heat {
            available
        } else {
            current || (peak && h.peak.iter().any(Option::is_some))
        };
        let (toggle, fields) = paper::tray_parts(
            s,
            t,
            owner,
            units,
            [
                Some([x.low, x.high]),
                heat.then_some([h.span.low, h.span.high]),
            ],
            enabled,
            move |s| {
                let copy = copy.clone();
                let id = paper::Identity::current(s);
                Box::new(move || copy.document(id, heat, peak, limits))
            },
        );
        actions = actions.child(toggle);
        editor = editor.or(fields);
    }
    col()
        .min_w(0.)
        .gap(8.)
        .child(tools.child(actions))
        .children(editor)
        .children(has_detail.then_some(block))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Page,
        preferences::{Language, Scheme},
        workspace::Side,
    };
    use rune::{Env, Runtime};
    #[test]
    fn same_cursor_and_rate_do_not_reuse_another_records_fft() {
        let mut s = State::default();
        s.show_example();
        s.set_index(0);
        let c = Controls::default();
        let read = |s: &State| c.get(&s.analysis(Side::Left));
        let replace =
            |s: &mut State, db| s.run.as_mut().unwrap().epochs[0].spectrum_dbfs = Some(vec![db; N]);
        replace(&mut s, -65.);
        let original = read(&s);
        replace(&mut s, -42.);
        let changed = read(&s);
        assert_eq!(original.peak[0], Some((0, -65.)));
        assert_eq!(changed.peak[0], Some((0, -42.)));
        s.latest_record = Some(7);
        let saved = read(&s);
        assert!(Arc::ptr_eq(&saved, &read(&s)));
        s.latest_record = Some(8);
        replace(&mut s, -28.);
        assert_eq!(read(&s).peak[0], Some((0, -28.)));
    }
    #[test]
    fn u4_history_respects_time_missing_bins_reset_and_rewind() {
        let mut s = State::default();
        s.show_example();
        let hz = s.shown_settings().sample_rate_hz;
        let epochs = &mut s.run.as_mut().unwrap().epochs;
        for (i, e) in epochs.iter_mut().take(21).enumerate() {
            e.start_sample = i * i * hz;
            e.spectrum_dbfs = Some(vec![-90.; N]);
        }
        epochs[0].spectrum_dbfs.as_mut().unwrap()[1] = 0.;
        epochs[15].spectrum_dbfs.as_mut().unwrap()[1] = -25.;
        epochs[16].spectrum_dbfs = None;
        epochs[17].spectrum_dbfs.as_mut().unwrap()[1] = f32::NAN;
        epochs[18].spectrum_dbfs.as_mut().unwrap()[2] = -13.;
        epochs[20].spectrum_dbfs.as_mut().unwrap()[2] = -1.;
        s.set_index(19);
        let mut c = Controls {
            peak: true,
            length: 2,
            ..Default::default()
        };
        let get = |c: &Controls, s: &State| c.get(&s.analysis(Side::Left));
        let h = get(&c, &s);
        assert!(Arc::ptr_eq(&h, &get(&c, &s)));
        assert_eq!(h.key, [4, 20, 4, hz]);
        assert_eq!(h.frames[11].stamp.elapsed, 225.);
        assert_eq!(h.peak[1], Some((11, -25.)));
        assert_eq!(h.peak[2], Some((14, -13.)));
        assert_eq!(h.freq(0), -(hz as f64) / 2.);
        assert_eq!(h.freq(128), 0.);
        let water = h.document(paper::Identity::current(&s), true, true, SCALES[0]);
        assert_eq!(water.curves[0].rows.len(), 16 * N);
        assert_eq!(water.curves[0].rows[12 * N].status, "not_sampled");
        assert_eq!(water.curves[0].rows[13 * N + 1].power, None);
        c.reset = 18;
        assert_eq!(get(&c, &s).peak[1].unwrap().1, -90.);
        s.set_index(15);
        c.rewind(15);
        let h = get(&c, &s);
        assert_eq!(h.peak[2].unwrap().1, -90.);
        assert_eq!(h.peak[1].unwrap().1, -25.);
        s.toggle_split();
        s.pane_diagnostics_mut(Side::Right)
            .charts
            .spectrum
            .history
            .peak = true;
        assert!(
            !s.analysis(Side::Left)
                .diagnostics
                .charts
                .spectrum
                .history
                .peak
        );
        s.reset_cursor();
        assert!(!s.diagnostics.charts.spectrum.history.peak);
    }
    #[test]
    fn u4_rune_controls_and_export_focus() {
        for (size, language, scheme) in [
            ((540., 520.), Language::Chinese, Scheme::Light),
            ((1568., 1000.), Language::English, Scheme::Dark),
        ] {
            let mut state = State {
                width: size.0,
                ..Default::default()
            };
            state.ui.language = language;
            state.ui.scheme = scheme;
            state.show_example();
            state.choose_page(Page::Signal);
            state.set_index(10);
            let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
            rt.frame(0.4);
            rt.frame(0.2);
            let tap = |rt: &mut Runtime<State>, key: &str| {
                let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key}"));
                rt.pointer_move(x, y);
                rt.pointer_down(x, y);
                rt.frame(0.02);
                rt.pointer_up(x, y);
                rt.frame(0.2);
            };
            for key in ["spectrum-peak", "spectrum-waterfall", "spectrum-export"] {
                assert!(rt.find(key).is_some(), "{key}")
            }
            if size.0 > 1000. {
                tap(&mut rt, "spectrum-peak");
                tap(&mut rt, "spectrum-peak-reset");
                assert_eq!(rt.state.diagnostics.charts.spectrum.history.reset, 10);
                tap(&mut rt, "spectrum-waterfall");
                assert!(rt.find("spectrum-waterfall-plot").is_some());
                assert_eq!(
                    rt.find("spectrum-export").unwrap().1,
                    rt.find("waterfall-export").unwrap().1
                );
                tap(&mut rt, "spectrum-waterfall");
                tap(&mut rt, "spectrum-export");
                for key in [
                    "paper-svg",
                    "paper-pdf",
                    "paper-png",
                    "paper-csv",
                    "paper-json",
                    "paper-axis-x-min",
                    "paper-size",
                ] {
                    assert!(rt.find(key).is_some(), "{key}")
                }
                assert_eq!(rt.state.cursor(), 10);
            }
            rt.update(|s, _| {
                s.choose_page(Page::Tracking);
                s.focus_prn = Some(16);
                s.set_index(51);
            });
            rt.frame(0.3);
            for key in [
                "correlator-plot",
                "correlator-taps-export",
                "correlator-history",
                "correlator-history-expand",
                "correlator-export",
            ] {
                assert!(rt.find(key).is_some(), "{key}");
            }
            let text = |rt: &Runtime<State>| {
                rt.elements()
                    .into_iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some("correlator-values"))
                    .unwrap()
                    .text
                    .unwrap()
            };
            assert!(text(&rt).contains("5.100000000 s"));
            rt.update(|s, _| s.set_index(52));
            rt.frame(0.2);
            assert!(text(&rt).contains("|P| —"));
        }
    }
}

//! Synchronized tracking and navigation snapshots of the explicitly selected PRN.
use super::interaction::{Pointer, Span};
use super::{axis, fraction, nearest_sample, paint, time_text, time_window, value_text};
use crate::State;
use crate::i18n;
use crate::loss::{History, Incident};
use crate::preferences::Accent;
use crate::receiver::{Epoch, Run};
use crate::telemetry::{Channel, Satellite, event_prn};
use crate::workbench::diagnostics::data::Metric;
use crate::workbench::diagnostics::widgets::{card, prn_chips};
use crate::workbench::{
    GROUP_GAP as SECTION_GAP, ITEM_GAP as CONTROL_GAP, Icon, MONO, PLOT_PAD, RELATED_GAP, TITLE,
    Theme, UI_DETAIL, color, icon_button, label, literal, locked, satellite_color, scale_x,
};
use rune::{
    Align, Color, Cursor, El, Key, Live, LiveText, Phase, Shape, Tx, canvas_with, col, el, row,
};
use std::ops::Range;
use std::rc::Rc;

#[cfg(test)]
mod tests;

const MIN_LANE: f32 = 57.0;
const NAV_LANE: f32 = 46.0;
const MIN_HEIGHT: f32 = 4.0 * MIN_LANE + NAV_LANE;
const AXIS: f32 = 152.0;
const KEYS: [&str; 4] = ["cn0", "doppler", "pll-lock", "dll-error"];
const DECIMALS: [usize; 4] = [1, 0, 3, 3];
const TOGGLE: &str = "tracking-single-toggle";

#[derive(Default)]
pub(in crate::workbench::diagnostics) struct Interaction {
    pub active: bool,
    x: Option<Span>,
    pointer: Option<Pointer>,
    rect: [f32; 4],
    drag_origin: Option<usize>,
    controls_height: f32,
}

impl Interaction {
    pub fn reset_range(&mut self) {
        self.x = None;
        self.clear_pointer();
    }

    pub fn clear_pointer(&mut self) {
        self.pointer = None;
        self.drag_origin = None;
    }

    pub fn measure_controls(&mut self, height: f32, tx: &mut Tx) {
        measure_height(&mut self.controls_height, height, tx);
    }
}

pub(in crate::workbench::diagnostics) fn plot_height(
    state: &crate::workspace::Analysis<'_>,
) -> f32 {
    let controls = state.diagnostics.single_tracking.controls_height;
    if controls == 0.0 {
        MIN_HEIGHT
    } else {
        (state.tracking_viewport_height - controls - 9.0).max(MIN_HEIGHT)
    }
}

pub(in crate::workbench::diagnostics) fn measure_height(
    measured: &mut f32,
    height: f32,
    tx: &mut Tx,
) {
    // Use whole points so layout rounding cannot trigger another resize indefinitely.
    let height = height.max(0.0).round();
    if *measured == height {
        tx.live_only();
    } else {
        *measured = height;
        tx.instant();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Nav {
    #[default]
    Missing,
    Unlocked,
    Lost,
    NoNavigation,
    Bits,
    Subframes,
    Ephemeris,
}

impl Nav {
    fn label(self) -> &'static str {
        match self {
            Self::Missing => "—",
            Self::Unlocked => "Unconfirmed lock",
            Self::Lost => "Loss of lock",
            Self::NoNavigation => "No navigation",
            Self::Bits => "Bit sync",
            Self::Subframes => "Subframes",
            Self::Ephemeris => "Ephemeris",
        }
    }

    fn style(self, t: Theme) -> (f32, Color) {
        match self {
            Self::Missing => (0.0, Color::TRANSPARENT),
            Self::Unlocked => (5.0, t.quiet.alpha(0.55)),
            Self::Lost => (19.0, t.danger),
            Self::NoNavigation => (9.0, t.muted),
            Self::Bits => (13.0, t.amber),
            Self::Subframes => (18.0, color(Accent::Teal.hex(t.light))),
            Self::Ephemeris => (26.0, color(Accent::Violet.hex(t.light))),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    values: [Option<f32>; 4],
    nav: Nav,
    bit_sync: Option<u16>,
    subframes: u32,
    last_subframe: Option<u8>,
    iode: Option<u8>,
}

impl Sample {
    fn at(epoch: &Epoch, sat: Option<&Satellite>, interrupted: bool) -> Self {
        let data = &epoch.telemetry;
        let Some(sat) = sat else {
            return Self::default();
        };
        if !locked::is_locked(sat) {
            return Self {
                nav: match sat.channel {
                    Channel::Lost if interrupted => Nav::Lost,
                    _ => Nav::Unlocked,
                },
                ..Self::default()
            };
        }
        let track = data.tracks.iter().find(|track| track.prn == sat.prn);
        let nav = data.nav.iter().find(|nav| nav.prn == sat.prn);
        let mut sample = Self {
            values: Metric::ALL.map(|metric| metric.value(sat, track)),
            nav: Nav::NoNavigation,
            ..Self::default()
        };
        if let Some(nav) = nav {
            sample.bit_sync = nav.bit_sync;
            sample.subframes = nav.subframes;
            sample.last_subframe = nav.last_subframe;
            sample.iode = nav.ephemeris.as_ref().map(|eph| eph.iode);
            sample.nav = if sample.iode.is_some() {
                Nav::Ephemeris
            } else if sample.subframes > 0 {
                Nav::Subframes
            } else if sample.bit_sync.is_some() {
                Nav::Bits
            } else {
                Nav::NoNavigation
            };
        }
        sample
    }

    fn nav_detail(self) -> String {
        match self.nav {
            Nav::Ephemeris => self
                .iode
                .map_or_else(String::new, |iode| format!("IODE {iode}")),
            Nav::Subframes => self.last_subframe.map_or_else(
                || format!("#{}", self.subframes),
                |id| format!("SF{id} · #{}", self.subframes),
            ),
            Nav::Bits => self
                .bit_sync
                .map_or_else(String::new, |ms| format!("{ms} ms")),
            _ => String::new(),
        }
    }
}

struct Snapshot {
    start: usize,
    sample: Sample,
    loss: bool,
    reacquisition: bool,
}

struct NavSpan {
    samples: Range<usize>,
    status: Nav,
}

struct Data {
    epochs: Vec<Snapshot>,
    navigation: Vec<NavSpan>,
    rate: f64,
    full: Span,
    y: [Span; 4],
}

impl Data {
    fn new(run: &Run, prn: u8, rate: f64) -> Self {
        let mut epochs: Vec<Snapshot> = Vec::with_capacity(run.epochs.len());
        let mut history = History::default();
        for (index, epoch) in run.epochs.iter().enumerate() {
            let frame = history.advance(index, &epoch.telemetry);
            let loss = epoch
                .telemetry
                .events
                .iter()
                .enumerate()
                .any(|(ordinal, event)| {
                    frame.class(ordinal) == Some(Incident::ConfirmedLoss)
                        && event_prn(event) == Some(prn)
                });
            let sat = epoch.telemetry.satellites.iter().find(|sat| sat.prn == prn);
            epochs.push(Snapshot {
                start: epoch.start_sample,
                sample: Sample::at(epoch, sat, frame.interrupted(prn)),
                loss,
                reacquisition: frame.recovered(prn).is_some(),
            });
        }
        let last_end = run
            .epochs
            .last()
            .map_or(0, |last| last.start_sample.saturating_add(last.samples));
        let mut navigation: Vec<NavSpan> = Vec::new();
        // Snapshot timestamps delimit the sampled states. Only the final state
        // uses its recorded sample count because it has no next snapshot.
        for (i, epoch) in epochs.iter().enumerate() {
            let status = epoch.sample.nav;
            let end = epochs.get(i + 1).map_or(last_end, |next| next.start);
            if let Some(previous) = navigation
                .last_mut()
                .filter(|previous| previous.samples.end == epoch.start && previous.status == status)
            {
                previous.samples.end = end;
            } else if status != Nav::Missing && end > epoch.start {
                navigation.push(NavSpan {
                    samples: epoch.start..end,
                    status,
                });
            }
        }
        let end = last_end.max(run.samples);
        let y = std::array::from_fn(|i| {
            let (low, high) =
                Metric::ALL[i].range(epochs.iter().filter_map(|epoch| epoch.sample.values[i]));
            Span::new(f64::from(low), f64::from(high))
        });
        Self {
            epochs,
            navigation,
            rate,
            full: Span::new(0.0, (end as f64 / rate).max(1.0 / rate)),
            y,
        }
    }

    fn time(&self, sample: usize) -> f64 {
        sample as f64 / self.rate
    }

    fn nearest(&self, x: Span, time: f64) -> Option<usize> {
        nearest_sample(&self.epochs, x, time, |epoch| self.time(epoch.start))
    }

    fn points(
        &self,
        lane: usize,
        x: Span,
        draw: Range<usize>,
    ) -> impl Iterator<Item = Option<[f64; 2]>> + '_ {
        // The receiver intentionally skips input blocks when saving snapshots.
        // Missing values and recorded lock transitions break the trace.
        draw.flat_map(move |i| {
            let epoch = &self.epochs[i];
            let point = epoch.sample.values[lane].map(|v| {
                [
                    x.fraction(self.time(epoch.start)),
                    self.y[lane].fraction(f64::from(v)),
                ]
            });
            [
                (epoch.loss || epoch.reacquisition).then_some(None),
                Some(point),
            ]
            .into_iter()
            .flatten()
        })
    }
}

pub(in crate::workbench::diagnostics) fn toggle(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
) -> El {
    let active = state.diagnostics.single_tracking.active && state.focus_prn.is_some();
    let disabled = state.focus_prn.is_none();
    icon_button(
        t,
        state.control_key(TOGGLE),
        if active {
            "Return to multi-satellite tracking"
        } else if disabled {
            "Select a satellite to open single-satellite tracking"
        } else {
            "Open single-satellite tracking"
        },
        if active {
            Icon::Close
        } else {
            Icon::SingleTracking
        },
        active,
        disabled,
    )
    .checked(active)
    .on_press_tx(|s: &mut State, tx| toggle_mode(s, tx, false))
    .on_key(|s: &mut State, event, tx| {
        let activate =
            event.key == Key::Enter || matches!(&event.key, Key::Text(text) if text == " ");
        if activate {
            toggle_mode(s, tx, true);
        }
        activate
    })
}

fn toggle_mode(state: &mut State, tx: &mut Tx, keyboard: bool) {
    if state.focus_prn.is_some() {
        state.navigate(|s| {
            s.diagnostics
                .set_single_tracking(!s.diagnostics.single_tracking.active)
        });
        tx.focus_when_shown(state.control_key(state.active_side(), TOGGLE), keyboard);
        tx.instant();
    }
}

pub(in crate::workbench::diagnostics) fn view(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    run: &Run,
    prn: u8,
) -> El {
    let data = Rc::new(Data::new(
        run,
        prn,
        state.shown_settings().sample_rate_hz.max(1) as f64,
    ));
    let interaction = &state.diagnostics.single_tracking;
    let height = plot_height(state);
    let own_loss = state.diagnostics.loss;
    let other = state.analysis(state.side.other());
    let comparison_loss = state.split().then_some(other.diagnostics.loss).flatten();
    let review = own_loss.or(comparison_loss).and_then(|loss| {
        let evidence = loss.evidence(run)?;
        let [lo, hi] = loss.interval(run, &evidence, data.rate);
        Some((
            loss,
            evidence,
            Span::checked(lo.max(data.full.low), hi.min(data.full.high)),
        ))
    });
    let x = interaction
        .x
        .or_else(|| review.as_ref().and_then(|(_, _, span)| *span))
        .unwrap_or(data.full);
    let ink = satellite_color(prn, t);
    let readout = Rc::new(Readout::default());
    readout.update(&data, x, state);

    let zoom_button = |key, title, icon, factor: Option<f64>| {
        let data = Rc::clone(&data);
        icon_button(t, key, title, icon, false, false).on_press(move |s: &mut State| {
            let anchor = data.epochs.get(s.cursor()).map_or(0.5, |epoch| {
                let time = data.time(epoch.start);
                if x.contains(time) {
                    x.fraction(time)
                } else {
                    0.5
                }
            });
            let interaction = &mut s.diagnostics.single_tracking;
            interaction.clear_pointer();
            interaction.x = factor.and_then(|factor| zoom(&data, x, anchor, factor));
        })
    };
    let header = row()
        .center_y()
        .justify_between()
        .flex_wrap()
        .gap(RELATED_GAP)
        .child(
            row()
                .center_y()
                .gap(RELATED_GAP)
                .child(
                    label("Single-satellite tracking", TITLE, t.ink).key("tracking-single-title"),
                )
                .child(label(format!("G{prn:02}"), TITLE, ink).key("tracking-single-prn-value")),
        )
        .child(
            row()
                .center_y()
                .gap(SECTION_GAP)
                .child(
                    readout_label(&readout.time, "tracking-single-time-value", t)
                        .w(124.0)
                        .align(Align::End),
                )
                .child(
                    row()
                        .center_y()
                        .gap(CONTROL_GAP)
                        .child(zoom_button(
                            "tracking-single-zoom-in",
                            "Zoom in on time",
                            Icon::Plus,
                            Some(0.5),
                        ))
                        .child(zoom_button(
                            "tracking-single-zoom-out",
                            "Zoom out on time",
                            Icon::Minus,
                            Some(2.0),
                        ))
                        .child(zoom_button(
                            "tracking-single-reset",
                            "Reset chart view",
                            Icon::Reset,
                            None,
                        )),
                )
                .child(toggle(state, t)),
        );
    let reported = locked::prns(&run.epochs);
    let prns: Vec<_> = (0..=u8::MAX)
        .filter(|&id| reported[usize::from(id)] || id == prn)
        .collect();
    let labels = metric_labels(&data, &readout, lane_height(height), t, ink).child(
        col()
            .h(NAV_LANE)
            .justify_center()
            .child(label("Navigation", MONO, t.muted))
            .child(
                readout_label(&readout.nav, "tracking-single-nav-value", t)
                    .w_full()
                    .h(15.0),
            )
            .child(
                readout_label(&readout.nav_detail, "tracking-single-nav-detail", t)
                    .w_full()
                    .h(15.0),
            ),
    );
    let ticks = axis::x_labels(
        t,
        x,
        interaction.rect[2],
        |i| format!("tracking-single-tick-{i}"),
        |time, step| format!("{} s", axis::number(time, step)),
    );
    let plot_data = Rc::clone(&data);
    let empty = if !reported[usize::from(prn)] {
        Some("No confirmed lock for this satellite in this run")
    } else if !data
        .epochs
        .iter()
        .any(|epoch| epoch.sample.values.iter().any(Option::is_some))
    {
        Some("No measurements saved during confirmed lock")
    } else {
        None
    };
    let canvas = canvas_with(move |size, _| plot(&plot_data, x, size, ink, t))
        .key("tracking-single-canvas")
        .h(height)
        .min_w(0.0)
        .grow(1.0)
        .clip_soft(0.0)
        .child(readout.crosshair(t))
        .children(empty.map(|message| {
            row()
                .pin(
                    Some(RELATED_GAP),
                    Some(PLOT_PAD + CONTROL_GAP),
                    Some(RELATED_GAP),
                    None,
                )
                .inert()
                .center()
                .padding(CONTROL_GAP)
                .fill(t.field.alpha(0.94))
                .child(
                    label(message, UI_DETAIL, t.muted)
                        .key("tracking-single-no-locked-data")
                        .wrap(),
                )
        }));
    let canvas = bind(canvas, data, readout, x, t, state.side);
    let plot = col()
        .min_w(0.0)
        .gap(CONTROL_GAP)
        .child(row().gap(RELATED_GAP).child(labels).child(canvas))
        .child(
            row()
                .gap(RELATED_GAP)
                .child(el().w(AXIS).min_w(AXIS))
                .child(ticks),
        );
    card(t, "tracking-single-panel")
        .gap(if own_loss.is_some() {
            RELATED_GAP
        } else {
            SECTION_GAP
        })
        .children(review.filter(|(loss, _, _)| Some(*loss) == own_loss).map(
            |(loss, evidence, _)| crate::workbench::loss_view::view(state, t, run, loss, &evidence),
        ))
        .child(col().gap(RELATED_GAP).child(header).child(prn_chips(
            state.side,
            Some(prn),
            t,
            "tracking-single-prn",
            &prns,
            |id| satellite_color(id, t),
        )))
        .child(col().gap(RELATED_GAP).child(plot).child(legend(t)))
}

fn lane_height(height: f32) -> f32 {
    (height - NAV_LANE).max(0.0) / KEYS.len() as f32
}

fn metric_labels(data: &Data, readout: &Readout, lane: f32, t: Theme, ink: Color) -> El {
    let mut labels = col().w(AXIS).min_w(AXIS);
    for (i, metric) in Metric::ALL.into_iter().enumerate() {
        let y = data.y[i];
        labels = labels.child(
            row()
                .h(lane)
                .gap(CONTROL_GAP)
                .child(
                    col()
                        .justify_center()
                        .gap(CONTROL_GAP)
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            label(metric.label(), MONO, t.muted)
                                .key(format!("tracking-single-{}-label", KEYS[i]))
                                .truncate(),
                        )
                        .child(
                            row()
                                .gap(CONTROL_GAP)
                                .center_y()
                                .child(
                                    readout_label(
                                        &readout.values[i],
                                        &format!("tracking-single-{}-value", KEYS[i]),
                                        Theme { ink, ..t },
                                    )
                                    .w(49.0)
                                    .min_w(49.0),
                                )
                                .child(label(metric.unit(), MONO, t.quiet)),
                        ),
                )
                .child(axis::y_labels(
                    t,
                    y,
                    48.0,
                    lane,
                    Some(["max", "min"].map(|edge| format!("tracking-single-{}-{edge}", KEYS[i]))),
                )),
        );
    }
    labels
}

fn legend(t: Theme) -> El {
    let mut legend = row()
        .center_y()
        .flex_wrap()
        .gap(RELATED_GAP)
        .key("tracking-single-nav-legend");
    for status in [
        Nav::Unlocked,
        Nav::Lost,
        Nav::NoNavigation,
        Nav::Bits,
        Nav::Subframes,
        Nav::Ephemeris,
    ] {
        let (height, ink) = status.style(t);
        legend = legend.child(
            row()
                .center_y()
                .gap(CONTROL_GAP)
                .child(
                    el().w(9.0)
                        .h(height * 0.45)
                        .fill(ink)
                        .radius(if status == Nav::Ephemeris { 4.5 } else { 1.0 }),
                )
                .child(label(status.label(), MONO, t.muted)),
        );
    }
    legend.child(
        row()
            .center_y()
            .gap(CONTROL_GAP)
            .child(Icon::Next.draw(11.0, t.cyan))
            .child(label("Lock restored", MONO, t.muted)),
    )
}

fn readout_label(text: &LiveText, key: &str, t: Theme) -> El {
    literal(text.get().as_ref(), MONO, t.ink)
        .key(key)
        .truncate()
        .live_text(text)
}

struct Readout {
    time: LiveText,
    values: [LiveText; 4],
    nav: LiveText,
    nav_detail: LiveText,
    vertical: Live<[f32; 2]>,
    points: [Live<[f32; 2]>; 4],
    point_opacity: [Live<f32>; 4],
    cursor_visible: Live<f32>,
    hover_visible: Live<f32>,
}

impl Default for Readout {
    fn default() -> Self {
        Self {
            time: LiveText::new("—"),
            values: std::array::from_fn(|_| LiveText::new("—")),
            nav: LiveText::new("—"),
            nav_detail: LiveText::new(""),
            vertical: Live::new([0.0; 2]),
            points: std::array::from_fn(|_| Live::new([0.0; 2])),
            point_opacity: std::array::from_fn(|_| Live::new(0.0)),
            cursor_visible: Live::new(0.0),
            hover_visible: Live::new(0.0),
        }
    }
}

impl Readout {
    fn update(&self, data: &Data, x: Span, state: &crate::workspace::Analysis<'_>) {
        let interaction = &state.diagnostics.single_tracking;
        let pointer = interaction.pointer.filter(|point| {
            point.width > 2.0 * PLOT_PAD
                && point.height > 0.0
                && (0.0..=point.width).contains(&point.x)
                && (0.0..=point.height).contains(&point.y)
        });
        let index = if let Some(point) = pointer {
            data.nearest(x, x.at(fraction(point.x, point.width)))
        } else {
            Some(state.cursor())
        };
        let epoch = index.and_then(|i| data.epochs.get(i));
        let time = epoch.map(|epoch| data.time(epoch.start));
        self.time.set(time.map_or_else(|| "—".into(), time_text));
        let sample = epoch.map_or_else(Sample::default, |epoch| epoch.sample);
        for (i, value) in sample.values.into_iter().enumerate() {
            self.values[i].set(value_text(value.map(f64::from), DECIMALS[i]));
        }
        self.nav
            .set(i18n::translated(state.ui.language, sample.nav.label()));
        self.nav_detail.set(sample.nav_detail());
        let width = interaction.rect[2];
        let visible = time.filter(|&time| width > 2.0 * PLOT_PAD && x.contains(time));
        self.hover_visible
            .set(f32::from(u8::from(pointer.is_some() && visible.is_some())));
        self.cursor_visible
            .set(f32::from(u8::from(pointer.is_none() && visible.is_some())));
        if let Some(time) = visible {
            self.vertical
                .set([scale_x(x.fraction(time) as f32, width), 0.0]);
        }
        let lane = lane_height(interaction.rect[3]);
        for (i, value) in sample.values.into_iter().enumerate() {
            let value = value.map(f64::from).filter(|&v| data.y[i].contains(v));
            let point = visible.zip(value);
            self.point_opacity[i].set(if point.is_some() { 1.0 } else { 0.0 });
            if let Some((time, value)) = point {
                self.points[i].set([
                    scale_x(x.fraction(time) as f32, width),
                    i as f32 * lane + scale_x((1.0 - data.y[i].fraction(value)) as f32, lane),
                ]);
            }
        }
    }

    fn crosshair(&self, t: Theme) -> El {
        let vertical = |ink, opacity: &Live<f32>| {
            el().pin(Some(0.0), Some(0.0), None, Some(0.0))
                .w(1.0)
                .fill(ink)
                .live_opacity(opacity)
                .live_offset(&self.vertical)
        };
        let mut guide = el()
            .key("tracking-single-crosshair")
            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .inert()
            .child(vertical(t.amber, &self.cursor_visible))
            .child(vertical(t.ink.alpha(0.66), &self.hover_visible));
        for (position, opacity) in self.points.iter().zip(&self.point_opacity) {
            guide = guide.child(
                el().pin(Some(-2.5), Some(-2.5), None, None)
                    .size(5.0, 5.0)
                    .radius(2.5)
                    .fill(t.ink)
                    .live_opacity(opacity)
                    .live_offset(position),
            );
        }
        guide
    }
}

fn zoom(data: &Data, x: Span, anchor: f64, factor: f64) -> Option<Span> {
    let next = x.zoom(data.full, anchor, factor, 1.0 / data.rate);
    (next.width() < data.full.width()).then_some(next)
}

fn bind(
    canvas: El,
    data: Rc<Data>,
    readout: Rc<Readout>,
    x: Span,
    t: Theme,
    side: crate::workspace::Side,
) -> El {
    let refresh = Rc::new({
        let data = Rc::clone(&data);
        move |s: &State| readout.update(&data, x, &s.analysis(side))
    });
    let layout = Rc::clone(&refresh);
    let hover = Rc::clone(&refresh);
    let zoom_data = Rc::clone(&data);
    canvas
        .cursor(Cursor::Crosshair)
        .hover_tracks_bounds()
        .focusable(true)
        .focus_ring(1.0, 0.0, t.cyan)
        .label(i18n::tr("Synchronized tracking and navigation"))
        .description(i18n::tr(
            "Drag to seek · Wheel to zoom · Shift-wheel to scroll",
        ))
        .on_pointer_move_local(move |s: &mut State, point, tx| {
            s.in_pane(side, |s| {
                let single = &mut s.diagnostics.single_tracking;
                if single.drag_origin.is_none() {
                    single.pointer = Some(Pointer {
                        x: point.x,
                        y: point.y,
                        width: point.w,
                        height: point.h,
                    });
                    hover(s);
                }
                tx.live_only();
            })
        })
        .on_layout_tx(move |s: &mut State, rect, tx| {
            s.in_pane(side, |s| {
                let single = &mut s.diagnostics.single_tracking;
                let width_changed = single.rect[2] != rect[2];
                if single.rect != rect {
                    single.rect = rect;
                    single.pointer = None;
                }
                layout(s);
                if width_changed {
                    tx.instant();
                } else {
                    tx.live_only();
                }
            })
        })
        .on_hover_change(move |s: &mut State, inside, tx| {
            s.in_pane(side, |s| {
                if !inside {
                    s.diagnostics.single_tracking.pointer = None;
                    refresh(s);
                }
                tx.live_only();
            })
        })
        .on_drag(move |s: &mut State, drag, tx| {
            if drag.phase == Phase::Down {
                if drag.w > 2.0 * PLOT_PAD && drag.h > 0.0 {
                    s.diagnostics.single_tracking.pointer = None;
                    s.diagnostics.single_tracking.drag_origin = Some(s.cursor());
                }
            } else if let Some(origin) = s.diagnostics.single_tracking.drag_origin {
                if drag.cancelled() {
                    if s.cursor() != origin {
                        s.seek(origin);
                    }
                    s.diagnostics.single_tracking.drag_origin = None;
                } else {
                    let time = x.at(fraction(drag.x, drag.w));
                    if let Some(index) = data.nearest(x, time) {
                        s.seek(index);
                    }
                    if drag.phase == Phase::Up {
                        s.diagnostics.single_tracking.drag_origin = None;
                        s.finish_seek(origin);
                    }
                }
            }
            tx.instant();
        })
        .on_wheel(move |s: &mut State, event, tx| {
            s.in_pane(side, |s| {
                let single = &mut s.diagnostics.single_tracking;
                let width = single.rect[2];
                if event.mods.shift
                    || event.touch
                    || !event.dy.is_finite()
                    || event.dy == 0.0
                    || width <= 2.0 * PLOT_PAD
                {
                    return false;
                }
                if !event.momentum && single.drag_origin.is_none() {
                    let factor = (f64::from(event.dy) / 180.0).clamp(-1.0, 1.0).exp();
                    single.x = zoom(
                        &zoom_data,
                        single.x.unwrap_or(x),
                        fraction(event.x, width),
                        factor,
                    );
                    if let Some(point) = &mut single.pointer {
                        point.x = event.x;
                        point.y = event.y;
                    }
                    tx.instant();
                } else {
                    tx.live_only();
                }
                true
            })
        })
}

fn plot(data: &Data, x: Span, [width, height]: [f32; 2], ink: Color, t: Theme) -> Shape {
    let mut shape = Shape::new();
    if width <= 2.0 * PLOT_PAD || height <= 0.0 {
        return shape;
    }
    let lane = lane_height(height);
    let nav_top = lane * 4.0;
    let to_x = |fraction| scale_x(fraction, width);
    let time_x = |time| to_x(x.fraction(time) as f32);
    for (i, y) in data.y.into_iter().enumerate() {
        shape = axis::grid(shape, t, x, Some(y), [width, i as f32 * lane, lane]);
    }
    shape = axis::grid(shape, t, x, None, [width, nav_top, height - nav_top]);
    let window = time_window(&data.epochs, x, |epoch| data.time(epoch.start));
    let draw = window.start.saturating_sub(1)..window.end.saturating_add(1).min(data.epochs.len());
    for i in 0..4 {
        let top = i as f32 * lane;
        let pixel = |[f, y]: [f64; 2]| {
            [
                to_x(f as f32),
                top + PLOT_PAD + (1.0 - y) as f32 * (lane - 2.0 * PLOT_PAD).max(0.0),
            ]
        };
        shape = paint::trace(shape, data.points(i, x, draw.clone()), pixel, 1.65, ink);
    }
    let base = (height - PLOT_PAD).max(nav_top);
    for span in &data.navigation {
        let start = data.time(span.samples.start).max(x.low);
        let end = data.time(span.samples.end).min(x.high);
        if end > start {
            let (band, tint) = span.status.style(t);
            let band = band.min(base - nav_top);
            let left = time_x(start);
            let right = time_x(end);
            shape = shape.rect([left, base - band, right - left, band], tint);
            if span.status == Nav::Ephemeris && band >= 6.0 {
                shape = shape.stroke(
                    [[left, base - band + 4.0], [right, base - band + 4.0]],
                    1.0,
                    t.field,
                );
            }
        }
    }
    for epoch in &data.epochs[window] {
        let time = data.time(epoch.start);
        let px = time_x(time);
        for (present, color, direction) in [
            (epoch.loss, t.danger, -1.0),
            (epoch.reacquisition, t.cyan, 1.0),
        ] {
            if present {
                for i in 0..=4 {
                    let top = i as f32 * lane;
                    shape = shape.stroke([[px, top + 2.0], [px, top + 10.0]], 1.5, color);
                }
                shape = shape.fill(
                    [
                        [px, nav_top],
                        [px + 5.0 * direction, nav_top],
                        [px, nav_top + 6.0],
                    ],
                    color,
                );
            }
        }
    }
    shape
}

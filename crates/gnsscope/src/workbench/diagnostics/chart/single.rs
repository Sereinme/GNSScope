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
type Refresh = dyn Fn(&State);

#[derive(Default)]
pub(in crate::workbench::diagnostics) struct Interaction {
    pub active: bool,
    x: Option<Span>,
    pointer: Option<Pointer>,
    rect: [f32; 4],
    drag_origin: Option<usize>,
    controls_height: f32,
    // Owned by the mounted canvas. A hidden compact pane must not retain its run.
    refresh: std::cell::RefCell<Option<std::rc::Weak<Refresh>>>,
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
    Suspect,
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
            Self::Suspect => "Weak tracking",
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
            Self::Suspect => (7.0, t.amber),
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
    incident: Option<Incident>,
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
            let incident = if frame.recovered(prn).is_some() {
                Some(Incident::Restored)
            } else if loss {
                Some(Incident::ConfirmedLoss)
            } else {
                epoch
                    .telemetry
                    .events
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, event)| event_prn(event) == Some(prn))
                    .filter_map(|(ordinal, _)| frame.class(ordinal))
                    .find(|class| Incident::FILTERS.contains(class))
                    .or_else(|| match sat?.channel {
                        Channel::Tracking => Some(Incident::TrialTracking),
                        Channel::Reacquiring => Some(Incident::Reacquiring),
                        _ => None,
                    })
            };
            let mut sample = Sample::at(epoch, sat, frame.interrupted(prn));
            if let Some(sat) = sat.filter(|s| locked::weak_track(&run.epochs, index, s)) {
                sample.values[Metric::Cn0 as usize] =
                    Metric::Cn0.value(sat, None).filter(|v| *v > 0.);
                sample.nav = Nav::Suspect;
            }
            epochs.push(Snapshot {
                start: epoch.start_sample,
                sample,
                loss,
                reacquisition: frame.recovered(prn).is_some(),
                incident,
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
    let button = icon_button(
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
    .checked(active);
    crate::workbench::activate_button(button, toggle_mode)
}

fn toggle_mode(state: &mut State, tx: &mut Tx) {
    if state.focus_prn.is_some() {
        state.navigate(|s| {
            s.diagnostics
                .set_single_tracking(!s.diagnostics.single_tracking.active)
        });
        tx.focus_when_shown(state.control_key(state.active_side(), TOGGLE), tx.by_keys());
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
    let default_range = review
        .as_ref()
        .and_then(|(_, _, span)| *span)
        .unwrap_or(data.full);
    let x = interaction.x.unwrap_or(default_range);
    let ink = satellite_color(prn, t);
    let readout = Rc::new(Readout::default());
    readout.update(&data, x, state);

    let zoom_button = |key, title, icon, factor: Option<f64>, shortcut: &'static str| {
        let data = Rc::clone(&data);
        let control =
            icon_button(t, state.control_key(key), title, icon, false, false).help_keys([shortcut]);
        crate::workbench::activate_button(control, move |s, tx| {
            zoom_at_cursor(s, &data, x, factor);
            let next = s.diagnostics.single_tracking.x.unwrap_or(default_range);
            if factor.is_none() || next == data.full {
                tx.focus(
                    s.control_key(s.active_side(), "tracking-single-zoom-in"),
                    tx.by_keys(),
                );
            }
        })
    };
    let reported = locked::prns(&run.epochs);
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
                    crate::workbench::section_title(
                        t,
                        Icon::SingleTracking,
                        "Single-satellite tracking",
                    )
                    .key("tracking-single-title"),
                )
                .child(label(format!("G{prn:02}"), TITLE, ink).key("tracking-single-prn-value")),
        )
        .child(
            row()
                .center_y()
                .gap(SECTION_GAP)
                .child(
                    readout_label(&readout.time, "tracking-single-time-value", t)
                        .w(if own_loss.is_some() { 124.0 } else { 92.0 })
                        .align(Align::End),
                )
                .child(
                    row()
                        .center_y()
                        .gap(CONTROL_GAP)
                        .children(own_loss.is_none().then(|| {
                            let peers: Vec<_> = (1..=32)
                                .filter(|&id| id != prn && reported[usize::from(id)])
                                .collect();
                            crate::workbench::loss_view::compare_button(state, t, &peers)
                        }))
                        // Review starts at the incident. Zooming out may show the
                        // entire run, where reset still returns to the incident.
                        .children((x != default_range).then(|| {
                            zoom_button(
                                "tracking-single-reset",
                                "Reset chart view",
                                Icon::Reset,
                                None,
                                "0",
                            )
                        }))
                        .children((x != data.full).then(|| {
                            zoom_button(
                                "tracking-single-zoom-out",
                                "Zoom out on time",
                                Icon::Minus,
                                Some(2.0),
                                "−",
                            )
                        }))
                        .child(zoom_button(
                            "tracking-single-zoom-in",
                            "Zoom in on time",
                            Icon::Plus,
                            Some(0.5),
                            "+",
                        )),
                )
                .child(toggle(state, t)),
        );
    let prns: Vec<_> = (0..=u8::MAX)
        .filter(|&id| reported[usize::from(id)] || id == prn)
        .collect();
    let labels = metric_labels(&data, &readout, lane_height(height), t, ink).child(
        col()
            .h(NAV_LANE)
            .justify_center()
            .child(readout_label(&readout.status, "tracking-single-status", t))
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
                    crate::workbench::empty_message(t, message)
                        .key("tracking-single-no-locked-data"),
                )
        }));
    let legend = legend(t, &data);
    let canvas = bind(canvas, data, readout, x, t, state);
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
    // Only the chart's controls consume its vertical budget. The correlation
    // peak is a separate section, possibly below this panel on narrow panes.
    let side = state.side;
    card("tracking-single-panel")
        .on_layout_tx(move |s: &mut State, [_, _, _, panel_height], tx| {
            s.in_pane(side, |s| {
                s.diagnostics
                    .single_tracking
                    .measure_controls(panel_height - height, tx);
            });
        })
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
        .child(col().gap(RELATED_GAP).child(plot).children(legend))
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
                                .child(
                                    label(metric.unit(), MONO, t.quiet)
                                        .key(format!("tracking-single-{}-unit", KEYS[i])),
                                ),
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

fn legend(t: Theme, data: &Data) -> Option<El> {
    // Keep the key stable during zoom and playback, using only states recorded for this PRN.
    let restored = data.epochs.iter().any(|epoch| epoch.reacquisition);
    if data.navigation.is_empty() && !restored {
        return None;
    }
    let caption = |full: &str, short: &str| {
        if t.stacked() && full != short {
            label(short, UI_DETAIL, t.muted).help(i18n::tr(full))
        } else {
            label(full, UI_DETAIL, t.muted)
        }
    };
    let mut legend = row()
        .center_y()
        .flex_wrap()
        .gap(RELATED_GAP)
        .key("tracking-single-nav-legend");
    for status in [
        Nav::Unlocked,
        Nav::Suspect,
        Nav::Lost,
        Nav::NoNavigation,
        Nav::Bits,
        Nav::Subframes,
        Nav::Ephemeris,
    ] {
        if !data.navigation.iter().any(|span| span.status == status) {
            continue;
        }
        let (height, ink) = status.style(t);
        let short = match status {
            Nav::Unlocked => "Unconfirmed",
            Nav::Lost => "Lost",
            Nav::NoNavigation => "No NAV",
            _ => status.label(),
        };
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
                .child(caption(status.label(), short)),
        );
    }
    Some(legend.children(restored.then(|| {
        row()
            .key("tracking-single-restored")
            .center_y()
            .gap(CONTROL_GAP)
            .child(Icon::Next.draw(11.0, t.cyan))
            .child(caption("Lock restored", "Restored"))
    })))
}

fn readout_label(text: &LiveText, key: &str, t: Theme) -> El {
    literal(text.get().as_ref(), MONO, t.ink)
        .key(key)
        .truncate()
        .live_text(text)
}

struct Readout {
    status: LiveText,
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
            status: LiveText::new(""),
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
        let peer = state.analysis(state.side.other());
        let pointer = interaction
            .pointer
            .or_else(|| {
                linked(state)
                    .then_some(peer.diagnostics.single_tracking.pointer)
                    .flatten()
            })
            .filter(|point| {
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
        let title = epoch
            .and_then(|e| e.incident)
            .map_or("Navigation", Incident::short);
        self.status.set(i18n::translated(state.ui.language, title));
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
            .child(vertical(t.amber, &self.cursor_visible).key("tracking-single-cursor"))
            .child(vertical(t.ink.alpha(0.66), &self.hover_visible).key("tracking-single-preview"));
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

fn zoom(data: &Data, x: Span, anchor: f64, factor: f64) -> Span {
    // Full recording and reset-to-incident are distinct views during review.
    x.zoom(data.full, anchor, factor, 1.0 / data.rate)
}

fn linked(pane: &crate::workspace::Analysis<'_>) -> bool {
    let other = pane.analysis(pane.side.other());
    pane.split()
        && pane.diagnostics.single_tracking()
        && other.diagnostics.single_tracking()
        && !(pane.diagnostics.loss.is_some() && other.diagnostics.loss.is_some())
}

pub(in crate::workbench::diagnostics) fn sync_peer(s: &mut State) {
    let side = s.active_side();
    if linked(&s.analysis(side)) {
        let x = s.diagnostics.single_tracking.x;
        let peer = &mut s.pane_diagnostics_mut(side.other()).single_tracking;
        peer.x = x;
        peer.clear_pointer();
    }
}

fn zoom_at_cursor(s: &mut State, data: &Data, x: Span, factor: Option<f64>) {
    let anchor = data
        .epochs
        .get(s.cursor())
        .map(|epoch| data.time(epoch.start))
        .filter(|&time| x.contains(time))
        .map_or(0.5, |time| x.fraction(time));
    let interaction = &mut s.diagnostics.single_tracking;
    interaction.clear_pointer();
    interaction.x = factor.map(|factor| zoom(data, x, anchor, factor));
    sync_peer(s);
}

fn bind(
    canvas: El,
    data: Rc<Data>,
    readout: Rc<Readout>,
    x: Span,
    t: Theme,
    state: &crate::workspace::Analysis<'_>,
) -> El {
    let side = state.side;
    let refresh: Rc<Refresh> = Rc::new({
        let data = Rc::clone(&data);
        move |s: &State| readout.update(&data, x, &s.analysis(side))
    });
    // A zoom can replace the live labels without changing the canvas bounds.
    state
        .diagnostics
        .single_tracking
        .refresh
        .replace(Some(Rc::downgrade(&refresh)));
    let layout = Rc::clone(&refresh);
    let both = move |s: &State| {
        refresh(s);
        if linked(&s.analysis(side))
            && let Some(peer) = s
                .analysis(side.other())
                .diagnostics
                .single_tracking
                .refresh
                .borrow()
                .as_ref()
                .and_then(std::rc::Weak::upgrade)
        {
            peer(s);
        }
    };
    let hover = both.clone();
    let zoom_data = Rc::clone(&data);
    let keyboard_data = Rc::clone(&data);
    canvas
        .cursor(Cursor::Crosshair)
        .hover_tracks_bounds()
        .focusable(true)
        .focus_ring(1.0, 0.0, t.cyan)
        .label(i18n::tr("Synchronized tracking and navigation"))
        .description(i18n::tr(
            "Drag to seek · Wheel to zoom · Shift-wheel to scroll",
        ))
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.mods.cmd || event.mods.ctrl || event.mods.alt {
                return false;
            }
            let Key::Text(key) = &event.key else {
                return false;
            };
            let factor = match key.as_str() {
                "+" | "=" => Some(0.5),
                "-" | "−" => Some(2.),
                "0" => None,
                _ => return false,
            };
            s.in_pane(side, |s| zoom_at_cursor(s, &keyboard_data, x, factor));
            tx.instant();
            true
        })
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
                    both(s);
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
                    single.x = Some(zoom(
                        &zoom_data,
                        single.x.unwrap_or(x),
                        fraction(event.x, width),
                        factor,
                    ));
                    if let Some(point) = &mut single.pointer {
                        point.x = event.x;
                        point.y = event.y;
                    }
                    sync_peer(s);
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
        // Mark failed trials and detections separately from the lock boundaries.
        let y = nav_top + 5.;
        match epoch.incident {
            Some(Incident::TrialFailed) => {
                shape = shape
                    .stroke([[px - 3., y - 3.], [px + 3., y + 3.]], 1.5, t.amber)
                    .stroke([[px - 3., y + 3.], [px + 3., y - 3.]], 1.5, t.amber);
            }
            Some(Incident::ReacquisitionDetected) => {
                shape = shape.stroke(
                    [
                        [px, y - 4.],
                        [px + 4., y],
                        [px, y + 4.],
                        [px - 4., y],
                        [px, y - 4.],
                    ],
                    1.5,
                    t.cyan,
                );
            }
            _ => {}
        }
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

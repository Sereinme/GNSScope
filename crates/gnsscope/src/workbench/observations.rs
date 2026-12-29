//! GNSS Overview and the full Observations table.
//!
//! Overview combines a sky view, ENU trajectory, PVT readout,
//! per-satellite C/N₀ history and a sortable
//! satellite table. Everything is derived from the recorded epochs of the
//! displayed run; a value the receiver did not report is shown as "—", never
//! substituted.

use super::{
    CAPTION, GROUP_GAP, ITEM_GAP, Icon, MONO, NAV_DETAIL, PANEL_INSET, RELATED_GAP, SECTION_RULE,
    TITLE, Theme, analysis_section, dot, heading, label, locked, section_pair, section_stack,
};
use crate::State;
use crate::receiver::{Epoch, Run};
use crate::telemetry::{Channel, Position, Satellite};
use data::{History, Track};
use rune::tok::TextStyle;
use rune::{Align, Color, El, col, el, row};
use std::sync::Arc;

mod data;
mod enu;
mod history;
mod observation_history;
mod pvt;
mod sats;
mod sky;

const HEAD: TextStyle = TITLE;
const VALUE: TextStyle = TextStyle::new(13., 530.).features("'tnum' 1");
const DEFAULT_PLOT_HEIGHT: f32 = 196.0;
const MIN_PLOT_HEIGHT: f32 = 168.0;
const MAX_PLOT_HEIGHT: f32 = 240.0;
const SKY_LEGEND_WIDTH: f32 = 150.0;
const SKY_LEGEND_GAP: f32 = 16.0;
const WIDE_COLUMN: f32 = 430.0;
const NARROW_COLUMN: f32 = 392.0;
const READING_HEIGHT: f32 = 18.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Mode {
    /// One independent micro-curve per satellite.
    #[default]
    Rows,
    /// All curves on one shared chart.
    Overlay,
    /// Cursor value per satellite as horizontal bars.
    Bars,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SortKey {
    #[default]
    Prn,
    Cn0,
    Doppler,
    Range,
    Azimuth,
    Elevation,
    Used,
    Mean,
    Peak,
    Seen,
}

/// Interaction and measurement state owned by the Overview.
#[derive(Default)]
pub(crate) struct OverviewState {
    mode: Mode,
    sort: SortKey,
    descending: bool,
    /// Last laid-out widths (px); `0.0` until the first layout pass.
    page: f32,
    enu: f32,
    history: f32,
    cache: std::cell::RefCell<Option<Summary>>,
}

// Only immutable completed runs have a stable identity. The cursor, selection,
// layout and palette never affect these derivations. Keep one run per pane.
#[derive(Clone)]
struct Summary {
    id: Option<i64>,
    times: Arc<Vec<f32>>,
    telemetry: bool,
    hist: Arc<History>,
    track: Arc<Track>,
}

impl OverviewState {
    fn summary(&self, id: Option<i64>, epochs: &[Epoch], per_ms: f64) -> Summary {
        let mut cache = self.cache.borrow_mut();
        if let Some(data) = cache.as_ref()
            && data.id == id
            && data.times.len() == epochs.len()
        {
            return data.clone();
        }
        let data = Summary {
            id,
            times: Arc::new(
                epochs
                    .iter()
                    .map(|e| (e.start_sample as f64 / per_ms) as f32)
                    .collect(),
            ),
            telemetry: epochs
                .iter()
                .any(|e| !e.telemetry.satellites.is_empty() || e.telemetry.position.is_some()),
            hist: Arc::new(History::new(epochs)),
            track: Arc::new(Track::new(epochs)),
        };
        *cache = id.map(|_| data.clone());
        data
    }
}

#[test]
fn summary_only_reuses_the_selected_immutable_record() {
    let state = OverviewState::default();
    let a = state.summary(Some(1), &[], 1.);
    assert!(Arc::ptr_eq(&a.hist, &state.summary(Some(1), &[], 1.).hist));
    assert!(!Arc::ptr_eq(&a.hist, &state.summary(Some(2), &[], 1.).hist));
    let live = state.summary(None, &[], 1.);
    assert!(!Arc::ptr_eq(
        &live.track,
        &state.summary(None, &[], 1.).track
    ));
}

pub(super) fn view(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    stacked: bool,
    viewport_height: Option<f32>,
) -> El {
    let m = Model::new(state, t);
    let page = m.page;
    let left = if page >= 920.0 {
        WIDE_COLUMN
    } else {
        NARROW_COLUMN
    };
    let window_height = state.workbench_size.map_or(900.0, |[_, height]| height);
    // Reserve room for the satellite table at standard height. Taller windows
    // give some of the additional space to the plots.
    let plot_height = (DEFAULT_PLOT_HEIGHT + (window_height - 900.0) * 0.22)
        .clamp(MIN_PLOT_HEIGHT, MAX_PLOT_HEIGHT);
    let sky_width = if stacked { page } else { left } - 2.0 * PANEL_INSET;
    let room_beside_legend = sky_width - SKY_LEGEND_WIDTH - SKY_LEGEND_GAP;
    // The summary, heading and top inset precede the plot in compact mode.
    let sky_room = viewport_height.unwrap_or(window_height)
        - 89.
        - SECTION_RULE
        - PANEL_INSET
        - 20.
        - RELATED_GAP
        - ITEM_GAP;
    let sky_plot = if !stacked {
        plot_height.min(room_beside_legend)
    } else if room_beside_legend >= plot_height {
        room_beside_legend.min(sky_room.clamp(plot_height, plot_height + 40.))
    } else {
        sky_width.clamp(MIN_PLOT_HEIGHT, plot_height)
    };
    let sky = sky::view(&m, sky_plot);
    let enu = enu::view(&m, if stacked { plot_height } else { sky_plot });
    let pvt = pvt::view(&m);
    let history_width = if stacked {
        page
    } else {
        page - left - SECTION_RULE
    } - 2. * PANEL_INSET;
    let history = history::view(&m, stacked, history_width);
    let table = sats::view(state, &m, false);
    let root = if stacked {
        // The PVT and C/N₀ panels are below the fold in a single column.
        section_stack(
            t,
            [
                metrics(&m, sky_room < plot_height),
                sky,
                enu,
                pvt,
                history,
                table,
            ],
        )
    } else {
        let pair =
            |a: El, b: El| section_pair(t, a.w(left).min_w(left).grow(0.0), b.min_w(0.0).grow(1.0));
        section_stack(t, [pair(sky, enu), pair(pvt, history), table])
    };
    root.key("overview")
        .w_full()
        .on_layout(measure_page(state.side))
}

/// Current observations and the corresponding history for the shared selection.
pub(super) fn table(state: &crate::workspace::Analysis<'_>, t: Theme) -> El {
    let m = Model::new(state, t);
    section_stack(
        t,
        [
            sats::view(state, &m, true),
            observation_history::view(state, &m),
        ],
    )
    .w_full()
    .on_layout(measure_page(state.side))
}

fn measure_page(side: crate::workspace::Side) -> impl Fn(&mut State, [f32; 4]) {
    move |state, rect| state.in_pane(side, |s| s.overview.page = rect[2])
}

/// Everything a panel needs, derived once per build.
struct Model<'a> {
    side: crate::workspace::Side,
    t: Theme,
    epochs: &'a [Epoch],
    has_run: bool,
    /// Epoch start times in milliseconds.
    times: Arc<Vec<f32>>,
    duration: f32,
    cursor: usize,
    focus: Option<u8>,
    cn0_focus: super::SatelliteFocus,
    mode: Mode,
    sort: SortKey,
    descending: bool,
    sats: Vec<&'a Satellite>,
    lost_at_cursor: [bool; 256],
    fix: Option<&'a Position>,
    /// False for runs saved before per-epoch telemetry existed.
    telemetry: bool,
    hist: Arc<History>,
    track: Arc<Track>,
    page: f32,
    enu_width: f32,
    hist_width: f32,
}

impl<'a> Model<'a> {
    fn new(state: &crate::workspace::Analysis<'a>, t: Theme) -> Self {
        let run: Option<&Run> = state.shared().display_run();
        let settings = state.shown_settings();
        let epochs: &[Epoch] = run.map_or(&[][..], |run| run.epochs.as_slice());
        let per_ms = settings.samples_per_ms().max(1) as f64;
        let Summary {
            times,
            telemetry,
            hist,
            track,
            ..
        } = state
            .overview
            .summary(state.completed_run_id(), epochs, per_ms);
        let cursor = state.cursor().min(epochs.len().saturating_sub(1));
        let telemetry_at = epochs.get(cursor).map(|epoch| &epoch.telemetry);
        let mut lost_at_cursor = [false; 256];
        if let Some(data) = telemetry_at {
            for sat in &data.satellites {
                let prn = usize::from(sat.prn);
                lost_at_cursor[prn] = sat.channel == Channel::Lost
                    && hist.first_lock[prn].is_some_and(|first| first < cursor);
            }
        }
        // During processing the input counter can be a whole reporting stride
        // ahead of the newest snapshot. End the live plot at that snapshot,
        // including while paused or inspecting an earlier epoch.
        let duration = if state.busy() && matches!(state.selection, crate::Selection::Latest) {
            times.last().copied().unwrap_or_default().max(1.)
        } else {
            run.map_or(1, |run| run.duration_ms(settings)).max(1) as f32
        };
        let overview = &state.overview;
        let page = if overview.page > 1.0 {
            overview.page
        } else {
            t.content_width.max(320.0)
        };
        Self {
            side: state.side,
            t,
            epochs,
            has_run: !epochs.is_empty(),
            times,
            duration,
            cursor,
            focus: state
                .focus_prn
                .filter(|&prn| hist.first_lock[usize::from(prn)].is_some()),
            cn0_focus: super::SatelliteFocus(
                state.focus_prn.filter(|&prn| hist.index(prn).is_some()),
            ),
            mode: overview.mode,
            sort: overview.sort,
            descending: overview.descending,
            sats: telemetry_at
                .into_iter()
                .flat_map(|data| locked::satellites(&data.satellites))
                .collect(),
            lost_at_cursor,
            fix: telemetry_at.and_then(|data| data.position.as_ref()),
            telemetry,
            hist,
            track,
            page,
            enu_width: if overview.enu > 1.0 {
                overview.enu
            } else {
                560.0
            },
            hist_width: if overview.history > 1.0 {
                overview.history
            } else {
                300.0
            },
        }
    }

    fn sat(&self, prn: u8) -> Option<&Satellite> {
        self.sats.iter().copied().find(|sat| sat.prn == prn)
    }

    /// History has already checked the current tap and continuous lock segment.
    /// A weak reading licenses only this value, never geometry or PVT use.
    fn weak_cn0(&self, prn: u8) -> Option<f32> {
        let value = self.hist.series[self.hist.index(prn)?].values[self.cursor]?;
        self.sat(prn).is_none().then_some(value)
    }

    /// Why a panel is empty, or `None` when data is present.
    fn missing(&self) -> Option<&'static str> {
        if !self.has_run {
            Some("NO DATA")
        } else if !self.telemetry {
            Some("NO TELEMETRY IN THIS RUN")
        } else {
            None
        }
    }

    fn missing_lock(&self) -> Option<&'static str> {
        self.missing().or_else(|| {
            self.hist
                .first_lock
                .iter()
                .all(Option::is_none)
                .then_some(locked::NO_LOCK)
        })
    }

    fn tracked(&self) -> usize {
        self.sats.len()
    }

    fn visible(&self) -> usize {
        self.sats
            .iter()
            .filter(|sat| {
                locked::angles(sat).is_some_and(|a| (0.0..=90.0).contains(&a.elevation_deg))
            })
            .count()
    }

    fn mean_cn0(&self) -> Option<f64> {
        locked::mean_cn0(&self.epochs.get(self.cursor)?.telemetry.satellites, None)
    }
}

fn tone(channel: Channel, t: Theme) -> Color {
    match channel {
        Channel::Healthy => t.cyan,
        Channel::Tracking | Channel::Suspect | Channel::Reacquiring => t.amber,
        Channel::Lost => t.danger,
        Channel::Searching | Channel::Acquiring => t.quiet,
    }
}

fn toggle_focus(state: &mut State, prn: u8, tx: &mut rune::Tx) {
    state.set_focus_prn((state.focus_prn != Some(prn)).then_some(prn));
    if state.page == crate::Page::Overview {
        history::reveal_focus(state, tx);
    }
}

fn number(value: Option<f64>, decimals: usize) -> String {
    value
        .filter(|v| v.is_finite())
        .map_or_else(|| "—".into(), |value| format!("{value:.decimals$}"))
}

fn signed(value: Option<f64>, decimals: usize) -> String {
    value
        .filter(|v| v.is_finite())
        .map_or_else(|| "—".into(), |value| format!("{value:+.decimals$}"))
}

fn clock(ms: f32) -> String {
    if ms < 1000.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{:.3} s", ms / 1000.0)
    }
}

/// Text box placed absolutely inside a sized parent.
fn tag(text: impl Into<String>, ink: Color, x: f32, y: f32, width: f32, align: Align) -> El {
    label(text, MONO, ink).w(width).align(align).absolute(x, y)
}

/// Centered empty-state message filling its parent.
fn empty(text: &str, t: Theme) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(
            super::empty_message(t, text)
                .w_full()
                .align(Align::Center)
                .fill(t.field.alpha(0.9)),
        )
}

fn kv(name: &str, value: String, ink: Color, t: Theme) -> El {
    row()
        .h(READING_HEIGHT)
        .center_y()
        .gap(RELATED_GAP)
        .child(label(name, super::READING_LABEL, t.quiet).w(72.0))
        .child(
            super::reading(t, crate::i18n::display(value), ink)
                .grow(1.0)
                .min_w(0.0)
                .align(Align::End)
                .truncate(),
        )
}

fn metrics(m: &Model, inline: bool) -> El {
    let t = m.t;
    let fix = m.fix;
    let cell = |name: &str, value: String, ink: Color| {
        let cell = if inline {
            row().center_y().justify_between()
        } else {
            col()
        };
        cell.gap(ITEM_GAP)
            .w(0.)
            .min_w(0.)
            .grow(1.0)
            .child(label(name, NAV_DETAIL, t.quiet).truncate())
            .child(label(value, VALUE, ink).truncate())
    };
    let (fix_text, fix_ink) = match fix {
        Some(fix) => (fix.kind.clone(), t.ink),
        None if m.has_run => ("No fix".into(), t.quiet),
        None => ("—".into(), t.quiet),
    };
    let counts = if m.has_run {
        let used = fix.map_or_else(|| "—".into(), |f| f.used.to_string());
        format!("{used} / {}", m.tracked())
    } else {
        "—".into()
    };
    analysis_section("overview-metrics")
        .gap(if inline { ITEM_GAP } else { RELATED_GAP })
        .py(ITEM_GAP)
        .child(
            row()
                .gap(GROUP_GAP)
                .child(cell("Fix", fix_text, fix_ink))
                .child(cell("Used / tracked", counts, t.ink))
                .child(cell("PDOP", number(fix.and_then(|f| f.pdop), 2), t.ink)),
        )
        .child(
            row()
                .gap(GROUP_GAP)
                .child(cell(
                    "Speed m/s",
                    number(fix.and_then(|f| f.speed_mps), 2),
                    t.ink,
                ))
                .child(cell(
                    "Height m",
                    number(fix.map(|f| f.altitude_m), 1),
                    t.ink,
                ))
                .child(cell("Mean C/N₀ dB-Hz", number(m.mean_cn0(), 1), t.ink)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Language;
    use crate::telemetry::{Angles, Telemetry, TrackDiag};
    use crate::{Dock, Page, Selection, Status, actions::Metric};
    use rune::{Env, Runtime};

    fn satellite(prn: u8, channel: Channel, level: f64) -> Satellite {
        Satellite {
            prn,
            channel,
            cn0: Some(level),
            doppler: None,
            pseudorange: None,
            angles: Some(Angles {
                azimuth_deg: 142.0,
                elevation_deg: 32.0,
                used: false,
            }),
        }
    }

    #[test]
    fn sky_labels_fit_their_actual_line_height_at_the_dock_breakpoint() {
        for size in [
            (540., 520.),
            (1079., 700.),
            (1080., 700.),
            (1081., 700.),
            (1568., 900.),
        ] {
            let mut state = State {
                width: size.0,
                ..State::default()
            };
            state.show_example();
            state.select(41);
            state.set_focus_prn(Some(16));
            let mut rt = Runtime::new(state, super::super::view, size, Env::default());
            rt.frame(0.25);
            rt.settle_all();
            rt.frame(0.25);
            let elements = rt.elements();
            let canvas = elements
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("sky-canvas"))
                .unwrap();
            let frame = canvas.path.rsplit_once('/').unwrap().0;
            let labels: Vec<_> = elements
                .iter()
                .filter(|e| {
                    !e.exiting
                        && e.text.is_some()
                        && e.path.rsplit_once('/').is_some_and(|(p, _)| p == frame)
                })
                .collect();
            // Eight satellites, four compass points and the two elevation rings.
            assert_eq!(labels.len(), 14, "{size:?}");
            for (i, label) in labels.iter().enumerate() {
                let [x, y, w, h] = label.rect;
                assert!(!label.text_cut && (h - 15.).abs() < 0.1);
                for other in &labels[..i] {
                    let [u, v, a, b] = other.rect;
                    assert!(
                        x + w <= u + 0.01
                            || u + a <= x + 0.01
                            || y + h <= v + 0.01
                            || v + b <= y + 0.01,
                        "{size:?} {:?} and {:?}",
                        label.text,
                        other.text
                    );
                }
            }
        }
    }

    #[test]
    fn sky_message_fits_before_the_first_lock() {
        for language in [Language::English, Language::Chinese] {
            for size in [(540., 520.), (1080., 760.), (1568., 900.)] {
                let mut state = State {
                    width: size.0,
                    ..State::default()
                };
                state.show_example();
                state.ui.language = language;
                state.select(0);
                let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                rt.frame(0.2);
                let elements = rt.elements();
                let sky = elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some("sky-lock-empty"))
                    .unwrap();
                let note = elements
                    .iter()
                    .find(|e| e.path.starts_with(&sky.path) && e.text.is_some())
                    .unwrap();
                assert!(
                    note.rect[0] >= sky.rect[0] - 0.5
                        && note.rect[0] + note.rect[2] <= sky.rect[0] + sky.rect[2] + 0.5
                );
                assert!(note.text_size.unwrap()[0] <= note.rect[2] + 0.5 && !note.text_cut);
            }
        }
    }

    #[test]
    fn stacked_overview_keeps_sky_and_three_aligned_metric_columns_in_view() {
        for language in [Language::English, Language::Chinese] {
            for size in [(540., 520.), (720., 520.), (1080., 520.), (1081., 760.)] {
                let mut state = State::default();
                state.show_example();
                state.ui.language = language;
                let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                for split in [false, true] {
                    if split {
                        rt.update(|s, _| s.open_other(Page::Overview, Some(16), false, None));
                    }
                    rt.frame(0.3);
                    rt.settle_all();
                    rt.frame(0.3);
                    let elements = rt.elements();
                    let sky = elements
                        .iter()
                        .find(|el| !el.exiting && el.key.as_deref() == Some("sky-canvas"))
                        .unwrap();
                    assert!(
                        sky.visible[3] + 0.5 >= sky.rect[3],
                        "{language:?} {size:?} split={split}: {:?} {:?}",
                        sky.rect,
                        sky.visible
                    );
                    let labels: Vec<_> = elements
                        .iter()
                        .filter(|el| {
                            !el.exiting
                                && el.path.contains("/overview-metrics/")
                                && el.text.is_some()
                        })
                        .collect();
                    assert_eq!(labels.len(), 12);
                    for column in [0, 2, 4] {
                        let first = labels[column].rect;
                        let second = labels[column + 6].rect;
                        assert_eq!(first[0], second[0]);
                        assert!(first[1] + first[3] <= second[1]);
                        assert_eq!(first[1], labels[0].rect[1]);
                        assert_eq!(second[1], labels[6].rect[1]);
                    }
                }
            }
        }
    }

    #[test]
    fn overview_keeps_two_satellite_rows_above_the_timeline_at_standard_height() {
        for language in [Language::English, Language::Chinese] {
            for (size, plot_height, dense) in [
                ((1568.0, 900.0), DEFAULT_PLOT_HEIGHT, false),
                ((1568.0, 900.0), DEFAULT_PLOT_HEIGHT, true),
                ((1728.0, 1117.0), MAX_PLOT_HEIGHT, false),
            ] {
                let mut state = State {
                    width: size.0,
                    ..State::default()
                };
                state.show_example();
                state.ui.language = language;
                let prns = if dense {
                    std::iter::once(3).chain(10..=32).collect()
                } else {
                    vec![3, 10, 16, 19, 22, 25, 26, 31, 32]
                };
                for epoch in &mut state.run.as_mut().unwrap().epochs {
                    epoch.telemetry.satellites = prns
                        .iter()
                        .map(|&prn| satellite(prn, Channel::Healthy, 40.0))
                        .collect();
                }
                let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                rt.frame(0.3);
                rt.settle_all();
                rt.frame(0.3);
                let elements = rt.elements();
                let node = |key: &str| {
                    elements
                        .iter()
                        .find(|element| !element.exiting && element.key.as_deref() == Some(key))
                        .unwrap_or_else(|| panic!("missing {key}"))
                };
                assert_eq!(node("sky-canvas").rect[3], plot_height);
                assert_eq!(node("enu-canvas").rect[3], plot_height);
                if dense {
                    assert!(node("cn0-list-scroll").scroll_axes[1]);
                    assert!(node("cn0-chart-g03").visible[3] > 0.0);
                } else {
                    assert!(node("cn0-chart-g32").visible[3] > 0.0);
                }
                let timeline_top = node("timeline-panel").rect[1];
                for key in ["sat-g03", "sat-g10"] {
                    let row = node(key);
                    assert!(
                        row.rect[1] + row.rect[3] <= timeline_top,
                        "{language:?} {size:?}: {key} is clipped"
                    );
                    assert!(
                        row.visible[3] + 0.5 >= row.rect[3],
                        "{language:?} {size:?}: {key}"
                    );
                }
            }
        }
    }

    #[test]
    fn solution_times_fit_complete_and_truncated_weeks() {
        for language in [Language::English, Language::Chinese] {
            for (page, width) in [(Page::Overview, 1269.), (Page::Position, 1461.)] {
                let mut state = State {
                    width,
                    ..State::default()
                };
                state.show_example();
                state.ui.language = language;
                state.page = page;
                let mut rt =
                    Runtime::new(state, super::super::view, (width, 1100.), Env::default());
                for truncated in [true, false] {
                    rt.update(|s, _| {
                        let cursor = s.cursor();
                        let fix = s.run.as_mut().unwrap().epochs[cursor]
                            .telemetry
                            .position
                            .as_mut()
                            .unwrap();
                        fix.gps_time = Some(604_799.999);
                        fix.gps_week = (!truncated).then_some(2047);
                        fix.gps_week_mod_1024 = truncated.then_some(1023);
                        fix.utc = None;
                    });
                    rt.frame(0.3);
                    rt.settle_all();
                    rt.frame(0.3);
                    let elements = rt.elements();
                    let verify = |path: &str, expected: &str| {
                        let text = elements
                            .iter()
                            .find(|e| {
                                !e.exiting
                                    && e.path.contains(path)
                                    && e.text.as_deref() == Some(expected)
                            })
                            .unwrap_or_else(|| panic!("missing {path} {expected}"));
                        let [w, h] = text.text_size.unwrap();
                        assert!(
                            !text.text_cut
                                && w <= text.visible[2] + 0.5
                                && h <= text.visible[3] + 0.5,
                            "{expected} needs {w} × {h}, got {:?}",
                            text.visible
                        );
                    };
                    let (week, utc) = if truncated {
                        (
                            language.choose("1023 (10-bit)", "1023 (10 位)"),
                            language.choose("Need reference week", "需参考周"),
                        )
                    } else {
                        ("2047", "2019-04-06 23:59:41.999")
                    };
                    if page == Page::Overview {
                        verify("pvt-week/", week);
                        verify("pvt-sow/", "604799.999 s");
                        verify("pvt-utc", utc);
                    } else {
                        let prefix = if truncated { "" } else { "wk " };
                        verify("position-gps/", &format!("{prefix}{week} 604799.999 s"));
                        verify("position-utc/", utc);
                    }
                }
            }
        }
    }

    #[test]
    fn history_keeps_the_pvt_height_and_table_edge_across_counts_and_modes() {
        use crate::preferences::Scheme;

        for (width, language, scheme) in [
            (540., Language::English, Scheme::Dark),
            (1269., Language::English, Scheme::Light),
            (1269., Language::Chinese, Scheme::Dark),
            (1568., Language::Chinese, Scheme::Light),
        ] {
            let mut state = State::default();
            state.show_example();
            state.ui.language = language;
            state.ui.scheme = scheme;
            let mut rt = Runtime::new(state, super::super::view, (width, 900.), Env::default());
            let mut baseline = None;
            for count in [0, 1, 8, 12, 16, 32] {
                rt.update(|s, _| {
                    let sats: Vec<_> = (1..=count)
                        .map(|prn| satellite(prn, Channel::Healthy, 40.))
                        .collect();
                    for epoch in &mut s.run.as_mut().unwrap().epochs {
                        epoch.telemetry.satellites.clone_from(&sats);
                    }
                });
                for mode in [Mode::Rows, Mode::Overlay, Mode::Bars] {
                    rt.update(|s, _| s.overview.mode = mode);
                    rt.frame(0.3);
                    rt.settle_all();
                    rt.frame(0.3);
                    let elements = rt.elements();
                    let rect = |key: &str| {
                        elements
                            .iter()
                            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                            .unwrap_or_else(|| panic!("missing {key}"))
                            .rect
                    };
                    let pvt = rect("pvt-panel");
                    let panel = rect("cn0-panel");
                    let table = rect("satellites-panel");
                    let body = rect("cn0-body");
                    let case = format!("{width} {language:?}, {count} PRNs, {mode:?}");
                    assert_eq!(body[3], pvt::BODY_HEIGHT, "{case}");
                    assert_eq!(panel[3], pvt[3], "{case}");
                    assert_eq!(
                        body[1] + body[3] + PANEL_INSET,
                        panel[1] + panel[3],
                        "{case}"
                    );
                    assert_eq!(panel[1] + panel[3] + SECTION_RULE, table[1], "{case}");
                    if width == 540. {
                        assert_eq!(pvt[1] + pvt[3] + SECTION_RULE, panel[1], "{case}");
                    } else {
                        assert_eq!(pvt[1], panel[1], "{case}");
                    }
                    assert_eq!(*baseline.get_or_insert(table[1]), table[1], "{case}");
                    if count > 0 {
                        let last = if mode == Mode::Overlay {
                            "chip"
                        } else {
                            "label"
                        };
                        let end = rect(&format!("cn0-{last}-g{count:02}"));
                        let overflow = end[1] + end[3] > body[1] + body[3] + 0.5;
                        assert_eq!(rt.find("cn0-next").is_some(), overflow, "{case}");
                    }
                }
            }
        }
    }

    #[test]
    fn paging_shows_every_prn_and_keeps_the_selection_through_mode_changes() {
        let mut state = State::default();
        state.show_example();
        for epoch in &mut state.run.as_mut().unwrap().epochs {
            epoch.telemetry.satellites = (1..=32)
                .map(|prn| satellite(prn, Channel::Healthy, 40.))
                .collect();
        }
        let mut rt = Runtime::new(state, super::super::view, (1269., 900.), Env::default());
        let settle = |rt: &mut Runtime<State>| {
            rt.frame(0.3);
            rt.settle_all();
            rt.frame(0.3);
        };
        let tap = |rt: &mut Runtime<State>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.pointer_leave();
            settle(rt);
        };
        settle(&mut rt);
        let rect = |rt: &Runtime<State>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                .unwrap()
                .rect
        };
        let fixed = |rt: &Runtime<State>| {
            ["pvt-panel", "satellites-panel", "timeline-panel"].map(|k| rect(rt, k))
        };
        let before = fixed(&rt);
        let cursor = rt.state.cursor();
        for (mode, prefix) in [("rows", "label"), ("overlay", "chip"), ("bars", "label")] {
            tap(&mut rt, &format!("cn0-mode-{mode}"));
            let axis = rect(&rt, "cn0-axis");
            let [x, y, w, h] = rect(&rt, "cn0-list-scroll");
            let visible = |rt: &Runtime<State>| {
                rt.elements()
                    .into_iter()
                    .filter(|e| !e.exiting && e.visible[3] >= e.rect[3] - 0.1)
                    .filter_map(|e| {
                        e.key?
                            .strip_prefix(&format!("cn0-{prefix}-g"))?
                            .parse::<u8>()
                            .ok()
                    })
                    .collect::<std::collections::BTreeSet<_>>()
            };
            if rt.state.focus_prn.is_some() {
                assert!(visible(&rt).contains(&32), "{mode}");
                tap(&mut rt, &format!("cn0-{prefix}-g32"));
                assert_eq!(rt.state.focus_prn, None);
            }
            rt.wheel(x + w / 2., y + h / 2., 1000.);
            settle(&mut rt);
            let mut seen = visible(&rt);
            assert!(seen.contains(&1), "{mode} {seen:?}");
            for _ in 0..4 {
                if seen.contains(&32) {
                    break;
                }
                tap(&mut rt, "cn0-next");
                seen.extend(visible(&rt));
            }
            assert_eq!(seen, (1..=32).collect(), "{mode}");
            tap(&mut rt, "cn0-prev");
            assert!(!visible(&rt).contains(&32), "{mode}");
            rt.wheel(x + w / 2., y + h / 2., -1000.);
            settle(&mut rt);
            assert!(visible(&rt).contains(&32), "{mode}");
            assert_eq!(rect(&rt, "cn0-axis"), axis);
            assert_eq!(fixed(&rt), before);
            tap(&mut rt, &format!("cn0-{prefix}-g32"));
            assert_eq!(rt.state.focus_prn, Some(32));
            assert_eq!(rt.state.cursor(), cursor);
            assert_eq!(fixed(&rt), before);
            tap(&mut rt, "sat-g01");
            assert!(visible(&rt).contains(&1), "{mode}");
            tap(&mut rt, "sat-sort-PRN");
            tap(&mut rt, "sat-g32");
            assert!(visible(&rt).contains(&32), "{mode}");
            tap(&mut rt, "sat-sort-PRN");
            assert_eq!(fixed(&rt), before);
        }
    }

    #[test]
    fn overview_and_tracking_share_the_light_satellite_color() {
        use crate::preferences::Scheme;
        use crate::workbench::{satellite_color, theme};

        let mut state = State {
            width: 1600.0,
            ..State::default()
        };
        state.show_example();
        state.goto_ms(10_000);
        state.focus_prn = Some(31);
        state.ui.scheme = Scheme::Dark;
        let hue = (31.0_f32 * 137.508).rem_euclid(360.0);
        assert_eq!(
            satellite_color(31, theme(state.ui, true)),
            rune::color::oklch(0.78, 0.09, hue)
        );
        state.ui.scheme = Scheme::Light;
        let light = theme(state.ui, true);
        let ink = satellite_color(31, light);
        assert_eq!(ink, rune::color::oklch(0.48, 0.14, hue));
        let luminance = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let contrast = |alpha| {
            (luminance(light.field) + 0.05) / (luminance(light.field.mix(ink, alpha)) + 0.05)
        };
        assert!(contrast(1.0) > 6.0);
        assert!(contrast(0.92) > 4.0);

        let mut rt = Runtime::new(state, super::super::view, (1600., 1100.), Env::default());
        let has_swatch = |rt: &Runtime<State>, owner: &str| {
            rt.elements().iter().any(|el| {
                !el.exiting && el.path.split('/').any(|part| part == owner) && el.fill == ink
            })
        };
        for mode in [Mode::Rows, Mode::Bars, Mode::Overlay] {
            rt.update(|s, _| s.overview.mode = mode);
            rt.frame(0.3);
            if mode == Mode::Overlay {
                assert!(has_swatch(&rt, "cn0-chip-g31"));
            } else {
                let value = rt
                    .elements()
                    .into_iter()
                    .find(|el| !el.exiting && el.key.as_deref() == Some("cn0-read-g31"))
                    .unwrap();
                assert_eq!(value.text_color, Some(ink));
            }
            assert!(has_swatch(&rt, "sat-g31"));
        }
        rt.update(|s, _| s.choose_page(Page::Tracking));
        rt.frame(0.3);
        assert!(!has_swatch(&rt, "tracking-prn-g31"));
        assert!(has_swatch(&rt, "tracking-history-legend-g31"));
    }

    #[test]
    fn overview_overlay_keeps_the_legend_in_place_through_a_loss_of_lock() {
        let mut state = State {
            width: 1568.,
            ..State::default()
        };
        state.show_example();
        state.overview.mode = Mode::Overlay;
        let mut rt = Runtime::new(state, super::super::view, (1568., 900.), Env::default());
        let mut baseline = None;
        for ms in [4000, 5700, 7000] {
            rt.update(|s, _| s.goto_ms(ms));
            rt.frame(0.3);
            rt.settle_all();
            rt.frame(0.3);
            let elements = rt.elements();
            let chips: Vec<_> = elements
                .iter()
                .filter(|el| {
                    !el.exiting
                        && el
                            .key
                            .as_deref()
                            .is_some_and(|k| k.starts_with("cn0-chip-g"))
                })
                .map(|el| el.rect)
                .collect();
            assert_eq!(chips.len(), 8);
            assert!(chips.iter().all(
                |rect| rect[1] == chips[0][1] && rect[3] == crate::workbench::controls::HEIGHT
            ));
            assert_eq!(baseline.get_or_insert_with(|| chips.clone()), &chips);
            assert_eq!(
                elements.iter().any(|el| !el.exiting
                    && el.path.contains("cn0-chip-g16/")
                    && el.text.as_deref() == Some("—")),
                ms == 5700
            );
        }
    }

    #[test]
    fn explicit_focus_follows_the_prn_across_pages_and_modes() {
        let mut state = State {
            width: 1600.,
            ..State::default()
        };
        state.show_example();
        state.goto_ms(10_000);
        state.runs_open = false;
        state.configuration_open = false;
        let t = super::super::theme(state.ui, true);
        let mut rt = Runtime::new(state, super::super::view, (1600., 1100.), Env::default());
        rt.frame(0.3);
        let tap = |rt: &mut Runtime<State>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.pointer_leave();
            rt.settle_all();
            rt.frame(0.3);
        };
        let node = |rt: &Runtime<State>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|el| !el.exiting && el.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let ink = |rt: &Runtime<State>, parent: &str, text: &str| {
            rt.elements()
                .into_iter()
                .find(|el| {
                    !el.exiting
                        && el.path.split('/').any(|part| part == parent)
                        && el.text.as_deref() == Some(text)
                })
                .and_then(|el| el.text_color)
                .unwrap_or_else(|| panic!("missing {text} under {parent}"))
        };
        let muted = super::super::SatelliteFocus(Some(31)).text(3, t.ink, t);

        tap(&mut rt, "view-tracking");
        assert_eq!(rt.state.focus_prn, None);
        assert_eq!(ink(&rt, "tracking-lock-summary", "8 locked"), t.cyan);
        let summary_height = node(&rt, "tracking-lock-badge").rect[3];
        let chart_rect = node(&rt, "tracking-history").rect;
        assert!(rt.find("tracking-selected-status").is_none());
        assert!(rt.find("tracking-selected-value").is_none());
        assert!(rt.find("correlator-plot").is_some());
        for key in ["tracking-prn-g03", "tracking-history-legend-g03"] {
            let control = node(&rt, key);
            assert!(control.focusable, "{key}");
            assert_eq!(control.border_color, None, "{key}");
            assert_eq!(control.fill, Color::TRANSPARENT, "{key}");
            assert_eq!(control.radius, super::super::CONTROL_RADIUS, "{key}");
        }
        tap(&mut rt, "tracking-prn-g31");
        assert_eq!(rt.state.focus_prn, Some(31));
        let satellite_ink = super::super::satellite_color(31, t);
        assert_eq!(ink(&rt, "tracking-selected-status", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "tracking-constellation", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "tracking-prn-g31", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "track-g31", "G31"), satellite_ink);
        let legend = node(&rt, "tracking-history-legend-g31");
        let select = node(&rt, "tracking-prn-g31");
        assert_eq!(legend.rect[1], select.rect[1]);
        assert_eq!(legend.rect[0] + legend.rect[2], select.rect[0]);
        assert_eq!(
            node(&rt, "tracking-prn-value-g31").text_color,
            Some(satellite_ink)
        );
        assert_eq!(node(&rt, "tracking-history").rect, chart_rect);
        assert_eq!(
            node(&rt, "tracking-selected-status").rect[3],
            summary_height
        );
        assert!(rt.find("tracking-selected-value").is_some());
        assert_eq!(ink(&rt, "tracking-prn-g03", "G03"), muted);
        assert_eq!(ink(&rt, "track-g03", "G03"), muted);
        tap(&mut rt, "tracking-prn-g03");
        assert_eq!(
            ink(&rt, "tracking-prn-g03", "G03"),
            super::super::satellite_color(3, t)
        );
        tap(&mut rt, "tracking-prn-g03");
        assert_eq!(rt.state.focus_prn, None);
        assert_eq!(ink(&rt, "tracking-prn-g03", "G03"), t.ink);
        assert_eq!(ink(&rt, "tracking-lock-summary", "8 locked"), t.cyan);
        assert!(rt.find("tracking-selected-status").is_none());
        rt.update(|s, _| {
            s.ui.language = Language::Chinese;
            s.goto_ms(5700);
        });
        rt.frame(0.3);
        assert_eq!(ink(&rt, "tracking-lock-summary", "锁定 7 颗"), t.cyan);
        rt.update(|s, _| {
            s.ui.language = Language::English;
            s.goto_ms(10_000);
        });
        rt.frame(0.3);

        tap(&mut rt, "view-overview");
        let normal = node(&rt, "cn0-read-g03").text_color;
        tap(&mut rt, "cn0-label-g31");
        for (mode, key) in [
            (Mode::Rows, "cn0-read-g03"),
            (Mode::Overlay, "cn0-chip-g03"),
            (Mode::Bars, "cn0-read-g03"),
        ] {
            rt.update(|s, _| s.overview.mode = mode);
            rt.frame(0.3);
            if mode == Mode::Overlay {
                assert_eq!(ink(&rt, key, "G03"), muted);
                assert_eq!(ink(&rt, "cn0-chip-g31", "G31"), satellite_ink);
            } else {
                assert_eq!(node(&rt, key).text_color, Some(muted));
                assert_eq!(ink(&rt, "cn0-label-g31", "G31"), satellite_ink);
            }
            assert_eq!(ink(&rt, "sky-g03", "G03"), muted);
            assert_eq!(ink(&rt, "sky-g31", "G31"), satellite_ink);
            assert_eq!(ink(&rt, "sky-focus-prn", "G31"), satellite_ink);
            assert_eq!(ink(&rt, "sat-g03", "G03"), muted);
        }
        tap(&mut rt, "view-acquisition");
        assert_eq!(ink(&rt, "acquisition-prn", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "acquisition-bars", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "acq-g31", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "acq-g03", "G03"), muted);
        tap(&mut rt, "view-navigation");
        assert_eq!(ink(&rt, "nav-g31", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "navigation-symbols", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "navigation-timeline", "G31"), satellite_ink);
        assert_eq!(ink(&rt, "nav-g03", "G03"), muted);
        assert_eq!(ink(&rt, "navigation-timeline", "G03"), muted);
        tap(&mut rt, "view-observations");
        assert_eq!(ink(&rt, "observations-history", "G31"), satellite_ink);
        tap(&mut rt, "view-position");
        assert_eq!(ink(&rt, "position-residuals", "G03"), muted);
        tap(&mut rt, "clear-prn");
        assert_eq!(rt.state.focus_prn, None);
        assert_ne!(ink(&rt, "position-residuals", "G03"), muted);
        tap(&mut rt, "view-overview");
        assert_eq!(node(&rt, "cn0-read-g03").text_color, normal);
        rt.update(|s, _| s.focus_prn = Some(1));
        rt.frame(0.3);
        assert_eq!(node(&rt, "cn0-read-g03").text_color, normal);
        assert_eq!(ink(&rt, "sky-g03", "G03"), t.ink);
        rt.update(|s, _| {
            s.focus_prn = Some(31);
            let cursor = s.cursor();
            for (i, epoch) in s
                .run
                .as_mut()
                .unwrap()
                .epochs
                .iter_mut()
                .take(cursor + 1)
                .enumerate()
            {
                if let Some(sat) = epoch
                    .telemetry
                    .satellites
                    .iter_mut()
                    .find(|sat| sat.prn == 31)
                {
                    sat.angles = None;
                    if i == cursor {
                        sat.cn0 = None;
                    }
                }
            }
        });
        rt.settle_all();
        rt.frame(0.3);
        assert!(
            rt.state.run.as_ref().unwrap().epochs[rt.state.cursor() + 1..]
                .iter()
                .any(|epoch| {
                    epoch
                        .telemetry
                        .satellites
                        .iter()
                        .any(|sat| sat.prn == 31 && sat.angles.is_some())
                })
        );
        assert!(rt.find("sky-g31").is_none());
        assert_eq!(ink(&rt, "sky-g03", "G03"), t.ink);
        assert_eq!(ink(&rt, "sat-g03", "G03"), muted);
        assert_eq!(node(&rt, "cn0-read-g03").text_color, normal);
        assert_eq!(node(&rt, "cn0-read-g31").text.as_deref(), Some("—"));
        tap(&mut rt, "cn0-label-g31");
        assert_eq!(rt.state.focus_prn, None);
        assert_eq!(ink(&rt, "sky-g03", "G03"), t.ink);
        assert_eq!(node(&rt, "cn0-read-g03").text_color, normal);
    }

    #[test]
    fn confirmed_lock_controls_all_overview_modes_and_tracking_selection() {
        let mut state = State {
            width: 1200.,
            selection: Selection::Latest,
            dock: Dock::Analysis,
            page: Page::Overview,
            status: Status::Running,
            focus_prn: Some(2),
            ..State::default()
        };
        let samples = state.shown_settings().samples_per_ms() * 100;
        state.run = Some(Run {
            epochs: [Channel::Healthy, Channel::Reacquiring, Channel::Healthy]
                .into_iter()
                .enumerate()
                .map(|(i, channel)| Epoch {
                    start_sample: i * samples,
                    samples,
                    rms_dbfs: -20.0,
                    spectrum_dbfs: None,
                    telemetry: Telemetry {
                        satellites: vec![
                            satellite(2, Channel::Tracking, 60.0),
                            satellite(27, channel, 40. + i as f64),
                        ],
                        tracks: vec![TrackDiag {
                            profile: None,
                            profile_limited: false,
                            prn: 2,
                            prompt: [3.0, 0.5],
                            early: 2.0,
                            late: 1.0,
                            code_phase_chips: 100.0,
                            dll_error: 0.1,
                            pll_lock: 0.9,
                            ms_in_bit: 2,
                        }],
                        events: vec!["REACQ G02".into()],
                        ..Telemetry::default()
                    },
                })
                .collect(),
            ..Run::default()
        });
        let model = Model::new(
            &state.analysis(state.active_side()),
            super::super::theme(state.ui, true),
        );
        assert_eq!(model.hist.prns, [27]);
        assert_eq!(model.hist.series[0].values, [Some(40.), None, Some(42.)]);
        assert_eq!(model.hist.series[0].spans, [0..1, 2..3]);
        assert_eq!(model.hist.mean, [41.]);
        assert_eq!(model.hist.max, [42.]);
        assert_eq!(model.hist.seen, [2. / 3.]);
        assert_eq!(model.mean_cn0(), Some(40.));
        assert_eq!(model.focus, None);

        let mut rt = Runtime::new(state, super::super::view, (1200., 950.), Env::default());
        let has = |rt: &Runtime<State>, key| {
            rt.elements()
                .iter()
                .any(|el| !el.exiting && el.key.as_deref() == Some(key))
        };
        for (mode, good, rejected) in [
            (Mode::Rows, "cn0-chart-g27", "cn0-chart-g02"),
            (Mode::Overlay, "cn0-chip-g27", "cn0-chip-g02"),
            (Mode::Bars, "cn0-bar-g27", "cn0-bar-g02"),
        ] {
            rt.update(|s, _| s.overview.mode = mode);
            rt.frame(0.2);
            assert!(has(&rt, good) && !has(&rt, rejected));
            assert!(has(&rt, "sky-g27") && !has(&rt, "sky-g02"));
            assert!(has(&rt, "sat-g27") && !has(&rt, "sat-g02"));
        }
        let readout_is = |rt: &Runtime<State>, text| {
            rt.elements().iter().any(|el| {
                !el.exiting
                    && el.key.as_deref() == Some("cn0-read-g27")
                    && el.text.as_deref() == Some(text)
            })
        };
        rt.update(|s, _| s.select(1));
        rt.frame(0.2);
        assert!(readout_is(&rt, "—"));
        rt.update(|s, _| {
            s.run.as_mut().unwrap().epochs[1].telemetry.satellites[1].channel = Channel::Lost
        });
        rt.frame(0.2);
        assert!(readout_is(&rt, "LOST"));
        assert!(!has(&rt, "sat-g27"));
        rt.update(|s, _| s.ui.language = Language::Chinese);
        rt.frame(0.2);
        assert!(readout_is(&rt, "失锁"));
        rt.update(|s, _| {
            s.ui.language = Language::English;
            s.select(0);
            s.page = Page::Tracking;
        });
        rt.frame(0.2);
        assert!(has(&rt, "tracking-prn-g27") && !has(&rt, "tracking-prn-g02"));
        assert!(has(&rt, "track-g27") && !has(&rt, "track-g02"));
        assert!(!has(&rt, "correlator-plot"));
        let has_text = |rt: &Runtime<State>, text| {
            rt.elements()
                .iter()
                .any(|el| !el.exiting && el.text.as_deref() == Some(text))
        };
        let tracking_value = |rt: &Runtime<State>| {
            rt.elements()
                .into_iter()
                .find(|el| !el.exiting && el.key.as_deref() == Some("tracking-prn-value-g27"))
                .and_then(|el| el.text)
                .unwrap()
        };
        assert_eq!(tracking_value(&rt), "40.0");

        rt.update(|s, _| s.select(1));
        rt.frame(0.2);
        assert_eq!(rt.state.cursor(), 1);
        assert!(has(&rt, "tracking-prn-g27"));
        assert!(!has(&rt, "track-g27"));
        assert_eq!(tracking_value(&rt), "—");
        rt.update(|s, _| s.select(2));
        rt.frame(0.2);
        assert!(has(&rt, "track-g27"));
        assert_eq!(tracking_value(&rt), "42.0");

        rt.update(|s, _| {
            let telemetry = &mut s.run.as_mut().unwrap().epochs[1].telemetry;
            telemetry.satellites[1].channel = Channel::Suspect;
            let mut track = telemetry.tracks[0].clone();
            track.prn = 27;
            telemetry.tracks.push(track);
            s.select(1);
            s.set_focus_prn(Some(27));
        });
        rt.frame(0.2);
        assert!(has(&rt, "track-g27") && has_text(&rt, "Weak tracking"));
        assert!(has(&rt, "correlator-plot"));
        assert_eq!(tracking_value(&rt), "41.0*");
        assert!(has_text(&rt, "0 locked"));
        rt.update(|s, _| s.choose_page(Page::Overview));
        rt.frame(0.2);
        assert!(readout_is(&rt, "41.0*"));
        rt.update(|s, _| s.run.as_mut().unwrap().samples = samples * 5);
        for mode in [Mode::Rows, Mode::Overlay, Mode::Bars] {
            rt.update(|s, _| s.overview.mode = mode);
            rt.frame(0.2);
            let m = Model::new(
                &rt.state.analysis(rt.state.active_side()),
                super::super::theme(rt.state.ui, true),
            );
            assert_eq!(m.duration, 200.);
            assert_eq!(m.hist.series[0].values, [Some(40.), Some(41.), Some(42.)]);
            assert_eq!(
                m.hist.series[0].spans.as_slice(),
                std::slice::from_ref(&(0..3))
            );
            assert_eq!((m.tracked(), m.visible(), m.mean_cn0()), (0, 0, None));
            assert!(has(&rt, "sat-g27") && !has(&rt, "sky-g27"));
            for (key, expected) in [
                ("sky-focus-status", "Weak tracking"),
                ("sky-focus-cn0", "41.0* dB-Hz"),
                ("sat-cn0-g27", "41.0*"),
            ] {
                assert!(
                    rt.elements().iter().any(|e| !e.exiting
                        && e.key.as_deref() == Some(key)
                        && e.text.as_deref() == Some(expected)
                        && !e.text_cut),
                    "{key}"
                );
            }
            if mode == Mode::Overlay {
                assert!(readout_is(&rt, "41.0") && has(&rt, "cn0-weak-g27"));
            } else {
                assert!(readout_is(&rt, "41.0*"));
            }
        }
        rt.update(|s, _| s.choose_page(Page::Observations));
        rt.frame(0.2);
        assert!(!has(&rt, "sat-g27"));
        assert!(rt.elements().iter().any(|el| !el.exiting
            && el.key.as_deref() == Some("observations-history-cn0-value")
            && el.text.as_deref() == Some("41.0")));
        rt.update(|s, _| {
            s.choose_page(Page::Tracking);
            s.set_focus_prn(Some(2));
            s.ui.language = Language::Chinese;
            s.transport.metric = Metric::Cn0;
            for epoch in &mut s.run.as_mut().unwrap().epochs {
                epoch.telemetry.satellites[1].channel = Channel::Suspect;
            }
        });
        rt.frame(0.2);
        assert!(has(&rt, "tracking-empty") && has(&rt, "tracking-events"));
        assert!(has(&rt, "timeline-lock-empty") && has_text(&rt, "本次运行暂无确认锁定的卫星"));
        assert!(!has(&rt, "tracking-prn-g27") && !has(&rt, "tracking-history"));

        let toggle = |rt: &Runtime<State>| {
            rt.elements()
                .into_iter()
                .find(|el| !el.exiting && el.key.as_deref() == Some("tracking-raw-toggle"))
                .unwrap()
        };
        let off = toggle(&rt);
        assert_eq!(off.label.as_deref(), Some("显示原始通道"));
        assert_eq!(off.help, off.label);
        assert_eq!(off.rect[2], 28.);
        let (x, y) = rt.find("tracking-raw-toggle").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.2);
        assert!(has(&rt, "track-raw-g02") && has(&rt, "correlator-plot"));
        assert!(!has(&rt, "tracking-prn-g02") && !has(&rt, "tracking-history"));
        assert!(has_text(&rt, "试跟踪"));
        let on = toggle(&rt);
        assert_eq!(on.label.as_deref(), Some("仅显示跟踪通道"));
        assert_eq!(on.help, on.label);
        assert_ne!(on.fill, off.fill);
        rt.update(|s, _| s.ui.language = Language::English);
        rt.frame(0.2);
        assert!(has_text(&rt, "Trial"));
        assert_eq!(
            toggle(&rt).help.as_deref(),
            Some("Show tracked channels only")
        );
    }
}

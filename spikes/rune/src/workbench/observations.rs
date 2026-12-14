//! GNSS Overview and the full Observations table.
//!
//! The Overview is one dense instrument page: metrics strip, sky view, ENU
//! trajectory, PVT readout, per-satellite C/N₀ history and a sortable
//! satellite table. Everything is derived from the recorded epochs of the
//! displayed run; a value the receiver did not report is shown as "—", never
//! substituted.

use super::{CAPTION, GUTTER, MONO, Theme, divider, dot, label, locked, panel};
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
mod pvt;
mod sats;
mod sky;

const HEAD: TextStyle = TextStyle::new(12.5, 670.0).tracking(-0.1);
const VALUE: TextStyle = TextStyle::new(12.5, 620.0).mono().tracking(0.1);
const NOTE: TextStyle = TextStyle::new(10.0, 650.0).mono().tracking(1.4);
/// Plot height shared by the sky view and the ENU trajectory.
const PLOT: f32 = 208.0;
const WIDE_COLUMN: f32 = 440.0;
const NARROW_COLUMN: f32 = 392.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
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
    State,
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
}

pub(super) fn view(state: &State, t: Theme, stacked: bool) -> El {
    let m = Model::new(state, t);
    let page = m.page;
    let left = if page >= 920.0 {
        WIDE_COLUMN
    } else {
        NARROW_COLUMN
    };
    let sky_plot = if stacked {
        (page - 24.0).clamp(168.0, 300.0)
    } else {
        PLOT
    };
    let sky = sky::view(&m, sky_plot);
    let enu = enu::view(&m);
    let pvt = pvt::view(&m);
    let history = history::view(&m);
    let table = sats::view(&m, false);
    let root = col()
        .key("overview")
        .w_full()
        .min_w(0.0)
        .gap(GUTTER)
        .on_layout::<State>(|state, rect| {
            if (state.overview.page - rect[2]).abs() > 0.5 {
                state.overview.page = rect[2];
            }
        })
        .child(metrics(&m));
    if stacked {
        root.child(sky.w_full())
            .child(enu.w_full())
            .child(pvt.w_full())
            .child(history.w_full())
            .child(table.w_full())
    } else {
        let pair = |a: El, b: El| {
            row()
                .gap(GUTTER)
                .child(a.w(left).min_w(left).grow(0.0))
                .child(b.min_w(0.0).grow(1.0))
        };
        root.child(pair(sky, enu))
            .child(pair(pvt, history))
            .child(table.w_full())
    }
}

/// Full, sortable observations table with run-wide statistics columns.
pub(super) fn table(state: &State, t: Theme, _stacked: bool) -> El {
    let m = Model::new(state, t);
    sats::view(&m, true)
        .w_full()
        .min_w(0.0)
        .on_layout::<State>(|state, rect| {
            if (state.overview.page - rect[2]).abs() > 0.5 {
                state.overview.page = rect[2];
            }
        })
}

/// Everything a panel needs, derived once per build.
struct Model<'a> {
    t: Theme,
    epochs: &'a [Epoch],
    has_run: bool,
    /// Epoch start times in milliseconds.
    times: Arc<Vec<f32>>,
    duration: f32,
    cursor: usize,
    focus: Option<u8>,
    mode: Mode,
    sort: SortKey,
    descending: bool,
    sats: Vec<&'a Satellite>,
    lost_at_cursor: [bool; 256],
    fix: Option<&'a Position>,
    /// False for runs saved before per-epoch telemetry existed.
    telemetry: bool,
    hist: History,
    track: Track,
    page: f32,
    enu_width: f32,
    hist_width: f32,
}

impl<'a> Model<'a> {
    fn new(state: &'a State, t: Theme) -> Self {
        let run: Option<&Run> = state.display_run();
        let settings = state.shown_settings();
        let epochs: &[Epoch] = run.map_or(&[][..], |run| run.epochs.as_slice());
        let per_ms = settings.samples_per_ms().max(1) as f64;
        let times = epochs
            .iter()
            .map(|epoch| (epoch.start_sample as f64 / per_ms) as f32)
            .collect();
        let cursor = state.cursor().min(epochs.len().saturating_sub(1));
        let telemetry = epochs.iter().any(|epoch| {
            !epoch.telemetry.satellites.is_empty() || epoch.telemetry.position.is_some()
        });
        let telemetry_at = epochs.get(cursor).map(|epoch| &epoch.telemetry);
        let hist = History::new(epochs);
        let mut lost_at_cursor = [false; 256];
        if let Some(data) = telemetry_at {
            for sat in &data.satellites {
                let prn = usize::from(sat.prn);
                lost_at_cursor[prn] = sat.channel == Channel::Lost
                    && hist.first_lock[prn].is_some_and(|first| first < cursor);
            }
        }
        let overview = &state.overview;
        let page = if overview.page > 1.0 {
            overview.page
        } else {
            (state.width - 24.0).max(320.0)
        };
        Self {
            t,
            epochs,
            has_run: !epochs.is_empty(),
            times: Arc::new(times),
            duration: run.map_or(1, |run| run.duration_ms(settings)).max(1) as f32,
            cursor,
            focus: state
                .focus_prn
                .filter(|&prn| hist.first_lock[usize::from(prn)].is_some()),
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
            track: Track::new(epochs),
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

    fn cursor_ms(&self) -> f32 {
        self.times.get(self.cursor).copied().unwrap_or(0.0)
    }

    fn sat(&self, prn: u8) -> Option<&Satellite> {
        self.sats.iter().copied().find(|sat| sat.prn == prn)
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

/// Muted per-PRN hue shared by the sky view, history and table.
pub(super) fn signal(prn: u8) -> Color {
    rune::color::oklch(0.78, 0.09, (f32::from(prn) * 137.508).rem_euclid(360.0))
}

fn toggle_focus(state: &mut State, prn: u8) {
    state.focus_prn = (state.focus_prn != Some(prn)).then_some(prn);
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

fn heading(title: &str, detail: impl Into<String>, t: Theme) -> El {
    row()
        .center_y()
        .justify_between()
        .flex_wrap()
        .gap(4.0)
        .child(label(title, HEAD, t.ink))
        .child(label(detail, CAPTION, t.quiet).truncate())
}

/// Text box placed absolutely inside a sized parent.
fn tag(text: impl Into<String>, ink: Color, x: f32, y: f32, width: f32, align: Align) -> El {
    label(text, MONO, ink).w(width).align(align).absolute(x, y)
}

/// Centered empty-state message filling its parent.
fn empty(text: &str, t: Theme) -> El {
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .center()
        .child(label(text, NOTE, t.quiet))
}

fn kv(name: &str, value: String, ink: Color, t: Theme) -> El {
    row()
        .h(18.0)
        .center_y()
        .gap(8.0)
        .child(label(name, CAPTION, t.quiet).w(72.0))
        .child(
            label(value, MONO, ink)
                .grow(1.0)
                .min_w(0.0)
                .align(Align::End)
                .truncate(),
        )
}

fn metrics(m: &Model) -> El {
    let t = m.t;
    let fix = m.fix;
    let cell = |name: String, value: String, ink: Color| {
        col()
            .gap(2.0)
            .px(10.0)
            .py(5.0)
            .min_w(if m.page < 690. { 122. } else { 96. })
            .grow(1.0)
            .fill(t.panel)
            .child(label(name, CAPTION, t.quiet).truncate())
            .child(label(value, VALUE, ink).truncate())
    };
    let none = |text: &str| {
        if m.has_run {
            text.to_owned()
        } else {
            "—".into()
        }
    };
    let (fix_text, fix_ink) = match fix {
        Some(fix) => (fix.kind.to_uppercase(), t.cyan),
        None => (none("NO FIX"), t.quiet),
    };
    let used = fix.map_or("—".to_owned(), |fix| fix.used.to_string());
    let time = fix
        .and_then(|fix| fix.gps_time.map(|sow| (fix.gps_week, sow)))
        .map_or("—".to_owned(), |(week, sow)| match week {
            Some(week) => format!("{week} · {sow:.0}"),
            None => format!("{sow:.3}"),
        });
    let epoch_name = if m.has_run {
        format!("EPOCH {} / {}", m.cursor + 1, m.epochs.len())
    } else {
        "EPOCH".into()
    };
    let epoch = if m.has_run {
        format!("T+ {}", clock(m.cursor_ms()))
    } else {
        "—".into()
    };
    let dash = |value: Option<f64>, decimals: usize| number(value, decimals);
    let strip = row()
        .key("overview-metrics")
        .flex_wrap()
        .gap(1.0)
        .fill(t.border)
        .border(1.0, t.border)
        .radius(8.0)
        .child(cell("FIX".into(), fix_text, fix_ink))
        .child(cell(
            "USED / TRK".into(),
            if m.has_run {
                format!("{used} / {}", m.tracked())
            } else {
                "—".into()
            },
            t.ink,
        ))
        .child(cell(
            "PDOP".into(),
            dash(fix.and_then(|f| f.pdop), 2),
            t.ink,
        ))
        .child(cell(
            "SPEED m/s".into(),
            dash(fix.and_then(|f| f.speed_mps), 2),
            t.ink,
        ))
        .child(cell(
            "HEIGHT m".into(),
            dash(fix.map(|f| f.altitude_m), 1),
            t.ink,
        ))
        .child(cell("C/N₀ dB-Hz".into(), dash(m.mean_cn0(), 1), t.ink));
    if m.page > 965. {
        strip
            .child(cell("GPS WK · SOW".into(), time, t.ink))
            .child(cell(epoch_name, epoch, t.amber))
    } else {
        strip
    }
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
        let model = Model::new(&state, super::super::theme(state.ui, true));
        assert_eq!(model.hist.prns, [27]);
        assert_eq!(model.hist.series[0], [Some(40.), None, Some(42.)]);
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
        assert!(has_text(&rt, "G27 40.0"));

        rt.update(|s, _| s.select(1));
        rt.frame(0.2);
        assert_eq!(rt.state.cursor(), 1);
        assert!(has(&rt, "tracking-prn-g27"));
        assert!(!has(&rt, "track-g27"));
        assert!(!has_text(&rt, "G27 41.0"));
        rt.update(|s, _| s.select(2));
        rt.frame(0.2);
        assert!(has(&rt, "track-g27") && has_text(&rt, "G27 42.0"));

        rt.update(|s, _| {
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
        assert_eq!(on.label.as_deref(), Some("仅显示锁定通道"));
        assert_eq!(on.help, on.label);
        assert_ne!(on.fill, off.fill);
        rt.update(|s, _| s.ui.language = Language::English);
        rt.frame(0.2);
        assert!(has_text(&rt, "Trial"));
        assert_eq!(
            toggle(&rt).help.as_deref(),
            Some("Show locked channels only")
        );
    }
}

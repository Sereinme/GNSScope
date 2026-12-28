//! Recorded observations in the replay time window.

use super::{CAPTION, MONO, Model, analysis_section, data::runs, heading, label, number};
use crate::State;
use crate::preferences::Language;
use crate::receiver::Epoch;
use crate::telemetry::{Satellite, Telemetry};
use crate::workbench::{
    AXIS_LABEL, PLOT_PAD, RELATED_GAP, Theme, empty_message, grid, locked, satellite_color,
    scale_x, scale_y,
};
use rune::{Align, Cursor, El, Phase, Shape, canvas_with, col, row};
use std::sync::Arc;

const PLOT_HEIGHT: f32 = 132.0;

#[derive(Clone, Copy)]
enum Metric {
    Cn0,
    Doppler,
    Pseudorange,
}

impl Metric {
    const ALL: [Self; 3] = [Self::Cn0, Self::Doppler, Self::Pseudorange];

    fn plot_key(self) -> &'static str {
        match self {
            Self::Cn0 => "observations-history-cn0",
            Self::Doppler => "observations-history-doppler",
            Self::Pseudorange => "observations-history-pseudorange",
        }
    }

    fn readout_key(self) -> &'static str {
        match self {
            Self::Cn0 => "observations-history-cn0-value",
            Self::Doppler => "observations-history-doppler-value",
            Self::Pseudorange => "observations-history-pseudorange-value",
        }
    }

    fn name(self, language: Language) -> &'static str {
        match self {
            Self::Cn0 => language.choose("C/N₀", "载噪比"),
            Self::Doppler => language.choose("Doppler", "多普勒"),
            Self::Pseudorange => language.choose("Pseudorange", "伪距"),
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Cn0 => "dB-Hz",
            Self::Doppler => "Hz",
            Self::Pseudorange => "m",
        }
    }

    fn value(self, sat: &Satellite, fresh_range: bool) -> Option<f64> {
        match self {
            Self::Cn0 => sat.cn0,
            Self::Doppler => sat.doppler,
            Self::Pseudorange if fresh_range => sat.pseudorange,
            Self::Pseudorange => None,
        }
        .filter(|value| value.is_finite())
    }
}

type Values = [Option<f64>; 3];

fn observations(telemetry: &Telemetry, focus: Option<u8>) -> Values {
    // The receiver can carry PVT observables to a later snapshot. Missing age
    // metadata in older archives leaves their recorded values usable.
    let age = telemetry
        .pvt_age_ms
        .or_else(|| telemetry.position.as_ref()?.age_ms);
    let fresh_range = matches!(age, None | Some(0));
    let mut satellites = locked::satellites(&telemetry.satellites);
    if let Some(prn) = focus {
        return satellites
            .find(|sat| sat.prn == prn)
            .map(|sat| Metric::ALL.map(|metric| metric.value(sat, fresh_range)))
            .unwrap_or([None; 3]);
    }
    if telemetry.satellites.is_empty() {
        return [None; 3];
    }
    let mut available = [[false; 256]; 3];
    for sat in satellites {
        for (index, metric) in Metric::ALL.into_iter().enumerate() {
            available[index][usize::from(sat.prn)] |= metric.value(sat, fresh_range).is_some();
        }
    }
    let mut counts = available.map(|prns| Some(prns.iter().filter(|&&valid| valid).count() as f64));
    if !fresh_range {
        counts[Metric::Pseudorange as usize] = None;
    }
    counts
}

// Only the selected PRN can expose an unqualified reading. Availability
// across satellites continues to count confirmed observations exclusively.
fn at_cursor(epochs: &[Epoch], index: usize, focus: Option<u8>) -> Values {
    let mut values = observations(&epochs[index].telemetry, focus);
    if let Some(prn) = focus
        && values[Metric::Cn0 as usize].is_none()
    {
        values[Metric::Cn0 as usize] = locked::weak_cn0_at(epochs, index, prn);
    }
    values
}

#[derive(Clone, Copy)]
struct Window {
    // Sample coordinates. Convert to seconds only for the tick labels.
    start: f64,
    end: f64,
}

impl Window {
    fn at_cursor(end: f64, cursor: f64, zoom: u32) -> Self {
        let span = end / f64::from(1_u32 << zoom.min(8));
        let start = (cursor - span / 2.0).clamp(0.0, end - span);
        Self {
            start,
            end: start + span,
        }
    }

    fn span(self) -> f64 {
        self.end - self.start
    }

    fn fraction(self, sample: usize) -> f32 {
        ((sample as f64 - self.start) / self.span()) as f32
    }

    fn snapshot_at(
        self,
        snapshots: &[Snapshot],
        [x, y]: [f32; 2],
        [w, h]: [f32; 2],
    ) -> Option<usize> {
        if !drawable(w, h) || !(0.0..=w).contains(&x) || !(0.0..=h).contains(&y) {
            return None;
        }
        let fraction = ((f64::from(x) - f64::from(PLOT_PAD))
            / (f64::from(w) - 2.0 * f64::from(PLOT_PAD)))
        .clamp(0.0, 1.0);
        let target = self.start + fraction * self.span();
        // Inverting the painted f32 coordinate can land just past a midpoint.
        let tolerance = 8.0 * f64::from(f32::EPSILON) * self.span() + f64::EPSILON * target.abs();
        nearest_snapshot(snapshots, target, tolerance)
    }
}

struct Snapshot {
    index: usize,
    start_sample: usize,
    values: Values,
}

struct CursorSample {
    start_sample: usize,
    value: Option<f64>,
}

fn snapshots(epochs: &[Epoch], window: Window, focus: Option<u8>) -> Vec<Snapshot> {
    let first = epochs.partition_point(|epoch| (epoch.start_sample as f64) < window.start);
    let end = epochs.partition_point(|epoch| (epoch.start_sample as f64) <= window.end);
    epochs[first..end]
        .iter()
        .enumerate()
        .map(|(offset, epoch)| Snapshot {
            index: first + offset,
            start_sample: epoch.start_sample,
            values: at_cursor(epochs, first + offset, focus),
        })
        .collect()
}

fn nearest_snapshot(snapshots: &[Snapshot], target: f64, tolerance: f64) -> Option<usize> {
    let insertion = snapshots.partition_point(|snapshot| (snapshot.start_sample as f64) < target);
    let left = snapshots.get(insertion.saturating_sub(1))?;
    let right = snapshots.get(insertion).unwrap_or(left);
    let gap = (right.start_sample - left.start_sample) as f64;
    let midpoint = left.start_sample as f64 + gap / 2.0;
    let nearest = if target <= midpoint + tolerance.min(gap / 4.0) {
        left
    } else {
        right
    };
    Some(nearest.index)
}

fn drawable(w: f32, h: f32) -> bool {
    w.is_finite() && h.is_finite() && w > 2.0 * PLOT_PAD && h > 2.0 * PLOT_PAD
}

pub(super) fn view(state: &crate::workspace::Analysis<'_>, m: &Model) -> El {
    let t = m.t;
    let language = state.ui.language;
    let focus = state.focus_prn;
    let header = if let Some(prn) = focus {
        let title = language.choose("Observation history", "观测量历史");
        if locked::weak_cn0_at(m.epochs, m.cursor, prn).is_some() {
            let detail = format!("G{prn:02} · {}", crate::i18n::tr("Weak tracking"));
            heading(t, super::Icon::Trace, title, "").child(
                label(detail, crate::workbench::NAV_DETAIL, t.amber)
                    .spans([rune::Span::new(0, 3).color(satellite_color(prn, t))])
                    .wrap(),
            )
        } else {
            crate::workbench::satellite_heading(t, super::Icon::Trace, title, focus)
        }
    } else {
        heading(
            t,
            super::Icon::Trace,
            language.choose("Observation availability", "观测量可用性"),
            language.choose("Satellites per metric", "各指标可用卫星数"),
        )
    };
    let frame = analysis_section("observations-history").child(header);
    if let Some(message) = m.missing() {
        return frame.child(empty_message(t, message));
    }

    let sample_rate = state.shown_settings().sample_rate_hz.max(1) as f64;
    let end = m.epochs.last().map_or(1, |epoch| {
        epoch.start_sample.saturating_add(epoch.samples.max(1))
    }) as f64;
    let start_sample = m.epochs[m.cursor].start_sample;
    let window = Window::at_cursor(end, start_sample as f64, state.transport.level);
    let history = Arc::new(snapshots(m.epochs, window, focus));
    let current = at_cursor(m.epochs, m.cursor, focus);
    let cards = Metric::ALL.map(|metric| {
        plot(
            metric,
            Arc::clone(&history),
            window,
            sample_rate,
            CursorSample {
                start_sample,
                value: current[metric as usize],
            },
            state,
            t,
        )
    });
    let wide = m.page >= 850.0;
    let body = if wide { row() } else { col() };
    frame.child(cards.into_iter().fold(body.gap(RELATED_GAP), |body, card| {
        body.child(if wide { card.grow(1.0) } else { card.w_full() })
    }))
}

fn plot(
    metric: Metric,
    history: Arc<Vec<Snapshot>>,
    window: Window,
    sample_rate: f64,
    cursor: CursorSample,
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
) -> El {
    let focus = state.focus_prn;
    let language = state.ui.language;
    let index = metric as usize;
    let (min, max) = history
        .iter()
        .filter_map(|snapshot| snapshot.values[index])
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), value| {
            (lo.min(value), hi.max(value))
        });
    let has_samples = min.is_finite();
    let counts = focus.is_none();
    let (low, high) = if counts {
        (0.0, if has_samples { max.max(1.0) } else { 1.0 })
    } else if has_samples {
        let margin = ((max - min) * 0.08).max(0.1);
        (min - margin, max + margin)
    } else {
        (0.0, 1.0)
    };
    let points = runs(history.iter().map(|snapshot| {
        let value = snapshot.values[index]?;
        Some([
            window.fraction(snapshot.start_sample),
            ((value - low) / (high - low)) as f32,
        ])
    }));
    let cursor_x = window.fraction(cursor.start_sample);
    let ink = focus.map_or(t.cyan, |prn| satellite_color(prn, t));
    let cursor_y = cursor
        .value
        .filter(|&value| (low..=high).contains(&value))
        .map(|value| ((value - low) / (high - low)) as f32);
    let plot = canvas_with(move |[w, h], _| {
        if !drawable(w, h) {
            return Shape::new();
        }
        let mut shape = grid(w, h, 2, 2, t);
        for segment in &points {
            let line: Vec<_> = segment
                .iter()
                .map(|&[x, y]| [scale_x(x, w), scale_y(y, 0.0, 1.0, h)])
                .collect();
            if let &[[x, y]] = line.as_slice() {
                shape = shape.stroke(vec![[x - 2.0, y], [x + 2.0, y]], 2.5, ink);
            } else {
                shape = shape.stroke(line, 1.6, ink);
            }
        }
        if (0.0..=1.0).contains(&cursor_x) {
            let x = scale_x(cursor_x, w);
            shape = shape.stroke(vec![[x, PLOT_PAD], [x, h - PLOT_PAD]], 1.2, t.amber);
            if let Some(y) = cursor_y {
                let y = scale_y(y, 0.0, 1.0, h);
                shape = shape.stroke(vec![[x - 3.0, y], [x + 3.0, y]], 2.5, t.amber);
            }
        }
        shape
    })
    .key(metric.plot_key())
    .label(metric.name(language))
    .h(PLOT_HEIGHT)
    .min_w(0.0)
    .grow(1.0)
    .fill(t.field);
    let plot = if has_samples {
        plot.cursor(Cursor::Crosshair)
            .on_drag(move |state: &mut State, drag, _| {
                if drag.phase != Phase::Up || drag.cancelled() || drag.dx.hypot(drag.dy) > 4.0 {
                    return;
                }
                if let Some(index) =
                    window.snapshot_at(&history, [drag.x, drag.y], [drag.w, drag.h])
                {
                    state.select(index);
                }
            })
    } else {
        plot.child(super::empty(
            language.choose("No samples in view", "当前窗口无样本"),
            t,
        ))
    };
    let decimals = usize::from(!counts);
    let unit = if counts { "" } else { metric.unit() };
    let readout = number(cursor.value, decimals);
    let title = if counts {
        metric.name(language).to_owned()
    } else {
        format!("{} · {unit}", metric.name(language))
    };
    let axis_width = if counts { 28.0 } else { 86.0 };
    let axis = col()
        .w(axis_width)
        .h(PLOT_HEIGHT)
        .py(PLOT_PAD - 2.0)
        .justify_between()
        .child(
            label(
                number(has_samples.then_some(high), decimals),
                AXIS_LABEL,
                t.quiet,
            )
            .align(Align::End),
        )
        .child(
            label(
                number(has_samples.then_some(low), decimals),
                AXIS_LABEL,
                t.quiet,
            )
            .align(Align::End),
        );
    let time = |sample| {
        let seconds = sample / sample_rate;
        if window.span() / sample_rate < 0.1 {
            format!("{:.2} ms", seconds * 1000.0)
        } else {
            format!("{seconds:.2} s")
        }
    };
    col()
        .min_w(0.0)
        .gap(RELATED_GAP)
        .child(
            row()
                .center_y()
                .justify_between()
                .gap(RELATED_GAP)
                .child(label(title, CAPTION, t.muted))
                .child(label(readout, MONO, t.ink).key(metric.readout_key())),
        )
        .child(row().gap(RELATED_GAP).child(axis).child(plot))
        .child(
            row()
                .justify_between()
                .pl(axis_width + RELATED_GAP + PLOT_PAD)
                .pr(PLOT_PAD)
                .child(label(time(window.start), AXIS_LABEL, t.quiet))
                .child(label(time(window.end), AXIS_LABEL, t.quiet)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Scheme;
    use crate::receiver::Run;
    use crate::telemetry::Channel;
    use crate::{Page, Selection};
    use rune::{Env, Runtime};

    fn satellite(prn: u8, channel: Channel) -> Satellite {
        Satellite {
            prn,
            channel,
            cn0: Some(39.0),
            doppler: Some(-1200.0),
            pseudorange: Some(20_000_100.0),
            angles: None,
        }
    }

    fn epoch(start_sample: usize, satellites: Vec<Satellite>, age: Option<u32>) -> Epoch {
        Epoch {
            start_sample,
            samples: 100,
            rms_dbfs: -20.0,
            spectrum_dbfs: None,
            telemetry: Telemetry {
                satellites,
                pvt_age_ms: age,
                ..Telemetry::default()
            },
        }
    }

    #[test]
    fn selected_series_keeps_metric_gaps_and_seeks_only_recorded_samples_in_view() {
        let healthy = satellite(3, Channel::Healthy);
        let lost = satellite(3, Channel::Lost);
        let missing_doppler = Satellite {
            doppler: Some(f64::NAN),
            ..healthy.clone()
        };
        let epochs = [
            epoch(150, vec![healthy.clone()], None),
            epoch(1100, vec![lost], None),
            epoch(1300, vec![missing_doppler], Some(10)),
            epoch(4100, vec![healthy], Some(0)),
        ];
        let window = Window {
            start: 100.0,
            end: 4200.0,
        };
        let history = snapshots(&epochs, window, Some(3));
        assert_eq!(
            history
                .iter()
                .map(|sample| sample.start_sample)
                .collect::<Vec<_>>(),
            [150, 1100, 1300, 4100]
        );
        assert_eq!(history[1].values, [None; 3]);
        assert_eq!(
            epochs[2].telemetry.satellites[0].pseudorange,
            Some(20_000_100.0)
        );
        assert_eq!(history[2].values, [Some(39.0), None, None]);
        assert_eq!(
            history[3].values[Metric::Pseudorange as usize],
            Some(20_000_100.0)
        );
        let ranges = runs(history.iter().map(|sample| {
            sample.values[Metric::Pseudorange as usize]
                .map(|_| [window.fraction(sample.start_sample), 0.0])
        }));
        assert_eq!(
            ranges,
            [
                vec![[window.fraction(150), 0.0]],
                vec![[window.fraction(4100), 0.0]]
            ]
        );
        assert_eq!(nearest_snapshot(&history, 1000.0, 0.0), Some(1));
        assert_eq!(nearest_snapshot(&history, 3700.0, 0.0), Some(3));
        let zoomed = snapshots(
            &epochs,
            Window {
                start: 1000.0,
                end: 1400.0,
            },
            Some(3),
        );
        assert!(
            zoomed
                .iter()
                .all(|sample| sample.values[Metric::Pseudorange as usize].is_none())
        );
        assert_eq!(nearest_snapshot(&zoomed, 1200.0, 0.0), Some(1));
        assert_eq!(nearest_snapshot(&zoomed, 1201.0, 0.0), Some(2));
        assert_eq!(nearest_snapshot(&zoomed, 1000.0, 0.0), Some(1));
        assert_eq!(nearest_snapshot(&zoomed, 1400.0, 0.0), Some(2));
        assert_eq!(nearest_snapshot(&[], 1200.0, 0.0), None);
    }

    #[test]
    fn painted_midpoint_prefers_the_earlier_snapshot_and_rejects_invalid_bounds() {
        let sample_rate = 4_000_000;
        let midpoint = 2560 * (sample_rate / 1000);
        let epochs = [
            epoch(midpoint - 4000, vec![], None),
            epoch(midpoint + 4000, vec![], None),
        ];
        let window = Window {
            start: 0.0,
            end: 5.0 * sample_rate as f64,
        };
        let snapshots = snapshots(&epochs, window, Some(3));
        let [w, h] = [264.0, PLOT_HEIGHT];
        let x = scale_x(window.fraction(midpoint), w);
        // Include the f32 round-trip through a window coordinate when the plot is docked.
        let origin = 1003.0_f32;
        let x = (origin + x) - origin;
        assert_eq!(
            window.snapshot_at(&snapshots, [x, h / 2.0], [w, h]),
            Some(0)
        );
        assert_eq!(
            window.snapshot_at(&snapshots, [x + 0.02, h / 2.0], [w, h]),
            Some(1)
        );
        for (point, size) in [
            ([-1.0, h / 2.0], [w, h]),
            ([w + 1.0, h / 2.0], [w, h]),
            ([x, -1.0], [w, h]),
            ([x, h + 1.0], [w, h]),
            ([0.0, 0.0], [0.0, h]),
            ([0.0, 0.0], [w, 0.0]),
        ] {
            assert_eq!(window.snapshot_at(&snapshots, point, size), None);
        }
    }

    #[test]
    fn availability_counts_unique_locked_satellites_with_finite_values() {
        let healthy = satellite(3, Channel::Healthy);
        let other = Satellite {
            cn0: None,
            ..satellite(7, Channel::Healthy)
        };
        let trial = satellite(9, Channel::Tracking);
        let known = epoch(
            0,
            vec![healthy.clone(), healthy, other, trial.clone()],
            Some(0),
        );
        assert_eq!(
            observations(&known.telemetry, None),
            [Some(1.0), Some(2.0), Some(2.0)]
        );
        let aged = epoch(0, known.telemetry.satellites, Some(95));
        assert_eq!(
            observations(&aged.telemetry, None),
            [Some(1.0), Some(2.0), None]
        );
        let unlocked = epoch(0, vec![trial], None);
        assert_eq!(observations(&unlocked.telemetry, None), [Some(0.0); 3]);
        assert_eq!(observations(&Telemetry::default(), None), [None; 3]);
    }

    #[test]
    fn table_selection_and_history_click_share_the_replay_cursor() {
        for (size, language, scheme) in [
            ((1568.0, 900.0), Language::English, Scheme::Dark),
            ((540.0, 520.0), Language::Chinese, Scheme::Light),
        ] {
            let mut state = State {
                width: size.0,
                ..State::default()
            };
            state.show_example();
            state.ui.language = language;
            state.ui.scheme = scheme;
            state.page = Page::Observations;
            let sample_rate = state.shown_settings().sample_rate_hz;
            let satellites = [3, 7, 10, 16, 19, 22, 25, 26, 31]
                .map(|prn| satellite(prn, Channel::Healthy))
                .to_vec();
            state.run = Some(Run {
                epochs: vec![
                    epoch(0, satellites.clone(), Some(0)),
                    epoch(sample_rate, vec![satellite(7, Channel::Healthy)], None),
                    epoch(5 * sample_rate, satellites, Some(0)),
                ],
                ..Run::default()
            });
            state.selection = Selection::Latest;
            state.select(0);
            let mut rt = Runtime::new(state, crate::workbench::view, size, Env::default());
            rt.frame(0.3);
            rt.settle_all();
            let node = |rt: &Runtime<State>, key: &str| {
                rt.elements()
                    .into_iter()
                    .find(|element| !element.exiting && element.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("missing {key}"))
            };
            let tap = |rt: &mut Runtime<State>, x, y| {
                rt.pointer_down(x, y);
                rt.pointer_up(x, y);
                rt.frame(0.3);
            };
            assert_eq!(
                node(&rt, Metric::Cn0.readout_key()).text.as_deref(),
                Some("9")
            );
            let [x, y, _, h] = node(&rt, "sat-g03").rect;
            tap(&mut rt, x + 24.0, y + h / 2.0);
            assert_eq!(rt.state.focus_prn, Some(3));
            assert_eq!(
                node(&rt, Metric::Cn0.readout_key()).text.as_deref(),
                Some("39.0")
            );
            let cn0 = node(&rt, Metric::Cn0.plot_key());
            let [x, y, w, h] = cn0.rect;
            let doppler = node(&rt, Metric::Doppler.plot_key()).rect;
            let last = node(&rt, "sat-g31").rect;
            assert!(y >= last[1] + last[3]);
            if size.0 < 600.0 {
                assert!(doppler[1] >= y + h && doppler[2] > 200.0);
                continue;
            }
            assert!(doppler[0] >= x + w);
            assert!(cn0.visible[3] + 0.5 >= h);
            let duration = (5 * sample_rate + 100) as f64 / sample_rate as f64;
            let center_y = y + h / 2.0;
            rt.update(|state, _| state.transport.playing = true);
            rt.frame(0.3);
            rt.pointer_down(x + w - 1.0, center_y);
            rt.pointer_move(x + w + 1.0, center_y);
            rt.pointer_up(x + w + 1.0, center_y);
            rt.frame(0.3);
            assert_eq!(rt.state.cursor(), 0);
            assert!(rt.state.transport.playing);

            tap(&mut rt, x + scale_x((1.0 / duration) as f32, w), center_y);
            assert_eq!(rt.state.cursor(), 1);
            assert!(!rt.state.transport.playing);
            assert_eq!(rt.state.focus_prn, Some(3));
            assert_eq!(
                node(&rt, Metric::Cn0.readout_key()).text.as_deref(),
                Some("—")
            );
            rt.update(|state, _| {
                state.transport.level = 8;
                state.transport.playing = true;
            });
            rt.frame(0.3);
            assert_eq!(
                node(&rt, Metric::Cn0.readout_key()).text.as_deref(),
                Some("—")
            );
            let [x, y, w, h] = node(&rt, Metric::Cn0.plot_key()).rect;
            tap(&mut rt, x + w / 2.0, y + h / 2.0);
            assert_eq!(rt.state.cursor(), 1);
            assert_eq!(rt.state.focus_prn, Some(3));
            assert!(rt.state.transport.playing);
        }
    }
}

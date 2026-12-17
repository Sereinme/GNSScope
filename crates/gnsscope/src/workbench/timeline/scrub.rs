use super::*;
use rune::{Drag, Live, LiveText, Tx};
use std::{cell::Cell, rc::Rc};

const BADGE_WIDTH: f32 = 174.;
const DETAIL_WIDTH: f32 = 358.;
const BADGE_INSET: f32 = 3.;

#[derive(Clone, Copy)]
struct Gesture {
    range: (usize, usize),
    origin: usize,
}

pub(crate) struct Scrub {
    drag: Option<Gesture>,
    pointer: Cell<Option<(f32, f32, f32)>>,
    preview_ms: Cell<Option<usize>>,
    time: LiveText,
    line_offset: Live<[f32; 2]>,
    badge_offset: Live<[f32; 2]>,
    opacity: Live<f32>,
    detail: LiveText,
    detail_opacity: Live<f32>,
    hint_opacity: Live<f32>,
}

impl Default for Scrub {
    fn default() -> Self {
        Self {
            drag: None,
            pointer: Cell::new(None),
            preview_ms: Cell::new(None),
            time: LiveText::new(""),
            line_offset: Live::new([0., 0.]),
            badge_offset: Live::new([0., 0.]),
            opacity: Live::new(0.),
            detail: LiveText::new(""),
            detail_opacity: Live::new(0.),
            hint_opacity: Live::new(1.),
        }
    }
}

fn fraction(x: f32, width: f32) -> Option<f32> {
    (width.is_finite() && width > 2. * PLOT_PAD && x.is_finite())
        .then(|| ((x - PLOT_PAD) / (width - 2. * PLOT_PAD)).clamp(0., 1.))
}

fn elapsed((start, span): (usize, usize), at: f32) -> usize {
    start + (at as f64 * span as f64).round() as usize
}

impl Scrub {
    pub(super) fn range(&self) -> Option<(usize, usize)> {
        self.drag.map(|gesture| gesture.range)
    }

    fn clear(&self) {
        self.pointer.set(None);
        self.preview_ms.set(None);
        self.time.set("");
        self.opacity.set(0.);
        self.detail_opacity.set(0.);
        self.hint_opacity.set(1.);
        self.detail.set("");
    }

    fn update_time(&self, range: (usize, usize), at: f32) {
        let ms = elapsed(range, at);
        if self.preview_ms.replace(Some(ms)) != Some(ms) {
            self.time.set(time_readout(ms));
        }
    }

    fn preview(&self, range: (usize, usize), x: f32, y: f32, width: f32, marks: &Markers) {
        // The badge is clipped to the graph even during a transient narrow layout.
        if width < BADGE_WIDTH + 2. * BADGE_INSET || !(0. ..=width).contains(&x) {
            self.clear();
            return;
        }
        let Some(at) = fraction(x, width) else {
            self.clear();
            return;
        };
        self.pointer.set(Some((x, y, width)));
        self.update_time(range, at);
        let line_x = scale_x(at, width);
        let detail = if self.drag.is_none() && width >= DETAIL_WIDTH + 2. * BADGE_INSET {
            marks.detail(x, y, width)
        } else {
            None
        };
        let badge_width = if let Some(text) = detail {
            self.detail.set(text);
            self.detail_opacity.set(1.);
            self.hint_opacity.set(0.);
            DETAIL_WIDTH
        } else {
            self.detail_opacity.set(0.);
            self.hint_opacity.set(1.);
            BADGE_WIDTH
        };
        let badge_x =
            (line_x - badge_width / 2.).clamp(BADGE_INSET, width - badge_width - BADGE_INSET);
        self.line_offset.set([line_x, 0.]);
        self.badge_offset.set([badge_x, 0.]);
        self.opacity.set(1.);
    }

    pub(super) fn view(
        &self,
        t: Theme,
        range: (usize, usize),
        enabled: bool,
        marks: Rc<Markers>,
    ) -> El {
        let region = col()
            .key("timeline-scrub")
            .w_full()
            .gap(3.)
            .role("slider")
            .label(i18n::tr("Time cursor"))
            .description(i18n::tr("Drag to seek · Double-click to show full run"))
            .disabled(!enabled)
            .focusable(enabled)
            .focus_ring(1., 1., t.cyan);
        if !enabled {
            self.clear();
            return region;
        }
        // Playback and zoom can change the time under a stationary pointer.
        if let Some((x, y, width)) = self.pointer.get() {
            self.preview(range, x, y, width, &marks);
        }
        let layout_marks = marks.clone();
        let move_marks = marks.clone();
        region
            .cursor(Cursor::ResizeEw)
            .hover_tracks_bounds()
            .on_mount(|s: &mut State, _| {
                s.transport.scrub.drag = None;
                s.transport.scrub.clear();
            })
            .on_layout_tx(move |s: &mut State, [_, _, width, _], tx| {
                if let Some((x, y, _)) = s.transport.scrub.pointer.get() {
                    s.transport.scrub.preview(range, x, y, width, &layout_marks);
                }
                tx.live_only();
            })
            .on_pointer_move_local(move |s: &mut State, point, tx| {
                let scrub = &s.transport.scrub;
                scrub.preview(
                    scrub.range().unwrap_or(range),
                    point.x,
                    point.y,
                    point.w,
                    &move_marks,
                );
                tx.live_only();
            })
            .on_hover_change(|s: &mut State, inside, tx| {
                if !inside {
                    s.transport.scrub.clear();
                }
                tx.live_only();
            })
            .on_drag(move |s: &mut State, drag, tx| scrub(s, drag, range, &marks, tx))
    }

    pub(super) fn overlay(&self, t: Theme, height: f32) -> El {
        let pressed = self.drag.is_some();
        let ink = t.cyan.alpha(if pressed { 1. } else { 0.83 });
        let line = canvas_with(move |[w, h], _| {
            let mut shape = Shape::new();
            for y in (0..h as usize).step_by(6) {
                shape = shape.rect([0., y as f32, w, 3.0_f32.min(h - y as f32)], ink);
            }
            shape
        })
        .key("timeline-preview-line")
        .size(if pressed { 1.5 } else { 1. }, height - 2.)
        .absolute(-0.5, 1.)
        .instant_changes()
        .live_offset(&self.line_offset);
        let background = || {
            el().absolute(0., 0.)
                .h(19.)
                .radius(4.)
                .fill(t.panel)
                .border(1., if pressed { t.cyan } else { t.border })
        };
        let detail = background()
            .key("timeline-event-detail")
            .w(DETAIL_WIDTH)
            .live_opacity(&self.detail_opacity)
            .child(
                literal("", TextStyle::new(10., 540.).mono().lh(13.), t.ink)
                    .key("timeline-event-detail-text")
                    .absolute(91., 3.)
                    .size(DETAIL_WIDTH - 98., 13.)
                    .truncate()
                    .live_text(&self.detail),
            );
        let badge = row()
            .size(BADGE_WIDTH, 19.)
            .absolute(0., 12.)
            .px(6.)
            .gap(6.)
            .center_y()
            .key("timeline-preview")
            .instant_changes()
            .live_offset(&self.badge_offset)
            .child(background().w(BADGE_WIDTH).live_opacity(&self.hint_opacity))
            .child(detail)
            .child(
                literal("", TextStyle::new(11., 650.).mono().lh(13.), t.cyan)
                    .key("timeline-preview-time")
                    .size(82., 13.)
                    .live_text(&self.time),
            )
            .child(
                label("Drag to seek", TextStyle::new(10.5, 540.), t.ink)
                    .key("timeline-drag-hint")
                    .live_opacity(&self.hint_opacity),
            );
        el().absolute(0., 0.)
            .w_full()
            .h(height)
            .clip_soft(0.)
            .inert()
            .live_opacity(&self.opacity)
            .child(line)
            .child(badge)
    }
}

fn scrub(s: &mut State, drag: &Drag, range: (usize, usize), marks: &Markers, tx: &mut Tx) {
    if drag.phase == Phase::Down {
        if fraction(drag.x, drag.w).is_none() {
            tx.live_only();
            return;
        }
        if drag.clicks == 2 {
            s.transport.level = 0;
            tx.instant();
            return;
        }
        s.transport.scrub.drag = Some(Gesture {
            range,
            origin: s.cursor(),
        });
        s.transport
            .scrub
            .preview(range, drag.x, drag.y, drag.w, marks);
    }
    let Some(gesture) = s.transport.scrub.drag else {
        tx.live_only();
        return;
    };
    if drag.phase == Phase::Up {
        s.transport.scrub.drag = None;
        if drag.cancelled() {
            s.transport.scrub.clear();
            s.seek(gesture.origin);
            return;
        }
    }
    let target = fraction(drag.x, drag.w).and_then(|at| {
        let run = s.display_run()?;
        Some(run.index_at_ms(elapsed(gesture.range, at), s.shown_settings()))
    });
    if let Some(target) = target
        && (drag.phase == Phase::Down || target != s.cursor())
    {
        s.seek(target);
    } else if drag.phase == Phase::Move {
        tx.live_only();
    }
    if drag.phase == Phase::Up {
        s.finish_seek(gesture.origin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Language, Scheme};
    use rune::{Env, Runtime, runtime::ElementInfo};

    fn workbench(language: Language) -> Runtime<State> {
        let mut state = State {
            width: 540.,
            ..State::default()
        };
        state.ui.language = language;
        if language == Language::Chinese {
            state.ui.scheme = Scheme::Light;
        }
        state.show_example();
        let mut rt = Runtime::new(state, crate::workbench::view, (540., 520.), Env::default());
        rt.frame(0.);
        rt
    }

    fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap()
    }

    fn move_to(rt: &mut Runtime<State>, x: f32, y: f32) {
        rt.pointer_move(x, y);
        rt.frame(1. / 60.);
    }

    fn click(rt: &mut Runtime<State>, x: f32, y: f32) {
        rt.pointer_down(x, y);
        rt.frame(1. / 60.);
        rt.pointer_up(x, y);
        rt.frame(1. / 60.);
    }

    fn preview(rt: &Runtime<State>, expected: &str) {
        let text = element(rt, "timeline-preview-time");
        assert!(text.opacity > 0.99, "preview for {expected} is hidden");
        assert_eq!(text.text.as_deref(), Some(expected));
    }

    #[test]
    fn preview_tracks_graph_and_label_text_without_seeking_or_pausing() {
        for (language, hint) in [
            (Language::English, "Drag to seek"),
            (Language::Chinese, "拖动定位"),
        ] {
            let mut rt = workbench(language);
            rt.update(|s, _| s.play());
            rt.frame(0.);
            let [left, top, width, height] = element(&rt, "timeline").rect;
            for (local_x, y, expected) in [
                (0.5, top + 10., "00 ms"),
                (width - 0.5, top + 10., "12.000 s"),
            ] {
                move_to(&mut rt, left + local_x, y);
                assert_eq!(rt.cursor(), Cursor::ResizeEw);
                preview(&rt, expected);
                let [x, y, w, h] = element(&rt, "timeline-preview").rect;
                assert!(x >= left && x + w <= left + width && y >= top && y + h <= top + height);
                let line = element(&rt, "timeline-preview-line");
                assert!(
                    (line.rect[0] + 0.5 - (left + local_x.clamp(PLOT_PAD, width - PLOT_PAD))).abs()
                        < 0.5
                );
            }
            let (x, y) = rt.find("ruler-6000").unwrap();
            move_to(&mut rt, x, y);
            preview(
                &rt,
                &time_readout(elapsed((0, 12_000), fraction(x - left, width).unwrap())),
            );
            assert_eq!(
                element(&rt, "timeline-drag-hint").text.as_deref(),
                Some(hint)
            );
            assert_eq!(rt.state.cursor_ms(), 4000);
            assert!(rt.state.transport.playing);

            let gap = (top + height + element(&rt, "time-ruler").rect[1]) / 2.;
            move_to(&mut rt, x, gap);
            assert_eq!(rt.cursor(), Cursor::ResizeEw);
            assert!(element(&rt, "timeline-preview-time").opacity > 0.99);
            rt.pointer_leave();
            rt.frame(1. / 60.);
            assert_eq!(element(&rt, "timeline-preview-time").opacity, 0.);
            assert_eq!(rt.cursor(), Cursor::Default);

            click(&mut rt, x, y);
            assert!((5900..=6000).contains(&rt.state.cursor_ms()));
            assert!(!rt.state.transport.playing);
        }
    }

    #[test]
    fn event_hover_at_minimum_width_preserves_preview_and_splits_on_zoom() {
        for (language, heading) in [(Language::English, "Events"), (Language::Chinese, "事件")] {
            let mut rt = workbench(language);
            rt.update(|s, _| {
                let cfg = s.shown_settings();
                let run = s.run.as_mut().unwrap();
                let first = run.index_at_ms(4000, cfg);
                let next = run.index_at_ms(4100, cfg);
                for epoch in &mut run.epochs {
                    epoch.telemetry.events.clear();
                }
                run.epochs[first]
                    .telemetry
                    .events
                    .push("NAV G07 SF1".into());
                run.epochs[next].telemetry.events.push("LOSS G16".into());
                // Keep G16 lost through the hover cluster. A healthy snapshot at
                // the loss time would correctly add a third (recovery) marker.
                for epoch in &mut run.epochs[next..] {
                    if let Some(sat) = epoch
                        .telemetry
                        .satellites
                        .iter_mut()
                        .find(|sat| sat.prn == 16)
                    {
                        sat.channel = crate::telemetry::Channel::Lost;
                    }
                }
                s.transport.metric = Metric::Power;
                s.ui.timeline_events = true;
                s.play();
            });
            rt.frame(0.);

            let [left, top, width, _] = element(&rt, "timeline").rect;
            move_to(&mut rt, left + scale_x(1. / 3., width), top + 5.);
            let detail = element(&rt, "timeline-event-detail-text");
            let class = language.choose("Confirmed loss", "确认失锁");
            let expected = format!("{heading} ×2 · {class} G16 / NAV · 4.000–4.100 s");
            assert_eq!(detail.text.as_deref(), Some(expected.as_str()));
            assert!(detail.opacity > 0.99);
            preview(&rt, "4.000 s");
            assert!(element(&rt, "timeline-preview-line").opacity > 0.99);
            let [x, _, w, _] = element(&rt, "timeline-event-detail").rect;
            assert!(x >= left && x + w <= left + width);
            assert_eq!(rt.state.cursor_ms(), 4000);
            assert!(rt.state.transport.playing);

            rt.update(|s, _| s.transport.level = 2);
            rt.frame(0.);
            move_to(&mut rt, left + scale_x(0.5, width), top + 5.);
            let detail = element(&rt, "timeline-event-detail-text");
            let expected = format!("{heading} ×1 · NAV G07 · 4.000 s");
            assert_eq!(detail.text.as_deref(), Some(expected.as_str()));
            assert!(detail.opacity > 0.99);
            move_to(&mut rt, left + scale_x(0.5, width), top + 11.);
            assert_eq!(element(&rt, "timeline-event-detail-text").opacity, 0.);
            preview(&rt, "4.000 s");
        }
    }

    #[test]
    fn zoomed_scrub_freezes_range_until_release_and_double_click_restores_full_run() {
        let mut rt = workbench(Language::English);
        rt.update(|s, _| s.transport.level = 2);
        rt.frame(0.);
        let [left, top, width, height] = element(&rt, "timeline").rect;
        let (_, ruler_y) = rt.find("time-ruler").unwrap();
        let x = |at| left + scale_x(at, width);
        let range = (2500, 3000);
        rt.pointer_down(x(0.2), ruler_y);
        rt.frame(1. / 60.);
        assert_eq!(rt.state.cursor_ms(), 3100);
        assert_eq!(rt.state.transport.scrub.range(), Some(range));
        assert_eq!(element(&rt, "timeline-preview-line").rect[2], 1.5);

        move_to(&mut rt, x(0.8), top + height / 2.);
        assert_eq!(rt.state.cursor_ms(), 4900);
        preview(&rt, "4.900 s");
        move_to(&mut rt, x(0.6), ruler_y);
        assert_eq!(rt.state.cursor_ms(), 4300);
        preview(&rt, "4.300 s");
        rt.pointer_up(x(0.6), ruler_y);
        rt.frame(1. / 60.);
        assert_eq!(rt.state.cursor_ms(), 4300);
        assert_eq!(rt.state.transport.scrub.range(), None);
        assert_eq!(element(&rt, "timeline-preview-line").rect[2], 1.);
        preview(&rt, "4.600 s");

        let (label_x, label_y) = rt.find("ruler-4500").unwrap();
        click(&mut rt, label_x, label_y);
        click(&mut rt, label_x, label_y);
        assert_eq!(rt.state.transport.level, 0);
        assert!(rt.find("ruler-12000").is_some());
    }

    #[test]
    fn short_sparse_run_previews_milliseconds_across_a_zoom_window_and_cleans_up() {
        let mut rt = workbench(Language::English);
        rt.update(|s, _| {
            let run = s.run.as_mut().unwrap();
            run.epochs.truncate(3);
            let _ = run.epochs.remove(1);
            s.select(1);
        });
        rt.frame(0.);
        let [left, top, width, height] = element(&rt, "timeline").rect;
        let mid = left + scale_x(0.5, width);
        move_to(&mut rt, mid, top + 5.);
        preview(&rt, "150 ms");
        assert_eq!(rt.state.cursor_ms(), 200);

        rt.update(|s, _| s.transport.level = 8);
        rt.frame(0.);
        preview(&rt, "200 ms");
        let (_, ruler_y) = rt.find("time-ruler").unwrap();
        rt.pointer_down(left + 1., ruler_y);
        rt.frame(1. / 60.);
        assert_eq!(rt.state.cursor_ms(), 0);
        assert_eq!(rt.state.transport.scrub.range(), Some((199, 2)));
        move_to(&mut rt, left + width - 1., top + height / 2.);
        assert_eq!(rt.state.cursor_ms(), 200);
        preview(&rt, "201 ms");
        move_to(&mut rt, mid, top - 1.);
        assert_eq!(element(&rt, "timeline-preview-time").opacity, 0.);
        rt.cancel_pointer();
        rt.frame(1. / 60.);
        assert_eq!(rt.state.cursor_ms(), 200);
        assert_eq!(rt.state.transport.scrub.range(), None);
        assert_eq!(element(&rt, "timeline-preview-time").opacity, 0.);
        assert_eq!(fraction(0., 0.), None);
    }
}

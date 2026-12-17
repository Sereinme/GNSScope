//! Native dispatch to first observed presentation of a workbench change.
//! Rune 17fec8d window/host/draw.rs calls drawn_with_present (encoded),
//! inspect_frame (drawn), then push_and_drain (presented, in submit order).
use crate::{Page, Selection, State, workspace::Side};
use std::{
    cell::RefCell,
    collections::VecDeque,
    io::Write,
    rc::{Rc, Weak},
    sync::atomic::{AtomicBool, Ordering},
    time::Instant,
};

const MAIN: Option<&str> = Some("main");
const LIMIT: usize = 64; // Rune frame/presented.rs MAX_PENDING

pub(super) fn observe(app: rune::App<State>) -> rune::App<State> {
    match std::env::var_os("GNSSCOPE_PRESENTATION_TIMING")
        .as_deref()
        .and_then(|v| v.to_str())
    {
        Some("script") if cfg!(target_os = "macos") && !cfg!(test) => {
            return if main_window_script(std::env::args_os().skip(1)) && !rune::is_headless() {
                observe_script(app)
            } else {
                app
            };
        }
        Some("1") => {}
        _ => return app,
    }
    if std::env::args_os().any(|v| {
        matches!(
            v.to_string_lossy().split('=').next(),
            Some("--window-script" | "--script")
        )
    }) {
        log(0, "excluded", "script");
        return app;
    }
    let tracker = Rc::new(RefCell::new(Tracker::default()));
    let focus = tracker.clone();
    let keys = tracker.clone();
    let encoded = tracker.clone();
    let drawn = tracker.clone();
    app.on_window_focus(move |event| {
        if event.window() == MAIN {
            let mut t = focus.borrow_mut();
            t.focused = event.focused();
            t.consumed = Some(event.at());
            t.press = None;
        }
    })
    .on_window_key(move |event| {
        if event.window() == MAIN && event.pressed() {
            keys.borrow_mut().press = rune::last_input();
        }
    })
    .on_frame_encoded(move |frame| {
        let mut t = encoded.borrow_mut();
        t.encoded = None;
        if frame.window() != MAIN {
            return;
        }
        if frame.outcome() == rune::FrameOutcome::Drawn {
            t.encoded = frame
                .started()
                .map(|start| (frame.seq(), start, frame.at()));
        } else {
            t.consumed = Some(frame.at());
            t.press = None;
        }
    })
    .on_frame_drawn(move |rt| {
        let mut t = drawn.borrow_mut();
        if let Some((seq, start, at)) = t.encoded.take() {
            let input = t.press.take().or_else(|| {
                (t.focused && rt.pointer().is_some())
                    .then(rune::last_input)
                    .flatten()
            });
            t.draw(seq, at, input.filter(|i| *i <= start), View::read(rt));
        }
    })
    .on_frame_presented(move |frame| {
        if frame.window() == MAIN {
            tracker
                .borrow_mut()
                .present(frame.seq(), frame.presented_at());
        }
    })
}

// Rune's flag parser takes a separate file argument. --window can redirect
// script events to another host, which this main-window observer cannot see.
fn main_window_script(mut args: impl Iterator<Item = std::ffi::OsString>) -> bool {
    let mut script = false;
    while let Some(arg) = args.next() {
        if arg == "--window-script" {
            if script || args.next().is_none_or(|path| path.is_empty()) {
                return false;
            }
            script = true;
        } else if arg == "--script"
            || (arg == "--window" && args.next().is_none_or(|key| key != "main"))
        {
            return false;
        }
    }
    script
}

// Only the live host owns the probe. No clock, TLS initialization or allocation
// on an ordinary open_replay call. Rune runs the handler and hooks on the UI thread.
static SCRIPT_ACTIVE: AtomicBool = AtomicBool::new(false);
thread_local! {
    static SCRIPT: RefCell<Weak<RefCell<ScriptProbe>>> = const { RefCell::new(Weak::new()) };
}

pub(super) fn scripted_request(id: i64) {
    if SCRIPT_ACTIVE.load(Ordering::Relaxed) {
        let start = Instant::now();
        SCRIPT.with(|slot| {
            if let Some(probe) = slot.borrow().upgrade() {
                probe.borrow_mut().request(id, start);
            }
        });
    }
}

fn observe_script(app: rune::App<State>) -> rune::App<State> {
    let probe = Rc::new(RefCell::new(ScriptProbe::default()));
    let drawn = probe.clone();
    let encoded = probe.clone();
    let mut armed = false;
    app.on_frame_encoded(move |f| {
        encoded.borrow_mut().encoded = (f.window() == MAIN
            && f.outcome() == rune::FrameOutcome::Drawn)
            .then(|| (f.seq(), f.at()));
    })
    .on_frame_drawn(move |rt| {
        let mut p = drawn.borrow_mut();
        let Some((seq, at)) = p.encoded.take() else {
            return;
        };
        // window_script.rs dispatches nothing before the first real draw.
        if !armed {
            SCRIPT.with(|slot| slot.replace(Rc::downgrade(&drawn)));
            SCRIPT_ACTIVE.store(true, Ordering::Relaxed);
            armed = true;
        }
        let loading = rt.state.loading_replay();
        let shown = loading.is_some_and(|id| {
            if rt.state.workspace.restoring()
                || rt.state.shortcuts
                || rt.find("launch-screen").is_some()
            {
                return false;
            }
            let key = format!("replay-status-{id}");
            let (width, height) = rt.window_viewport();
            rt.find(&key).is_some()
                && rt.presented(&key).is_some_and(|(rect, opacity)| {
                    let [x, y, w, h] = rt.to_window(rect);
                    opacity > 0.
                        && w > 0.
                        && h > 0.
                        && x < width
                        && y < height
                        && x + w > 0.
                        && y + h > 0.
                })
        });
        p.draw(seq, at, loading, shown);
    })
    .on_frame_presented(move |f| {
        if f.window() == MAIN {
            probe.borrow_mut().present(f.seq(), f.presented_at());
        }
    })
}

#[derive(Default)]
struct ScriptProbe {
    encoded: Option<(u64, Instant)>,
    last_shown: Option<i64>,
    request: Option<(i64, Instant)>,
    frames: VecDeque<(u64, Instant)>,
    ended: bool,
}

impl ScriptProbe {
    fn request(&mut self, id: i64, start: Instant) {
        self.finish("replaced");
        self.request = Some((id, start));
        self.ended = false;
        if self.last_shown == Some(id) {
            self.finish("unchanged");
        }
    }

    fn draw(&mut self, seq: u64, encoded: Instant, loading: Option<i64>, shown: bool) {
        self.last_shown = loading.filter(|_| shown);
        let Some((id, start)) = self.request else {
            return;
        };
        if self.ended || encoded < start {
            return;
        }
        if loading != Some(id) {
            // The worker may finish before Metal reports an earlier loading frame.
            // Seal that set of frames. Never attach a completion draw to the request.
            self.ended = true;
            if self.frames.is_empty() {
                self.finish("no_loading_frame");
            }
        } else if shown {
            if self.frames.len() == LIMIT {
                self.finish("unpresented");
                return;
            }
            self.frames.push_back((seq, encoded));
        }
    }

    fn present(&mut self, seq: u64, at: Option<Instant>) -> Option<u128> {
        let (id, start) = self.request?;
        // Presentation callbacks are FIFO. Later unrelated callbacks also close
        // gaps left by missing drawable tokens.
        while let Some(&(n, encoded)) = self.frames.front() {
            if n > seq {
                break;
            }
            self.frames.pop_front();
            if n == seq
                && let Some(at) = at.filter(|t| *t >= encoded)
            {
                let us = at.checked_duration_since(start)?.as_micros();
                if !cfg!(test) {
                    let _ = writeln!(
                        std::io::stderr().lock(),
                        "GNSSCOPE_SCRIPT_PRESENTATION window=main record={id} seq={seq} status=presented handler_to_present_us={us}"
                    );
                }
                self.request = None;
                self.frames.clear();
                return Some(us);
            }
            if !cfg!(test) {
                let _ = writeln!(
                    std::io::stderr().lock(),
                    "GNSSCOPE_SCRIPT_PRESENTATION window=main record={id} seq={n} status=unpresented"
                );
            }
        }
        if self.ended && self.frames.is_empty() {
            self.request = None;
        }
        None
    }

    fn finish(&mut self, status: &str) {
        if let Some((id, _)) = self.request.take()
            && !cfg!(test)
        {
            let _ = writeln!(
                std::io::stderr().lock(),
                "GNSSCOPE_SCRIPT_PRESENTATION window=main record={id} status={status}"
            );
        }
        self.frames.clear();
    }
}

impl Drop for ScriptProbe {
    fn drop(&mut self) {
        self.finish("unpresented");
        if !cfg!(test) {
            SCRIPT_ACTIVE.store(false, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Record {
    #[default]
    Draft,
    Queue(usize),
    Latest,
    History(i64),
}

#[derive(Clone, Copy, Default, PartialEq)]
struct View {
    record: Record,
    loaded_by_worker: bool,
    record_visible: bool,
    loading: Option<i64>,
    restoring: bool,
    failed: Option<i64>,
    side: Side,
    split: bool,
    pages: [(Page, bool); 2],
    events: bool,
    satellites: [Option<u8>; 2],
    cursor: usize,
    automatic: bool,
    busy: bool,
    covered: bool,
    analysis: bool,
    readout: bool,
    status: bool,
}

impl View {
    fn read(rt: &rune::Runtime<State>) -> Self {
        let s = &rt.state;
        let visible = |key: &str| {
            rt.presented(key)
                .is_some_and(|([_, _, w, h], alpha)| w > 0. && h > 0. && alpha > 0.)
        };
        let panes = [Side::Left, Side::Right].map(|side| s.analysis(side));
        let loading = s.loading_replay();
        Self {
            record: match &s.selection {
                Selection::Draft => Record::Draft,
                Selection::Latest => Record::Latest,
                Selection::Queued(index) => Record::Queue(*index),
                Selection::History(r) => Record::History(r.entry.id),
            },
            loaded_by_worker: s.history().is_some_and(|r| r.data.is_some()),
            record_visible: visible("status-strip") || visible("analysis-dock"),
            loading,
            restoring: s.workspace.restoring(),
            failed: s.failed_replay(),
            side: s.active_side(),
            split: s.split(),
            pages: panes.each_ref().map(|p| {
                (
                    p.page,
                    p.page == Page::Tracking && p.diagnostics.single_tracking(),
                )
            }),
            events: s.transport.event_log,
            satellites: panes.map(|p| p.focus_prn),
            cursor: s.cursor(),
            automatic: s.transport.playing
                || (matches!(s.selection, Selection::Latest) && s.follow && s.busy()),
            busy: s.busy(),
            covered: visible("launch-screen") || s.shortcuts,
            analysis: visible("analysis-views"),
            readout: visible("cursor-time"),
            status: loading.is_some_and(|id| visible(&format!("replay-status-{id}"))),
        }
    }

    fn change(self, old: Self) -> Option<&'static str> {
        if self.covered || old.covered {
            return None;
        }
        if self.loading != old.loading && self.loading.is_some() {
            return (self.status && !self.restoring).then_some("loading");
        }
        // A worker completion can coincide with fresh pointer motion or key-up.
        if self.failed != old.failed || (old.loading.is_some() && self.loading.is_none()) {
            return None;
        }
        if self.record != old.record {
            // A fast worker may complete between draws, without a loading frame.
            return (self.record_visible && !self.loaded_by_worker && self.busy == old.busy)
                .then_some("record");
        }
        if self.analysis {
            if (self.split, self.side) != (old.split, old.side) {
                return Some("split");
            }
            if self.pages != old.pages || self.events != old.events {
                return Some("page");
            }
            if self.satellites != old.satellites {
                return Some("satellite");
            }
        }
        (self.readout && self.cursor != old.cursor && !self.automatic && !old.automatic)
            .then_some("cursor")
    }
}

#[derive(Clone, Copy)]
struct Candidate {
    first: u64,
    input: Instant,
    kind: &'static str,
}

struct Frame {
    seq: u64,
    encoded: Instant,
    view: View,
    candidate: Option<Candidate>,
}

#[derive(Default)]
struct Tracker {
    focused: bool,
    press: Option<Instant>,
    consumed: Option<Instant>,
    encoded: Option<(u64, Instant, Instant)>,
    previous: Option<View>,
    visible: Option<View>,
    pending: Option<Candidate>,
    frames: VecDeque<Frame>,
}

fn log(seq: u64, status: &str, reason: &str) {
    if cfg!(test) {
        return;
    }
    let _ = writeln!(
        std::io::stderr().lock(),
        "GNSSCOPE_PRESENTATION window=main seq={seq} status={status} reason={reason}"
    );
}

impl Tracker {
    fn draw(&mut self, seq: u64, encoded: Instant, input: Option<Instant>, view: View) {
        // Consume even when the input only hovered, or changed unrelated UI.
        let fresh = input.filter(|&i| i <= encoded && self.consumed.is_none_or(|t| i > t));
        self.consumed = Some(encoded);
        let old = self.previous.replace(view);
        if self
            .pending
            .is_some_and(|c| seq.saturating_sub(c.first) >= LIMIT as u64)
        {
            self.pending = None;
        }
        if old != Some(view) {
            self.pending = match (old.and_then(|v| view.change(v)), fresh) {
                (Some(kind), Some(input)) => Some(Candidate {
                    first: seq,
                    input,
                    kind,
                }),
                (Some(_), None) => {
                    log(seq, "excluded", "no_fresh_input");
                    None
                }
                _ => None,
            };
        }
        if self.frames.len() == LIMIT {
            self.discard_front();
        }
        self.frames.push_back(Frame {
            seq,
            encoded,
            view,
            candidate: self.pending,
        });
    }

    fn discard_front(&mut self) {
        if let Some(frame) = self.frames.pop_front()
            && frame.candidate.is_some()
        {
            log(frame.seq, "excluded", "no_callback");
        }
    }

    fn present(&mut self, seq: u64, at: Option<Instant>) -> Option<u128> {
        let index = self.frames.iter().position(|f| f.seq == seq)?;
        // Rune drains in submission order. Gaps have no usable timestamp.
        for _ in 0..index {
            self.discard_front();
        }
        let frame = self.frames.pop_front()?;
        let Some(at) = at.filter(|t| *t >= frame.encoded) else {
            if frame.candidate.is_some() {
                log(seq, "excluded", "unpresented");
            }
            return None;
        };
        let previous = self.visible.replace(frame.view);
        let c = frame.candidate?;
        // Later copies of this same change may already be in flight.
        if self.pending.is_some_and(|p| p.first == c.first) {
            self.pending = None;
        }
        for next in &mut self.frames {
            if next.candidate.is_some_and(|p| p.first == c.first) {
                next.candidate = None;
            }
        }
        if previous.and_then(|old| frame.view.change(old)) != Some(c.kind) {
            log(seq, "excluded", "no_visible_transition");
            return None;
        }
        let us = at.checked_duration_since(c.input)?.as_micros();
        if !cfg!(test) {
            let _ = writeln!(
                std::io::stderr().lock(),
                "GNSSCOPE_PRESENTATION window=main seq={seq} status=presented kind={} first_seq={} input_to_present_us={us}",
                c.kind,
                c.first
            );
        }
        Some(us)
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        while !self.frames.is_empty() {
            self.discard_front();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn script_requires_explicit_main_window_replay() {
        let accepts = |args: &str| main_window_script(args.split_whitespace().map(Into::into));
        assert!(accepts("--window-script taps.json"));
        assert!(accepts("--window main --window-script taps.json"));
        for invalid in [
            "",
            "--script taps.json",
            "--window-script",
            "--window-script taps.json --script other.json",
            "--window-script taps.json --window preferences",
        ] {
            assert!(!accepts(invalid));
        }
        scripted_request(42);
        assert!(!SCRIPT_ACTIVE.load(Ordering::Relaxed));
    }

    #[test]
    fn script_times_only_first_matching_loading_presentation() {
        let mut p = ScriptProbe::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        p.draw(1, start, Some(1), true); // startup restore, no manual request
        p.request(42, at(1));
        p.draw(2, at(2), Some(42), false);
        assert_eq!(p.present(2, Some(at(5))), None);
        p.draw(3, at(7), Some(42), true);
        p.draw(4, at(8), Some(42), true);
        p.draw(5, at(9), None, false); // worker beats the Metal callback
        assert_eq!(p.present(3, Some(at(14))), Some(13000));
        assert_eq!(p.present(4, Some(at(20))), None);
        assert_eq!(p.present(5, Some(at(30))), None);
    }

    #[test]
    fn script_replacement_and_completion_cannot_reuse_an_old_frame() {
        let mut p = ScriptProbe::default();
        let t = Instant::now();
        p.request(1, t);
        p.draw(1, t, Some(1), true);
        p.request(2, t);
        assert_eq!(p.present(1, Some(t)), None);
        p.draw(2, t, None, false);
        p.draw(3, t, Some(2), true);
        assert_eq!(p.present(3, Some(t)), None);
        p.request(2, t); // unchanged loading indicator
        assert!(p.request.is_none());
        p.request(3, t);
        p.draw(4, t, Some(4), true);
        assert_eq!(p.present(4, Some(t)), None);
        assert!(p.request.is_none());
    }

    #[test]
    fn script_rejects_missing_or_impossible_timestamps_and_bounds_inflight_frames() {
        let mut p = ScriptProbe::default();
        let t = Instant::now();
        p.request(1, t);
        for seq in 1..=3 {
            p.draw(seq, t + Duration::from_millis(seq), Some(1), true);
        }
        assert_eq!(p.present(1, None), None);
        assert_eq!(p.present(2, Some(t)), None);
        assert_eq!(
            p.present(3, Some(t + Duration::from_millis(20))),
            Some(20000)
        );
        p.request(2, t);
        for seq in 4..=100 {
            p.draw(seq, t, Some(2), true);
        }
        assert!(p.frames.is_empty() && p.request.is_none());
    }

    fn setup() -> (Tracker, View, Instant) {
        let mut t = Tracker::default();
        let view = View {
            analysis: true,
            record_visible: true,
            readout: true,
            ..View::default()
        };
        let now = Instant::now();
        t.draw(0, now, None, view);
        assert_eq!(t.present(0, Some(now)), None);
        (t, view, now + Duration::from_millis(1))
    }

    #[test]
    fn first_timestamp_for_same_change_after_discard_only_once() {
        let (mut t, mut v, input) = setup();
        v.cursor = 7;
        for seq in 1..=3 {
            t.draw(seq, input + Duration::from_millis(seq), Some(input), v);
        }
        assert_eq!(t.present(99, Some(input)), None);
        assert_eq!(t.present(1, None), None);
        assert_eq!(
            t.present(2, Some(input + Duration::from_millis(121))),
            Some(121000)
        );
        assert_eq!(t.present(3, Some(input + Duration::from_millis(138))), None);
    }

    #[test]
    fn hover_and_automatic_changes_do_not_supply_samples() {
        let (mut t, mut v, input) = setup();
        t.draw(1, input, Some(input), v);
        v.cursor += 1;
        t.draw(2, input, Some(input), v);
        assert_eq!(t.present(2, Some(input)), None);
        for seq in 3..=5 {
            v.cursor += 1;
            v.automatic = seq != 5;
            let now = input + Duration::from_millis(seq);
            t.draw(seq, now, Some(now), v);
            assert_eq!(t.present(seq, Some(now)), None);
        }
    }

    #[test]
    fn loading_requires_drawn_status_and_completion_is_background() {
        let (_, old, _) = setup();
        let mut v = View {
            loading: Some(42),
            ..old
        };
        assert_eq!(v.change(old), None);
        v.status = true;
        assert_eq!(v.change(old), Some("loading"));
        let fallback = View {
            restoring: true,
            ..v
        };
        assert_eq!(fallback.change(old), None);
        let done = View {
            record: Record::History(42),
            ..old
        };
        assert_eq!(done.change(v), None);
        assert_eq!(done.change(old), Some("record"));
        let asynchronous = View {
            loaded_by_worker: true,
            ..done
        };
        assert_eq!(asynchronous.change(old), None);
    }

    #[test]
    fn in_flight_changes_keep_independent_dispatch_times() {
        let (mut t, mut v, input) = setup();
        v.split = true;
        t.draw(1, input, Some(input), v);
        let second = input + Duration::from_millis(7);
        v.satellites[1] = Some(31);
        t.draw(2, second, Some(second), v);
        assert_eq!(
            t.present(1, Some(input + Duration::from_millis(10))),
            Some(10000)
        );
        assert_eq!(
            t.present(2, Some(input + Duration::from_millis(25))),
            Some(18000)
        );
    }

    #[test]
    fn missing_callbacks_are_bounded_and_reverted_view_is_excluded() {
        let (mut t, v, input) = setup();
        t.draw(1, input, Some(input), View { split: true, ..v });
        let next = input + Duration::from_millis(1);
        t.draw(2, next, Some(next), v);
        assert_eq!(t.present(2, Some(next)), None);
        for seq in 3..200 {
            t.draw(seq, next, None, v);
        }
        assert_eq!(t.frames.len(), LIMIT);
        assert_eq!(t.present(3, Some(next)), None);
    }

    #[test]
    fn workbench_draw_exposes_panes_and_shared_cursor() {
        let mut s = State::default();
        s.show_example();
        let mut runtime = rune::Runtime::new(
            s,
            crate::workbench::view,
            (1568., 900.),
            rune::Env::default(),
        );
        runtime.frame(0.);
        let before = View::read(&runtime);
        assert!(before.analysis && before.readout);
        runtime.update(|s, _| s.page = Page::Tracking);
        runtime.frame(0.02);
        let page = View::read(&runtime);
        assert_eq!(page.change(before), Some("page"));
        runtime.update(|s, _| s.toggle_split());
        runtime.frame(0.02);
        assert_eq!(View::read(&runtime).change(page), Some("split"));
    }
}

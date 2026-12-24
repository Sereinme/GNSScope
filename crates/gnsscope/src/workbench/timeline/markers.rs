use super::*;
use crate::loss::{History, Incident};
use crate::{
    config::Settings,
    preferences::Language,
    receiver::Run,
    telemetry::{Telemetry, event_kind, event_prn},
};
use std::{
    borrow::Cow,
    cell::{OnceCell, Ref, RefCell},
    rc::Rc,
    sync::Arc,
};

const SPACING: f32 = 12.;
const EVENT_ROW_HEIGHT: f32 = 10.;

#[derive(Debug, PartialEq, Eq)]
struct Event {
    ms: usize,
    kind: Cow<'static, str>,
    prn: Option<u8>,
    incident: Option<Incident>,
}

impl Event {
    fn priority(&self) -> u8 {
        match self.incident {
            Some(Incident::ConfirmedLoss) => 6,
            Some(Incident::Restored) => 5,
            _ => priority(&self.kind),
        }
    }
    fn color_key(&self) -> &str {
        self.incident
            .map(Incident::key)
            .unwrap_or(self.kind.as_ref())
    }

    fn title(&self, language: Language) -> Cow<'_, str> {
        self.incident.map_or_else(
            || Cow::Borrowed(self.kind.as_ref()),
            |class| Cow::Owned(i18n::translated(language, class.short())),
        )
    }
}

fn priority(kind: &str) -> u8 {
    match kind {
        "LOSS" | "lock-restored" => 5,
        "FIX" => 4,
        "REACQ" => 3,
        "NAV" => 2,
        _ => 1,
    }
}

fn collect<'a>(
    epochs: impl IntoIterator<Item = (usize, &'a Telemetry, bool)>,
    (start, span): (usize, usize),
    locked_prns: Option<&[bool; 256]>,
) -> Vec<Event> {
    let end = start.saturating_add(span);
    let mut history = History::default();
    let mut marks = Vec::new();
    for (epoch, (ms, telemetry, first_detection)) in epochs.into_iter().enumerate() {
        if ms > end {
            break;
        }
        let frame = history.advance(epoch, telemetry);
        if ms < start {
            continue;
        }
        let before = marks.len();
        for (ordinal, line) in telemetry.events.iter().enumerate() {
            let kind = event_kind(line);
            let prn = event_prn(line);
            if matches!(kind, "" | "MORE") {
                continue;
            }
            if let Some(locked_prns) = locked_prns
                && matches!(kind, "ACQ" | "TRK" | "LOSS" | "REACQ")
                && !prn.is_some_and(|prn| {
                    locked_prns[usize::from(prn)]
                        || ((1..=32).contains(&prn) && matches!(kind, "LOSS" | "REACQ"))
                })
            {
                continue;
            }
            let kind = [
                "ACQ", "TRK", "NAV", "FIX", "LOSS", "REACQ", "NOFIX", "LOST", "DROP", "RECOVERY",
                "BIT", "EPH",
            ]
            .into_iter()
            .find(|known| *known == kind)
            .map_or_else(|| Cow::Owned(kind.to_owned()), Cow::Borrowed);
            marks.push(Event {
                ms,
                kind,
                prn,
                incident: frame.class(ordinal),
            });
        }
        marks.extend(
            frame
                .snapshot_recoveries()
                .filter(|&prn| locked_prns.is_none_or(|prns| prns[usize::from(prn)]))
                .map(|prn| Event {
                    ms,
                    kind: "lock-restored".into(),
                    prn: Some(prn),
                    incident: Some(Incident::Restored),
                }),
        );
        if first_detection && marks.len() == before && locked_prns.is_none() {
            marks.push(Event {
                ms,
                kind: "ACQ".into(),
                prn: None,
                incident: None,
            });
        }
    }
    marks
}

struct Cluster {
    x: f32,
    start: usize,
    end: usize,
    primary: usize,
    detail: OnceCell<Arc<str>>,
}

fn cluster(events: &[Event], (start, span): (usize, usize), width: f32) -> Vec<Cluster> {
    let mut clusters: Vec<Cluster> = Vec::new();
    for (i, event) in events.iter().enumerate() {
        let x = scale_x((event.ms - start) as f32 / span.max(1) as f32, width);
        // Anchor at the first timestamp to bound the cluster extent and keep a
        // dense chain of nearby events from collapsing the entire visible row.
        if let Some(previous) = clusters.last_mut()
            && x - previous.x < SPACING
        {
            previous.end = i + 1;
            if event.priority() > events[previous.primary].priority() {
                previous.primary = i;
            }
        } else {
            clusters.push(Cluster {
                x,
                start: i,
                end: i + 1,
                primary: i,
                detail: OnceCell::new(),
            });
        }
    }
    clusters
}

pub(super) struct Markers {
    events: Vec<Event>,
    range: (usize, usize),
    layout: RefCell<(f32, Vec<Cluster>)>,
    counts: OnceCell<[usize; 2]>,
    heading: String,
    language: Language,
}

// Keep one visible interval. The completed run fixes the sample rate, epochs
// and set of locked PRNs. Geometry is recomputed by layout when width changes.
#[derive(Default)]
pub(crate) struct MarkerCache(RefCell<Option<SavedMarkers>>);

struct SavedMarkers {
    id: i64,
    locked_only: bool,
    marks: Rc<Markers>,
}

impl MarkerCache {
    pub(super) fn get(
        &self,
        state: &State,
        run: &Run,
        range: (usize, usize),
        locked_prns: Option<&[bool; 256]>,
    ) -> Rc<Markers> {
        let enabled = state.ui.timeline_events;
        let language = state.ui.language;
        let id = state.completed_run_id().filter(|_| enabled);
        let locked_only = locked_prns.is_some();
        let mut cache = self.0.borrow_mut();
        if let Some(saved) = cache.as_ref()
            && Some(saved.id) == id
            && saved.locked_only == locked_only
            && saved.marks.range == range
            && saved.marks.language == language
        {
            return saved.marks.clone();
        }
        let marks = Markers::new(
            run,
            state.shown_settings(),
            range,
            locked_prns,
            enabled,
            language,
        );
        *cache = id.map(|id| SavedMarkers {
            id,
            locked_only,
            marks: marks.clone(),
        });
        marks
    }
}

impl Markers {
    fn new(
        run: &Run,
        cfg: Settings,
        range: (usize, usize),
        locked_prns: Option<&[bool; 256]>,
        enabled: bool,
        language: Language,
    ) -> Rc<Self> {
        let events = if enabled {
            collect(
                run.epochs.iter().enumerate().map(|(i, e)| {
                    (
                        run.epoch_ms(i, cfg),
                        &e.telemetry,
                        run.detection.is_some_and(|d| d.epoch == i),
                    )
                }),
                range,
                locked_prns,
            )
        } else {
            Vec::new()
        };
        Rc::new(Self {
            events,
            range,
            layout: RefCell::new((0., Vec::new())),
            counts: OnceCell::new(),
            heading: i18n::translated(language, "Events"),
            language,
        })
    }

    fn layout(&self, width: f32) -> Ref<'_, [Cluster]> {
        if self.layout.borrow().0 != width {
            *self.layout.borrow_mut() = (width, cluster(&self.events, self.range, width));
        }
        Ref::map(self.layout.borrow(), |(_, clusters)| clusters.as_slice())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    // Count the same visible events as the scrubber, before pixel clustering.
    // An unsuccessful trial or a reacquisition detection is not a lock transition.
    fn lock_counts(&self) -> [usize; 2] {
        *self.counts.get_or_init(|| {
            let mut counts = [0; 2];
            for event in &self.events {
                match event.incident {
                    Some(Incident::ConfirmedLoss) => counts[0] += 1,
                    Some(Incident::Restored) => counts[1] += 1,
                    _ => {}
                }
            }
            counts
        })
    }

    pub(super) fn lock_summary(&self, t: Theme) -> Option<El> {
        let counts = self.lock_counts();
        if counts == [0; 2] {
            return None;
        }
        let mut legend = row()
            .key("timeline-event-legend")
            .pin(Some(0.), Some(0.), None, Some(0.))
            .center_y()
            .gap(RELATED_GAP)
            .transition(Transition::none())
            .instant_changes()
            .child(el().key("event-legend").w(1.).h(14.).fill(t.separator));
        for (incident, count) in [Incident::ConfirmedLoss, Incident::Restored]
            .into_iter()
            .zip(counts)
        {
            if count == 0 {
                continue;
            }
            let name = i18n::translated(self.language, incident.short());
            let color = ink(incident.key(), t);
            legend = legend.child(
                row()
                    .center_y()
                    .gap(ITEM_GAP)
                    .child(
                        canvas(
                            Shape::new().fill([[3.5, 0.], [7., 3.5], [3.5, 7.], [0., 3.5]], color),
                        )
                        .size(7., 7.),
                    )
                    .child(
                        literal(format!("{name} {count}"), UI_DETAIL, t.muted)
                            .key(format!("timeline-{}", incident.key())),
                    )
                    .help(
                        self.language
                            .choose("Events in the visible time range", "当前时间范围内的事件"),
                    ),
            );
        }
        Some(legend)
    }

    pub(super) fn draw(&self, mut shape: Shape, t: Theme, width: f32) -> Shape {
        for group in self.layout(width).iter() {
            let x = group.x;
            let kind = self.events[group.primary].kind.as_ref();
            let c = ink(self.events[group.primary].color_key(), t);
            shape = if matches!(kind, "LOSS" | "FIX" | "REACQ" | "ACQ" | "lock-restored")
                || self.events[group.primary].incident == Some(Incident::Restored)
            {
                shape.fill([[x, 1.], [x + 3.6, 4.6], [x, 8.2], [x - 3.6, 4.6]], c)
            } else {
                shape.rounded_rect([x - 2., 2.5, 4., 4.], 2., c)
            };
            if group.end - group.start > 1 {
                shape = shape.rounded_rect([x - 4., 8.5, 8., 1.], 0.5, c.alpha(0.75));
            }
        }
        shape
    }

    pub(super) fn detail(&self, x: f32, y: f32, width: f32) -> Option<Arc<str>> {
        if self.is_empty()
            || width <= 2. * PLOT_PAD
            || !(0. ..EVENT_ROW_HEIGHT).contains(&y)
            || !(0. ..=width).contains(&x)
        {
            return None;
        }
        let layout = self.layout(width);
        // Hit regions are centered on the painted glyph and never overlap.
        let group = layout.get(layout.partition_point(|g| g.x + SPACING / 2. <= x))?;
        if (group.x - x).abs() > SPACING / 2. {
            return None;
        }
        Some(
            group
                .detail
                .get_or_init(|| self.describe(group).into())
                .clone(),
        )
    }

    fn describe(&self, group: &Cluster) -> String {
        let events = &self.events[group.start..group.end];
        let primary = &self.events[group.primary];
        let mut text = format!(
            "{} ×{} · {}",
            self.heading,
            events.len(),
            primary.title(self.language)
        );
        if let Some(prn) = primary.prn {
            text.push_str(&format!(" G{prn:02}"));
        }
        if let Some(second) = events
            .iter()
            .filter(|event| event.color_key() != primary.color_key())
            .max_by_key(|event| event.priority())
        {
            text.push_str(&format!(" / {}", second.title(self.language)));
            if events.iter().any(|e| {
                e.color_key() != primary.color_key() && e.color_key() != second.color_key()
            }) {
                text.push_str(" …");
            }
        }
        let (first, last) = (events[0].ms, events[events.len() - 1].ms);
        let time = if first == last {
            time_readout(first)
        } else if last < 1000 {
            format!("{first}–{last} ms")
        } else {
            format!("{:.3}–{:.3} s", first as f64 / 1000., last as f64 / 1000.)
        };
        format!("{text} · {time}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::{Channel, Satellite};

    fn telemetry(events: &[&str], healthy: &[u8]) -> Telemetry {
        Telemetry {
            events: events.iter().map(|event| (*event).into()).collect(),
            satellites: healthy
                .iter()
                .map(|&prn| Satellite {
                    prn,
                    channel: Channel::Healthy,
                    cn0: None,
                    doppler: None,
                    pseudorange: None,
                    angles: None,
                })
                .collect(),
            ..Telemetry::default()
        }
    }

    #[test]
    fn lock_history_is_per_prn_ordered_and_extends_before_the_window() {
        let epochs = [
            telemetry(&["LOSS G16", "REACQ G16 searching"], &[]),
            telemetry(
                &["LOSS G16", "TRK G16 locked", "LOSS G16", "LOSS G07"],
                &[7],
            ),
            telemetry(
                &["LOSS G07", "LOSS G09", "REACQ G16 searching", "FIX Raw"],
                &[],
            ),
            telemetry(&["LOSS G16"], &[]),
        ];
        let input = || {
            epochs
                .iter()
                .enumerate()
                .map(|(ms, epoch)| (ms, epoch, false))
        };
        let mut prns = [false; 256];
        prns[7] = true;
        prns[16] = true;
        let incidents = |range| {
            collect(input(), range, Some(&prns))
                .into_iter()
                .map(|e| (e.ms, e.kind.into_owned(), e.prn, e.incident))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            incidents((0, 2)),
            [
                (0, "LOSS".into(), Some(16), Some(Incident::UnconfirmedLoss)),
                (0, "REACQ".into(), Some(16), Some(Incident::Reacquiring)),
                (1, "LOSS".into(), Some(16), Some(Incident::UnconfirmedLoss)),
                (1, "TRK".into(), Some(16), Some(Incident::LockUnconfirmed)),
                (1, "LOSS".into(), Some(16), Some(Incident::UnconfirmedLoss)),
                (1, "LOSS".into(), Some(7), Some(Incident::UnconfirmedLoss)),
                (2, "LOSS".into(), Some(7), Some(Incident::ConfirmedLoss)),
                (2, "LOSS".into(), Some(9), Some(Incident::UnconfirmedLoss)),
                (2, "REACQ".into(), Some(16), Some(Incident::Reacquiring)),
                (2, "FIX".into(), None, None),
            ]
        );
        assert_eq!(incidents((2, 1))[0].3, Some(Incident::ConfirmedLoss));
        assert_eq!(incidents((2, 1)).last().unwrap().0, 3);
        assert_eq!(collect(input(), (0, 1), None).len(), 6);
        assert_eq!(epochs[0].events, ["LOSS G16", "REACQ G16 searching"]);
    }

    #[test]
    fn replay_reuses_only_matching_markers_and_refreshes_live_data() {
        let mut state = State::default();
        state.show_example();
        state.latest_record = Some(1);
        let get = |s: &State, range, filtered: bool| {
            let run = s.display_run().unwrap();
            let locked = filtered.then(|| locked::prns(&run.epochs));
            s.transport.markers.get(s, run, range, locked.as_ref())
        };
        let full = (0, 12_000);
        let first = get(&state, full, true);
        assert_eq!(first.lock_counts(), [1, 1]);
        state.set_index(52);
        assert!(Rc::ptr_eq(&first, &get(&state, full, true)));
        let narrow = first.layout(24.).len();
        assert!(narrow < first.layout(1200.).len());
        let all = get(&state, full, false);
        assert!(!Rc::ptr_eq(&first, &all));
        state.ui.language = Language::Chinese;
        let translated = get(&state, full, false);
        assert_eq!(translated.heading, "事件");
        assert!(!Rc::ptr_eq(&all, &translated));
        assert_eq!(get(&state, (5_201, 1_199), false).lock_counts(), [0, 1]);
        state.ui.timeline_events = false;
        assert!(get(&state, (5_201, 1_199), false).is_empty());
        state.ui.timeline_events = true;
        assert_eq!(get(&state, full, true).lock_counts(), [1, 1]);
        state.latest_record = Some(2);
        state.run = Some(Run::default());
        assert!(get(&state, full, true).is_empty());
        state.latest_record = None;
        assert!(get(&state, full, true).is_empty());
        state.run = Some(crate::demo::run());
        assert_eq!(get(&state, full, true).lock_counts(), [1, 1]);
    }

    #[test]
    fn summary_counts_visible_transitions_before_clustering_and_uses_prior_history() {
        let run = crate::demo::run();
        let marks = |range, enabled| {
            Markers::new(
                &run,
                crate::demo::settings(),
                range,
                None,
                enabled,
                Language::English,
            )
        };
        let full = marks((0, 12_000), true);
        assert_eq!(full.lock_counts(), [1, 1]);
        assert_eq!(full.layout(24.).len(), 1);
        assert_eq!(full.lock_counts(), [1, 1]);
        assert_eq!(marks((0, 5_199), true).lock_counts(), [0, 0]);
        assert_eq!(marks((5_200, 1_199), true).lock_counts(), [1, 0]);
        assert_eq!(marks((5_201, 1_199), true).lock_counts(), [0, 1]);
        assert_eq!(marks((0, 12_000), false).lock_counts(), [0, 0]);
    }

    #[test]
    fn lock_metrics_keep_navigation_and_fix_and_skip_unverified_detection() {
        let empty = telemetry(&[], &[]);
        let mixed = telemetry(
            &[
                "ACQ G16",
                "TRK G16 start",
                "LOSS",
                "LOSS G16",
                "NAV G16 SF1",
                "FIX Raw",
            ],
            &[],
        );
        let mut prns = [false; 256];
        assert!(collect([(0, &empty, true)], (0, 1), Some(&prns)).is_empty());
        assert_eq!(collect([(0, &empty, true)], (0, 1), None)[0].kind, "ACQ");
        let kinds = |prns: &[bool; 256]| {
            collect([(0, &mixed, true)], (0, 1), Some(prns))
                .into_iter()
                .map(|e| e.kind)
                .collect::<Vec<_>>()
        };
        assert_eq!(kinds(&prns), ["LOSS", "NAV", "FIX"]);
        prns[16] = true;
        assert_eq!(kinds(&prns), ["ACQ", "TRK", "LOSS", "NAV", "FIX"]);
    }

    #[test]
    fn clusters_have_a_bounded_span_and_split_at_twelve_points_and_on_zoom() {
        let snapshots = [
            telemetry(&["NAV G07", "REACQ G16"], &[]),
            telemetry(&["FIX Raw"], &[]),
            telemetry(&["LOSS G16"], &[]),
            telemetry(&["ACQ G07"], &[]),
            telemetry(&["NAV G07"], &[]),
        ];
        let input = || {
            [0, 5, 10, 12, 100]
                .into_iter()
                .zip(&snapshots)
                .map(|(ms, e)| (ms, e, false))
        };
        let events = collect(input(), (0, 100), None);
        let geometry = |width| {
            cluster(&events, (0, 100), width)
                .into_iter()
                .map(|g| (g.end - g.start, events[g.primary].kind.as_ref()))
                .collect::<Vec<_>>()
        };
        assert_eq!(geometry(114.), [(4, "LOSS"), (1, "ACQ"), (1, "NAV")]);
        assert_eq!(geometry(113.), [(5, "LOSS"), (1, "NAV")]);
        let zoomed = collect(input(), (0, 12), None);
        let groups = cluster(&zoomed, (0, 12), 114.);
        assert_eq!(groups.len(), 4);
        assert_eq!(zoomed[groups[0].primary].kind, "REACQ");
        assert_eq!(zoomed[groups[1].primary].kind, "FIX");
        assert_eq!(groups.last().unwrap().x, 114. - PLOT_PAD);
    }

    #[test]
    fn details_share_painted_width_and_hit_only_the_event_row() {
        let epoch = telemetry(&["NAV G07", "FIX Raw", "LOSS G16"], &[]);
        let tail = telemetry(&["REACQ G16"], &[]);
        let marks = Markers {
            events: collect([(0, &epoch, false), (100, &tail, false)], (0, 1000), None),
            range: (0, 1000),
            layout: RefCell::new((0., Vec::new())),
            counts: OnceCell::new(),
            heading: i18n::translated(Language::Chinese, "Events"),
            language: Language::Chinese,
        };
        let first = marks.detail(PLOT_PAD, 0., 114.).unwrap();
        assert_eq!(marks.lock_counts(), [0, 0]);
        assert_eq!(&*first, "事件 ×4 · 失锁未确认 G16 / FIX … · 0–100 ms");
        assert!(Arc::ptr_eq(
            &first,
            &marks.detail(PLOT_PAD + 1., 9.99, 114.).unwrap()
        ));
        assert!(marks.detail(PLOT_PAD, 10., 114.).is_none());
        assert!(marks.detail(PLOT_PAD + 6., 5., 114.).is_none());
        assert_eq!(
            &*marks.detail(PLOT_PAD + 20., 5., 214.).unwrap(),
            "事件 ×1 · 重捕未确认 G16 · 100 ms"
        );
    }
}

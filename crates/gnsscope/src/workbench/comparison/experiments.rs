//! Independent multi-run analysis. Only preference metadata crosses restarts.
use super::*;
use crate::{Archive, Outcome, Record, config::Signal, preferences::Language};
use rune::TextEdit;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
mod data;
mod export;
pub(crate) use export::publication::recompute;
mod indexed;
#[cfg(test)]
mod indexed_tests;
mod plots;
mod report;
#[cfg(test)]
mod tests;
mod truth;
mod ui;

const KEY: &str = "experiments.v1";
const LIMIT: usize = 8;

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum FileOrigin {
    Recorded,
    Synthetic,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize, PartialEq, Debug)]
#[serde(default)]
struct Prefs {
    ids: Vec<i64>,
    base: Option<i64>,
    gps: bool,
    window: Option<[f64; 2]>,
    prn: Option<u8>,
    #[serde(skip)]
    require_cl: bool,
    // User declarations belong to this comparison only, never to the archive.
    #[serde(skip)]
    declared: std::collections::BTreeMap<i64, FileOrigin>,
}
impl Prefs {
    fn ready(&self, has_truth: bool) -> bool {
        matches!(self.ids.len(), 2..=LIMIT) || (self.ids.len() == 1 && has_truth)
    }

    fn normalize(&mut self, records: &[Record]) {
        let mut seen = Vec::new();
        for &id in &self.ids {
            if !seen.contains(&id) && records.iter().any(|r| r.id == id && eligible(r)) {
                seen.push(id)
            }
            if seen.len() == LIMIT {
                break;
            }
        }
        self.ids = seen;
        self.declared.retain(|id, _| self.ids.contains(id));
        if self.gps
            && records
                .iter()
                .any(|r| r.settings.l5() && self.ids.contains(&r.id))
        {
            self.gps = false;
            self.window = None;
        }
        if !records
            .iter()
            .any(|r| r.settings.signal == Signal::L2c && self.ids.contains(&r.id))
        {
            self.require_cl = false;
        }
        if !self.base.is_some_and(|id| self.ids.contains(&id)) {
            self.base = self.ids.first().copied()
        }
        self.window = self
            .window
            .filter(|&[a, b]| a >= 0. && a < b && b.is_finite());
        if self.ids.is_empty() {
            self.prn = None
        }
    }
}
fn eligible(r: &Record) -> bool {
    r.outcome == Outcome::Complete
        && matches!(r.settings.signal, Signal::L1 | Signal::L2c | Signal::L5)
}

#[derive(Clone, Default, PartialEq)]
enum Input {
    #[default]
    None,
    Static(truth::Point),
    File(PathBuf, u64),
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum Failure {
    Library,
    Snapshot(i64),
    Segments(i64),
    NoGps(i64),
    Order(i64),
    Overlap,
    File,
    Line(usize),
    Interval,
    Coordinates,
}
struct Request {
    prefs: Prefs,
    settings: Vec<Settings>,
    input: Input,
    cancel: Arc<AtomicBool>,
}
#[derive(Default)]
struct Cache {
    require_cl: bool,
    prn: Option<u8>,
    runs: std::collections::BTreeMap<i64, data::Series>,
    input: Input,
    truth: Option<truth::Truth>,
}
impl Cache {
    fn compute(&mut self, db: &Archive, q: &Request) -> Result<Option<report::Report>, Failure> {
        let p = &q.prefs;
        self.runs.retain(|id, s| {
            p.ids.contains(id)
                && (s.index.is_some()
                    || (self.prn == p.prn && (!s.l2 || self.require_cl == p.require_cl)))
        });
        self.require_cl = p.require_cl;
        self.prn = p.prn;
        if self.input != q.input {
            let value = match &q.input {
                Input::None => None,
                Input::Static(x) => Some(truth::Truth::Static(*x)),
                Input::File(path, _) => {
                    let f = std::fs::File::open(path).map_err(|_| Failure::File)?;
                    Some(
                        truth::Truth::read(std::io::BufReader::new(f), &q.cancel)
                            .map_err(Failure::Line)?,
                    )
                }
            };
            self.input = q.input.clone();
            self.truth = value;
        }
        if !p.ready(self.truth.is_some()) {
            return Ok(None);
        }
        for (&id, &settings) in p.ids.iter().zip(&q.settings) {
            if q.cancel.load(Ordering::Acquire) {
                return Ok(None);
            }
            if let std::collections::btree_map::Entry::Vacant(slot) = self.runs.entry(id) {
                let (run, metadata) = db
                    .comparison_snapshot(id, &q.cancel)
                    .ok()
                    .flatten()
                    .filter(|(run, _)| run.len() > 0)
                    .ok_or(if settings.l5() {
                        Failure::Segments(id)
                    } else {
                        Failure::Snapshot(id)
                    })?;
                let mut series = if settings.l5() {
                    indexed::Window::new(&run)
                        .ok_or(Failure::Segments(id))?
                        .series()
                } else if p.require_cl {
                    data::Series::filtered(&run, settings, p.prn, true)
                } else {
                    data::Series::reduce(&run, settings, p.prn)
                };
                series.snapshot = metadata;
                slot.insert(series);
            }
        }
        let series: Vec<_> = p.ids.iter().map(|id| &self.runs[id]).collect();
        report::compute(&series, p, self.truth.as_ref(), &q.cancel).map(Some)
    }
}

#[derive(Default)]
pub(crate) struct Experiments {
    prefs: Prefs,
    edits: [TextEdit; 4], // history, start, end, static XYZ
    page: usize,
    signal_filter: Option<Signal>,
    input: Input,
    revision: u64,
    worker: Option<mpsc::Sender<Request>>,
    cancel: Arc<AtomicBool>,
    busy: bool,
    dirty: bool,
    save_failed: bool,
    problem: Option<Failure>,
    validation: Option<Failure>,
    report: Option<Arc<report::Report>>,
    dynamic: bool,
    width: f32,
}
impl Drop for Experiments {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release)
    }
}
impl Experiments {
    pub(crate) fn blocks_restart(&self) -> bool {
        self.busy || self.save_failed
    }

    fn accept(
        &mut self,
        token: &Arc<AtomicBool>,
        result: Result<Option<report::Report>, Failure>,
        dynamic: bool,
    ) -> bool {
        if !Arc::ptr_eq(token, &self.cancel) || token.load(Ordering::Acquire) {
            return false;
        }
        self.busy = false;
        match result {
            Ok(report) => {
                self.report = report.map(Arc::new);
                self.dynamic = dynamic
            }
            Err(err) => self.problem = Some(err),
        }
        true
    }
}
impl State {
    pub(crate) fn forget_comparison_record(&mut self, id: i64) {
        if self
            .reference
            .as_ref()
            .is_some_and(|r| r.run_id == Some(id))
        {
            self.reference = None;
        }
        self.experiments.page = 0;
        if self.experiments.prefs.ids.contains(&id) {
            // Cancels in-flight work, normalizes the baseline and persists the
            // surviving IDs before the next comparison can be displayed.
            refresh(self, true);
        }
    }

    pub(crate) fn restore_experiments(&mut self) {
        let Some(db) = &self.archive else { return };
        let e = &mut self.experiments;
        match db.preference(KEY) {
            Ok(Some(value)) => {
                let Ok(mut p) = serde_json::from_str::<Prefs>(&value) else {
                    e.save_failed = true;
                    return;
                };
                p.normalize(&self.records);
                e.prefs = p;
                if let Some([a, b]) = e.prefs.window {
                    e.edits[1] = TextEdit::new(a.to_string());
                    e.edits[2] = TextEdit::new(b.to_string())
                }
                e.dirty = e.prefs.ready(false);
            }
            Ok(None) => (),
            Err(_) => e.save_failed = true,
        }
    }
}

fn worker(s: &State) -> Option<mpsc::Sender<Request>> {
    let db = s.archive.clone()?;
    let handle = s.handle.clone()?;
    let (tx, rx) = mpsc::channel::<Request>();
    std::thread::Builder::new()
        .name("experiment-analysis".into())
        .spawn(move || {
            let mut cache = Cache::default();
            while let Ok(mut q) = rx.recv() {
                while let Ok(next) = rx.try_recv() {
                    q = next
                }
                if q.cancel.load(Ordering::Acquire) {
                    continue;
                }
                let result = cache.compute(&db, &q);
                let dynamic = matches!(cache.truth, Some(truth::Truth::Dynamic(_)));
                if q.cancel.load(Ordering::Acquire) {
                    continue;
                }
                handle.update_if(move |s, _| s.experiments.accept(&q.cancel, result, dynamic));
            }
        })
        .ok()?;
    Some(tx)
}
fn refresh(s: &mut State, save: bool) {
    s.paper.close();
    if s.experiments.worker.is_none() {
        s.experiments.worker = worker(s)
    }
    let e = &mut s.experiments;
    e.cancel.store(true, Ordering::Release);
    e.cancel = Arc::default();
    e.busy = false;
    e.dirty = false;
    e.problem = None;
    e.validation = None;
    e.report = None;
    let gps = e.prefs.gps;
    e.prefs.normalize(&s.records);
    if gps != e.prefs.gps {
        e.edits[1] = TextEdit::default();
        e.edits[2] = TextEdit::default();
    }
    if save {
        e.save_failed = s.archive.as_ref().is_none_or(|db| {
            serde_json::to_string(&e.prefs).map_or(true, |value| db.remember(KEY, &value).is_err())
        });
    }
    let settings = e
        .prefs
        .ids
        .iter()
        .filter_map(|id| s.records.iter().find(|r| r.id == *id).map(|r| r.settings))
        .collect();
    let q = Request {
        prefs: e.prefs.clone(),
        settings,
        input: e.input.clone(),
        cancel: e.cancel.clone(),
    };
    if e.worker.as_ref().is_some_and(|tx| tx.send(q).is_ok()) {
        e.busy = true
    } else {
        e.worker = None;
        e.problem = Some(Failure::Library)
    }
}

#[allow(private_interfaces)] // Shell passes its private workbench theme through this entry point.
pub(crate) fn view(s: &State, t: Theme) -> El {
    scroll_pane("experiments-scroll", ui::content(s, t)).on_layout(|s: &mut State, [_, _, w, _]| {
        s.experiments.width = w;
        if s.experiments.dirty {
            refresh(s, false)
        }
    })
}

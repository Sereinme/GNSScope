mod export;
mod picker;

use super::super::{inspector::Readout, widgets::card};
use super::matrix::{DEFAULT_ROTATION, Scan, Span};
use super::plots;
use crate::preferences::Language;
use crate::receiver::Source;
use crate::telemetry::{AcqGrid, AcqRecord, Telemetry};
use crate::workbench::{
    BODY, CONTROL_RADIUS, GROUP_GAP, ITEM_GAP, Icon, KEY_READING, MONO, NAV_DETAIL, PANEL_INSET,
    READING, READING_LABEL, RELATED_GAP, Theme, activate_button, activate_choice, badge,
    empty_message, icon_button, icons::grouped_icon, label, section_title, segment_bar,
    source_title, text_segment,
};
use crate::{State, i18n};
use rune::{El, col, row};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::{Arc, Weak};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Mode {
    #[default]
    Heatmap,
    Surface,
    Overview,
}

#[derive(Clone, Copy)]
pub(super) struct Camera {
    pub spans: [Span; 2],
    pub fixed: [usize; 2],
    pub hover: Option<(plots::Plot, [usize; 2])>,
    pub rotation: [f32; 2],
}

struct Validation {
    // Keep the allocation identity reserved even when validation failed.
    _grid: Weak<AcqGrid>,
    scan: Option<Rc<Scan>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct ScanKey {
    prn: u8,
    at_ms: u32,
    simulated: bool,
    shape: [usize; 2],
}

impl ScanKey {
    fn of(grid: &AcqGrid) -> Self {
        Self {
            prn: grid.prn,
            at_ms: grid.at_ms,
            simulated: grid.simulated,
            shape: [grid.doppler_hz.len(), grid.code_chips.len()],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench::diagnostics) struct Selection {
    local_prn: Option<u8>,
    picked: Option<ScanKey>,
    follow_latest: bool,
    fixed: Option<(ScanKey, [usize; 2], [u32; 2])>,
    db: bool,
}

fn coordinates(grid: &AcqGrid, [row, col]: [usize; 2]) -> Option<[u32; 2]> {
    let hz = *grid.doppler_hz.get(row)?;
    let chips = *grid.code_chips.get(col)?;
    (hz.is_finite() && chips.is_finite()).then(|| [hz.to_bits(), chips.to_bits()])
}

impl Camera {
    fn new(scan: &Scan) -> Self {
        let mut camera = Self::full(scan);
        camera.home_peak(scan, true);
        camera
    }

    fn full(scan: &Scan) -> Self {
        Self {
            spans: scan.full(),
            fixed: if scan.max > 0.0 { scan.peak() } else { [0, 0] },
            hover: None,
            rotation: DEFAULT_ROTATION,
        }
    }

    pub fn point(self) -> [usize; 2] {
        self.hover.map_or(self.fixed, |(_, point)| point)
    }

    pub fn home_peak(&mut self, scan: &Scan, zoom: bool) {
        if scan.max > 0.0 {
            self.fixed = scan.peak();
            self.hover = None;
            self.spans = if zoom {
                scan.around_peak()
            } else {
                scan.full()
            };
        }
    }
}

#[derive(Default)]
pub(in crate::workbench::diagnostics) struct Explorer {
    mode: Mode,
    db: bool,
    local_prn: Option<u8>,
    choose_prn: bool,
    picked: Option<Weak<AcqGrid>>,
    follow_latest: bool,
    camera: Option<(Weak<AcqGrid>, Camera)>,
    pub(super) drag: Option<plots::Gesture>,
    pub(super) plot_sizes: [[f32; 2]; 4],
    validated: RefCell<HashMap<usize, Validation>>,
    pub(super) heat: RefCell<Option<plots::HeatTiles>>,
}

impl Explorer {
    pub fn selection(&self) -> Selection {
        let fixed = self.camera.as_ref().and_then(|(weak, camera)| {
            let grid = weak.upgrade()?;
            // Hover and zoom also instantiate a camera at the default point.
            let scan = self.valid(&grid)?;
            if camera.fixed == Camera::full(&scan).fixed {
                return None;
            }
            Some((
                ScanKey::of(&grid),
                camera.fixed,
                coordinates(&grid, camera.fixed)?,
            ))
        });
        Selection {
            local_prn: self.local_prn,
            picked: self
                .picked
                .as_ref()
                .and_then(Weak::upgrade)
                .map(|g| ScanKey::of(&g)),
            follow_latest: self.follow_latest,
            fixed,
            db: self.db,
        }
    }

    pub fn restore_selection(&mut self, saved: Selection, run: &crate::receiver::Run) {
        self.follow_focus();
        let grids = || run.epochs.iter().flat_map(|e| &e.telemetry.acq_grids);
        self.local_prn = saved.local_prn.filter(|prn| {
            (1..=32).contains(prn)
                && (grids().any(|g| g.prn == *prn)
                    || run
                        .epochs
                        .iter()
                        .any(|e| e.telemetry.acquisitions.iter().any(|r| r.prn == *prn)))
        });
        self.db = saved.db && grids().next().is_some();
        self.follow_latest =
            saved.follow_latest && saved.picked.is_none() && grids().next().is_some();
        let resolve = |key: ScanKey| {
            if !(1..=32).contains(&key.prn) || saved.local_prn.is_some_and(|p| p != key.prn) {
                return None;
            }
            let mut matching = grids().filter(|g| ScanKey::of(g) == key);
            let grid = matching.next()?;
            if matching.any(|other| !Arc::ptr_eq(grid, other)) {
                return None;
            }
            self.valid(grid)
        };
        let picked = saved.picked.and_then(resolve);
        let fixed = saved.fixed.and_then(|(key, point, coords)| {
            let scan = resolve(key)?;
            (coordinates(&scan.grid, point)? == coords).then_some((scan, point))
        });
        self.picked = picked.map(|scan| Arc::downgrade(&scan.grid));
        if let Some((scan, point)) = fixed {
            let mut camera = Camera::full(&scan);
            camera.fixed = point;
            self.camera = Some((Arc::downgrade(&scan.grid), camera));
        }
    }

    pub fn shows_matrix(&self) -> bool {
        self.mode != Mode::Overview
    }

    pub fn clear_gesture(&mut self) {
        self.drag = None;
        self.choose_prn = false;
        if let Some((_, camera)) = &mut self.camera {
            camera.hover = None;
        }
    }

    pub fn follow_focus(&mut self) {
        self.local_prn = None;
        self.picked = None;
        self.follow_latest = false;
        self.camera = None;
        self.clear_gesture();
    }

    fn select_prn(&mut self, prn: Option<u8>) {
        if self.local_prn != prn {
            self.follow_focus();
            self.local_prn = prn;
        }
    }

    fn pick(&mut self, grid: Option<Weak<AcqGrid>>) {
        self.follow_latest = grid.is_none();
        self.picked = grid;
        self.camera = None;
        self.clear_gesture();
    }

    fn valid(&self, grid: &Arc<AcqGrid>) -> Option<Rc<Scan>> {
        self.validated
            .borrow_mut()
            .entry(grid_id(grid))
            .or_insert_with(|| Validation {
                _grid: Arc::downgrade(grid),
                scan: Scan::validate(grid),
            })
            .scan
            .clone()
    }

    pub(super) fn camera(&self, scan: &Scan) -> Camera {
        self.camera
            .as_ref()
            .filter(|(grid, _)| matches_grid(grid, &scan.grid))
            .map_or_else(|| Camera::new(scan), |(_, camera)| *camera)
    }

    pub(super) fn edit(&mut self, scan: &Scan) -> &mut Camera {
        if self
            .camera
            .as_ref()
            .is_none_or(|(grid, _)| !matches_grid(grid, &scan.grid))
        {
            self.camera = Some((Arc::downgrade(&scan.grid), Camera::new(scan)));
        }
        &mut self.camera.as_mut().unwrap().1
    }

    pub(super) fn exit_plot(&mut self, scan: &Scan, plot: plots::Plot) -> bool {
        if let Some((grid, camera)) = &mut self.camera
            && matches_grid(grid, &scan.grid)
            && camera.hover.is_some_and(|(owner, _)| owner == plot)
        {
            camera.hover = None;
            return true;
        }
        false
    }
}

fn grid_id(grid: &Arc<AcqGrid>) -> usize {
    Arc::as_ptr(grid) as usize
}

fn matched_record<'a>(telemetry: &'a Telemetry, grid: &AcqGrid) -> Option<&'a AcqRecord> {
    let mut records = telemetry
        .acquisitions
        .iter()
        .filter(|record| grid.matches(record));
    let record = records.next()?;
    (records.next().is_none()
        && telemetry
            .acq_grids
            .iter()
            .filter(|grid| grid.matches(record))
            .count()
            == 1)
        .then_some(record)
}

pub(super) fn matches_grid(id: &Weak<AcqGrid>, grid: &Arc<AcqGrid>) -> bool {
    std::ptr::eq(id.as_ptr(), Arc::as_ptr(grid))
}

struct Catalog<'a> {
    raw: Vec<&'a Arc<AcqGrid>>,
    prns: BTreeSet<u8>,
    prn: Option<u8>,
    scans: Vec<Rc<Scan>>,
    current: Option<usize>,
    records: HashMap<usize, &'a AcqRecord>,
    now: usize,
}

impl<'a> Catalog<'a> {
    fn at(state: &crate::workspace::Analysis<'a>) -> Self {
        let explorer = &state.diagnostics.acquisition;
        let now = state.cursor_ms();
        let preferred = explorer.local_prn.or(state.focus_prn);
        let mut prns: BTreeSet<_> = explorer.local_prn.into_iter().collect();
        let mut raw = Vec::new();
        let mut seen = HashSet::new();
        let mut records = HashMap::new();
        if let Some(run) = state.shared().display_run() {
            for epoch in &run.epochs {
                prns.extend(
                    epoch
                        .telemetry
                        .acquisitions
                        .iter()
                        .filter(|record| {
                            record.at_ms as usize <= now && (1..=32).contains(&record.prn)
                        })
                        .map(|record| record.prn),
                );
                for grid in &epoch.telemetry.acq_grids {
                    if grid.at_ms as usize <= now && (1..=32).contains(&grid.prn) {
                        prns.insert(grid.prn);
                    }
                    if seen.insert(grid_id(grid)) {
                        raw.push(grid);
                        if grid.at_ms as usize <= now
                            && let Some(record) = matched_record(&epoch.telemetry, grid)
                        {
                            records.insert(grid_id(grid), record);
                        }
                    }
                }
            }
        }
        explorer
            .validated
            .borrow_mut()
            .retain(|id, _| seen.contains(id));
        raw.sort_by_key(|grid| (grid.at_ms, grid.prn));
        let reached = |grid: &Arc<AcqGrid>| grid.at_ms as usize <= now;
        let detected = |grid: &Arc<AcqGrid>| {
            records
                .get(&grid_id(grid))
                .is_some_and(|record| record.detected)
        };
        let prn = preferred.or_else(|| {
            // Prefer the first retained detection over noise-only scans, with no global focus change.
            let eligible = || raw.iter().filter(|grid| reached(grid));
            eligible()
                .find(|grid| detected(grid) && explorer.valid(grid).is_some())
                .or_else(|| eligible().find(|grid| explorer.valid(grid).is_some()))
                .map(|grid| grid.prn)
        });
        let scans: Vec<_> = raw
            .iter()
            .filter(|grid| Some(grid.prn) == prn && reached(grid))
            .filter_map(|grid| explorer.valid(grid))
            .collect();
        let current = explorer
            .picked
            .as_ref()
            .and_then(|picked| {
                scans
                    .iter()
                    .position(|scan| matches_grid(picked, &scan.grid))
            })
            .or_else(|| {
                if preferred.is_none() && !explorer.follow_latest {
                    scans.iter().rposition(|scan| detected(&scan.grid))
                } else {
                    None
                }
            })
            .or_else(|| scans.len().checked_sub(1));
        Self {
            raw,
            prns,
            prn,
            scans,
            current,
            records,
            now,
        }
    }

    // Reserve the same selector space for every PRN at this cursor. Changing
    // satellite must not reflow the toolbar or move a plot under the pointer.
    fn needs_selector(&self, explorer: &Explorer) -> bool {
        // Check the contents only for repeated PRNs. Validation of a large
        // grid is cached, and a single scan never needs paging.
        let mut first = [None; 33];
        self.raw.iter().any(|grid| {
            if grid.at_ms as usize > self.now || !(1..=32).contains(&grid.prn) {
                return false;
            }
            let slot = &mut first[usize::from(grid.prn)];
            if let Some(earlier) = *slot
                && explorer.valid(earlier).is_some()
            {
                return explorer.valid(grid).is_some();
            }
            *slot = Some(*grid);
            false
        })
    }

    fn missing_matrix(&self) -> (&'static str, &'static str, &'static str) {
        let invalid = (
            "The saved PCPS matrix is invalid. Reanalyze the original recording.",
            "Invalid matrix",
            "矩阵无效",
        );
        let ahead = ("Ahead of replay cursor", "晚于回放游标");
        if self.raw.is_empty() {
            return (
                "No PCPS matrix was saved. Reanalyze the original recording to inspect the search grid.",
                "No saved matrix",
                "未保存矩阵",
            );
        }
        if self.prn.is_none() {
            return if self.raw.iter().any(|grid| grid.at_ms as usize <= self.now) {
                invalid
            } else {
                (
                    "The first saved scan is ahead of the replay cursor. Move the cursor forward to view it.",
                    ahead.0,
                    ahead.1,
                )
            };
        }
        let matching = || self.raw.iter().filter(|grid| Some(grid.prn) == self.prn);
        if matching().any(|grid| grid.at_ms as usize <= self.now) {
            invalid
        } else if matching().next().is_some() {
            (
                "The first saved scan for this PRN is ahead of the replay cursor. Move the cursor forward to view it.",
                ahead.0,
                ahead.1,
            )
        } else {
            (
                "No PCPS matrix was saved for this PRN. Choose another PRN or reanalyze the original recording.",
                "No matrix for this PRN",
                "此卫星无矩阵",
            )
        }
    }

    fn next_scan_time(&self) -> Option<u32> {
        self.raw
            .iter()
            .find(|grid| Some(grid.prn) == self.prn && grid.at_ms as usize > self.now)
            .map(|grid| grid.at_ms)
    }
}

pub(super) fn inspector_rows(state: &State) -> Vec<Readout> {
    let catalog = Catalog::at(&state.analysis(state.active_side()));
    let explorer = &state.diagnostics.acquisition;
    let lang = state.ui.language;
    let tr = |text| i18n::translated(lang, text);
    let local = |en: &str, zh: &str| match lang {
        Language::English => en.to_owned(),
        Language::Chinese => zh.to_owned(),
    };
    let missing = || local("Unavailable", "缺测");
    // A locally selected scan can belong to a different satellite than the pinned channel.
    let mut rows = vec![Readout {
        name: tr("Current PRN"),
        value: catalog.prn.map_or_else(missing, |prn| format!("G{prn:02}")),
        prn: catalog.prn,
    }];
    let mut measurement = |name, value: Option<String>| {
        rows.push((name, value.unwrap_or_else(missing)).into());
    };
    let scan = catalog.current.map(|i| &catalog.scans[i]);
    // Legacy history can identify a result for a PRN and time, but has no
    // retained scan index or absolute power. Tied, conflicting results are ambiguous.
    let legacy = if scan.is_none() {
        legacy_record(state, &catalog)
    } else {
        None
    };
    let record = match scan {
        Some(scan) => catalog.records.get(&grid_id(&scan.grid)).copied(),
        None => legacy.map(|(record, _)| record),
    };
    let provenance = scan.map_or_else(
        || {
            let (_, en, zh) = catalog.missing_matrix();
            let availability = local(en, zh);
            if let Some((_, simulated)) = legacy {
                let source = if !simulated && state.displayed_source().is_none() {
                    local("Peak record", "峰值记录")
                } else {
                    tr(scan_source(state, simulated))
                };
                format!("{source} · {availability}")
            } else {
                availability
            }
        },
        |scan| tr(scan_source(state, scan.grid.simulated)),
    );
    measurement(local("Scan source", "扫描来源"), Some(provenance));
    measurement(
        tr("Saved scan"),
        catalog.current.map(|i| scan_index(i, catalog.scans.len())),
    );
    measurement(
        local("Scan time", "扫描时间"),
        scan.map(|scan| scan.grid.at_ms)
            .or_else(|| record.map(|record| record.at_ms))
            .map(scan_time),
    );
    measurement(
        local("Detection", "捕获判定"),
        Some(tr(detection_status(record))),
    );
    let peak = scan
        .filter(|scan| scan.max > 0.0)
        .map(|scan| {
            let [r, c] = scan.peak();
            (scan.grid.doppler_hz[r], scan.grid.code_chips[c])
        })
        .or_else(|| legacy.map(|(record, _)| (record.doppler_hz, record.code_phase)));
    measurement(
        local("Peak power (linear)", "峰值功率（线性）"),
        scan.map(|scan| peak_power(scan.max)),
    );
    let doppler = |v: f32| v.is_finite().then(|| format!("{v:+.3} Hz"));
    let code = |v: f32| v.is_finite().then(|| format!("{v:.4} chip"));
    measurement(tr("Code phase (chip)"), peak.and_then(|(_, v)| code(v)));
    measurement(tr("Doppler (Hz)"), peak.and_then(|(v, _)| doppler(v)));
    measurement(tr("PEAK/MEAN"), peak.and_then(|_| peak_ratio(record)));
    let threshold = state.shown_settings().acquisition_threshold;
    measurement(
        tr("THRESHOLD"),
        (state.display_run().is_some() && threshold.is_finite() && threshold > 0.0)
            .then(|| format!("{threshold:.2}×")),
    );

    // The two orthogonal slices cross at the same bin and share its power.
    let cursor = scan.filter(|_| explorer.shows_matrix()).map(|scan| {
        let camera = explorer.camera(scan);
        (scan, camera, camera.point())
    });
    measurement(
        tr("Code phase slice"),
        cursor.and_then(|(scan, _, [r, _])| doppler(scan.grid.doppler_hz[r])),
    );
    measurement(
        tr("Doppler slice"),
        cursor.and_then(|(scan, _, [_, c])| code(scan.grid.code_chips[c])),
    );
    let cursor_name = if cursor.is_some_and(|(_, camera, _)| camera.hover.is_none()) {
        "Pinned cursor"
    } else {
        "Cursor"
    };
    let power = if explorer.db {
        "Relative power (dB)"
    } else {
        "Relative power (P/Pmax)"
    };
    measurement(
        format!("{} · {}", tr(cursor_name), tr(power)),
        cursor.and_then(|(scan, _, point)| plots::relative_readout(scan, point, explorer.db)),
    );
    rows
}

fn legacy_record<'a>(state: &'a State, catalog: &Catalog<'_>) -> Option<(&'a AcqRecord, bool)> {
    let prn = catalog.prn?;
    let mut latest: Option<(&AcqRecord, bool)> = None;
    let mut ambiguous = false;
    for epoch in &state.display_run()?.epochs {
        for record in &epoch.telemetry.acquisitions {
            if record.prn != prn || record.at_ms as usize > catalog.now {
                continue;
            }
            let simulated = epoch.telemetry.simulated;
            match latest {
                Some((current, _)) if record.at_ms < current.at_ms => (),
                Some((current, source)) if record.at_ms == current.at_ms => {
                    ambiguous |= record != current || simulated != source;
                }
                _ => {
                    latest = Some((record, simulated));
                    ambiguous = false;
                }
            }
        }
    }
    latest.filter(|_| !ambiguous)
}

pub(super) fn view(state: &crate::workspace::Analysis<'_>, t: Theme, stacked: bool) -> El {
    let explorer = &state.diagnostics.acquisition;
    let mut body = card("acquisition-explorer");
    let mut segments = segment_bar(t)
        .key("acquisition-views")
        .role("radiogroup")
        .label(i18n::tr("Acquisition scan"));
    let group = state.control_key("acquisition-views");
    for (mode, key, title, accessible_name) in [
        (Mode::Heatmap, "acquisition-view-2d", "2D", "2D heatmap"),
        (Mode::Surface, "acquisition-view-3d", "3D", "3D surface"),
        (
            Mode::Overview,
            "acquisition-view-overview",
            "Scan summary",
            "Scan summary",
        ),
    ] {
        segments = segments.child(activate_choice(
            segment(t, &group, key, title, explorer.mode == mode).label(i18n::tr(accessible_name)),
            move |s, _| {
                let explorer = &mut s.diagnostics.acquisition;
                explorer.mode = mode;
                explorer.clear_gesture();
            },
        ));
    }
    let mut toolbar = row()
        .key("acquisition-toolbar")
        .gaps(RELATED_GAP, GROUP_GAP)
        .center_y()
        .flex_wrap();
    // In compact panes keep the plot and its x-axis in view below the controls.
    if t.content_width >= 720. {
        toolbar = toolbar.child(section_title(t, Icon::Capture, "Acquisition scan"));
    }
    toolbar = toolbar.child(segments);
    if !explorer.shows_matrix() {
        return body.child(toolbar);
    }

    let catalog = Catalog::at(state);
    let scan = catalog.current.map(|index| &catalog.scans[index]);
    let picking = explorer.choose_prn && state.active_side() == state.side;
    let mut selectors = row()
        .center_y()
        .gap(RELATED_GAP)
        .flex_wrap()
        .child(picker::button(
            state,
            t,
            catalog.prn,
            &catalog.prns,
            picking,
        ));
    if let Some(index) = catalog.current
        && catalog.needs_selector(explorer)
    {
        selectors = selectors.child(scan_selector(
            state,
            t,
            &catalog,
            index,
            explorer.picked.as_ref(),
        ));
    }
    toolbar = toolbar.child(selectors);
    if let Some(scan) = scan {
        toolbar = toolbar
            .child(tools(
                t,
                explorer,
                scan,
                &state.control_key("acquisition-scale"),
            ))
            .child(export::button(t, scan, state.displayed_source()).radius(CONTROL_RADIUS));
    }
    // Keep the popover after the scan content so mounting it never changes the
    // positional identity of the existing readout and plots.
    let finish = |body: El| {
        if picking {
            body.child(picker::popover(
                state,
                t,
                catalog.prn,
                explorer.local_prn,
                state.focus_prn,
                &catalog.prns,
            ))
        } else {
            body
        }
    };
    body = body.child(toolbar);
    let Some(scan) = scan else {
        body = body.child(
            empty_message(t, catalog.missing_matrix().0)
                .key("acquisition-matrix-empty")
                .role("status"),
        );
        if let Some(at_ms) = catalog.next_scan_time()
            && let Some(run) = state.display_run()
        {
            let sample = (at_ms as usize).saturating_mul(state.shown_settings().samples_per_ms());
            let index = run
                .epochs
                .partition_point(|epoch| epoch.start_sample < sample);
            if index < run.epochs.len() {
                body = body.child(
                    row()
                        .gap(RELATED_GAP)
                        .center_y()
                        .flex_wrap()
                        .child(activate_button(
                            crate::workbench::button(
                                t,
                                "acquisition-first-scan",
                                "Go to saved scan",
                                false,
                                false,
                            ),
                            move |s, _| s.select(index),
                        ))
                        .child(label(scan_time(at_ms), MONO, t.muted)),
                );
            }
        }
        return finish(body);
    };
    let camera = explorer.camera(scan);
    let record = catalog.records.get(&grid_id(&scan.grid)).copied();
    finish(
        body.child(scan_details(state, t, scan, record))
            .child(plots::view(
                plots::Chart {
                    t,
                    side: state.side,
                    scan: Rc::clone(scan),
                    camera,
                    db: explorer.db,
                },
                &explorer.heat,
                explorer.mode,
                stacked,
                state.ui.language,
            )),
    )
}

pub(super) fn panel_width(t: Theme) -> f32 {
    (t.content_width - 2.0 * PANEL_INSET).max(0.0)
}

fn group() -> El {
    row().center_y().gap(ITEM_GAP)
}

fn segment(t: Theme, group: &str, key: &str, title: &str, selected: bool) -> El {
    text_segment(t, group, key, &i18n::tr(title), selected).role("radio")
}

fn scan_selector(
    pane: &crate::workspace::Analysis<'_>,
    t: Theme,
    catalog: &Catalog<'_>,
    index: usize,
    picked: Option<&Weak<AcqGrid>>,
) -> El {
    let scans = &catalog.scans;
    let previous = index.checked_sub(1).map(|i| Arc::downgrade(&scans[i].grid));
    let next = scans.get(index + 1).map(|scan| Arc::downgrade(&scan.grid));
    let manual = picked.is_some_and(|picked| matches_grid(picked, &scans[index].grid));
    let following = !manual && index + 1 == scans.len();
    let prev_key = pane.control_key("acquisition-scan-previous");
    let next_key = pane.control_key("acquisition-scan-next");
    let back = prev_key.clone();
    let forward = next_key.clone();
    let last = scans.len() - 1;
    let after_live = if last == 0 {
        pane.control_key("acquisition-prn")
    } else {
        prev_key.clone()
    };
    group()
        .key("acquisition-scan-selector")
        .child(activate_button(
            icon_button(
                t,
                prev_key,
                "Previous saved scan",
                Icon::Previous,
                false,
                previous.is_none(),
            ),
            move |s, tx| {
                s.diagnostics.acquisition.pick(previous.clone());
                if tx.by_keys() && index == 1 {
                    tx.return_focus(forward.clone(), true);
                }
            },
        ))
        .child(
            label(scan_index(index, scans.len()), MONO, t.muted)
                .w(60.0)
                .min_w(60.0)
                .align(rune::Align::Center)
                .px(2.0)
                .key("acquisition-scan-index")
                .label(i18n::tr("Saved scan")),
        )
        .child(activate_button(
            icon_button(
                t,
                next_key,
                "Next saved scan",
                Icon::Next,
                false,
                next.is_none(),
            ),
            move |s, tx| {
                s.diagnostics.acquisition.pick(next.clone());
                if tx.by_keys() && index + 1 == last {
                    tx.return_focus(back.clone(), true);
                }
            },
        ))
        .child(activate_button(
            icon_button(
                t,
                pane.control_key("acquisition-scan-live"),
                "Follow latest scan at cursor",
                Icon::Follow,
                following,
                following,
            )
            .checked(following),
            move |s, tx| {
                s.diagnostics.acquisition.pick(None);
                if tx.by_keys() {
                    tx.return_focus(after_live.clone(), true);
                }
            },
        ))
}

fn tools(t: Theme, explorer: &Explorer, scan: &Rc<Scan>, scale_group: &str) -> El {
    let peak = Rc::clone(scan);
    let zoom = Rc::clone(scan);
    let reset = Rc::clone(scan);
    let peak_detail = scan.max > 0.0
        && scan.around_peak() != scan.full()
        && explorer.camera(scan).spans == scan.around_peak();
    row()
        .center_y()
        .gap(RELATED_GAP)
        .child(
            segment_bar(t)
                .role("radiogroup")
                .label(i18n::tr("Power scale"))
                .child(activate_choice(
                    segment(t, scale_group, "acquisition-scale-db", "dB", explorer.db)
                        .help(i18n::tr("Relative power in decibels")),
                    |s, _| s.diagnostics.acquisition.db = true,
                ))
                .child(activate_choice(
                    segment(
                        t,
                        scale_group,
                        "acquisition-scale-linear",
                        "Linear",
                        !explorer.db,
                    )
                    .help(i18n::tr("Linear relative power")),
                    |s, _| s.diagnostics.acquisition.db = false,
                )),
        )
        .child(
            segment_bar(t)
                .key("acquisition-zoom-tools")
                .role("toolbar")
                .label(i18n::tr("Peak navigation"))
                .child(activate_button(
                    grouped_icon(
                        t,
                        "acquisition-go-peak",
                        "Locate main peak",
                        Icon::Capture,
                        false,
                        scan.max == 0.0,
                    ),
                    move |s, _| {
                        s.diagnostics
                            .acquisition
                            .edit(&peak)
                            .home_peak(&peak, false)
                    },
                ))
                .child(activate_button(
                    grouped_icon(
                        t,
                        "acquisition-zoom-peak",
                        "Zoom around main peak",
                        Icon::BoxZoom,
                        peak_detail,
                        scan.max == 0.0,
                    )
                    .checked(peak_detail)
                    .focus_selected(peak_detail),
                    move |s, _| s.diagnostics.acquisition.edit(&zoom).home_peak(&zoom, true),
                ))
                .child(activate_button(
                    grouped_icon(
                        t,
                        "acquisition-reset",
                        "Reset chart view",
                        Icon::Reset,
                        false,
                        false,
                    ),
                    move |s, _| *s.diagnostics.acquisition.edit(&reset) = Camera::full(&reset),
                )),
        )
}

fn scan_source(state: &State, simulated: bool) -> &'static str {
    if simulated || matches!(state.displayed_source(), Some(Source::Demo)) {
        "Simulated scan"
    } else {
        match state.displayed_source() {
            Some(Source::Reference | Source::Zero) => "Synthetic IQ scan",
            Some(Source::File { format, .. }) if format.is_real() => "Recorded I-only scan",
            Some(Source::File { .. }) => "Recorded IQ scan",
            _ => "Saved scan",
        }
    }
}

fn scan_time(at_ms: u32) -> String {
    format!("T + {:.3} s", f64::from(at_ms) / 1000.0)
}

fn scan_index(index: usize, total: usize) -> String {
    format!("{} / {total}", index + 1)
}

fn peak_power(power: f32) -> String {
    format!("{power:.4e}")
}

fn peak_ratio(record: Option<&AcqRecord>) -> Option<String> {
    record
        .map(|record| record.peak_ratio)
        .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
        .map(|ratio| format!("{ratio:.2}×"))
}

fn detection_status(record: Option<&AcqRecord>) -> &'static str {
    match record {
        Some(record) if record.detected => "Detected",
        Some(_) => "Below detection threshold",
        None => "Detection result unavailable",
    }
}

fn scan_metric(t: Theme, name: &str, value: &str, primary: bool) -> El {
    let caption = i18n::tr(name);
    let text = format!("{caption}  {value}");
    let digits = rune::Span::new(text.len() - value.len(), text.len())
        .mono()
        .size(KEY_READING.size)
        .weight(if primary {
            KEY_READING.weight
        } else {
            MONO.weight
        })
        .color(if primary { t.ink } else { t.muted });
    crate::workbench::literal(text, READING_LABEL.lh(15.), t.quiet).spans([digits])
}

fn scan_details(state: &State, t: Theme, scan: &Scan, record: Option<&AcqRecord>) -> El {
    let grid = &scan.grid;
    let [r, c] = scan.peak();
    let source = scan_source(state, grid.simulated);
    let mut source_label = label(source, BODY, if grid.simulated { t.amber } else { t.muted });
    if let Some(input) = state.displayed_source() {
        let title = source_title(input);
        source_label = source_label.description(title);
    }
    let peak = if scan.max > 0.0 {
        format!(
            "◇ {}  {:+.3} Hz · {:.4} chip · {} {}",
            i18n::tr("Main peak"),
            grid.doppler_hz[r],
            grid.code_chips[c],
            state.ui.language.choose("Linear power", "线性功率"),
            peak_power(scan.max)
        )
    } else {
        i18n::tr("All bins have zero power")
    };
    let metadata = row()
        .key("acquisition-scan-details")
        .center_y()
        .gap(RELATED_GAP)
        .child(
            label(
                format!("G{:02}", grid.prn),
                READING,
                crate::workbench::satellite_color(grid.prn, t),
            )
            .key("acquisition-scan-prn"),
        )
        .child(label(scan_time(grid.at_ms), MONO, t.muted).key("acquisition-scan-time"))
        .child(source_label.key("acquisition-scan-source"));
    let status = detection_status(record);
    let ink = match record {
        Some(record) if record.detected => t.cyan,
        Some(_) => t.amber,
        None => t.quiet,
    };
    let compact = panel_width(t) < 710.0;
    let mut result = row().gap(RELATED_GAP).center_y().flex_wrap().child(badge(
        t,
        ink,
        label(status, NAV_DETAIL, ink)
            .key("acquisition-scan-status")
            .truncate()
            .help_when_truncated(i18n::tr(status)),
    ));
    if scan.max > 0.0
        && let Some(ratio) = peak_ratio(record)
    {
        result =
            result.child(scan_metric(t, "PEAK/MEAN", &ratio, true).key("acquisition-scan-ratio"));
        let threshold = state.shown_settings().acquisition_threshold;
        if threshold.is_finite() && threshold > 0. {
            result = result.child(
                scan_metric(t, "THRESHOLD", &format!("{threshold:.2}×"), false)
                    .key("acquisition-scan-threshold"),
            );
        }
    }
    let details = if compact {
        col().gap(ITEM_GAP).child(metadata).child(result)
    } else {
        col().gap(ITEM_GAP).child(
            metadata
                .flex_wrap()
                .child(rune::el().grow(1.))
                .child(result),
        )
    };
    details.child(
        label(&peak, MONO, if scan.max > 0.0 { t.ink } else { t.quiet })
            .key("acquisition-peak")
            .wrap(),
    )
}

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod actions;
mod archive;
mod cm;
mod components;
mod config;
mod demo;
mod i18n;
mod jobs;
mod l2c;
mod layout;
mod loss;
mod preferences;
mod presentation;
mod projects;
mod receiver;
mod replay;
mod research;
mod telemetry;
mod typography;
mod updates;
mod workbench;
mod workspace;
use std::collections::VecDeque;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum Page {
    #[default]
    Overview,
    Signal,
    Acquisition,
    Tracking,
    Navigation,
    Observations,
    Position,
    Compare,
}
impl Page {
    const ALL: [(Self, &'static str, &'static str); 8] = [
        (Self::Overview, "view-overview", "Overview"),
        (Self::Signal, "view-iq", "Signal"),
        (Self::Acquisition, "view-acquisition", "Acquisition"),
        (Self::Tracking, "view-tracking", "Tracking"),
        (Self::Navigation, "view-navigation", "Navigation"),
        (Self::Observations, "view-observations", "Observations"),
        (Self::Position, "view-position", "Position"),
        (Self::Compare, "view-compare", "Compare"),
    ];
}

use archive::{Archive, Outcome, Record};
use config::{Draft, Settings};
use receiver::{Run, Source};
use rune::{App, AppHandle, AppSpec, FileDialogOptions, TextEdit, Tx};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
enum Status {
    #[default]
    Ready,
    Running,
    Complete,
    Cancelled,
    Error(String),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Dock {
    #[default]
    Analysis,
    Runs,
    Configuration,
}

#[derive(Default)]
enum Selection {
    #[default]
    Draft,
    Latest,
    History(Box<Replay>),
    Queued(usize),
}

struct Replay {
    entry: Record,
    // A complete replay can read the immutable latest run until the next launch
    // transfers ownership here. Summary-only entries never have signal data.
    data: Option<Run>,
    cursor: usize,
}

// Incomplete edits belong to the current window, never to the run library.
struct UnfinishedDraft {
    draft: Draft,
    path: Option<PathBuf>,
    error: Option<String>,
}

impl Replay {
    fn uses_latest(&self, latest: Option<i64>) -> bool {
        self.data.is_none()
            && self.entry.outcome == Outcome::Complete
            && latest == Some(self.entry.id)
    }
}

struct State {
    launch: Option<workbench::Launch>,
    handle: Option<AppHandle<Self>>,
    status: Status,
    source: Option<Source>,
    draft: Draft,
    draft_path: Option<PathBuf>,
    draft_error: Option<String>,
    unfinished: Vec<UnfinishedDraft>,
    active_settings: Settings,
    cancellation: Option<Arc<AtomicBool>>,
    processed: usize,
    cm_progress: Option<(u64, gnss_core::l2cm::State)>,
    run: Option<Run>,
    selected: usize,
    focus_prn: Option<u8>,
    page: Page,
    reference: Option<workbench::comparison::Reference>,
    overview: workbench::observations::OverviewState,
    diagnostics: workbench::diagnostics::DiagnosticsState,
    panels: config::PanelState,
    queue: VecDeque<(Source, Settings)>,
    total_samples: usize,
    pause_flag: Arc<AtomicBool>,
    paused: bool,
    started: Option<Instant>,
    preview: bool,
    follow: bool,
    transport: actions::Transport,
    shortcuts: bool,
    command: TextEdit,
    command_selection: Option<workbench::CommandAction>,
    ui: preferences::Preferences,
    preferences_window: Option<AppHandle<preferences::SettingsWindow>>,
    pending_update: updates::Pending,
    update_notice: Option<String>,
    notice: Option<String>,
    dragging: bool,
    runs_width: f32,
    config_width: f32,
    width: f32,
    workbench_size: Option<[f32; 2]>,
    tracking_viewport_height: f32,
    workspace: workspace::Workspace,
    research: research::Research,
    context_menu: Option<workbench::ContextMenu>,
    run_menu: Option<workbench::RunMenu>,
    latest_record: Option<i64>,
    dock: Dock,
    runs_open: bool,
    configuration_open: bool,
    focus_layout: Option<layout::FocusLayout>,
    personal_layout: Option<layout::SidebarLayout>,
    drawn_sidebar_widths: [Option<f32>; 2],
    selection: Selection,
    replays: replay::Loader,
    archive: Option<Archive>,
    records: Vec<Record>,
    projects: projects::Projects,
    experiments: workbench::comparison::experiments::Experiments,
    paper: workbench::paper::Panel,
    save_dialogs: usize,
    experiments_open: bool,
    archive_error: Option<String>,
    archive_query: TextEdit,
    archive_filter: Option<Outcome>,
    archive_limit: usize,
}

const ARCHIVE_PAGE_SIZE: usize = 10;

struct DesktopTimer(Option<Instant>);

impl DesktopTimer {
    fn start() -> Self {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let enabled = ENABLED.get_or_init(|| {
            std::env::var_os("GNSSCOPE_DESKTOP_TIMING").is_some_and(|value| value == "1")
        });
        Self(enabled.then(Instant::now))
    }

    fn finish(self, stage: &'static str, id: i64, result: &'static str) {
        Self::log(self.elapsed(), stage, id, result);
    }

    fn elapsed(self) -> Option<std::time::Duration> {
        self.0.map(|start| start.elapsed())
    }

    fn log(
        elapsed: Option<std::time::Duration>,
        stage: &'static str,
        id: i64,
        result: &'static str,
    ) {
        if let Some(elapsed) = elapsed {
            use std::io::Write;
            let us = elapsed.as_micros();
            let _ = writeln!(
                std::io::stderr(),
                "desktop_timing stage={stage} record={id} result={result} elapsed_us={us}"
            );
        }
    }
}

impl Default for State {
    fn default() -> Self {
        let layout = layout::SidebarLayout::default();
        Self {
            launch: None,
            handle: None,
            status: Status::Ready,
            source: None,
            draft: Draft::default(),
            draft_path: None,
            draft_error: None,
            unfinished: Vec::new(),
            active_settings: Settings::default(),
            cancellation: None,
            processed: 0,
            cm_progress: None,
            run: None,
            selected: 0,
            focus_prn: None,
            page: Page::default(),
            reference: None,
            overview: Default::default(),
            diagnostics: Default::default(),
            panels: Default::default(),
            queue: VecDeque::new(),
            total_samples: 0,
            paused: false,
            preview: false,
            pause_flag: Arc::new(AtomicBool::new(false)),
            started: None,
            transport: Default::default(),
            follow: true,
            shortcuts: false,
            command: TextEdit::default(),
            command_selection: None,
            notice: None,
            dragging: false,
            ui: Default::default(),
            preferences_window: None,
            pending_update: Default::default(),
            update_notice: None,
            runs_width: layout.runs_width,
            config_width: layout.config_width,
            width: 1568.0,
            workbench_size: None,
            tracking_viewport_height: 0.0,
            workspace: Default::default(),
            research: Default::default(),
            context_menu: None,
            run_menu: None,
            latest_record: None,
            dock: Dock::Analysis,
            runs_open: layout.runs_open,
            configuration_open: layout.configuration_open,
            focus_layout: None,
            personal_layout: None,
            drawn_sidebar_widths: [None; 2],
            selection: Selection::Draft,
            replays: Default::default(),
            archive: None,
            records: Vec::new(),
            projects: projects::Projects::default(),
            experiments: Default::default(),
            paper: Default::default(),
            save_dialogs: 0,
            experiments_open: false,
            archive_error: None,
            archive_query: TextEdit::default(),
            archive_filter: None,
            archive_limit: ARCHIVE_PAGE_SIZE,
        }
    }
}

impl State {
    fn compact(&self) -> bool {
        self.width < layout::COMPACT_WIDTH
    }

    fn toggle_sidebar(&mut self, sidebar: Dock) {
        if self.compact() || self.focus_layout.is_some() {
            self.shortcuts = false;
            self.dock = if self.dock == sidebar {
                Dock::Analysis
            } else {
                sidebar
            };
        } else {
            match sidebar {
                Dock::Runs => self.runs_open = !self.runs_open,
                Dock::Configuration => self.configuration_open = !self.configuration_open,
                Dock::Analysis => {}
            }
            self.save_layout();
        }
    }

    fn show_configuration(&mut self) {
        if self.compact() || self.focus_layout.is_some() {
            self.dock = Dock::Configuration;
        } else {
            self.configuration_open = true;
        }
    }

    fn busy(&self) -> bool {
        matches!(self.status, Status::Running)
    }

    fn stopping(&self) -> bool {
        self.busy()
            && self
                .cancellation
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed))
    }

    fn refresh_archive(&mut self) {
        let result = match &self.archive {
            Some(archive) => Ok(archive.clone()),
            None => Archive::open(),
        };
        match result {
            Ok(archive) => {
                self.archive = Some(archive.clone());
                match archive.list_records() {
                    Ok((records, damaged)) => {
                        self.records = records;
                        self.archive_error = (damaged != 0)
                            .then(|| format!("Could not read archive: {damaged} invalid records"));
                    }
                    Err(error) => {
                        self.archive_error = Some(format!("Could not read archive: {error}"))
                    }
                }
            }
            Err(error) => self.archive_error = Some(format!("Could not open archive: {error}")),
        }
    }

    fn history(&self) -> Option<&Replay> {
        match &self.selection {
            Selection::History(replay) => Some(replay),
            _ => None,
        }
    }

    fn displayed_record_id(&self) -> Option<i64> {
        match &self.selection {
            Selection::History(replay) => Some(replay.entry.id),
            Selection::Latest => self.latest_record,
            Selection::Draft | Selection::Queued(_) => None,
        }
    }

    fn displayed_source(&self) -> Option<&Source> {
        match &self.selection {
            Selection::Draft => None,
            Selection::Latest => self.source.as_ref(),
            Selection::Queued(i) => self.queue.get(*i).map(|item| &item.0),
            Selection::History(replay) => Some(&replay.entry.source),
        }
    }

    fn display_run(&self) -> Option<&Run> {
        match &self.selection {
            Selection::Draft | Selection::Queued(_) => None,
            Selection::Latest => self.run.as_ref(),
            Selection::History(replay) => self.replay_run(replay),
        }
    }

    fn replay_run<'a>(&'a self, replay: &'a Replay) -> Option<&'a Run> {
        if replay.uses_latest(self.latest_record) {
            self.run.as_ref()
        } else {
            replay.data.as_ref()
        }
    }

    fn cursor(&self) -> usize {
        self.history().map_or(self.selected, |replay| replay.cursor)
    }

    fn shown_settings(&self) -> Settings {
        match &self.selection {
            Selection::Draft => self.draft.settings().unwrap_or(self.draft.options),
            Selection::Latest => self.active_settings,
            Selection::Queued(i) => self.queue.get(*i).map(|item| item.1).unwrap_or_default(),
            Selection::History(replay) => replay.entry.settings,
        }
    }

    fn open_draft(&mut self) {
        self.cancel_replay();
        self.reset_cursor();
        self.selection = Selection::Draft;
        self.show_configuration();
        self.panels.calendar = None;
        self.panels.config_menu_open = false;
        self.draft_error = None;
    }

    fn set_aside_draft(&mut self) {
        let draft = std::mem::take(&mut self.draft);
        if self.draft_path.is_some() || draft.differs_from(&self.draft) {
            self.unfinished.push(UnfinishedDraft {
                draft,
                path: self.draft_path.take(),
                error: self.draft_error.take(),
            });
        }
    }

    fn new_analysis(&mut self, tx: &mut Tx) {
        self.set_aside_draft();
        self.open_draft();
        self.focus_draft(tx);
    }

    fn resume_draft(&mut self, tx: &mut Tx) {
        let Some(saved) = self.unfinished.pop() else {
            return;
        };
        self.set_aside_draft();
        self.open_draft();
        self.draft = saved.draft;
        self.draft_path = saved.path;
        self.draft_error = saved.error;
        self.focus_draft(tx);
    }

    fn focus_draft(&self, tx: &mut Tx) {
        tx.scroll_to_instant("empty-analysis", 0., 0.);
        tx.scroll_to_instant("draft-scroll", 0., 0.);
        let key =
            if (self.compact() && self.dock == Dock::Configuration) || self.draft_path.is_some() {
                "open-iq"
            } else {
                "choose-data"
            };
        tx.focus_when_shown(key, tx.by_keys());
    }

    fn copy_to_draft(&mut self) {
        self.set_aside_draft();
        let source = self.displayed_source();
        let format = source.map_or(self.draft.format, Source::encoding);
        self.draft_path = match source {
            Some(Source::File { path, .. }) => Some(path.clone()),
            _ => None,
        };
        let settings = self.shown_settings();
        self.open_draft();
        self.draft = Draft::new(settings, format);
        if let Some(path) = &self.draft_path {
            self.draft.bind_recording(path);
        }
    }

    fn start_demo(&mut self) {
        if matches!(self.selection, Selection::Draft) {
            self.start(Source::Demo, demo::settings());
        }
    }

    fn start_file(&mut self) {
        if let Some(path) = self.draft_path.clone() {
            self.start_draft(Source::File {
                path,
                format: self.draft.format,
            });
        }
    }

    fn start_draft(&mut self, source: Source) {
        if !matches!(self.selection, Selection::Draft) {
            return;
        }
        match self.draft.settings() {
            Ok(settings) => {
                if let Source::File { path, format } = &source
                    && let Err(error) = Draft::validate_file(path, settings, *format)
                {
                    self.draft_error = Some(error);
                    return;
                }
                if self.start(source, settings) {
                    // Starting and enqueueing both consume this draft. Its settings are
                    // now owned by the job and can be copied back explicitly.
                    self.draft = Draft::default();
                    self.draft_path = None;
                    self.draft_error = None;
                }
            }
            Err(error) => self.draft_error = Some(error),
        }
    }

    fn rerun(&mut self) {
        if let Some(replay) = self.history() {
            self.start(replay.entry.source.clone(), replay.entry.settings);
        } else if matches!(self.selection, Selection::Latest)
            && let Some(source) = self.source.clone()
        {
            self.start(source, self.active_settings);
        }
    }

    fn choose_recording(&mut self, path: PathBuf, tx: &mut Tx) {
        if !matches!(self.selection, Selection::Draft) {
            self.set_aside_draft();
            self.open_draft();
        } else {
            self.cancel_replay();
            self.experiments_open = false;
            if self.compact() && self.dock == Dock::Runs {
                self.show_configuration();
            }
        }
        if self.draft_path.as_ref().is_some_and(|old| *old != path) {
            self.draft.options.l5_health_policy = Default::default();
        }
        self.draft.select_file(&path);
        self.draft_path = Some(path);
        self.draft_error = None;
        self.panels.calendar = None;
        self.panels.config_menu_open = false;
        self.focus_draft(tx);
    }

    fn open_file(&mut self, tx: &mut Tx) {
        let options = FileDialogOptions {
            title: i18n::translated(self.ui.language, "Choose IQ or real recording"),
            ..Default::default()
        };
        // A command result disappears with its palette. Restore the persistent
        // trigger instead of waiting for the next invocation of that command.
        let focus = tx.focused().map(|key| {
            if key.starts_with("command-") {
                "commands"
            } else {
                key
            }
            .to_owned()
        });
        let by_keys = tx.by_keys() || tx.focus_visible();
        tx.open_file(options, move |state: &mut Self, result, tx| match result {
            Ok(Some(path)) => state.choose_recording(path, tx),
            Ok(None) => {
                if let Some(key) = focus {
                    tx.return_focus(key, by_keys);
                }
            }
            Err(error) if matches!(state.selection, Selection::Draft) => {
                state.draft_error = Some(error.to_string())
            }
            Err(error) => state.archive_error = Some(error.to_string()),
        });
    }

    fn cancel(&mut self) {
        self.paused = false;
        self.pause_flag.store(false, Ordering::Release);
        if let Some(cancel) = &self.cancellation {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn select(&mut self, requested: usize) {
        self.navigate(|s| s.seek(requested));
    }

    fn seek(&mut self, requested: usize) {
        self.transport.playing = false;
        if matches!(self.selection, Selection::Latest) {
            self.follow = false;
        }
        self.set_index(requested);
    }

    fn set_index(&mut self, requested: usize) {
        if let Some(run) = self.display_run() {
            let cursor = requested.min(run.len().saturating_sub(1));
            if cursor < self.cursor() {
                self.diagnostics.rewind_spectrum(cursor);
                if self.split() {
                    self.pane_diagnostics_mut(self.active_side().other())
                        .rewind_spectrum(cursor)
                }
            }
            match &mut self.selection {
                Selection::History(replay) => replay.cursor = cursor,
                Selection::Latest => self.selected = cursor,
                Selection::Draft | Selection::Queued(_) => {}
            }
        }
    }
}

#[cfg(any(target_os = "linux", test))]
const LINUX_APP_ID: &str = "io.gnsscope";
#[cfg(any(target_os = "linux", test))]
const LINUX_ICON: &[u8] = include_bytes!("../assets/GNSScope-256.png");

fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == "--recompute-report") {
        return workbench::comparison::experiments::recompute(
            args.map(std::path::PathBuf::from).collect(),
        );
    }
    #[cfg(target_os = "linux")]
    {
        // Match the desktop entry on Wayland and X11, including the settings window.
        rune::set_app_id(LINUX_APP_ID);
        rune::set_app_icon(LINUX_ICON)?;
    }
    // Rune needs the icon group from GNSScope.rc before either HWND is created.
    #[cfg(target_os = "windows")]
    rune::set_app_icon_resource(1);
    // Rune's default fast exit skips both the installer and TempDir cleanup.
    rune::orderly_exit();
    workbench_app(Archive::open().ok()).try_run()?;
    updates::after_quit().map_err(|e| format!("Update could not be installed: {e}"))
}

#[test]
fn linux_windows_match_the_installed_launcher() {
    let desktop = include_str!("../../../packaging/linux/io.gnsscope.desktop");
    for key in ["Icon", "StartupWMClass"] {
        assert!(
            desktop
                .lines()
                .any(|line| line.split_once('=') == Some((key, LINUX_APP_ID)))
        );
    }
    let icon = rune::image::png_rgba8(LINUX_ICON).unwrap();
    assert_eq!(icon.dimensions(), (256, 256));
    assert!(icon.pixels().any(|pixel| pixel[3] == 255));
}

fn workbench_app(archive: Option<Archive>) -> App<State> {
    let ui = preferences::Preferences::load(archive.as_ref());
    i18n::install_native(ui.language);
    let mut spec = AppSpec::new(
        ui.language
            .choose("GNSScope · Signal Workbench", "GNSScope · 信号工作台"),
        (1568.0, 900.0),
        State::default,
        workbench::view,
    );
    spec.min_size = Some((540.0, 520.0));
    spec.families = typography::FAMILIES;
    spec.on_key = Some(actions::on_key);
    spec.poll = Some(actions::poll);
    let app = App::new(spec)
        .color_scheme(ui.scheme.native())
        .on_close(|s, _| s.close_workbench())
        .on_quit(|s, _| s.close_workbench());
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    let app = app.titlebar(workbench::TITLEBAR);
    #[cfg(target_os = "macos")]
    let app = app.menu_item(preferences::menu_item(ui.language));
    let mut app = presentation::observe(app);
    let pending_update = updates::Pending::default();
    let settings = preferences::attach(&mut app, ui, archive.clone(), pending_update.clone());
    let handle = app.handle();
    app.init(move || {
        let mut state = State {
            handle: Some(handle),
            archive,
            ui,
            preferences_window: Some(settings),
            pending_update,
            ..Default::default()
        };
        state.refresh_archive();
        state.load_projects();
        state.restore_experiments();
        state.restore_figure_preset();
        state.restore_session();
        state.load_personal_layout();
        state.launch = workbench::Launch::start(ui.startup_animation);
        state.start_updates();
        state
    })
}

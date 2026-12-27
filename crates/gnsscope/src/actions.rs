use super::*;
use rune::{Key, KeyEvent};
use std::{fmt::Write, time::Duration};

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Metric {
    #[default]
    Tracking,
    Power,
    Pdop,
    Cn0,
}
impl Metric {
    pub fn title(self) -> &'static str {
        match self {
            Self::Tracking => "Tracked SVs",
            Self::Power => "RMS · dBFS",
            Self::Pdop => "PDOP",
            Self::Cn0 => "C/N₀ · dB-Hz",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Tracking => Self::Power,
            Self::Power => Self::Pdop,
            Self::Pdop => Self::Cn0,
            Self::Cn0 => Self::Tracking,
        }
    }
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum EventSatellite {
    #[default]
    All,
    Receiver,
    Prn(u8),
}

#[derive(Clone, Copy)]
pub(crate) enum EventPicker {
    Kind,
    Satellite,
}

#[derive(Default)]
pub(crate) struct EventView {
    pub kind: Option<String>,
    pub satellite: EventSatellite,
    pub picker: Option<EventPicker>,
    pub raw: bool,
    pub expanded: Option<usize>,
}

impl EventView {
    pub fn matches(&self, kind: &str, prn: Option<u8>) -> bool {
        self.kind.as_deref().is_none_or(|selected| selected == kind)
            && match self.satellite {
                EventSatellite::All => true,
                EventSatellite::Receiver => prn.is_none(),
                EventSatellite::Prn(selected) => prn == Some(selected),
            }
    }
}

#[derive(Default)]
pub(super) struct Transport {
    pub playing: bool,
    pub speed: usize,
    pub level: u32,
    pub metric: Metric,
    pub event_log: bool,
    pub events: EventView,
    // An explicit jump or step can ask to reveal the same epoch again.
    pub event_reveal: usize,
    pub anchor: Option<usize>,
    pub landmarks: workbench::Landmarks,
    pub markers: workbench::MarkerCache,
    pub scrub: workbench::Scrub,
    pub jump: TextEdit,
    last_tick: Option<f64>,
    clock_ms: f64,
}
impl Transport {
    pub fn rate(&self) -> f64 {
        [1., 2., 4., 0.25, 0.5][self.speed % 5]
    }
}
impl State {
    pub fn cursor_ms(&self) -> usize {
        self.display_run()
            .map_or(0, |r| r.epoch_ms(self.cursor(), self.shown_settings()))
    }
    pub fn last(&self) -> usize {
        self.display_run().map_or(0, |r| r.len().saturating_sub(1))
    }
    pub fn goto_ms(&mut self, ms: usize) {
        if let Some(run) = self.display_run() {
            self.select(run.index_at_ms(ms, self.shown_settings()));
        }
    }
    pub fn jump_input(&mut self) {
        match self.transport.jump.text.trim().parse::<f64>() {
            Ok(s) if s.is_finite() && s >= 0.0 => {
                self.goto_ms((s * 1000.).round() as usize);
                self.transport.event_reveal = self.transport.event_reveal.wrapping_add(1);
                self.notice = None;
            }
            _ => self.notice = Some("Enter elapsed time in seconds, for example 5.7".into()),
        }
    }

    pub fn locate_event(&mut self, epoch: usize, prn: Option<u8>) {
        self.navigate(|s| {
            s.seek(epoch);
            if prn.is_some() {
                s.set_focus_prn(prn);
            }
            s.transport.event_log = false;
            s.dock = Dock::Analysis;
        });
    }
    pub fn play(&mut self) {
        if self.last() == 0 {
            return;
        }
        let play = !self.transport.playing;
        if play && self.cursor() >= self.last() {
            self.set_index(0);
        }
        self.transport.playing = play;
        self.transport.last_tick = None;
        self.transport.clock_ms = self.cursor_ms() as f64;
        if matches!(self.selection, Selection::Latest) {
            self.follow = false;
        }
    }
    pub fn step_event(&mut self, forward: bool) {
        let Some(run) = self.display_run() else {
            return;
        };
        let i = self.cursor();
        if let Some(data) = &run.components {
            let changed = |&j: &usize| data.epochs[j].stage() != data.epochs[j - 1].stage();
            let target = if forward {
                (i + 1..run.len()).find(changed).unwrap_or(self.last())
            } else {
                (1..i).rev().find(changed).unwrap_or(0)
            };
            self.select(target);
            return;
        }
        if let Some(data) = &run.l2c {
            let changed =
                |&j: &usize| data.at(j).map(|e| e.status) != data.at(j - 1).map(|e| e.status);
            let next = if forward {
                (i + 1..data.len()).find(changed).unwrap_or(self.last())
            } else {
                (1..i).rev().find(changed).unwrap_or(0)
            };
            self.select(next);
            return;
        }
        if let Some(cm) = &run.cm {
            let mut indices = cm.events.iter().map(|event| cm.index(event.sample));
            let next = if forward {
                indices.find(|&index| index > i).unwrap_or(self.last())
            } else {
                indices.rev().find(|&index| index < i).unwrap_or(0)
            };
            self.select(next);
            return;
        }
        let has = |idx: usize| {
            !run.epochs[idx].telemetry.events.is_empty()
                || run.detection.is_some_and(|d| d.epoch == idx)
        };
        let next = if forward {
            (i + 1..run.epochs.len())
                .find(|&j| has(j))
                .unwrap_or(self.last())
        } else {
            (0..i).rev().find(|&j| has(j)).unwrap_or(0)
        };
        self.select(next);
        self.transport.event_reveal = self.transport.event_reveal.wrapping_add(1);
    }
    pub fn choose_page(&mut self, page: Page) {
        self.experiments_open = false;
        self.navigate(|s| {
            if page != s.page {
                s.diagnostics.leave_page();
            }
            s.dock = Dock::Analysis;
            s.transport.event_log = false;
            s.page = page;
            s.shortcuts = false;
            s.close_research();
        });
    }
    pub(crate) fn set_focus_prn(&mut self, prn: Option<u8>) {
        self.navigate(|s| {
            if s.focus_prn != prn {
                s.focus_prn = prn;
                s.diagnostics.change_tracking_focus(prn.is_some());
            }
        });
    }
    pub fn toggle_commands(&mut self, tx: &mut Tx) {
        if self.shortcuts {
            return self.dismiss_commands(tx);
        }
        if self.context_menu.is_some()
            || self.run_menu.is_some()
            || workbench::diagnostics::chart_expanded(self)
        {
            return;
        }
        self.shortcuts = true;
        self.command = TextEdit::default();
        self.command_selection = None;
        tx.focus_when_shown("command-query", true);
    }
    pub fn dismiss_commands(&mut self, tx: &mut Tx) {
        self.shortcuts = false;
        tx.return_focus("commands", tx.by_keys());
    }
    pub fn pick_iq(&mut self, tx: &mut Tx) {
        self.open_draft();
        self.open_file(tx);
    }
    pub fn export_csv(&mut self, tx: &mut Tx) {
        self.export_selected(tx, false);
    }

    pub fn export_with_signal(&mut self, tx: &mut Tx) {
        self.export_selected(tx, true);
    }

    // Keep a pending save visible to the update guard even while the user is
    // choosing a destination in a different window.
    pub(crate) fn save_dialog(
        &mut self,
        tx: &mut Tx,
        options: FileDialogOptions,
        finish: impl FnOnce(&mut Self, Result<Option<PathBuf>, rune::FileDialogError>) + 'static,
    ) {
        self.save_dialogs += 1;
        tx.save_file(options, move |s: &mut Self, result, _| {
            s.save_dialogs -= 1;
            finish(s, result);
        });
    }

    fn export_selected(&mut self, tx: &mut Tx, keyed: bool) {
        if let Some(data) = self.display_run().and_then(|run| run.components.as_deref()) {
            if self.busy() && matches!(self.selection, Selection::Latest) {
                return;
            }
            let settings = self.shown_settings();
            let csv = data.csv(settings);
            let options = FileDialogOptions {
                title: settings.component_export_title(self.ui.language).into(),
                file_name: Some(format!("GNSScope-{}.csv", settings.signal.title())),
                ..Default::default()
            }
            .filter("CSV", &["csv"]);
            self.save_dialog(tx, options, move |s, result| {
                s.report_export(result, |path| std::fs::write(path, csv));
            });
            return;
        }
        if let Some(data) = self.display_run().and_then(|run| run.l2c.as_deref()) {
            if self.busy() && matches!(self.selection, Selection::Latest) {
                return;
            }
            let archive_id = data.archive_id;
            let csv = archive_id.is_none().then(|| data.csv());
            let options = FileDialogOptions {
                title: if data.is_l5_v01() {
                    self.ui.language.choose(
                        "Export GPS-L5 V01 epochs · Limited integrity checks",
                        "导出 GPS-L5 V01 历元 · 仅能部分核验",
                    )
                } else if data.l5 {
                    self.ui
                        .language
                        .choose("Export GPS-L5 epochs", "导出 GPS-L5 历元")
                } else {
                    self.ui
                        .language
                        .choose("Export GPS-L2C epochs", "导出 GPS-L2C 历元")
                }
                .into(),
                file_name: Some(format!(
                    "GNSScope-{}.csv",
                    self.shown_settings().signal.title()
                )),
                ..Default::default()
            }
            .filter("CSV", &["csv"]);
            self.save_dialog(tx, options, move |s, result| {
                s.report_export(result, |path| {
                    if let Some(id) = archive_id {
                        crate::l2c::export_l5(id, path)
                    } else {
                        std::fs::write(path, csv.unwrap())
                    }
                });
            });
            return;
        }
        if let Some(cm) = self.display_run().and_then(|run| run.cm.as_deref()) {
            if self.busy() && matches!(self.selection, Selection::Latest) {
                return;
            }
            let csv = cm.csv();
            let options = FileDialogOptions {
                title: self
                    .ui
                    .language
                    .choose("Export L2C CM diagnostics", "导出 L2C CM 诊断")
                    .into(),
                file_name: Some(format!("GNSScope-{}.csv", cm.key())),
                ..Default::default()
            }
            .filter("CSV", &["csv"]);
            self.save_dialog(tx, options, move |s, result| {
                s.report_export(result, |path| std::fs::write(path, csv));
            });
            return;
        }
        let Some(run) = self.display_run().filter(|run| !run.epochs.is_empty()) else {
            self.notice = Some(
                self.ui.language.choose(
                    "No observations to export. Select a run with observations or open the simulated example.",
                    "没有可导出的观测量。请选择含观测量的任务，或打开模拟示例。",
                ).into(),
            );
            return;
        };
        let source = match self.displayed_source() {
            Some(Source::Demo) => "simulated",
            Some(Source::File { .. }) => "recording",
            _ => "synthetic_iq",
        };
        // Snapshot the selected run at invocation. A worker can finish while the picker is up.
        let csv = observations_csv(run, self.shown_settings(), source, keyed);
        let suffix = if keyed { "-GPS-L1CA" } else { "" };
        let options = FileDialogOptions {
            title: i18n::translated(self.ui.language, "Export visible run observations"),
            file_name: Some(format!("GNSScope-{source}{suffix}.csv")),
            ..Default::default()
        }
        .filter("CSV", &["csv"]);
        self.save_dialog(tx, options, move |s, result| {
            s.report_export(result, |path| std::fs::write(path, csv));
        });
    }

    pub(crate) fn report_export(
        &mut self,
        result: Result<Option<PathBuf>, rune::FileDialogError>,
        save: impl FnOnce(&std::path::Path) -> std::io::Result<()>,
    ) {
        let lang = self.ui.language;
        self.notice = match result {
            Ok(Some(path)) => Some(match save(&path) {
                Ok(()) => format!(
                    "{} · {}",
                    lang.choose("CSV saved", "CSV 已保存"),
                    path.display()
                ),
                Err(error) => format!(
                    "{} · {} · {error}",
                    lang.choose(
                        "Could not save CSV. Try another location",
                        "无法保存 CSV。请尝试其他位置"
                    ),
                    path.display()
                ),
            }),
            Ok(None) => return,
            Err(error) => Some(format!(
                "{} · {error}",
                lang.choose(
                    "Could not open the CSV save dialog",
                    "无法打开 CSV 保存对话框"
                )
            )),
        };
    }
}
fn val(v: Option<f64>) -> String {
    v.filter(|x| x.is_finite())
        .map(|x| x.to_string())
        .unwrap_or_default()
}
fn observations_csv(run: &Run, settings: Settings, source: &str, keyed: bool) -> String {
    let mut out = String::from(
        "source,elapsed_ms,sample_index,prn,channel,cn0_dbhz,doppler_hz,pseudorange_m,az_deg,el_deg,used,latitude_deg,longitude_deg,ellipsoid_m,speed_mps,pdop,gps_week,gps_sow,pvt_age_ms,events\r\n",
    );
    if keyed {
        out.truncate(out.len() - 2);
        out.push_str(",signal,signal_key\r\n");
    }
    for (i, e) in run.epochs.iter().enumerate() {
        let p = e.telemetry.position.as_ref();
        let events = e.telemetry.events.join(" | ").replace('"', "\"\"");
        for j in 0..e.telemetry.satellites.len().max(1) {
            let sat = e.telemetry.satellites.get(j);
            let a = sat.and_then(|s| s.angles);
            let _ = write!(
                out,
                "{source},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},\"{}\"",
                run.epoch_ms(i, settings),
                e.start_sample,
                sat.map(|s| format!("G{:02}", s.prn)).unwrap_or_default(),
                sat.map_or("", |s| s.channel.label()),
                val(sat.and_then(|s| s.cn0)),
                val(sat.and_then(|s| s.doppler)),
                val(sat.and_then(|s| s.pseudorange)),
                val(a.map(|a| a.azimuth_deg)),
                val(a.map(|a| a.elevation_deg)),
                a.map(|a| u8::from(a.used).to_string()).unwrap_or_default(),
                val(p.map(|p| p.latitude_deg)),
                val(p.map(|p| p.longitude_deg)),
                val(p.map(|p| p.altitude_m)),
                val(p.and_then(|p| p.speed_mps)),
                val(p.and_then(|p| p.pdop)),
                p.and_then(|p| p.gps_week)
                    .map(|w| w.to_string())
                    .unwrap_or_default(),
                val(p.and_then(|p| p.gps_time)),
                e.telemetry
                    .pvt_age_ms
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                events
            );
            if keyed {
                use gnss_core::signal::{SignalId, SignalKey};
                let id = SignalId::GpsL1Ca;
                let _ = write!(out, ",{},", id.as_str());
                if let Some(key) = sat.and_then(|sat| SignalKey::new(id, sat.prn)) {
                    let _ = write!(out, "{}-G{:02}", key.signal().as_str(), key.prn());
                }
            }
            out.push_str("\r\n");
        }
    }
    out
}

pub(super) fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let resumed = s.resume_latest_view();
    if resumed {
        s.save_workspace();
    }
    let animating = resumed || s.launch.is_some();
    if let Some(launch) = &mut s.launch
        && !launch.advance(t, tx)
    {
        s.launch = None;
    }
    if s.experiments_open && s.transport.playing {
        // Resume at the same epoch without advancing by time spent comparing runs.
        s.transport.last_tick = None;
        return animating;
    }
    if !s.transport.playing {
        return animating;
    }
    let before = s.cursor();
    let dt = s
        .transport
        .last_tick
        .replace(t)
        .map_or(0., |last| (t - last).max(0.));
    s.transport.clock_ms += dt * 1000. * s.transport.rate();
    if let Some(run) = s.display_run() {
        let i = run.index_at_ms(s.transport.clock_ms as usize, s.shown_settings());
        s.set_index(i);
    }
    if s.cursor() >= s.last() {
        s.transport.playing = false;
        return true;
    }
    tx.wake_after(Duration::from_millis(16));
    animating || before != s.cursor()
}
pub(super) fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if s.run_menu.is_some() {
        if event.key == Key::Escape {
            workbench::RunMenu::dismiss(s, tx);
        }
        return event.key != Key::Tab;
    }
    if s.launch.take().is_some() && matches!(event.key, Key::Escape | Key::Enter | Key::Text(_)) {
        return true;
    }
    if s.shortcuts {
        // Only the palette can navigate while its dialog covers the workbench.
        if matches!(event.key, Key::Escape | Key::Command('k')) {
            s.dismiss_commands(tx);
            return true;
        }
        return false;
    }
    let analysis_keys = !s.experiments_open && !editing(tx);
    match &event.key {
        Key::Command('[') | Key::BrowserBack if analysis_keys => {
            s.navigate_history(false);
        }
        Key::Command(']') | Key::BrowserForward if analysis_keys => {
            s.navigate_history(true);
        }
        Key::Command('\\') if analysis_keys && s.shown_settings().l1ca() => s.toggle_split(),
        Key::Command('k') => s.toggle_commands(tx),
        Key::Command('f')
            if !s.records.is_empty()
                && s.context_menu.is_none()
                && !s.experiments_open
                && !workbench::diagnostics::chart_expanded(s)
                && (!editing(tx) || tx.focused() == Some("archive-search")) =>
        {
            workbench::open_search(s, tx)
        }
        Key::Command('o') => s.pick_iq(tx),
        Key::Command('n') => s.open_draft(),
        Key::Command('e') => s.export_csv(tx),
        Key::Command('b') => s.toggle_sidebar(Dock::Runs),
        Key::Command(',') => s.open_preferences(),
        Key::Command('i') => s.toggle_sidebar(Dock::Configuration),
        Key::Command(c @ '1'..='8') if s.shown_settings().l1ca() && !experiment_editor(tx) => {
            s.choose_page(Page::ALL[*c as usize - '1' as usize].0)
        }
        Key::Escape => {
            if workbench::ContextMenu::dismiss(s, tx) {
                return true;
            }
            if workbench::diagnostics::close_expanded(s, tx) {
                return true;
            }
            if s.experiments_open {
                if editing(tx) {
                    tx.blur();
                } else {
                    s.experiments_open = false;
                    s.dock = Dock::Analysis;
                    tx.focus("experiments-toggle", true);
                }
                return true;
            }
            if s.research.form.take().is_some()
                || s.research.confirm.take().is_some()
                || s.close_research()
            {
                return true;
            }
            if editing(tx) {
                tx.blur();
                return true;
            }
            if s.transport.events.picker.take().is_some() {
                return true;
            }
            if s.loading_replay().is_some() {
                s.cancel_replay();
                return true;
            }
            s.navigate(|s| {
                s.set_focus_prn(None);
                s.notice = None;
                s.transport.event_log = false;
                s.dock = Dock::Analysis;
            });
        }
        _ if s.experiments_open => return false,
        Key::Left if event.mods.shift => s.step_event(false),
        Key::Right if event.mods.shift => s.step_event(true),
        Key::Left => s.select(s.cursor().saturating_sub(1)),
        Key::Right => s.select(s.cursor() + 1),
        Key::Home => s.select(0),
        Key::End => s.select(s.last()),
        Key::Text(t) if t == " " => s.play(),
        _ => return false,
    }
    true
}

fn experiment_editor(tx: &Tx) -> bool {
    matches!(
        tx.focused(),
        Some("experiments-search" | "experiments-start" | "experiments-end" | "experiments-xyz")
    )
}

fn editing(tx: &Tx) -> bool {
    if experiment_editor(tx) {
        return true;
    }
    tx.focused().is_some_and(|key| {
        matches!(
            key,
            "command-query" | "archive-search" | "jump-seconds" | crate::research::INPUT
        ) || key.starts_with("config-")
            || key.contains("paper-axis-")
            || key.ends_with("-y-min")
            || key.ends_with("-y-max")
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_feedback_localizes_outcomes_and_leaves_cancellation_silent() {
        use crate::preferences::Language;
        use std::io;

        for (language, saved, failed, dialog) in [
            (
                Language::English,
                "CSV saved",
                "Could not save CSV",
                "Could not open the CSV save dialog",
            ),
            (
                Language::Chinese,
                "CSV 已保存",
                "无法保存 CSV",
                "无法打开 CSV 保存对话框",
            ),
        ] {
            let mut s = State::default();
            s.ui.language = language;
            let path = PathBuf::from("example.csv");

            s.report_export(Ok(Some(path.clone())), |_| {
                Err(io::Error::other("disk full"))
            });
            let notice = s.notice.as_deref().unwrap();
            assert!(notice.starts_with(failed));
            assert!(notice.contains("example.csv") && notice.contains("disk full"));

            s.report_export(Err(rune::FileDialogError("unavailable".into())), |_| {
                panic!("dialog failed")
            });
            assert!(s.notice.as_deref().unwrap().starts_with(dialog));

            s.report_export(Ok(Some(path.clone())), |destination| {
                assert_eq!(destination, path.as_path());
                Ok(())
            });
            let expected = format!("{saved} · example.csv");
            assert_eq!(s.notice.as_deref(), Some(expected.as_str()));

            s.report_export(Ok(None), |_| panic!("dialog cancelled"));
            assert_eq!(s.notice.as_deref(), Some(expected.as_str()));
        }
    }

    #[test]
    fn preview_can_be_scrubbed_and_exported_without_a_run_record() {
        let mut s = State::default();
        s.show_example();
        s.goto_ms(5700);
        assert_eq!(s.cursor_ms(), 5700);
        s.choose_page(Page::Position);
        assert_eq!(s.cursor_ms(), 5700);
        assert!(s.records.is_empty());
        let csv = observations_csv(
            s.display_run().unwrap(),
            s.shown_settings(),
            "simulated",
            false,
        );
        let keyed = observations_csv(
            s.display_run().unwrap(),
            s.shown_settings(),
            "simulated",
            true,
        );
        assert!(keyed.contains(",GPS-L1CA,GPS-L1CA-G16\r\n"));
        assert!(!csv.contains("signal_key"));
        assert_eq!(csv.lines().count(), 1 + 120 * 8);
        assert!(
            csv.lines()
                .any(|line| line.starts_with("simulated,5700,") && line.contains(",G16,Lost,,,,"))
        );
        s.select(s.last());
        s.play();
        assert_eq!(s.cursor(), 0);
        assert!(s.transport.playing);
        s.goto_ms(4000);
        assert!(!s.transport.playing);
    }
}

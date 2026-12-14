use super::*;
use rune::{Key, KeyEvent};
use std::{fmt::Write, time::Duration};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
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
            Self::Power => "IQ · dBFS",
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
#[derive(Default)]
pub(super) struct Transport {
    pub playing: bool,
    pub speed: usize,
    pub level: u32,
    pub metric: Metric,
    pub event_log: bool,
    pub anchor: Option<usize>,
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
        self.display_run()
            .map_or(0, |r| r.epochs.len().saturating_sub(1))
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
                self.notice = None;
            }
            _ => self.notice = Some("Enter elapsed time in seconds, for example 5.7".into()),
        }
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
    }
    pub fn choose_page(&mut self, page: Page) {
        self.dock = Dock::Analysis;
        self.transport.event_log = false;
        self.page = page;
        self.shortcuts = false;
    }
    pub fn toggle_commands(&mut self, tx: &mut Tx) {
        self.dock = Dock::Analysis;
        self.shortcuts = !self.shortcuts;
        if self.shortcuts {
            self.command = TextEdit::default();
            tx.focus_when_shown("command-query", true);
        }
    }
    pub fn pick_iq(&mut self, tx: &mut Tx) {
        self.open_draft();
        self.open_file(tx);
    }
    pub fn reset_layout(&mut self) {
        self.runs_open = true;
        self.configuration_open = true;
        self.runs_width = 238.;
        self.config_width = 262.;
        self.dock = Dock::Analysis;
        self.save_layout();
    }
    pub fn export_csv(&mut self, tx: &mut Tx) {
        let Some(run) = self.display_run() else {
            return;
        };
        let source = match self.displayed_source() {
            Some(Source::Demo) => "simulated",
            Some(Source::File { .. }) => "recording",
            _ => "synthetic_iq",
        };
        // Snapshot the selected run at invocation. A worker can finish while the picker is up.
        let csv = observations_csv(run, self.shown_settings(), source);
        let options = FileDialogOptions {
            title: i18n::translated(self.ui.language, "Export visible run observations"),
            file_name: Some(format!("GNSScope-{source}.csv")),
            ..Default::default()
        }
        .filter("CSV", &["csv"]);
        tx.save_file(options, move |s: &mut State, result, _| match result {
            Ok(Some(path)) => match std::fs::write(&path, csv) {
                Ok(()) => s.notice = Some(format!("CSV saved · {}", path.display())),
                Err(e) => s.archive_error = Some(format!("Could not export: {e}")),
            },
            Ok(None) => {}
            Err(e) => s.archive_error = Some(e.to_string()),
        });
    }
}
fn val(v: Option<f64>) -> String {
    v.filter(|x| x.is_finite())
        .map(|x| x.to_string())
        .unwrap_or_default()
}
fn observations_csv(run: &Run, settings: Settings, source: &str) -> String {
    let mut out = String::from(
        "source,elapsed_ms,sample_index,prn,channel,cn0_dbhz,doppler_hz,pseudorange_m,az_deg,el_deg,used,latitude_deg,longitude_deg,ellipsoid_m,speed_mps,pdop,gps_week,gps_sow,pvt_age_ms,events\r\n",
    );
    for (i, e) in run.epochs.iter().enumerate() {
        let p = e.telemetry.position.as_ref();
        let events = e.telemetry.events.join(" | ").replace('"', "\"\"");
        for j in 0..e.telemetry.satellites.len().max(1) {
            let sat = e.telemetry.satellites.get(j);
            let a = sat.and_then(|s| s.angles);
            let _ = write!(
                out,
                "{source},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},\"{}\"\r\n",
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
        }
    }
    out
}

pub(super) fn poll(s: &mut State, t: f64, tx: &mut Tx) -> bool {
    let animating = s.launch.is_some();
    if let Some(launch) = &mut s.launch
        && !launch.advance(t, tx)
    {
        s.launch = None;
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
    if s.launch.take().is_some() && matches!(event.key, Key::Escape | Key::Enter | Key::Text(_)) {
        return true;
    }
    match &event.key {
        Key::Command('k') => s.toggle_commands(tx),
        Key::Command('o') => s.pick_iq(tx),
        Key::Command('n') => s.open_draft(),
        Key::Command('e') => s.export_csv(tx),
        Key::Command('b') => s.toggle_sidebar(Dock::Runs),
        Key::Command(',') => s.open_preferences(),
        Key::Command('i') => s.toggle_sidebar(Dock::Configuration),
        Key::Command(c @ '1'..='8') => s.choose_page(Page::ALL[*c as usize - '1' as usize].0),
        Key::Escape => {
            s.shortcuts = false;
            s.focus_prn = None;
            s.notice = None;
            s.transport.event_log = false;
            s.dock = Dock::Analysis;
        }
        _ if s.shortcuts => return false,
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
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_can_be_scrubbed_and_exported_without_a_run_record() {
        let mut s = State::default();
        s.show_example();
        s.goto_ms(5700);
        assert_eq!(s.cursor_ms(), 5700);
        s.choose_page(Page::Position);
        assert_eq!(s.cursor_ms(), 5700);
        assert!(s.records.is_empty());
        let csv = observations_csv(s.display_run().unwrap(), s.shown_settings(), "simulated");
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

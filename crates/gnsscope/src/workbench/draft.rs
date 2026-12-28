use super::*;
use crate::config::{RecordingTime, WeekMode};
use crate::{Draft, Settings};
use gnss_core::io::IqFormat;
use rune::{FileDialogOptions, Tx};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize)]
struct Preset {
    version: u8,
    int16: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    real: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    ls4: bool,
    receiver: Settings,
}
impl Preset {
    fn new(mut receiver: Settings, format: IqFormat) -> Self {
        // A preset can move between recordings. Only a user-supplied date or
        // reference week is portable. Automatic timestamps stay in the run.
        if receiver.week_mode() == WeekMode::Auto {
            receiver.recording_time = None;
        }
        // Older builds must reject options they cannot reproduce.
        Self {
            version: if receiver.recording_time.is_some() {
                19
            } else if receiver.gps_week_rollover_reference.is_some() {
                18
            } else if receiver.components() {
                17
            } else if receiver.cnav_admission.is_some() {
                13 + u8::from(!receiver.l5_health_policy.strict())
                    + 2 * u8::from(receiver.cnav_quality != Default::default())
            } else if receiver.cnav_tuning.is_some() {
                8 + u8::from(!receiver.l5_health_policy.strict())
                    + 2 * u8::from(receiver.cnav_quality != Default::default())
            } else if receiver.cnav_quality != Default::default() {
                // Keep research opt-in explicit, even if the policy is omitted in a damaged file.
                if receiver.l5_health_policy.strict() {
                    6
                } else {
                    7
                }
            } else if !receiver.l5_health_policy.strict() {
                5
            } else if format == IqFormat::Ls4Int8 {
                4
            } else if receiver.cnav() {
                3
            } else if format.is_real() {
                2
            } else {
                1
            },
            int16: format.is_int16(),
            real: format.is_real(),
            ls4: format == IqFormat::Ls4Int8,
            receiver: receiver.resolved(),
        }
    }

    fn draft(self) -> Result<Draft, String> {
        let research = !self.receiver.l5_health_policy.strict();
        let valid = match self.version {
            1 => !self.real && !self.receiver.has_cnav_search,
            2 => self.real && self.receiver.l1ca() && !self.receiver.has_cnav_search,
            3 => !self.real && self.receiver.cnav() && self.receiver.has_cnav_search,
            4 => {
                self.ls4
                    && !self.int16
                    && !self.real
                    && self.receiver.cnav() == self.receiver.has_cnav_search
            }
            5 => self.receiver.l5() && self.receiver.has_cnav_search && !self.int16 && !self.real,
            6..=11 => {
                self.receiver.cnav() && self.receiver.has_cnav_search && !self.int16 && !self.real
            }
            13..=16 => {
                self.receiver.cnav()
                    && self.receiver.has_cnav_search
                    && !(self.ls4 && (self.real || self.int16))
            }
            12 => self.receiver.components() && !self.int16 && !self.real,
            17 => self.receiver.components() && !(self.ls4 && (self.real || self.int16)),
            18 | 19 => {
                self.receiver.l1ca()
                    && !self.receiver.has_cnav_search
                    && !(self.ls4 && (self.real || self.int16))
            }
            _ => false,
        };
        if !valid
            || !matches!(
                (self.version, self.receiver.recording_time),
                (19, Some(RecordingTime::Date(_))) | (0..=18, None)
            )
            || self.receiver.gps_week_rollover_reference.is_some() != (self.version == 18)
            || self.receiver.components() != matches!(self.version, 12 | 17)
            || self.receiver.component_tuning.is_some() != (self.version == 17)
            || (self.receiver.component_prns.is_some() && !self.receiver.components())
            || research != matches!(self.version, 5 | 7 | 9 | 11 | 14 | 16)
            || self.receiver.cnav_tuning.is_some() != matches!(self.version, 8..=11 | 13..=16)
            || self.receiver.cnav_admission.is_some() != matches!(self.version, 13..=16)
            || (self.receiver.cnav_quality != Default::default())
                != matches!(self.version, 6 | 7 | 10 | 11 | 15 | 16)
            || (self.version <= 4 && self.ls4 != (self.version == 4))
        {
            return Err("Unsupported preset version".into());
        }
        let format = if self.ls4 {
            IqFormat::Ls4Int8
        } else if self.int16 {
            IqFormat::Int16
        } else {
            IqFormat::Int8
        };
        let format = if self.real {
            format.with_real(true)
        } else {
            format
        };
        if let Some([lat, lon, h]) = self.receiver.initial_position_lla_deg_m
            && (!(-90.0..=90.0).contains(&lat)
                || !(-180.0..=180.0).contains(&lon)
                || !h.is_finite())
        {
            return Err("Invalid initial coordinates".into());
        }
        if self.receiver.components() {
            self.receiver.component_config(format)?;
        } else if self.receiver.cm() {
            self.receiver.check_cm(format)?;
        } else if self.receiver.cnav() {
            self.receiver.check_cnav(format)?;
        }
        let draft = Draft::new(self.receiver, format);
        draft.settings()?;
        Ok(draft)
    }
    fn read(path: &Path) -> Result<Draft, String> {
        let info = path.metadata().map_err(|e| e.to_string())?;
        if !info.is_file() || info.len() > 1024 * 1024 {
            return Err("Choose a GNSScope JSON preset under 1 MB".into());
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        serde_json::from_slice::<Preset>(&bytes)
            .map_err(|e| e.to_string())?
            .draft()
    }
}
fn dialog(s: &State, title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: i18n::translated(s.ui.language, title),
        ..Default::default()
    }
    .filter("Receiver settings", &["json"])
}
pub(super) fn save(s: &mut State, tx: &mut Tx) {
    let (receiver, format) = if matches!(s.selection, Selection::Draft) {
        let Ok(settings) = s.draft.settings() else {
            s.draft_error = Some("Fix invalid settings before exporting".into());
            return;
        };
        (settings, s.draft.format)
    } else {
        (
            s.shown_settings(),
            s.displayed_source()
                .map_or(IqFormat::Int8, Source::encoding),
        )
    };
    let preset = Preset::new(receiver, format);
    let mut opts = dialog(s, "Save receiver settings");
    opts.file_name = Some("GNSScope-receiver.json".into());
    s.save_dialog(tx, opts, move |s, result| {
        let path = match result {
            Ok(Some(p)) => p,
            Ok(None) => return,
            Err(e) => {
                s.archive_error = Some(e.to_string());
                return;
            }
        };
        match serde_json::to_vec_pretty(&preset)
            .map_err(|e| e.to_string())
            .and_then(|bytes| fs::write(path, bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => s.notice = Some("Receiver preset saved".into()),
            Err(e) => s.archive_error = Some(e),
        }
    });
}
pub(super) fn load(s: &mut State, tx: &mut Tx) {
    tx.open_file(
        dialog(s, "Open receiver settings"),
        |s: &mut State, result, _| {
            let path = match result {
                Ok(Some(p)) => p,
                Ok(None) => return,
                Err(e) => {
                    s.archive_error = Some(e.to_string());
                    return;
                }
            };
            match Preset::read(&path) {
                Ok(draft) => {
                    s.open_draft();
                    s.draft.use_preset(draft);
                    s.notice =
                        Some("Receiver preset loaded · Review the sample format and rate".into());
                }
                Err(e) => s.archive_error = Some(format!("Preset was not loaded · {e}")),
            }
        },
    );
}

pub(super) const REAL_IF_HELP: &str =
    "At nonzero IF, I-only input works when the signal and its mirror are separate.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum RealIf {
    Zero,
    NearZero,
    Nyquist,
    NearNyquist,
    SeparateSearch,
}

impl RealIf {
    pub(super) fn check(cfg: &Settings) -> Self {
        // The search and its reflection meet at DC or Nyquist. The recording's
        // actual front-end bandwidth cannot be inferred from the search span.
        let offset = cfg.intermediate_frequency_hz.abs();
        let nyquist = cfg.sample_rate_hz as f64 / 2.;
        if offset == 0. {
            Self::Zero
        } else if offset <= cfg.doppler_max_hz {
            Self::NearZero
        } else if offset == nyquist {
            Self::Nyquist
        } else if nyquist - offset <= cfg.doppler_max_hz {
            Self::NearNyquist
        } else {
            Self::SeparateSearch
        }
    }

    pub(super) fn hint(self, t: Theme) -> El {
        let text = match self {
            Self::Zero => {
                "For nonzero IF, enter the recorded value. At zero IF, the Doppler sign is ambiguous."
            }
            Self::NearZero => "The IF is near 0 Hz. A mirror peak may interfere with acquisition.",
            Self::Nyquist => "At half the sample rate, the Doppler sign is ambiguous.",
            Self::NearNyquist => {
                "The IF is near half the sample rate. A mirror peak may interfere with acquisition."
            }
            Self::SeparateSearch => REAL_IF_HELP,
        };
        label(
            text,
            UI_DETAIL,
            if self == Self::SeparateSearch {
                t.muted
            } else {
                t.amber
            },
        )
        .key("real-if-hint")
        .role("status")
        .w_full()
        .wrap()
    }

    fn readout(self, hz: f64, t: Theme) -> El {
        let note = match self {
            Self::Zero => "At zero IF, tracking and positioning may suffer. Use I/Q if available.",
            Self::Nyquist => {
                "The signal and its mirror coincide. Check the recorded sample rate and IF."
            }
            Self::NearZero | Self::NearNyquist => {
                "The Doppler search overlaps its mirror. Check the sample rate, IF and Doppler range."
            }
            Self::SeparateSearch => {
                "The Doppler search is clear of its mirror. Symmetric peaks are normal."
            }
        };
        let ink = if self == Self::SeparateSearch {
            t.ink
        } else {
            t.amber
        };
        let offset = row()
            .gap(RELATED_GAP)
            .child(
                label("IF offset", BODY, t.muted)
                    .grow(1.)
                    .min_w(0.)
                    .truncate(),
            )
            .child(
                literal(format!("{hz} Hz"), MONO, ink)
                    .key("real-input-if")
                    .max_w(132.)
                    .truncate(),
            );
        let explanation = label(note, BODY, t.muted)
            .key("real-input-note")
            .role("status")
            .wrap();
        columns(t, offset, explanation, ITEM_GAP)
    }
}

fn columns(t: Theme, left: El, right: El, stacked_gap: f32) -> El {
    if t.content_width >= 640. {
        row()
            .gap(GROUP_GAP)
            .child(left.grow(1.).min_w(0.))
            .child(right.grow(1.).min_w(0.))
    } else {
        col().gap(stacked_gap).child(left).child(right)
    }
}

fn presets(s: &State, t: Theme) -> El {
    row()
        .center_y()
        .gap(ITEM_GAP)
        .child(activate_button(
            button(t, "load-settings", "Load preset…", false, false),
            load,
        ))
        .child(activate_button(
            button(
                t,
                "save-settings",
                "Save preset…",
                false,
                s.draft.settings().is_err(),
            ),
            save,
        ))
}

pub(super) fn choose(t: Theme, change: bool, compact: bool) -> El {
    let key = if change || compact {
        "open-iq"
    } else {
        "choose-data"
    };
    let title = if change {
        "Change file…"
    } else {
        "Choose recording…"
    };
    activate_button(
        button(t, key, title, !change, false)
            .h(32.)
            .help(i18n::tr(title))
            .help_delay(HELP_DELAY)
            .help_keys([command_key('O')]),
        State::open_file,
    )
}

fn clear_button(t: Theme, saved: bool) -> El {
    activate_button(
        button(t, "clear-draft", "Clear draft", false, false).h(32.),
        move |s, tx| {
            s.inspection.cancel_submission();
            s.run_menu = Some(RunMenu::ClearDraft { saved });
            tx.focus_when_shown("clear-draft-cancel", true);
        },
    )
}

pub(super) fn file_actions(t: Theme) -> El {
    row()
        .center_y()
        .gap(RELATED_GAP)
        .child(choose(t, true, false))
        .child(clear_button(t, false))
}

fn draft_name(path: Option<&Path>, draft: &Draft) -> String {
    path.and_then(Path::file_name).map_or_else(
        || draft.options.signal.title().to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

pub(super) fn resume(s: &State, t: Theme) -> Option<El> {
    let saved = s.unfinished.last()?;
    let name = draft_name(saved.path.as_deref(), &saved.draft);
    let mut title = i18n::tr("Draft");
    if s.unfinished.len() > 1 {
        title.push_str(&format!(" ({})", s.unfinished.len()));
    }
    Some(
        row()
            .key("unfinished-draft")
            .center_y()
            .gap(RELATED_GAP)
            .child(label(title, UI_DETAIL, t.muted))
            .children((s.unfinished.len() > 1).then(|| {
                let next = s.ui.language.choose("Show next draft", "查看下一份草稿");
                activate_button(
                    icon_button(t, "next-draft", next, Icon::Next, false, false),
                    |s, _| {
                        s.unfinished.rotate_right(1);
                    },
                )
            }))
            .child(
                literal(&name, UI_BODY, t.ink)
                    .key("unfinished-name")
                    .min_w(0.)
                    .grow(1.)
                    .truncate_middle()
                    .help_when_truncated(name),
            )
            .child(activate_button(
                button(t, "resume-draft", "Continue draft", false, false).h(32.),
                State::resume_draft,
            ))
            .child(clear_button(t, true)),
    )
}

pub(super) fn confirm_clear(s: &State, t: Theme, cx: &Cx<State>, saved: bool) -> El {
    let lang = s.ui.language;
    let name = if saved && let Some(old) = s.unfinished.last() {
        draft_name(old.path.as_deref(), &old.draft)
    } else {
        draft_name(s.draft_path.as_deref(), &s.draft)
    };
    let title = lang.choose("Clear this draft?", "清空这份草稿？");
    let detail = lang.choose(
        "Unsaved settings will be lost. Your recording, presets, runs and queue will stay unchanged.",
        "将丢弃这份草稿中未保存的参数。原始录制文件、模板、分析记录和队列都会保留。",
    );
    let cancel = activate_button(
        button(t, "clear-draft-cancel", "Cancel", false, false).h(30.),
        RunMenu::dismiss,
    );
    let clear = activate_button(
        button(t, "clear-draft-confirm", "Clear draft", false, false).h(30.),
        move |s, tx| {
            if s.run_menu != Some(RunMenu::ClearDraft { saved }) {
                return;
            }
            s.run_menu = None;
            if saved {
                s.unfinished.pop();
            } else {
                s.clear_recording();
            }
            s.focus_draft(tx);
        },
    );
    confirmation(s, t, cx, "clear-draft-dialog", title, |panel| {
        panel
            .child(literal(&name, UI_BODY, t.ink).truncate_middle().help(name))
            .child(literal(detail, UI_BODY, t.muted).wrap())
            .child(
                row()
                    .gap(RELATED_GAP)
                    .child(el().grow(1.))
                    .child(cancel)
                    .child(clear),
            )
    })
}

pub(super) fn view(s: &State, t: Theme, configuration_visible: bool, height: f32) -> El {
    let lang = s.ui.language;
    let recording = s.recording_details();
    let title = TextStyle::new(22., 560.).tracking(-0.35);
    let width = (t.content_width - 2. * GROUP_GAP).clamp(0., 760.);
    let mut content = col()
        .key("draft-check")
        .self_center()
        .w(width)
        .gap(GROUP_GAP);
    if let Some(path) = &s.draft_path {
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy();
        let hint = if s.busy() {
            lang.choose(
                "Review the receiver settings, then queue the analysis.",
                "检查接收机配置后，将分析加入队列。",
            )
        } else {
            lang.choose(
                "Review the receiver settings before starting the analysis.",
                "开始分析前，请核对接收机配置。",
            )
        };
        content = content.pt((height * 0.12).clamp(GROUP_GAP, 96.)).child(
            row()
                .center_y()
                .gap(GROUP_GAP)
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .gap(RELATED_GAP)
                        .child(
                            literal(name, title, t.ink)
                                .key("draft-filename")
                                .truncate_middle()
                                .help(path.display().to_string())
                                .help_delay(HELP_DELAY),
                        )
                        .child(
                            literal(hint, UI_BODY, t.muted)
                                .wrap()
                                .key("empty-analysis-hint"),
                        ),
                )
                .child(file_actions(t)),
        );
        if !configuration_visible {
            let action = if s.busy() {
                "Queue analysis"
            } else {
                "Start analysis"
            };
            let launch = button(t, "launch-file", action, true, recording.is_err()).h(32.);
            content = content.child(row().center_y().gap(RELATED_GAP).flex_wrap().child(
                if recording.is_ok() {
                    activate_button(launch, |s, _| s.start_file())
                } else {
                    launch
                },
            ));
        }
        let check_icon = if s.inspection.checking() {
            Icon::Clock
        } else if recording.is_err() {
            Icon::Failed
        } else {
            Icon::Check
        };
        content = content.child(
            row()
                .center_y()
                .flex_wrap()
                .gap(RELATED_GAP)
                .child(section_title(t, check_icon, "Recording check").grow(1.))
                .children((!s.waiting_for_recording()).then(|| presets(s, t))),
        );
        if !configuration_visible
            && recording.is_ok()
            && let Some(error) = &s.draft_error
        {
            content = content.child(
                label(error, BODY, t.danger)
                    .key("draft-error")
                    .role("status")
                    .wrap(),
            );
        }
    } else {
        let hint = if s.draft.options.cm() {
            lang.choose(
                "Drop an interleaved Int8 I/Q file here.",
                "将交错 Int8 I/Q 文件拖到这里。",
            )
        } else {
            lang.choose(
                "Drop an IQ or I-only recording here.",
                "将 IQ 或单路实采样文件拖到这里。",
            )
        };
        let prompt = lang.choose("Analyze a recording", "分析录制信号");
        let mut actions = row()
            .center()
            .gap(RELATED_GAP)
            .flex_wrap()
            .child(choose(t, false, false));
        if !s.busy() {
            actions = actions.child(activate_button(
                button(t, "preview-demo", "Explore simulated data", false, false).h(32.),
                |s, _| s.show_example(),
            ));
        }
        let previous = resume(s, t);
        let prompt_height = if previous.is_some() { 270. } else { 200. };
        content = content
            .pt(((height - prompt_height) * 0.40).max(GROUP_GAP))
            .child(
                col()
                    .key("draft-prompt")
                    .items_center()
                    .gap(RELATED_GAP)
                    .child(Icon::Signal.draw(32., t.quiet))
                    .child(literal(prompt, title, t.ink))
                    .child(
                        literal(hint, UI_BODY, t.muted)
                            .key("empty-analysis-hint")
                            .wrap(),
                    )
                    .child(actions.pt(RELATED_GAP))
                    .child(presets(s, t))
                    .children(previous.map(|item| {
                        col()
                            .w(width.min(480.))
                            .pt(RELATED_GAP)
                            .gap(PANEL_INSET)
                            .child(divider(t))
                            .child(item)
                    })),
            );
    }
    // The visible launch control owns the validation status. Showing it in
    // both panels would also announce each edit twice to assistive technology.
    if configuration_visible && recording.is_err() {
        return content.pb(GROUP_GAP);
    }
    details(
        s,
        Theme {
            content_width: width,
            ..t
        },
        content.pb(GROUP_GAP),
        recording,
    )
}

fn details(
    s: &State,
    t: Theme,
    mut body: El,
    recording: Result<(Settings, Option<u64>), String>,
) -> El {
    let (cfg, size) = match recording {
        Ok(v) => v,
        Err(e) => {
            let ink = if s.inspection.checking() {
                t.muted
            } else {
                t.danger
            };
            return body.child(
                label(e, BODY, ink)
                    .key("recording-check-error")
                    .role("status")
                    .wrap(),
            );
        }
    };
    let format = s.draft.format;
    // The draft duration is only a requested limit. Actual coverage needs the file.
    let Some(size) = size else {
        return if format.is_real() {
            body.child(RealIf::check(&cfg).readout(cfg.intermediate_frequency_hz, t))
        } else {
            body
        };
    };
    let bytes = format.bytes_per_sample();
    let encoding = if format.is_int16() {
        "Int16 LE"
    } else {
        "Int8"
    };
    let layout = if format == IqFormat::Ls4Int8 {
        "LS4 I/Q"
    } else if format.is_real() {
        "I only"
    } else {
        "interleaved I/Q"
    };
    let line = |title: &str, value: String| {
        row()
            .center_y()
            .gap(RELATED_GAP)
            .child(label(title, BODY, t.muted).grow(1.).min_w(0.).truncate())
            .child(label(value, MONO, t.ink))
    };
    let available = size / bytes;
    let duration = available as f64 / cfg.sample_rate_hz as f64;
    let span = cfg.file_samples(available) as f64 / cfg.sample_rate_hz as f64;
    body = body.child(line(
        "Input file",
        format!("{:.2} MiB   /   {duration:.3} s", size as f64 / 1048576.),
    ));
    if !size.is_multiple_of(bytes) || size < bytes {
        body = body.child(
            label(
                "File size is inconsistent with the selected interleaved IQ format.",
                BODY,
                t.amber,
            )
            .wrap(),
        );
    }
    let fraction = (span / duration.max(0.000001)).min(1.0) as f32;
    body = body.child(
        canvas_with(move |[w, h], _| {
            Shape::new().fill(
                vec![[0., 0.], [w * fraction, 0.], [w * fraction, h], [0., h]],
                t.cyan,
            )
        })
        .w_full()
        .h(4.)
        .radius(2.)
        .fill(t.grid),
    );
    let search = if cfg.prn == 0 {
        "All 32 GPS satellites".to_string()
    } else {
        format!("G{:02} · single channel", cfg.prn)
    };
    let summary = col()
        .gap(ITEM_GAP)
        .child(line("Encoding", format!("{encoding} · {layout}")))
        .children(
            (format == IqFormat::Ls4Int8 || cfg.components() || cfg.cnav())
                .then(|| line("IF offset", format!("{} Hz", cfg.intermediate_frequency_hz))),
        )
        .child(line(
            "Sampling",
            format!("{:.3} Msps", cfg.sample_rate_hz as f64 / 1e6),
        ))
        .child(line("Window", format!("{span:.3} s")))
        .child(line(
            "Expected input",
            format!(
                "{:.1} MiB",
                span * cfg.sample_rate_hz as f64 * bytes as f64 / 1048576.
            ),
        ));
    if cfg.components() {
        let l = s.ui.language;
        let identity = if cfg.bds() {
            "BDS-B1I · D1 / D2 · BDT"
        } else {
            "GPS-L1C · L1CD / L1CP · CNAV-2"
        };
        let prns = cfg.prns();
        let sats = prns
            .iter()
            .map(|&p| cfg.satellite(p))
            .collect::<Vec<_>>()
            .join("  ");
        let hint = l.choose(
            "A fix needs at least four satellites with valid broadcast data and ranges.",
            "定位至少需要四颗卫星具备有效广播星历和合格伪距。",
        );
        return body
            .child(section_rule(t))
            .child(
                literal(identity, TITLE, t.ink)
                    .wrap()
                    .key("component-draft"),
            )
            .child(summary)
            .child(line(
                "PVT interval",
                format!("{} ms", cfg.pvt_output_rate_ms),
            ))
            .child(line(
                l.choose("Satellite count", "卫星数"),
                prns.len().to_string(),
            ))
            .child(
                literal(sats, MONO, t.muted)
                    .wrap()
                    .key("component-selection"),
            )
            .child(literal(hint, UI_DETAIL, t.muted).wrap());
    }
    if cfg.cnav() {
        let l = s.ui.language;
        let components = if cfg.l5() {
            "Q5 / I5 · NH20 / NH10 · CNAV"
        } else {
            "CM / CL · CNAV · PVT"
        };
        body = body.child(line(cfg.signal.title(), components.into()));
        let summary = summary.child(line("Search", search)).child(line(
            "PVT interval",
            format!("{} ms", cfg.pvt_output_rate_ms),
        ));
        if cfg.prn != 0 {
            body = body.child(label("Short or single-channel runs are for signal inspection. Use all PRNs and a longer recording for a position fix.", BODY, t.muted).wrap());
        }
        if cfg.l5() {
            body = body.child(
                line(
                    l.choose("L5 health policy", "L5 健康检查策略"),
                    cfg.l5_health_policy.title(l).into(),
                )
                .key("draft-l5-policy"),
            );
        }
        let mut limits = analysis_section("draft-cnav-quality").child(section_title(
            t,
            Icon::Filters,
            l.choose("Quality limits", "质量门限"),
        ));
        for field in crate::config::Field::QUALITY {
            limits = limits.child(line(field.title(cfg.signal), field.with_unit(cfg)));
        }
        let input = analysis_section("draft-cnav-input")
            .child(section_title(t, Icon::Signal, "Input"))
            .child(summary.gap(RELATED_GAP));
        let fields = if t.content_width >= 640. {
            section_pair(t, input.grow(1.), limits.grow(1.))
        } else {
            section_stack(t, [input, limits])
        };
        return body.child(col().child(section_rule(t)).child(fields));
    }
    if cfg.cm() {
        return body
            .child(line("GPS L2C CM", format!("G{:02}", cfg.prn)))
            .child(summary)
            .child(super::cm_view::limits(s, t));
    }
    let yes = |flag| i18n::tr(if flag { "On" } else { "Off" });
    let receiver = col()
        .gap(ITEM_GAP)
        .child(line("Search", search))
        .child(line(
            "Doppler",
            format!(
                "±{:.0} Hz  /  {:.0} Hz",
                cfg.doppler_max_hz, cfg.doppler_step_hz
            ),
        ))
        .child(line(
            "PVT interval",
            format!("{} ms", cfg.pvt_output_rate_ms),
        ))
        .children(
            cfg.reference_week()
                .map(|week| line("GPS reference week", week.to_string())),
        )
        .child(line(
            "Hatch  /  Kalman",
            format!(
                "{}  /  {}",
                yes(cfg.enable_carrier_smoothing),
                yes(cfg.enable_kalman)
            ),
        ));
    body = body.child(columns(t, summary, receiver, GROUP_GAP));
    if format.is_real() {
        body = body
            .child(divider(t))
            .child(RealIf::check(&cfg).readout(cfg.intermediate_frequency_hz, t));
    }
    if cfg.prn != 0 || span < 2. {
        body=body.child(label("Short or single-channel runs are for signal inspection. Use all PRNs and a longer recording for a position fix.",BODY,t.amber).wrap());
    }
    if let Some([lat, lon, h]) = cfg.initial_position_lla_deg_m {
        body = body.child(line(
            "Initial position",
            format!("{lat:.6}°  {lon:.6}°  {h:.1} m"),
        ));
    }
    body
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_presets_require_matching_identity_prns_and_layout() {
        use crate::config::{Field, Signal};
        let mut d = Draft::default();
        d.select_signal(Signal::L1c);
        d.inputs[Field::Prn as usize] = rune::TextEdit::new("3,32");
        d.inputs[Field::If as usize] = rune::TextEdit::new("95625");
        d.switches_mut().parallel_acquisition = false;
        let gps = d.settings().unwrap();
        d.select_signal(Signal::B1i);
        for invalid in ["", "2,2", "0,6", "64", "1,", "-1"] {
            d.inputs[Field::Prn as usize] = rune::TextEdit::new(invalid);
            assert!(d.settings().is_err());
        }
        d.inputs[Field::Prn as usize] = rune::TextEdit::new("63, 6, 1");
        let bds = d.settings().unwrap();
        assert_eq!(bds.prns(), [1, 6, 63]);
        assert!(bds.parallel_tracking);
        d.select_signal(Signal::L1c);
        assert_eq!(d.settings().unwrap(), gps);
        for settings in [gps, bds] {
            for format in [IqFormat::Int8, IqFormat::Ls4Int8, IqFormat::Int16] {
                let p = Preset::new(settings, format);
                assert_eq!(p.version, 17);
                let raw = serde_json::to_string(&p).unwrap();
                let copy = serde_json::from_str::<Preset>(&raw)
                    .unwrap()
                    .draft()
                    .unwrap();
                assert_eq!(copy.format, format);
                assert_eq!(copy.settings().unwrap(), settings);
                let mut broken = Preset::new(settings, format);
                broken.version = 1;
                assert!(broken.draft().is_err());
            }
            for f in [IqFormat::RealInt8, IqFormat::RealInt16] {
                assert!(Preset::new(settings, f).draft().is_err());
            }
            for mask in [0, 1, 1u64 << 63 | 3] {
                assert!(
                    Preset::new(
                        Settings {
                            component_prns: Some(mask),
                            ..settings
                        },
                        IqFormat::Int8
                    )
                    .draft()
                    .is_err()
                );
            }
        }
        d.inputs[Field::Prn as usize] = rune::TextEdit::new("33");
        assert!(d.settings().is_err());
        d.select_signal(Signal::B1i);
        assert_eq!(d.settings().unwrap(), bds);
        d.select_signal(Signal::L1c);
        assert!(d.settings().is_err());
    }

    #[test]
    fn version_12_uses_the_original_component_receiver_defaults() {
        use crate::config::Signal;
        for signal in [Signal::B1i, Signal::L1c] {
            let defaults = Settings::component_defaults(signal);
            let old = Settings {
                component_tuning: None,
                cold_interval_ms: 800,
                reacquisition_interval_ms: 400,
                cn0_samples: 10,
                spacing_chips: 0.5,
                prns_per_scan: 4,
                min_cn0: 33.,
                min_pll_lock: 0.9,
                parallel_acquisition: false,
                parallel_tracking: false,
                prn: 6,
                ..defaults
            };
            let json = serde_json::json!({"version":12, "int16":false, "receiver":old});
            assert!(json["receiver"].get("component_tuning").is_none());
            let restored = serde_json::from_value::<Preset>(json.clone())
                .unwrap()
                .draft()
                .unwrap();
            let expected = Settings {
                prn: 6,
                cold_interval_ms: 400,
                reacquisition_interval_ms: 400,
                parallel_acquisition: false,
                parallel_tracking: false,
                ..defaults
            };
            assert_eq!(restored.settings().unwrap(), expected);
            assert_eq!(
                old.component_config(IqFormat::Int8).unwrap().tracking,
                expected.component_config(IqFormat::Int8).unwrap().tracking
            );
            let mut wrong = json;
            wrong["version"] = 17.into();
            assert!(
                serde_json::from_value::<Preset>(wrong)
                    .unwrap()
                    .draft()
                    .is_err()
            );
            for f in [IqFormat::RealInt8, IqFormat::RealInt16] {
                let new = Settings {
                    sample_rate_hz: 12_276_000,
                    intermediate_frequency_hz: 3_069_000.,
                    parallel_acquisition: false,
                    pvt_output_rate_ms: 140,
                    ..defaults
                };
                let saved = Preset::new(new, f);
                let restored = saved.draft().unwrap();
                assert_eq!(restored.format, f);
                assert_eq!(restored.settings().unwrap(), new);
            }
        }
    }

    #[test]
    fn real_if_advice_tracks_both_edges_of_the_sampled_band() {
        let mut cfg = Settings {
            sample_rate_hz: 10_230_000,
            doppler_max_hz: 10_000.,
            ..Settings::default()
        };
        for (hz, expected) in [
            (0., RealIf::Zero),
            (10_000., RealIf::NearZero),
            (10_001., RealIf::SeparateSearch),
            (2_557_500., RealIf::SeparateSearch),
            (5_104_999., RealIf::SeparateSearch),
            (5_105_000., RealIf::NearNyquist),
            (5_115_000., RealIf::Nyquist),
        ] {
            for signed in [hz, -hz] {
                cfg.intermediate_frequency_hz = signed;
                assert_eq!(RealIf::check(&cfg), expected, "IF {signed} Hz");
            }
        }
    }

    #[test]
    fn invalid_preset_cannot_start_a_receiver() {
        let receiver = Settings {
            sample_rate_hz: 0,
            ..Default::default()
        };
        assert!(Preset::new(receiver, IqFormat::Int16).draft().is_err());
        let receiver = Draft::default().settings().unwrap();
        let legacy = serde_json::json!({"version":1, "int16":true, "receiver":receiver});
        let draft = serde_json::from_value::<Preset>(legacy)
            .unwrap()
            .draft()
            .unwrap();
        assert_eq!(draft.settings().unwrap(), receiver);
        assert!(matches!(draft.format, IqFormat::Int16));
    }

    #[test]
    fn cnav_presets_are_versioned_and_check_fixed_fields_before_copying() {
        use crate::config::Signal;
        for signal in [Signal::L2c, Signal::L5] {
            let mut draft = Draft::default();
            draft.select_signal(signal);
            let receiver = Settings {
                acquisition_threshold: 22.5,
                ..draft.settings().unwrap()
            };
            let encoded = serde_json::to_value(Preset::new(receiver, IqFormat::Int8)).unwrap();
            assert_eq!(encoded["version"], 3);
            let load = |json| serde_json::from_value::<Preset>(json).unwrap().draft();
            assert_eq!(load(encoded.clone()).unwrap().settings().unwrap(), receiver);
            let mut bad = encoded.clone();
            bad["receiver"]["pvt_output_rate_ms"] = 500.into();
            assert!(load(bad).is_err());
            let mut old = encoded;
            old["version"] = 1.into();
            assert!(load(old.clone()).is_err());
            old["receiver"]
                .as_object_mut()
                .unwrap()
                .remove("has_cnav_search");
            assert_eq!(
                load(old).unwrap().settings().unwrap(),
                draft.settings().unwrap()
            );
        }
    }

    #[test]
    fn extended_cnav_presets_require_consistent_policy_layout_and_gates() {
        use crate::config::{Field, L5Policy, ProfileGrid, Signal};
        let restore = |json| {
            serde_json::from_value::<Preset>(json)
                .ok()
                .and_then(|p| p.draft().ok())
        };
        for (signal, policy, version, ksps) in [
            (Signal::L2c, L5Policy::Strict, 13, "12000"),
            (Signal::L5, L5Policy::Strict, 13, "50000"),
            (Signal::L5, L5Policy::Research, 14, "50000"),
            (Signal::L5, L5Policy::L1Reference, 14, "50000"),
        ] {
            let mut d = Draft::default();
            d.select_signal(signal);
            d.options.l5_health_policy = policy;
            for (field, value) in [
                (Field::Pvt, "140"),
                (Field::Rate, ksps),
                (
                    Field::If,
                    if signal == Signal::L5 {
                        "-12000000"
                    } else {
                        "2500000"
                    },
                ),
                (Field::Batch, "7"),
                (Field::Cn0, "9"),
                (Field::MinCn0, "22.5"),
                (Field::Coherence, "0.75"),
            ] {
                d.inputs[field as usize] = rune::TextEdit::new(value);
            }
            let flags = &mut d.cnav_switches[usize::from(signal == Signal::L5)];
            flags.enable_raim = false;
            flags.enable_carrier_smoothing = true;
            flags.enable_kalman = true;
            flags.carrier_aiding = false;
            flags.average_doppler_over_pvt_epoch = true;
            flags.parallel_acquisition = false;
            flags.profile_grid = ProfileGrid::Wide;
            for (quality, v) in [("6", version), ("7.25", version + 2)] {
                d.inputs[Field::TrackingPower as usize] = rune::TextEdit::new(quality);
                for format in [
                    IqFormat::Int8,
                    IqFormat::Int16,
                    IqFormat::RealInt8,
                    IqFormat::RealInt16,
                    IqFormat::Ls4Int8,
                ] {
                    d.set_format(format);
                    let cfg = d.settings().unwrap();
                    let options = cfg.cnav_config().unwrap();
                    assert!(
                        options.hatch && options.kalman && options.average_doppler && !options.raim
                    );
                    assert!(
                        !options.carrier_aiding
                            && !options.parallel_acquisition
                            && options.parallel_tracking
                    );
                    assert_eq!(
                        (options.output_ms, options.cn0_window, options.prns_per_scan),
                        (140, 9, 7)
                    );
                    let raw = serde_json::to_value(Preset::new(cfg, format)).unwrap();
                    assert_eq!(raw["version"], v);
                    let draft = restore(raw.clone()).unwrap();
                    assert_eq!((draft.settings().unwrap(), draft.format), (cfg, format));
                    for key in [
                        "cnav_admission",
                        "cnav_tuning",
                        "l5_health_policy",
                        "cnav_quality",
                    ] {
                        let mut bad = raw.clone();
                        if bad["receiver"]
                            .as_object_mut()
                            .unwrap()
                            .remove(key)
                            .is_some()
                        {
                            assert!(restore(bad).is_none(), "{key}");
                        }
                    }
                    for (field, val) in [
                        ("pvt_output_rate_ms", 121),
                        ("prns_per_scan", 33),
                        ("cn0_samples", 0),
                        ("min_cn0", 61),
                    ] {
                        let mut bad = raw.clone();
                        bad["receiver"][field] = val.into();
                        assert!(restore(bad).is_none(), "{field}");
                    }
                    let mut bad = raw.clone();
                    bad["receiver"]["cnav_admission"]["loss_periods"] = 4.into();
                    assert!(restore(bad).is_none());
                    let mut bad = raw;
                    bad["ls4"] = true.into();
                    bad["real"] = true.into();
                    assert!(restore(bad).is_none());
                }
            }
        }
    }

    #[test]
    fn tuned_cnav_presets_keep_loops_quality_policy_and_format_together() {
        use crate::config::{Field, L5Policy, Signal};
        for (signal, policy, version) in [
            (Signal::L2c, L5Policy::Strict, 8),
            (Signal::L5, L5Policy::Strict, 8),
            (Signal::L5, L5Policy::Research, 9),
            (Signal::L5, L5Policy::L1Reference, 9),
        ] {
            let mut draft = Draft::default();
            draft.select_signal(signal);
            draft.options.l5_health_policy = policy;
            draft.inputs[Field::CodeGain as usize] = rune::TextEdit::new("0.2");
            for (power, v) in [("6", version), ("8", version + 2)] {
                draft.inputs[Field::TrackingPower as usize] = rune::TextEdit::new(power);
                let cfg = draft.settings().unwrap();
                for format in [IqFormat::Int8, IqFormat::Ls4Int8] {
                    let raw = serde_json::to_value(Preset::new(cfg, format)).unwrap();
                    let load = |v| {
                        serde_json::from_value::<Preset>(v)
                            .ok()
                            .and_then(|p| p.draft().ok())
                    };
                    assert_eq!(raw["version"], v);
                    let restored = load(raw.clone()).unwrap();
                    assert_eq!(restored.format, format);
                    assert_eq!(restored.settings().unwrap(), cfg);
                    for key in [
                        "cnav_tuning",
                        "cnav_quality",
                        "l5_health_policy",
                        "has_cnav_search",
                    ] {
                        let mut bad = raw.clone();
                        if bad["receiver"]
                            .as_object_mut()
                            .unwrap()
                            .remove(key)
                            .is_some()
                        {
                            assert!(load(bad).is_none());
                        }
                    }
                    let mut bad = raw.clone();
                    bad["receiver"]["cnav_tuning"]["tap_radius_samples"] = 0.into();
                    assert!(load(bad).is_none());
                    let mut bad = raw;
                    bad["version"] = 3.into();
                    assert!(load(bad).is_none());
                }
            }
        }
    }

    #[test]
    fn cnav_quality_presets_require_complete_limits_and_matching_health_policy() {
        use crate::config::{L5Policy, Signal};
        use gnss_core::receiver::CnavQuality;
        for (signal, policy, version) in [
            (Signal::L2c, L5Policy::Strict, 6),
            (Signal::L5, L5Policy::Strict, 6),
            (Signal::L5, L5Policy::Research, 7),
            (Signal::L5, L5Policy::L1Reference, 7),
        ] {
            let mut draft = Draft::default();
            draft.select_signal(signal);
            let settings = Settings {
                l5_health_policy: policy,
                cnav_quality: CnavQuality {
                    min_tracking_power: 7.5,
                    min_range_cn0_dbhz: 40.,
                    min_fix_satellites: 6,
                    max_velocity_residual_mps: 0.02,
                },
                ..draft.settings().unwrap()
            };
            for format in [IqFormat::Int8, IqFormat::Ls4Int8] {
                let preset = serde_json::to_value(Preset::new(settings, format)).unwrap();
                assert_eq!(preset["version"], version);
                let load = |v| {
                    serde_json::from_value::<Preset>(v)
                        .ok()
                        .and_then(|p| p.draft().ok())
                };
                let copy = load(preset.clone()).unwrap();
                assert_eq!(copy.settings().unwrap(), settings);
                assert_eq!(copy.format, format);
                for other in (1..=7).filter(|&n| n != version) {
                    let mut bad = preset.clone();
                    bad["version"] = other.into();
                    assert!(load(bad).is_none());
                }
                for field in ["cnav_quality", "has_cnav_search", "l5_health_policy"] {
                    let mut bad = preset.clone();
                    if bad["receiver"]
                        .as_object_mut()
                        .unwrap()
                        .remove(field)
                        .is_some()
                    {
                        assert!(load(bad).is_none());
                    }
                }
                let mut bad = preset.clone();
                bad["receiver"]["cnav_quality"]["min_fix_satellites"] = 3.into();
                assert!(load(bad.clone()).is_none());
                bad["receiver"]["cnav_quality"]
                    .as_object_mut()
                    .unwrap()
                    .remove("min_fix_satellites");
                assert!(load(bad).is_none());
            }
        }
    }

    #[test]
    fn l5_research_presets_require_explicit_policy_and_version_five() {
        use crate::config::{L5Policy, Signal};
        let mut draft = Draft::default();
        draft.select_signal(Signal::L5);
        let strict = draft.settings().unwrap();
        assert!(strict.l5_health_policy.strict());
        let legacy = serde_json::to_value(strict).unwrap();
        assert!(legacy.get("l5_health_policy").is_none());
        assert_eq!(serde_json::from_value::<Settings>(legacy).unwrap(), strict);
        for policy in [L5Policy::Research, L5Policy::L1Reference] {
            draft.options.l5_health_policy = policy;
            let settings = draft.settings().unwrap();
            assert_eq!(settings.l5_health_policy, policy);
            for format in [IqFormat::Int8, IqFormat::Ls4Int8] {
                let value = serde_json::to_value(Preset::new(settings, format)).unwrap();
                assert_eq!(value["version"], 5);
                assert_eq!(value["receiver"]["l5_health_policy"], policy.as_str());
                let load = |v| serde_json::from_value::<Preset>(v).unwrap().draft();
                let copy = load(value.clone()).unwrap();
                assert_eq!(copy.settings().unwrap(), settings);
                assert_eq!(copy.format, format);
                for field in ["int16", "real"] {
                    let mut bad = value.clone();
                    bad[field] = true.into();
                    assert!(load(bad).is_err());
                }
                let mut bad = value.clone();
                bad["version"] = if format == IqFormat::Int8 { 3 } else { 4 }.into();
                assert!(load(bad).is_err());
                let mut bad = value.clone();
                bad["receiver"]["signal"] = "GPS-L2C".into();
                assert!(load(bad).is_err());
                let mut bad = value;
                bad["receiver"]
                    .as_object_mut()
                    .unwrap()
                    .remove("l5_health_policy");
                assert!(load(bad).is_err());
            }
            draft.select_signal(Signal::L2c);
            assert!(draft.settings().unwrap().l5_health_policy.strict());
            draft.select_signal(Signal::L5);
            assert_eq!(draft.settings().unwrap(), strict);
        }
    }

    #[test]
    fn packed_presets_keep_signal_and_reject_contradictory_encodings() {
        use crate::config::Signal;
        let load = |json| serde_json::from_value::<Preset>(json).unwrap().draft();
        for signal in [Signal::L1, Signal::L2c, Signal::Cm, Signal::L5] {
            let mut draft = Draft::default();
            draft.select_signal(signal);
            let receiver = draft.settings().unwrap();
            let json = serde_json::to_value(Preset::new(receiver, IqFormat::Ls4Int8)).unwrap();
            assert_eq!(json["version"], 4);
            let restored = load(json.clone()).unwrap();
            assert_eq!(restored.format, IqFormat::Ls4Int8);
            assert_eq!(restored.settings().unwrap(), receiver);
            for (key, value) in [
                ("ls4", false.into()),
                ("real", true.into()),
                ("int16", true.into()),
                ("version", 1.into()),
                ("version", 3.into()),
            ] {
                let mut bad = json.clone();
                bad[key] = value;
                assert!(load(bad).is_err());
            }
        }
    }

    #[test]
    fn date_preset_keeps_explicit_input_but_automatic_presets_never_bind_a_recording() {
        let settings = Settings::default();
        let date = RecordingTime::Date("2026-07-01".parse().unwrap());
        let utc = RecordingTime::Utc("2026-09-07T08:12:48".parse().unwrap());
        for format in [IqFormat::Int16, IqFormat::RealInt8, IqFormat::Ls4Int8] {
            let dated = Settings {
                recording_time: Some(date),
                ..settings
            };
            let preset = Preset::new(dated, format);
            assert_eq!(preset.version, 19);
            let json = serde_json::to_string(&preset).unwrap();
            let decode = || serde_json::from_str::<Preset>(&json).unwrap();
            let copy = decode().draft().unwrap();
            assert_eq!(copy.week_mode, WeekMode::Date);
            assert_eq!(copy.settings().unwrap(), dated);
            let mut damaged = decode();
            damaged.receiver.gps_week_rollover_reference = Some(2425);
            assert!(damaged.draft().is_err());
            for time in [None, Some(utc), Some(RecordingTime::Conflict)] {
                let mut forged = decode();
                forged.receiver.recording_time = time;
                assert!(forged.draft().is_err());
                let auto = Preset::new(
                    Settings {
                        recording_time: time,
                        ..settings
                    },
                    format,
                );
                assert_eq!(auto.receiver, settings);
                assert_eq!(auto.draft().unwrap().week_mode, WeekMode::Auto);
            }
        }
    }

    #[test]
    fn gps_reference_week_is_optional_and_only_applies_to_l1_ca() {
        use crate::config::{Field, Signal};
        let mut d = Draft::default();
        let original = d.settings().unwrap();
        let index = Field::Week as usize;
        assert!(d.inputs[index].text.is_empty());
        d.week_mode = WeekMode::Manual;
        for bad in ["65536", "1.5", "-1", "NaN"] {
            d.inputs[index] = rune::TextEdit::new(bad);
            assert!(d.settings().is_err());
        }
        d.inputs[index] = rune::TextEdit::new("2435");
        for signal in [
            Signal::L1c,
            Signal::B1i,
            Signal::Cm,
            Signal::L5,
            Signal::L2c,
        ] {
            d.select_signal(signal);
            assert_eq!(d.settings().unwrap().gps_week_rollover_reference, None);
        }
        d.select_signal(Signal::L1);
        let settings = d.settings().unwrap();
        assert_eq!(
            settings
                .receiver()
                .continuous_pvt
                .gps_week_rollover_reference,
            Some(2435)
        );
        for format in [IqFormat::Int16, IqFormat::RealInt8, IqFormat::Ls4Int8] {
            let preset = Preset::new(settings, format);
            assert_eq!(preset.version, 18);
            let bytes = serde_json::to_vec(&preset).unwrap();
            let decode = || serde_json::from_slice::<Preset>(&bytes).unwrap();
            assert_eq!(decode().draft().unwrap().settings().unwrap(), settings);
            let mut missing = decode();
            missing.receiver.gps_week_rollover_reference = None;
            assert!(missing.draft().is_err());
            let mut old = decode();
            old.version = Preset::new(original, format).version;
            assert!(old.draft().is_err());
        }
        d.inputs[index] = rune::TextEdit::new(" ");
        assert!(d.settings().is_err());
        d.week_mode = WeekMode::Auto;
        assert_eq!(d.settings().unwrap(), original);
    }

    #[test]
    fn presets_keep_layout_and_long_window() {
        let receiver = Settings {
            duration_ms: 3_600_000,
            ..Settings::default()
        };
        for format in [
            IqFormat::Int8,
            IqFormat::Int16,
            IqFormat::RealInt8,
            IqFormat::RealInt16,
            IqFormat::Ls4Int8,
        ] {
            let value = serde_json::to_value(Preset::new(receiver, format)).unwrap();
            assert_eq!(value.get("real").is_some(), format.is_real());
            let draft = serde_json::from_value::<Preset>(value)
                .unwrap()
                .draft()
                .unwrap();
            assert_eq!(draft.settings().unwrap(), receiver);
            assert_eq!(draft.format, format);
        }
    }
}

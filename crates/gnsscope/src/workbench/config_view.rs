use super::sidebar::{self, DOCK_TITLE, ROW_GAP, ROW_LABEL, SECONDARY};
use super::{
    CONTROL_SIZE, ITEM_GAP, Icon, MONO, RELATED_GAP, TITLE, Theme, UI_BODY, UI_DETAIL,
    activate_button, button, command_key, icon_button, label, literal, readout_row, scroll_pane,
    segment_bar, text_segment,
};
use crate::config::{Draft, Field, L5Policy, ProfileGrid, Settings, Signal};
use crate::receiver::Source;
use crate::{Outcome, Selection, State, i18n};
use gnss_core::{acquisition::SearchProfile, io::IqFormat, receiver::CnavQuality};
use rune::{Align, El, col, row};

mod inspector;

pub(super) fn view(state: &State, t: Theme, draft_visible: bool) -> El {
    let editing = matches!(state.selection, Selection::Draft);
    let settings = state.shown_settings();
    let run = state.display_run().filter(|_| settings.l1ca());
    let inspecting = run.filter(|_| !state.diagnostics.inspector.configuration);
    let mut header = col()
        .key("configuration-header")
        .padding(RELATED_GAP)
        .gap(RELATED_GAP);
    let mut content = col()
        .key("configuration-panel")
        .px(RELATED_GAP)
        .pb(if inspecting.is_some() {
            0.
        } else {
            RELATED_GAP
        })
        .gap(RELATED_GAP);
    let mut footer = None;
    let mut real_if = None;
    if editing {
        let validation = state.draft.file_settings(state.draft_path.as_deref());
        if state.draft.format.is_real() {
            real_if = validation.as_ref().ok().map(super::draft::RealIf::check);
        }
        header = header.child(draft_header(state, t, draft_visible));
        content = content.children(signal_selector(state, t));
        footer = Some(draft_footer(state, t, validation.err()));
    } else {
        if let Some(run) = run {
            header = header.child(inspector::tabs(state, run, t));
        } else {
            header = header.child(
                label("Configuration", DOCK_TITLE, t.ink)
                    .px(RELATED_GAP)
                    .py(6.),
            );
        }
        header = header.child(run_header(state, t, inspecting.is_some()));
    }
    if !editing
        && settings.l1ca()
        && (inspecting.is_none() || state.preview && matches!(state.selection, Selection::Latest))
    {
        content = content.child(examples(t));
    }
    // Separate scroll identities keep long parameter lists from displacing the
    // selected snapshot when switching tabs or opening a new draft.
    let (key, body) = if let Some(run) = inspecting {
        ("inspector-scroll", inspector::view(state, run, t))
    } else {
        let key = if editing {
            "draft-scroll"
        } else {
            "snapshot-scroll"
        };
        (key, parameters(state, t, settings, editing, real_if))
    };
    col()
        .transition(rune::Transition::none())
        .min_h(0.)
        .grow(1.)
        .child(header)
        .child(scroll_pane(key, content.child(body)))
        .children(footer)
}

fn run_header(state: &State, t: Theme, inspecting: bool) -> El {
    let (mode, id) = match &state.selection {
        Selection::Draft => unreachable!(),
        Selection::Queued(_) => ("Queued", None),
        Selection::History(replay) if replay.entry.outcome != Outcome::Complete => {
            (replay.entry.outcome.label(), Some(replay.entry.id))
        }
        Selection::History(replay) => ("History", Some(replay.entry.id)),
        Selection::Latest if state.preview => ("Preview", None),
        Selection::Latest if state.busy() && state.paused => ("Paused", None),
        Selection::Latest if state.busy() => ("Running", None),
        Selection::Latest => ("Latest", state.latest_record),
    };
    let mut meta = row()
        .center_y()
        .gap(ITEM_GAP)
        .child(label(mode, SECONDARY, t.quiet).key("config-mode"));
    if let Some(id) = id {
        meta = meta.child(literal(format!("#{id}"), SECONDARY, t.quiet).key("inspector-run-id"));
    }
    let source = state.displayed_source();
    let name = source.map_or_else(|| "—".into(), super::source_title);
    let identity = col()
        .min_w(0.)
        .grow(1.)
        .gap(ROW_GAP)
        .child(
            literal(&name, TITLE, t.ink)
                .key(if inspecting {
                    "inspector-source"
                } else {
                    "snapshot-source"
                })
                .truncate_middle()
                .help_when_truncated(name),
        )
        .child(meta);
    let mut line = row()
        .center_y()
        .gap(ITEM_GAP)
        .pl(RELATED_GAP)
        .child(identity)
        .child(activate_button(
            icon_button(t, "copy-config", "Copy to draft", Icon::Copy, false, false),
            |s, _| s.copy_to_draft(),
        ));
    if matches!(state.selection, Selection::History(_))
        || (matches!(state.selection, Selection::Latest) && !state.busy())
    {
        let title = if state.busy() {
            "Queue again"
        } else {
            "Run again"
        };
        line = line.child(activate_button(
            icon_button(t, "rerun", title, Icon::Reset, false, false),
            |s, _| s.rerun(),
        ));
    }
    let mut group = col().gap(ROW_GAP).child(line);
    if !inspecting && let Some(source) = source {
        group = group.child(
            label(
                format!("Read only · {}", source.format()),
                SECONDARY,
                t.muted,
            )
            .px(RELATED_GAP)
            .wrap(),
        );
    }
    group
}

fn parameters(
    state: &State,
    t: Theme,
    settings: Settings,
    editing: bool,
    real_if: Option<super::draft::RealIf>,
) -> El {
    let mut config = col().gap(if state.compact() { RELATED_GAP } else { 12. });
    let packed = if editing {
        state.draft.format == IqFormat::Ls4Int8
    } else {
        state
            .displayed_source()
            .is_some_and(|source| source.encoding() == IqFormat::Ls4Int8)
    };
    if packed {
        config = config.child(readout_row("Layout", "LS4 · Int8 I/Q", t).key("ls4-layout"));
    }
    if settings.components() {
        return component_parameters(state, t, settings, editing, config);
    }
    if let Some(profile) = settings.signal.search_profile() {
        let settings = settings.resolved();
        let l5 = settings.l5();
        let lang = state.ui.language;
        let description = if l5 {
            lang.choose(
                "Q5 tracks the pilot over NH20. I5 carries CNAV on NH10. The receiver uses fixed 20 ms tracking steps and 6 s messages.",
                "Q5 导频按 NH20 跟踪，I5 数据按 NH10 解调。跟踪步长固定为 20 ms，CNAV 每帧 6 秒。",
            )
        } else {
            lang.choose(
                "CM carries one symbol every 20 ms. CL supplies the 1.5 s pilot code. The receiver tracks in 20 ms steps and decodes 12 s CNAV messages.",
                "CM 每 20 ms 传输一个符号，CL 导频码周期为 1.5 秒。跟踪步长固定为 20 ms，CNAV 每帧 12 秒。",
            )
        };
        config = config
            .px(RELATED_GAP)
            .pt(RELATED_GAP)
            .gap(RELATED_GAP)
            .child(label(settings.signal.title(), TITLE, t.ink).key(if l5 {
                "l5-configuration"
            } else {
                "l2c-configuration"
            }))
            .children((editing && !l5).then(|| l2c_mode(state, t)));
        let mut closed = false;
        for field in Field::CNAV {
            // The explicit L5 policy stays visible even with acquisition collapsed.
            if l5 && matches!(field, Field::CodeGain) {
                config = config.child(l5_health(state, t, settings.l5_health_policy, editing));
            }
            let section = match field {
                Field::Duration => Some((0, "input", lang.choose("Input", "输入"))),
                Field::Prn => Some((1, "acquisition", lang.choose("Acquisition", "捕获"))),
                Field::CodeGain => Some((2, "tracking", lang.choose("Tracking", "跟踪"))),
                Field::RangeCn0 => Some((3, "pvt", lang.choose("Ranging and PVT", "测距与定位"))),
                _ => None,
            };
            if let Some((index, key, name)) = section {
                closed = state.panels.sections_closed[index];
                let toggle = sidebar::heading(t, format!("config-section-{key}"), name, closed);
                config = config.child(activate_button(toggle, move |s, _| {
                    s.panels.sections_closed[index] = !closed
                }));
            }
            if closed {
                continue;
            }
            if field == Field::Rate && editing && !packed && !state.draft.has_metadata() {
                config = encoding_controls(config, state.draft.format, t);
            }
            let (key, _, unit) = field.info();
            let title = field.title(settings.signal);
            let fixed = matches!(
                (field, l5),
                (Field::Confirmation, true) | (Field::LossPeriods, false)
            ) || editing
                && state.draft.has_metadata()
                && matches!(field, Field::Rate | Field::If);
            let item = if editing && !fixed {
                let grid = |step, max| {
                    format!(
                        "{step}–{max} {unit} · {} {step} {unit}",
                        lang.choose("step", "步长")
                    )
                };
                let range =
                    |r: std::ops::RangeInclusive<f64>| format!("{}–{} {unit}", r.start(), r.end());
                let hint = match field {
                    Field::Rate => if l5 {
                        "22000–80000 kSps"
                    } else {
                        "2500–32000 kSps"
                    }
                    .into(),
                    Field::If => {
                        if state.draft.format.is_real() {
                            lang.choose(
                                "Signed IF · Keep the image outside the signal band",
                                "有符号中频 · 镜像须位于信号带外",
                            )
                            .into()
                        } else {
                            lang.choose("Carrier minus recording centre", "载频减去录制中心频率")
                                .into()
                        }
                    }
                    Field::Duration => lang
                        .choose("0 uses the entire recording", "0 表示处理整段录制")
                        .into(),
                    Field::Prn => lang
                        .choose(
                            "0–32 · A single PRN cannot give a fix",
                            "0–32 · 单星无法定位",
                        )
                        .into(),
                    Field::Integration => if l5 { "4–20 ms" } else { "20 / 40 / 60 ms" }.into(),
                    Field::DopplerMax => grid(
                        state.draft.inputs[Field::DopplerStep as usize]
                            .text
                            .trim()
                            .parse::<u32>()
                            .ok()
                            .filter(|v| *v > 0)
                            .unwrap_or(profile.doppler_step_hz),
                        SearchProfile::MAX_HZ,
                    ),
                    Field::DopplerStep => if l5 {
                        "125 / 250 / 500 Hz"
                    } else {
                        "5 / 10 / 25 Hz"
                    }
                    .into(),
                    Field::Cold | Field::Reacq => {
                        grid(profile.rescan_step_ms, SearchProfile::MAX_RESCAN_MS)
                    }
                    Field::Batch => lang.choose("1–32 · Round robin", "1–32 · 轮换搜索").into(),
                    Field::Cn0 => lang
                        .choose("1–100 · 20 ms per sample", "1–100 · 每个样本 20 ms")
                        .into(),
                    Field::MinCn0 => "0–60 dB-Hz".into(),
                    Field::Coherence => if l5 { "0.3–1" } else { "0.6–1" }.into(),
                    Field::Confirmation => lang
                        .choose("3–7 consecutive CM symbols", "连续 3–7 个 CM 符号")
                        .into(),
                    Field::LossPeriods => lang
                        .choose("1–3 consecutive failures", "连续 1–3 个不合格周期")
                        .into(),
                    Field::Pvt => grid(20, gnss_core::receiver::CnavConfig::MAX_OUTPUT_MS),
                    Field::CodeGain => "0.01–0.35".into(),
                    Field::CarrierGain => format!(
                        "0.1–0.8 · {}",
                        if l5 {
                            lang.choose("frequency correction", "频率修正")
                        } else {
                            lang.choose("phase correction", "相位修正")
                        }
                    ),
                    Field::TapRadius => format!(
                        "1–{} · {}",
                        if l5 { 2 } else { 4 },
                        lang.choose("samples on each side", "准时点两侧各自的采样数")
                    ),
                    Field::Alpha => lang
                        .choose("0.01–1 · 1 disables smoothing", "0.01–1 · 1 关闭平滑")
                        .into(),
                    Field::Threshold => format!(
                        "{}–{} ×",
                        profile.defaults.min_peak_ratio,
                        SearchProfile::MAX_RATIO
                    ),
                    Field::TrackingPower => format!(
                        "{} · {}",
                        range(CnavQuality::TRACKING_POWER),
                        lang.choose("20 ms power / energy", "20 ms 相关功率 / 输入能量")
                    ),
                    Field::RangeCn0 => format!(
                        "{} · {}",
                        range(CnavQuality::RANGE_CN0),
                        lang.choose("minimum for a range", "伪距准入下限")
                    ),
                    Field::FixSatellites => format!(
                        "{}–{} · {}",
                        CnavQuality::FIX_SATELLITES.start(),
                        CnavQuality::FIX_SATELLITES.end(),
                        lang.choose("after exclusions", "剔除异常值后的卫星数")
                    ),
                    Field::VelocityResidual => format!(
                        "{} · {}",
                        range(CnavQuality::VELOCITY_RESIDUAL),
                        lang.choose("limit per satellite", "单星上限，仅约束速度解")
                    ),
                    _ => unreachable!(),
                };
                col().gap(ROW_GAP).child(input(state, field, t)).child(
                    literal(hint, SECONDARY, t.muted)
                        .key(format!("range-{key}"))
                        .wrap(),
                )
            } else {
                readout_row(title, field.with_unit(settings), t).key(format!("snapshot-{key}"))
            };
            config = config.child(item);
            if field == Field::TrackingPower {
                let grid = if editing {
                    state.draft.cnav_switches[usize::from(l5)].profile_grid
                } else {
                    settings.profile_grid
                };
                config = config.child(profile_controls(state, t, grid, editing, settings.signal));
            }
            let group = match field {
                Field::TrackingPower => 2,
                Field::Pvt => 3,
                _ => 0,
            };
            for &option in switches(group) {
                if option.0 != "integer-ms" {
                    config = config.child(switch_row(state, t, settings, editing, option));
                }
            }
            if l5 && matches!(field, Field::Reacq) {
                config = config
                    .child(
                        literal(
                            lang.choose(
                                "With no lock, blind scans run every second. Other PRNs remain interference references.",
                                "无锁定时每秒盲搜。单星模式仍使用其他 PRN 检查干扰。",
                            ),
                            SECONDARY,
                            t.muted,
                        )
                        .wrap(),
                    );
            }
        }
        let closed = state.panels.sections_closed[5];
        let toggle = sidebar::heading(
            t,
            "config-section-execution",
            lang.choose("Execution", "执行"),
            closed,
        );
        config = config.child(activate_button(toggle, move |s, _| {
            s.panels.sections_closed[5] = !closed
        }));
        if !closed {
            for &option in switches(5) {
                config = config.child(switch_row(state, t, settings, editing, option));
            }
        }
        return config
            .child(
                literal(
                    lang.choose("Receiver timing", "接收机时序"),
                    ROW_LABEL,
                    t.ink,
                )
                .pt(RELATED_GAP * 2.),
            )
            .child(readout_row(
                lang.choose("Tracking grid", "跟踪采样率"),
                if l5 { "30.69 Msps" } else { "10.23 Msps" },
                t,
            ))
            .child(readout_row(
                lang.choose("Tracking", "跟踪"),
                if l5 { "Q5 / I5" } else { "CM / CL" },
                t,
            ))
            .child(readout_row(
                lang.choose("Ephemeris", "星历"),
                lang.choose("CNAV only", "仅 CNAV"),
                t,
            ))
            .child(literal(description, UI_BODY, t.muted).key("cnav-timing").wrap())
            .child(literal(lang.choose(
                "Gains are the fractions of each correction applied every 20 ms. A tap radius of 1 gives two samples between early and late.",
                "增益表示每 20 ms 采用的误差修正比例。半间距为 1 时，早迟两个相关器相距 2 个采样点。"
            ), SECONDARY, t.muted).key("cnav-loops").wrap());
    }
    if settings.cm() {
        let lang = state.ui.language;
        config = config
            .px(RELATED_GAP)
            .pt(RELATED_GAP)
            .gap(RELATED_GAP)
            .child(
                label(
                    if editing {
                        Signal::L2c.title()
                    } else {
                        Signal::Cm.title()
                    },
                    TITLE,
                    t.ink,
                )
                .key("cm-configuration"),
            )
            .children(editing.then(|| l2c_mode(state, t)))
            .child(if editing {
                input(state, Field::Prn, t)
            } else {
                readout_row("PRN", format!("G{:02}", settings.prn), t).key("snapshot-prn")
            })
            .child(readout_row(
                "I/Q",
                lang.choose("Signed Int8", "有符号 Int8"),
                t,
            ))
            .child(readout_row("Sampling", "10.23 Msps", t))
            .child(readout_row("IF offset", "0 Hz", t))
            .child(super::cm_view::limits(state, t).key("cm-configuration-limits"));
        if let Some(cm) = state.display_run().and_then(|run| run.cm.as_deref()) {
            config = config.child(super::cm_view::summary(state, cm, t));
        }
        return config;
    }
    let settings = if editing {
        state.draft.options
    } else {
        settings
    };
    let groups = Field::GROUPS
        .into_iter()
        .chain([("RINEX fallback", &[][..]), ("Processing options", &[][..])]);
    for (index, (name, fields)) in groups.enumerate() {
        let closed = state.panels.sections_closed[index];
        let key = [
            "input",
            "acquisition",
            "tracking",
            "pvt",
            "rinex",
            "processing",
        ][index];
        let toggle = sidebar::heading(t, format!("config-section-{key}"), &i18n::tr(name), closed);
        let section = col()
            .gap(ROW_GAP)
            .child(activate_button(toggle, move |s, _| {
                s.panels.sections_closed[index] = !closed;
            }));
        if closed {
            config = config.child(section);
            continue;
        }
        let mut content = col()
            .px(RELATED_GAP)
            .gap(if editing { ITEM_GAP } else { 7. });
        if index == 0 && editing && !packed {
            content = encoding_controls(content, state.draft.format, t);
        }
        for &field in fields {
            let (key, title, unit) = field.info();
            let item = if editing {
                input(state, field, t)
            } else {
                let value = if matches!(field, Field::Prn) && settings.prn == 0 {
                    "All".into()
                } else {
                    settings.value(field)
                };
                readout_row(title, format!("{value} {unit}").trim(), t)
                    .key(format!("snapshot-{key}"))
            };
            content = content.child(item);
            if matches!(field, Field::If)
                && let Some(advice) = real_if
            {
                content = content.child(advice.hint(t));
            }
        }
        if index == 2 {
            content = content.child(profile_controls(
                state,
                t,
                settings.profile_grid,
                editing,
                settings.signal,
            ));
        }
        if index == 3
            && let Some([lat, lon, alt]) = settings.initial_position_lla_deg_m
        {
            content = content.child(
                label(
                    format!("Seed {lat:.5}°, {lon:.5}° · {alt:.0} m"),
                    MONO,
                    t.muted,
                )
                .wrap(),
            );
        }
        for &option in switches(index) {
            content = content.child(switch_row(state, t, settings, editing, option));
        }
        if index == 4 {
            content = content.child(
                label(
                    if settings.use_rinex_nav_environment {
                        "ENV · GNSSCOPE_RINEX_NAV"
                    } else if settings.auto_discover_colocated_nav {
                        "Search beside recording"
                    } else {
                        "Broadcast NAV only"
                    },
                    UI_DETAIL,
                    t.muted,
                )
                .wrap(),
            );
        }
        config = config.child(section.child(content));
    }
    config
}

fn encoding_controls(mut content: El, current: IqFormat, t: Theme) -> El {
    for (title, choices) in [
        (
            "Layout",
            [
                (current.with_real(false), "layout-iq", "I/Q"),
                (current.with_real(true), "layout-real", "I only"),
            ],
        ),
        (
            "Encoding",
            [
                (
                    IqFormat::Int8.with_real(current.is_real()),
                    "format-int8",
                    "Int8",
                ),
                (
                    IqFormat::Int16.with_real(current.is_real()),
                    "format-int16",
                    "Int16 LE",
                ),
            ],
        ),
    ] {
        let mut buttons = segment_bar(t).role("radiogroup").label(i18n::tr(title));
        for (format, key, name) in choices {
            let selected = current == format;
            let mut choice = radio(t, title, key, name, selected);
            if key == "layout-real" && !selected {
                choice = choice
                    .help(crate::i18n::tr(super::draft::REAL_IF_HELP))
                    .help_delay(super::HELP_DELAY);
            }
            buttons = buttons.child(activate_button(choice, move |s, _| {
                if matches!(s.selection, Selection::Draft) {
                    s.draft.set_format(format);
                    s.draft_error = None;
                }
            }));
        }
        content = content.child(
            row()
                .center_y()
                .flex_wrap()
                .gap(ITEM_GAP)
                .child(label(title, UI_BODY, t.muted).grow(1.0))
                .child(buttons),
        );
    }
    content
}

type Switch = (&'static str, &'static str, fn(&mut Settings) -> &mut bool);
fn switch_row(
    state: &State,
    t: Theme,
    mut settings: Settings,
    editing: bool,
    (key, title, access): Switch,
) -> El {
    if editing && settings.cnav() {
        settings = state.draft.cnav_switches[usize::from(settings.l5())];
    }
    let enabled = *access(&mut settings);
    if !editing {
        return readout_row(title, if enabled { "On" } else { "Off" }, t)
            .key(format!("snapshot-{key}"));
    }
    let toggle = sidebar::navigation(row(), t, false)
        .key(format!("config-{key}"))
        .role("switch")
        .label(crate::i18n::tr(title))
        .checked(enabled)
        .center_y()
        .justify_between()
        .gap(RELATED_GAP)
        .min_h(CONTROL_SIZE)
        .child(label(title, ROW_LABEL, t.muted).grow(1.).min_w(0.).wrap())
        .child(super::switch_indicator(t, key, enabled));
    activate_button(toggle, move |s, _| {
        if matches!(s.selection, Selection::Draft) {
            let draft = &mut s.draft;
            let flag = if draft.options.cnav() {
                access(&mut draft.cnav_switches[usize::from(draft.options.l5())])
            } else {
                access(&mut draft.options)
            };
            *flag = !*flag;
            s.draft_error = None;
        }
    })
}
fn switches(section: usize) -> &'static [Switch] {
    match section {
        2 => &[("carrier-aiding", "Carrier aiding", |s| {
            &mut s.carrier_aiding
        })],
        3 => &[
            ("hatch", "Hatch smoothing", |s| {
                &mut s.enable_carrier_smoothing
            }),
            ("kalman", "Kalman filter", |s| &mut s.enable_kalman),
            ("integer-ms", "Integer ms resolution", |s| {
                &mut s.enable_integer_ms_ambiguity_resolution
            }),
            ("raim", "RAIM exclusion", |s| &mut s.enable_raim),
            ("average-doppler", "Average Doppler", |s| {
                &mut s.average_doppler_over_pvt_epoch
            }),
        ],
        4 => &[
            ("rinex-adjacent", "Adjacent RINEX", |s| {
                &mut s.auto_discover_colocated_nav
            }),
            ("rinex-env", "Environment path", |s| {
                &mut s.use_rinex_nav_environment
            }),
        ],
        5 => &[
            ("parallel-acquisition", "Parallel acquisition", |s| {
                &mut s.parallel_acquisition
            }),
            ("parallel-tracking", "Parallel tracking", |s| {
                &mut s.parallel_tracking
            }),
        ],
        _ => &[],
    }
}

fn draft_header(state: &State, t: Theme, draft_visible: bool) -> El {
    let source = state
        .draft_path
        .as_deref()
        .map(|p| {
            p.file_name()
                .unwrap_or(p.as_os_str())
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_else(|| crate::i18n::tr("No recording selected"));
    let mut header = col()
        .gap(ITEM_GAP)
        .child(
            row()
                .h(32.)
                .pl(RELATED_GAP)
                .center_y()
                .gap(ITEM_GAP)
                .child(label("Configuration", DOCK_TITLE, t.ink).grow(1.))
                .child(label("Draft", SECONDARY, t.amber).key("config-mode"))
                .children((!draft_visible || state.draft_path.is_some()).then(|| {
                    activate_button(
                        icon_button(
                            t,
                            "open-iq",
                            "Choose recording…",
                            Icon::Folder,
                            false,
                            false,
                        )
                        .help_keys([command_key('O')]),
                        State::open_file,
                    )
                }))
                .child(activate_button(
                    icon_button(
                        t,
                        "preset-recording",
                        "Reset recording",
                        Icon::Reset,
                        false,
                        false,
                    ),
                    |s, tx| {
                        s.draft = Draft::default();
                        if let Some(path) = &s.draft_path {
                            s.draft.select_file(path);
                        }
                        s.draft_error = None;
                        tx.scroll_to_instant("draft-scroll", 0., 0.);
                    },
                )),
        )
        .child(
            literal(
                &source,
                ROW_LABEL,
                if state.draft_path.is_some() {
                    t.ink
                } else {
                    t.quiet
                },
            )
            .key("draft-source")
            .px(RELATED_GAP)
            .truncate_middle()
            .help_when_truncated(source),
        );
    if state.draft.has_metadata() {
        header =
            header.child(label(state.draft.recording_label(), SECONDARY, t.quiet).px(RELATED_GAP));
    }
    header
}

impl ProfileGrid {
    pub(super) fn detail(self, signal: Signal, l: crate::preferences::Language) -> String {
        if self.off() {
            return l.choose("E / P / L only", "仅 E / P / L").into();
        }
        if signal == Signal::L5 {
            let radius = if self == Self::Wide { 2 } else { 1 };
            return format!("Q5 · {} · ±{radius} / ⅓ chip · 1 ms", radius * 6 + 1);
        }
        let (component, ms) = if signal == Signal::L2c {
            ("CM · ", 20)
        } else {
            ("", 1)
        };
        format!(
            "{component}{} · ±{:.1} / {:.2} chip · {ms} ms",
            self.delays().len(),
            self.radius(),
            self.step()
        )
    }
}

fn profile_controls(
    state: &State,
    t: Theme,
    grid: ProfileGrid,
    editing: bool,
    signal: Signal,
) -> El {
    use ProfileGrid::*;
    let l = state.ui.language;
    let title = l.choose("Correlation profile", "相关峰采样");
    let fifth = signal == Signal::L5;
    let detail = grid.detail(signal, l);
    if !editing {
        return col()
            .key("snapshot-profile")
            .gap(ITEM_GAP)
            .child(literal(title, UI_BODY, t.muted).key("snapshot-profile-title"))
            .child(
                literal(detail, SECONDARY, t.ink)
                    .key("snapshot-profile-value")
                    .wrap(),
            );
    }
    let mut body = col().gap(ITEM_GAP).child(literal(title, UI_BODY, t.ink));
    for (group, heading, items) in [
        (
            "profile-range",
            l.choose("Range (chip)", "范围 (chip)"),
            vec![
                ("profile-off", l.choose("Off", "关闭"), Off),
                (
                    "profile-one",
                    "±1",
                    if grid.step() < 0.1 { Fine } else { Standard },
                ),
                (
                    "profile-wide",
                    if fifth { "±2" } else { "±1.5" },
                    if grid.step() < 0.1 { WideFine } else { Wide },
                ),
            ],
        ),
        (
            "profile-step",
            l.choose("Step (chip)", "间隔 (chip)"),
            vec![
                (
                    "profile-standard",
                    "0.10",
                    if grid.radius() == 1. { Standard } else { Wide },
                ),
                (
                    "profile-fine",
                    "0.05",
                    if grid.radius() == 1. { Fine } else { WideFine },
                ),
            ],
        ),
    ] {
        let mut choices = segment_bar(t).role("radiogroup").label(heading);
        for (key, name, value) in items {
            choices = choices.child(activate_button(
                radio(t, group, key, name, grid == value),
                move |s, _| {
                    if matches!(s.selection, Selection::Draft) {
                        if signal.search_profile().is_some() {
                            s.draft.cnav_switches[usize::from(fifth)].profile_grid = value;
                        } else {
                            s.draft.options.profile_grid = value;
                        }
                    }
                },
            ));
        }
        body = body.child(
            row()
                .center_y()
                .flex_wrap()
                .gap(ITEM_GAP)
                .child(literal(heading, SECONDARY, t.muted).grow(1.))
                .child(choices),
        );
        if grid.off() || fifth {
            break;
        }
    }
    body.child(
        literal(detail, SECONDARY, t.muted)
            .wrap()
            .key("profile-description"),
    )
}

fn radio(t: Theme, group: &str, key: &str, title: &str, selected: bool) -> El {
    text_segment(t, group, key, &i18n::tr(title), selected).role("radio")
}

fn component_parameters(
    state: &State,
    t: Theme,
    settings: Settings,
    editing: bool,
    mut content: El,
) -> El {
    let l = state.ui.language;
    let bds = settings.bds();
    let mode = if bds {
        l.choose(
            "D1 · NH20, 20 ms symbols. D2 · 2 ms symbols. Time in BDT.",
            "D1 叠加 NH20，符号长 20 ms。D2 符号长 2 ms。使用北斗时 BDT。",
        )
    } else {
        l.choose(
            "L1CD carries CNAV-2. L1CP uses L1CO. Each satellite contributes at most one range.",
            "L1CD 承载 CNAV-2，L1CP 使用 L1CO 覆盖码。每颗卫星最多提供一条伪距。",
        )
    };
    content = content
        .child(literal(settings.signal.title(), TITLE, t.ink).key("component-signal"))
        .child(literal(mode, UI_DETAIL, t.muted).wrap())
        .child(readout_row(
            "I/Q",
            l.choose("Signed Int8", "有符号 Int8"),
            t,
        ));
    for f in Field::COMPONENT {
        let (key, _, _) = f.info();
        let hint = match f {
            Field::Rate => "4092–40000 kSps",
            Field::Duration => l.choose("0 processes the full recording", "0 表示整段录制"),
            Field::Prn if bds => l.choose(
                "C01–C63 · 0 or a list such as 1,6,11",
                "C01–C63 · 输入 0 或列表，如 1,6,11",
            ),
            Field::Prn => l.choose(
                "G01–G32 · 0 or a list such as 3,28",
                "G01–G32 · 输入 0 或列表，如 3,28",
            ),
            Field::DopplerMax if bds => "500–10000 Hz · Δ 500 Hz",
            Field::DopplerMax => "50–10000 Hz · Δ 50 Hz",
            Field::Threshold => "8–100 ×",
            Field::Reacq if bds => "3–60000 ms",
            Field::Reacq => "30–60000 ms",
            _ => "",
        };
        content = if editing {
            content.child(
                col()
                    .gap(ROW_GAP)
                    .child(input(state, f, t))
                    .children((!hint.is_empty()).then(|| literal(hint, SECONDARY, t.muted).wrap())),
            )
        } else if f == Field::Duration && settings.duration_ms == 0 {
            content.child(
                readout_row(
                    f.title(settings.signal),
                    l.choose("Full recording", "整段录制"),
                    t,
                )
                .key("snapshot-duration"),
            )
        } else if f == Field::Prn {
            content.child(
                literal(
                    settings
                        .prns()
                        .into_iter()
                        .map(|p| settings.satellite(p))
                        .collect::<Vec<_>>()
                        .join("  "),
                    MONO,
                    t.ink,
                )
                .wrap()
                .key("snapshot-prn"),
            )
        } else {
            content.child(
                readout_row(f.title(settings.signal), f.with_unit(settings), t)
                    .key(format!("snapshot-{key}")),
            )
        };
    }
    let index = usize::from(bds);
    let title = l.choose("Parallel channels", "通道并行处理");
    let control = if editing {
        let on = state.draft.component_parallel[index];
        activate_button(
            sidebar::navigation(row(), t, false)
                .key("config-component-parallel")
                .role("switch")
                .label(title)
                .checked(on)
                .center_y()
                .justify_between()
                .min_h(CONTROL_SIZE)
                .child(literal(title, ROW_LABEL, t.muted))
                .child(super::switch_indicator(t, "component-parallel", on)),
            move |s, _| {
                s.draft.component_parallel[index] = !on;
            },
        )
    } else {
        readout_row(
            title,
            if settings.parallel_tracking {
                "On"
            } else {
                "Off"
            },
            t,
        )
        .key("snapshot-component-parallel")
    };
    content
        .child(control)
        .child(readout_row(
            "Doppler step",
            if bds { "500 Hz" } else { "50 Hz" },
            t,
        ))
        .child(readout_row(
            l.choose("Code period", "码周期"),
            if bds { "1 ms" } else { "10 ms" },
            t,
        ))
        .child(readout_row(
            l.choose("Output interval", "输出间隔"),
            "200 ms",
            t,
        ))
        .child(
            literal(
                l.choose(
                    "Broadcast ephemeris only. A lock does not guarantee valid navigation data.",
                    "仅使用本段广播星历。锁定后仍需验证导航电文。",
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
}

fn signal_selector(state: &State, t: Theme) -> Option<El> {
    let choices = [
        (Signal::L1, "signal-l1ca", "L1 C/A"),
        (Signal::L1c, "signal-l1c", "L1C"),
        (Signal::L2c, "signal-l2c", "L2C"),
        (Signal::L5, "signal-l5", "L5"),
        (Signal::B1i, "signal-b1i", "B1I"),
    ];
    let mut allowed = choices
        .into_iter()
        .filter(|(signal, _, _)| state.draft.allows_signal(*signal))
        .peekable();
    allowed.peek()?;
    let mut signals = segment_bar(t)
        .flex_wrap()
        .key("signal-selector")
        .role("radiogroup")
        .label(i18n::tr("Signal"));
    for (signal, key, name) in allowed {
        let selected = signal == state.draft.options.signal
            || (signal == Signal::L2c && state.draft.options.cm());
        let mut choice = radio(t, "signal-selector", key, name, selected).label(signal.title());
        if !selected || signal == Signal::L1 {
            choice = choice.help(signal.title()).help_delay(super::HELP_DELAY);
        }
        signals = signals.child(activate_button(choice, move |s, _| {
            if !selected {
                s.draft.select_signal(signal);
                s.draft_error = None;
            }
        }));
    }
    Some(signals)
}

impl L5Policy {
    pub(super) fn title(self, l: crate::preferences::Language) -> &'static str {
        match self {
            Self::Strict => l.choose("Strict", "严格"),
            Self::Research => l.choose("Research", "研究"),
            Self::L1Reference => l.choose("L1 reference", "L1 参考"),
        }
    }

    pub(super) fn description(self, l: crate::preferences::Language) -> &'static str {
        match self {
            Self::Strict => l.choose(
                "Strict · Requires healthy L5 (MT10 bit 54).",
                "严格模式 · 要求 MT10 第 54 位指示 L5 健康。",
            ),
            Self::Research => l.choose(
                "Research only · Allows unhealthy L5 after MT10 is decoded.",
                "研究模式 · 仅供研究。解出 MT10 后允许使用标为不健康的 L5。",
            ),
            Self::L1Reference => l.choose(
                "L1 reference · Research only. Allows unhealthy L5 if the same MT10 reports healthy L1 (bit 52).",
                "L1 参考模式 · 仅供研究。同一条 MT10 的第 52 位指示 L1 健康时，允许使用标为不健康的 L5。",
            ),
        }
    }
}

fn l5_health(state: &State, t: Theme, current: L5Policy, editing: bool) -> El {
    let l = state.ui.language;
    let title = l.choose("L5 health policy", "L5 健康检查策略");
    let mut section = col().gap(ROW_GAP).pt(ITEM_GAP);
    if editing {
        let mut choices = segment_bar(t)
            .key("l5-policy")
            .role("radiogroup")
            .label(title)
            .flex_wrap();
        for (policy, key) in [
            (L5Policy::Strict, "l5-policy-strict"),
            (L5Policy::Research, "l5-policy-research"),
            (L5Policy::L1Reference, "l5-policy-l1-reference"),
        ] {
            let choice = radio(t, "l5-policy", key, policy.title(l), policy == current)
                .description(policy.description(l))
                .help(policy.description(l))
                .help_delay(super::HELP_DELAY);
            choices = choices.child(activate_button(choice, move |s, _| {
                s.draft.options.l5_health_policy = policy;
                s.draft_error = None;
            }));
        }
        section = section
            .child(literal(title, ROW_LABEL, t.ink))
            .child(choices);
    } else {
        section = section.child(readout_row(title, current.title(l), t).key("snapshot-l5-policy"));
    }
    section.child(
        literal(
            current.description(l),
            SECONDARY,
            if current.strict() { t.muted } else { t.amber },
        )
        .key("l5-policy-description")
        .role("status")
        .wrap(),
    )
}

fn l2c_mode(state: &State, t: Theme) -> El {
    let l = state.ui.language;
    let mut modes = segment_bar(t)
        .key("l2c-mode")
        .role("radiogroup")
        .label(l.choose("L2C mode", "L2C 模式"))
        .flex_wrap();
    for (signal, key, name) in [
        (
            Signal::L2c,
            "l2c-positioning",
            l.choose("Positioning", "多星定位"),
        ),
        (
            Signal::Cm,
            "l2c-cm-diagnostic",
            l.choose("CM diagnostic", "CM 单星诊断"),
        ),
    ] {
        modes = modes.child(activate_button(
            radio(
                t,
                "l2c-mode",
                key,
                name,
                state.draft.options.signal == signal,
            ),
            move |s, _| {
                s.draft.select_signal(signal);
                s.draft_error = None;
            },
        ));
    }
    col().gap(ROW_GAP).child(modes).child(
        literal(
            l.choose(
                "L2C uses CM for data and CL for the pilot.",
                "L2C 的 CM 分量承载导航数据，CL 是导频。",
            ),
            SECONDARY,
            t.muted,
        )
        .key("l2c-components")
        .wrap(),
    )
}

fn draft_footer(state: &State, t: Theme, validation_error: Option<String>) -> El {
    let disabled = state.draft_path.is_none() || validation_error.is_some();
    let mut footer = col()
        .key("draft-footer")
        .padding(RELATED_GAP)
        .gap(RELATED_GAP);
    if state.draft.options.signal == Signal::L1 {
        footer = footer.child(examples(t));
    }
    if state.draft.options.l5() && !state.draft.options.l5_health_policy.strict() {
        footer = footer.child(
            literal(
                state.ui.language.choose(
                    "Research only · L5 health override",
                    "仅供研究 · 已放宽 L5 健康检查",
                ),
                SECONDARY,
                t.amber,
            )
            .key("l5-research-warning")
            .role("status")
            .wrap(),
        );
    }
    if let Some(error) = validation_error.or_else(|| state.draft_error.clone()) {
        footer = footer.child(
            label(error, SECONDARY, t.danger)
                .px(RELATED_GAP)
                .key("draft-error")
                .role("status")
                .wrap(),
        );
    }
    let title = if state.busy() {
        "Add to queue"
    } else {
        "Start analysis"
    };
    let start = button(t, "start-analysis", title, true, disabled).h(32.);
    footer.child(if disabled {
        start
    } else {
        activate_button(start, |s, _| s.start_file())
    })
}

fn examples(t: Theme) -> El {
    let mut list = row()
        .key("example-actions")
        .flex_wrap()
        .center_y()
        .gap(ROW_GAP);
    for (key, title, help, source) in [
        (
            "reference-iq",
            "PRN 1 demo",
            "Run example · 40 ms",
            Source::Reference,
        ),
        (
            "synthetic-iq",
            "Zero IQ",
            "Run zero IQ · 40 ms",
            Source::Zero,
        ),
        (
            "demo-observations",
            "PVT demo",
            "Satellite & PVT demo",
            Source::Demo,
        ),
    ] {
        let example = button(t, key, title, false, false)
            .label(i18n::tr(help))
            .help(i18n::tr(help))
            .help_delay(super::HELP_DELAY);
        list = list.child(activate_button(example, move |s, _| match source {
            Source::Demo if matches!(s.selection, Selection::Draft) => s.start_demo(),
            Source::Demo => s.start(Source::Demo, crate::demo::settings()),
            _ => s.start(source.clone(), Settings::default()),
        }));
    }
    list
}

fn input(state: &State, field: Field, t: Theme) -> El {
    let (key, _, unit) = field.info();
    let title = match field {
        Field::Prn if !state.draft.options.cm() && !state.draft.options.components() => {
            "PRN (0 = all)"
        }
        _ => field.title(state.draft.options.signal),
    };
    let index = field as usize;
    let cnav = state.draft.options.cnav();
    let width = if state.draft.options.components() && field == Field::Prn {
        110.
    } else if cnav {
        64.
    } else {
        76.
    };
    let editor = super::value_input(t, &state.draft.inputs[index])
        .key(format!("config-{key}"))
        .label(if unit.is_empty() {
            crate::i18n::tr(title)
        } else {
            format!("{} ({unit})", crate::i18n::tr(title))
        })
        .align(Align::End)
        .w(width)
        .min_w(width)
        .on_edit(move |s: &mut State| &mut s.draft.inputs[index])
        .on_input_change(move |s: &mut State, _| {
            s.draft.mark_manual(field);
            s.draft_error = None;
        });
    row()
        .key(format!("config-row-{key}"))
        .center_y()
        .justify_between()
        .gap(if cnav { ITEM_GAP } else { RELATED_GAP })
        .child(label(title, ROW_LABEL, t.muted).grow(1.).min_w(0.).wrap())
        .child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(editor)
                .child(label(unit, SECONDARY, t.quiet).w(if cnav { 38. } else { 30. })),
        )
}

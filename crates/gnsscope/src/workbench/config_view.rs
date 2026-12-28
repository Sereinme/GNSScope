use super::sidebar::{self, DOCK_TITLE, ROW_GAP, ROW_LABEL, SECONDARY};
use super::{
    CONTROL_SIZE, ITEM_GAP, Icon, MONO, RELATED_GAP, TITLE, Theme, UI_BODY, UI_DETAIL,
    activate_button, activate_choice, button, icon_button, label, literal, readout_row,
    scroll_pane, segment_bar, text_segment,
};
use crate::config::{Field, L5Policy, ProfileGrid, Settings, Signal};
use crate::receiver::Source;
use crate::{Outcome, Selection, State, i18n};
use gnss_core::{acquisition::SearchProfile, io::IqFormat, receiver::CnavQuality};
use rune::{Align, El, col, row};

mod hints;
mod inspector;
mod policy;
mod week;

pub(super) fn view(state: &State, t: Theme, draft_visible: bool, dock_width: f32) -> El {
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
        let validation = state.recording_details().map(|(settings, _)| settings);
        if state.draft.format.is_real() {
            real_if = validation.as_ref().ok().map(super::draft::RealIf::check);
        }
        header = header.child(draft_header(state, t, draft_visible));
        if state.waiting_for_recording() {
            return col()
                .transition(rune::Transition::none())
                .min_h(0.)
                .grow(1.)
                .child(header)
                .child(content.grow(1.))
                .child(draft_footer(state, t, validation.err()));
        }
        content = content.child(signal_selector(state, t));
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
        // Only parameter labels depend on dock width. The inspector checks
        // how much space the overview has for the same PVT measurements.
        let dock = Theme {
            content_width: dock_width,
            ..t
        };
        (key, parameters(state, dock, settings, editing, real_if))
    };
    col()
        .transition(rune::Transition::none())
        .min_h(0.)
        .grow(1.)
        .child(header)
        .child(scroll_pane(key, content.child(body)))
        .children(footer)
        .children(
            (editing
                && state.panels.config_menu_open
                && (settings.l5() && !state.panels.sections_closed[0]
                    || settings.l1ca() && !state.panels.sections_closed[3]))
                .then(|| policy::menu(state, t)),
        )
        .children(
            if editing && settings.l1ca() && !state.panels.sections_closed[3] {
                state
                    .panels
                    .calendar
                    .map(|date| week::calendar(state, t, date))
            } else {
                None
            },
        )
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

/// The same section indices, headings and insets are used while editing and
/// inspecting a run. Only the fields supported by the receiver vary.
fn parameters(
    state: &State,
    t: Theme,
    settings: Settings,
    editing: bool,
    real_if: Option<super::draft::RealIf>,
) -> El {
    let settings = if editing && settings.l1ca() {
        state.draft.options
    } else {
        settings.resolved()
    };
    let packed = if editing {
        state.draft.format == IqFormat::Ls4Int8
    } else {
        state
            .displayed_source()
            .is_some_and(|s| s.encoding() == IqFormat::Ls4Int8)
    };
    let key = match settings.signal {
        Signal::L1 => "l1ca-configuration",
        Signal::Cm => "cm-configuration",
        Signal::L2c => "l2c-configuration",
        Signal::L5 => "l5-configuration",
        Signal::L1c => "l1c-configuration",
        Signal::B1i => "b1i-configuration",
    };
    let mut config = col()
        .key(key)
        .role("group")
        .label(settings.signal.title())
        .gap(if state.compact() { RELATED_GAP } else { 12. });
    let navigation = if settings.l1ca() {
        ("rinex", "RINEX fallback")
    } else {
        ("navigation", "Navigation")
    };
    let groups = [
        ("input", "Input"),
        ("acquisition", "Acquisition"),
        ("tracking", "Tracking"),
        ("pvt", "PVT"),
        navigation,
        ("processing", "Processing options"),
    ];
    for (index, (key, name)) in groups.into_iter().enumerate() {
        if settings.cm() && index > 1 {
            break;
        }
        let closed = state.panels.sections_closed[index];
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
            .key(format!("config-content-{key}"))
            .px(RELATED_GAP)
            .gap(if editing { ITEM_GAP } else { 7. });
        if index == 0 {
            if packed {
                content =
                    content.child(readout_row("Layout", "LS4 · Int8 I/Q", t).key("ls4-layout"));
            } else if settings.cm() {
                content = content.child(readout_row("Encoding", "Int8 I/Q", t));
            } else if editing && (settings.l1ca() || !state.draft.has_metadata()) {
                content = encoding_controls(content, state.draft.format, t);
            } else if editing {
                content = content.child(readout_row("Encoding", "Int8 I/Q", t));
            }
        }
        for &field in Field::section(settings.signal, index) {
            let fixed = settings.cm() && field != Field::Prn
                || settings.l5() && field == Field::Confirmation
                || settings.l2c() && field == Field::LossPeriods
                || !settings.l1ca()
                    && state.draft.has_metadata()
                    && matches!(field, Field::Rate | Field::If);
            let item = if editing && !fixed {
                input(state, field, t)
            } else if editing && matches!(field, Field::Rate | Field::If) {
                // A different unfinished edit must not replace the metadata
                // readout with the default sample rate or IF for the signal.
                let value = &state.draft.inputs[field as usize].text;
                readout_row(
                    field.title(settings.signal),
                    format!("{value} {}", field.info().2),
                    t,
                )
                .key(format!("snapshot-{}", field.info().0))
            } else {
                snapshot_field(t, settings, field)
            };
            content = content.child(item);
            if field == Field::If
                && settings.l1ca()
                && let Some(advice) = real_if
            {
                content = content.child(advice.hint(t));
            }
        }
        if index == 0 && (settings.l2c() || settings.cm()) {
            content = content.child(l2c_mode(state, t, settings.signal, editing));
        }
        if index == 0 && settings.l5() {
            content = content.child(l5_health(state, t, settings.l5_health_policy, editing));
        }
        if index == 1 && settings.cm() {
            content =
                content.child(super::cm_view::limits(state, t).key("cm-configuration-limits"));
            if let Some(cm) = state.display_run().and_then(|run| run.cm.as_deref()) {
                content = content.child(super::cm_view::summary(state, cm, t));
            }
        }
        if index == 2 {
            let grid = if editing {
                state.draft.switches().profile_grid
            } else {
                settings.profile_grid
            };
            content = content.child(profile_controls(state, t, grid, editing, settings.signal));
        }
        if index == 3 && settings.l1ca() {
            content = content.child(week::controls(state, t, settings, editing));
        }
        if index == 3
            && settings.l1ca()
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
            if settings.l1ca() || index != 4 && option.0 != "integer-ms" {
                content = content.child(switch_row(state, t, settings, editing, option));
            }
        }
        if index == 4 {
            content = navigation_details(content, state, settings, t);
        }
        config = config.child(section.child(content));
    }
    config
}

fn snapshot_field(t: Theme, settings: Settings, field: Field) -> El {
    let key = format!("snapshot-{}", field.info().0);
    let title = field.title(settings.signal);
    if field == Field::Prn && settings.components() && settings.component_prns.is_some() {
        let list = settings
            .prns()
            .into_iter()
            .map(|p| settings.satellite(p))
            .collect::<Vec<_>>()
            .join("  ");
        return col()
            .gap(ROW_GAP)
            .child(label(title, ROW_LABEL, t.muted))
            .child(literal(list, MONO, t.ink).key(key).wrap());
    }
    let value = match field {
        Field::Prn if settings.prn == 0 => i18n::tr("All"),
        Field::Prn if settings.components() || settings.cm() => settings.satellite(settings.prn),
        Field::Duration if settings.duration_ms == 0 => i18n::tr("Full recording"),
        _ => field.with_unit(settings),
    };
    readout_row(title, value, t).key(key)
}

fn navigation_details(mut content: El, state: &State, settings: Settings, t: Theme) -> El {
    let l = state.ui.language;
    if settings.l1ca() {
        return content.child(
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
    let (source, detail) = match settings.signal {
        Signal::B1i => ("D1 / D2 · BDT", l.choose("B1I uses a 1 ms code. D1 symbols span 20 ms with NH20, D2 symbols span 2 ms.", "B1I 主码周期为 1 ms。D1 符号叠加 NH20，长 20 ms。D2 符号长 2 ms。")),
        Signal::L1c => ("CNAV-2 · GPS", l.choose("L1CD carries data and L1CP uses L1CO. Both codes span 10 ms. Each satellite supplies at most one range.", "L1CD 承载数据，L1CP 使用 L1CO。主码周期均为 10 ms，每颗卫星最多提供一条伪距。")),
        Signal::L2c => ("CNAV · GPS", l.choose("CM carries a symbol every 20 ms. The CL pilot spans 1.5 s. CNAV messages span 12 s.", "CM 每 20 ms 传输一个符号，CL 导频码周期为 1.5 秒，CNAV 每帧 12 秒。")),
        Signal::L5 => ("CNAV · GPS", l.choose("Q5 tracks NH20 and I5 carries CNAV on NH10. Tracking advances every 20 ms. Messages span 6 s.", "Q5 按 NH20 跟踪，I5 按 NH10 解调。跟踪步长为 20 ms，CNAV 每帧 6 秒。")),
        _ => unreachable!(),
    };
    if settings.cnav() {
        content = content.child(readout_row(
            l.choose("Tracking grid", "跟踪采样率"),
            if settings.l5() {
                "30.69 Msps"
            } else {
                "10.23 Msps"
            },
            t,
        ));
    }
    content
        .child(readout_row(
            l.choose("Broadcast only", "仅广播星历"),
            source,
            t,
        ))
        .child(
            literal(detail, SECONDARY, t.muted)
                .key("signal-timing")
                .wrap(),
        )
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
            buttons = buttons.child(activate_choice(choice, move |s, _| {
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
    if editing {
        settings = state.draft.switches();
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
            let flag = access(s.draft.switches_mut());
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
                .child(activate_button(
                    icon_button(
                        t,
                        "preset-recording",
                        "Reset parameters",
                        Icon::Reset,
                        false,
                        false,
                    ),
                    |s, tx| {
                        s.reset_recording();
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
    if !state.waiting_for_recording() && state.draft.has_metadata() {
        header =
            header.child(label(state.draft.recording_label(), SECONDARY, t.quiet).px(RELATED_GAP));
    }
    if !draft_visible {
        header = if state.draft_path.is_some() {
            // The INI label can arrive one frame after the controls gain focus.
            header.child(super::draft::file_actions(t).key("draft-file-actions"))
        } else {
            header
                .child(
                    row()
                        .center_y()
                        .gap(RELATED_GAP)
                        .child(super::draft::choose(t, false, true))
                        .child(
                            literal(
                                state
                                    .ui
                                    .language
                                    .choose("or drop a recording here", "或将录制文件拖到这里"),
                                SECONDARY,
                                t.muted,
                            )
                            .wrap()
                            .min_w(0.)
                            .grow(1.),
                        ),
                )
                .children(super::draft::resume(state, t))
        };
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
        let (component, ms) = match signal {
            Signal::L2c => ("CM · ", 20),
            Signal::L1c => ("", 10),
            _ => ("", 1),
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
            choices = choices.child(activate_choice(
                radio(t, group, key, name, grid == value),
                move |s, _| {
                    if matches!(s.selection, Selection::Draft) {
                        s.draft.switches_mut().profile_grid = value;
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

fn signal_selector(state: &State, t: Theme) -> El {
    let choices = [
        (Signal::L1, "signal-l1ca", "L1 C/A"),
        (Signal::L1c, "signal-l1c", "L1C"),
        (Signal::L2c, "signal-l2c", "L2C"),
        (Signal::L5, "signal-l5", "L5"),
        (Signal::B1i, "signal-b1i", "B1I"),
    ];
    let mut allowed = choices
        .into_iter()
        .filter(|(signal, _, _)| state.draft.allows_signal(*signal));
    let Some(first) = allowed.next() else {
        return readout_row("Signal", i18n::tr("Unavailable"), t)
            .px(RELATED_GAP)
            .key("signal-unavailable");
    };
    let Some(second) = allowed.next() else {
        let signal = first.0;
        let matches = state.draft.options.signal == signal
            || (signal == Signal::L2c && state.draft.options.cm());
        let value = signal.title();
        let reason = state.ui.language.choose(
            "Only this signal is available in the band specified by the recording INI.",
            "配套 INI 指定的录制频段仅支持这一种信号。",
        );
        let line = readout_row(
            if matches {
                "Signal"
            } else {
                "Available signal"
            },
            value,
            t,
        )
        .key("signal-readout")
        .help(reason)
        .help_delay(super::HELP_DELAY)
        .description(reason);
        return col()
            .px(RELATED_GAP)
            .gap(ITEM_GAP)
            .child(line)
            .children((!matches).then(|| {
                literal(
                    state.ui.language.choose(
                        "Settings conflict. Reset parameters or change the file.",
                        "配置与录制不符，请重置参数或更换文件。",
                    ),
                    SECONDARY,
                    t.danger,
                )
                .wrap()
                .role("status")
            }));
    };
    // All five abbreviations fit the inspector. Wrapping can put L1C on a
    // second line when fractional font metrics round the two-choice bar down.
    let mut signals = segment_bar(t)
        .key("signal-selector")
        .role("radiogroup")
        .label(i18n::tr("Signal"));
    for (signal, key, name) in [first, second].into_iter().chain(allowed) {
        let selected = signal == state.draft.options.signal
            || (signal == Signal::L2c && state.draft.options.cm());
        let mut choice = radio(t, "signal-selector", key, name, selected)
            .px(4.)
            .label(signal.title());
        if !selected || signal == Signal::L1 {
            choice = choice.help(signal.title()).help_delay(super::HELP_DELAY);
        }
        signals = signals.child(activate_choice(choice, move |s, _| {
            if !selected {
                s.draft.select_signal(signal);
                s.draft_error = None;
            }
        }));
    }
    row()
        .center_y()
        .px(RELATED_GAP)
        .gap(ITEM_GAP)
        .child(label("Signal", UI_BODY, t.muted).grow(1.))
        .child(signals)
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
    let title = policy::title(l);
    let field = if editing {
        row()
            .center_y()
            .gap(ITEM_GAP)
            .child(
                literal(title, UI_BODY, t.muted)
                    .key("l5-policy-label")
                    .grow(1.),
            )
            .child(policy::trigger(state, t))
    } else {
        readout_row(title, current.title(l), t).key("snapshot-l5-policy")
    };
    col().gap(ROW_GAP).child(field).child(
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

fn l2c_mode(state: &State, t: Theme, current: Signal, editing: bool) -> El {
    let l = state.ui.language;
    let title = l.choose("Mode", "模式");
    let positioning = l.choose("Multi-SV", "多星定位");
    let diagnostic = l.choose("CM diagnostic", "CM 单星诊断");
    if !editing {
        return readout_row(
            title,
            if current == Signal::Cm {
                diagnostic
            } else {
                positioning
            },
            t,
        )
        .key("snapshot-l2c-mode");
    }
    let mut modes = segment_bar(t)
        .key("l2c-mode")
        .role("radiogroup")
        .label(l.choose("L2C mode", "L2C 模式"));
    for (signal, key, name) in [
        (Signal::L2c, "l2c-positioning", positioning),
        (Signal::Cm, "l2c-cm-diagnostic", diagnostic),
    ] {
        modes = modes.child(activate_choice(
            radio(t, "l2c-mode", key, name, current == signal),
            move |s, _| {
                s.draft.select_signal(signal);
                s.draft_error = None;
            },
        ));
    }
    row().center_y().gap(ITEM_GAP)
        .child(literal(title, UI_BODY, t.muted).key("l2c-mode-label").grow(1.))
        .child(modes.help(l.choose(
            "Multi-satellite positioning or single-satellite CM diagnostics. CM carries data and CL is the pilot.",
            "多星定位或 CM 单星诊断。CM 承载导航数据，CL 是导频。",
        )))
}

fn draft_footer(state: &State, t: Theme, validation_error: Option<String>) -> El {
    let disabled = state.draft_path.is_none() || validation_error.is_some();
    let mut footer = col()
        .key("draft-footer")
        .padding(RELATED_GAP)
        .gap(RELATED_GAP);
    if !state.waiting_for_recording() && state.draft.options.signal == Signal::L1 {
        footer = footer.child(examples(t));
    }
    if !state.waiting_for_recording()
        && state.draft.options.l5()
        && !state.draft.options.l5_health_policy.strict()
    {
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
        let ink = if state.inspection.checking() {
            t.muted
        } else {
            t.danger
        };
        footer = footer.child(
            label(error, SECONDARY, ink)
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
            Source::Demo => {
                s.start(Source::Demo, crate::demo::settings());
            }
            _ => {
                s.start(source.clone(), Settings::default());
            }
        }));
    }
    list
}

fn input(state: &State, field: Field, t: Theme) -> El {
    let (key, _, unit) = field.info();
    let title = match field {
        Field::Prn if !state.draft.options.cm() => "PRN (0 = all)",
        _ => field.title(state.draft.options.signal),
    };
    let index = field as usize;
    let width = 76.;
    let mut editor = super::value_input(t, &state.draft.inputs[index])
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
    if let Some(hint) = hints::field(state, field) {
        editor = editor
            .description(&hint)
            .help(hint)
            .help_delay(super::HELP_DELAY);
    }
    let caption = if field == Field::Week {
        state.ui.language.choose("GPS ref. week", "GPS 参考周")
    } else {
        title
    };
    // At 250 pt the editor and its unit leave 101 pt for the caption. A
    // 13 pt DejaVu Sans “Doppler range ±” needs 109 pt, even without padding.
    let (caption_style, gap) = if t.content_width < 262. {
        (SECONDARY, ROW_GAP)
    } else {
        (ROW_LABEL, ITEM_GAP)
    };
    row()
        .key(format!("config-row-{key}"))
        .center_y()
        .justify_between()
        .gap(gap)
        .child(
            label(caption, caption_style, t.muted)
                .grow(1.)
                .min_w(0.)
                .wrap(),
        )
        .child(
            row()
                .center_y()
                .gap(gap)
                .child(editor)
                .child(label(unit, super::READING_LABEL, t.quiet).w(35.)),
        )
}

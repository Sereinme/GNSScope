use super::{
    CONTROL_RADIUS, ITEM_GAP, Icon, MONO, RELATED_GAP, SECTION, TITLE, Theme, UI_BODY, UI_DETAIL,
    button, command_key, divider, icon_button, label, readout_row, sidebar_panel,
};
use crate::config::{Draft, Field, Settings, Signal};
use crate::receiver::Source;
use crate::{Selection, State};
use gnss_core::io::IqFormat;
use rune::{Align, Color, Cursor, El, col, row, text_input};

mod inspector;

pub(super) fn view(state: &State, t: Theme, draft_visible: bool) -> El {
    let editing = matches!(state.selection, Selection::Draft);
    let run = state.display_run();
    let cm = state.shown_settings().cm();
    let l2c = state.shown_settings().cnav();
    let inspecting = !cm && !l2c && run.is_some() && !state.diagnostics.inspector.configuration;
    let mode = match state.selection {
        Selection::Draft => "DRAFT",
        Selection::Queued(_) => "QUEUED",
        Selection::History(_) => "HISTORY",
        Selection::Latest if state.preview => "PREVIEW",
        Selection::Latest if state.busy() => "ACTIVE",
        Selection::Latest => "LATEST",
    };
    let mut heading = row()
        .center_y()
        .gap(ITEM_GAP)
        .flex_wrap()
        .child(
            label(
                if inspecting {
                    state.ui.language.choose("Run", "运行")
                } else {
                    "Configuration"
                },
                TITLE,
                t.ink,
            )
            .grow(1.),
        )
        .child(label(mode, SECTION, if editing { t.amber } else { t.muted }).key("config-mode"));
    if !editing {
        heading = heading.child(
            icon_button(t, "copy-config", "Copy to draft", Icon::Copy, false, false)
                .on_press(State::copy_to_draft),
        );
        if matches!(state.selection, Selection::History(_))
            || (matches!(state.selection, Selection::Latest) && !state.busy())
        {
            heading = heading.child(
                icon_button(
                    t,
                    "rerun",
                    if state.busy() {
                        "Queue again"
                    } else {
                        "Run again"
                    },
                    Icon::Reset,
                    false,
                    false,
                )
                .on_press(State::rerun),
            );
        }
    }
    let mut header = col().gap(RELATED_GAP).child(heading);
    let mut real_if = None;
    if editing {
        let validation = state.draft.file_settings(state.draft_path.as_deref());
        if state.draft.format.is_real() {
            real_if = validation.as_ref().ok().map(super::draft::RealIf::check);
        }
        header = header.child(draft_header(state, t, validation.err(), draft_visible));
    } else if !inspecting && let Some(source) = state.displayed_source() {
        header = header.child(
            col()
                .gap(ITEM_GAP)
                .child(
                    super::literal(super::source_title(source), UI_BODY, t.ink)
                        .key("snapshot-source")
                        .truncate(),
                )
                .child(label(
                    format!("Read only · {}", source.format()),
                    UI_DETAIL,
                    t.muted,
                )),
        );
    }
    let mut config = sidebar_panel().key("configuration-panel");
    if l2c {
        let l5 = state.shown_settings().l5();
        let lang = state.ui.language;
        return config
            .child(header)
            .child(divider(t))
            .child(label(state.shown_settings().signal.title(), TITLE, t.ink).key(if l5 {"l5-configuration"}else{"l2c-configuration"}))
            .child(readout_row(
                "I/Q",
                lang.choose("Signed Int8", "有符号 Int8"),
                t,
            ))
            .child(readout_row("Sampling", if l5 {"30.69 Msps"} else {"10.23 Msps"}, t))
            .child(readout_row("IF offset", "0 Hz", t))
            .child(readout_row(lang.choose("Tracking", "跟踪"), if l5 {"Q5 / I5"} else {"CM / CL"}, t))
            .child(readout_row(
                lang.choose("Ephemeris", "星历"),
                lang.choose("CNAV only", "仅 CNAV"),
                t,
            ))
            .child(
                label(
                    if l5 {lang.choose("Q5 pilot · I5 data · 6 s CNAV. Position requires four healthy satellites.","Q5 导频 · I5 数据 · 6 秒 CNAV。定位至少需要四颗健康卫星。") } else {lang.choose(
                        "Multi-satellite positioning · Full recording",
                        "多星自主定位 · 整段录制",
                    )},
                    UI_BODY,
                    t.muted,
                )
                .wrap(),
            );
    }
    if cm {
        let settings = state.shown_settings();
        let lang = state.ui.language;
        config = config
            .child(header)
            .child(divider(t))
            .child(label("GPS L2C CM", TITLE, t.ink).key("cm-configuration"))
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
        if let Some(cm) = run.and_then(|run| run.cm.as_deref()) {
            config = config.child(super::cm_view::summary(state, cm, t));
        }
        return config;
    }
    if let Some(run) = run {
        config = config.child(inspector::tabs(state, run, t));
    }
    // Keep example launches on preview and configuration screens. A replay
    // inspector reserves this space for measurements of the selected run.
    if !inspecting || (matches!(state.selection, Selection::Latest) && state.preview) {
        header = header.child(examples(t));
    }
    config = config.child(header);
    if let Some(run) = run
        && inspecting
    {
        return config.child(inspector::view(state, run, t));
    }
    let settings = if editing {
        state.draft.options
    } else {
        state.shown_settings()
    };
    let groups = Field::GROUPS
        .into_iter()
        .chain([("RINEX FALLBACK", &[][..]), ("PROCESSING", &[][..])]);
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
        let section = col().gap(RELATED_GAP).child(divider(t)).child(
            row()
                .key(format!("config-section-{key}"))
                .role("button")
                .label(format!("Toggle {name}"))
                .focusable(true)
                .focus_ring(1.0, 1.0, t.cyan)
                .cursor(Cursor::Pointer)
                .radius(CONTROL_RADIUS)
                .hover(t.ink.alpha(0.08))
                .py(ITEM_GAP)
                .center_y()
                .justify_between()
                .child(label(name, SECTION, t.muted))
                .expanded(!closed)
                .child(super::icons::disclosure(closed, t))
                .on_press(move |s: &mut State| s.panels.sections_closed[index] = !closed),
        );
        if closed {
            config = config.child(section);
            continue;
        }
        let mut content = col().gap(ITEM_GAP);
        if index == 0 && editing {
            let current = state.draft.format;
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
                let mut buttons = row()
                    .center_y()
                    .gap(ITEM_GAP)
                    .child(label(title, UI_BODY, t.muted).grow(1.0));
                for (format, key, name) in choices {
                    let selected = current == format;
                    let mut choice = button(t, key, name, selected, false);
                    if key == "layout-real" && !selected {
                        choice = choice
                            .help(crate::i18n::tr(super::draft::REAL_IF_HELP))
                            .help_delay(super::HELP_DELAY);
                    }
                    buttons = buttons.child(choice.role("radio").checked(selected).on_press(
                        move |s: &mut State| {
                            if matches!(s.selection, Selection::Draft) {
                                s.draft.set_format(format);
                                s.draft_error = None;
                            }
                        },
                    ));
                }
                content = content.child(buttons);
            }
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
        for &(key, title, access) in switches(index) {
            let mut current = settings;
            let enabled = *access(&mut current);
            let value = if enabled { "On" } else { "Off" };
            let control = if editing {
                row()
                    .key(format!("config-{key}"))
                    .role("checkbox")
                    .label(crate::i18n::tr(title))
                    .checked(enabled)
                    .focusable(true)
                    .focus_ring(1.0, 1.0, t.cyan)
                    .cursor(Cursor::Pointer)
                    .radius(CONTROL_RADIUS)
                    .hover(t.ink.alpha(0.08))
                    .center_y()
                    .justify_between()
                    .gap(RELATED_GAP)
                    .py(1.0)
                    .child(label(title, UI_BODY, t.muted).grow(1.).min_w(0.).wrap())
                    .child(
                        label(value, UI_DETAIL, if enabled { t.cyan } else { t.muted })
                            .px(7.0)
                            .py(2.0)
                            .radius(CONTROL_RADIUS)
                            .fill(if enabled {
                                t.cyan.alpha(0.12)
                            } else {
                                Color::TRANSPARENT
                            }),
                    )
                    .on_press(move |s: &mut State| {
                        if matches!(s.selection, Selection::Draft) {
                            let flag = access(&mut s.draft.options);
                            *flag = !*flag;
                            s.draft_error = None;
                        }
                    })
            } else {
                readout_row(title, value, t).key(format!("snapshot-{key}"))
            };
            content = content.child(control);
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

type Switch = (&'static str, &'static str, fn(&mut Settings) -> &mut bool);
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

fn draft_header(
    state: &State,
    t: Theme,
    validation_error: Option<String>,
    draft_visible: bool,
) -> El {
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
                .center_y()
                .gap(ITEM_GAP)
                .child(
                    super::literal(source, UI_BODY, t.ink)
                        .key("draft-source")
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .children((!draft_visible || state.draft_path.is_some()).then(|| {
                    icon_button(
                        t,
                        "open-iq",
                        "Choose recording…",
                        Icon::Folder,
                        false,
                        false,
                    )
                    .help_keys([command_key('O')])
                    .on_press_tx(State::open_file)
                }))
                .child(
                    icon_button(
                        t,
                        "preset-recording",
                        "Reset recording",
                        Icon::Reset,
                        false,
                        false,
                    )
                    .on_press(|s: &mut State| {
                        s.draft = Draft::default();
                        if let Some(path) = &s.draft_path {
                            s.draft.select_file(path);
                        }
                        s.draft_error = None;
                    }),
                ),
        )
        .child(
            row()
                .center_y()
                .gap(RELATED_GAP)
                .flex_wrap()
                .child(
                    label(state.draft.recording_label(), UI_DETAIL, t.muted)
                        .grow(1.)
                        .min_w(0.)
                        .wrap(),
                )
                .child(
                    button(
                        t,
                        "start-analysis",
                        if state.busy() {
                            "Add to queue"
                        } else {
                            "Start analysis"
                        },
                        true,
                        state.draft_path.is_none() || validation_error.is_some(),
                    )
                    .on_press(State::start_file),
                ),
        );
    if !state.draft.has_metadata() || state.draft.options.l2() {
        let mut signals = row().flex_wrap().gap(ITEM_GAP).key("signal-selector");
        for (signal, key) in [
            (Signal::L1, "signal-l1ca"),
            (Signal::Cm, "signal-l2cm"),
            (Signal::L2c, "signal-l2c"),
            (Signal::L5, "signal-l5"),
        ] {
            if state.draft.has_metadata()
                && (signal == Signal::L1 || (signal == Signal::L5) != state.draft.options.l5())
            {
                continue;
            }
            let selected = signal == state.draft.options.signal;
            signals = signals.child(
                button(t, key, signal.title(), selected, false)
                    .role("radio")
                    .checked(selected)
                    .on_press(move |s: &mut State| {
                        s.draft.select_signal(signal);
                        s.draft_error = None;
                    }),
            );
        }
        header = header.child(signals);
    }
    if let Some(error) = validation_error.or_else(|| state.draft_error.clone()) {
        header = header.child(
            label(error, UI_BODY, t.danger)
                .key("draft-error")
                .role("status")
                .wrap(),
        );
    }
    header
}

fn examples(t: Theme) -> El {
    row()
        .flex_wrap()
        .center_y()
        .gap(ITEM_GAP)
        .child(
            button(t, "reference-iq", "PRN 1 demo", false, false)
                .label(crate::i18n::tr("Run example · 40 ms"))
                .on_press(|s: &mut State| example(s, Source::Reference)),
        )
        .child(
            button(t, "synthetic-iq", "Zero IQ", false, false)
                .label(crate::i18n::tr("Run zero IQ · 40 ms"))
                .on_press(|s: &mut State| example(s, Source::Zero)),
        )
        .child(
            button(t, "demo-observations", "PVT demo", false, false).on_press(|s: &mut State| {
                if matches!(s.selection, Selection::Draft) {
                    s.start_demo()
                } else {
                    s.start(Source::Demo, crate::demo::settings())
                }
            }),
        )
}

fn example(state: &mut State, source: Source) {
    state.start(source, Settings::default());
}

fn input(state: &State, field: Field, t: Theme) -> El {
    let (key, title, unit) = field.info();
    let title = if matches!(field, Field::Prn) && state.draft.options.cm() {
        "GPS PRN (1–32)"
    } else {
        title
    };
    let index = field as usize;
    let editor = text_input(&state.draft.inputs[index], MONO)
        .key(format!("config-{key}"))
        .label(if unit.is_empty() {
            crate::i18n::tr(title)
        } else {
            format!("{} ({unit})", crate::i18n::tr(title))
        })
        .single_line()
        .align(Align::End)
        .color(t.ink)
        .padding(ITEM_GAP)
        .w(78.0)
        .radius(CONTROL_RADIUS)
        .hover(t.ink.alpha(0.08))
        .border(1.0, t.border)
        .focus_ring(1.0, 1.0, t.cyan)
        .on_edit(move |s: &mut State| &mut s.draft.inputs[index])
        .on_input_change(move |s: &mut State, _| {
            s.draft.mark_manual(field);
            s.draft_error = None;
        });
    row()
        .center_y()
        .justify_between()
        .gap(RELATED_GAP)
        .child(label(title, UI_BODY, t.muted).grow(1.).min_w(0.).wrap())
        .child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(editor)
                .child(label(unit, MONO, t.quiet).w(31.0)),
        )
}

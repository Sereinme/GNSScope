use super::{
    BODY, CAPTION, Icon, MONO, TITLE, Theme, button, command_key, divider, icon_button, label,
    panel, readout_row,
};
use crate::config::{Draft, Field, Settings};
use crate::receiver::Source;
use crate::{Selection, State};
use gnss_core::io::IqFormat;
use rune::{Cursor, El, row, text_input};

pub(super) fn view(state: &State, t: Theme) -> El {
    let editing = matches!(state.selection, Selection::Draft);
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
        .gap(3.)
        .flex_wrap()
        .child(label("Configuration", TITLE, t.ink).grow(1.))
        .child(label(mode, CAPTION, if editing { t.amber } else { t.cyan }).key("config-mode"));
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
    let mut config = panel(t).key("configuration-panel").child(heading);
    if editing {
        config = draft_header(config, state, t);
    } else {
        if let Some(source) = state.displayed_source() {
            config = config
                .child(
                    super::literal(super::source_title(source), BODY, t.ink)
                        .key("snapshot-source")
                        .truncate(),
                )
                .child(label(
                    format!("Read only · {}", source.format()),
                    MONO,
                    t.muted,
                ));
        }
        config = config.child(examples(t));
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
        config = config.child(divider(t)).child(
            row()
                .key(format!("config-section-{key}"))
                .role("button")
                .label(format!("Toggle {name}"))
                .focusable(true)
                .focus_ring(1.0, 1.0, t.cyan)
                .cursor(Cursor::Pointer)
                .hover(t.cyan.alpha(0.08))
                .py(2.0)
                .center_y()
                .justify_between()
                .child(label(name, CAPTION, t.cyan))
                .expanded(!closed)
                .child(super::icons::disclosure(closed, t))
                .on_press(move |s: &mut State| s.panels.sections_closed[index] = !closed),
        );
        if closed {
            continue;
        }
        if index == 0 && editing {
            let mut formats = row()
                .center_y()
                .gap(5.0)
                .child(label("IQ format", BODY, t.muted).grow(1.0));
            for (format, key, name) in [
                (IqFormat::Int8, "format-int8", "Int8"),
                (IqFormat::Int16, "format-int16", "Int16 LE"),
            ] {
                let selected = format == state.draft.format;
                formats = formats.child(
                    button(t, key, name, selected, false)
                        .role("radio")
                        .checked(selected)
                        .on_press(move |s: &mut State| {
                            if matches!(s.selection, Selection::Draft) {
                                s.draft.set_format(format);
                                s.draft_error = None;
                            }
                        }),
                );
            }
            config = config.child(formats);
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
            config = config.child(item);
        }
        if index == 3
            && let Some([lat, lon, alt]) = settings.initial_position_lla_deg_m
        {
            config = config.child(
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
                    .hover(t.cyan.alpha(0.07))
                    .center_y()
                    .justify_between()
                    .py(1.0)
                    .child(label(title, BODY, t.muted))
                    .child(
                        label(value, MONO, if enabled { t.cyan } else { t.muted })
                            .px(7.0)
                            .py(2.0)
                            .radius(3.0)
                            .fill(if enabled { t.cyan.alpha(0.12) } else { t.field }),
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
            config = config.child(control);
        }
        if index == 4 {
            config = config.child(label(
                if settings.use_rinex_nav_environment {
                    "ENV · GNSSCOPE_RINEX_NAV"
                } else if settings.auto_discover_colocated_nav {
                    "Search beside IQ file"
                } else {
                    "Broadcast NAV only"
                },
                MONO,
                t.quiet,
            ));
        }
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

fn draft_header(mut config: El, state: &State, t: Theme) -> El {
    let validation = state.draft.settings();
    let source = state
        .draft_path
        .as_deref()
        .map(|p| {
            p.file_name()
                .unwrap_or(p.as_os_str())
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_else(|| crate::i18n::tr("No IQ file selected"));
    config = config
        .child(
            row()
                .center_y()
                .gap(3.)
                .child(
                    super::literal(source, BODY, t.ink)
                        .key("draft-source")
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .child(
                    icon_button(t, "open-iq", "Choose IQ…", Icon::Folder, false, false)
                        .help_keys([command_key('O')])
                        .on_press_tx(State::open_file),
                )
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
                .gap(4.)
                .flex_wrap()
                .child(label(state.draft.recording_label(), MONO, t.muted).grow(1.))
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
                        state.draft_path.is_none() || validation.is_err(),
                    )
                    .on_press(State::start_file),
                ),
        );
    if let Some(error) = validation.err().or_else(|| state.draft_error.clone()) {
        config = config.child(
            label(error, BODY, t.danger)
                .key("draft-error")
                .role("status")
                .wrap(),
        );
    }
    config.child(examples(t))
}

fn examples(t: Theme) -> El {
    row()
        .flex_wrap()
        .padding(2.)
        .fill(t.field)
        .radius(7.)
        .center_y()
        .gap(1.)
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
    let index = field as usize;
    let editor = text_input(&state.draft.inputs[index], MONO)
        .key(format!("config-{key}"))
        .label(if unit.is_empty() {
            title.to_owned()
        } else {
            format!("{title} ({unit})")
        })
        .single_line()
        .color(t.ink)
        .padding(4.0)
        .w(78.0)
        .radius(3.0)
        .fill(t.field)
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
        .gap(4.0)
        .child(label(title, BODY, t.muted))
        .child(
            row()
                .center_y()
                .gap(4.0)
                .child(editor)
                .child(label(unit, MONO, t.quiet).w(31.0)),
        )
}

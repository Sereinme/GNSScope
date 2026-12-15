use super::*;
use crate::layout::{CONFIG_WIDTH, RUNS_WIDTH};
use rune::{Tx, text_input};

pub(super) fn view(s: &State, t: Theme, chrome: rune::ChromeInsets, launching: bool) -> El {
    let compact = s.compact();
    let (runs_open, configuration_open) = s.visible_sidebars();
    let side_room = (s.width - 550.).max(0.);
    let lw = if !compact && runs_open {
        s.runs_width.min(if configuration_open {
            side_room - 250.
        } else {
            side_room
        })
    } else {
        0.
    };
    let rw = if !compact && configuration_open {
        s.config_width.min(side_room - lw)
    } else {
        0.
    };
    let width = s.width - lw - rw - 4. * GUTTER;
    let t = Theme {
        content_width: width,
        ..t
    };
    let runs = || scroll_pane("runs-dock", archive_view::view(s, t)).fill(t.panel);
    let config = || scroll_pane("configuration-dock", config_view::view(s, t)).fill(t.panel);
    let analysis = || {
        let mut center = col()
            .key("analysis-dock")
            .grow(1.)
            .min_w(0.)
            .min_h(0.)
            .gap(GUTTER);
        if s.shortcuts {
            return center.child(scroll_pane("commands-scroll", commands(s, t)));
        }
        if s.display_run().is_none() {
            return center.child(scroll_pane("empty-analysis", empty(s, t)));
        }
        let stacked = width < 745.;
        let charts = if s.transport.event_log {
            timeline::events(s, t)
        } else {
            match s.page {
                Page::Overview => observations::view(s, t, stacked),
                Page::Observations => observations::table(s, t, stacked),
                Page::Compare => col()
                    .gap(GUTTER)
                    .child(comparison::view(s, t))
                    .child(diagnostics::view(s, t, stacked)),
                _ => diagnostics::view(s, t, stacked),
            }
        };
        let key = if s.transport.event_log {
            "events-content"
        } else {
            Page::ALL
                .iter()
                .find(|p| p.0 == s.page)
                .map_or("analysis-content", |p| p.2)
        };
        center = center.child(tabs(s, t, width));
        center.child(scroll_pane(key, charts).min_w(0.))
    };
    let mut body = if compact {
        match s.dock {
            Dock::Runs => runs(),
            Dock::Configuration => config(),
            Dock::Analysis => {
                let mut a = analysis();
                if !s.shortcuts && s.display_run().is_some() {
                    a = a.child(timeline::view(s, t, s.width - 2. * GUTTER));
                }
                a
            }
        }
    } else {
        let mut middle = row().min_h(0.).grow(1.).child(analysis());
        if rw > 0. {
            middle = middle
                .child(sidebar_gap(s, t, false))
                .child(config().w(rw).min_w(rw).grow(0.));
        }
        let mut main = col().min_w(0.).min_h(0.).grow(1.).gap(GUTTER).child(middle);
        if s.display_run().is_some() && !s.shortcuts {
            let insets = if lw > 0. {
                lw + 3. * GUTTER
            } else {
                2. * GUTTER
            };
            main = main.child(timeline::view(s, t, s.width - insets));
        }
        let mut all = row().min_h(0.).grow(1.);
        if lw > 0. {
            all = all
                .child(runs().w(lw).min_w(lw).grow(0.))
                .child(sidebar_gap(s, t, true));
        }
        all.child(main)
    };
    if s.dragging {
        body = body.border(2., t.cyan);
    }
    let mut root = col()
        .key("workbench")
        .w_full()
        .h_full()
        .fill(t.base)
        .gap(GUTTER)
        .on_layout::<State>(|s, r| s.width = r[2])
        .on_drop_files(|s: &mut State, paths, _| {
            s.launch = None;
            s.dragging = false;
            if let Some(path) = paths.first() {
                s.open_draft();
                s.draft.select_file(path);
                s.draft_path = Some(path.clone());
            }
            if paths.len() > 1 {
                s.notice = Some(
                    "First file selected. Review its settings before adding another recording."
                        .into(),
                );
            }
        })
        .accepts_files(|p| p.is_file())
        .on_drop_hover(|s: &mut State, over, _| {
            s.launch = None;
            s.dragging = over;
        })
        .child(header(s, t, chrome, launching));
    if let Some(msg) = s.archive_error.as_ref().or(s.notice.as_ref()) {
        let ink = if s.archive_error.is_some() {
            t.danger
        } else {
            t.cyan
        };
        root = root.child(
            row()
                .center_y()
                .gap(8.)
                .px(12.)
                .fill(ink.alpha(0.07))
                .child(
                    label(msg, BODY, ink)
                        .grow(1.)
                        .min_w(0.)
                        .truncate()
                        .key("notice")
                        .role("status"),
                )
                .child(
                    icon_button(t, "dismiss", "Dismiss notice", Icon::Close, false, false)
                        .on_press(|s: &mut State| {
                            s.archive_error = None;
                            s.notice = None;
                        }),
                ),
        );
    }
    root.child(body.px(GUTTER)).child(footer(s, t))
}

fn sidebar_gap(s: &State, t: Theme, left: bool) -> El {
    if s.focus_layout.is_some() {
        return el().w(GUTTER).min_w(GUTTER);
    }
    el().key(if left {
        "resize-runs"
    } else {
        "resize-configuration"
    })
    .w(GUTTER)
    .min_w(GUTTER)
    .h_full()
    .cursor(Cursor::ResizeColumn)
    .fill(t.base)
    .hover(t.cyan.alpha(0.38))
    .press(t.cyan.alpha(0.65))
    .on_drag(move |s: &mut State, d, _| {
        if s.focus_layout.is_some() {
            return;
        }
        let value = if left {
            &mut s.runs_width
        } else {
            &mut s.config_width
        };
        if d.phase == Phase::Down {
            d.data = *value;
        }
        *value = if d.cancelled() {
            d.data
        } else if left {
            (d.data + d.dx).clamp(*RUNS_WIDTH.start(), *RUNS_WIDTH.end())
        } else {
            (d.data - d.dx).clamp(*CONFIG_WIDTH.start(), *CONFIG_WIDTH.end())
        };
        if d.phase == Phase::Up {
            s.save_layout();
        }
    })
}

fn logo(t: Theme) -> El {
    launch::logo(t).key("workbench-logo").size(28., 28.)
}

fn header(s: &State, t: Theme, chrome: rune::ChromeInsets, launching: bool) -> El {
    let compact = s.compact();
    let (runs_open, config_open) = s.visible_sidebars();
    let runs = icon_button(
        t,
        "nav-runs",
        if runs_open {
            "Hide runs sidebar"
        } else {
            "Show runs sidebar"
        },
        Icon::LeftDock,
        runs_open,
        false,
    )
    .expanded(runs_open)
    .controls("runs-dock")
    .help_keys([command_key('B')])
    .on_press(|s: &mut State| s.toggle_sidebar(Dock::Runs));
    let config = icon_button(
        t,
        "nav-config",
        if config_open {
            "Hide configuration sidebar"
        } else {
            "Show configuration sidebar"
        },
        Icon::RightDock,
        config_open,
        false,
    )
    .expanded(config_open)
    .controls("configuration-dock")
    .help_keys([command_key('I')])
    .on_press(|s: &mut State| s.toggle_sidebar(Dock::Configuration));
    let title = match &s.selection {
        Selection::Draft => i18n::tr("New analysis"),
        Selection::History(r) => format!("#{} · {}", r.entry.id, source_title(&r.entry.source)),
        Selection::Queued(i) => format!(
            "{} {:02} · {}",
            i18n::tr("Queued"),
            i + 1,
            s.displayed_source().map_or_else(String::new, source_title)
        ),
        Selection::Latest => s
            .displayed_source()
            .map_or_else(|| i18n::tr("Signal workbench"), source_title),
    };
    let badge = match s.displayed_source() {
        Some(Source::Demo) => Some("SIMULATED"),
        Some(Source::Reference | Source::Zero) => Some("SYNTHETIC"),
        _ => None,
    };
    // AppKit owns the traffic lights. Only the first row shares their space.
    let mut bar = row()
        .key("workbench-titlebar")
        .h(TITLEBAR_HEIGHT)
        .pl(12. + chrome.leading)
        .pr(12. + chrome.trailing)
        .center_y()
        .gap(if compact { 4. } else { 6. })
        // Keep the slot laid out while the launch layer owns the visible mark.
        .child(
            logo(t)
                .min_w(28.)
                .layer_opacity(if launching { 0. } else { 1. }),
        );
    if !compact {
        bar = bar.child(label(
            "GNSScope",
            TextStyle::new(17., 700.).tracking(-0.5),
            t.ink,
        ));
    }
    if chrome.height > 0. {
        bar = bar.window_drag();
    }
    bar = bar.child(runs);
    if compact {
        bar = bar.child(
            icon_button(
                t,
                "nav-analysis",
                "Show analysis",
                Icon::Overview,
                s.dock == Dock::Analysis,
                false,
            )
            .checked(s.dock == Dock::Analysis)
            .on_press(|s: &mut State| s.dock = Dock::Analysis),
        );
    }
    bar = bar.child(el().w(1.).h(16.).fill(t.border));
    if let Some(text) = badge {
        bar = bar.child(
            label(text, CAPTION, t.amber)
                .key("source-type")
                .px(6.)
                .py(3.)
                .radius(5.)
                .fill(t.amber.alpha(0.09)),
        );
    }
    bar = bar.child(
        literal(title, TextStyle::new(13., 600.), t.ink)
            .key("signal-heading")
            .truncate()
            .grow(1.)
            .min_w(0.),
    );
    if compact || s.display_run().is_some() {
        bar = bar.child(
            icon_button(
                t,
                "export",
                "Export CSV",
                Icon::Export,
                false,
                s.display_run().is_none(),
            )
            .help_keys([command_key('E')])
            .on_press_tx(State::export_csv),
        );
    }
    let commands = icon_button(
        t,
        "commands",
        if s.shortcuts {
            "Close commands"
        } else {
            "Commands"
        },
        if s.shortcuts {
            Icon::Close
        } else {
            Icon::Search
        },
        s.shortcuts,
        false,
    )
    .expanded(s.shortcuts)
    .controls("commands-scroll")
    .help_keys([command_key('K')])
    .on_press_tx(State::toggle_commands);
    let focused = s.focus_layout.is_some();
    let focus = icon_button(
        t,
        "focus-layout",
        s.focus_layout_action(),
        Icon::Focus,
        focused,
        false,
    )
    .checked(focused)
    .on_press(State::toggle_focus_layout);
    col()
        .key("workbench-header")
        .pt(chrome.top)
        .fill(t.panel)
        .child(
            bar.child(commands)
                .child(config)
                .child(focus)
                .child(preferences_view::gear(t)),
        )
}
fn tabs(s: &State, t: Theme, width: f32) -> El {
    let mut bar = row()
        .key("analysis-views")
        .flex_wrap()
        .center_y()
        .gap(2.)
        .padding(4.)
        .radius(8.)
        .fill(t.panel);
    // Leave space for the focused PRN and the event log at the right edge.
    let chinese = s.ui.language == crate::preferences::Language::Chinese;
    let room = width - if width >= 920. { 164. } else { 0. };
    let symbols = room >= if chinese { 490. } else { 724. };
    let narrow = room < if symbols { 820. } else { 620. };
    let padding = if !chinese && room < 553. {
        4.
    } else if narrow {
        5.
    } else {
        9.
    };
    for (page, key, title) in Page::ALL {
        let active = s.page == page && !s.transport.event_log;
        let ink = if active { t.cyan } else { t.muted };
        let mut tab = row()
            .key(key)
            .role("tab")
            .label(i18n::tr(title))
            .a11y_value(if active {
                i18n::tr("Selected")
            } else {
                String::new()
            })
            .focusable(true)
            .focus_ring(1., 1., t.cyan)
            .cursor(Cursor::Pointer)
            .hover(t.cyan.alpha(0.09))
            .press(t.cyan.alpha(0.19))
            .fill(if active {
                t.cyan.alpha(0.13)
            } else {
                Color::TRANSPARENT
            })
            .h(28.)
            .gap(5.)
            .center()
            .radius(6.)
            .px(padding);
        if symbols {
            tab = tab.child(Icon::page(page).draw(15., if active { t.cyan } else { t.quiet }));
        }
        bar = bar.child(
            tab.child(label(
                title,
                TextStyle::new(
                    if narrow { 11.5 } else { 12. },
                    if active { 650. } else { 540. },
                ),
                ink,
            ))
            .on_press(move |s: &mut State| {
                s.transport.event_log = false;
                s.choose_page(page);
            }),
        );
    }
    if width >= 920. {
        bar = bar.child(el().grow(1.));
        if let Some(prn) = s.focus_prn {
            bar = bar.child(
                row()
                    .key("clear-prn")
                    .role("button")
                    .label(format!("{} G{prn:02}", i18n::tr("Clear satellite focus")))
                    .help(i18n::tr("Clear satellite focus"))
                    .help_delay(HELP_DELAY)
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .px(7.)
                    .py(5.)
                    .radius(6.)
                    .gap(4.)
                    .center_y()
                    .focus_ring(1., 1., t.cyan)
                    .fill(t.cyan.alpha(0.11))
                    .hover(t.cyan.alpha(0.16))
                    .press(t.cyan.alpha(0.21))
                    .child(label(format!("G{prn:02}"), MONO, t.cyan))
                    .child(Icon::Close.draw(13., t.cyan))
                    .on_press(|s: &mut State| s.focus_prn = None),
            );
        }
        bar = bar.child(
            icon_button(
                t,
                "events-tab",
                timeline::event_log_action(s),
                Icon::Events,
                s.transport.event_log,
                false,
            )
            .expanded(s.transport.event_log)
            .controls("event-list")
            .on_press(|s: &mut State| s.transport.event_log = !s.transport.event_log),
        );
    }
    bar
}
fn empty(s: &State, t: Theme) -> El {
    let (title,description)=match &s.selection {
        Selection::Queued(i)=>("Waiting in queue",format!("Position {} · This configuration is frozen. Copy it to edit a new analysis.",i+1)),
        Selection::Draft=>("Start a new analysis",s.draft_path.as_ref().map_or_else(||"Drop an interleaved IQ recording here, or choose a file. Review the receiver settings before starting.".into(),|p|p.display().to_string())),
        Selection::History(r)=>(r.entry.outcome.label(),r.entry.message.clone().unwrap_or_else(||format!("{} samples processed · No saved observations",r.entry.samples))),
        Selection::Latest=>match &s.status {Status::Error(e)=>("Analysis failed",e.clone()),Status::Cancelled=>("Analysis cancelled",format!("{} samples processed",s.processed)),_=>("Processing IQ",format!("{} / {} samples",s.processed,s.total_samples))},
    };
    let mut hero = panel(t)
        .padding(24.)
        .gap(15.)
        .child(logo(t))
        .child(label(
            "GPS L1 C/A    /    OFFLINE RECEIVER",
            CAPTION,
            t.cyan,
        ))
        .child(label(title, TextStyle::new(23., 650.), t.ink))
        .child(label(description, BODY, t.muted).wrap());
    let mut actions = row().gap(6.).flex_wrap();
    if matches!(s.selection, Selection::Draft) {
        actions = actions
            .child(
                button(t, "choose-data", "Choose recording…", true, false)
                    .help(i18n::tr("Choose recording…"))
                    .help_delay(HELP_DELAY)
                    .help_keys([command_key('O')])
                    .on_press_tx(State::open_file),
            )
            .child(
                icon_button(
                    t,
                    "configure-draft",
                    "Show configuration sidebar",
                    Icon::RightDock,
                    false,
                    false,
                )
                .on_press(State::show_configuration),
            )
            .child(
                button(t, "preview-demo", "Explore simulated data", false, s.busy())
                    .on_press(State::show_example),
            );
        if s.draft_path.is_some() {
            actions = actions.child(
                button(
                    t,
                    "launch-file",
                    if s.busy() {
                        "Queue analysis"
                    } else {
                        "Start analysis"
                    },
                    true,
                    s.draft.settings().is_err(),
                )
                .on_press(State::start_file),
            );
        }
    } else {
        actions = actions.child(
            icon_button(t, "edit-copy", "Copy to draft", Icon::Copy, false, false)
                .on_press(State::copy_to_draft),
        );
        if !matches!(s.selection, Selection::Queued(_)) && !s.busy() {
            actions = actions.child(
                icon_button(t, "retry-analysis", "Run again", Icon::Reset, false, false)
                    .on_press(State::rerun),
            );
        }
    }
    hero = hero.child(actions);
    if matches!(s.selection, Selection::Draft) {
        col().gap(GUTTER).child(hero).child(draft::details(s, t))
    } else {
        hero
    }
}
fn footer(s: &State, t: Theme) -> El {
    let (name, ink) = if s.busy() {
        let ratio = 100. * s.processed as f64 / s.total_samples.max(1) as f64;
        (
            format!(
                "{}  {:.1}%",
                if s.paused { "Paused" } else { "Processing" },
                ratio
            ),
            t.amber,
        )
    } else if matches!(s.selection, Selection::Draft) {
        ("New analysis".into(), t.cyan)
    } else if let Some(r) = s.history() {
        (
            format!(
                "{} · {}",
                i18n::tr("Replay"),
                i18n::tr(r.entry.outcome.label())
            ),
            t.cyan,
        )
    } else if matches!(s.selection, Selection::Queued(_)) {
        ("Queued".into(), t.amber)
    } else {
        match &s.status {
            Status::Ready => ("Preview".into(), t.cyan),
            Status::Cancelled => ("Cancelled".into(), t.muted),
            Status::Error(_) => ("Failed".into(), t.danger),
            _ => ("Complete".into(), t.cyan),
        }
    };
    let settings = s.shown_settings();
    let mut line = row()
        .key("status-strip")
        .h(28.)
        .px(12.)
        .center_y()
        .gap(10.)
        .fill(t.panel)
        .child(dot(ink))
        .child(label(name, MONO, ink).key("run-status").role("status"));
    if s.width >= 760. {
        line = line
            .child(el().size(1., 13.).fill(t.border))
            .child(literal("GPS L1 C/A", MONO, t.ink))
            .child(label(
                format!("{:.3} Msps", settings.sample_rate_hz as f64 / 1e6),
                MONO,
                t.muted,
            ));
    }
    if let Some(r) = s.display_run()
        && let Some(e) = r.epochs.get(s.cursor())
    {
        if s.width > 920.
            && let Some(tracked) = locked::count(&e.telemetry.satellites)
        {
            line = line.child(
                label(format!("{tracked} tracked"), MONO, t.muted).key("locked-satellite-count"),
            );
        }
        line = line.child(if let Some(p) = &e.telemetry.position {
            label(format!("{} used  ·  {}", p.used, p.kind), MONO, t.cyan)
        } else {
            label("No fix", MONO, t.quiet)
        });
        line = line.child(el().grow(1.));
        if s.width > 1140. && !matches!(s.displayed_source(), Some(Source::Demo)) {
            line = line.child(label(
                if let Some(start) = s
                    .started
                    .filter(|_| matches!(s.selection, Selection::Latest))
                {
                    format!(
                        "{:.1}×   /   {} scans",
                        r.samples as f64
                            / settings.sample_rate_hz as f64
                            / start.elapsed().as_secs_f64().max(0.001),
                        r.scans
                    )
                } else {
                    format!("{} samples   /   {} scans", r.samples, r.scans)
                },
                MONO,
                t.quiet,
            ));
        }
        line = line.child(
            label(
                format!("Epoch {} / {}", s.cursor() + 1, r.epochs.len()),
                MONO,
                t.muted,
            )
            .key("receiver-status"),
        );
    } else {
        line = line.child(el().grow(1.));
    }
    if !s.busy() && !s.queue.is_empty() {
        line = line.child(
            icon_button(t, "resume-queue", "Start queue", Icon::Play, false, false)
                .help_above()
                .on_press(State::next_job),
        );
    } else if s.width - 2. * GUTTER < timeline::NARROW_CONTROLS_WIDTH
        && s.dock == Dock::Analysis
        && !s.shortcuts
        && s.busy()
        && matches!(s.selection, Selection::Latest)
        && s.display_run().is_some()
    {
        line = line.child(timeline::follow_button(s, t).help_above());
    } else if s.width > 950. {
        let scheme = i18n::tr(match s.ui.scheme {
            crate::preferences::Scheme::Light => "Light",
            crate::preferences::Scheme::Dark => "Dark",
            crate::preferences::Scheme::System => "System",
        });
        line = line.child(
            icon_button(
                t,
                "theme",
                "Switch light / dark theme",
                Icon::Theme,
                false,
                false,
            )
            .a11y_value(&scheme)
            .help_row(format!("{} · {scheme}", i18n::tr("Current theme")))
            .help_above()
            .on_press(move |s: &mut State| s.toggle_theme(t.light)),
        );
    }
    line
}

#[derive(Clone, Copy)]
enum Action {
    Settings,
    Inspector,
    Page(Page),
    New,
    Open,
    Theme,
    Reset,
    Export,
    Events,
    Demo,
    Focus,
    SavePersonalLayout,
    RestorePersonalLayout,
}
impl Action {
    fn symbol(self) -> Icon {
        match self {
            Self::Settings => Icon::Settings,
            Self::Inspector => Icon::RightDock,
            Self::Page(page) => Icon::page(page),
            Self::Open => Icon::Folder,
            Self::New => Icon::Plus,
            Self::Theme => Icon::Theme,
            Self::Reset => Icon::Reset,
            Self::Focus => Icon::Focus,
            Self::SavePersonalLayout => Icon::SaveLayout,
            Self::RestorePersonalLayout => Icon::Reset,
            Self::Export => Icon::Export,
            Self::Events => Icon::Events,
            Self::Demo => Icon::Signal,
        }
    }
}
fn options(s: &State) -> Vec<(Action, &'static str, String)> {
    let mut items = vec![
        (Action::Settings, "Settings…", command_key(',')),
        (Action::Inspector, "Toggle configuration", command_key('I')),
        (Action::Open, "Open IQ recording", command_key('O')),
        (Action::New, "New analysis", command_key('N')),
        (Action::Theme, "Switch light / dark theme", String::new()),
        (Action::Reset, "Restore default layout", String::new()),
        (Action::Focus, s.focus_layout_action(), String::new()),
    ];
    if !s.busy() {
        items.push((
            Action::Demo,
            "Show simulated receiver example",
            String::new(),
        ));
    }
    if s.display_run().is_some() {
        items.extend([
            (
                Action::Export,
                "Export observations as CSV",
                command_key('E'),
            ),
            (Action::Events, "View event log", String::new()),
        ]);
        for (i, (page, _, title)) in Page::ALL.iter().enumerate() {
            items.push((Action::Page(*page), title, command_key(i + 1)));
        }
    }
    items.push((
        Action::SavePersonalLayout,
        "Save personal layout",
        String::new(),
    ));
    if s.personal_layout.is_some() {
        items.push((
            Action::RestorePersonalLayout,
            "Restore personal layout",
            String::new(),
        ));
    }
    let query = s.command.text.to_lowercase();
    items.retain(|(_, title, _)| {
        title.to_lowercase().contains(query.trim())
            || i18n::translated(s.ui.language, title)
                .to_lowercase()
                .contains(query.trim())
    });
    items
}
fn invoke(s: &mut State, action: Action, tx: &mut Tx, light: bool) {
    s.shortcuts = false;
    match action {
        Action::Settings => s.open_preferences(),
        Action::Inspector => s.toggle_sidebar(Dock::Configuration),
        Action::Page(page) => {
            s.transport.event_log = false;
            s.choose_page(page)
        }
        Action::New => s.open_draft(),
        Action::Open => s.pick_iq(tx),
        Action::Theme => s.toggle_theme(light),
        Action::Reset => s.reset_layout(),
        Action::Export => s.export_csv(tx),
        Action::Demo => s.show_example(),
        Action::Events => s.transport.event_log = true,
        Action::Focus => s.toggle_focus_layout(),
        Action::SavePersonalLayout => s.save_personal_layout(),
        Action::RestorePersonalLayout => s.restore_personal_layout(),
    }
}
fn commands(s: &State, t: Theme) -> El {
    let input = text_input(&s.command, BODY)
        .key("command-query")
        .w_full()
        .label(i18n::tr("Command search"))
        .single_line()
        .padding(10.)
        .pl(33.)
        .radius(7.)
        .color(t.ink)
        .fill(t.field)
        .border(1., t.border)
        .focus_ring(1., 1., t.cyan)
        .placeholder(i18n::tr("Search commands or analysis views…"), t.quiet)
        .on_edit(|s: &mut State| &mut s.command)
        .on_submit(move |s: &mut State, tx| {
            if let Some((action, _, _)) = options(s).first() {
                invoke(s, *action, tx, t.light);
            }
        });
    let mut list = panel(t).gap(3.).child(
        el().child(input)
            .child(Icon::Search.draw(16., t.quiet).absolute(10., 10.)),
    );
    let items = options(s);
    if items.is_empty() {
        list = list.child(label("No matching commands", BODY, t.muted).padding(12.));
    }
    for (i, (action, title, key)) in items.into_iter().enumerate() {
        let item_key = match action {
            Action::SavePersonalLayout => "save-personal-layout".into(),
            Action::RestorePersonalLayout => "restore-personal-layout".into(),
            _ => format!("action-{i}"),
        };
        let mut item = row()
            .key(item_key)
            .role("button")
            .label(i18n::tr(title))
            .focusable(true)
            .cursor(Cursor::Pointer)
            .px(10.)
            .py(6.)
            .center_y()
            .gap(9.)
            .radius(6.)
            .hover(t.cyan.alpha(0.1))
            .press(t.cyan.alpha(0.18))
            .focus_ring(1., 0., t.cyan)
            .child(action.symbol().draw(16., t.muted))
            .child(label(title, BODY, t.ink).grow(1.))
            .on_press_tx(move |s: &mut State, tx| invoke(s, action, tx, t.light));
        if !key.is_empty() {
            item = item.child(
                literal(key, TextStyle::new(11., 550.), t.muted)
                    .px(6.)
                    .py(2.)
                    .fill(t.field)
                    .radius(4.),
            );
        }
        list = list.child(item);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Language;
    use rune::{ChromeInsets, Env, Key, KeyEvent, Mods, Runtime, runtime::ElementInfo};

    fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("missing {key}"))
    }

    fn tap(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.2);
    }

    fn assert_compact_timeline(rt: &Runtime<State>, cursor: &str, delta: Option<&str>) {
        let ([x, y, w, h], _) = rt.presented("timeline-controls").unwrap();
        assert!(
            h <= 30.,
            "timeline controls must fit on one row, got {h} pt"
        );
        for key in [
            "first-epoch",
            "play",
            "cursor-time",
            "reference-time",
            "metric",
            "events",
            "timeline-zoom",
        ] {
            let ([left, top, width, height], _) = rt.presented(key).unwrap();
            assert!(
                left >= x && left + width <= x + w + 0.5 && top >= y && top + height <= y + h,
                "{key}"
            );
        }
        let [left, _, width, _] = element(rt, "timeline-zoom").rect;
        assert!(
            (x + w - left - width).abs() < 0.5,
            "zoom must stay at the right edge"
        );

        let cursor_time = element(rt, "cursor-time");
        assert_eq!(cursor_time.text.as_deref(), Some(cursor));
        assert!(
            cursor_time.text_size.unwrap()[0] <= cursor_time.rect[2] + 0.5,
            "{cursor}: {:?} inside {:?}",
            cursor_time.text_size,
            cursor_time.rect
        );
        if let Some(delta) = delta {
            let reference_delta = element(rt, "reference-delta");
            assert_eq!(reference_delta.text.as_deref(), Some(delta));
            assert!(
                reference_delta.text_size.unwrap()[0] <= reference_delta.rect[2] + 0.5,
                "{delta}: {:?} inside {:?}",
                reference_delta.text_size,
                reference_delta.rect
            );
            assert!((reference_delta.rect[0] - cursor_time.rect[0]).abs() < 0.5);
            assert!(reference_delta.rect[1] >= cursor_time.rect[1] + cursor_time.rect[3] - 0.5);
        }
    }

    #[test]
    fn minimum_window_keeps_titlebar_and_replay_controls_in_view() {
        for language in [Language::English, Language::Chinese] {
            let mut state = State {
                width: 540.,
                ..State::default()
            };
            state.ui.language = language;
            state.show_example();
            let mut rt = Runtime::new(state, super::super::view, (540., 520.), Env::default());
            let mut chrome = ChromeInsets::default();
            chrome.leading = 76.;
            chrome.height = TITLEBAR_HEIGHT;
            rt.set_chrome_insets(chrome);
            rt.frame(0.2);

            for key in [
                "workbench-logo",
                "nav-runs",
                "nav-analysis",
                "export",
                "commands",
                "nav-config",
                "focus-layout",
                "open-settings",
            ] {
                let ([x, y, w, h], _) = rt.presented(key).unwrap();
                assert!(
                    x >= chrome.leading && x + w <= 540. && (y + h / 2. - 22.).abs() < 1.,
                    "{key}"
                );
            }
            assert_compact_timeline(&rt, "T + 4.000 s", None);
            let play = element(&rt, "play");
            assert_eq!(play.rect[2..], [28., 28.]);
            assert_eq!(play.radius, 14.);
            assert_eq!(play.fill, theme(rt.state.ui, true).cyan);
            tap(&mut rt, "play");
            assert!(rt.state.transport.playing);
            assert_eq!(
                element(&rt, "play").label.as_deref(),
                Some(i18n::translated(language, "Pause replay").as_str())
            );
            tap(&mut rt, "play");
            assert!(!rt.state.transport.playing);

            let plot = element(&rt, "timeline").rect;
            tap(&mut rt, "reference-time");
            tap(&mut rt, "next-epoch");
            tap(&mut rt, "zoom-in");
            assert_eq!(rt.state.transport.anchor, Some(4000));
            assert_eq!(rt.state.transport.level, 1);
            assert_compact_timeline(&rt, "T + 4.100 s", Some("Δt +0.100 s"));
            assert_eq!(element(&rt, "timeline").rect, plot);

            rt.update(|s, _| {
                let samples = 120_000 * s.active_settings.samples_per_ms();
                for epoch in &mut s.run.as_mut().unwrap().epochs {
                    epoch.start_sample += samples;
                }
                s.status = Status::Running;
            });
            rt.frame(0.2);
            for _ in 0..4 {
                assert_compact_timeline(&rt, "T + 124.100 s", Some("Δt +120.100 s"));
                tap(&mut rt, "metric");
            }
            assert!(
                element(&rt, "follow")
                    .path
                    .starts_with("workbench/status-strip/")
            );
        }
    }

    #[test]
    fn focus_layout_restores_asymmetric_sidebars_without_changing_the_analysis() {
        let mut state = State {
            runs_open: false,
            runs_width: 310.,
            config_width: 303.,
            ..State::default()
        };
        state.show_example();
        state.goto_ms(5700);
        state.choose_page(Page::Position);
        let mut rt = Runtime::new(state, super::super::view, (1568., 900.), Env::default());
        rt.frame(0.2);
        let ([_, _, standard_width, _], _) = rt.presented("analysis-dock").unwrap();
        let (configuration, _) = rt.presented("configuration-dock").unwrap();

        tap(&mut rt, "focus-layout");
        assert!(rt.state.focus_layout.is_some());
        assert_eq!(
            element(&rt, "focus-layout").help.as_deref(),
            Some("Exit focus layout")
        );
        assert!(rt.find("runs-dock").is_none() && rt.find("configuration-dock").is_none());
        assert!(rt.find("analysis-views").is_some() && rt.find("timeline").is_some());
        assert!(element(&rt, "analysis-dock").rect[2] > standard_width);
        assert!(rt.state.page == Page::Position);
        assert_eq!(rt.state.cursor_ms(), 5700);

        tap(&mut rt, "nav-runs");
        assert!(rt.find("runs-dock").is_some() && rt.find("resize-runs").is_none());
        tap(&mut rt, "nav-config");
        assert!(rt.find("runs-dock").is_none() && rt.find("configuration-dock").is_some());
        rt.update(|s, _| s.runs_open = true);
        tap(&mut rt, "focus-layout");
        assert!(rt.state.focus_layout.is_none());
        assert!(rt.find("runs-dock").is_none() && rt.find("resize-configuration").is_some());
        assert_eq!(rt.presented("configuration-dock").unwrap().0, configuration);
        assert_eq!((rt.state.runs_width, rt.state.config_width), (310., 303.));
        assert_eq!(rt.state.cursor_ms(), 5700);
    }

    #[test]
    fn compact_focus_can_open_runs_and_new_analysis_and_restore_the_previous_dock() {
        let mut state = State {
            width: 540.,
            ..State::default()
        };
        state.ui.language = Language::Chinese;
        state.ui.scheme = crate::preferences::Scheme::Light;
        state.show_example();
        state.toggle_sidebar(Dock::Runs);
        let mut rt = Runtime::new(state, super::super::view, (540., 520.), Env::default());
        rt.frame(0.2);
        tap(&mut rt, "focus-layout");
        assert!(rt.find("timeline").is_some());
        assert_eq!(
            element(&rt, "focus-layout").help.as_deref(),
            Some("退出专注布局")
        );
        tap(&mut rt, "nav-runs");
        tap(&mut rt, "new-analysis");
        assert!(rt.find("configuration-dock").is_some() && rt.find("start-analysis").is_some());
        assert!(matches!(rt.state.selection, Selection::Draft));
        tap(&mut rt, "focus-layout");
        assert!(rt.find("runs-dock").is_some());
        assert!(rt.find("configuration-dock").is_none());
        assert_eq!(
            element(&rt, "focus-layout").help.as_deref(),
            Some("进入专注布局")
        );
    }

    #[test]
    fn command_palette_toggles_focus_and_restores_personal_layout() {
        let mut state = State::default();
        state.show_example();
        state.personal_layout = Some(crate::layout::SidebarLayout {
            runs_open: false,
            configuration_open: true,
            runs_width: 312.,
            config_width: 298.,
        });
        let mut rt = Runtime::new(state, super::super::view, (1568., 900.), Env::default());
        rt.frame(0.2);
        tap(&mut rt, "commands");
        rt.update(|s, _| s.command.text = "enter focus".into());
        rt.frame(0.2);
        tap(&mut rt, "action-0");
        assert!(rt.state.focus_layout.is_some());

        tap(&mut rt, "commands");
        rt.update(|s, _| s.command.text = "personal layout".into());
        rt.frame(0.2);
        assert!(rt.find("save-personal-layout").is_some());
        tap(&mut rt, "restore-personal-layout");
        assert!(rt.state.focus_layout.is_none());
        assert!(rt.find("runs-dock").is_none() && rt.find("configuration-dock").is_some());
        assert_eq!((rt.state.runs_width, rt.state.config_width), (312., 298.));
    }

    #[test]
    fn icon_help_shows_localized_shortcut_after_delay_and_hides_on_leave() {
        let mut state = State::default();
        state.ui.language = Language::Chinese;
        let mut rt = Runtime::new(state, super::super::view, (540., 520.), Env::default());
        rt.frame(0.2);
        let gear = element(&rt, "open-settings");
        assert_eq!(gear.label.as_deref(), Some("设置…"));
        assert!(gear.help.unwrap().contains(&command_key(',')));
        let (x, y) = rt.find("open-settings").unwrap();
        rt.pointer_move(x, y);
        rt.frame(0.02);
        rt.frame(0.25);
        assert!(rt.help_tooltip().is_none());
        rt.frame(0.15);
        assert!(rt.help_tooltip().is_some());
        rt.pointer_leave();
        rt.frame(0.01);
        assert!(rt.help_tooltip().is_none());

        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        rt.frame(0.02);
        let focused = rt
            .elements()
            .into_iter()
            .find(|element| element.focus_visible)
            .unwrap();
        assert_eq!(focused.key.as_deref(), Some("nav-runs"));
        assert_eq!(
            rt.help_tooltip().map(|(text, _)| text),
            focused.help.as_deref()
        );
    }
}

use super::*;
use rune::{Tx, text_input};

pub(super) fn view(s: &State, t: Theme, chrome: rune::ChromeInsets) -> El {
    let compact = s.compact();
    let side_room = (s.width - 550.).max(0.);
    let lw = if !compact && s.runs_open {
        s.runs_width.min(if s.configuration_open {
            side_room - 250.
        } else {
            side_room
        })
    } else {
        0.
    };
    let rw = if !compact && s.configuration_open {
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
                    a = a.child(timeline::view(s, t, s.width - 12.));
                }
                a
            }
        }
    } else {
        let mut middle = row().min_h(0.).grow(1.).child(analysis());
        if rw > 0. {
            middle = middle
                .child(split(t, false))
                .child(config().w(rw).min_w(rw).grow(0.));
        }
        let mut main = col().min_w(0.).min_h(0.).grow(1.).gap(GUTTER).child(middle);
        if s.display_run().is_some() && !s.shortcuts {
            main = main.child(timeline::view(s, t, s.width - lw - 3. * GUTTER));
        }
        let mut all = row().min_h(0.).grow(1.);
        if lw > 0. {
            all = all
                .child(runs().w(lw).min_w(lw).grow(0.))
                .child(split(t, true));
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
        .on_drop_hover(|s: &mut State, over, _| s.dragging = over)
        .child(header(s, t, chrome));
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
                    button(t, "dismiss", "Dismiss", false, false).on_press(|s: &mut State| {
                        s.archive_error = None;
                        s.notice = None;
                    }),
                ),
        );
    }
    root.child(body.px(GUTTER)).child(footer(s, t))
}

fn split(t: Theme, left: bool) -> El {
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
            (d.data + d.dx).clamp(222., 360.)
        } else {
            (d.data - d.dx).clamp(250., 380.)
        };
        if d.phase == Phase::Up {
            s.save_layout();
        }
    })
}

fn logo(t: Theme) -> El {
    let ring = |r: f32, from: usize, to: usize| {
        (from..=to)
            .map(|n| {
                let a = std::f32::consts::TAU * n as f32 / 64.;
                [14. + r * a.cos(), 14. + r * a.sin()]
            })
            .collect::<Vec<_>>()
    };
    let shape = Shape::new()
        .stroke(ring(10.5, 0, 54), 1.5, t.cyan)
        .stroke(ring(6., 33, 79), 1.3, t.cyan.alpha(0.68))
        .stroke(vec![[14., 14.], [24., 4.]], 1.5, t.cyan)
        .fill(ring(2.4, 0, 64), t.cyan)
        .stroke(vec![[0., 14.], [6., 14.]], 1.3, t.cyan)
        .stroke(vec![[14., 23.], [14., 28.]], 1.3, t.cyan);
    canvas(shape).key("workbench-logo").size(28., 28.)
}

fn header(s: &State, t: Theme, chrome: rune::ChromeInsets) -> El {
    let compact = s.compact();
    let runs = sidebar_button(
        t,
        "nav-runs",
        "Runs",
        "runs-dock",
        Dock::Runs,
        if compact {
            s.dock == Dock::Runs
        } else {
            s.runs_open
        },
    );
    let config = sidebar_button(
        t,
        "nav-config",
        if compact { "Config" } else { "Configuration" },
        "configuration-dock",
        Dock::Configuration,
        if compact {
            s.dock == Dock::Configuration
        } else {
            s.configuration_open
        },
    );
    let title = match &s.selection {
        Selection::Draft => i18n::tr("New analysis"),
        Selection::History(r) => format!("#{}   /   {}", r.entry.id, source_title(&r.entry.source)),
        Selection::Queued(i) => format!(
            "{} {:02}   /   {}",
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
        .gap(9.)
        .child(logo(t))
        .child(label(
            "GNSScope",
            TextStyle::new(17., 700.).tracking(-0.5),
            t.ink,
        ));
    if chrome.height > 0. {
        bar = bar.window_drag();
    }
    if !compact {
        bar = bar.child(el().w(6.)).child(runs.clone());
    }
    bar = bar.child(el().w(1.).h(20.).fill(t.border));
    if let Some(text) = badge {
        bar = bar.child(label(text, CAPTION, t.amber).key("source-type"));
    }
    bar = bar.child(
        literal(title, TextStyle::new(13., 600.), t.ink)
            .key("signal-heading")
            .truncate()
            .grow(1.)
            .min_w(0.),
    );
    if !compact && s.display_run().is_some() {
        bar = bar
            .child(button(t, "export", "Export CSV", false, false).on_press_tx(State::export_csv));
    }
    bar = bar.child(
        button(
            t,
            "commands",
            if s.shortcuts {
                "Close"
            } else if compact {
                "⌘ K"
            } else {
                "Commands   ⌘ K"
            },
            s.shortcuts,
            false,
        )
        .on_press_tx(State::toggle_commands),
    );
    if !compact {
        bar = bar.child(config.clone());
    }
    bar = bar.child(preferences_view::gear(t));
    let mut header = col()
        .key("workbench-header")
        .pt(chrome.top)
        .fill(t.panel)
        .child(bar);
    if compact {
        header = header.child(
            row()
                .px(12.)
                .pb(7.)
                .center_y()
                .gap(6.)
                .child(runs)
                .child(
                    button(
                        t,
                        "nav-analysis",
                        "Analysis",
                        s.dock == Dock::Analysis,
                        false,
                    )
                    .on_press(|s: &mut State| s.dock = Dock::Analysis),
                )
                .child(config)
                .child(el().grow(1.))
                .child(
                    button(t, "export", "CSV", false, s.display_run().is_none())
                        .on_press_tx(State::export_csv),
                ),
        );
    }
    header
}
fn tabs(s: &State, t: Theme, width: f32) -> El {
    let mut bar = row()
        .key("analysis-views")
        .flex_wrap()
        .center_y()
        .gap(2.)
        .px(4.)
        .fill(t.panel);
    for (page, key, title) in Page::ALL {
        let active = s.page == page && !s.transport.event_log;
        bar = bar.child(
            col()
                .key(key)
                .role("tab")
                .label(i18n::tr(title))
                .a11y_value(if active { "Selected" } else { "" })
                .focusable(true)
                .focus_ring(1., 1., t.cyan)
                .cursor(Cursor::Pointer)
                .hover(t.cyan.alpha(0.12))
                .fill(if active {
                    t.cyan.alpha(0.065)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    label(
                        title,
                        TextStyle::new(if width < 800. { 11.5 } else { 12.5 }, 600.),
                        if active { t.cyan } else { t.muted },
                    )
                    .px(if width < 800. { 6. } else { 10. })
                    .py(9.),
                )
                .child(
                    el().h(2.)
                        .w_full()
                        .fill(if active { t.cyan } else { Color::TRANSPARENT }),
                )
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
                    .focusable(true)
                    .cursor(Cursor::Pointer)
                    .px(7.)
                    .py(5.)
                    .radius(4.)
                    .fill(t.cyan.alpha(0.11))
                    .child(label(format!("G{prn:02}  ×"), MONO, t.cyan))
                    .on_press(|s: &mut State| s.focus_prn = None),
            );
        }
        bar = bar.child(
            button(t, "events-tab", "Event log", s.transport.event_log, false)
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
                    .on_press_tx(State::open_file),
            )
            .child(
                button(t, "configure-draft", "Configuration", false, false)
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
            button(t, "edit-copy", "Copy to draft", false, false).on_press(State::copy_to_draft),
        );
        if !matches!(s.selection, Selection::Queued(_)) && !s.busy() {
            actions = actions.child(
                button(t, "retry-analysis", "Run again", true, false).on_press(State::rerun),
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
            format!("Replay  #{} · {}", r.entry.id, r.entry.outcome.label()),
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
        .h(25.)
        .px(12.)
        .center_y()
        .gap(10.)
        .fill(t.panel)
        .child(dot(ink))
        .child(label(name, MONO, ink).key("run-status").role("status"));
    if s.width >= 760. {
        line = line
            .child(el().size(1., 13.).fill(t.border))
            .child(label("GPS  L1 C/A", MONO, t.ink))
            .child(label(
                format!("{:.3} Msps", settings.sample_rate_hz as f64 / 1e6),
                MONO,
                t.muted,
            ));
    }
    if let Some(r) = s.display_run()
        && let Some(e) = r.epochs.get(s.cursor())
    {
        let trk = e
            .telemetry
            .satellites
            .iter()
            .filter(|sv| sv.doppler.is_some())
            .count();
        if s.width > 920. {
            line = line.child(label(format!("{trk} tracked"), MONO, t.muted));
        }
        line = line.child(if let Some(p) = &e.telemetry.position {
            label(format!("{} used  ·  {}", p.used, p.kind), MONO, t.cyan)
        } else {
            label("No fix", MONO, t.quiet)
        });
        line = line.child(el().grow(1.));
        if s.width > 1140. {
            line = line.child(label(
                if matches!(s.displayed_source(), Some(Source::Demo)) {
                    "Simulated observations  ·  100 ms".to_string()
                } else if let Some(start) = s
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
        line = line
            .child(button(t, "resume-queue", "Start queue", true, false).on_press(State::next_job));
    } else if s.width > 950. {
        line = line.child(
            label(
                match s.ui.scheme {
                    crate::preferences::Scheme::Light => "Light",
                    crate::preferences::Scheme::Dark => "Dark",
                    crate::preferences::Scheme::System => "System",
                },
                MONO,
                t.cyan,
            )
            .key("theme")
            .role("button")
            .focusable(true)
            .cursor(Cursor::Pointer)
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
}
fn options(s: &State) -> Vec<(Action, &'static str, String)> {
    let mut items = vec![
        (Action::Settings, "Settings…", "⌘ ,".into()),
        (Action::Inspector, "Toggle configuration", "⌘ I".into()),
        (Action::Open, "Open IQ recording", "⌘ O".to_string()),
        (Action::New, "New analysis", "⌘ N".into()),
        (Action::Theme, "Switch light / dark theme", String::new()),
        (Action::Reset, "Restore default layout", String::new()),
        (
            Action::Focus,
            "Toggle distraction-free layout",
            String::new(),
        ),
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
            (Action::Export, "Export observations as CSV", "⌘ E".into()),
            (Action::Events, "View event log", "⇧ ← / →".into()),
        ]);
        for (i, (page, _, title)) in Page::ALL.iter().enumerate() {
            items.push((Action::Page(*page), title, format!("⌘ {}", i + 1)));
        }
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
        Action::Focus => {
            let open = !s.runs_open && !s.configuration_open;
            s.runs_open = open;
            s.configuration_open = open;
            s.save_layout();
        }
    }
}
fn commands(s: &State, t: Theme) -> El {
    let input = text_input(&s.command, BODY)
        .key("command-query")
        .label(i18n::tr("Command search"))
        .single_line()
        .padding(10.)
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
    let mut list = panel(t).gap(3.).child(input);
    let items = options(s);
    if items.is_empty() {
        list = list.child(label("No matching commands", BODY, t.muted).padding(12.));
    }
    for (i, (action, title, key)) in items.into_iter().enumerate() {
        list = list.child(
            row()
                .key(format!("action-{i}"))
                .role("button")
                .label(i18n::tr(title))
                .focusable(true)
                .cursor(Cursor::Pointer)
                .px(10.)
                .py(6.)
                .justify_between()
                .hover(t.cyan.alpha(0.1))
                .focus_ring(1., 0., t.cyan)
                .child(label(title, BODY, t.ink))
                .child(label(key, MONO, t.quiet))
                .on_press_tx(move |s: &mut State, tx| invoke(s, action, tx, t.light)),
        );
    }
    list
}

use super::*;
use crate::layout::{COMPACT_WIDTH, CONFIG_WIDTH, RUNS_WIDTH};
use crate::workspace::Side;
use rune::{Spring, Tx};

mod palette;
mod quick;

const SIDEBAR_MOTION: Spring = Spring::new(0.30, 0.);
const SIDEBAR_GRIP_WIDTH: f32 = 6.;
const PAGE_BAR_HEIGHT: f32 = CONTROL_SIZE + 2. * ITEM_GAP;
const SPLIT_MIN_WIDTH: f32 = 1000.;
const PANE_HEADER_HEIGHT: f32 = 28.;

pub(super) fn view(
    s: &State,
    t: Theme,
    cx: &Cx<State>,
    launching: bool,
    feedback: Option<ReplayFeedback>,
) -> El {
    // A layout read settles with Rune's first layout, before the state observer runs.
    let size = cx.layout_size("workbench");
    let window_width = size.map_or(s.width, |size| size[0]);
    // The layout read sees the incoming size before the observer records it.
    let resizing = size
        .zip(s.workbench_size)
        .is_some_and(|([w, h], [old_w, old_h])| (w - old_w).abs() > 0.5 || (h - old_h).abs() > 0.5);
    let compact = window_width < COMPACT_WIDTH;
    let (left, right) = s.docked_sidebar_widths(window_width);
    let timeline_width = window_width - left;
    let width = timeline_width - right;
    let t = Theme {
        content_width: width,
        ..t
    };
    let sidebar = Theme {
        border: t.separator,
        ..t
    };
    let guide = s.preview
        && s.records.is_empty()
        && matches!(s.selection, Selection::Latest)
        && !s.split()
        && s.display_run().is_some_and(|run| !run.epochs.is_empty());
    let runs = || {
        let tip = (!compact && guide).then(|| example_guide(s, sidebar, true));
        archive_view::view(s, sidebar, tip)
            .key("runs-dock")
            .fill(t.sidebar)
    };
    let config = || {
        let draft_visible = !compact && !s.experiments_open;
        let dock = Theme {
            content_width: if compact { window_width } else { right },
            ..sidebar
        };
        config_view::view(s, dock, draft_visible)
            .key("configuration-dock")
            .fill(t.sidebar)
    };
    let analysis = || {
        let mut center = col()
            .key("analysis-dock")
            .grow(1.)
            .min_w(0.)
            .min_h(0.)
            .fill(t.panel);
        if s.experiments_open {
            return center.child(comparison::experiments::view(s, t));
        }
        if let Some(data) = s.display_run().and_then(|run| run.components.as_deref()) {
            return center.child(scroll_pane(
                "component-scroll",
                component_view::view(s, data, t),
            ));
        }
        if let Some(data) = s.display_run().and_then(|run| run.l2c.as_deref()) {
            return center.child(scroll_pane("l2c-scroll", l2c_view::view(s, data, t)));
        }
        if let Some(cm) = s.display_run().and_then(|run| run.cm.as_deref()) {
            return center.child(scroll_pane("cm-scroll", cm_view::view(s, cm, t)));
        }
        if let Some(active) = s.research.panel {
            if s.display_run().is_some() {
                center = center.child(page_bar(s, t, width));
            }
            return center.child(research_view::view(s, t, active));
        }
        if s.display_run().is_none_or(|run| run.epochs.is_empty()) {
            return center.child(scroll_pane("empty-analysis", empty(s, t, right > 0., cx)));
        }
        center = center.child(page_bar(s, t, width));
        if !s.split() {
            if compact
                && guide
                && !s.transport.event_log
                && s.analysis(Side::Left).page == Page::Overview
            {
                center = center.child(example_guide(s, t, false));
            }
            return center.child(analysis_content(s, Side::Left, t, cx));
        }
        let paired = width >= SPLIT_MIN_WIDTH;
        let pane_theme = Theme {
            content_width: if paired { (width - 1.) / 2. } else { width },
            ..t
        };
        if paired {
            center.child(
                row()
                    .min_h(0.)
                    .grow(1.)
                    .child(analysis_pane(s, Side::Left, pane_theme, cx, true))
                    .child(el().w(1.).fill(t.separator))
                    .child(analysis_pane(s, Side::Right, pane_theme, cx, true)),
            )
        } else {
            center
                .child(pane_bar(s, s.active_side(), t, true))
                .child(analysis_pane(s, s.active_side(), pane_theme, cx, false))
        }
    };
    let mut body = match (compact, s.dock) {
        (true, Dock::Runs) => runs(),
        (true, Dock::Configuration) => config(),
        _ => {
            let mut upper = row()
                .key("analysis-row")
                .min_h(0.)
                .grow(1.)
                .child(analysis().clip_soft(0.));
            let mut panes = row().key("workbench-panes").min_h(0.).grow(1.);
            if !compact {
                panes = panes.child(sidebar_slot(s, t, true, left, runs));
                upper = upper.child(sidebar_slot(s, t, false, right, config));
            }
            let mut main = col()
                .key("workbench-main")
                .min_w(0.)
                .min_h(0.)
                .grow(1.)
                .motion(SIDEBAR_MOTION)
                .child(upper);
            if !s.experiments_open
                && s.display_run()
                    .is_some_and(|r| r.cm.is_none() && r.l2c.is_none() && r.components.is_none())
            {
                main = main.child(timeline::view(s, t, timeline_width));
            }
            panes.child(main)
        }
    };
    if s.dragging {
        body = body.border(2., t.cyan);
    }
    let mut root = col()
        .key("workbench")
        .w_full()
        .h_full()
        .fill(t.base)
        .on_layout::<State>(|s, [_, _, width, height]| {
            s.width = width;
            s.workbench_size = Some([width, height]);
            if width < COMPACT_WIDTH
                && s.dock != Dock::Runs
                && !matches!(
                    s.run_menu,
                    None | Some(RunMenu::Confirm { .. } | RunMenu::ClearDraft { .. })
                )
            {
                s.run_menu = None;
            }
        })
        // Even a file-type check on drag hover can wait for a disconnected
        // volume. The recording worker checks regular files after the drop.
        .on_drop_files(|s: &mut State, paths, tx| {
            s.dragging = false;
            if s.run_menu.is_some() || s.shortcuts {
                return;
            }
            s.launch = None;
            // A recording and its INI describe one input, in either order.
            let pair = (paths.len() == 2)
                .then(|| {
                    let recording = paths.iter().find(|p| {
                        p.extension().is_some_and(|e| {
                            e.eq_ignore_ascii_case("dat") || e.eq_ignore_ascii_case("ls4")
                        })
                    })?;
                    let ini = paths
                        .iter()
                        .find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ini")))?;
                    (recording.parent() == ini.parent() && recording.file_stem() == ini.file_stem())
                        .then_some(recording)
                })
                .flatten();
            if let Some(path) = pair.or_else(|| paths.first()) {
                s.choose_recording(path.clone(), tx);
            }
            if paths.len() > 1 && pair.is_none() {
                s.notice = Some(
                    "First file selected. Review its settings before adding another recording."
                        .into(),
                );
            }
        })
        .on_drop_hover(|s: &mut State, over, _| {
            s.launch = None;
            s.dragging = over && s.run_menu.is_none() && !s.shortcuts;
        })
        .child(header(s, t, cx.chrome_insets(), launching, window_width));
    if resizing {
        root = root.instant_changes();
    }
    for (message, error) in [
        (s.archive_error.as_deref(), true),
        (s.notice.as_deref().or(s.update_notice.as_deref()), false),
    ] {
        let Some(message) = message else { continue };
        let ink = if error { t.danger } else { t.cyan };
        let primary = error || s.archive_error.is_none();
        root = root.child(
            row()
                .center_y()
                .gap(8.)
                .px(12.)
                .fill(ink.alpha(0.07))
                .child(
                    label(message, UI_BODY, ink)
                        .grow(1.)
                        .min_w(0.)
                        .wrap()
                        .key(if primary {
                            "notice"
                        } else {
                            "secondary-notice"
                        })
                        .role("status"),
                )
                .child(
                    icon_button(
                        t,
                        if primary {
                            "dismiss"
                        } else {
                            "dismiss-secondary"
                        },
                        "Dismiss notice",
                        Icon::Close,
                        false,
                        false,
                    )
                    .on_press(move |s: &mut State| {
                        if error {
                            s.archive_error = None;
                        } else if s.notice.take().is_none() {
                            s.update_notice = None;
                        }
                    }),
                ),
        );
    }
    // An expanded chart traps focus. Keep the one replay action inside that scope.
    let chart = diagnostics::expanded(s, t, cx.chrome_insets().height);
    let strip = footer(
        s,
        t,
        window_width,
        timeline_width,
        feedback.filter(|_| chart.is_none()),
    );
    root = root.child(body).child(strip);
    if let Some(chart) = chart {
        root = root.child(if let Some(feedback) = feedback {
            chart
                .child(replay_feedback(feedback, t).pin(
                    Some(PANEL_INSET),
                    None,
                    Some(PANEL_INSET),
                    Some(0.),
                ))
                .pb(28.)
        } else {
            chart
        });
    }
    if s.shortcuts {
        root = root.child(palette::view(s, t, cx));
    }
    root
}

fn analysis_content(s: &State, side: Side, t: Theme, cx: &Cx<State>) -> El {
    if s.active_side() == side && s.transport.event_log {
        return timeline::events(s, t, cx);
    }
    let pane = &s.analysis(side);
    let stacked = t.stacked();
    let key = Page::ALL.iter().find(|p| p.0 == pane.page).unwrap().2;
    let charts = match pane.page {
        Page::Overview => {
            let height = cx.layout_size(key).map(|[_, height]| height);
            observations::view(pane, t, stacked, height)
        }
        Page::Observations => observations::table(pane, t),
        Page::Compare => section_stack(
            t,
            [comparison::view(s, t), diagnostics::view(pane, t, stacked)],
        ),
        _ => diagnostics::view(pane, t, stacked),
    };
    let page = scroll_pane(key, charts).min_w(0.).transition(t.enter(0.72));
    diagnostics::tracking_scroll(pane, page)
}

fn example_guide(s: &State, t: Theme, sidebar: bool) -> El {
    let text = s.ui.language.choose(
        "Simulated example. Drag the replay cursor to explore, or choose a recording to analyze.",
        "当前显示模拟示例。拖动回放游标查看数据，或选择录制文件开始分析。",
    );
    let help = literal(text, UI_DETAIL, t.muted)
        .key("example-guide-text")
        .wrap()
        .min_w(0.);
    let action = button(t, "example-choose-data", "Choose recording…", false, false)
        .on_press_tx(State::open_file);
    let content = if sidebar {
        col().padding(PANEL_INSET).child(help).child(action)
    } else {
        row()
            .center_y()
            .px(PANEL_INSET)
            .py(ITEM_GAP)
            .child(help.grow(1.))
            .child(action)
    };
    col()
        .key("example-guide")
        .child(content.gap(RELATED_GAP))
        .child(el().w_full().h(1.).fill(t.separator))
}

fn pane_selector(s: &State, side: Side, t: Theme, switcher: bool) -> El {
    let pane = s.analysis(side);
    let active = s.active_side() == side;
    let (key, title) = match side {
        Side::Left => ("activate-left-pane", "Activate left pane"),
        Side::Right => ("activate-right-pane", "Activate right pane"),
    };
    let page = Page::ALL.iter().find(|p| p.0 == pane.page).unwrap().2;
    let page = if active && s.transport.event_log {
        "Events"
    } else {
        page
    };
    let title_text = pane.focus_prn.map_or_else(
        || i18n::tr(page),
        |prn| format!("{} · G{prn:02}", i18n::tr(page)),
    );
    let ink = if active { t.ink } else { t.muted };
    // Wide panes have separate clipped headers. The compact switcher shares a track.
    let control = ButtonStyle::segment(active && !switcher)
        .row(t, false)
        .label(format!("{} · {title_text}", i18n::tr(title)))
        .help(i18n::tr(title))
        .help_delay(HELP_DELAY)
        .h(PANE_HEADER_HEIGHT)
        .min_w(0.)
        .px(RELATED_GAP)
        .gap(ITEM_GAP)
        .center_y()
        .child(
            match side {
                Side::Left => Icon::LeftDock,
                Side::Right => Icon::RightDock,
            }
            .draw(16., if active { t.cyan } else { ink }),
        )
        .child(literal(title_text, UI_BODY, ink).truncate());
    let control = activate_choice(control, move |s, _| s.activate_side(side));
    if switcher {
        controls::sliding(control, t, "analysis-pane-switcher", key, active).role("tab")
    } else {
        control.key(key).checked(active)
    }
}

fn pane_bar(s: &State, side: Side, t: Theme, switcher: bool) -> El {
    let close_key = match side {
        Side::Left => "close-left-pane",
        Side::Right => "close-right-pane",
    };
    let bar = row()
        .center_y()
        .pl(ITEM_GAP)
        .pr(PANEL_INSET)
        .gap(ITEM_GAP)
        .fill(t.chrome)
        .border_sides([0., 0., 1., 0.], t.separator);
    let bar = if switcher {
        // Keep the switcher's scoped selectors stable. Only the two tabs share
        // a Tab stop, so Clear and Close remain reachable independently.
        bar.key("analysis-pane-switcher")
            .child(
                row()
                    .role("tablist")
                    .label(s.ui.language.choose("Analysis panes", "分析分栏"))
                    .focus_group()
                    .center_y()
                    .gap(ITEM_GAP)
                    .min_w(0.)
                    .shrink()
                    .child(pane_selector(s, Side::Left, t, true).shrink())
                    .child(pane_selector(s, Side::Right, t, true).shrink()),
            )
            .child(el().grow(1.))
    } else {
        bar.child(pane_selector(s, side, t, false).grow(1.))
    };
    bar.children(s.analysis(side).focus_prn.map(|_| {
        icon_button(
            t,
            "pane-clear-prn",
            "Clear satellite focus",
            Icon::SingleTracking,
            true,
            false,
        )
        .on_press(move |s: &mut State| {
            s.navigate(|s| {
                s.activate_side(side);
                s.set_focus_prn(None);
            });
        })
    }))
    .child(
        icon_button(t, close_key, "Close pane", Icon::Close, false, false)
            .on_press(move |s: &mut State| s.close_side(side)),
    )
}

fn analysis_pane(s: &State, side: Side, t: Theme, cx: &Cx<State>, paired: bool) -> El {
    col()
        .key(side.key())
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .clip_soft(0.)
        .on_any_press(move |s: &mut State, button, p, _| {
            if paired
                && button == rune::PointerButton::Primary
                && s.context_menu.is_none()
                && s.run_menu.is_none()
                && (0. ..p.w).contains(&p.x)
                && (PANE_HEADER_HEIGHT..p.h).contains(&p.y)
            {
                s.activate_side(side);
            }
        })
        .on_focus_within_change(move |s: &mut State, within, tx| {
            if within && tx.by_keys() && s.context_menu.is_none() && s.run_menu.is_none() {
                s.activate_side(side);
            }
        })
        .children(paired.then(|| pane_bar(s, side, t, false)))
        .child(analysis_content(s, side, t, cx))
}

fn sidebar_slot(s: &State, t: Theme, left: bool, width: f32, pane: impl FnOnce() -> El) -> El {
    let (key, index) = if left {
        ("runs-slot", 0)
    } else {
        ("configuration-slot", 1)
    };
    let open = width > 0.;
    // As in Rune's SplitView, the slot springs while the pane keeps its layout width.
    // Pin to the inner edge so the viewport crops the pane at the outside window edge.
    let mut anchor = el()
        .key("sidebar-edge")
        .w(0.)
        .pin(
            (!left).then_some(0.),
            Some(0.),
            left.then_some(0.),
            Some(0.),
        )
        .frame_motion(SIDEBAR_MOTION);
    let mut slot = el()
        .key(key)
        .w(width)
        .min_w(width)
        .clip_soft(0.)
        .transition(Transition::none())
        .frame_motion(SIDEBAR_MOTION);
    let pane_width = if open {
        Some(width)
    } else {
        s.drawn_sidebar_widths[index]
    };
    if let Some(pane_width) = pane_width {
        let inset = if left { -pane_width } else { 0. };
        anchor = anchor.child(pane().instant_changes().w(pane_width).pin(
            Some(inset),
            Some(0.),
            None,
            Some(0.),
        ));
        anchor = anchor.child(
            el().key(if left {
                "runs-divider"
            } else {
                "configuration-divider"
            })
            .w(1.)
            .pin(Some(if left { -1. } else { 0. }), Some(0.), None, Some(0.))
            .fill(t.separator)
            .inert()
            .a11y_hidden()
            .transition(Transition::none()),
        );
    }
    if open {
        slot = slot.on_layout_tx(move |s: &mut State, _, tx| {
            s.drawn_sidebar_widths[index] = Some(width);
            tx.live_only();
        });
        if s.focus_layout.is_none() {
            anchor = anchor.child(sidebar_grip(t, left));
        }
    } else {
        slot = slot.inert().a11y_hidden();
        if pane_width.is_some() {
            // Retain the same subtree for a reversal, then release it once clipped away.
            slot = slot.on_drawn_layout_tx(move |s: &mut State, rect, tx| {
                if rect[2] <= 0.5 {
                    s.drawn_sidebar_widths[index] = None;
                } else {
                    tx.live_only();
                }
            });
        }
    }
    slot.child(anchor)
}

fn sidebar_grip(t: Theme, left: bool) -> El {
    el().key(if left {
        "resize-runs"
    } else {
        "resize-configuration"
    })
    .w(SIDEBAR_GRIP_WIDTH)
    .min_w(SIDEBAR_GRIP_WIDTH)
    .pin(
        Some(if left { -SIDEBAR_GRIP_WIDTH } else { 0. }),
        Some(0.),
        None,
        Some(0.),
    )
    .transition(Transition::none())
    .cursor(Cursor::ResizeColumn)
    // Paint only the seam while the whole strip remains draggable.
    .border_sides(
        if left {
            [0., 1., 0., 0.]
        } else {
            [0., 0., 0., 1.]
        },
        Color::TRANSPARENT,
    )
    .hover_border(t.cyan.alpha(0.55))
    .press_border(t.cyan)
    .on_drag(move |s: &mut State, d, tx| {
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
        tx.instant();
    })
}

fn logo() -> El {
    launch::logo().key("workbench-logo").size(28., 28.)
}

fn toolbar_rule(t: Theme) -> El {
    el().size(1., 15.).fill(t.separator)
}

fn experiments_title(s: &State) -> &'static str {
    if s.experiments_open {
        s.ui.language
            .choose("Close experiment comparison", "关闭实验对照")
    } else {
        s.ui.language.choose("Experiment comparison", "实验对照")
    }
}

fn toggle_experiments(s: &mut State, tx: &mut Tx) {
    s.shortcuts = false;
    s.dock = Dock::Analysis;
    s.experiments_open = !s.experiments_open;
    if tx.by_keys() {
        tx.focus_when_shown("experiments-toggle", true);
    } else {
        tx.blur();
    }
}

fn header(s: &State, t: Theme, chrome: rune::ChromeInsets, launching: bool, width: f32) -> El {
    let compact = width < COMPACT_WIDTH;
    // Keep the source badge, record identity and native window controls separate.
    let available = width - chrome.leading - chrome.trailing;
    let tight = available < 560.;
    // With three Windows caption buttons a 540 pt window leaves about 401 pt.
    // Keep the wordmark and run on separate lines inside the same drag band.
    let stacked = available < 460.;
    let secondary = (compact && s.dock != Dock::Analysis) || s.experiments_open;
    let tool = |button| controls::toolbar_icon(button, tight);
    let (runs_open, config_open) = s.visible_sidebars(compact);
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
    .help_keys([command_key('B')]);
    let runs = activate_button(runs, |s, _| s.toggle_sidebar(Dock::Runs));
    let config = icon_button(
        t,
        "nav-config",
        if config_open {
            "Hide inspector and configuration sidebar"
        } else {
            "Show inspector and configuration sidebar"
        },
        Icon::RightDock,
        config_open,
        false,
    )
    .expanded(config_open)
    .controls("configuration-dock")
    .help_keys([command_key('I')]);
    let config = activate_button(config, |s, _| s.toggle_sidebar(Dock::Configuration));
    let run_name = |id| {
        s.projects
            .run_name(id)
            .map(str::trim)
            .filter(|name| !name.is_empty())
    };
    let record = s.displayed_record_id();
    let title = match &s.selection {
        Selection::Draft => i18n::tr("New analysis"),
        Selection::Queued(i) => format!(
            "{} {:02} · {}",
            i18n::tr("Queued"),
            i + 1,
            s.displayed_source().map_or_else(String::new, source_title)
        ),
        Selection::Latest | Selection::History(_) => record.and_then(run_name).map_or_else(
            || {
                s.displayed_source()
                    .map_or_else(|| i18n::tr("Signal workbench"), source_title)
            },
            str::to_owned,
        ),
    };
    let badge = match s.displayed_source() {
        Some(Source::Demo) => Some("SIMULATED"),
        _ if s
            .display_run()
            .and_then(|run| run.epochs.get(s.cursor()))
            .is_some_and(|e| e.telemetry.simulated) =>
        {
            Some("SIMULATED")
        }
        Some(Source::Reference | Source::Zero) => Some("SYNTHETIC"),
        _ => None,
    };
    // Reserve the system controls' edge only in the title row, including at fractional DPI.
    let mut bar = row()
        .key("workbench-titlebar")
        // Make room for Back and Forward on the same frame as the first seek.
        .instant_changes()
        .h(TITLEBAR_HEIGHT)
        .pl(PANEL_INSET + chrome.leading)
        .pr(if tight { RELATED_GAP } else { PANEL_INSET } + chrome.trailing)
        .center_y()
        .gap(if tight {
            controls::TIGHT_GAP
        } else if compact {
            3.
        } else {
            ITEM_GAP
        })
        // Keep the slot laid out while the launch layer owns the visible mark.
        .child(
            logo()
                .min_w(28.)
                .layer_opacity(if launching { 0. } else { 1. }),
        );
    if chrome.height > 0. {
        bar = bar.window_drag();
    }
    let word =
        literal("GNSScope", if tight { NAV_ACTIVE } else { TITLE }, t.ink).key("workbench-name");
    let analysis_button = (compact && secondary).then(|| {
        tool(activate_button(
            icon_button(
                t,
                "nav-analysis",
                "Show analysis",
                Icon::Overview,
                false,
                false,
            ),
            |s, tx| {
                s.dock = Dock::Analysis;
                s.experiments_open = false;
                s.shortcuts = false;
                tx.return_focus("nav-runs", tx.by_keys());
            },
        ))
    });
    // The ID stays visible even when two long names truncate to the same text.
    let mut heading = row()
        .center_y()
        .gap(if tight { ITEM_GAP } else { RELATED_GAP })
        .min_w(0.);
    if let Some(id) = record {
        if s.history().is_some() {
            heading = heading.key(format!("replay-view-{id}"));
        }
        heading = heading.child(
            literal(format!("#{id}"), NAV_DETAIL, t.quiet)
                .key(format!("current-run-{id}"))
                .help(format!("#{id} · {title}"))
                .help_delay(HELP_DELAY),
        );
    }
    heading = heading.child(
        literal(
            &title,
            if stacked { NAV_DETAIL } else { NAV_ACTIVE },
            if stacked { t.muted } else { t.ink },
        )
        .key("signal-heading")
        .help(title)
        .help_delay(HELP_DELAY)
        .truncate_middle()
        .min_w(0.),
    );
    let badge = badge.map(|text| {
        // Leave room for both history arrows and a distinguishable file name.
        let caption = match text {
            "SIMULATED" if stacked || tight && record.is_some() => s.ui.language.choose("SIM", "模拟"),
            "SYNTHETIC" if stacked || tight && record.is_some() => s.ui.language.choose("SYN", "合成"),
            _ => text,
        };
        let mut badge = label(caption, SECTION, t.amber)
            .key("source-type")
            .label(i18n::tr(text))
            .px(if tight { 3. } else { 6. })
            .py(2.)
            .radius(CONTROL_RADIUS)
            .fill(t.amber.alpha(0.10));
        if matches!(s.displayed_source(), Some(Source::Demo)) {
            let detail = i18n::tr(
                "Example run · Eight GPS channels, with a G16 tracking interruption from 5.2 to 6.4 seconds.",
            );
            badge = badge
                .help(&detail)
                .description(detail)
                .help_delay(HELP_DELAY);
        } else if caption != text {
            badge = badge.help(i18n::tr(text)).help_delay(HELP_DELAY);
        }
        badge
    });
    if stacked {
        bar = bar
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .px(ITEM_GAP)
                    .child(row().center_y().gap(ITEM_GAP).child(word).children(badge))
                    .child(heading),
            )
            .child(tool(runs))
            .children(analysis_button);
    } else {
        // Align the sidebar toggle with the chart when the dock is visible.
        let (left, _) = s.docked_sidebar_widths(width);
        let room = left - chrome.leading - PANEL_INSET - CONTROL_SIZE * 2. - ITEM_GAP * 3.;
        bar = bar
            .child(
                row()
                    .min_w(room.max(0.))
                    .pr(ITEM_GAP)
                    .center_y()
                    .child(word),
            )
            .child(tool(runs))
            .children(analysis_button)
            .child(
                heading
                    .pl(if compact { ITEM_GAP } else { PANEL_INSET })
                    .grow(1.)
                    .children(badge),
            );
    }
    // CM, L2C and L5 provide a named CSV action beside their diagnostics.
    let analysis = s.display_run().filter(|run| {
        !secondary && run.cm.is_none() && run.l2c.is_none() && run.components.is_none()
    });
    if analysis.is_some() && (s.can_navigate(false) || s.can_navigate(true)) {
        bar = bar
            .child(tool(history_button(s, t, false)))
            .child(tool(history_button(s, t, true)));
    }
    if !tight
        && s.page == Page::Observations
        && !s.transport.event_log
        && s.research.panel.is_none()
        && analysis.is_some_and(|run| !run.epochs.is_empty())
    {
        bar = bar.child(activate_button(
            icon_button(t, "export", "Export CSV", Icon::Export, false, false)
                .help_keys([command_key('E')]),
            State::export_csv,
        ));
    }
    let experiments = activate_button(
        icon_button(
            t,
            "experiments-toggle",
            experiments_title(s),
            Icon::Compare,
            s.experiments_open,
            false,
        )
        .checked(s.experiments_open)
        .controls("experiments-scroll"),
        toggle_experiments,
    );
    let commands = icon_button(
        t,
        "commands",
        "Commands",
        Icon::Commands,
        s.shortcuts,
        false,
    )
    .expanded(s.shortcuts)
    .controls("command-palette")
    .help_keys([command_key('K')]);
    let commands = activate_button(commands, State::toggle_commands);
    let exit_focus = s.focus_layout.as_ref().map(|_| {
        tool(activate_button(
            icon_button(
                t,
                "focus-layout",
                s.focus_layout_action(),
                Icon::Focus,
                true,
                false,
            )
            .checked(true),
            |s, _| s.toggle_focus_layout(),
        ))
    });
    col()
        .key("workbench-header")
        .pt(chrome.top)
        .fill(t.chrome)
        .border_sides([0., 0., 1., 0.], t.separator)
        .child(
            bar.child(tool(experiments))
                .child(tool(commands))
                .child(toolbar_rule(t))
                .child(tool(config))
                .children(exit_focus)
                .child(tool(preferences_view::gear(t))),
        )
}

fn history_button(s: &State, t: Theme, forward: bool) -> El {
    let (key, title, icon, shortcut) = if forward {
        ("navigation-forward", "Go forward", Icon::Forward, ']')
    } else {
        ("navigation-back", "Go back", Icon::Back, '[')
    };
    activate_button(
        icon_button(t, key, title, icon, false, !s.can_navigate(forward))
            .help_keys([command_key(shortcut)]),
        move |s, _| s.navigate_history(forward),
    )
}

fn page_bar(s: &State, t: Theme, width: f32) -> El {
    let mut bar = row()
        .key("analysis-views")
        .min_h(PAGE_BAR_HEIGHT)
        .flex_wrap()
        .center_y()
        .px(PANEL_INSET)
        .py(ITEM_GAP)
        .fill(t.panel)
        .border_sides([0., 0., 1., 0.], t.separator);
    let room = width - 2. * PANEL_INSET;
    let chinese = s.ui.language == crate::preferences::Language::Chinese;
    let icons = room >= 900. || (chinese && room >= 500.);
    let padding = if room < 620. {
        if chinese { 6. } else { ITEM_GAP }
    } else if room < 664. {
        RELATED_GAP
    } else {
        10.
    };
    // Keep a single weight so changing the active English tab cannot move its neighbors.
    let style = if !chinese && room < 620. {
        TextStyle::new(11.5, 440.).lh(16.)
    } else {
        NAV_LABEL
    };
    let mut tabs = segment_bar(t)
        .key("analysis-tabs")
        .role("tablist")
        .label(s.ui.language.choose("Analysis pages", "分析页面"))
        .min_w(0.)
        .flex_wrap();
    for (page, key, title) in Page::ALL {
        let active = s.page == page && !s.transport.event_log;
        let control = controls::segment_target(t)
            .role("tab")
            .label(i18n::tr(title))
            .a11y_value(if active {
                i18n::tr("Selected")
            } else {
                String::new()
            })
            .px(padding)
            .children(
                icons.then(|| Icon::page(page).draw(15., if active { t.cyan } else { t.muted })),
            )
            .child(label(title, style, if active { t.ink } else { t.muted }).group_color(t.ink));
        let control = controls::sliding(control, t, "analysis-tabs", key, active);
        tabs = tabs.child(
            activate_choice(control, move |s, _| s.choose_page(page)).on_secondary_press(
                move |s: &mut State, point, tx| {
                    ContextMenu::page(s, point, page, key, tx);
                },
            ),
        );
    }
    bar = bar.child(tabs);
    if width >= 920. {
        bar = bar.child(el().grow(1.));
        if let Some(prn) = s.focus_prn {
            bar = bar.child(
                ButtonStyle::Secondary
                    .row(t, false)
                    .key("clear-prn")
                    .label(format!("{} G{prn:02}", i18n::tr("Clear satellite focus")))
                    .help(i18n::tr("Clear satellite focus"))
                    .help_delay(HELP_DELAY)
                    .px(RELATED_GAP)
                    .h(CONTROL_SIZE)
                    .gap(ITEM_GAP)
                    .center_y()
                    .child(label(format!("G{prn:02}"), MONO, satellite_color(prn, t)))
                    .child(Icon::Close.draw(16., t.muted))
                    .on_press(|s: &mut State| s.set_focus_prn(None)),
            );
        }
    }
    bar
}
fn empty(s: &State, t: Theme, configuration_visible: bool, cx: &Cx<State>) -> El {
    let lang = s.ui.language;
    let no_observations = lang.choose(
        "No observations are available. Select another run or use Run again to reprocess the recording.",
        "没有可查看的观测量。请选择其他任务，或使用「重新运行」再次处理录制文件。",
    );
    let select_run = lang.choose(
        "No observations are available. Select another run or start a new analysis.",
        "没有可查看的观测量。请选择其他任务，或新建分析。",
    );
    let can_retry = !s.busy() && s.displayed_source().is_some();
    let retry_hint = if can_retry {
        no_observations
    } else {
        select_run
    };
    let (title, detail, hint) = match &s.selection {
        Selection::Queued(i) => (
            "Waiting in queue",
            Some(i18n::display(format!(
                "Position {} · This configuration is frozen. Copy it to edit a new analysis.",
                i + 1
            ))),
            lang.choose(
                "Observations will appear after processing starts.",
                "任务开始处理后将显示观测量。",
            ),
        ),
        Selection::Draft => {
            let height = cx.layout_size("empty-analysis").map_or(0., |[_, h]| h);
            return draft::view(s, t, configuration_visible, height);
        }
        Selection::History(r) => (
            r.entry.outcome.label(),
            Some(i18n::display(r.entry.message.clone().unwrap_or_else(
                || format!("{} samples processed", r.entry.samples),
            ))),
            retry_hint,
        ),
        Selection::Latest => match &s.status {
            Status::Error(error) => (
                "Analysis failed",
                Some(i18n::display(error.clone())),
                retry_hint,
            ),
            Status::Cancelled => (
                "Analysis cancelled",
                Some(i18n::display(format!("{} samples processed", s.processed))),
                retry_hint,
            ),
            Status::Running => (
                "Processing samples",
                Some(i18n::display(format!(
                    "{} / {} samples",
                    s.processed, s.total_samples
                ))),
                lang.choose(
                    "Wait for the first observations to appear.",
                    "请等待首批观测量生成。",
                ),
            ),
            _ => ("No observations", None, retry_hint),
        },
    };
    let mut hero = panel()
        .py(GROUP_GAP)
        .child(label(title, TextStyle::new(20., 560.), t.ink));
    if let Some(detail) = detail {
        hero = hero.child(literal(detail, UI_BODY, t.muted).wrap());
    }
    let hint = if s.shown_settings().components() {
        if s.shown_settings().bds() {
            lang.choose("BeiDou B1I · D1 / D2 · BDT", "北斗 B1I · D1 / D2 · 北斗时")
        } else {
            "GPS L1C · L1CD / L1CP · CNAV-2"
        }
    } else if s.shown_settings().l5() {
        lang.choose(
            "GPS-L5 · Q5 pilot / I5 data · File time",
            "GPS-L5 · Q5 导频 / I5 数据 · 录制时间",
        )
    } else if s.shown_settings().l2c() {
        lang.choose(
            "GPS-L2C · Full recording · Broadcast CNAV only",
            "GPS-L2C · 整段录制 · 仅用广播 CNAV",
        )
    } else if s.shown_settings().cm() {
        lang.choose(
            "Single-satellite CM preview · Full recording",
            "单星 CM 预览 · 整段录制",
        )
    } else {
        hint
    };
    if matches!(s.selection, Selection::Latest)
        && let Some((count, status)) = s.cm_progress
    {
        hero = hero.child(
            literal(
                format!(
                    "GPS L2C CM · G{:02}   {}   ·   {} {}",
                    s.active_settings.prn,
                    cm_view::status(s, status),
                    count,
                    lang.choose("epochs", "历元")
                ),
                MONO,
                t.cyan,
            )
            .key("cm-progress"),
        );
    }
    hero = hero.child(
        literal(hint, UI_BODY, t.muted)
            .wrap()
            .key("empty-analysis-hint"),
    );
    if !configuration_visible {
        let mut actions = row().gap(RELATED_GAP).flex_wrap().child(
            icon_button(t, "edit-copy", "Copy to draft", Icon::Copy, false, false)
                .on_press(State::copy_to_draft),
        );
        if !matches!(s.selection, Selection::Queued(_)) && can_retry {
            actions = actions.child(
                icon_button(t, "retry-analysis", "Run again", Icon::Reset, false, false)
                    .on_press(State::rerun),
            );
        }
        hero = hero.child(actions);
    }
    hero
}
fn replay_feedback(feedback: ReplayFeedback, t: Theme) -> El {
    let id = feedback.id();
    let (title, ink) = feedback.status(t);
    let (key, action, icon) = match feedback {
        ReplayFeedback::Loading(_) => (
            format!("replay-cancel-{id}"),
            "Cancel loading replay",
            Icon::Close,
        ),
        ReplayFeedback::Failed(_) => (
            format!("replay-retry-{id}"),
            "Retry loading replay",
            Icon::Reset,
        ),
    };
    let help = format!("{} #{id}", i18n::tr(action));
    let button = icon_button(t, key, action, icon, false, false)
        .label(&help)
        .help(help)
        .help_keys([i18n::tr("Space")])
        .help_above()
        .keyboard_focus_only()
        .preserve_focus_on_press(true);
    let button = activate_button(button, move |s, _| {
        if ReplayFeedback::current(s) == Some(feedback) {
            match feedback {
                ReplayFeedback::Loading(_) => s.cancel_replay(),
                ReplayFeedback::Failed(_) => s.open_replay(id),
            }
        }
    });
    let status = literal(format!("{} #{id}", i18n::tr(title)), UI_DETAIL, ink)
        .key(format!("replay-status-{id}"))
        .role("status")
        .min_w(0.)
        .truncate();
    row()
        .center_y()
        .gap(ITEM_GAP)
        .min_w(0.)
        .h(28.)
        .child(el().size(1., 13.).fill(t.separator))
        .child(status)
        .child(button)
}

fn footer(
    s: &State,
    t: Theme,
    window_width: f32,
    timeline_width: f32,
    feedback: Option<ReplayFeedback>,
) -> El {
    let (name, ink, emphasize) = if s.busy() {
        let ratio = 100. * s.processed as f64 / s.total_samples.max(1) as f64;
        let (status, color) = if s.stopping() {
            ("Stopping", t.amber)
        } else if s.paused {
            ("Paused", t.amber)
        } else {
            ("Processing", t.cyan)
        };
        (format!("{}  {ratio:.1}%", i18n::tr(status)), color, true)
    } else if matches!(s.selection, Selection::Draft) {
        ("Draft".into(), t.quiet, false)
    } else if let Some(r) = s.history() {
        (
            format!(
                "{} · {}",
                i18n::tr("Replay"),
                i18n::tr(r.entry.outcome.label())
            ),
            archive_view::outcome_ink(r.entry.outcome, t),
            r.entry.outcome == crate::Outcome::Failed,
        )
    } else if matches!(s.selection, Selection::Queued(_)) {
        ("Queued".into(), t.amber, false)
    } else {
        match &s.status {
            Status::Ready => ("Preview".into(), t.cyan, false),
            Status::Cancelled => ("Cancelled".into(), t.amber, false),
            Status::Error(_) => ("Failed".into(), t.danger, true),
            _ => ("Complete".into(), t.cyan, false),
        }
    };
    let settings = s.shown_settings();
    let mut line = row()
        .key("status-strip")
        .h(28.)
        .px(PANEL_INSET)
        .center_y()
        .gap(RELATED_GAP)
        .fill(t.chrome)
        .border_sides([1., 0., 0., 0.], t.separator)
        .child(dot(ink).key("run-status-dot"))
        .child(
            label(name, NAV_DETAIL, if emphasize { ink } else { t.muted })
                .key("run-status")
                .role("status"),
        );
    // During selection or reset these may still be the previous file's values.
    let waiting = matches!(s.selection, Selection::Draft) && s.waiting_for_recording();
    if !waiting && window_width >= 760. && (feedback.is_none() || window_width >= 960.) {
        line = line
            .child(el().size(1., 13.).fill(t.separator))
            .child(literal(settings.signal.title(), UI_DETAIL, t.ink).key("run-signal"))
            .child(
                label(
                    format!("{:.3} Msps", settings.sample_rate_hz as f64 / 1e6),
                    MONO,
                    t.muted,
                )
                .key("run-sample-rate"),
            );
    }
    if let Some(r) = s.display_run()
        && let Some(e) = r.epochs.get(s.cursor())
    {
        if window_width > 920.
            && (feedback.is_none() || window_width >= 1120.)
            && let Some(tracked) = locked::count(&e.telemetry.satellites)
        {
            line = line.child(
                label(format!("{tracked} tracked"), MONO, t.muted).key("locked-satellite-count"),
            );
        }
        let fix = if let Some(p) = &e.telemetry.position {
            let detail = if matches!(s.displayed_source(), Some(Source::Demo)) {
                format!("{} {}", p.used, s.ui.language.choose("used", "参与定位"))
            } else {
                format!("{} used  ·  {}", p.used, p.kind)
            };
            label(detail, NAV_DETAIL, t.muted)
        } else {
            label("No fix", UI_DETAIL, t.muted)
        };
        line = line.child(fix.min_w(0.).truncate());
        line = line.child(el().grow(1.));
        if let Some(feedback) = feedback {
            line = line.child(replay_feedback(feedback, t));
        } else if window_width > 1140. && !matches!(s.displayed_source(), Some(Source::Demo)) {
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
        if let Some(feedback) = feedback {
            line = line.child(replay_feedback(feedback, t));
        }
    }
    if !s.busy() && !s.queue.is_empty() {
        line = line.child(
            icon_button(t, "resume-queue", "Start queue", Icon::Play, false, false)
                .help_above()
                .on_press(State::next_job),
        );
    } else if timeline_width < timeline::NARROW_CONTROLS_WIDTH
        && settings.l1ca()
        && (window_width >= COMPACT_WIDTH || s.dock == Dock::Analysis)
        && !s.experiments_open
        && s.busy()
        && matches!(s.selection, Selection::Latest)
        && s.display_run().is_some()
    {
        line = line.child(timeline::follow_button(s, t).help_above());
    } else if window_width > 950. {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Settings,
    Experiments,
    Inspector,
    Quick,
    Page(Page),
    New,
    Open,
    Theme,
    Reset,
    Export,
    ExportKeyed,
    Events,
    Demo,
    Focus,
    SavePersonalLayout,
    RestorePersonalLayout,
    Split,
    Annotations,
    Presets,
}
impl Action {
    fn symbol(self) -> Icon {
        match self {
            Self::Settings => Icon::Settings,
            Self::Experiments => Icon::Compare,
            Self::Inspector => Icon::RightDock,
            Self::Quick => Icon::Follow,
            Self::Page(page) => Icon::page(page),
            Self::Open => Icon::Folder,
            Self::New => Icon::Plus,
            Self::Theme => Icon::Theme,
            Self::Reset => Icon::Reset,
            Self::Focus => Icon::Focus,
            Self::SavePersonalLayout => Icon::SaveLayout,
            Self::RestorePersonalLayout => Icon::Reset,
            Self::Export | Self::ExportKeyed => Icon::Export,
            Self::Events => Icon::Events,
            Self::Demo => Icon::Signal,
            Self::Split => Icon::Split,
            Self::Annotations => Icon::Note,
            Self::Presets => Icon::SaveLayout,
        }
    }
}
fn options(s: &State) -> Vec<(Action, &'static str, String)> {
    let mut items = Vec::new();
    let run = s.display_run();
    let analysis = run.is_some_and(|r| r.l2c.is_none() && r.cm.is_none() && !r.epochs.is_empty());
    if analysis {
        items.push((
            Action::Split,
            if s.split() {
                "Close other pane"
            } else {
                "Split analysis"
            },
            command_key('\\'),
        ));
    }
    items.push((Action::Focus, s.focus_layout_action(), String::new()));
    if run.is_some_and(|r| r.l2c.is_some() || r.components.is_some()) {
        if !s.busy() || !matches!(s.selection, Selection::Latest) {
            items.push((
                Action::Export,
                if s.shown_settings().components() {
                    s.shown_settings().component_export_title(s.ui.language)
                } else if s.shown_settings().l5() {
                    s.ui.language
                        .choose("Export GPS-L5 epochs", "导出 GPS-L5 历元")
                } else {
                    s.ui.language
                        .choose("Export GPS-L2C epochs", "导出 GPS-L2C 历元")
                },
                command_key('E'),
            ));
        }
    } else if run.is_some_and(|r| r.cm.is_some()) {
        items.push((
            Action::Export,
            s.ui.language
                .choose("Export L2C CM diagnostics", "导出 L2C CM 诊断"),
            command_key('E'),
        ));
    } else if analysis {
        items.extend([
            (
                Action::Export,
                "Export observations as CSV",
                command_key('E'),
            ),
            (
                Action::ExportKeyed,
                s.ui.language
                    .choose("Export CSV with signal keys", "导出带信号标识的 CSV"),
                String::new(),
            ),
            (Action::Events, "View event log", String::new()),
        ]);
    }
    if s.completed_run_id().is_some() && s.shown_settings().l1ca() {
        items.push((Action::Annotations, "Annotations", String::new()));
    }
    items.push((Action::Experiments, experiments_title(s), String::new()));
    items.extend([
        (Action::Open, "Open recording", command_key('O')),
        (Action::New, "New analysis", command_key('N')),
    ]);
    if !s.busy() {
        items.push((
            Action::Demo,
            "Show simulated receiver example",
            String::new(),
        ));
    }
    if analysis {
        for (i, (page, _, title)) in Page::ALL.iter().enumerate() {
            items.push((Action::Page(*page), title, command_key(i + 1)));
        }
    }
    items.extend([
        (Action::Settings, "Settings…", command_key(',')),
        (
            Action::Inspector,
            "Toggle inspector and configuration",
            command_key('I'),
        ),
        (Action::Theme, "Switch light / dark theme", String::new()),
        (Action::Reset, "Restore default layout", String::new()),
    ]);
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
    if s.shown_settings().l1ca() {
        items.push((Action::Presets, "Workspace presets", String::new()));
    }
    let query = s.command.text.to_lowercase();
    let query = query.trim();
    items.retain(|(action, title, _)| {
        title.to_lowercase().contains(query)
            || matches!(action, Action::Experiments)
                && ("experiments".contains(query) || "实验对照".contains(query))
            || i18n::translated(s.ui.language, title)
                .to_lowercase()
                .contains(query)
            || matches!(action, Action::Inspector)
                && ("toggle configuration".contains(query)
                    || i18n::translated(s.ui.language, "Toggle configuration").contains(query))
    });
    items
}
fn invoke(s: &mut State, action: Action, tx: &mut Tx, light: bool) {
    if matches!(
        action,
        Action::Page(_) | Action::Events | Action::Split | Action::Annotations | Action::Presets
    ) {
        s.experiments_open = false;
        s.dock = Dock::Analysis;
        s.close_research();
    }
    if !matches!(action, Action::Quick) {
        s.shortcuts = false;
    }
    match action {
        Action::Settings => s.open_preferences(),
        Action::Experiments => toggle_experiments(s, tx),
        Action::Inspector => s.toggle_sidebar(Dock::Configuration),
        Action::Quick => {
            if let Some(Ok(jump)) = quick::resolve(s) {
                jump.apply(s);
            }
        }
        Action::Page(page) => s.choose_page(page),
        Action::New => s.new_analysis(tx),
        Action::Open => s.open_file(tx),
        Action::Theme => s.toggle_theme(light),
        Action::Reset => s.reset_layout(),
        Action::Export => s.export_csv(tx),
        Action::ExportKeyed => s.export_with_signal(tx),
        Action::Demo => s.show_example(),
        Action::Events => s.set_event_log(true),
        Action::Focus => s.toggle_focus_layout(),
        Action::SavePersonalLayout => s.save_personal_layout(),
        Action::RestorePersonalLayout => s.restore_personal_layout(),
        Action::Split => s.toggle_split(),
        Action::Annotations => s.show_research(crate::research::Panel::Notes),
        Action::Presets => s.show_research(crate::research::Panel::Presets),
    }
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
        press(rt, key);
        rt.frame(0.2);
    }

    fn press(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..45 {
            rt.frame(1. / 60.);
        }
    }

    fn near(actual: f32, expected: f32) {
        assert!((actual - expected).abs() <= 1., "{actual} vs {expected}");
    }

    #[test]
    fn experiments_keyboard_returns_to_the_same_compare_view() {
        let mut s = State::default();
        s.show_example();
        s.choose_page(Page::Compare);
        s.set_focus_prn(Some(16));
        let cursor = s.cursor();
        let mut rt = Runtime::new(s, super::super::view, (1568., 900.), Env::default());
        rt.on_key = Some(crate::actions::on_key);
        rt.frame(0.);
        let send = |rt: &mut Runtime<State>, key| {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(0.2);
        };
        rt.update(|_, tx| tx.focus("experiments-toggle", true));
        rt.frame(0.2);
        send(&mut rt, Key::Text(" ".into()));
        assert!(rt.find("experiments-scroll").is_some());
        assert!(rt.find("timeline-panel").is_none() && rt.find("analysis-views").is_none());
        rt.update(|_, tx| tx.blur());
        rt.frame(0.2);
        for key in [
            Key::Home,
            Key::Right,
            Key::Command('\\'),
            Key::Text(" ".into()),
        ] {
            send(&mut rt, key);
        }
        assert!(!rt.state.transport.playing && !rt.state.split());
        rt.update(|_, tx| tx.focus("experiments-search", true));
        rt.frame(0.2);
        send(&mut rt, Key::Command('1'));
        send(&mut rt, Key::Escape);
        assert!(rt.state.experiments_open);
        assert_ne!(rt.presented_focus_key(), Some("experiments-search"));
        send(&mut rt, Key::Escape);
        assert_eq!(rt.presented_focus_key(), Some("experiments-toggle"));
        assert!(rt.find("compare-table-panel").is_some() && rt.find("timeline-panel").is_some());
        assert_eq!(
            (rt.state.page, rt.state.focus_prn, rt.state.cursor()),
            (Page::Compare, Some(16), cursor)
        );
    }

    #[test]
    fn experiments_command_without_records_and_return_to_the_named_analysis() {
        let mut s = State::default();
        s.ui.language = Language::Chinese;
        let mut rt = Runtime::new(s, super::super::view, (540., 520.), Env::default());
        rt.frame(0.2);
        assert_eq!(
            element(&rt, "experiments-toggle").help.as_deref(),
            Some("实验对照")
        );
        tap(&mut rt, "commands");
        rt.update(|s, _| s.command = rune::TextEdit::new("实验对照"));
        rt.frame(0.2);
        tap(&mut rt, "command-experiments");
        assert!(rt.find("experiments-search").is_some());
        assert!(!rt.state.shortcuts);
        rt.update(|s, _| {
            s.show_example();
            s.latest_record = Some(42);
            s.projects.catalog.details.entry(42).or_default().name = "Trial A".into();
            s.save_workspace();
        });
        settle(&mut rt);
        assert!(!rt.state.experiments_open);
        assert_eq!(
            element(&rt, "signal-heading").text.as_deref(),
            Some("Trial A")
        );
        assert_eq!(element(&rt, "current-run-42").text.as_deref(), Some("#42"));
        tap(&mut rt, "experiments-toggle");
        assert!(rt.find("current-run-42").is_some() && rt.find("experiments-scroll").is_some());
        tap(&mut rt, "nav-analysis");
        assert!(rt.find("timeline-panel").is_some() && !rt.state.experiments_open);
    }

    #[test]
    fn l2c_draft_and_replay_use_independent_controls() {
        for (lang, size) in [
            (Language::Chinese, (540., 520.)),
            (Language::English, (1568., 900.)),
        ] {
            let mut state = State {
                width: size.0,
                ..Default::default()
            };
            state.ui.language = lang;
            state.open_draft();
            let mut rt = Runtime::new(state, super::super::view, size, Env::default());
            rt.frame(0.2);
            tap(&mut rt, "signal-l2c");
            assert!(rt.state.draft.settings().unwrap().l2c());
            assert!(rt.find("l2c-configuration").is_some());
            rt.update(|s, _| {
                s.active_settings = s.draft.settings().unwrap();
                s.selection = Selection::Latest;
                s.dock = Dock::Analysis;
                s.run = Some(crate::l2c::tests::fixture());
                s.selected = 1;
            });
            settle(&mut rt);
            for key in [
                "l2c-position",
                "l2c-velocity",
                "l2c-time",
                "l2c-utc",
                "l2c-dop",
                "l2c-g28",
                "l2c-export",
            ] {
                assert!(!element(&rt, key).text_cut, "{key}");
            }
            assert!(rt.find("timeline-panel").is_none() && rt.find("cm-diagnostics").is_none());
            assert!(rt.find("export").is_none() && rt.find("split-analysis").is_none());
            tap(&mut rt, "l2c-prev");
            assert_eq!(rt.state.cursor(), 0);
            tap(&mut rt, "l2c-next");
            assert_eq!(rt.state.cursor(), 1);
            tap(&mut rt, "experiments-toggle");
            assert!(rt.find("experiments-scroll").is_some() && rt.find("l2c-scroll").is_none());
            tap(&mut rt, "experiments-toggle");
            assert!(rt.find("l2c-scroll").is_some());
            assert_eq!(rt.state.cursor(), 1);
        }
    }

    fn demo_entry(id: i64, outcome: crate::Outcome) -> crate::Record {
        crate::Record {
            id,
            source: Source::Demo,
            settings: crate::demo::settings(),
            outcome,
            started_at: 0,
            samples: 1,
            scans: 0,
            detected: false,
            message: None,
        }
    }

    #[test]
    fn status_cues_follow_the_selected_record_after_background_processing() {
        use crate::{Outcome, Replay};
        for outcome in [Outcome::Complete, Outcome::Failed, Outcome::Cancelled] {
            let mut state = State::default();
            state.ui.language = Language::English;
            state.selection = Selection::History(Box::new(Replay {
                entry: demo_entry(42, outcome),
                data: (outcome == Outcome::Complete).then(crate::demo::run),
                cursor: 0,
            }));
            state.status = Status::Running;
            let t = theme(state.ui, true);
            let mut rt = Runtime::new(state, super::super::view, (1568., 900.), Env::new(true, 1.));
            rt.frame(0.2);
            assert_eq!(element(&rt, "run-status-dot").fill, t.cyan);
            rt.update(|s, _| s.paused = true);
            settle(&mut rt);
            assert_eq!(element(&rt, "run-status-dot").fill, t.amber);
            rt.update(|s, _| {
                s.paused = false;
                s.status = Status::Error("Background job failed".into());
            });
            settle(&mut rt);
            let status = element(&rt, "run-status");
            assert_eq!(
                status.text.unwrap(),
                format!("Replay · {}", outcome.label())
            );
            assert_eq!(
                element(&rt, "run-status-dot").fill,
                archive_view::outcome_ink(outcome, t)
            );
            assert_eq!(
                status.text_color,
                Some(if outcome == Outcome::Failed {
                    t.danger
                } else {
                    t.muted
                })
            );
        }
    }

    #[test]
    fn replay_feedback_survives_hidden_history_and_keeps_analysis_interactive() {
        use crate::archive::{Archive, Outcome, test_directory};
        // Queue worker wakeups on a separate, unpumped handle so the Runtime can
        // inspect the pending frame without sleeps or a race against SQLite.
        let app = rune::App::new(rune::AppSpec::new(
            "Replay test",
            (540., 520.),
            State::default,
            super::super::view,
        ));
        for (language, size, retry, cancel) in [
            (
                Language::English,
                (1568., 900.),
                "Retry loading replay #42",
                "Cancel loading replay #42",
            ),
            (
                Language::Chinese,
                (540., 520.),
                "重新加载回放 #42",
                "取消加载回放 #42",
            ),
        ] {
            let mut state = State::default();
            state.ui.language = language;
            state.show_example();
            state.handle = Some(app.handle());
            state.runs_open = true;
            state.records = [42, 43]
                .map(|id| demo_entry(id, Outcome::Complete))
                .to_vec();
            // Missing library forces a scheduling failure on the first request.
            state.open_replay(42);
            let mut rt = Runtime::new(state, super::super::view, size, Env::default());
            rt.on_key = Some(crate::actions::on_key);
            rt.frame(0.);
            let analysis = element(&rt, "analysis-dock").rect;
            let button = element(&rt, "replay-retry-42");
            let retry_help = button.help.unwrap();
            assert!(retry_help.contains(retry));
            assert!(retry_help.contains(&i18n::translated(language, "Space")));
            let db = Archive::at(test_directory("replay-ui").join("runs.sqlite3")).unwrap();
            rt.update(|s, tx| {
                s.archive = Some(db);
                tx.focus("replay-retry-42", true);
            });
            rt.frame(0.02);
            assert_eq!(
                rt.help_tooltip().map(|(text, _)| text),
                Some(retry_help.as_str())
            );
            rt.key(KeyEvent {
                key: Key::Text(" ".into()),
                mods: Mods::default(),
            });
            rt.frame(0.2);
            assert_eq!(rt.state.loading_replay(), Some(42));
            assert!(!rt.state.transport.playing);
            assert!(rt.find("replay-retry-42").is_none());
            assert_eq!(element(&rt, "analysis-dock").rect, analysis);
            let status = element(&rt, "replay-status-42");
            assert!(!status.text_cut);
            let button = element(&rt, "replay-cancel-42");
            let cancel_help = button.help.unwrap();
            assert!(cancel_help.contains(cancel));
            let [x, y, w, h] = button.rect;
            assert!(x >= 0. && x + w <= size.0 && y >= 0. && y + h <= size.1);
            rt.pointer_move(x + w / 2., y + h / 2.);
            rt.frame(0.02);
            rt.frame(0.4);
            assert_eq!(
                rt.help_tooltip().map(|(text, _)| text),
                Some(cancel_help.as_str())
            );
            tap(&mut rt, "play");
            assert!(rt.state.transport.playing);
            tap(&mut rt, "play");
            if size.0 >= COMPACT_WIDTH {
                let row = element(&rt, "record-42");
                assert!(row.label.unwrap().contains("Loading replay…"));
                tap(&mut rt, "record-43");
                assert_eq!(rt.state.loading_replay(), Some(43));
                assert_eq!(element(&rt, "record-42").rect, row.rect);
                tap(&mut rt, "latest-run");
                assert_eq!(rt.state.loading_replay(), None);
                tap(&mut rt, "record-42");
                tap(&mut rt, "archive-toggle");
                assert!(rt.find("record-42").is_none());
                assert!(rt.find("replay-cancel-42").is_some());
                tap(&mut rt, "archive-toggle");
                tap(&mut rt, "archive-find");
                rt.update(|s, tx| {
                    s.archive_query.text = "#43".into();
                    tx.focus("archive-search", true);
                });
                rt.frame(0.2);
                assert!(rt.find("record-42").is_none());
            }
            assert_eq!(
                rt.elements()
                    .iter()
                    .filter(|e| e.key.as_deref() == Some("replay-cancel-42"))
                    .count(),
                1
            );
            tap(&mut rt, "replay-cancel-42");
            assert_eq!(rt.state.loading_replay(), None);
            assert!(matches!(rt.state.selection, Selection::Latest));
            if size.0 >= COMPACT_WIDTH {
                assert!(element(&rt, "archive-search").focused);
            } else {
                // Startup restore can precede the first analysis and history layout.
                let mut startup = State::default();
                startup.ui.language = language;
                startup.archive = rt.state.archive.clone();
                startup.handle = Some(app.handle());
                startup.records = rt.state.records.clone();
                startup.open_replay(43);
                let mut rt = Runtime::new(startup, super::super::view, size, Env::default());
                rt.frame(0.);
                assert!(rt.find("runs-dock").is_none());
                assert_eq!(
                    element(&rt, "replay-status-43").text.as_deref(),
                    Some("正在加载回放… #43")
                );
                rt.update(|_, tx| tx.focus("replay-cancel-43", true));
                rt.frame(0.02);
                rt.key(KeyEvent {
                    key: Key::Enter,
                    mods: Mods::default(),
                });
                rt.frame(0.02);
                assert_eq!(rt.state.loading_replay(), None);
            }
        }
    }

    #[test]
    fn empty_library_example_offers_a_recording_action_in_both_languages() {
        for (language, guide, action, empty_hint) in [
            (
                Language::English,
                "Simulated example",
                "Choose recording…",
                "No observations are available",
            ),
            (
                Language::Chinese,
                "当前显示模拟示例",
                "选择录制文件…",
                "没有可查看的观测量",
            ),
        ] {
            let mut state = State::default();
            state.ui.language = language;
            state.show_example();
            let mut rt = Runtime::new(state, super::super::view, (540., 520.), Env::default());
            rt.frame(0.);

            assert!(
                element(&rt, "example-guide-text")
                    .text
                    .unwrap()
                    .starts_with(guide)
            );
            let choose = element(&rt, "example-choose-data");
            assert_eq!(choose.label.as_deref(), Some(action));
            assert!(choose.focusable);
            assert_eq!(choose.visible[2..], choose.rect[2..]);

            rt.update(|s, _| s.run.as_mut().unwrap().epochs.clear());
            rt.frame(0.);
            assert!(
                element(&rt, "empty-analysis-hint")
                    .text
                    .unwrap()
                    .starts_with(empty_hint)
            );
            assert!(rt.presented("export").is_none());
            rt.set_viewport((1080., 760.), 1.);
            settle(&mut rt);
            assert!(rt.presented("export").is_none());
            assert!(
                !options(&rt.state)
                    .iter()
                    .any(|(action, _, _)| matches!(action, Action::Export | Action::Split))
            );
        }
    }

    #[test]
    fn system_appearance_updates_the_workbench_and_keeps_the_titlebar_icon_in_place() {
        use crate::preferences::Scheme;

        let mut state = State::default();
        state.ui.scheme = Scheme::System;
        let mut rt = Runtime::new(state, super::super::view, (540., 520.), Env::new(true, 1.));
        rt.frame(0.);
        assert_eq!(
            element(&rt, "workbench").fill,
            theme(rt.state.ui, true).base
        );
        let icon = rt.presented("workbench-glyph").unwrap().0;
        assert_eq!(icon[2..], [28., 28.]);

        rt.set_system_dark(false);
        settle(&mut rt);
        assert_eq!(
            element(&rt, "workbench").fill,
            theme(rt.state.ui, false).base
        );
        assert_eq!(rt.presented("workbench-glyph").unwrap().0, icon);

        rt.update(|s, _| s.ui.scheme = Scheme::Light);
        rt.set_system_dark(true);
        settle(&mut rt);
        assert_eq!(
            element(&rt, "workbench").fill,
            theme(rt.state.ui, false).base
        );
    }

    #[test]
    fn flush_partitions_share_rules_and_keep_their_inner_spacing() {
        for (width, height, language, scheme) in [
            (
                1568.,
                900.,
                Language::English,
                crate::preferences::Scheme::Dark,
            ),
            (
                540.,
                520.,
                Language::Chinese,
                crate::preferences::Scheme::Light,
            ),
        ] {
            let mut state = State::default();
            state.ui.language = language;
            state.ui.scheme = scheme;
            state.show_example();
            let mut rt = Runtime::new(
                state,
                super::super::view,
                (width, height),
                Env::new(true, 2.),
            );
            rt.frame(0.);

            let right = |r: [f32; 4]| r[0] + r[2];
            let bottom = |r: [f32; 4]| r[1] + r[3];
            let header = element(&rt, "workbench-header");
            let nav = element(&rt, "analysis-views");
            let status = element(&rt, "status-strip");
            let timeline = element(&rt, "timeline-panel");
            let center = element(&rt, "analysis-dock").rect;
            let rule = header.border_color.unwrap();
            for band in [&header, &nav, &status, &timeline] {
                assert_eq!(band.radius, 0.);
                assert_eq!(band.border_color, Some(rule));
            }
            assert_eq!(header.rect[..3], [0., 0., width]);
            assert_eq!(
                (status.rect[0], right(status.rect), bottom(status.rect)),
                (0., width, height)
            );
            assert_eq!(nav.rect, [center[0], bottom(header.rect), center[2], 36.]);
            assert_eq!(timeline.rect[0], center[0]);
            assert_eq!(timeline.rect[1], bottom(center));
            assert_eq!(right(timeline.rect), width);
            assert_eq!(bottom(timeline.rect), status.rect[1]);
            for key in ["timeline-controls", "timeline"] {
                let rect = element(&rt, key).rect;
                assert_eq!(rect[0], timeline.rect[0] + 12.);
                assert_eq!(right(rect), width - 12.);
            }
            let zoom = element(&rt, "timeline-zoom");
            assert_eq!(
                (zoom.fill, zoom.radius, zoom.border_color),
                (Color::TRANSPARENT, 0., None)
            );

            let tabs = element(&rt, "analysis-tabs");
            let tab = element(&rt, "view-overview");
            let selected = element(&rt, "cn0-mode-rows-selection").fill;
            let indicator = element(&rt, "view-overview-selection");
            assert_eq!(indicator.rect, tab.rect);
            assert!(indicator.inert && !indicator.focusable);
            assert_eq!(tabs.role, "tablist");
            assert_eq!(tabs.rect[0], nav.rect[0] + PANEL_INSET);
            assert_eq!(tabs.rect[3], CONTROL_SIZE);
            assert_eq!(
                (indicator.fill, indicator.radius),
                (selected, CONTROL_RADIUS)
            );
            assert_ne!(indicator.fill, tabs.fill);
            assert_eq!(
                indicator.border_color,
                Some(theme(rt.state.ui, true).outline())
            );
            assert!(tab.focusable);
            assert_eq!(tab.rect[0], tabs.rect[0] + 2.);
            assert_eq!(tab.rect[3], controls::HEIGHT);
            let before = Page::ALL.map(|(_, key, _)| element(&rt, key).rect);
            assert!(
                before
                    .iter()
                    .all(|r| r[1] == tab.rect[1] && r[3] == tab.rect[3])
            );
            near(
                tab.rect[1] - nav.rect[1],
                bottom(nav.rect) - bottom(tab.rect),
            );

            if width >= COMPACT_WIDTH {
                let runs = element(&rt, "runs-dock");
                let config = element(&rt, "configuration-dock");
                assert_eq!((runs.radius, config.radius), (0., 0.));
                assert_eq!(runs.rect[0], 0.);
                assert_eq!(right(runs.rect), center[0]);
                assert_eq!(right(config.rect), width);
                assert_eq!(config.rect[0], right(center));
                assert_eq!(runs.rect[1], bottom(header.rect));
                assert_eq!(config.rect[1], bottom(header.rect));
                assert_eq!(bottom(runs.rect), status.rect[1]);
                assert_eq!(bottom(config.rect), timeline.rect[1]);
                for (divider, grip) in [
                    ("runs-divider", "resize-runs"),
                    ("configuration-divider", "resize-configuration"),
                ] {
                    let divider = element(&rt, divider);
                    assert_eq!((divider.rect[2], divider.fill), (1., rule));
                    let grip = element(&rt, grip).visible;
                    assert!(grip[2] >= 6.);
                    for x in [grip[0] + 0.5, right(grip) - 0.5] {
                        rt.pointer_move(x, grip[1] + grip[3] / 2.);
                        assert_eq!(rt.cursor(), Cursor::ResizeColumn);
                    }
                }
                let play = element(&rt, "play").rect;
                near(play[0] - right(element(&rt, "prev-epoch").rect), 4.);
                near(
                    element(&rt, "events").rect[0] - right(element(&rt, "metric").rect),
                    8.,
                );
                near(zoom.rect[0] - right(element(&rt, "events").rect), 16.);
            }
            let (x, y) = rt.find("view-iq").unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.2);
            // Rune paints `.hover()` as an animated overlay. Check the live hit target
            // and cursor without depending on that overlay's animation phase.
            let hit = rt.element_at_with(x, y, rune::Pick::new().interactive(true));
            assert_eq!(
                hit.as_ref().and_then(|target| target.key()),
                Some("view-iq")
            );
            assert_eq!(rt.cursor(), Cursor::Pointer);
            assert_eq!(element(&rt, "view-overview-selection").fill, selected);
            tap(&mut rt, "view-iq");
            assert!(rt.state.page == Page::Signal);
            settle(&mut rt);
            assert_eq!(element(&rt, "view-iq-selection").fill, selected);
            assert!(rt.presented("view-overview-selection").is_none());
            assert_eq!(element(&rt, "view-overview").fill, Color::TRANSPARENT);
            assert_eq!(before, Page::ALL.map(|(_, key, _)| element(&rt, key).rect));
        }
    }

    #[test]
    fn docked_sidebars_slide_at_full_width_and_reverse_at_their_edges() {
        const WINDOW_WIDTH: f32 = 1420.;
        for (left, toggle, pane, content, grip, slot) in [
            (
                true,
                "nav-runs",
                "runs-dock",
                "new-analysis",
                "resize-runs",
                "runs-slot",
            ),
            (
                false,
                "nav-config",
                "configuration-dock",
                "config-mode",
                "resize-configuration",
                "configuration-slot",
            ),
        ] {
            let mut state = State::default();
            state.show_example();
            let mut rt = Runtime::new(
                state,
                super::super::view,
                (WINDOW_WIDTH, 900.),
                Env::default(),
            );
            let right_edge = |rect: [f32; 4]| rect[0] + rect[2];
            let bottom = |rect: [f32; 4]| rect[1] + rect[3];
            let check_frame =
                |rt: &Runtime<State>, open_pane: [f32; 4], open_content: [f32; 4], closing| {
                    let (rect, opacity) = rt.presented(pane).unwrap();
                    let (child, child_opacity) = rt.presented(content).unwrap();
                    let (center, _) = rt.presented("analysis-dock").unwrap();
                    let (timeline, _) = rt.presented("timeline-panel").unwrap();
                    let (slot, _) = rt.presented(slot).unwrap();
                    near(rect[2], open_pane[2]);
                    near(child[2], open_content[2]);
                    near(child[0] - rect[0], open_content[0] - open_pane[0]);
                    near(center[0], timeline[0]);
                    near(right_edge(timeline), WINDOW_WIDTH);
                    near(bottom(center), timeline[1]);
                    if left {
                        near(center[0], right_edge(slot));
                        near(center[0], right_edge(rect));
                        near(bottom(rect), bottom(timeline));
                    } else {
                        near(right_edge(center), slot[0]);
                        near(right_edge(center), rect[0]);
                        near(bottom(rect), bottom(center));
                        near(timeline[2], 1182.);
                    }
                    assert_eq!((opacity, child_opacity), (1., 1.));
                    let elements: Vec<_> = rt
                        .elements()
                        .into_iter()
                        .filter(|e| e.key.as_deref() == Some(pane))
                        .collect();
                    assert_eq!(elements.len(), 1, "a reversal must keep the same live pane");
                    assert_eq!(elements[0].inert, closing);
                    assert!(!elements[0].exiting);
                    assert!(elements[0].visible[2] <= slot[2] + 0.5);
                    rect[0]
                };

            rt.frame(0.);
            let (open_pane, opacity) = rt.presented(pane).unwrap();
            let (open_content, _) = rt.presented(content).unwrap();
            assert_eq!(opacity, 1.);
            let direction = if left { -1. } else { 1. };
            press(&mut rt, toggle);
            rt.frame(0.);
            near(
                check_frame(&rt, open_pane, open_content, true),
                open_pane[0],
            );
            for _ in 0..4 {
                rt.frame(1. / 60.);
            }
            let mid = check_frame(&rt, open_pane, open_content, true);
            assert!((20. ..open_pane[2] - 20.).contains(&((mid - open_pane[0]) * direction)));
            assert!(rt.find(grip).is_none());
            press(&mut rt, toggle);
            rt.frame(0.);
            near(check_frame(&rt, open_pane, open_content, false), mid);
            for _ in 0..6 {
                rt.frame(1. / 60.);
            }
            let returning = check_frame(&rt, open_pane, open_content, false);
            assert!((returning - mid) * direction < -10.);
            settle(&mut rt);
            near(rt.presented(pane).unwrap().0[0], open_pane[0]);

            press(&mut rt, toggle);
            settle(&mut rt);
            assert!(
                rt.presented(pane).is_none(),
                "{pane}: {:?}, {slot}: {:?}, drawn: {:?}",
                rt.presented(pane),
                rt.presented(slot),
                rt.state.drawn_sidebar_widths
            );
            near(rt.presented(slot).unwrap().0[2], 0.);
            let center = rt.presented("analysis-dock").unwrap().0;
            let edge = if left {
                center[0] + 1.
            } else {
                right_edge(center) - 1.
            };
            rt.pointer_move(edge, center[1] + 50.);
            assert_ne!(rt.cursor(), Cursor::ResizeColumn);
            press(&mut rt, toggle);
            rt.frame(0.);
            let (first, _) = rt.presented(pane).unwrap();
            near(first[0], open_pane[0] + open_pane[2] * direction);
            assert_eq!(element(&rt, pane).visible[2], 0.);
            for _ in 0..4 {
                rt.frame(1. / 60.);
            }
            let opening = check_frame(&rt, open_pane, open_content, false);
            assert!((20. ..open_pane[2] - 20.).contains(&((opening - open_pane[0]) * direction)));
            press(&mut rt, toggle);
            rt.frame(0.);
            near(check_frame(&rt, open_pane, open_content, true), opening);
            press(&mut rt, toggle);
            rt.frame(0.);
            near(check_frame(&rt, open_pane, open_content, false), opening);
            settle(&mut rt);
            let (x, y) = rt.find(grip).unwrap();
            rt.pointer_move(x, y);
            assert_eq!(rt.cursor(), Cursor::ResizeColumn);
            rt.pointer_down(x, y);
            rt.pointer_move(x - 25. * direction, y);
            rt.frame(0.);
            near(rt.presented(pane).unwrap().0[2], open_pane[2] + 25.);
            rt.pointer_up(x - 25. * direction, y);
            rt.frame(0.);
            assert_eq!(
                if left {
                    rt.state.runs_width
                } else {
                    rt.state.config_width
                },
                open_pane[2] + 25.
            );
        }
    }

    #[test]
    fn configuration_toggle_leaves_timeline_and_controls_unchanged() {
        for (width, runs_width, timeline_width, chart_width) in
            [(1420., 238., 1182., 920.), (1100., 360., 800., 550.)]
        {
            let mut state = State {
                runs_width,
                ..State::default()
            };
            state.show_example();
            let mut rt = Runtime::new(state, super::super::view, (width, 680.), Env::default());
            rt.frame(0.);
            let keys = [
                "timeline-panel",
                "timeline",
                "timeline-controls",
                "cursor-time",
                "reference-time",
                "events",
                "timeline-zoom",
            ];
            let initial = keys.map(|key| rt.presented(key).unwrap());
            assert_eq!(initial[0].0[2], timeline_width);
            assert_eq!(rt.presented("analysis-dock").unwrap().0[2], chart_width);
            for shows_configuration in [false, true] {
                press(&mut rt, "nav-config");
                for _ in 0..45 {
                    rt.frame(1. / 60.);
                    assert_eq!(keys.map(|key| rt.presented(key).unwrap()), initial);
                }
                near(
                    rt.presented("analysis-dock").unwrap().0[2],
                    if shows_configuration {
                        chart_width
                    } else {
                        timeline_width
                    },
                );
            }
        }
    }

    #[test]
    fn timeline_controls_keep_their_identity_and_spacing_when_runs_toggles() {
        for (window_width, runs_width) in [(1100., 238.), (1150., 360.)] {
            let mut state = State {
                runs_width,
                ..State::default()
            };
            state.show_example();
            state.ui.timeline_events = true;
            state.transport.anchor = Some(3100);
            let mut rt = Runtime::new(
                state,
                super::super::view,
                (window_width, 680.),
                Env::default(),
            );
            rt.frame(0.);
            assert!(rt.find("event-legend").is_none());
            let keys = [
                "first-epoch",
                "prev-epoch",
                "play",
                "next-epoch",
                "last-epoch",
                "play-rate",
                "cursor-time",
                "timeline-event-legend",
                "reference-time",
                "reference-delta",
                "metric",
                "events",
                "timeline-zoom",
            ];
            for opening in [false, true] {
                press(&mut rt, "nav-runs");
                for _ in 0..45 {
                    rt.frame(1. / 60.);
                    let elements = rt.elements();
                    let mut edge = rt.presented("timeline-controls").unwrap().0[0];
                    for key in keys {
                        let mut matches = elements.iter().filter(|e| e.key.as_deref() == Some(key));
                        if let Some(control) = matches.next() {
                            assert!(matches.next().is_none(), "duplicate {key}");
                            assert!(!control.exiting && control.opacity == 1., "fading {key}");
                            let rect = if key == "timeline-event-legend" {
                                control.visible
                            } else {
                                assert_eq!(control.rect, control.visible, "clipped {key}");
                                control.rect
                            };
                            assert!(
                                rect[0] + 0.25 >= edge,
                                "overlapping {key}: {} starts before {edge}",
                                rect[0]
                            );
                            edge = rect[0] + rect[2];
                        } else {
                            assert_eq!(key, "timeline-event-legend");
                        }
                    }
                }
                assert_eq!(rt.find("event-legend").is_some(), !opening);
                if !opening {
                    let legend = element(&rt, "timeline-event-legend");
                    assert!(legend.visible[2] > 100. && legend.visible[3] >= 14.);
                    near(legend.rect[2], legend.visible[2]);
                }
            }
        }
    }

    fn example_with_motion(reduced: bool) -> Runtime<State> {
        let mut state = State::default();
        state.show_example();
        let mut rt = Runtime::new(state, super::super::view, (1568., 900.), Env::default());
        rt.set_system_reduced_motion(reduced);
        rt.frame(0.);
        rt.frame(0.2);
        rt
    }

    #[test]
    fn pages_and_menus_enter_in_place_only_once_and_close_immediately() {
        for reduced in [false, true] {
            let mut rt = example_with_motion(reduced);
            rt.on_key = Some(crate::actions::on_key);
            let timeline = rt.presented("timeline").unwrap();
            let enter = |rt: &mut Runtime<State>, button: &str, key: &str, hold: f64| {
                let (x, y) = rt.find(button).unwrap();
                rt.pointer_down(x, y);
                rt.frame(hold);
                rt.pointer_up(x, y);
                rt.frame(0.);
                let (rect, start) = rt.presented(key).unwrap();
                rt.frame(0.035);
                let (mid, opacity) = rt.presented(key).unwrap();
                assert_eq!(rect, mid, "{key}");
                if reduced {
                    assert_eq!((start, opacity), (1., 1.), "{key}");
                } else {
                    assert!(
                        0. < start && start < opacity && opacity < 1.,
                        "{key}: {start} to {opacity}"
                    );
                }
                assert_eq!(rt.presented("timeline"), Some(timeline));
                rect
            };
            enter(&mut rt, "view-tracking", "Tracking", 0.);
            enter(&mut rt, "view-acquisition", "Acquisition", 0.);
            assert!(rt.find("Tracking").is_none());
            settle(&mut rt);
            let plot = rt.presented("acquisition-heatmap").unwrap();
            press(&mut rt, "next-epoch");
            rt.frame(0.);
            assert_eq!(rt.presented("Acquisition").unwrap().1, 1.);
            assert_eq!(rt.presented("acquisition-heatmap"), Some(plot));
            for (button, key) in [
                ("acquisition-prn", "acquisition-prn-picker"),
                ("commands", "command-layer"),
                ("event-type-filter", "event-filter-options"),
            ] {
                if button == "event-type-filter" {
                    tap(&mut rt, "events");
                }
                let initial = enter(&mut rt, button, key, 0.1);
                rt.frame(0.18);
                assert_eq!(rt.presented(key).unwrap().0, initial, "{key}");
                rt.key(KeyEvent {
                    key: Key::Escape,
                    mods: Mods::default(),
                });
                rt.frame(0.);
                assert!(rt.find(key).is_none(), "{key}");
            }
        }
    }

    #[test]
    fn settings_has_an_idle_surface_and_returns_to_it_after_activation() {
        for reduced in [false, true] {
            let mut rt = example_with_motion(reduced);
            let key = "open-settings";
            let gear = element(&rt, key);
            let t = theme(rt.state.ui, false);
            assert_eq!(gear.role, "button");
            assert_eq!(gear.rect[2..], [CONTROL_SIZE; 2]);
            assert_eq!(gear.radius, CONTROL_RADIUS);
            assert_eq!(gear.border_color, Some(t.outline()));
            assert_ne!(gear.fill, Color::TRANSPARENT);
            let idle = rt.presented_pose(key).unwrap();
            assert_eq!(idle.shadows().len(), 1);
            for other in ["commands", "experiments-toggle", "play-rate", "next-epoch"] {
                let action = element(&rt, other);
                assert_eq!(action.fill, gear.fill, "{other}");
                assert_eq!(action.border_color, gear.border_color, "{other}");
                assert_eq!(
                    rt.presented_pose(other).unwrap().shadows(),
                    idle.shadows(),
                    "{other}"
                );
            }
            let inactive = element(&rt, "view-iq");
            assert_eq!(inactive.fill, Color::TRANSPARENT);
            assert!(inactive.border_color.is_none());
            assert!(rt.presented_pose("view-iq").unwrap().shadows().is_empty());
            let fixed = ["commands", "nav-config", "analysis-tabs", "timeline-panel"];
            let positions = fixed.map(|key| element(&rt, key).rect);
            let cursor = rt.state.cursor();
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.frame(0.2);
            assert_eq!(rt.cursor(), Cursor::Pointer);
            rt.pointer_down(x, y);
            rt.frame(0.);
            rt.frame(0.1);
            let held = element(&rt, key);
            assert_eq!(held.press, 1.);
            assert!((held.scale - if reduced { 1. } else { 0.9 }).abs() < 0.001);
            assert_eq!(positions, fixed.map(|key| element(&rt, key).rect));
            rt.pointer_up(x, y);
            rt.pointer_leave();
            settle(&mut rt);
            let rest = element(&rt, key);
            assert_eq!((rest.rect, rest.scale, rest.press), (gear.rect, 1., 0.));
            assert_eq!(
                (rest.fill, rest.border_color),
                (gear.fill, gear.border_color)
            );
            assert_eq!(rt.presented_pose(key).unwrap().shadows(), idle.shadows());
            assert_eq!(rt.state.cursor(), cursor);
        }
    }

    #[test]
    fn settings_accepts_keyboard_focus_and_leaves_replay_alone() {
        let mut rt = example_with_motion(false);
        rt.on_key = Some(crate::actions::on_key);
        let cursor = rt.state.cursor();
        for key in [Key::Text(" ".into()), Key::Enter] {
            rt.update(|_, tx| tx.focus("open-settings", true));
            rt.frame(0.2);
            assert!(element(&rt, "open-settings").focus_visible);
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(0.2);
            assert!(!rt.state.transport.playing);
            assert_eq!(rt.state.cursor(), cursor);
            assert!(element(&rt, "open-settings").focus_visible);
        }
        tap(&mut rt, "commands");
        assert!(rt.state.shortcuts);
        assert!(!element(&rt, "open-settings").focusable);
    }

    #[test]
    fn peak_zoom_and_dock_tabs_keep_their_neighbors_in_place() {
        for reduced in [false, true] {
            let mut rt = example_with_motion(reduced);
            let cursor = rt.state.cursor();
            tap(&mut rt, "view-acquisition");
            settle(&mut rt);
            let peak = "acquisition-zoom-peak";
            let selected = element(&rt, "acquisition-scale-linear-selection").fill;
            let fixed = [
                "acquisition-go-peak",
                "acquisition-reset",
                "inspector-pin",
                "timeline-panel",
            ];
            let positions = fixed.map(|key| element(&rt, key).rect);
            assert_eq!(element(&rt, peak).fill, selected);
            tap(&mut rt, "acquisition-reset");
            settle(&mut rt);
            assert_eq!(element(&rt, peak).fill, Color::TRANSPARENT);
            for (key, scale) in [(peak, 0.90), ("configuration-tab", 0.985)] {
                let (x, y) = rt.find(key).unwrap();
                rt.pointer_move(x, y);
                rt.frame(0.2);
                assert_eq!(rt.cursor(), Cursor::Pointer);
                rt.pointer_down(x, y);
                rt.frame(0.);
                rt.frame(0.1);
                let held = element(&rt, key);
                assert_eq!(held.press, 1.);
                assert!((held.scale - if reduced { 1. } else { scale }).abs() < 0.001);
                assert_eq!(positions, fixed.map(|key| element(&rt, key).rect));
                rt.pointer_up(x, y);
                settle(&mut rt);
                let active = element(&rt, key);
                let fill = if key == peak {
                    active.fill
                } else {
                    element(&rt, "configuration-tab-selection").fill
                };
                assert_eq!((fill, active.scale, active.press), (selected, 1., 0.));
                assert_eq!(positions, fixed.map(|key| element(&rt, key).rect));
                assert_eq!(rt.state.cursor(), cursor);
            }
        }
    }

    #[test]
    fn dock_tab_arrows_and_activation_do_not_drive_replay() {
        let mut rt = example_with_motion(false);
        rt.on_key = Some(crate::actions::on_key);
        let cursor = rt.state.cursor();
        rt.update(|_, tx| tx.focus("inspector-tab", true));
        rt.frame(0.2);
        for (arrow, key, activate) in [
            (Key::Right, "configuration-tab", Key::Text(" ".into())),
            (Key::Left, "inspector-tab", Key::Enter),
        ] {
            for action in [arrow, activate] {
                rt.key(KeyEvent {
                    key: action,
                    mods: Mods::default(),
                });
                rt.frame(0.2);
                assert!(element(&rt, key).focus_visible, "{key}");
                assert_eq!(rt.state.cursor(), cursor);
            }
            assert_eq!(
                rt.state.diagnostics.inspector.configuration,
                key == "configuration-tab"
            );
        }
    }

    #[test]
    fn epoch_press_keeps_the_edge_live_during_release_and_repeated_clicks() {
        let mut rt = example_with_motion(false);
        let next = "next-epoch";
        let [x, y, w, h] = element(&rt, next).rect;
        let (x, y) = (x + w - 0.5, y + h / 2.);
        let previous = rt.presented("play");
        let start = rt.state.cursor();
        rt.pointer_down(x, y);
        rt.frame(0.);
        rt.frame(0.025);
        let pressing = element(&rt, next);
        assert!((0.90..1.).contains(&pressing.scale) && pressing.press > 0.);
        assert_eq!(rt.state.cursor(), start);
        rt.frame(0.06);
        let held = element(&rt, next);
        assert!(held.scale < pressing.scale && held.press == 1.);
        assert_eq!(rt.presented("play"), previous);
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert_eq!(rt.state.cursor(), start + 1);
        rt.frame(0.035);
        let releasing = element(&rt, next);
        assert!(held.scale < releasing.scale && releasing.scale < 1.);
        for step in 2..=8 {
            rt.pointer_down(x, y);
            rt.frame(0.018);
            rt.pointer_up(x, y);
            rt.frame(0.012);
            assert_eq!(rt.state.cursor(), start + step);
            assert_eq!(rt.presented("play"), previous);
        }
        rt.frame(0.16);
        let rest = element(&rt, next);
        assert_eq!((rest.scale, rest.press), (1., 0.));
        assert_eq!(rest.rect[2..], [w, h]);
    }

    #[test]
    fn disabling_a_held_step_clears_its_feedback_before_it_can_be_used_again() {
        for reduced in [false, true] {
            let mut rt = example_with_motion(reduced);
            let (x, y) = rt.find("first-epoch").unwrap();
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.1);
            rt.pointer_up(x, y);
            rt.frame(1. / 120.);
            assert_eq!(rt.state.cursor(), 0);
            for key in ["first-epoch", "prev-epoch"] {
                let [x, y, w, h] = element(&rt, key).rect;
                rt.pointer_down(x + w / 2., y + h / 2.);
                rt.frame(0.1);
                let disabled = element(&rt, key);
                assert!(!disabled.focusable);
                assert!(rt.presented_pose(key).unwrap().shadows().is_empty());
                assert_eq!(
                    (disabled.scale, disabled.press),
                    (1., 0.),
                    "{key}, {reduced}"
                );
                rt.pointer_up(x + w / 2., y + h / 2.);
                rt.frame(0.001);
                assert_eq!(rt.state.cursor(), 0);
            }
            press(&mut rt, "next-epoch");
            rt.frame(0.001);
            let enabled = element(&rt, "first-epoch");
            assert!(enabled.focusable);
            assert_eq!(rt.presented_pose("first-epoch").unwrap().shadows().len(), 1);
            assert_eq!((enabled.scale, enabled.press), (1., 0.));
        }
    }

    #[test]
    fn reduced_motion_shows_immediate_feedback_without_scaling() {
        let mut rt = example_with_motion(true);
        for key in ["next-epoch", "inspector-pin", "new-analysis"] {
            let cursor = rt.state.cursor();
            let (x, y) = rt.find(key).unwrap();
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(1. / 120.);
            let down = element(&rt, key);
            assert_eq!((down.scale, down.press), (1., 1.), "{key}");
            rt.pointer_up(x, y);
            // Commit the action at release, then sample the first animation tick.
            rt.frame(0.);
            if key == "next-epoch" {
                assert_eq!(rt.state.cursor(), cursor + 1);
            }
            rt.frame(1. / 120.);
            let up = element(&rt, key);
            assert_eq!((up.scale, up.press), (1., 0.), "{key}");
        }
    }

    #[test]
    fn cancelling_a_press_outside_the_icon_does_not_start_playback() {
        let mut rt = example_with_motion(false);
        let (x, y) = rt.find("play").unwrap();
        rt.pointer_down(x, y);
        rt.frame(0.1);
        assert!(element(&rt, "play").scale < 1.);
        rt.pointer_move(x, y - 50.);
        rt.pointer_up(x, y - 50.);
        rt.frame(0.16);
        assert!(!rt.state.transport.playing);
        assert_eq!(element(&rt, "play").scale, 1.);
    }

    #[test]
    fn reduced_motion_lands_sidebar_layout_in_one_frame() {
        let mut rt = example_with_motion(true);
        for (toggle, slot, pane) in [
            ("nav-runs", "runs-slot", "runs-dock"),
            ("nav-config", "configuration-slot", "configuration-dock"),
        ] {
            let pane_open = rt.presented(pane).unwrap();
            press(&mut rt, toggle);
            rt.frame(0.);
            assert_eq!(rt.presented(slot).unwrap().0[2], 0.);
            assert!(rt.presented(pane).is_none() || element(&rt, pane).visible[2] == 0.);
            press(&mut rt, toggle);
            rt.frame(0.);
            assert_eq!(rt.presented(pane), Some(pane_open));
        }
    }

    fn assert_compact_timeline(rt: &Runtime<State>, cursor: &str, delta: Option<&str>) {
        let ([x, y, w, h], _) = rt.presented("timeline-controls").unwrap();
        assert!(
            h <= 30.,
            "timeline controls must fit on one row, got {h} pt"
        );
        let mut right = None;
        for key in [
            "first-epoch",
            "prev-epoch",
            "play",
            "next-epoch",
            "last-epoch",
            "play-rate",
            "cursor-time",
            "reference-time",
            "metric",
            "events",
            "zoom-out",
            "zoom-level",
            "zoom-in",
        ] {
            let ([left, top, width, height], _) = rt.presented(key).unwrap();
            if let Some(edge) = right {
                assert!(
                    left >= edge + controls::TIGHT_GAP - 0.1,
                    "{key} touches its neighbour"
                );
            }
            assert!(width >= 24., "{key} is only {width} pt wide");
            right = Some(left + width);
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
    fn sidebar_changes_keep_the_wordmark_and_the_current_record() {
        let name = "北站 · Long recording name with repeated measurements ".repeat(4);
        for size in [(540., 520.), (1080., 760.), (1568., 900.)] {
            for language in [Language::English, Language::Chinese] {
                let mut state = State::default();
                state.ui.language = language;
                state.show_example();
                state.latest_record = Some(12345);
                state
                    .projects
                    .catalog
                    .details
                    .entry(12345)
                    .or_default()
                    .name = name.clone();
                let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                rt.on_key = Some(crate::actions::on_key);
                let mut chrome = ChromeInsets::default();
                chrome.leading = 76.;
                chrome.height = TITLEBAR_HEIGHT;
                rt.set_chrome_insets(chrome);
                rt.frame(0.);
                tap(&mut rt, "next-epoch");
                let origin = element(&rt, "workbench-name").rect;
                for step in 0..=6 {
                    match step {
                        1 | 2 => tap(&mut rt, "nav-runs"),
                        3 | 4 => rt.key(KeyEvent {
                            key: Key::Command('b'),
                            mods: Mods::default(),
                        }),
                        5 | 6 => rt.update(|s, _| s.toggle_focus_layout()),
                        _ => (),
                    }
                    rt.frame(0.2);
                    let word = element(&rt, "workbench-name");
                    assert_eq!(word.text.as_deref(), Some("GNSScope"));
                    assert_eq!(word.rect, origin);
                    assert!(!word.text_cut && word.rect[2] > 60.);
                    assert_eq!(
                        element(&rt, "signal-heading").help.as_deref(),
                        Some(name.trim())
                    );
                    let mut edge = 76.;
                    for key in [
                        "workbench-logo",
                        "workbench-name",
                        "nav-runs",
                        "current-run-12345",
                        "signal-heading",
                        "source-type",
                        "experiments-toggle",
                        "commands",
                        "nav-config",
                        "open-settings",
                    ] {
                        let [x, _, w, _] = element(&rt, key).rect;
                        assert!(
                            x >= edge - 0.5 && w > 0. && x + w <= size.0,
                            "{key} {size:?} {step} {x} {w} {edge}"
                        );
                        edge = x + w;
                    }
                }
            }
        }
    }

    #[test]
    fn windows_titlebar_keeps_replay_and_focus_controls_clear_of_the_caption() {
        for (width, scale) in [
            (540., 1.25_f32),
            (597., 1.),
            (598., 1.),
            (599., 1.),
            (697., 1.),
            (698., 1.),
            (699., 1.),
            (1080., 2.),
            (1568., 1.5),
        ] {
            let mut chrome = ChromeInsets::default();
            chrome.height = TITLEBAR_HEIGHT;
            chrome.trailing = 3. * (rune::Titlebar::CAPTION_BUTTON_WIDTH * scale).round() / scale;
            for language in [Language::English, Language::Chinese] {
                let mut state = State::default();
                state.ui.language = language;
                state.show_example();
                state.latest_record = Some(12345);
                let name = "北站 · Long recording name with repeated measurements ".repeat(4);
                state
                    .projects
                    .catalog
                    .details
                    .entry(12345)
                    .or_default()
                    .name = name.clone();
                let mut rt = Runtime::new(
                    state,
                    super::super::view,
                    (width, if width >= COMPACT_WIDTH { 900. } else { 520. }),
                    Env::new(language == Language::English, scale),
                );
                rt.set_chrome_insets(chrome);
                rt.frame(0.);
                tap(&mut rt, "next-epoch");
                rt.update(|s, _| s.toggle_focus_layout());
                rt.frame(0.2);
                let mut rects: Vec<(&str, [f32; 4])> = Vec::new();
                for key in [
                    "workbench-logo",
                    "workbench-name",
                    "nav-runs",
                    "current-run-12345",
                    "signal-heading",
                    "source-type",
                    "navigation-back",
                    "navigation-forward",
                    "experiments-toggle",
                    "commands",
                    "nav-config",
                    "focus-layout",
                    "open-settings",
                ] {
                    let item = element(&rt, key);
                    let [x, y, w, h] = item.rect;
                    assert!(
                        x >= 0. && w > 0. && x + w <= width - chrome.trailing,
                        "{key} at {width}: {:?}",
                        item.rect
                    );
                    assert!(y >= 0. && y + h <= chrome.height);
                    if key == "signal-heading" {
                        assert!(w >= 24., "title at {width}: {w}");
                        assert_eq!(item.help.as_deref(), Some(name.trim()));
                    } else {
                        assert!(!item.text_cut, "{key} at {width}");
                    }
                    for (other, [a, b, c, d]) in &rects {
                        assert!(
                            x + w <= *a + 0.5
                                || a + c <= x + 0.5
                                || y + h <= *b + 0.5
                                || b + d <= y + 0.5,
                            "{key} overlaps {other} at {width}"
                        );
                    }
                    rects.push((key, item.rect));
                }
                tap(&mut rt, "focus-layout");
                assert!(rt.state.focus_layout.is_none());
                let before = rt.state.visible_sidebars(width < COMPACT_WIDTH).0;
                tap(&mut rt, "nav-runs");
                assert!(rt.take_titlebar_action().is_none());
                assert_ne!(rt.state.visible_sidebars(width < COMPACT_WIDTH).0, before);
                rt.pointer_down(26., 22.);
                rt.pointer_move(38., 22.);
                assert_eq!(rt.take_titlebar_action(), Some(rune::TitlebarAction::Drag));
                rt.pointer_up(38., 22.);
                rt.pointer_down(26., 22.);
                assert_eq!(
                    rt.take_titlebar_action(),
                    Some(rune::TitlebarAction::DoubleClick)
                );
                rt.pointer_up(26., 22.);
            }
        }
    }

    #[test]
    fn minimum_window_keeps_titlebar_and_replay_controls_in_view() {
        for language in [Language::English, Language::Chinese] {
            let mut state = State::default();
            state.ui.language = language;
            state.show_example();
            let mut rt = Runtime::new(state, super::super::view, (540., 520.), Env::default());
            let mut chrome = ChromeInsets::default();
            chrome.leading = 76.;
            chrome.height = TITLEBAR_HEIGHT;
            rt.set_chrome_insets(chrome);
            rt.frame(0.);
            assert!(rt.presented("runs-dock").is_none());
            assert!(rt.presented("configuration-dock").is_none());

            for key in [
                "workbench-logo",
                "nav-runs",
                "experiments-toggle",
                "commands",
                "nav-config",
                "open-settings",
            ] {
                let ([x, y, w, h], _) = rt.presented(key).unwrap();
                assert!(
                    x >= chrome.leading && x + w <= 540. && (y + h / 2. - 22.).abs() < 1.,
                    "{key}"
                );
            }
            assert!(rt.presented("nav-analysis").is_none());
            assert!(rt.presented("export").is_none() && rt.presented("split-analysis").is_none());
            for shortcut in ['E', '\\'] {
                assert!(
                    options(&rt.state)
                        .iter()
                        .any(|(_, _, key)| *key == command_key(shortcut))
                );
            }
            tap(&mut rt, "nav-runs");
            tap(&mut rt, "nav-analysis");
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
            rt.update(|s, _| {
                let shift = 43_080_000 * s.active_settings.samples_per_ms();
                for epoch in &mut s.run.as_mut().unwrap().epochs {
                    epoch.start_sample += shift;
                }
                s.status = Status::Complete;
                s.latest_record = Some(1);
            });
            settle(&mut rt);
            assert!(rt.presented("timeline-annotations").is_some());
            for _ in 0..4 {
                assert_compact_timeline(&rt, "T + 43204.100 s", Some("Δt +43200.100 s"));
                tap(&mut rt, "metric");
            }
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

        tap(&mut rt, "commands");
        tap(&mut rt, "command-focus");
        settle(&mut rt);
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
        settle(&mut rt);
        assert!(rt.find("runs-dock").is_none() && rt.find("configuration-dock").is_some());
        rt.update(|s, _| s.runs_open = true);
        tap(&mut rt, "focus-layout");
        settle(&mut rt);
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
        tap(&mut rt, "commands");
        tap(&mut rt, "command-focus");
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
        assert!(rt.find("focus-layout").is_none());
        tap(&mut rt, "commands");
        assert_eq!(
            element(&rt, "command-focus").label.as_deref(),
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
        tap(&mut rt, "command-focus");
        assert!(rt.state.focus_layout.is_some());

        tap(&mut rt, "commands");
        rt.update(|s, _| s.command.text = "personal layout".into());
        rt.frame(0.2);
        assert!(rt.find("save-personal-layout").is_some());
        let restore = element(&rt, "restore-personal-layout");
        assert_eq!(restore.visible[2..], restore.rect[2..], "{restore:?}");
        tap(&mut rt, "restore-personal-layout");
        settle(&mut rt);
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

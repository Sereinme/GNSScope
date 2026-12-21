//! UI for the retained, independently movable Settings window.
use super::*;
use crate::preferences::{Accent, Language, Palette, Scheme, SettingsWindow};
use rune::Tx;
mod about;

pub(super) fn gear(t: Theme) -> El {
    icons::toolbar_button(
        t,
        "open-settings",
        "Settings…",
        Icon::Settings,
        false,
        false,
    )
    .help_keys([command_key(',')])
    .on_press(State::open_preferences)
}

fn option(key: &'static str, name: &str, active: bool, t: Theme) -> El {
    row()
        .key(key)
        .role("radio")
        .label(name)
        .checked(active)
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(1.5, 2., t.cyan)
        .radius(CONTROL_RADIUS)
        .center()
        .hover(t.ink.alpha(0.08))
        .press(t.ink.alpha(0.16))
}
fn language(t: Theme, ui: Preferences) -> El {
    let mut group = row()
        .key("language")
        .role("radiogroup")
        .label(i18n::tr("Language"))
        .gap(ITEM_GAP);
    for (value, key, name) in [
        (Language::English, "language-en", "English"),
        (Language::Chinese, "language-zh", "简体中文"),
    ] {
        let selected = ui.language == value;
        group = group.child(
            option(key, name, selected, t)
                .w(92.)
                .h(25.)
                .fill(if selected {
                    t.cyan.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                })
                .child(label(name, UI_BODY, if selected { t.ink } else { t.muted }))
                .on_press_tx(move |s: &mut SettingsWindow, tx| {
                    s.change(tx, |p| p.language = value)
                }),
        );
    }
    row()
        .center_y()
        .gap(RELATED_GAP)
        .child(Icon::Globe.draw(16., t.muted))
        .child(label("Language", UI_BODY, t.ink).grow(1.))
        .child(group)
}

// The sample panel uses the same palette as the selected workbench theme.
fn thumbnail(kind: Scheme, ui: Preferences) -> El {
    canvas_with(move |[w, h], _| {
        if w < 2. || h < 2. {
            return Shape::new();
        }
        let mut shape = Shape::new();
        let variants = match kind {
            Scheme::Dark => [(0., w, false), (0., 0., false)],
            Scheme::Light => [(0., w, true), (0., 0., true)],
            Scheme::System => [(0., w * 0.5, true), (w * 0.5, w, false)],
        };
        for (a, b, light) in variants {
            if b <= a {
                continue;
            }
            let theme = theme(
                Preferences {
                    scheme: if light { Scheme::Light } else { Scheme::Dark },
                    ..ui
                },
                false,
            );
            let rect = |mut g: Shape, x0: f32, y0: f32, x1: f32, y1: f32, c: Color| {
                let left = x0.max(a);
                let right = x1.min(b);
                if right > left {
                    g = g.fill(vec![[left, y0], [right, y0], [right, y1], [left, y1]], c);
                }
                g
            };
            shape = rect(shape, 0., 0., w, h, theme.base);
            shape = rect(shape, 0., 0., w, 9., theme.chrome);
            shape = rect(shape, 0., 9., w, 10., theme.separator);
            shape = rect(shape, 0., 10., w * 0.24, h, theme.sidebar);
            shape = rect(shape, w * 0.24, 10., w, h, theme.panel);
            shape = rect(shape, 4., 15., w * 0.24 - 4., 19., theme.cyan.alpha(0.85));
            for i in 0..3 {
                let y = 23. + i as f32 * 6.;
                shape = rect(shape, 4., y, w * 0.17, y + 2., theme.quiet.alpha(0.63));
            }
            for i in 0..3 {
                let x = 5. + i as f32 * 5.;
                shape = rect(shape, x, 3., x + 2.8, 5.8, theme.quiet);
            }
            shape = rect(shape, w * 0.27, 13., w - 4., h - 4., theme.field);
            for i in 1..4 {
                let y = 13. + (h - 17.) * i as f32 / 4.;
                shape = rect(shape, w * 0.27, y, w - 4., y + 0.8, theme.border);
            }
            let signal = (0..=90)
                .filter_map(|i| {
                    let u = i as f32 / 90.;
                    let x = (0.30 + 0.635 * u) * w;
                    let y =
                        h * 0.65 - 3.4 * (u * 11.0).sin() - 2.6 * (u * 17. + 0.7).cos() - 6. * u;
                    (x >= a && x <= b).then_some([x, y])
                })
                .collect::<Vec<_>>();
            if signal.len() > 1 {
                shape = shape.stroke(signal, 1.7, theme.cyan);
            }
        }
        shape
    })
    .w_full()
    .h(49.)
    .radius(CONTROL_RADIUS)
}
fn appearance(t: Theme, ui: Preferences) -> El {
    let mut options = row()
        .key("appearance")
        .role("radiogroup")
        .label(i18n::tr("Appearance"))
        .gap(RELATED_GAP);
    for (mode, key, title) in [
        (Scheme::System, "scheme-system", "System"),
        (Scheme::Light, "scheme-light", "Light"),
        (Scheme::Dark, "scheme-dark", "Dark"),
    ] {
        let active = mode == ui.scheme;
        let name = i18n::tr(title);
        let caption = row()
            .gap(ITEM_GAP)
            .center()
            .child(dot(if active { t.cyan } else { t.border }))
            .child(label(
                name.clone(),
                BODY,
                if active { t.cyan } else { t.muted },
            ));
        let pick = option(key, &name, active, t)
            .w(0.)
            .min_w(0.)
            .min_h(82.)
            .grow(1.)
            .padding(6.)
            .fill(if active {
                t.cyan.alpha(0.12)
            } else {
                Color::TRANSPARENT
            })
            .child(
                col()
                    .w_full()
                    .gap(ITEM_GAP)
                    .child(thumbnail(mode, ui))
                    .child(caption),
            )
            .on_press_tx(move |s: &mut SettingsWindow, tx| s.change(tx, |p| p.scheme = mode));
        options = options.child(pick);
    }
    options
}

fn palettes(t: Theme, ui: Preferences) -> El {
    let title = ui.language.choose("Color palette", "配色方案");
    let mut choices = row()
        .key("palette")
        .role("radiogroup")
        .label(title)
        .gap(ITEM_GAP);
    for (value, key, name) in [
        (
            Palette::Graphite,
            "palette-graphite",
            ui.language.choose("Graphite", "石墨"),
        ),
        (
            Palette::ClassicBlue,
            "palette-classic-blue",
            ui.language.choose("Classic blue", "经典蓝"),
        ),
    ] {
        let active = value == ui.palette;
        choices = choices.child(
            option(key, name, active, t)
                .w(104.)
                .h(28.)
                .fill(if active {
                    t.cyan.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                })
                .child(literal(name, UI_BODY, if active { t.ink } else { t.muted }))
                .on_press_tx(move |s: &mut SettingsWindow, tx| s.change(tx, |p| p.palette = value)),
        );
    }
    row()
        .center_y()
        .gap(RELATED_GAP)
        .child(literal(title, UI_BODY, t.ink).grow(1.))
        .child(choices)
}

fn accents(t: Theme, ui: Preferences, light: bool) -> El {
    let colors = [
        (Accent::Teal, "accent-teal", "Teal"),
        (Accent::Blue, "accent-blue", "Blue"),
        (Accent::Violet, "accent-violet", "Violet"),
        (Accent::Green, "accent-green", "Green"),
        (Accent::Rose, "accent-rose", "Rose"),
    ];
    let mut choices = row()
        .key("accent")
        .role("radiogroup")
        .label(i18n::tr("Accent color"))
        .gap(RELATED_GAP)
        .center_y();
    let mut name = "";
    for (value, key, title) in colors {
        let active = ui.accent == value;
        if active {
            name = title;
        }
        let ink = color(ui.palette.accent_hex(value, light));
        let mut disc = el().center().size(19., 19.).radius(10.).fill(ink);
        if active {
            disc = disc.child(
                canvas(Shape::new().stroke(vec![[1., 5.], [4., 8.], [10., 1.5]], 1.9, t.base))
                    .size(11., 10.),
            );
        }
        let title = i18n::tr(title);
        choices = choices.child(
            option(key, &title, active, t)
                .help(title)
                .help_delay(HELP_DELAY)
                .size(27., 27.)
                .fill(if active {
                    t.ink.alpha(0.08)
                } else {
                    Color::TRANSPARENT
                })
                .child(disc)
                .on_press_tx(move |s: &mut SettingsWindow, tx| s.change(tx, |p| p.accent = value)),
        );
    }
    row()
        .center_y()
        .gap(RELATED_GAP)
        .child(label("Accent color", UI_BODY, t.ink).grow(1.))
        .child(label(name, BODY, t.muted).key("active-accent"))
        .child(choices)
}
fn switch(
    t: Theme,
    key: &'static str,
    title: &str,
    detail: &str,
    enabled: bool,
    edit: fn(&mut Preferences),
) -> El {
    let control = row()
        .center_y()
        .w(34.)
        .h(20.)
        .px(3.)
        .radius(10.)
        .fill(if enabled { t.cyan } else { t.quiet.alpha(0.46) })
        .child(el().w(if enabled { 14. } else { 0. }))
        .child(
            el().size(14., 14.)
                .radius(7.)
                .fill(if enabled { t.base } else { t.panel }),
        );
    let toggle = row()
        .key(key)
        .role("switch")
        .label(i18n::tr(title))
        .checked(enabled)
        .description(i18n::tr(detail))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .focus_ring(1., 2., t.cyan)
        .radius(CONTROL_RADIUS)
        .hover(t.ink.alpha(0.08))
        .center_y()
        .gap(RELATED_GAP)
        .child(
            match key {
                "pref-events" => Icon::Flag,
                "pref-restore" => Icon::Clock,
                _ => Icon::Spark,
            }
            .draw(16., if enabled { t.cyan } else { t.quiet }),
        )
        .child(
            col()
                .gap(ITEM_GAP)
                .grow(1.)
                .min_w(0.)
                .child(label(title, UI_BODY, t.ink))
                .child(label(detail, UI_DETAIL, t.muted).wrap()),
        )
        .child(control);
    activate_control(toggle, move |s: &mut SettingsWindow, tx| s.change(tx, edit))
}
pub(crate) fn view(s: &SettingsWindow, cx: &mut Cx<SettingsWindow>) -> El {
    let ui = s.prefs;
    let system_dark = cx.system_dark();
    let chrome = cx.chrome_insets();
    let palette = theme(ui, system_dark);
    let t = Theme {
        border: palette.separator,
        ..palette
    };
    cx.help_look(icons::help_look(t));
    i18n::render(ui.language, || {
        let mut header = row()
            .key("settings-titlebar")
            .h(TITLEBAR_HEIGHT)
            .center()
            .px(PANEL_INSET + chrome.leading.max(chrome.trailing))
            .fill(t.chrome)
            .child(
                label(
                    if s.about {
                        "About GNSScope"
                    } else {
                        "Settings"
                    },
                    TITLE,
                    t.ink,
                )
                .key("settings-title"),
            );
        if chrome.height > 0. {
            header = header.window_drag();
        }
        let content = if s.about {
            about::view(s, t)
        } else {
            panel(t)
                .gap(GROUP_GAP)
                .child(language(t, ui))
                .child(
                    col()
                        .gap(RELATED_GAP)
                        .child(divider(t))
                        .child(label("APPEARANCE", SECTION, t.muted))
                        .child(appearance(t, ui))
                        .child(palettes(t, ui))
                        .child(accents(t, ui, ui.scheme.is_light(system_dark))),
                )
                .child(
                    col()
                        .gap(RELATED_GAP)
                        .child(divider(t))
                        .child(label("WORKSPACE", SECTION, t.muted))
                        .child(switch(
                            t,
                            "pref-events",
                            "Timeline markers",
                            "Show acquisition, tracking and positioning events.",
                            ui.timeline_events,
                            |p| p.timeline_events = !p.timeline_events,
                        ))
                        .child(divider(t))
                        .child(switch(
                            t,
                            "pref-restore",
                            "Reopen last run",
                            "Restore the workspace for the last viewed completed run at launch.",
                            ui.restore_run,
                            |p| p.restore_run = !p.restore_run,
                        ))
                        .child(divider(t))
                        .child(switch(
                            t,
                            "pref-launch",
                            "Launch animation",
                            "Play once at startup. Click or press Esc to skip.",
                            ui.startup_animation,
                            |p| p.startup_animation = !p.startup_animation,
                        )),
                )
        };
        let reset = button(
            t,
            "settings-reset",
            "Restore defaults",
            false,
            ui == Preferences::default() && !s.failed,
        )
        .on_press_tx(|s: &mut SettingsWindow, tx| s.change(tx, |p| *p = Preferences::default()));
        let status = if s.failed {
            "Could not save settings"
        } else {
            "Changes save automatically"
        };
        let footer = row()
            .key("settings-footer")
            .center_y()
            .px(PANEL_INSET)
            .py(RELATED_GAP)
            .gap(RELATED_GAP)
            .fill(t.chrome)
            .child(if s.about {
                activate_control(
                    button(t, "settings-back", "Back to settings", false, false),
                    |s: &mut SettingsWindow, tx| {
                        s.about = false;
                        tx.focus_when_shown("settings-about", true);
                    },
                )
            } else {
                reset
            })
            .child(
                label(
                    if s.about && !s.failed { "" } else { status },
                    UI_DETAIL,
                    if s.failed { t.danger } else { t.muted },
                )
                .grow(1.)
                .min_w(0.)
                .truncate()
                .role("status"),
            )
            .children((!s.about).then(|| {
                activate_control(
                    button(t, "settings-about", "About", false, false),
                    |s: &mut SettingsWindow, tx| {
                        s.about = true;
                        s.copied = None;
                        s.link_failed = false;
                        tx.focus_when_shown("about-copy", true);
                    },
                )
            }))
            .child(
                button(t, "settings-done", "Done", true, false)
                    .default_button()
                    .px(20.)
                    .on_press_tx(|_: &mut SettingsWindow, tx: &mut Tx| tx.close_window()),
            );
        col()
            .key("settings-window")
            .on_mount(|_: &mut SettingsWindow, tx| {
                let (sans, mono) = crate::typography::FAMILIES;
                tx.set_font_families(sans, mono);
            })
            .w_full()
            .h_full()
            .pt(chrome.top)
            .fill(t.base)
            .child(header)
            .child(divider(t))
            .child(
                scroll_pane(
                    if s.about {
                        "about-scroll"
                    } else {
                        "settings-scroll"
                    },
                    content,
                )
                .fill(t.panel),
            )
            .child(divider(t))
            .child(footer)
    })
}

//! Retained, independently movable Settings window. The rail and active
//! section stay visible while the content scrolls inside the right pane.
use super::*;
use crate::preferences::{Accent, Language, Palette, Scheme, Section, SettingsWindow};
use rune::Tx;

mod artwork;
mod software;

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

const SECTIONS: [(Section, &str, &str, Icon); 4] = [
    (
        Section::General,
        "settings-general",
        "General",
        Icon::Settings,
    ),
    (
        Section::Appearance,
        "settings-appearance",
        "Appearance",
        Icon::Theme,
    ),
    (
        Section::Updates,
        "settings-updates",
        "Updates",
        Icon::Update,
    ),
    (Section::About, "settings-about", "About", Icon::Info),
];

fn rail(s: &SettingsWindow, t: Theme, width: f32) -> El {
    let mut tabs = col()
        .key("settings-navigation")
        .role("tablist")
        .label(i18n::tr("Settings"))
        .gap(sidebar::ROW_GAP);
    for (section, key, title, icon) in SECTIONS {
        let active = section == s.section;
        let ink = if active { t.ink } else { t.muted };
        let tab = icons::with_leading_icon(navigation(row(), t, active), t, icon, ink, false)
            .key(key)
            .role("tab")
            .checked(active)
            .label(i18n::tr(title))
            .h(32.)
            .center_y()
            .px(RELATED_GAP)
            .gap(RELATED_GAP)
            .child(
                label(title, if active { NAV_ACTIVE } else { NAV_LABEL }, ink).group_color(t.ink),
            );
        tabs = tabs.child(activate_control(tab, move |s: &mut SettingsWindow, _| {
            s.navigate(section)
        }));
    }
    let tabs = tabs.on_key_preview(|s: &mut SettingsWindow, e, tx| {
        let Some(i) = SECTIONS
            .iter()
            .position(|(_, key, ..)| tx.focused() == Some(*key))
        else {
            return false;
        };
        let next = match e.key {
            rune::Key::Down => (i + 1) % SECTIONS.len(),
            rune::Key::Up => (i + SECTIONS.len() - 1) % SECTIONS.len(),
            rune::Key::Home => 0,
            rune::Key::End => SECTIONS.len() - 1,
            _ => return false,
        };
        let (section, key, ..) = SECTIONS[next];
        s.navigate(section);
        tx.focus(key, true);
        true
    });
    let can_reset = s.prefs != Preferences::default() || s.failed;
    col()
        .w(width)
        .px(RELATED_GAP)
        .pb(GROUP_GAP)
        .gap(GROUP_GAP)
        .fill(t.chrome)
        .child(
            row()
                .h(28.)
                .pl(RELATED_GAP)
                .center_y()
                .child(label("Settings", sidebar::DOCK_TITLE, t.ink).key("settings-title")),
        )
        .child(tabs)
        .child(el().grow(1.))
        .child(activate_control(
            navigation(row(), t, false)
                .key("settings-reset")
                .label(i18n::tr("Restore defaults"))
                .h(CONTROL_SIZE)
                .px(RELATED_GAP)
                .center_y()
                .disabled(!can_reset)
                .focusable(can_reset)
                .child(label("Restore defaults", NAV_DETAIL, t.quiet).group_color(t.ink)),
            |s: &mut SettingsWindow, tx| s.change(tx, |p| *p = Preferences::default()),
        ))
}

fn option(key: &'static str, name: &str, active: bool, t: Theme) -> El {
    navigation(row(), t, active)
        .key(key)
        .role("radio")
        .label(name)
        .checked(active)
        .center()
}

fn choice<T: Copy + Eq + 'static>(
    t: Theme,
    key: &'static str,
    title: &str,
    selected: T,
    choices: &[(T, &'static str, &str)],
    change: fn(&mut Preferences, T),
) -> El {
    let mut group = row()
        .key(key)
        .role("radiogroup")
        .label(title)
        .padding(2.)
        .gap(2.)
        .radius(8.)
        .fill(t.ink.alpha(0.055));
    for &(value, id, name) in choices {
        let active = value == selected;
        let control = option(id, name, active, t)
            .px(12.)
            .h(CONTROL_SIZE)
            .fill(if active { t.panel } else { Color::TRANSPARENT })
            .border(
                1.,
                if active {
                    t.ink.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                },
            )
            .child(literal(
                name,
                if active { NAV_ACTIVE } else { NAV_LABEL },
                if active { t.ink } else { t.muted },
            ));
        group = group.child(activate_control(
            control,
            move |s: &mut SettingsWindow, tx| s.change(tx, |p| change(p, value)),
        ));
    }
    row()
        .center_y()
        .gap(RELATED_GAP)
        .flex_wrap()
        .justify_between()
        .child(literal(title, UI_BODY, t.ink))
        .child(group)
}

fn switch(
    t: Theme,
    key: &'static str,
    title: &str,
    detail: &str,
    enabled: bool,
    edit: fn(&mut Preferences),
) -> El {
    let toggle = navigation(row(), t, false)
        .key(key)
        .role("switch")
        .label(i18n::tr(title))
        .checked(enabled)
        .description(i18n::tr(detail))
        .center_y()
        .py(ITEM_GAP)
        .gap(PANEL_INSET)
        .child(
            col()
                .gap(ITEM_GAP)
                .grow(1.)
                .min_w(0.)
                .child(label(title, UI_BODY, t.ink).wrap())
                .children((!detail.is_empty()).then(|| label(detail, BODY, t.quiet).wrap())),
        )
        .child(switch_indicator(t, enabled));
    activate_control(toggle, move |s: &mut SettingsWindow, tx| s.change(tx, edit))
}

fn general(ui: Preferences, t: Theme, compact: bool) -> El {
    col()
        .key("settings-general-page")
        .gap(if compact { RELATED_GAP } else { GROUP_GAP })
        .child(choice(
            t,
            "language",
            &i18n::tr("Language"),
            ui.language,
            &[
                (Language::English, "language-en", "English"),
                (Language::Chinese, "language-zh", "简体中文"),
            ],
            |p, v| p.language = v,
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
            "pref-events",
            "Timeline markers",
            "Show acquisition, tracking and positioning events.",
            ui.timeline_events,
            |p| p.timeline_events = !p.timeline_events,
        ))
        .child(divider(t))
        .child(switch(
            t,
            "pref-launch",
            "Launch animation",
            "Play once at startup. Click or press Esc to skip.",
            ui.startup_animation,
            |p| p.startup_animation = !p.startup_animation,
        ))
}

// A small workbench in the actual palette, split at the center for System.
fn sample(ui: Preferences, light: bool) -> El {
    let t = theme(
        Preferences {
            scheme: if light { Scheme::Light } else { Scheme::Dark },
            ..ui
        },
        false,
    );
    row()
        .w(0.)
        .grow(1.)
        .h_full()
        .fill(t.panel)
        .child(
            col()
                .fill(t.sidebar)
                .w(23.)
                .padding(4.)
                .gap(5.)
                .child(el().h(5.).radius(2.).fill(t.cyan.alpha(0.6)))
                .child(el().h(3.).radius(1.5).fill(t.quiet.alpha(0.35)))
                .child(el().h(3.).radius(1.5).fill(t.quiet.alpha(0.35))),
        )
        .child(
            canvas_with(move |[w, h], _| {
                let points = [0.76, 0.58, 0.63, 0.37, 0.46, 0.25, 0.34, 0.21];
                Shape::new().stroke(
                    points
                        .iter()
                        .enumerate()
                        .map(|(i, y)| [i as f32 * w / 7., y * h])
                        .collect::<Vec<_>>(),
                    1.6,
                    t.cyan,
                )
            })
            .min_w(0.)
            .grow(1.)
            .h_full(),
        )
}

fn appearance(ui: Preferences, t: Theme) -> El {
    let mut modes = row()
        .key("appearance")
        .role("radiogroup")
        .label(i18n::tr("Theme"))
        .gap(RELATED_GAP);
    for (mode, key, title) in [
        (Scheme::System, "scheme-system", "System"),
        (Scheme::Light, "scheme-light", "Light"),
        (Scheme::Dark, "scheme-dark", "Dark"),
    ] {
        let active = ui.scheme == mode;
        let name = i18n::tr(title);
        let preview = row()
            .key(format!("{key}-preview"))
            .h(58.)
            .w_full()
            .padding(4.)
            .radius(CONTROL_RADIUS)
            .border(
                if active { 1.5 } else { 1. },
                if active { t.cyan } else { t.border },
            )
            .children((mode != Scheme::Dark).then(|| sample(ui, true)))
            .children((mode != Scheme::Light).then(|| sample(ui, false)));
        let tab = option(key, &name, active, t)
            .w(0.)
            .min_w(0.)
            .grow(1.)
            .fill(Color::TRANSPARENT)
            .child(
                col().w_full().gap(RELATED_GAP).child(preview).child(
                    row()
                        .center()
                        .gap(ITEM_GAP)
                        .children(active.then(|| Icon::Check.draw(13., t.cyan)))
                        .child(literal(
                            name,
                            NAV_LABEL,
                            if active { t.ink } else { t.muted },
                        )),
                ),
            );
        modes = modes.child(activate_control(tab, move |s: &mut SettingsWindow, tx| {
            s.change(tx, |p| p.scheme = mode)
        }));
    }
    let mut accents = row()
        .key("accent")
        .role("radiogroup")
        .label(i18n::tr("Accent color"))
        .gap(ITEM_GAP);
    let mut name = "";
    for (accent, key, title) in [
        (Accent::Teal, "accent-teal", "Teal"),
        (Accent::Blue, "accent-blue", "Blue"),
        (Accent::Violet, "accent-violet", "Violet"),
        (Accent::Green, "accent-green", "Green"),
        (Accent::Rose, "accent-rose", "Rose"),
    ] {
        let active = ui.accent == accent;
        if active {
            name = title;
        }
        let ink = color(ui.palette.accent_hex(accent, t.light));
        let disc = el()
            .size(20., 20.)
            .radius(10.)
            .center()
            .fill(ink)
            .children(active.then(|| Icon::Check.draw(14., t.panel)));
        let control = option(key, &i18n::tr(title), active, t)
            .help(i18n::tr(title))
            .help_delay(HELP_DELAY)
            .size(CONTROL_SIZE, CONTROL_SIZE)
            .radius(14.)
            .fill(Color::TRANSPARENT)
            .border(1., if active { ink } else { Color::TRANSPARENT })
            .child(disc);
        accents = accents.child(activate_control(
            control,
            move |s: &mut SettingsWindow, tx| s.change(tx, |p| p.accent = accent),
        ));
    }
    let l = ui.language;
    col()
        .key("settings-appearance-page")
        .gap(GROUP_GAP)
        .child(label("Theme", UI_BODY, t.ink))
        .child(modes)
        .child(divider(t))
        .child(choice(
            t,
            "palette",
            l.choose("Color palette", "配色方案"),
            ui.palette,
            &[
                (
                    Palette::Graphite,
                    "palette-graphite",
                    l.choose("Graphite", "石墨"),
                ),
                (
                    Palette::ClassicBlue,
                    "palette-classic-blue",
                    l.choose("Classic blue", "经典蓝"),
                ),
            ],
            |p, v| p.palette = v,
        ))
        .child(divider(t))
        .child(
            row()
                .center_y()
                .gap(RELATED_GAP)
                .flex_wrap()
                .child(label("Accent color", UI_BODY, t.ink).grow(1.))
                .child(label(name, BODY, t.muted).key("active-accent"))
                .child(accents),
        )
}

pub(crate) fn view(s: &SettingsWindow, cx: &mut Cx<SettingsWindow>) -> El {
    let ui = s.prefs;
    let chrome = cx.chrome_insets();
    let palette = Theme::for_window(ui, cx);
    let t = Theme {
        border: palette.separator,
        ..palette
    };
    let [w, h] = cx.layout_size("settings-window").unwrap_or([744., 488.]);
    let small = w < 630.;
    let compact = h - chrome.top < 450.;
    let (width, padding) = if small { (132., 16.) } else { (172., 32.) };
    let about = s.section == Section::About;
    let surface = if about { Color::TRANSPARENT } else { t.panel };
    cx.help_look(icons::help_look(t));
    i18n::render(ui.language, || {
        let mut header = row()
            .key("settings-titlebar")
            .h(if chrome.height > 0. {
                TITLEBAR_HEIGHT
            } else {
                20.
            })
            .fill(if about { Color::TRANSPARENT } else { t.chrome })
            .child(el().w(width).fill(t.chrome))
            .child(el().grow(1.).fill(surface));
        if chrome.height > 0. {
            header = header.window_drag();
        }
        let (title, scroll, content) = match s.section {
            Section::General => ("General", "general-scroll", general(ui, t, compact)),
            Section::Appearance => ("Appearance", "appearance-scroll", appearance(ui, t)),
            Section::Updates => (
                "Updates",
                "updates-scroll",
                software::updates(s, t, compact),
            ),
            Section::About => (
                "About",
                "about-scroll",
                software::about(s, t, w - width, compact),
            ),
        };
        let page = col()
            .grow(1.)
            .min_w(0.)
            .fill(surface)
            .children((!about).then(|| {
                row().h(28.).px(padding).center_y().child(
                    label(title, TextStyle::new(20., 590.).tracking(-0.4), t.ink)
                        .key("settings-heading"),
                )
            }))
            .child(scroll_pane(
                scroll,
                content
                    .px(padding)
                    .pt(if compact { 12. } else { 24. })
                    .pb(if compact { 10. } else { 20. }),
            ))
            .children(s.failed.then(|| {
                row()
                    .px(padding)
                    .py(RELATED_GAP)
                    .gap(RELATED_GAP)
                    .center_y()
                    .child(
                        label("Could not save settings", BODY, t.danger)
                            .role("status")
                            .grow(1.),
                    )
                    .child(activate_control(
                        button(t, "settings-retry", "Save again", false, false),
                        |s: &mut SettingsWindow, tx| s.change(tx, |_| {}),
                    ))
            }))
            .children((!s.failed && !compact && !about).then(|| {
                row()
                    .px(padding)
                    .py(PANEL_INSET)
                    .child(label("Changes save automatically", UI_DETAIL, t.quiet).role("status"))
            }));
        col()
            .key("settings-window")
            .on_mount(|_: &mut SettingsWindow, tx: &mut Tx| {
                let (sans, mono) = crate::typography::FAMILIES;
                tx.set_font_families(sans, mono);
            })
            .w_full()
            .h_full()
            .pt(chrome.top)
            .fill(t.base)
            .children(about.then(|| artwork::backdrop(t, width, compact)))
            .child(header)
            .child(
                row()
                    .grow(1.)
                    .min_h(0.)
                    .child(rail(s, t, width))
                    .child(page),
            )
    })
}

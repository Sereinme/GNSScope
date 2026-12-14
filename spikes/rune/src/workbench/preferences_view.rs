//! UI for the retained, independently movable Settings window.
use super::*;
use crate::preferences::{Accent, Language, Scheme, SettingsWindow};
use rune::Tx;

const SECTION: TextStyle = TextStyle::new(11., 660.).tracking(0.85);
const ITEM: TextStyle = TextStyle::new(13., 570.);
const NOTE: TextStyle = TextStyle::new(11.5, 460.);

pub(super) fn gear(t: Theme) -> El {
    let point = |a: f32, r: f32| [10. + r * a.cos(), 10. + r * a.sin()];
    let teeth = (0..=64)
        .map(|i| {
            let r = match i % 8 {
                0 | 1 | 7 => 8.7,
                2 | 6 => 6.95,
                _ => 6.65,
            };
            point(i as f32 * std::f32::consts::TAU / 64., r)
        })
        .collect::<Vec<_>>();
    let ring = (0..=32)
        .map(|i| point(i as f32 * std::f32::consts::TAU / 32., 2.85))
        .collect::<Vec<_>>();
    let shape = Shape::new()
        .stroke(teeth, 1.45, t.ink)
        .stroke(ring, 1.45, t.ink);
    el().key("open-settings")
        .role("button")
        .label(i18n::tr("Settings…"))
        .help(format!("{}   ⌘,", i18n::tr("Settings")))
        .focusable(true)
        .focus_ring(1.5, 1., t.cyan)
        .cursor(Cursor::Pointer)
        .size(29., 28.)
        .min_w(29.)
        .radius(5.)
        .center()
        .hover(t.cyan.alpha(0.13))
        .press(t.cyan.alpha(0.24))
        .child(canvas(shape).size(20., 20.))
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
        .radius(6.)
        .center()
        .hover(t.cyan.alpha(0.12))
        .press(t.cyan.alpha(0.19))
}
fn language(t: Theme, ui: Preferences) -> El {
    let mut group = row()
        .key("language")
        .role("radiogroup")
        .label(i18n::tr("Language"))
        .padding(3.)
        .gap(3.)
        .fill(t.field)
        .radius(8.)
        .border(1., t.border);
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
                    t.cyan.alpha(0.14)
                } else {
                    Color::TRANSPARENT
                })
                .child(label(name, ITEM, if selected { t.cyan } else { t.muted }))
                .on_press_tx(move |s: &mut SettingsWindow, tx| {
                    s.change(tx, |p| p.language = value)
                }),
        );
    }
    row()
        .center_y()
        .child(label("Language", ITEM, t.ink).grow(1.))
        .child(group)
}

// The sample panel uses the same palette as the selected workbench theme.
fn thumbnail(kind: Scheme, accent: Accent) -> El {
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
                    accent,
                    ..Default::default()
                },
                false,
            );
            let panel = if light {
                color("#f8fbff")
            } else {
                color("#19293b")
            };
            let rect = |mut g: Shape, x0: f32, y0: f32, x1: f32, y1: f32, c: Color| {
                let left = x0.max(a);
                let right = x1.min(b);
                if right > left {
                    g = g.fill(vec![[left, y0], [right, y0], [right, y1], [left, y1]], c);
                }
                g
            };
            shape = rect(shape, 0., 0., w, h, theme.base);
            shape = rect(shape, 0., 0., w, 9., panel);
            shape = rect(shape, 0., 11., w * 0.24, h, panel);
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
    .radius(4.)
}
fn appearance(t: Theme, ui: Preferences) -> El {
    let mut options = row()
        .key("appearance")
        .role("radiogroup")
        .label(i18n::tr("Appearance"))
        .gap(10.);
    for (mode, key, title) in [
        (Scheme::System, "scheme-system", "System"),
        (Scheme::Light, "scheme-light", "Light"),
        (Scheme::Dark, "scheme-dark", "Dark"),
    ] {
        let active = mode == ui.scheme;
        let name = i18n::tr(title);
        let caption = row()
            .gap(6.)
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
            .grow(1.)
            .padding(5.)
            .border(
                if active { 1.5 } else { 1. },
                if active { t.cyan } else { t.border },
            )
            .fill(if active { t.cyan.alpha(0.06) } else { t.field })
            .child(
                col()
                    .w_full()
                    .gap(5.)
                    .child(thumbnail(mode, ui.accent))
                    .child(caption),
            )
            .on_press_tx(move |s: &mut SettingsWindow, tx| s.change(tx, |p| p.scheme = mode));
        options = options.child(pick);
    }
    options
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
        .gap(9.)
        .center_y();
    let mut name = "";
    for (value, key, title) in colors {
        let active = ui.accent == value;
        if active {
            name = title;
        }
        let ink = color(value.hex(light));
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
                .size(27., 27.)
                .radius(14.)
                .border(1.5, if active { ink } else { Color::TRANSPARENT })
                .child(disc)
                .on_press_tx(move |s: &mut SettingsWindow, tx| s.change(tx, |p| p.accent = value)),
        );
    }
    row()
        .center_y()
        .gap(13.)
        .child(label("Accent color", ITEM, t.ink).grow(1.))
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
    row()
        .key(key)
        .role("switch")
        .label(i18n::tr(title))
        .checked(enabled)
        .description(i18n::tr(detail))
        .focusable(true)
        .cursor(Cursor::Pointer)
        .focus_ring(1., 2., t.cyan)
        .radius(4.)
        .center_y()
        .gap(10.)
        .child(
            col()
                .gap(3.)
                .grow(1.)
                .min_w(0.)
                .child(label(title, ITEM, t.ink))
                .child(label(detail, NOTE, t.quiet).wrap()),
        )
        .child(control)
        .on_press_tx(move |s: &mut SettingsWindow, tx| s.change(tx, edit))
}
fn section(t: Theme) -> El {
    col()
        .padding(14.)
        .gap(12.)
        .border(1., t.border)
        .fill(t.panel)
        .radius(10.)
}

pub(crate) fn view(s: &SettingsWindow, cx: &mut Cx<SettingsWindow>) -> El {
    let ui = s.prefs;
    let system_dark = cx.system_dark();
    let chrome = cx.chrome_insets();
    let t = theme(ui, system_dark);
    i18n::render(ui.language, || {
        let mut header = row()
            .key("settings-titlebar")
            .h(TITLEBAR_HEIGHT)
            .center()
            .px(12. + chrome.leading.max(chrome.trailing))
            .fill(t.panel)
            .child(label("Settings", TextStyle::new(14., 650.), t.ink).key("settings-title"));
        if chrome.height > 0. {
            header = header.window_drag();
        }
        let content = col()
            .padding(20.)
            .gap(10.)
            .child(section(t).py(10.).child(language(t, ui)))
            .child(label("APPEARANCE", SECTION, t.muted).pt(5.))
            .child(
                section(t)
                    .child(appearance(t, ui))
                    .child(divider(t))
                    .child(accents(t, ui, ui.scheme.is_light(system_dark))),
            )
            .child(label("WORKSPACE", SECTION, t.muted).pt(5.))
            .child(
                section(t)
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
                        "Restore the latest completed analysis at launch.",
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
            );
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
            .px(20.)
            .py(12.)
            .gap(12.)
            .fill(t.panel)
            .child(reset)
            .child(
                label(status, NOTE, if s.failed { t.danger } else { t.quiet })
                    .grow(1.)
                    .min_w(0.)
                    .truncate()
                    .role("status"),
            )
            .child(
                button(t, "settings-done", "Done", true, false)
                    .default_button()
                    .px(20.)
                    .on_press_tx(|_: &mut SettingsWindow, tx: &mut Tx| tx.close_window()),
            );
        col()
            .key("settings-window")
            .w_full()
            .h_full()
            .pt(chrome.top)
            .fill(t.base)
            .child(header)
            .child(divider(t))
            .child(scroll_pane("settings-scroll", content))
            .child(divider(t))
            .child(footer)
    })
}

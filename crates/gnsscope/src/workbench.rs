use crate::receiver::Source;
use crate::{Dock, Selection, State, Status};

mod archive_view;
pub(crate) use archive_view::{Landmarks, RunMenu, open_search};
mod cm_view;
pub(crate) mod comparison;
mod component_view;
mod config_view;
mod context_menu;
mod controls;
use controls::{ButtonStyle, choice_chip, choice_frame, segment_bar, text_segment};
mod l2c_view;
pub(crate) use context_menu::ContextMenu;
pub(crate) mod diagnostics;
mod draft;
mod fix_time;
mod icons;
use icons::{HELP_DELAY, Icon, command_key, icon_button};
mod launch;
pub(crate) mod observations;
pub(crate) mod preferences_view;
pub(crate) use launch::Launch;
mod locked;
mod loss_view;
pub(crate) mod paper;
mod research_view;
mod shell;
pub(crate) use shell::Action as CommandAction;
mod sidebar;
mod table;
use crate::{
    i18n,
    preferences::{Palette, Preferences},
    typography::{
        BODY, CAPTION, KEY_READING, MONO, NAV_ACTIVE, NAV_DETAIL, NAV_LABEL, READING,
        READING_LABEL, SECTION, TITLE, UI_BODY, UI_DETAIL,
    },
};
mod timeline;
use crate::Page;
use rune::color::hex;
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, Cx, El, Phase, ScrollSpec, Shape, Transition, canvas, canvas_with, col, el, row,
    text,
};
pub(crate) use timeline::{MarkerCache, Scrub};

pub(crate) const TITLEBAR_HEIGHT: f32 = 44.0;
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) const TITLEBAR: rune::Titlebar = rune::Titlebar::new(TITLEBAR_HEIGHT);
const PANEL_INSET: f32 = 12.0;
const ITEM_GAP: f32 = 4.0;
const RELATED_GAP: f32 = 8.0;
const GROUP_GAP: f32 = 16.0;
const CONTROL_RADIUS: f32 = 6.0;
const SECTION_RULE: f32 = 1.;
const CONTROL_SIZE: f32 = 28.;
const PLOT_PAD: f32 = 7.0;
const SPECTRUM_FLOOR: f32 = -100.0;
const AXIS_LABEL: TextStyle = TextStyle::new(10.5, 500.0)
    .mono()
    .features("'tnum' 1")
    .tracking(0.08);

#[derive(Clone, Copy)]
struct Theme {
    light: bool,
    reduced_motion: bool,
    content_width: f32,
    base: Color,
    panel: Color,
    field: Color,
    border: Color,
    chrome: Color,
    sidebar: Color,
    separator: Color,
    grid: Color,
    ink: Color,
    muted: Color,
    quiet: Color,
    amber: Color,
    cyan: Color,
    danger: Color,
}

impl Theme {
    fn subtle(self) -> Color {
        self.panel
            .mix(self.ink, if self.light { 0.065 } else { 0.020 })
    }

    fn outline(self) -> Color {
        self.ink.alpha(if self.light { 0.12 } else { 0.10 })
    }

    fn hover_outline(self) -> Color {
        self.ink.alpha(0.24)
    }

    // Transparent guides retain their contrast on both panel and field fills.
    fn plot_grid(self) -> Color {
        self.ink.alpha(if self.light { 0.072 } else { 0.085 })
    }

    fn plot_axis(self) -> Color {
        self.ink.alpha(if self.light { 0.24 } else { 0.22 })
    }

    /// Only the new keyed surface fades in. The old surface and its input
    /// targets leave together, even when several tabs are chosen in one frame.
    fn enter(self, opacity: f32) -> Transition {
        let mut transition = Transition::none();
        if !self.reduced_motion {
            transition.insertion.opacity = opacity;
            transition.springs.enter = rune::Spring::new(0.14, 0.);
        }
        transition
    }

    fn for_window<S: 'static>(ui: Preferences, cx: &mut Cx<S>) -> Self {
        let palette = Self {
            reduced_motion: cx.system_reduced_motion() || cx.is_reduced_motion(),
            ..theme(ui, cx.system_dark())
        };
        // Window controls follow the chosen application theme, even when the OS differs.
        cx.caption_color(palette.ink);
        palette
    }

    fn stacked(self) -> bool {
        self.content_width - 2. * PANEL_INSET < 745.
    }
}

fn theme(ui: Preferences, system_dark: bool) -> Theme {
    let light = ui.scheme.is_light(system_dark);
    let accent = color(ui.palette.accent_hex(ui.accent, light));
    match (ui.palette, light) {
        (Palette::Graphite, false) => Theme {
            light,
            reduced_motion: false,
            content_width: 0.,
            base: color("#111214"),
            panel: color("#17181b"),
            field: color("#111214"),
            border: color("#3a3c43"),
            chrome: color("#1c1d21"),
            sidebar: color("#1c1d21"),
            separator: color("#313238"),
            grid: color("#2b2d31"),
            ink: color("#f0f1f3"),
            muted: color("#bec0c7"),
            quiet: color("#9c9fa8"),
            amber: color("#ecc479"),
            cyan: accent,
            danger: color("#f4909b"),
        },
        (Palette::Graphite, true) => Theme {
            light,
            reduced_motion: false,
            content_width: 0.,
            base: color("#f2f2f4"),
            panel: color("#ffffff"),
            field: color("#f6f6f7"),
            border: color("#d0d1d7"),
            chrome: color("#f8f8f9"),
            sidebar: color("#f3f3f5"),
            separator: color("#dadbe0"),
            grid: color("#e6e6e9"),
            ink: color("#202126"),
            muted: color("#44464f"),
            quiet: color("#5d606c"),
            amber: color("#87520b"),
            cyan: accent,
            danger: color("#aa3149"),
        },
        (Palette::ClassicBlue, true) => Theme {
            light,
            reduced_motion: false,
            content_width: 0.,
            base: color("#e6edf3"),
            panel: color("#fdfefe"),
            field: color("#f2f6fa"),
            border: color("#cbd8e3"),
            chrome: color("#f7f8fa"),
            sidebar: color("#eff2f5"),
            separator: color("#cdd5df"),
            grid: color("#dce5ed"),
            ink: color("#112438"),
            muted: color("#38536a"),
            quiet: color("#526d83"),
            amber: color("#a75a0b"),
            cyan: accent,
            danger: color("#bf394e"),
        },
        (Palette::ClassicBlue, false) => Theme {
            light,
            reduced_motion: false,
            content_width: 0.,
            base: color("#0c121b"),
            panel: color("#131e2b"),
            field: color("#101925"),
            border: color("#273748"),
            chrome: color("#202630"),
            sidebar: color("#1a222d"),
            separator: color("#354150"),
            grid: color("#263747"),
            ink: color("#eaf2fa"),
            muted: color("#b6c7d9"),
            quiet: color("#8da4bb"),
            amber: color("#f4bd6a"),
            cyan: accent,
            danger: color("#ff8293"),
        },
    }
}

fn color(value: &str) -> Color {
    hex(value).expect("valid palette color")
}

#[derive(Clone, Copy)]
struct SatelliteFocus(Option<u8>);

impl SatelliteFocus {
    fn among(selected: Option<u8>, prns: impl IntoIterator<Item = u8>) -> Self {
        Self(selected.filter(|&prn| prns.into_iter().any(|visible| visible == prn)))
    }

    fn selected(self, prn: u8) -> bool {
        self.0 == Some(prn)
    }

    fn muted(self, prn: u8) -> bool {
        self.0.is_some() && !self.selected(prn)
    }

    fn ink(self, prn: u8, normal: Color, t: Theme) -> Color {
        if self.muted(prn) {
            satellite_gray(t)
        } else {
            normal
        }
    }

    fn text(self, prn: u8, normal: Color, t: Theme) -> Color {
        if self.muted(prn) {
            if t.light {
                t.quiet
            } else {
                t.ink.mix(satellite_gray(t), 0.55)
            }
        } else {
            normal
        }
    }

    fn prn_text(self, prn: u8, normal: Color, t: Theme) -> Color {
        if self.selected(prn) {
            satellite_color(prn, t)
        } else {
            self.text(prn, normal, t)
        }
    }

    /// Separate the sample from the cursor line. A ring also identifies the
    /// selected trace without relying on hue. Draw only for a reported sample.
    fn cursor_mark(
        self,
        shape: Shape,
        [x, y]: [f32; 2],
        prn: u8,
        ink: Color,
        background: Color,
        radius: f32,
    ) -> Shape {
        let disk = |shape: Shape, r: f32, color| {
            shape.rounded_rect([x - r, y - r, r * 2., r * 2.], r, color)
        };
        if self.muted(prn) {
            return disk(shape, radius * 0.64, ink);
        }
        let r = if self.selected(prn) {
            radius * 1.4
        } else {
            radius
        };
        let shape = disk(disk(shape, r + 1., background), r, ink);
        if self.selected(prn) {
            disk(shape, r * 0.4, background)
        } else {
            shape
        }
    }
}

fn satellite_gray(t: Theme) -> Color {
    color(if t.light { "#9a9a9a" } else { "#606060" })
}

fn satellite_color(prn: u8, t: Theme) -> Color {
    let hue = (f32::from(prn) * 137.508).rem_euclid(360.0);
    let (lightness, chroma) = if t.light { (0.48, 0.14) } else { (0.78, 0.09) };
    rune::color::oklch(lightness, chroma, hue)
}

fn label(value: impl Into<String>, style: TextStyle, ink: Color) -> El {
    literal(i18n::display(value.into()), style, ink)
}
// A file can be named "Settings" or "Signal". Keep user-owned labels literal.
fn source_title(source: &Source) -> String {
    if matches!(source, Source::File { .. }) {
        source.name()
    } else {
        i18n::display(source.name())
    }
}
fn literal(value: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(value.into()).font(style).color(ink)
}

/// Preserve the original string for accessibility, copying and right alignment.
/// Only style a unit attached to one number, never a timestamp or compound label.
fn reading(t: Theme, value: String, ink: Color) -> El {
    if value == "—" {
        return literal(value, MONO, t.quiet);
    }
    let unit = value.find(|c: char| !c.is_ascii_digit() && !matches!(c, '+' | '-' | '−' | '.'));
    if unit == Some(0) {
        return literal(value, MONO, ink);
    }
    if let Some(start) = unit.filter(|&start| {
        matches!(
            &value[start..],
            "°" | " m" | " m/s" | " s" | " ms" | " Hz" | " dB-Hz" | " chip" | "×" | " %"
        )
    }) {
        let span = rune::Span::new(start, value.len())
            .weight(450.)
            .size(11.)
            .color(t.quiet);
        return literal(value, READING, ink).spans([span]);
    }
    literal(value, READING, ink)
}
fn input_field(t: Theme, edit: &rune::TextEdit, style: TextStyle) -> El {
    rune::text_input(edit, style)
        .min_w(0.)
        .padding(6.)
        .color(t.ink)
        .radius(CONTROL_RADIUS)
        .fill(if t.light { t.panel } else { t.field })
        .border(1., t.outline())
        .hover_border(t.hover_outline())
        .focus_ring(1.5, 0., t.cyan)
}

fn value_input(t: Theme, edit: &rune::TextEdit) -> El {
    input_field(t, edit, MONO).single_line().h(CONTROL_SIZE)
}

fn empty_message(t: Theme, message: impl Into<String>) -> El {
    label(message, BODY, t.quiet).min_w(0.).wrap()
}
// The analysis dock paints a single surface. Two adjacent insets supply the
// entire space between instruments, even when columns collapse into a stack.
fn panel() -> El {
    col().min_w(0.).padding(PANEL_INSET).gap(RELATED_GAP)
}

fn analysis_section(key: &'static str) -> El {
    panel().key(key)
}

fn section_title(t: Theme, icon: Icon, title: impl Into<String>) -> El {
    row()
        .center_y()
        .gap(6.)
        .min_h(20.)
        .child(icon.draw(16., t.muted))
        .child(label(title, TITLE, t.ink).role("heading"))
}

fn heading(t: Theme, icon: Icon, title: &str, detail: impl Into<String>) -> El {
    let detail = detail.into();
    row()
        .center_y()
        .justify_between()
        .flex_wrap()
        .gaps(ITEM_GAP, RELATED_GAP)
        .child(section_title(t, icon, title))
        .children((!detail.is_empty()).then(|| label(detail, NAV_DETAIL, t.quiet).wrap()))
}

fn satellite_heading(t: Theme, icon: Icon, title: &str, prn: Option<u8>) -> El {
    let Some(prn) = prn else {
        return heading(t, icon, title, "—");
    };
    heading(t, icon, title, "").child(label(
        format!("G{prn:02}"),
        NAV_DETAIL,
        satellite_color(prn, t),
    ))
}

fn section_rule(t: Theme) -> El {
    el().w_full().h(SECTION_RULE).fill(t.grid)
}

fn section_stack(t: Theme, sections: impl IntoIterator<Item = El>) -> El {
    let mut stack = col().min_w(0.);
    for (i, section) in sections.into_iter().enumerate() {
        if i != 0 {
            stack = stack.child(section_rule(t));
        }
        stack = stack.child(section);
    }
    stack
}

fn section_pair(t: Theme, left: El, right: El) -> El {
    row()
        .min_w(0.)
        .child(left)
        .child(el().w(SECTION_RULE).fill(t.grid))
        .child(right)
}

fn badge(t: Theme, ink: Color, content: El) -> El {
    row()
        .center_y()
        .gap(ITEM_GAP)
        .px(6.)
        .h(19.)
        .radius(CONTROL_RADIUS)
        .fill(ink.alpha(if t.light { 0.08 } else { 0.12 }))
        .child(content)
}

fn table_header(t: Theme) -> El {
    row()
        .role("row")
        .center_y()
        .h(24.)
        .fill(t.subtle())
        .radius(CONTROL_RADIUS)
}

fn row_fill(t: Theme, selected: bool, index: usize) -> Color {
    if selected {
        selection_fill(t, true)
    } else if index % 2 == 1 {
        t.ink.alpha(if t.light { 0.022 } else { 0.029 })
    } else {
        Color::TRANSPARENT
    }
}
fn popup(t: Theme) -> El {
    col()
        .transition(t.enter(0.45))
        .radius(8.)
        .fill(t.chrome)
        .border(1., t.border)
        .shadow(
            4.,
            16.,
            Color::BLACK.alpha(if t.light { 0.16 } else { 0.45 }),
        )
}
fn selection_fill(t: Theme, selected: bool) -> Color {
    if selected {
        t.cyan.alpha(if t.light { 0.095 } else { 0.125 })
    } else {
        Color::TRANSPARENT
    }
}

fn navigation(control: El, t: Theme, selected: bool) -> El {
    controls::row_target(control, t, selected).role("button")
}

/// Keep numeric headings right-aligned with their values when sorting changes.
fn sort_header(
    t: Theme,
    title: &str,
    short: Option<&str>,
    width: f32,
    right: bool,
    descending: Option<bool>,
) -> El {
    let title = i18n::tr(title);
    let action = format!("{} {title}", i18n::tr("Sort by"));
    let order = match descending {
        Some(true) => i18n::tr("Descending"),
        Some(false) => i18n::tr("Ascending"),
        None => String::new(),
    };
    let ink = if descending.is_some() { t.ink } else { t.quiet };
    let head = navigation(row(), t, false)
        .label(&action)
        .help(if order.is_empty() {
            action
        } else {
            format!("{action} · {order}")
        })
        .a11y_value(order)
        .w(width)
        .min_w(width)
        .grow(1.)
        .h(24.)
        .center_y()
        .gap(2.);
    let arrow = descending.map(|down| if down { Icon::Down } else { Icon::Up }.draw(12., ink));
    let name = literal(short.map(i18n::tr).unwrap_or(title), UI_DETAIL, ink)
        .group_color(t.ink)
        .min_w(0.)
        .truncate();
    if right {
        head.justify_end().children(arrow).child(name)
    } else {
        head.child(name).children(arrow)
    }
}

fn switch_indicator(t: Theme, key: &str, enabled: bool) -> El {
    // A dark-to-light thumb would disappear halfway through the track's
    // colour change. Keep the thumb bright across the entire slide.
    let on = if t.light {
        t.cyan
    } else {
        t.cyan.mix(t.base, 0.58)
    };
    let mut thumb = el()
        .key(format!("{key}-thumb"))
        .absolute(if enabled { 17. } else { 3. }, 3.)
        .size(14., 14.)
        .radius(7.)
        .fill(if t.light { t.panel } else { t.ink })
        .shadow(1., 2., Color::BLACK.alpha(0.16))
        .transition(Transition::none());
    // The configuration dock normally snaps its contents while resizing.
    // Only the thumb's local frame needs to animate inside the fixed track.
    if !t.reduced_motion {
        thumb = thumb
            .animated_changes()
            .frame_motion(rune::Curve::tween(0.15, rune::Easing::EASE_OUT));
    } else {
        thumb = thumb.instant_changes();
    }
    row()
        .key(format!("{key}-track"))
        .inert()
        .a11y_hidden()
        .size(34., 20.)
        .radius(10.)
        .border(1., t.outline())
        .fill(if enabled { on } else { t.quiet.alpha(0.40) })
        .child(thumb)
}
fn divider(t: Theme) -> El {
    el().w_full().h(1.0).fill(t.border)
}
fn dot(ink: Color) -> El {
    el().size(7.0, 7.0).radius(3.5).fill(ink)
}

/// Consume Space before the global replay shortcut when a control has focus.
fn activate_button(
    control: El,
    action: impl Fn(&mut State, &mut rune::Tx) + Clone + 'static,
) -> El {
    activate_control(control, action)
}

fn activate_control<S: 'static>(
    control: El,
    action: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
) -> El {
    activation_keys(control.on_press_tx(action.clone()), action)
}

// Rune also sends a press when arrows move focus to a tab or radio. Browsing
// must not edit a draft or replace the selected analysis. Pointer and assistive
// clicks use the press handler, Enter and Space use the key handler below.
fn confirm_choice<S: 'static>(
    control: El,
    action: impl Fn(&mut S, &mut rune::Tx) + Clone + 'static,
) -> El {
    let click = action.clone();
    activation_keys(
        control.on_press_tx(move |s, tx| {
            if !tx.by_keys() {
                click(s, tx);
            }
        }),
        action,
    )
}

fn activate_choice(
    control: El,
    action: impl Fn(&mut State, &mut rune::Tx) + Clone + 'static,
) -> El {
    confirm_choice(control, action)
}

fn activation_keys<S: 'static>(
    control: El,
    action: impl Fn(&mut S, &mut rune::Tx) + 'static,
) -> El {
    control.on_key_preview(move |s: &mut S, event, tx| {
        if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
            return false;
        }
        if event.key == rune::Key::Enter
            || matches!(&event.key, rune::Key::Text(text) if text == " ")
        {
            if !tx.key_repeat() {
                action(s, tx);
            }
            return true;
        }
        false
    })
}

fn button(t: Theme, key: &'static str, title: &'static str, accent: bool, disabled: bool) -> El {
    // Reserve the solid accent for commands that advance the workflow.
    let tool = matches!(
        key,
        "metric"
            | "play-rate"
            | "reference-iq"
            | "synthetic-iq"
            | "demo-observations"
            | "load-settings"
            | "save-settings"
    );
    let style = match key {
        _ if accent => ButtonStyle::Primary,
        "research-confirm-delete" | "clear-draft-confirm" => ButtonStyle::Danger,
        _ => ButtonStyle::Secondary,
    };
    let fg = style.ink(t, disabled);
    let icon = match key {
        "choose-data" | "open-iq" => Some(Icon::Folder),
        "start-analysis" | "launch-file" => Some(Icon::Play),
        "l2c-export" | "component-export" | "cm-export" => Some(Icon::Export),
        "pin-baseline" => Some(Icon::Pin),
        _ => None,
    };
    let control = style
        .row(t, disabled)
        .key(key)
        .label(i18n::tr(title))
        .center()
        .gap(ITEM_GAP)
        .px(if tool { 7. } else { 11. })
        .children(icon.map(|glyph| glyph.draw(16., fg)));
    let font = TextStyle::new(12., if accent { 540. } else { 440. }).lh(16.);
    control.child(label(title, font, fg))
}

fn confirmation(
    s: &State,
    t: Theme,
    cx: &Cx<State>,
    key: &'static str,
    title: &str,
    content: impl FnOnce(El) -> El,
) -> El {
    let chrome = cx.chrome_insets();
    let panel = popup(t)
        .key(key)
        .role("alertdialog")
        .label(title)
        .modal_tx(true, RunMenu::dismiss)
        .modal_secondary_repost(false)
        .w((s.width - 32.).clamp(180., 392.))
        .padding(18.)
        .gap(14.)
        .child(
            row()
                .center_y()
                .gap(RELATED_GAP)
                .child(Icon::Trash.draw(18., t.danger))
                .child(literal(title, TITLE, t.ink)),
        );
    el().pin(
        Some(0.),
        Some(chrome.top + chrome.height),
        Some(0.),
        Some(0.),
    )
    .raise()
    .center()
    .fill(Color::BLACK.alpha(0.28))
    .child(content(panel))
}

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    i18n::render(state.ui.language, || {
        let t = Theme::for_window(state.ui, cx);
        cx.help_look(icons::help_look(t));
        // Restoring a saved run starts before the first frame. Let the read finish
        // behind the cover and show any outstanding status once it is dismissed.
        let launch = state.launch.as_ref().filter(|_| !t.reduced_motion);
        let feedback = if launch.is_some() {
            None
        } else {
            ReplayFeedback::current(state)
        };
        let root = shell::view(state, t, cx, launch.is_some(), feedback);
        // A second request for the same ID can reuse the mounted button.
        if matches!(feedback, Some(ReplayFeedback::Loading(_))) {
            state.mark_replay_feedback();
        }
        let root = root
            .children(context_menu::view(state, t, cx))
            .children(archive_view::overlay(state, t, cx));
        match launch {
            Some(launch) => root.child(launch.overlay(t, cx)),
            None if state.launch.is_some() => root.on_mount(|s: &mut State, _| s.launch = None),
            None => root,
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReplayFeedback {
    Loading(i64),
    Failed(i64),
}

impl ReplayFeedback {
    fn current(s: &State) -> Option<Self> {
        s.loading_replay()
            .map(Self::Loading)
            .or_else(|| s.failed_replay().map(Self::Failed))
    }

    fn id(self) -> i64 {
        match self {
            Self::Loading(id) | Self::Failed(id) => id,
        }
    }

    fn status(self, t: Theme) -> (&'static str, Color) {
        match self {
            Self::Loading(_) => ("Loading replay…", t.cyan),
            Self::Failed(_) => ("Replay failed", t.danger),
        }
    }
}

fn scroll_pane(key: &'static str, content: El) -> El {
    col()
        .key(key)
        .transition(Transition::none())
        .min_h(0.0)
        .grow(1.0)
        .scroll(ScrollSpec::default())
        .child(content)
}

fn spectrum_panel(state: &State, t: Theme, compact: bool) -> El {
    let selected = state
        .display_run()
        .and_then(|run| run.epochs.get(state.cursor()));
    let values = selected.and_then(|epoch| epoch.spectrum_dbfs.clone());
    let note = match (selected, &values) {
        (None, _) => Some("Open a recording or run the built-in example"),
        (Some(_), None) => Some("No FFT available at this epoch"),
        (_, Some(_)) => None,
    };
    let height = if compact { 152.0 } else { 180.0 };
    let nyquist_mhz = state.shown_settings().sample_rate_hz as f64 / 2_000_000.0;
    let chart = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 4, t);
        if let Some(values) = &values {
            let trace: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(bin, db)| {
                    let x = scale_x(bin as f32 / values.len() as f32, width);
                    [x, scale_y(*db, SPECTRUM_FLOOR, 0.0, height)]
                })
                .collect();
            shape = profile(shape, trace, height, t.cyan);
        }
        shape
    })
    .key("spectrum")
    .w_full()
    .h(height);
    let mut plot = col().min_w(0.0).grow(1.0).child(chart);
    if let Some(note) = note {
        plot = plot.child(
            el().pin(Some(8.0), Some(height * 0.45), Some(8.0), None)
                .center()
                .child(label(note, BODY, t.muted)),
        );
    }
    let field = col()
        .padding(RELATED_GAP)
        .gap(ITEM_GAP)
        .fill(t.field)
        .child(
            row()
                .gap(RELATED_GAP)
                .child(y_ticks(height, [0.0, -50.0, SPECTRUM_FLOOR], t))
                .child(plot),
        )
        .child(
            row()
                .gap(RELATED_GAP)
                .child(el().w(28.0))
                .child(axis_labels(
                    [-1.0, -0.5, 0.0, 0.5, 1.0]
                        .map(|factor| format!("{:.2}", factor * nyquist_mhz)),
                    t,
                )),
        );
    analysis_section("spectrum-panel")
        .child(
            row()
                .justify_between()
                .center_y()
                .gap(RELATED_GAP)
                .child(
                    col()
                        .gap(ITEM_GAP)
                        .child(section_title(t, Icon::Signal, "Spectrum"))
                        .child(label("Power per FFT bin (dBFS) · MHz", BODY, t.muted)),
                )
                .child(label("256-POINT FFT", CAPTION, t.cyan)),
        )
        .child(field)
}

fn time_readout(ms: usize) -> String {
    if ms < 1_000 {
        format!("{ms:02} ms")
    } else {
        format!("{:.3} s", ms as f64 / 1000.0)
    }
}

fn inspector_panel(state: &State, t: Theme) -> El {
    let run = state.display_run();
    let hit = run.and_then(|run| run.detection);
    let epoch = run.and_then(|run| run.epochs.get(state.cursor()));
    let (title, ink) = match (run, hit) {
        (_, Some(_)) => ("Detected", t.cyan),
        (Some(run), None) if run.scans == 0 => ("Scan window not reached", t.muted),
        (Some(_), None) => ("No detection", t.muted),
        _ => ("Awaiting data", t.muted),
    };
    let (doppler, code, peak) = hit.map_or_else(
        || ("—".into(), "—".into(), "—".into()),
        |hit| {
            (
                format!("{:+.0} Hz", hit.doppler_hz),
                format!("{:.1} chips", hit.code_phase),
                format!("{:.2}×", hit.peak_ratio),
            )
        },
    );
    let (rms, samples) = epoch.map_or_else(
        || ("—".into(), "—".into()),
        |epoch| {
            (
                format!("{:.1} dBFS", epoch.rms_dbfs),
                format!(
                    "{}–{}",
                    epoch.start_sample,
                    epoch.start_sample + epoch.samples - 1
                ),
            )
        },
    );
    analysis_section("inspector-panel")
        .child(section_title(t, Icon::Filters, "Receiver"))
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(dot(ink))
                .child(label(title, BODY, ink).key("detection-status")),
        )
        .child(readout_row(
            "Search",
            if state.shown_settings().prn == 0 {
                "All GPS · PCPS".into()
            } else {
                format!("G{:02} · PCPS", state.shown_settings().prn)
            },
            t,
        ))
        .child(readout_row("Doppler", doppler, t))
        .child(readout_row("Code phase", code, t))
        .child(readout_row("Peak / mean", peak, t))
        .child(divider(t))
        .child(label("AT CURSOR", CAPTION, t.amber))
        .child(readout_row("RMS", rms, t))
        .child(readout_row("Samples", samples, t))
}

fn readout_row(name: &str, value: impl Into<String>, t: Theme) -> El {
    row()
        .center_y()
        .gap(RELATED_GAP)
        .child(label(name, BODY, t.muted).grow(1.).min_w(0.).wrap())
        .child(label(value, MONO, t.ink))
}

fn y_ticks(height: f32, ticks: [f32; 3], t: Theme) -> El {
    ticks.into_iter().fold(
        col().size(28.0, height).justify_between(),
        |column, value| column.child(label(format!("{value:.0}"), MONO, t.quiet)),
    )
}

fn axis_labels<const N: usize>(labels: [String; N], t: Theme) -> El {
    labels.into_iter().fold(
        row().grow(1.0).justify_between().px(PLOT_PAD),
        |row, value| row.child(label(value, MONO, t.quiet)),
    )
}

fn scale_x(fraction: f32, width: f32) -> f32 {
    PLOT_PAD + fraction * (width - 2.0 * PLOT_PAD).max(1.0)
}
fn scale_y(value: f32, low: f32, high: f32, height: f32) -> f32 {
    let fraction = ((value - low) / (high - low)).clamp(0.0, 1.0);
    height - PLOT_PAD - fraction * (height - 2.0 * PLOT_PAD)
}

fn grid(width: f32, height: f32, columns: usize, rows: usize, t: Theme) -> Shape {
    let mut shape = Shape::new();
    for column in 0..=columns {
        let x = scale_x(column as f32 / columns as f32, width);
        let ink = if column == columns / 2 {
            t.plot_axis()
        } else {
            t.plot_grid()
        };
        shape = shape.stroke(vec![[x, PLOT_PAD], [x, height - PLOT_PAD]], 1.0, ink);
    }
    for row in 0..=rows {
        let y = scale_y(row as f32, 0.0, rows as f32, height);
        shape = shape.stroke(
            vec![[PLOT_PAD, y], [width - PLOT_PAD, y]],
            1.0,
            t.plot_grid(),
        );
    }
    shape
}

// A time or frequency trace is ordered along x. Two triangles per interval
// avoid ear-clipping a long concave polygon on every cursor movement. Rune
// suppresses antialiasing on shared edges within one triangles operation.
fn shade_trace(shape: Shape, trace: &[[f32; 2]], baseline: f32, ink: Color) -> Shape {
    let mut vertices = Vec::with_capacity(trace.len().saturating_sub(1) * 6);
    for &[a, b] in trace.array_windows() {
        if b[0] <= a[0] {
            continue;
        }
        let left = [a[0], baseline];
        let right = [b[0], baseline];
        if a != left {
            vertices.extend([a, b, left]);
        }
        if b != right {
            vertices.extend([b, right, left]);
        }
    }
    shape.triangles(vertices, [ink])
}

fn profile(shape: Shape, trace: Vec<[f32; 2]>, height: f32, ink: Color) -> Shape {
    match trace.as_slice() {
        [] => shape,
        &[[x, y]] => shape.fill(
            vec![[x - 3.0, y], [x, y - 3.0], [x + 3.0, y], [x, y + 3.0]],
            ink,
        ),
        _ => {
            shade_trace(shape, &trace, height - PLOT_PAD, ink.alpha(0.16)).stroke(trace, 1.45, ink)
        }
    }
}

fn timeline_range(values: &[f32]) -> (f32, f32) {
    if values.is_empty() {
        return (-120.0, 0.0);
    }
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let low = (min / 10.0).floor() * 10.0;
    let high = ((max / 10.0).ceil() * 10.0).max(low + 10.0);
    (low, high)
}

#[cfg(test)]
mod theme_tests {
    use super::*;
    use crate::preferences::{Accent, Scheme};

    fn contrast(a: Color, b: Color) -> f32 {
        let luminance = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn palette_and_appearance_resolve_independently() {
        let graphite = theme(Preferences::default(), true);
        assert_eq!(graphite.base, color("#111214"));
        assert_eq!(graphite.panel, color("#17181b"));
        assert_eq!(graphite.chrome, color("#1c1d21"));
        assert_eq!(graphite.cyan, color("#69d9c2"));

        let blue = Preferences {
            palette: Palette::ClassicBlue,
            scheme: Scheme::System,
            ..Preferences::default()
        };
        assert_eq!(theme(blue, true).base, color("#0c121b"));
        assert_eq!(theme(blue, false).base, color("#e6edf3"));
        let light = Preferences {
            scheme: Scheme::Light,
            ..blue
        };
        assert_eq!(theme(light, true).base, theme(light, false).base);
        let dark = Preferences {
            scheme: Scheme::Dark,
            ..blue
        };
        assert_eq!(theme(dark, true).base, theme(dark, false).base);
    }

    #[test]
    fn workbench_text_and_accent_controls_have_readable_contrast() {
        for palette in [Palette::Graphite, Palette::ClassicBlue] {
            for scheme in [Scheme::Dark, Scheme::Light] {
                for accent in [
                    Accent::Teal,
                    Accent::Blue,
                    Accent::Violet,
                    Accent::Green,
                    Accent::Rose,
                ] {
                    let t = theme(
                        Preferences {
                            palette,
                            scheme,
                            accent,
                            ..Preferences::default()
                        },
                        false,
                    );
                    for surface in [t.base, t.panel, t.chrome, t.sidebar, t.field] {
                        let other_prn = SatelliteFocus(Some(16)).text(3, t.ink, t);
                        for ink in [t.ink, t.muted, t.quiet, t.cyan, other_prn] {
                            assert!(
                                contrast(ink, surface) >= 4.5,
                                "{palette:?} {scheme:?} {accent:?}: {ink:?} on {surface:?}"
                            );
                        }
                    }
                    let on_accent = if t.light { t.panel } else { t.base };
                    assert!(
                        contrast(on_accent, t.cyan) >= 4.5,
                        "{palette:?} {scheme:?} {accent:?}"
                    );
                }
            }
        }
    }
}

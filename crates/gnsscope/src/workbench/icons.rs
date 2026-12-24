//! Workbench symbols share a 20 pt drawing grid and use the control's foreground.
//! Keep the parsed outlines between frames, including while replay is running.
use super::*;
use rune::{LineCap, Path};
use std::sync::LazyLock;

macro_rules! outlines {
    ($($name:ident => $path:literal),+ $(,)?) => {
        #[derive(Clone, Copy)]
        pub(super) enum Icon { $($name),+ }
        impl Icon {
            fn path(self) -> &'static Path {
                match self {
                    $(Self::$name => {
                        static PATH: LazyLock<Path> = LazyLock::new(|| Path::from_svg($path));
                        &PATH
                    }),+
                }
            }
        }
    };
}

outlines! {
    LeftDock => "M4 3H16Q18 3 18 5V15Q18 17 16 17H4Q2 17 2 15V5Q2 3 4 3Z M7.5 3V17 M4.7 6V9",
    RightDock => "M4 3H16Q18 3 18 5V15Q18 17 16 17H4Q2 17 2 15V5Q2 3 4 3Z M12.5 3V17 M15.3 6V9",
    Split => "M4 3H16Q18 3 18 5V15Q18 17 16 17H4Q2 17 2 15V5Q2 3 4 3Z M10 3V17",
    Back => "M10 4L4 10L10 16 M4 10H16",
    Forward => "M10 4L16 10L10 16 M4 10H16",
    Settings => "M8.5 2H11.5L12.2 4.1L14 5.1L16.2 4.7L17.8 7.3L16.2 9V11L17.8 12.7L16.2 15.3L14 14.9L12.2 15.9L11.5 18H8.5L7.8 15.9L6 14.9L3.8 15.3L2.2 12.7L3.8 11V9L2.2 7.3L3.8 4.7L6 5.1L7.8 4.1Z M13 10A3 3 0 1 1 7 10A3 3 0 1 1 13 10Z",
    Search => "M14.5 8.5A6 6 0 1 1 2.5 8.5A6 6 0 1 1 14.5 8.5Z M13 13L17.5 17.5",
    Export => "M10 2V12M6 8L10 12L14 8M3 12V15Q3 17 5 17H15Q17 17 17 15V12",
    Overview => "M3 3H8V10H3Z M12 3H17V7H12Z M3 14H8V17H3Z M12 11H17V17H12Z",
    Signal => "M2 8V12M6 5V15M10 2V18M14 6V14M18 9V11",
    Capture => "M16 10A6 6 0 1 1 4 10A6 6 0 1 1 16 10Z M10 1.5V5.5M1.5 10H5.5M10 14.5V18.5M14.5 10H18.5 M10 9.5V10.5",
    Trace => "M1.8 11H5L8 3L12 17L15 8L16 11H18.2",
    SingleTracking => "M3 5H5L7 2.8L9 7.2L11 5H17 M3 10H8L10 8L12 12L14 10H17 M3 15H17 M14 2.5V17.5",
    Navigate => "M10 2L17 17L10 13.5L3 17Z",
    Table => "M4 3H16Q18 3 18 5V15Q18 17 16 17H4Q2 17 2 15V5Q2 3 4 3Z M2 8H18 M2 12.5H18 M8 8V17",
    Position => "M16 8C16 12 12.5 15.6 10 18C7.5 15.6 4 12 4 8A6 6 0 1 1 16 8Z M12 8A2 2 0 1 1 8 8A2 2 0 1 1 12 8Z",
    Compare => "M3 6H17L13.5 2.5 M17 14H3L6.5 17.5",
    Events => "M3 4.5H4M8 4.5H17 M3 10H4M8 10H17 M3 15.5H4M8 15.5H17",
    Plus => "M3.5 10H16.5M10 3.5V16.5",
    Compose => "M9 3H5Q2.5 3 2.5 5.5V15Q2.5 17.5 5 17.5H14.5Q17 17.5 17 15V11 M8 9.5L14.9 2.6Q16 1.5 17.2 2.7Q18.4 3.9 17.3 5L10.4 11.9L7 13Z",
    Failed => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 6.2V10.4M10 13.6V13.8",
    Cancelled => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M4.4 15.6L15.6 4.4",
    More => "M4 10H4.6 M9.7 10H10.3 M15.4 10H16",
    Filters => "M3 5H6M10 5H17M3 15H10M14 15H17 M10 5A2 2 0 1 1 6 5A2 2 0 1 1 10 5Z M14 15A2 2 0 1 1 10 15A2 2 0 1 1 14 15Z",
    Commands => "M3 4L9 10L3 16 M10 16H17",
    Star => "M10 2L12.5 7L18 7.8L14 11.7L15 17.3L10 14.7L5 17.3L6 11.7L2 7.8L7.5 7Z",
    Minus => "M3.5 10H16.5",
    Copy => "M8 7H16Q17 7 17 8V16Q17 17 16 17H8Q7 17 7 16V8Q7 7 8 7Z M13 4V3Q13 2 12 2H3Q2 2 2 3V12Q2 13 3 13H4",
    Reset => "M3 3V8H8 M3.2 8A7 7 0 1 1 4 14",
    Update => "M2.5 8A7.6 7.6 0 0 1 15.5 5L17 7M17 2.5V7H12.5 M17.5 12A7.6 7.6 0 0 1 4.5 15L3 13M3 17.5V13H7.5",
    Folder => "M2 6V5Q2 3 4 3H8L10 5H16Q18 5 18 7V14Q18 16 16 16H4Q2 16 2 14Z M2 8H18",
    Check => "M3 10L8 15L17 5",
    Close => "M5 5L15 15M15 5L5 15",
    Stop => "M6 5H14Q15 5 15 6V14Q15 15 14 15H6Q5 15 5 14V6Q5 5 6 5Z",
    Up => "M5 12L10 7L15 12",
    Down => "M5 8L10 13L15 8",
    First => "M4 4V16M15 4L8 10L15 16",
    Previous => "M13 4L6 10L13 16",
    Play => "M5 4Q5 2 7 3L17 9Q18.5 10 17 11L7 17Q5 18 5 16Z",
    Pause => "M5 4H8V16H5Z M12 4H15V16H12Z",
    Next => "M7 4L14 10L7 16",
    Last => "M16 4V16M5 4L12 10L5 16",
    Flag => "M4 18V3Q7 1 10 3T17 3V12Q13 14 10 12T4 12",
    Follow => "M16 3V17 M3 10H12 M8 6L12 10L8 14",
    Clock => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 5.5V10L13.5 12",
    Info => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 9V14 M10 6V6.2",
    Theme => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 2V18 M13 6V14 M15.5 9V11",
    Focus => "M3 8V3H8 M12 3H17V8 M17 12V17H12 M8 17H3V12",
    SaveLayout => "M4 3H14L17 6V16Q17 17 16 17H4Q3 17 3 16V4Q3 3 4 3Z M6 3V8H13V3 M6 17V12H14V17",
    Note => "M4 3H16V13L12 17H4Z M12 17V13H16 M7 7H13 M7 10H12",
    Edit => "M3 17L4 12L13 3L17 7L8 16Z M11 5L15 9",
    Trash => "M3 5H17 M7 5V3H13V5 M5 5L6 17H14L15 5 M8 8V14 M12 8V14",
    BoxZoom => "M2.5 7V2.5H7M13 2.5H17.5V7M17.5 13V17.5H13M7 17.5H2.5V13M6 10H14M10 6V14",
    Axis => "M5 17V3M5 4H10M5 10H8M5 16H10M14 4V16M11 7L14 4L17 7M11 13L14 16L17 13",
    MarkerA => "M2.5 2.5V17.5M7 15L11.5 5L16 15M9 11H14",
    MarkerB => "M2.5 2.5V17.5M8 15V5H13C17 5 17 10 13 10H8M13 10C18 10 18 15 13 15H8",
    Pin => "M7 2H13M8 2V7L5 11V12H15V11L12 7V2 M10 12V18",
    Globe => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M2 10H18 M10 2C5.5 5 5.5 15 10 18C14.5 15 14.5 5 10 2Z",
}

impl Icon {
    pub(super) fn page(page: Page) -> Self {
        match page {
            Page::Overview => Self::Overview,
            Page::Signal => Self::Signal,
            Page::Acquisition => Self::Capture,
            Page::Tracking => Self::Trace,
            Page::Navigation => Self::Navigate,
            Page::Observations => Self::Table,
            Page::Position => Self::Position,
            Page::Compare => Self::Compare,
        }
    }

    pub(super) fn draw(self, size: f32, ink: Color) -> El {
        let shape = Shape::new().stroke_path(self.path(), 1.65, LineCap::Round, ink);
        canvas(shape.view_box(20., 20.))
            .size(size, size)
            .min_w(size)
    }
}

pub(super) const HELP_DELAY: f64 = 0.35;

pub(super) fn help_look(t: Theme) -> rune::HelpLook {
    // An explicit look uses Rune's timer on macOS as well.
    rune::HelpLook::system(!t.light)
        .fill(t.panel)
        .ink(t.ink)
        .delay(HELP_DELAY)
        .on_focus(true)
}

pub(super) fn command_key(key: impl std::fmt::Display) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘ {key}")
    } else {
        format!("Ctrl {key}")
    }
}

pub(super) fn icon_button(
    t: Theme,
    key: impl Into<String>,
    title: &str,
    icon: Icon,
    selected: bool,
    disabled: bool,
) -> El {
    let style = if selected {
        ButtonStyle::Selected
    } else {
        ButtonStyle::Quiet
    };
    styled_button(t, key, title, icon, style, disabled)
}

/// The symbol and caption share a single hit target and focus ring.
pub(super) fn labeled_button(
    t: Theme,
    key: impl Into<String>,
    title: &str,
    icon: Icon,
    selected: bool,
    disabled: bool,
) -> El {
    let ink = if disabled {
        t.quiet
    } else if selected {
        t.ink
    } else {
        t.muted
    };
    navigation(row(), t, selected)
        .key(key)
        .label(title)
        .help(title)
        .disabled(disabled)
        .focusable(!disabled)
        .min_w(0.)
        .center_y()
        .gap(ITEM_GAP)
        .h(CONTROL_SIZE)
        .px(RELATED_GAP)
        .child(icon.draw(16., ink))
        .child(literal(title, UI_DETAIL, ink).min_w(0.).truncate())
}

pub(super) fn toolbar_button(
    t: Theme,
    key: &'static str,
    title: &str,
    icon: Icon,
    selected: bool,
    disabled: bool,
) -> El {
    styled_button(
        t,
        key,
        title,
        icon,
        ButtonStyle::Toolbar(selected),
        disabled,
    )
}

pub(super) fn replay_button(t: Theme, playing: bool, disabled: bool) -> El {
    let (title, icon) = if playing {
        ("Pause replay", Icon::Pause)
    } else {
        ("Play replay", Icon::Play)
    };
    styled_button(t, "play", title, icon, ButtonStyle::Primary, disabled)
        .help_keys([i18n::tr("Space")])
}

pub(super) fn marker_button(
    t: Theme,
    key: String,
    title: &str,
    icon: Icon,
    ink: Color,
    placed: bool,
    armed: bool,
) -> El {
    let button = styled_button(t, key, title, icon, ButtonStyle::Marker(ink, placed), false)
        .checked(armed)
        .border(1.0, if armed { ink } else { Color::TRANSPARENT });
    if placed {
        button.child(
            el().size(4.0, 4.0)
                .radius(2.0)
                .fill(ink)
                .absolute(21.0, 20.0),
        )
    } else {
        button
    }
}

enum ButtonStyle {
    Quiet,
    Selected,
    Toolbar(bool),
    Primary,
    Marker(Color, bool),
}

fn styled_button(
    t: Theme,
    key: impl Into<String>,
    title: &str,
    icon: Icon,
    style: ButtonStyle,
    disabled: bool,
) -> El {
    let name = i18n::tr(title);
    let (ink, fill, hover, press) = match style {
        ButtonStyle::Quiet => (
            t.muted,
            Color::TRANSPARENT,
            t.ink.alpha(0.08),
            t.ink.alpha(0.16),
        ),
        ButtonStyle::Selected => (
            t.ink,
            selection_fill(t, true),
            t.ink.alpha(0.12),
            t.ink.alpha(0.16),
        ),
        ButtonStyle::Toolbar(selected) => (
            if selected { t.ink } else { t.muted },
            selection_fill(t, selected),
            t.ink.alpha(if selected { 0.12 } else { 0.055 }),
            t.ink.alpha(0.16),
        ),
        ButtonStyle::Marker(ink, placed) => (
            ink,
            if placed {
                ink.alpha(0.15)
            } else {
                Color::TRANSPARENT
            },
            ink.alpha(0.19),
            ink.alpha(0.27),
        ),
        ButtonStyle::Primary if disabled => (t.muted, t.grid, t.grid, t.grid),
        ButtonStyle::Primary => (
            if t.light { t.panel } else { t.base },
            t.cyan,
            t.cyan.mix(t.ink, 0.13),
            t.cyan.mix(if t.light { t.ink } else { t.base }, 0.21),
        ),
    };
    let primary = matches!(style, ButtonStyle::Primary);
    let glyph = icon.draw(16., ink);
    let mut button = el()
        .key(key)
        .role("button")
        .label(&name)
        .help(name)
        .help_delay(HELP_DELAY)
        .disabled(disabled)
        .focusable(!disabled)
        .no_window_drag()
        .size(CONTROL_SIZE, CONTROL_SIZE)
        .min_w(CONTROL_SIZE)
        .center()
        .radius(if primary { 14. } else { CONTROL_RADIUS })
        .fill(fill);
    if disabled {
        return button.child(glyph.layer_opacity(0.42));
    }
    button = button
        .cursor(Cursor::Pointer)
        .focus_ring(1.5, if primary { 1. } else { 0. }, t.cyan)
        .hover_group()
        .hover_fill(hover)
        .press_fill(press);
    button.child(glyph)
}

pub(super) fn disclosure(closed: bool, t: Theme) -> El {
    let glyph = if closed { Icon::Next } else { Icon::Down };
    glyph.draw(16., t.quiet)
}

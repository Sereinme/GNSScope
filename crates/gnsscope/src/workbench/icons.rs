//! Workbench symbols share a 20 pt drawing grid and use the control's foreground.
//! Keep the parsed outlines between frames, including while replay is running.
use super::*;
use rune::{Anim, Curve, Easing, LineCap, Path};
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
    LeftDock => "M5 3H15Q18 3 18 6V14Q18 17 15 17H5Q2 17 2 14V6Q2 3 5 3Z M7.5 3V17",
    RightDock => "M5 3H15Q18 3 18 6V14Q18 17 15 17H5Q2 17 2 14V6Q2 3 5 3Z M12.5 3V17",
    Split => "M5 3H15Q18 3 18 6V14Q18 17 15 17H5Q2 17 2 14V6Q2 3 5 3Z M10 3V17",
    Back => "M10 4L4 10L10 16 M4 10H16",
    Forward => "M10 4L16 10L10 16 M4 10H16",
    Settings => "M9 2H11Q11.8 2 12 3L12.2 3.9Q12.5 5.1 14.1 4.8L15 4.5Q15.9 4.2 16.4 5L17.4 6.8Q17.9 7.6 17.1 8.3L16.4 9Q15.4 10 16.4 11L17.1 11.7Q17.9 12.4 17.4 13.2L16.4 15Q15.9 15.8 15 15.5L14.1 15.2Q12.5 14.9 12.2 16.1L12 17Q11.8 18 11 18H9Q8.2 18 8 17L7.8 16.1Q7.5 14.9 5.9 15.2L5 15.5Q4.1 15.8 3.6 15L2.6 13.2Q2.1 12.4 2.9 11.7L3.6 11Q4.6 10 3.6 9L2.9 8.3Q2.1 7.6 2.6 6.8L3.6 5Q4.1 4.2 5 4.5L5.9 4.8Q7.5 5.1 7.8 3.9L8 3Q8.2 2 9 2Z M12.75 10A2.75 2.75 0 1 1 7.25 10A2.75 2.75 0 1 1 12.75 10Z",
    Search => "M14.75 8.75A6 6 0 1 1 2.75 8.75A6 6 0 1 1 14.75 8.75Z M13 13L17.25 17.25",
    Export => "M10 2.5V12.5M6 8.5L10 12.5L14 8.5M2.5 13V15Q2.5 17.5 5 17.5H15Q17.5 17.5 17.5 15V13",
    Overview => "M4 2.5H7Q8.5 2.5 8.5 4V9Q8.5 10.5 7 10.5H4Q2.5 10.5 2.5 9V4Q2.5 2.5 4 2.5Z M13 2.5H16Q17.5 2.5 17.5 4V5Q17.5 6.5 16 6.5H13Q11.5 6.5 11.5 5V4Q11.5 2.5 13 2.5Z M4 13.5H7Q8.5 13.5 8.5 15V16Q8.5 17.5 7 17.5H4Q2.5 17.5 2.5 16V15Q2.5 13.5 4 13.5Z M13 9.5H16Q17.5 9.5 17.5 11V16Q17.5 17.5 16 17.5H13Q11.5 17.5 11.5 16V11Q11.5 9.5 13 9.5Z",
    Signal => "M2 8V12M6 5V15M10 2V18M14 6V14M18 9V11",
    Sky => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M14 10A4 4 0 1 1 10 6 M10 10L15.5 4.5 M5 15L6 14",
    Route => "M6 5A2 2 0 1 1 2 5A2 2 0 1 1 6 5Z M6 5H14.5A2.5 2.5 0 0 1 14.5 10H5.5A2.5 2.5 0 0 0 5.5 15H14 M18 15A2 2 0 1 1 14 15A2 2 0 1 1 18 15Z",
    Scatter => "M3 2.5V17H17.5 M6.5 12H7 M8 6.5H8.5 M10 9.5H10.5 M12 5H12.5 M13 12.5H13.5 M15.5 8H16",
    Capture => "M16 10A6 6 0 1 1 4 10A6 6 0 1 1 16 10Z M10 1.5V5.5M1.5 10H5.5M10 14.5V18.5M14.5 10H18.5 M10 9.5V10.5",
    Trace => "M1.8 11H5L8 3L12 17L15 8L16 11H18.2",
    SingleTracking => "M2 7H5L7.5 3L11 11L13.5 7H18 M2 15H18 M14.5 12.5V17.5",
    Navigate => "M10 2L17 17L10 13.5L3 17Z",
    Table => "M4 3H16Q18 3 18 5V15Q18 17 16 17H4Q2 17 2 15V5Q2 3 4 3Z M2 8H18 M2 12.5H18 M8 8V17",
    Position => "M16 8C16 12 12.5 15.6 10 18C7.5 15.6 4 12 4 8A6 6 0 1 1 16 8Z M12 8A2 2 0 1 1 8 8A2 2 0 1 1 12 8Z",
    Compare => "M2.5 6.5H17L13.5 3 M17.5 13.5H3L6.5 17",
    Events => "M2.8 4.5H3.2M7 4.5H17 M2.8 10H3.2M7 10H17 M2.8 15.5H3.2M7 15.5H17",
    Plus => "M3.75 10H16.25M10 3.75V16.25",
    Compose => "M9 3H5Q2.5 3 2.5 5.5V15Q2.5 17.5 5 17.5H14.5Q17 17.5 17 15V11 M8 9.5L14.9 2.6Q16 1.5 17.2 2.7Q18.4 3.9 17.3 5L10.4 11.9L7 13Z",
    Failed => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 6.2V10.4M10 13.6V13.8",
    Cancelled => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M4.4 15.6L15.6 4.4",
    More => "M5.25 10a1.25 1.25 0 1 1 -2.5 0a1.25 1.25 0 1 1 2.5 0Z M11.25 10a1.25 1.25 0 1 1 -2.5 0a1.25 1.25 0 1 1 2.5 0Z M17.25 10a1.25 1.25 0 1 1 -2.5 0a1.25 1.25 0 1 1 2.5 0Z",
    Filters => "M2.5 6H5M9.5 6H17.5M2.5 14H10.5M15 14H17.5 M9.5 6A2.25 2.25 0 1 1 5 6A2.25 2.25 0 1 1 9.5 6Z M15 14A2.25 2.25 0 1 1 10.5 14A2.25 2.25 0 1 1 15 14Z",
    Commands => "M5 3H15Q18 3 18 6V14Q18 17 15 17H5Q2 17 2 14V6Q2 3 5 3Z M5.5 7L8.5 10L5.5 13 M10.5 13H14.5",
    Star => "M10 2L12.5 7L18 7.8L14 11.7L15 17.3L10 14.7L5 17.3L6 11.7L2 7.8L7.5 7Z",
    Minus => "M3.75 10H16.25",
    Copy => "M9 7H15.5Q17.5 7 17.5 9V15.5Q17.5 17.5 15.5 17.5H9Q7 17.5 7 15.5V9Q7 7 9 7Z M13 4Q13 2.5 11 2.5H4.5Q2.5 2.5 2.5 4.5V11Q2.5 13 4 13",
    Reset => "M2.5 3V8H7.5 M3 7.5A7.25 7.25 0 1 1 4 14",
    Update => "M2.5 8A7.6 7.6 0 0 1 15.5 5L17 7M17 2.5V7H12.5 M17.5 12A7.6 7.6 0 0 1 4.5 15L3 13M3 17.5V13H7.5",
    Folder => "M2 6V5Q2 3 4 3H8L10 5H16Q18 5 18 7V14Q18 16 16 16H4Q2 16 2 14Z M2 8H18",
    Check => "M3 10L8 15L17 5",
    Close => "M5 5L15 15M15 5L5 15",
    Stop => "M6 4H14Q16 4 16 6V14Q16 16 14 16H6Q4 16 4 14V6Q4 4 6 4Z",
    Up => "M5 12L10 7L15 12",
    Down => "M5 8L10 13L15 8",
    First => "M4.5 4V16M15.5 4.5L10 10L15.5 15.5",
    Previous => "M12.75 4.5L7.25 10L12.75 15.5",
    Play => "M5.5 4.6Q5.5 2.2 7.6 3.4L16.5 8.8Q18.5 10 16.5 11.2L7.6 16.6Q5.5 17.8 5.5 15.4Z",
    Pause => "M4.5 4.75Q4.5 3.5 5.75 3.5H7Q8.25 3.5 8.25 4.75V15.25Q8.25 16.5 7 16.5H5.75Q4.5 16.5 4.5 15.25Z M11.75 4.75Q11.75 3.5 13 3.5H14.25Q15.5 3.5 15.5 4.75V15.25Q15.5 16.5 14.25 16.5H13Q11.75 16.5 11.75 15.25Z",
    Next => "M7.25 4.5L12.75 10L7.25 15.5",
    Last => "M15.5 4V16M4.5 4.5L10 10L4.5 15.5",
    Flag => "M4 18V3Q7 1 10 3T17 3V12Q13 14 10 12T4 12",
    Follow => "M16 3V17 M3 10H12 M8 6L12 10L8 14",
    Clock => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 5.5V10L13.5 12",
    Info => "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10Z M10 9V14 M10 6V6.2",
    External => "M5 15L15 5 M6.5 5H15V13.5",
    Theme => "M10 2A8 8 0 1 1 10 18A8 8 0 1 1 10 2Z M10 3.65A6.35 6.35 0 0 0 10 16.35Z",
    Focus => "M3 8V5Q3 3 5 3H8 M12 3H15Q17 3 17 5V8 M17 12V15Q17 17 15 17H12 M8 17H5Q3 17 3 15V12",
    SaveLayout => "M4 3H14L17 6V16Q17 17 16 17H4Q3 17 3 16V4Q3 3 4 3Z M6 3V8H13V3 M6 17V12H14V17",
    Note => "M4 3H16V13L12 17H4Z M12 17V13H16 M7 7H13 M7 10H12",
    Edit => "M3 17L4 12L13 3L17 7L8 16Z M11 5L15 9",
    Trash => "M3 5H17 M7 5V3H13V5 M5 5L6 17H14L15 5 M8 8V14 M12 8V14",
    BoxZoom => "M2.5 7V5Q2.5 2.5 5 2.5H7 M13 2.5H15Q17.5 2.5 17.5 5V7 M17.5 13V15Q17.5 17.5 15 17.5H13 M7 17.5H5Q2.5 17.5 2.5 15V13 M6.5 10H13.5M10 6.5V13.5",
    Axis => "M3.5 3V17 M3.5 3H8 M3.5 10H6.5 M3.5 17H8 M13.75 3.5V16.5 M10.5 6.75L13.75 3.5L17 6.75 M10.5 13.25L13.75 16.5L17 13.25",
    MarkerA => "M3.25 3V17M7.5 15.5L11.9 4.5H12.6L17 15.5M9 12H15.5",
    MarkerB => "M3.25 3V17M8.5 15.5V4.5H12.8C17 4.5 17 9.75 12.8 9.75H8.5M12.8 9.75C17.8 9.75 17.8 15.5 12.8 15.5H8.5",
    Pin => "M6 2.5H14L13 4.5V8L15.5 11V12.5H4.5V11L7 8V4.5Z M10 12.5V17.75",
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
        self.symbol(size, ink, false)
    }

    fn symbol(self, size: f32, ink: Color, selected: bool) -> El {
        let shape = match self {
            Self::Play | Self::Pause | Self::Stop | Self::More | Self::Theme => {
                Shape::new().fill_path(self.path(), ink)
            }
            _ => {
                let outline = Shape::new().stroke_path(self.path(), 1.65, LineCap::Round, ink);
                // Indicate which pane is open and whether the inspector holds a snapshot
                // even without the button's neutral selection background.
                match (self, selected) {
                    (Self::LeftDock, true) => outline.rounded_rect([2.5, 3.5, 5., 13.], 1.5, ink),
                    (Self::RightDock, true) => outline.rounded_rect([12.5, 3.5, 5., 13.], 1.5, ink),
                    (Self::Pin, true) => outline.fill_path(self.path(), ink),
                    _ => outline,
                }
            }
        };
        canvas(shape.view_box(20., 20.))
            .size(size, size)
            .min_w(size)
    }
}

pub(super) const HELP_DELAY: f64 = 0.35;

// Keep Rune's press tracks mounted across an enabled → disabled change. A step
// can reach the end of a recording on release and must clear both tracks then.
fn press_feedback(button: El, t: Theme, scale: f32, disabled: bool) -> El {
    let button = button.press_scale(scale);
    if disabled {
        // Rune's disabled flag excludes focus but still permits pointer handlers.
        return button.inert().press_motion(Anim::INSTANT, Anim::INSTANT);
    }
    if t.reduced_motion {
        // Rune suppresses scaling in Reduce Motion. Skip the highlight fade too.
        return button.press_motion(Anim::INSTANT, Anim::INSTANT);
    }
    button.press_motion(
        Curve::tween(0.065, Easing::EASE_OUT),
        Curve::tween(0.135, Easing::EASE_OUT),
    )
}

/// Use a smaller movement on wide controls so captions stay legible.
pub(super) fn row_feedback(button: El, t: Theme, disabled: bool) -> El {
    press_feedback(button, t, 0.985, disabled)
}

pub(super) fn with_leading_icon(
    button: El,
    t: Theme,
    icon: Icon,
    ink: Color,
    disabled: bool,
) -> El {
    row_feedback(button, t, disabled).child(icon.draw(16., ink))
}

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
    let button = navigation(row(), t, selected)
        .key(key)
        .label(title)
        .help(title)
        .disabled(disabled)
        .focusable(!disabled)
        .min_w(0.)
        .center_y()
        .gap(ITEM_GAP)
        .h(CONTROL_SIZE)
        .px(RELATED_GAP);
    with_leading_icon(button, t, icon, ink, disabled)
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
    let selected = matches!(style, ButtonStyle::Selected | ButtonStyle::Toolbar(true));
    let glyph = icon.symbol(16., ink, selected);
    let button = el()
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
    let button = press_feedback(button, t, 0.90, disabled);
    if disabled {
        return button.child(glyph.layer_opacity(0.42));
    }
    button
        .cursor(Cursor::Pointer)
        .focus_ring(1.5, if primary { 1. } else { 0. }, t.cyan)
        .hover_group()
        .hover_fill(hover)
        .press_fill(press)
        .child(glyph)
}

pub(super) fn disclosure(closed: bool, t: Theme) -> El {
    let glyph = if closed { Icon::Next } else { Icon::Down };
    glyph.draw(16., t.quiet)
}

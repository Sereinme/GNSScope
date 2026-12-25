//! Workbench buttons, exclusive choices, independent legend items and PRNs.
use super::{CONTROL_RADIUS, CONTROL_SIZE, ITEM_GAP, NAV_DETAIL, RELATED_GAP, Theme, literal};
use rune::{Anim, Color, Cursor, Curve, Easing, El, row};

const INSET: f32 = 2.;
pub(super) const HEIGHT: f32 = CONTROL_SIZE - 2. * INSET;

/// A selected tool uses the same surface on a track and on its own. Data rows
/// and satellite selections have separate colors and never acquire a shadow.
#[derive(Clone, Copy)]
pub(super) enum ButtonStyle {
    Tool(bool),
    Secondary,
    Primary,
    Danger,
}

impl ButtonStyle {
    pub(super) fn ink(self, t: Theme, disabled: bool) -> Color {
        if disabled {
            return t.quiet.mix(t.panel, 0.28);
        }
        match self {
            Self::Tool(false) => t.muted,
            Self::Tool(true) | Self::Secondary => t.ink,
            Self::Primary => {
                if t.light {
                    t.panel
                } else {
                    t.base
                }
            }
            Self::Danger => t.danger,
        }
    }

    pub(super) fn row(self, t: Theme, disabled: bool) -> El {
        self.target(t, disabled, 0.985)
    }

    pub(super) fn icon(self, t: Theme, disabled: bool) -> El {
        self.target(t, disabled, 0.90)
            .no_window_drag()
            .w(CONTROL_SIZE)
            .min_w(CONTROL_SIZE)
            .center()
    }

    fn target(self, t: Theme, disabled: bool, scale: f32) -> El {
        let button = row()
            .role("button")
            .center_y()
            .h(CONTROL_SIZE)
            .radius(CONTROL_RADIUS)
            .press_scale(scale);
        let button = match self {
            Self::Tool(false) => button.hover(t.ink.alpha(0.055)).press(t.ink.alpha(0.10)),
            Self::Tool(true) | Self::Secondary => {
                let active = matches!(self, Self::Tool(true));
                let surface = if active && !t.light {
                    t.panel.mix(t.ink, 0.055)
                } else {
                    t.panel
                };
                let button = button
                    .fill(surface)
                    .border(1., t.outline())
                    .hover_border(t.ink.alpha(0.18))
                    .press(t.ink.alpha(0.10));
                if active {
                    button.shadow(
                        1.,
                        2.,
                        Color::BLACK.alpha(if t.light { 0.08 } else { 0.18 }),
                    )
                } else {
                    button.hover(t.ink.alpha(0.035))
                }
            }
            Self::Primary => button
                .fill(if disabled { t.grid } else { t.cyan })
                .hover_fill(t.cyan.mix(t.ink, 0.13))
                .press_fill(t.cyan.mix(if t.light { t.ink } else { t.base }, 0.21)),
            Self::Danger => button
                .fill(t.danger.alpha(0.12))
                .hover_fill(t.danger.alpha(0.18))
                .press_fill(t.danger.alpha(0.24)),
        };
        if disabled {
            return disable(button);
        }
        let (offset, ring) = match self {
            Self::Tool(_) => (0., t.cyan),
            Self::Danger => (1., t.danger),
            _ => (1., t.cyan),
        };
        let button = button
            .cursor(Cursor::Pointer)
            .focusable(true)
            .hover_group()
            .focus_ring(1.5, offset, ring);
        if t.reduced_motion {
            button.press_motion(Anim::INSTANT, Anim::INSTANT)
        } else {
            button.press_motion(
                Curve::tween(0.065, Easing::EASE_OUT),
                Curve::tween(0.135, Easing::EASE_OUT),
            )
        }
    }
}

/// Rune's disabled flag alone still permits pointer handlers. Stop both input
/// and press motion, including when an epoch step just reached the end.
pub(super) fn disable(button: El) -> El {
    button
        .disabled(true)
        .focusable(false)
        .cursor(Cursor::Default)
        .inert()
        .press_motion(Anim::INSTANT, Anim::INSTANT)
}

// A tracking PRN has two hit targets inside one frame. Keep the frame itself
// passive so that toggling a trace never selects its satellite (or vice versa).
pub(super) fn choice_frame(control: El, t: Theme, selected: bool) -> El {
    let (fill, border) = if selected {
        (
            t.panel.mix(t.cyan, if t.light { 0.12 } else { 0.045 }),
            t.cyan.alpha(0.50),
        )
    } else {
        (t.panel, t.outline())
    };
    control
        .h(HEIGHT)
        .center_y()
        .radius(CONTROL_RADIUS)
        .fill(fill)
        .border(1., border)
}

pub(super) fn choice_chip(t: Theme, selected: bool) -> El {
    choice_frame(choice_target(t, selected), t, selected).px(6.)
}

pub(super) fn choice_target(t: Theme, selected: bool) -> El {
    ButtonStyle::Tool(false)
        .row(t, false)
        .h(HEIGHT)
        .gap(ITEM_GAP)
        .checked(selected)
}

pub(super) fn choice_trigger(t: Theme, active: bool) -> El {
    let style = if active {
        ButtonStyle::Tool(true)
    } else {
        ButtonStyle::Secondary
    };
    style.row(t, false).h(HEIGHT).gap(ITEM_GAP).px(RELATED_GAP)
}

pub(super) fn segment_bar(t: Theme) -> El {
    row()
        .center_y()
        .gap(INSET)
        .padding(INSET)
        .radius(CONTROL_RADIUS + INSET)
        .fill(t.subtle())
}

pub(super) fn segment_item(t: Theme, selected: bool) -> El {
    ButtonStyle::Tool(selected)
        .row(t, false)
        .checked(selected)
        .h(HEIGHT)
        .gap(ITEM_GAP)
        .center()
        .px(RELATED_GAP)
}

/// Callers supply the localized label and the action, including keyboard routing.
pub(super) fn text_segment(t: Theme, key: impl Into<String>, title: &str, selected: bool) -> El {
    segment_item(t, selected)
        .key(key)
        .label(title)
        .a11y_value(if selected {
            crate::i18n::tr("Selected")
        } else {
            String::new()
        })
        .child(
            literal(title, NAV_DETAIL, if selected { t.ink } else { t.muted }).group_color(t.ink),
        )
}

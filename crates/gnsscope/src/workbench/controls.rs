//! Workbench buttons, exclusive choices, independent legend items and PRNs.
use super::{CONTROL_RADIUS, CONTROL_SIZE, ITEM_GAP, NAV_DETAIL, RELATED_GAP, Theme, literal};
use rune::{Anim, Color, Cursor, Curve, Easing, El, Transition, el, row};

#[cfg(test)]
mod tests;

const INSET: f32 = 2.;
pub(super) const HEIGHT: f32 = CONTROL_SIZE - 2. * INSET;
pub(super) const TIGHT_GAP: f32 = 2.;

/// Keep the full height in dense title and transport bars.
pub(super) fn toolbar_icon(button: El, compact: bool) -> El {
    if compact {
        button.w(24.).min_w(24.)
    } else {
        button
    }
}

// Rune anchors follow the presented rectangle. A stationary parent keeps the
// menu in place while its trigger springs back from the pressed scale.
pub(super) fn menu_anchor(key: &str) -> String {
    format!("{key}-anchor")
}

/// Standalone actions have a visible edge at rest. On a shared track only the
/// selected item gets its own surface. Plain targets also serve compound controls.
#[derive(Clone, Copy)]
pub(super) enum ButtonStyle {
    Plain,
    Secondary,
    Selected,
    Primary,
    Danger,
}

impl ButtonStyle {
    pub(super) fn tool(selected: bool) -> Self {
        if selected {
            Self::Selected
        } else {
            Self::Secondary
        }
    }

    pub(super) fn segment(selected: bool) -> Self {
        if selected {
            Self::Selected
        } else {
            Self::Plain
        }
    }

    pub(super) fn ink(self, t: Theme, disabled: bool) -> Color {
        if disabled {
            return t.quiet.mix(t.panel, 0.28);
        }
        match self {
            Self::Plain | Self::Secondary => t.muted,
            Self::Selected => t.ink,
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
        if disabled {
            let button = match self {
                Self::Plain => button,
                Self::Primary => button.fill(t.grid),
                _ => button
                    .fill(if t.light { t.subtle() } else { t.panel })
                    .border(1., t.outline()),
            };
            return disable(button);
        }
        let button = match self {
            Self::Plain => button.hover(t.ink.alpha(0.055)).press(t.ink.alpha(0.10)),
            Self::Selected | Self::Secondary => {
                let selected = matches!(self, Self::Selected);
                let button = surface(button, t, selected)
                    .hover_border(t.hover_outline())
                    .press(t.ink.alpha(0.10));
                if selected {
                    button
                } else {
                    button.hover(t.ink.alpha(0.045))
                }
            }
            Self::Primary => button
                .fill(t.cyan)
                .border(1., Color::BLACK.alpha(0.10))
                .hover_fill(t.cyan.mix(t.ink, 0.13))
                .press_fill(t.cyan.mix(if t.light { t.ink } else { t.base }, 0.21)),
            Self::Danger => button
                .fill(t.danger.alpha(0.12))
                .border(1., t.danger.alpha(0.32))
                .hover_border(t.danger.alpha(0.50))
                .hover_fill(t.danger.alpha(0.18))
                .press_fill(t.danger.alpha(0.24)),
        };
        let ring = if matches!(self, Self::Danger) {
            t.danger
        } else {
            t.cyan
        };
        interactive(button, t).focus_ring(1.5, 0., ring)
    }
}

fn surface(control: El, t: Theme, selected: bool) -> El {
    let (fill, shadow) = match (t.light, selected) {
        (true, false) => (t.panel, 0.025),
        (true, true) => (t.panel, 0.08),
        (false, false) => (t.panel.mix(t.ink, 0.012), 0.065),
        (false, true) => (t.panel.mix(t.ink, 0.055), 0.18),
    };
    control
        .radius(CONTROL_RADIUS)
        .fill(fill)
        .border(1., t.outline())
        .shadow(1., 2., Color::BLACK.alpha(shadow))
}

pub(super) fn action_surface(control: El, t: Theme) -> El {
    surface(control, t, false)
}

fn interactive(control: El, t: Theme) -> El {
    let control = control
        .cursor(Cursor::Pointer)
        .focusable(true)
        .hover_group();
    if t.reduced_motion {
        control.press_motion(Anim::INSTANT, Anim::INSTANT)
    } else {
        control.press_motion(
            Curve::tween(0.065, Easing::EASE_OUT),
            Curve::tween(0.135, Easing::EASE_OUT),
        )
    }
}

/// A list supplies its own background. Keep the text and columns still on press.
pub(super) fn row_action(control: El, t: Theme) -> El {
    interactive(control, t)
        .press(t.ink.alpha(0.10))
        .radius(CONTROL_RADIUS)
        .focus_ring(1.5, 0., t.cyan)
}

/// A history row can own the hover background for several independent actions.
pub(super) fn navigation_surface(control: El, t: Theme, selected: bool) -> El {
    let control = control.radius(CONTROL_RADIUS).hover(t.ink.alpha(0.055));
    if selected {
        surface(control, t, true)
    } else {
        control
    }
}

pub(super) fn row_target(control: El, t: Theme, selected: bool) -> El {
    navigation_surface(row_action(control, t), t, selected)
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
    let frame = action_surface(control, t).h(HEIGHT).center_y();
    if selected {
        frame
            .fill(t.panel.mix(t.cyan, if t.light { 0.12 } else { 0.045 }))
            .border(1., t.cyan.alpha(0.50))
    } else {
        frame
    }
}

pub(super) fn choice_chip(t: Theme, selected: bool) -> El {
    choice_frame(choice_target(t, selected), t, selected).px(6.)
}

pub(super) fn choice_target(t: Theme, selected: bool) -> El {
    ButtonStyle::Plain
        .row(t, false)
        .h(HEIGHT)
        .gap(ITEM_GAP)
        .checked(selected)
}

pub(super) fn choice_trigger(t: Theme, active: bool) -> El {
    ButtonStyle::tool(active)
        .row(t, false)
        .h(HEIGHT)
        .gap(ITEM_GAP)
        .px(RELATED_GAP)
}

pub(super) fn picker_arrow(t: Theme, open: bool, filtered: bool) -> El {
    let icon = if open {
        super::Icon::Up
    } else {
        super::Icon::Down
    };
    icon.draw(12., if open || filtered { t.cyan } else { t.muted })
}

pub(super) fn segment_bar(t: Theme) -> El {
    row()
        .focus_group()
        .center_y()
        .gap(INSET)
        .padding(INSET)
        .radius(CONTROL_RADIUS + INSET)
        .fill(t.subtle())
}

fn segment_item(t: Theme, style: ButtonStyle) -> El {
    style
        .row(t, false)
        .h(HEIGHT)
        .gap(ITEM_GAP)
        .center()
        .px(RELATED_GAP)
}

/// Rune matches across the window, so each simultaneous group (including the
/// other analysis pane) needs its own id. Only the decoration changes parents.
/// Append it last to keep unkeyed labels and icons at their original indices.
pub(super) fn sliding(
    control: El,
    t: Theme,
    group: &str,
    key: impl Into<String>,
    selected: bool,
) -> El {
    let key = key.into();
    let control = control.checked(selected).focus_selected(selected);
    if !selected {
        return control
            .key(key)
            .hover(t.ink.alpha(0.035))
            .press(t.ink.alpha(0.055));
    }
    let mut indicator = surface(el(), t, true)
        .key(format!("{key}-selection"))
        .absolute(0., 0.)
        .w_full()
        .h_full()
        .inert()
        .a11y_hidden()
        .transition(Transition::none())
        .paint_order(-1);
    if !t.reduced_motion {
        // Rune carries the previous velocity into a handover. Ease out early
        // enough for a second click to redirect a long slide promptly.
        indicator = indicator
            .animated_changes()
            .matched(group)
            .matched_in_place()
            .matched_motion(Curve::tween(0.18, Easing::cubic(0.25, 0.65, 0.4, 1.)));
    }
    // Paint the destination underneath its siblings too, so a slide in either
    // direction stays behind every label, even across wrapped rows.
    control
        .key(key)
        .hover(Color::TRANSPARENT)
        .press(Color::TRANSPARENT)
        .paint_order(-1)
        .child(indicator)
}

pub(super) fn segment_target(t: Theme) -> El {
    segment_item(t, ButtonStyle::Plain)
}

fn labeled(control: El, t: Theme, title: &str, selected: bool) -> El {
    control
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

/// Independent checkboxes can be on together and have no shared selection.
pub(super) fn text_toggle(t: Theme, key: &str, title: &str, checked: bool) -> El {
    labeled(
        segment_item(t, ButtonStyle::segment(checked)),
        t,
        title,
        checked,
    )
    .key(key)
    .checked(checked)
}

pub(super) fn text_segment(
    t: Theme,
    group: &str,
    key: impl Into<String>,
    title: &str,
    selected: bool,
) -> El {
    sliding(
        labeled(segment_target(t), t, title, selected),
        t,
        group,
        key,
        selected,
    )
}

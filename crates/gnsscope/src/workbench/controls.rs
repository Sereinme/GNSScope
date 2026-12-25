//! Shared appearance for exclusive choices, independent legend items and PRNs.
use super::{
    CONTROL_RADIUS, CONTROL_SIZE, ITEM_GAP, NAV_DETAIL, RELATED_GAP, Theme, icons, literal,
    navigation,
};
use rune::{Color, El, row};

const INSET: f32 = 2.;
pub(super) const HEIGHT: f32 = CONTROL_SIZE - 2. * INSET;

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

fn target(t: Theme) -> El {
    icons::row_feedback(navigation(row(), t, false), t, false)
        .h(HEIGHT)
        .center_y()
        .gap(ITEM_GAP)
}

pub(super) fn choice_target(t: Theme, selected: bool) -> El {
    target(t).checked(selected)
}

pub(super) fn choice_trigger(t: Theme, active: bool) -> El {
    choice_frame(target(t), t, active).px(RELATED_GAP)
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
    let item = choice_target(t, selected).center().px(RELATED_GAP);
    if selected {
        // A single raised surface marks the active mode. Leave the accent
        // outline to satellite selection and the keyboard focus ring.
        let surface = if t.light {
            t.panel
        } else {
            t.panel.mix(t.ink, 0.055)
        };
        item.fill(surface)
            .hover(Color::TRANSPARENT)
            .hover_border(t.ink.alpha(0.18))
            .border(1., t.outline())
            .shadow(
                1.,
                2.,
                Color::BLACK.alpha(if t.light { 0.08 } else { 0.18 }),
            )
    } else {
        item
    }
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

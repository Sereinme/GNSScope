//! Shared navigation geometry for Runs, Inspector and Configuration.
use super::*;

pub(super) const NAV_RADIUS: f32 = 6.;
pub(super) const CHEVRON_SIZE: f32 = 12.;
pub(super) const ROW_GAP: f32 = 3.;
pub(super) const SECTION_GAP: f32 = 18.;
pub(super) const ROW_LABEL: TextStyle = UI_BODY.lh(16.);
pub(super) const SECONDARY: TextStyle = TextStyle::new(12., 400.).lh(16.).features("'tnum' 1");
pub(super) const DOCK_TITLE: TextStyle = TextStyle::new(16., 560.);

pub(super) fn chevron(closed: bool, t: Theme) -> El {
    let icon = if closed { Icon::Next } else { Icon::Down };
    icon.draw(CHEVRON_SIZE, t.quiet)
}

pub(super) fn heading(t: Theme, key: impl Into<String>, title: &str, closed: bool) -> El {
    navigation(row(), t, false)
        .key(key)
        .label(title)
        .center_y()
        .gap(ITEM_GAP)
        .h(CONTROL_SIZE)
        .px(RELATED_GAP)
        .child(literal(title, SECONDARY, t.quiet).group_color(t.ink))
        .expanded(!closed)
        .child(chevron(closed, t))
        .child(el().grow(1.))
}

pub(super) fn selection_fill(t: Theme, selected: bool) -> Color {
    if selected {
        t.ink.alpha(if t.light { 0.075 } else { 0.10 })
    } else {
        Color::TRANSPARENT
    }
}

pub(super) fn navigation(control: El, t: Theme, selected: bool) -> El {
    control
        .role("button")
        .focusable(true)
        .focus_ring(1., 0., t.cyan)
        .cursor(Cursor::Pointer)
        .hover_group()
        .radius(NAV_RADIUS)
        .fill(selection_fill(t, selected))
        .hover(t.ink.alpha(0.055))
        .press(t.ink.alpha(0.10))
}

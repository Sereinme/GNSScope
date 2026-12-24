//! Shared navigation geometry for Runs, Inspector and Configuration.
use super::*;

pub(super) use super::{CONTROL_RADIUS as NAV_RADIUS, navigation, selection_fill};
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

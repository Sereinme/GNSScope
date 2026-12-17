use super::*;
use crate::workspace::Side;
use rune::{Key, PointerPress, Tx};

const FIRST: &str = "context-primary";
const SECOND: &str = "context-other-pane";
const WIDTH: f32 = 242.;
const ITEM_HEIGHT: f32 = 30.;

#[derive(Clone, Copy)]
enum Target {
    Page(Page),
    Satellite(u8),
    Event { epoch: usize, prn: Option<u8> },
}

pub(crate) struct ContextMenu {
    point: PointerPress,
    source: Side,
    target: Target,
    trigger: Option<String>,
}

impl ContextMenu {
    pub(super) fn page(s: &mut State, point: PointerPress, page: Page, key: &str, tx: &mut Tx) {
        Self::open(
            s,
            point,
            s.active_side(),
            Target::Page(page),
            Some(key.into()),
            tx,
        );
    }

    pub(super) fn satellite(element: El, side: Side, prn: u8) -> El {
        element.on_secondary_press(move |s: &mut State, point, tx| {
            Self::open(s, point, side, Target::Satellite(prn), None, tx);
        })
    }

    pub(super) fn event(element: El, epoch: usize, prn: Option<u8>, key: String) -> El {
        element.on_secondary_press(move |s: &mut State, point, tx| {
            Self::open(
                s,
                point,
                s.active_side(),
                Target::Event { epoch, prn },
                Some(key.clone()),
                tx,
            );
        })
    }

    fn open(
        s: &mut State,
        point: PointerPress,
        source: Side,
        target: Target,
        trigger: Option<String>,
        tx: &mut Tx,
    ) {
        s.context_menu = Some(Self {
            point,
            source,
            target,
            trigger,
        });
        tx.focus_when_shown(FIRST, tx.by_keys());
    }

    pub(crate) fn dismiss(s: &mut State, tx: &mut Tx) -> bool {
        let Some(menu) = s.context_menu.take() else {
            return false;
        };
        if let Some(trigger) = menu.trigger {
            tx.return_focus(trigger, tx.by_keys());
        }
        true
    }

    fn invoke(s: &mut State, other: bool, tx: &mut Tx) {
        let Some(menu) = s.context_menu.take() else {
            return;
        };
        s.navigate(|s| {
            s.activate_side(menu.source);
            match (menu.target, other) {
                (Target::Page(page), false) => s.choose_page(page),
                (Target::Page(page), true) => {
                    let prn = s.analysis(menu.source.other()).focus_prn;
                    s.open_other(page, prn, false, None);
                }
                (Target::Satellite(prn), false) => s.open_single_tracking(prn),
                (Target::Satellite(prn), true) => {
                    s.open_other(Page::Tracking, Some(prn), true, None)
                }
                (Target::Event { epoch, prn }, false) => s.locate_event(epoch, prn),
                (Target::Event { epoch, prn }, true) => {
                    let page = if prn.is_some() {
                        Page::Tracking
                    } else {
                        s.page
                    };
                    s.open_other(page, prn, prn.is_some(), Some(epoch));
                }
            }
        });
        if tx.by_keys() && s.split() {
            let key = match s.active_side() {
                Side::Left => "activate-left-pane",
                Side::Right => "activate-right-pane",
            };
            tx.focus_when_shown(key, true);
        }
    }
}

fn dismiss_area(key: &'static str) -> El {
    el().key(key)
        .no_window_drag()
        .on_press_tx(|s: &mut State, tx| {
            ContextMenu::dismiss(s, tx);
        })
        .on_secondary_press(|s: &mut State, _, tx| {
            ContextMenu::dismiss(s, tx);
        })
}

pub(super) fn view(s: &State, t: Theme, cx: &Cx<State>) -> Option<El> {
    let menu = s.context_menu.as_ref()?;
    let [width, height] = cx
        .layout_size("workbench")
        .or(s.workbench_size)
        .unwrap_or([s.width, 900.]);
    let chrome = cx.chrome_insets();
    let titlebar_bottom = chrome.top + chrome.height;
    let margin = RELATED_GAP;
    let menu_width = WIDTH.min((width - 2. * margin).max(0.));
    let menu_height = ITEM_HEIGHT * 2. + 2. * ITEM_GAP + 2.;
    let x = menu
        .point
        .x
        .clamp(margin, (width - menu_width - margin).max(margin));
    let top = titlebar_bottom + margin;
    let bottom = height - menu_height - margin;
    if bottom < top {
        return None;
    }
    let y = menu.point.y.clamp(top, bottom);
    // Keep the titlebar hit target clear of each end that has system controls.
    let clear = |inset| if inset > 0. { inset + ITEM_GAP } else { 0. };
    let leading = clear(chrome.leading);
    let trailing = clear(chrome.trailing);
    let (primary, icon, other) = match menu.target {
        Target::Page(page) => ("Open in this pane", Icon::page(page), "Open in other pane"),
        Target::Satellite(_) => (
            "Open single-satellite tracking",
            Icon::SingleTracking,
            "Track in other pane",
        ),
        Target::Event { .. } => ("Jump to snapshot", Icon::Clock, "Locate in other pane"),
    };
    let item = |key, title, icon: Icon, other| {
        row()
            .key(key)
            .role("menuitem")
            .label(i18n::tr(title))
            .focusable(true)
            .focus_ring(1., -1., t.cyan)
            .cursor(Cursor::Pointer)
            .center_y()
            .gap(RELATED_GAP)
            .px(RELATED_GAP)
            .h(ITEM_HEIGHT)
            .radius(CONTROL_RADIUS)
            .hover(t.ink.alpha(0.08))
            .child(icon.draw(16., t.muted))
            .child(label(title, UI_BODY, t.ink).truncate())
            .on_press_tx(move |s: &mut State, tx| ContextMenu::invoke(s, other, tx))
    };
    Some(
        el().key("workbench-context-layer")
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .raise()
            .modal_trap()
            .on_key_preview(|s: &mut State, event, tx| match event.key {
                Key::Escape => ContextMenu::dismiss(s, tx),
                Key::Up | Key::Down => {
                    tx.focus(
                        if tx.focused() == Some(FIRST) {
                            SECOND
                        } else {
                            FIRST
                        },
                        true,
                    );
                    true
                }
                Key::Enter => {
                    if !tx.key_repeat() {
                        ContextMenu::invoke(s, tx.focused() == Some(SECOND), tx);
                    }
                    true
                }
                _ => false,
            })
            .child(dismiss_area("dismiss-context-menu").pin(
                Some(0.),
                Some(titlebar_bottom),
                Some(0.),
                Some(0.),
            ))
            .children((chrome.height > 0. && leading + trailing < width).then(|| {
                dismiss_area("dismiss-context-menu-titlebar")
                    .pin(Some(leading), Some(chrome.top), Some(trailing), None)
                    .h(chrome.height)
            }))
            .child(
                col()
                    .key("workbench-context-menu")
                    .role("menu")
                    .label(i18n::tr("Analysis actions"))
                    .absolute(x, y)
                    .size(menu_width, menu_height)
                    .padding(ITEM_GAP)
                    .border(1., t.border)
                    .radius(CONTROL_RADIUS)
                    .fill(t.chrome)
                    .child(item(FIRST, primary, icon, false))
                    .child(item(SECOND, other, Icon::Split, true)),
            ),
    )
}

use crate::workbench::{
    BODY, CONTROL_SIZE, ITEM_GAP, Icon, MONO, RELATED_GAP, Theme, choice_chip,
    controls::{choice_trigger, menu_anchor, picker_arrow},
    label, popup, satellite_color,
};
use crate::{State, i18n};
use rune::{Align, El, HasPopup, Key, KeyEvent, ScrollSpec, Side, Tx, col, el, row};
use std::collections::BTreeSet;
use std::rc::Rc;

const BUTTON: &str = "acquisition-prn";
const POPOVER: &str = "acquisition-prn-picker";
const SCROLL: &str = "acquisition-prn-picker-scroll";
const TITLE: &str = "Choose matrix PRN";
const TILE: f32 = 48.0;

fn prn_text(prn: u8) -> String {
    format!("G{prn:02}")
}

fn option_key(prn: Option<u8>) -> String {
    prn.map_or_else(
        || "acquisition-prn-auto".into(),
        |prn| format!("acquisition-prn-g{prn:02}"),
    )
}

pub(super) fn button(
    pane: &crate::workspace::Analysis<'_>,
    t: Theme,
    current: Option<u8>,
    prns: &BTreeSet<u8>,
    open: bool,
) -> El {
    let value = current.map_or_else(|| "PRN".into(), prn_text);
    let initial = current.filter(|prn| prns.contains(prn));
    let trigger = choice_trigger(t, open)
        .key(pane.control_key(BUTTON))
        .label(i18n::tr(TITLE))
        .a11y_value(value.clone())
        .has_popup(HasPopup::Menu)
        .controls(POPOVER)
        .expanded(open)
        .help(i18n::tr(TITLE))
        .size(65.0, CONTROL_SIZE)
        .justify_between()
        .child(label(
            value,
            MONO,
            current.map_or(t.ink, |prn| satellite_color(prn, t)),
        ))
        .child(picker_arrow(t, open, false))
        .on_press_tx(move |s: &mut State, tx| show(s, initial, tx))
        .on_key_preview(move |s: &mut State, event, tx| {
            if (matches!(event.key, Key::Down | Key::Up | Key::Enter)
                || matches!(&event.key, Key::Text(text) if text == " "))
                && !event.mods.cmd
                && !event.mods.ctrl
                && !event.mods.shift
            {
                if !tx.key_repeat() {
                    show(s, initial, tx);
                }
                true
            } else {
                false
            }
        });
    row()
        .key(menu_anchor(&pane.control_key(BUTTON)))
        .child(trigger)
}

fn show(s: &mut State, initial: Option<u8>, tx: &mut Tx) {
    s.diagnostics.acquisition.choose_prn = true;
    tx.focus(option_key(initial), tx.by_keys());
}

fn dismiss(s: &mut State, tx: &mut Tx) {
    s.diagnostics.acquisition.choose_prn = false;
    tx.return_focus(
        s.control_key(s.active_side(), BUTTON),
        tx.by_keys() || tx.focus_visible(),
    );
}

fn select(s: &mut State, prn: Option<u8>, tx: &mut Tx) {
    s.diagnostics.acquisition.select_prn(prn);
    dismiss(s, tx);
}

pub(super) fn popover(
    pane: &crate::workspace::Analysis<'_>,
    t: Theme,
    current: Option<u8>,
    local: Option<u8>,
    global: Option<u8>,
    prns: &BTreeSet<u8>,
) -> El {
    let columns = prns.len().clamp(1, 8);
    let inset = RELATED_GAP + 1.0;
    let width = (columns as f32 * (TILE + ITEM_GAP) - ITEM_GAP + 2.0 * inset).max(172.0);
    let tile_width = (width - 2.0 * inset + ITEM_GAP) / columns as f32 - ITEM_GAP;
    let options: Rc<[u8]> = prns.iter().copied().collect();
    let option = |index, title: String, prn: Option<u8>| {
        let choices = Rc::clone(&options);
        let selected = local == prn;
        let is_current = prn.is_some() && prn == current;
        let ink = if selected || is_current {
            prn.map_or(t.cyan, |prn| satellite_color(prn, t))
        } else {
            t.ink
        };
        let mut item = choice_chip(t, selected)
            .key(option_key(prn))
            .role("menuitemradio")
            .label(title.clone())
            .on_press_tx(move |s: &mut State, tx| select(s, prn, tx))
            .on_key_preview(move |s: &mut State, event, tx| {
                if !event.mods.cmd
                    && !event.mods.ctrl
                    && !event.mods.alt
                    && (event.key == Key::Enter
                        || matches!(&event.key, Key::Text(text) if text == " "))
                {
                    if !tx.key_repeat() {
                        select(s, prn, tx);
                    }
                    return true;
                }
                navigate(event, tx, &choices, index, columns)
            });
        if prn.is_some() {
            item = item.w(tile_width).center().child(label(title, MONO, ink));
            if selected {
                item = item.child(
                    Icon::Check
                        .draw(8.0, t.cyan)
                        .key("acquisition-prn-selection-mark")
                        .absolute(2.0, (crate::workbench::controls::HEIGHT - 8.) / 2.),
                );
            }
            if is_current {
                item = item.description(i18n::tr("Current PRN"));
                if !selected {
                    item = item.border(1.0, t.cyan.alpha(0.48));
                }
            }
        } else {
            let check = if selected {
                Icon::Check
                    .draw(10.0, t.cyan)
                    .key("acquisition-prn-selection-mark")
            } else {
                el().size(10.0, 10.0)
            };
            item = item
                .px(ITEM_GAP)
                .gap(ITEM_GAP)
                .child(check)
                .child(label(title, BODY, ink));
            if let Some(prn) = global {
                item = item.child(el().grow(1.0)).child(
                    label(prn_text(prn), MONO, satellite_color(prn, t))
                        .key("acquisition-prn-global-focus"),
                );
            }
        }
        item
    };

    let mut content = col()
        .gap(ITEM_GAP)
        .child(option(0, i18n::tr("Follow focus"), None));
    if !options.is_empty() {
        content = content.child(el().h(1.0).fill(t.border));
    }
    for (line, chunk) in options.chunks(columns).enumerate() {
        let mut tiles = row().gap(ITEM_GAP);
        for (column, &prn) in chunk.iter().enumerate() {
            tiles = tiles.child(option(
                line * columns + column + 1,
                prn_text(prn),
                Some(prn),
            ));
        }
        content = content.child(tiles);
    }

    popup(t)
        .key(POPOVER)
        .animated_changes()
        .role("menu")
        .label(i18n::tr(TITLE))
        .w(width)
        .min_h(0.0)
        .padding(RELATED_GAP)
        .anchored_fit(
            menu_anchor(&pane.control_key(BUTTON)),
            Side::Bottom,
            Align::Start,
            5.0,
        )
        .anchored_in(if pane.split() {
            pane.side.key()
        } else {
            "Acquisition"
        })
        .anchored_round()
        .raise()
        .modal_tx(true, dismiss)
        .modal_secondary_repost(false)
        .modal_wheel_outside(true)
        .child(
            col()
                .key(SCROLL)
                .min_h(0.0)
                .shrink()
                .scroll(ScrollSpec::default())
                .child(content),
        )
}

fn navigate(event: &KeyEvent, tx: &mut Tx, options: &[u8], index: usize, columns: usize) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let end = options.len();
    let next = match event.key {
        Key::Left => index.saturating_sub(1),
        Key::Right => (index + 1).min(end),
        Key::Up => index.saturating_sub(columns),
        Key::Down if index == 0 => 1.min(end),
        Key::Down if index.div_ceil(columns) < end.div_ceil(columns) => (index + columns).min(end),
        Key::Down => index,
        Key::Home => 0,
        Key::End => end,
        _ => return false,
    };
    let key = option_key(next.checked_sub(1).map(|i| options[i]));
    tx.focus(&key, true);
    tx.scroll_into_view_in(SCROLL, &key);
    true
}

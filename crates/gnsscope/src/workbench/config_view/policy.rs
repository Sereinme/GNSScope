use super::*;
use crate::preferences::Language;
use crate::workbench::{controls, popup};
use rune::{HasPopup, Key, Side, Tx};

const BUTTON: &str = "l5-policy";
const MENU: &str = "l5-policy-menu";
const POLICIES: [L5Policy; 3] = [L5Policy::Strict, L5Policy::Research, L5Policy::L1Reference];

pub(super) fn title(l: Language) -> &'static str {
    l.choose("L5 health policy", "L5 健康检查策略")
}

fn key(policy: L5Policy) -> &'static str {
    match policy {
        L5Policy::Strict => "l5-policy-strict",
        L5Policy::Research => "l5-policy-research",
        L5Policy::L1Reference => "l5-policy-l1-reference",
    }
}

fn open(s: &mut State, tx: &mut Tx) {
    s.panels.l5_policy_open = true;
    tx.focus(key(s.draft.options.l5_health_policy), tx.by_keys());
}

fn dismiss(s: &mut State, tx: &mut Tx) {
    s.panels.l5_policy_open = false;
    tx.return_focus(BUTTON, tx.by_keys() || tx.focus_visible());
}

pub(super) fn trigger(state: &State, t: Theme, current: L5Policy) -> El {
    let l = state.ui.language;
    let expanded = state.panels.l5_policy_open;
    let button = controls::choice_trigger(t, expanded)
        .key(BUTTON)
        .label(title(l))
        .a11y_value(current.title(l))
        .description(current.description(l))
        .has_popup(HasPopup::Menu)
        .controls(MENU)
        .expanded(expanded)
        .child(literal(current.title(l), UI_BODY, t.ink).key("l5-policy-value"))
        .child(controls::picker_arrow(t, expanded, false));
    row()
        .key(controls::menu_anchor(BUTTON))
        .on_key_preview(|s: &mut State, event, tx| {
            if matches!(event.key, Key::Down | Key::Up) && !event.mods.cmd && !event.mods.ctrl {
                open(s, tx);
                return true;
            }
            false
        })
        .child(activate_button(button, open))
}

pub(super) fn menu(state: &State, t: Theme) -> El {
    let l = state.ui.language;
    let mut menu = popup(t)
        .key(MENU)
        .role("menu")
        .label(title(l))
        .w(156.)
        .padding(ITEM_GAP)
        .gap(2.)
        .anchored_fit(
            controls::menu_anchor(BUTTON),
            Side::Bottom,
            Align::End,
            ITEM_GAP,
        )
        .anchored_in("configuration-dock")
        .anchored_round()
        .raise()
        .modal_tx(true, dismiss)
        .modal_secondary_repost(false)
        .modal_wheel_outside(true);
    for (index, policy) in POLICIES.into_iter().enumerate() {
        let selected = policy == state.draft.options.l5_health_policy;
        let choice = controls::choice_target(t, selected)
            .key(key(policy))
            .role("menuitemradio")
            .label(policy.title(l))
            .description(policy.description(l))
            .help(policy.description(l))
            .help_delay(super::super::HELP_DELAY)
            .px(RELATED_GAP)
            .child(literal(policy.title(l), UI_BODY, t.ink).grow(1.))
            .children(selected.then(|| Icon::Check.draw(12., t.cyan)))
            .on_key(move |_: &mut State, event, tx| {
                let last = POLICIES.len() - 1;
                let next = match event.key {
                    Key::Up => index.saturating_sub(1),
                    Key::Down => (index + 1).min(last),
                    Key::Home => 0,
                    Key::End => last,
                    _ => return false,
                };
                tx.focus(key(POLICIES[next]), true);
                true
            });
        menu = menu.child(activate_button(choice, move |s, tx| {
            s.draft.options.l5_health_policy = policy;
            s.draft_error = None;
            dismiss(s, tx);
        }));
    }
    menu
}

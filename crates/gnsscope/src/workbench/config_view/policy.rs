use super::*;
use crate::config::WeekMode;
use crate::preferences::Language;
use crate::workbench::{controls, popup};
use rune::{HasPopup, Key, Side, Tx};

#[derive(Clone, Copy, PartialEq)]
enum Choice {
    Health(L5Policy),
    Week(WeekMode),
}

impl Choice {
    fn current(s: &State) -> Self {
        if s.draft.options.l5() {
            Self::Health(s.draft.options.l5_health_policy)
        } else {
            Self::Week(s.draft.week_mode)
        }
    }

    fn items(self) -> [Self; 3] {
        match self {
            Self::Health(_) => {
                [L5Policy::Strict, L5Policy::Research, L5Policy::L1Reference].map(Self::Health)
            }
            Self::Week(_) => [WeekMode::Auto, WeekMode::Date, WeekMode::Manual].map(Self::Week),
        }
    }

    fn button(self) -> &'static str {
        match self {
            Self::Health(_) => "l5-policy",
            Self::Week(_) => "week-source",
        }
    }

    fn label(self, l: Language) -> &'static str {
        match self {
            Self::Health(_) => title(l),
            Self::Week(_) => week::title(l),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Health(L5Policy::Strict) => "l5-policy-strict",
            Self::Health(L5Policy::Research) => "l5-policy-research",
            Self::Health(L5Policy::L1Reference) => "l5-policy-l1-reference",
            Self::Week(WeekMode::Auto) => "week-source-auto",
            Self::Week(WeekMode::Date) => "week-source-date",
            Self::Week(WeekMode::Manual) => "week-source-manual",
        }
    }

    fn title(self, l: Language) -> &'static str {
        match self {
            Self::Health(p) => p.title(l),
            Self::Week(mode) => mode.title(l),
        }
    }

    fn description(self, l: Language) -> &'static str {
        match self {
            Self::Health(p) => p.description(l),
            Self::Week(mode) => mode.description(l),
        }
    }
}

pub(super) fn title(l: Language) -> &'static str {
    l.choose("L5 health policy", "L5 健康检查策略")
}

fn open(s: &mut State, tx: &mut Tx) {
    s.panels.config_menu_open = true;
    tx.focus(Choice::current(s).key(), tx.by_keys());
}

fn dismiss(s: &mut State, tx: &mut Tx) {
    s.panels.config_menu_open = false;
    tx.return_focus(
        Choice::current(s).button(),
        tx.by_keys() || tx.focus_visible(),
    );
}

pub(super) fn trigger(state: &State, t: Theme) -> El {
    let l = state.ui.language;
    let current = Choice::current(state);
    let key = current.button();
    let expanded = state.panels.config_menu_open;
    let button = controls::choice_trigger(t, expanded)
        .key(key)
        .label(current.label(l))
        .a11y_value(current.title(l))
        .description(current.description(l))
        .has_popup(HasPopup::Menu)
        .controls(format!("{key}-menu"))
        .expanded(expanded)
        .child(literal(current.title(l), UI_BODY, t.ink).key(format!("{key}-value")))
        .child(controls::picker_arrow(t, expanded, false));
    row()
        .key(controls::menu_anchor(key))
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
    let current = Choice::current(state);
    let items = current.items();
    let mut menu = popup(t)
        .key(format!("{}-menu", current.button()))
        .role("menu")
        .label(current.label(l))
        .w(156.)
        .padding(ITEM_GAP)
        .gap(2.)
        .anchored_fit(
            controls::menu_anchor(current.button()),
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
    for (index, policy) in items.into_iter().enumerate() {
        let selected = policy == current;
        let choice = controls::choice_target(t, selected)
            .key(policy.key())
            .role("menuitemradio")
            .label(policy.title(l))
            .description(policy.description(l))
            .help(policy.description(l))
            .help_delay(super::super::HELP_DELAY)
            .px(RELATED_GAP)
            .child(literal(policy.title(l), UI_BODY, t.ink).grow(1.))
            .children(selected.then(|| Icon::Check.draw(12., t.cyan)))
            .on_key(move |_: &mut State, event, tx| {
                let last = items.len() - 1;
                let next = match event.key {
                    Key::Up => index.saturating_sub(1),
                    Key::Down => (index + 1).min(last),
                    Key::Home => 0,
                    Key::End => last,
                    _ => return false,
                };
                tx.focus(items[next].key(), true);
                true
            });
        menu = menu.child(activate_button(choice, move |s, tx| {
            match policy {
                Choice::Health(p) => s.draft.options.l5_health_policy = p,
                Choice::Week(mode) => s.draft.week_mode = mode,
            }
            s.draft_error = None;
            dismiss(s, tx);
        }));
    }
    menu
}

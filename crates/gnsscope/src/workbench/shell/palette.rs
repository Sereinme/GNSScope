//! Search and run commands without replacing the current analysis or its scroll views.
use super::*;
use crate::preferences::Language;
use rune::{Key, KeyEvent};

const RESULTS: &str = "commands-scroll";
const QUERY: &str = "command-query";

impl Action {
    fn key(self) -> String {
        match self {
            Self::Quick => "command-jump",
            Self::Split => "command-split",
            Self::Focus => "command-focus",
            Self::Experiments => "command-experiments",
            Self::Export => "command-export",
            Self::ExportKeyed => "export-signal-csv",
            Self::Presets => "open-workspace-presets",
            Self::Annotations => "open-annotations",
            Self::SavePersonalLayout => "save-personal-layout",
            Self::RestorePersonalLayout => "restore-personal-layout",
            Self::Events => "command-events",
            Self::Settings => "command-settings",
            Self::Inspector => "command-inspector",
            Self::New => "command-new",
            Self::Open => "command-open",
            Self::Theme => "command-theme",
            Self::Reset => "command-reset",
            Self::Demo => "command-demo",
            Self::Page(page) => return format!("command-page-{page:?}"),
        }
        .into()
    }

    fn group(self, lang: Language) -> &'static str {
        match self {
            Self::New | Self::Open | Self::Demo => lang.choose("Recordings", "录制文件"),
            Self::Page(_) => lang.choose("Go to", "前往"),
            Self::Settings
            | Self::Inspector
            | Self::Theme
            | Self::Reset
            | Self::Presets
            | Self::SavePersonalLayout
            | Self::RestorePersonalLayout => lang.choose("Workspace", "工作区"),
            _ => lang.choose("Analysis", "分析"),
        }
    }
}

// A background job may change the set of available commands between keystrokes.
// Keep the highlighted action by identity, never by its old position in the list.
fn selected(s: &State, items: &[(Action, &str, String)]) -> Option<usize> {
    match s.command_selection {
        Some(action) => items.iter().position(|item| item.0 == action),
        None => (!items.is_empty()).then_some(0),
    }
}

fn navigate(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(event.key, Key::Escape | Key::Command('k')) {
        s.dismiss_commands(tx);
        return true;
    }
    if !matches!(event.key, Key::Down | Key::Up)
        || event.mods.shift
        || event.mods.alt
        || event.mods.ctrl
        || event.mods.cmd
    {
        return false;
    }
    if quick::resolve(s).is_some() {
        return true;
    }
    let items = options(s);
    let n = items.len();
    if n != 0 {
        let current = selected(s, &items).unwrap_or(0);
        let next = if event.key == Key::Down {
            (current + 1) % n
        } else {
            (current + n - 1) % n
        };
        let action = items[next].0;
        s.command_selection = Some(action);
        tx.focus(QUERY, true);
        if next == 0 {
            tx.scroll_to_instant(RESULTS, 0., 0.);
        } else {
            tx.scroll_into_view_in(RESULTS, action.key());
        }
    }
    true
}

fn submit(s: &mut State, tx: &mut Tx, light: bool) {
    if let Some(result) = quick::resolve(s) {
        if let Ok(jump) = result {
            jump.apply(s);
        }
        return;
    }
    let items = options(s);
    if let Some(i) = selected(s, &items) {
        invoke(s, items[i].0, tx, light);
    }
}

pub(super) fn view(s: &State, t: Theme, cx: &Cx<State>) -> El {
    let lang = s.ui.language;
    let [width, height] = cx
        .layout_size("workbench")
        .or(s.workbench_size)
        .unwrap_or([s.width, 900.]);
    let top = cx.chrome_insets().top + TITLEBAR_HEIGHT;
    let room = (height - top - 2. * GROUP_GAP).max(0.);
    let list_height = (room - 48.).clamp(0., 392.);
    let offset = ((room - list_height - 48.) * 0.28).max(0.) + GROUP_GAP;
    let placeholder = if s.shown_settings().components() && s.display_run().is_some() {
        if s.shown_settings().bds() {
            lang.choose(
                "Find commands or jump to C06, 42 s…",
                "搜索命令，或跳转到 C06、42 s…",
            )
        } else {
            lang.choose(
                "Find commands or jump to G28, 20 s…",
                "搜索命令，或跳转到 G28、20 s…",
            )
        }
    } else if !s.shown_settings().l1ca() || s.display_run().is_none() {
        lang.choose("Find commands…", "搜索命令…")
    } else {
        lang.choose(
            "Find commands or jump to G31 PLL, 46.999 s…",
            "搜索命令，或跳转到 G31 PLL、46.999 s…",
        )
    };
    let mut input = input_field(t, &s.command, UI_BODY)
        .key(QUERY)
        .label(i18n::tr("Command search"))
        .controls(RESULTS)
        .description(lang.choose(
            "Use ↑ and ↓ to select, Enter to run.",
            "用上下方向键选择，回车执行。",
        ))
        .single_line()
        .grow(1.)
        .w(0.)
        .h(32.)
        .placeholder(placeholder, t.quiet)
        .on_edit(|s: &mut State| &mut s.command)
        .on_input_change(|s: &mut State, tx| {
            s.command_selection = None;
            tx.scroll_to_instant(RESULTS, 0., 0.);
        })
        .on_submit(move |s: &mut State, tx| submit(s, tx, t.light));
    let mut list = col().padding(RELATED_GAP);
    match quick::resolve(s) {
        Some(Ok(jump)) => {
            input = input.active_descendant(Action::Quick.key());
            list = list.child(item(t, Action::Quick, jump.title, String::new(), true));
        }
        Some(Err(message)) => {
            list = list.child(
                literal(message, UI_BODY, t.amber)
                    .key("command-feedback")
                    .role("status")
                    .padding(PANEL_INSET)
                    .wrap(),
            );
        }
        None => {
            let items = options(s);
            let active = selected(s, &items);
            if let Some(i) = active {
                input = input.active_descendant(items[i].0.key());
            }
            if items.is_empty() {
                list = list.child(
                    empty_message(t, "No matching commands")
                        .key("command-empty")
                        .role("status")
                        .padding(PANEL_INSET),
                );
            }
            let mut last = "";
            for (i, (action, title, shortcut)) in items.into_iter().enumerate() {
                let group = action.group(lang);
                if s.command.text.trim().is_empty() && group != last {
                    list = list.child(
                        literal(group, UI_DETAIL, t.quiet)
                            .px(RELATED_GAP)
                            .pt(if i == 0 { ITEM_GAP } else { PANEL_INSET })
                            .pb(ITEM_GAP),
                    );
                    last = group;
                }
                list = list.child(item(
                    t,
                    action,
                    i18n::tr(title),
                    shortcut,
                    active == Some(i),
                ));
            }
        }
    }
    let close = ButtonStyle::Secondary
        .row(t, false)
        .key("close-commands")
        .label(i18n::tr("Close commands"))
        .px(RELATED_GAP)
        .center()
        .child(literal("Esc", NAV_DETAIL, t.quiet));
    let search = row()
        .center_y()
        .h(48.)
        .pl(GROUP_GAP)
        .pr(RELATED_GAP)
        .gap(ITEM_GAP)
        .border_sides([0., 0., 1., 0.], t.separator)
        .child(Icon::Search.draw(17., t.muted))
        .child(input)
        .child(activate_button(close, State::dismiss_commands));
    let dialog = popup(t)
        .key("command-palette")
        // A match must be clickable on the first frame after filtering, even
        // when it was previously far below the viewport.
        .instant_changes()
        .role("dialog")
        .label(i18n::tr("Commands"))
        .modal_tx(true, State::dismiss_commands)
        .modal_secondary_repost(false)
        .transition(Transition::none())
        .on_key_preview(navigate)
        .w((width - 2. * GROUP_GAP).clamp(0., 560.))
        .radius(12.)
        .fill(t.panel)
        .child(search)
        .child(
            col()
                .key(RESULTS)
                .max_h(list_height)
                .scroll(ScrollSpec::default())
                .child(list),
        );
    col()
        .key("command-layer")
        .transition(t.enter(0.45))
        .pin(Some(0.), Some(top), Some(0.), Some(0.))
        .raise()
        .items_center()
        .pt(offset)
        .fill(Color::BLACK.alpha(if t.light { 0.16 } else { 0.40 }))
        .child(dialog)
}

fn item(t: Theme, action: Action, title: String, shortcut: String, selected: bool) -> El {
    let control = navigation(row(), t, selected)
        .key(action.key())
        .label(&title)
        .min_h(32.)
        .px(RELATED_GAP)
        .py(ITEM_GAP)
        .center_y()
        .gap(RELATED_GAP)
        .preserve_focus_on_press(true)
        .on_focus_within_change(move |s: &mut State, focused, _| {
            if focused {
                s.command_selection = Some(action);
            }
        })
        .child(
            action
                .symbol()
                .draw(16., if selected { t.cyan } else { t.muted }),
        )
        .child(literal(title, UI_BODY, t.ink).grow(1.).min_w(0.).wrap())
        .children((!shortcut.is_empty()).then(|| literal(shortcut, NAV_DETAIL, t.quiet)));
    activate_button(control, move |s, tx| invoke(s, action, tx, t.light))
}

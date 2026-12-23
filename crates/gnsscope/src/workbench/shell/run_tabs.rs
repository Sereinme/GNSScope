//! Record navigation sits above, and remains independent of, the analysis page tabs.
use super::*;
use rune::Key;

const HEIGHT: f32 = 32.;
const MIN_TAB: f32 = 132.;
const MAX_TAB: f32 = 212.;
const SCROLL: &str = "run-tabs-scroll";

fn focus(tx: &mut Tx, id: i64, ring: bool) {
    tx.focus(format!("run-tab-{id}"), ring);
    tx.scroll_into_view_in(SCROLL, format!("run-tab-slot-{id}"));
}

fn select(s: &mut State, id: i64, tx: &mut Tx) {
    if !s.run_tab_ids().any(|open| open == id) {
        return;
    }
    if s.completed_run_id() == Some(id) {
        s.cancel_replay();
        s.experiments_open = false;
        s.close_research();
        s.shortcuts = false;
        s.dock = Dock::Analysis;
        s.save_workspace();
    } else {
        s.open_replay(id);
    }
    let ring = tx.by_keys();
    focus(tx, id, ring);
}

fn close(s: &mut State, id: i64, tx: &mut Tx) {
    let Some(index) = s.run_tab_ids().position(|open| open == id) else {
        return;
    };
    s.close_run_tab(id);
    let ring = tx.by_keys() || tx.focus_visible();
    if let Some(next) = s
        .run_tab_ids()
        .nth(index)
        .or_else(|| s.run_tab_ids().last())
    {
        focus(tx, next, ring);
    } else {
        tx.focus("nav-runs", ring);
    }
}

fn control(button: El, id: i64, action: fn(&mut State, i64, &mut Tx)) -> El {
    button
        .on_press_tx(move |s: &mut State, tx| action(s, id, tx))
        .on_key_preview(move |s: &mut State, event, tx| {
            if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
                return false;
            }
            if event.key == Key::Enter || matches!(&event.key, Key::Text(t) if t == " ") {
                if !tx.key_repeat() {
                    action(s, id, tx);
                }
                return true;
            }
            if event.key == Key::Delete {
                if !tx.key_repeat() {
                    close(s, id, tx);
                }
                return true;
            }
            let Some(i) = s.run_tab_ids().position(|open| open == id) else {
                return false;
            };
            let last = s.run_tab_ids().len() - 1;
            let index = match event.key {
                Key::Home => 0,
                Key::End => last,
                Key::Left => i.saturating_sub(1),
                Key::Right => (i + 1).min(last),
                _ => return false,
            };
            if let Some(next) = s.run_tab_ids().nth(index) {
                focus(tx, next, true);
            }
            true
        })
}

fn tab(s: &State, t: Theme, id: i64, width: f32) -> El {
    let lang = s.ui.language;
    let active = s.completed_run_id() == Some(id);
    let pending = s.loading_replay() == Some(id);
    let failed = s.failed_replay() == Some(id);
    let name = s
        .projects
        .run_name(id)
        .filter(|name| !name.trim().is_empty())
        .map(str::to_owned)
        .or_else(|| {
            // The archive index is newest first, independent of project sorting.
            s.records
                .binary_search_by(|record| id.cmp(&record.id))
                .ok()
                .map(|i| source_title(&s.records[i].source))
        })
        .unwrap_or_else(|| lang.choose("Unavailable run", "运行不可用").to_owned());
    let title = format!("#{id} · {name}");
    let status = if pending {
        lang.choose("Loading replay…", "正在加载回放…")
    } else if failed {
        lang.choose("Retry replay", "重试回放")
    } else if active {
        lang.choose("Selected", "已选中")
    } else {
        lang.choose("Switch run", "切换运行")
    };
    let ink = if failed {
        t.danger
    } else if active || pending {
        t.cyan
    } else {
        t.quiet
    };
    let mut slot = row()
        .hover_group()
        .key(format!("run-tab-slot-{id}"))
        .w(width)
        .min_w(width)
        .h(HEIGHT)
        .center_y()
        .border_sides([0., 1., 0., 0.], t.separator)
        .fill(if active { t.panel } else { t.chrome });
    if active {
        slot = slot.child(
            el().key(format!("run-tab-active-{id}"))
                .pin(Some(0.), None, Some(0.), Some(0.))
                .h(2.)
                .fill(t.cyan)
                .inert()
                .a11y_hidden()
                .transition(Transition::none())
                .on_mount(move |_: &mut State, tx| {
                    tx.scroll_into_view_in(SCROLL, format!("run-tab-slot-{id}"))
                }),
        );
    }
    let switch = row()
        .key(format!("run-tab-{id}"))
        .role("tab")
        .label(&title)
        .checked(active)
        .a11y_value(status)
        .help(format!("{status} · {title}"))
        .help_delay(HELP_DELAY)
        .focusable(true)
        .focus_ring(1., -2., t.cyan)
        .cursor(Cursor::Pointer)
        .hover(t.ink.alpha(0.08))
        .press(t.ink.alpha(0.16))
        .min_w(0.)
        .grow(1.)
        .h(HEIGHT)
        .pl(RELATED_GAP)
        .gap(ITEM_GAP)
        .center_y()
        .child(
            literal(
                format!("#{id}{}", if pending { "…" } else { "" }),
                NAV_DETAIL,
                ink,
            )
            .max_w(width * 0.42)
            .truncate(),
        )
        .child(
            literal(
                name,
                if active { NAV_ACTIVE } else { NAV_LABEL },
                if active { t.ink } else { t.muted },
            )
            .key(format!("run-tab-name-{id}"))
            .min_w(0.)
            .grow(1.)
            .truncate(),
        );
    let close_button = icon_button(
        t,
        format!("run-tab-close-{id}"),
        &format!("{} · {title}", lang.choose("Close run tab", "关闭运行标签")),
        Icon::Close,
        false,
        false,
    )
    .group_opacity(if active { 1. } else { 0. }, 1.);
    slot.child(control(switch, id, select))
        .child(control(close_button, id, close))
}

pub(super) fn view(s: &State, t: Theme, width: f32) -> Option<El> {
    let count = s.run_tab_ids().len();
    if count == 0 {
        return None;
    }
    let lang = s.ui.language;
    let room = width - PANEL_INSET * 2.;
    let overflow = count as f32 * MIN_TAB > room;
    let tab_width = (room / count as f32).clamp(MIN_TAB, MAX_TAB).floor();
    let strip = row()
        .key(SCROLL)
        .grow(1.)
        .min_w(0.)
        .h(HEIGHT)
        .scroll_x()
        .child(row().children(s.run_tab_ids().map(|id| tab(s, t, id, tab_width))));
    let mut bar = row()
        .key("run-tabs")
        .role("tablist")
        .label(lang.choose("Open runs", "已打开的运行"))
        .px(PANEL_INSET)
        .h(HEIGHT)
        .min_h(HEIGHT)
        .min_w(0.)
        .center_y()
        .fill(t.chrome)
        .border_sides([0., 0., 1., 0.], t.separator)
        .child(strip);
    if overflow {
        let index = [s.loading_replay(), s.completed_run_id()]
            .into_iter()
            .flatten()
            .find_map(|id| s.run_tab_ids().position(|open| open == id));
        for (next, key, title, icon) in [
            (
                false,
                "run-tabs-previous",
                lang.choose("Previous run tab", "上一个运行标签"),
                Icon::Previous,
            ),
            (
                true,
                "run-tabs-next",
                lang.choose("Next run tab", "下一个运行标签"),
                Icon::Next,
            ),
        ] {
            let target = match (index, next) {
                (Some(i), true) => (i + 1) % count,
                (Some(i), false) => (i + count - 1) % count,
                (None, true) => 0,
                (None, false) => count - 1,
            };
            if let Some(id) = s.run_tab_ids().nth(target) {
                bar = bar.child(activate_button(
                    icon_button(t, key, title, icon, false, false),
                    move |s, tx| select(s, id, tx),
                ));
            }
        }
    }
    Some(bar)
}

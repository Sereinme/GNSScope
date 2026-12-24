//! Transient controls for the saved-run list. Search occupies the title's slot.
use super::*;
use crate::projects::Scope;
use crate::workbench::icons::{command_key, toolbar_button};
use rune::{Key, KeyEvent, Tx};

pub(super) fn searching(s: &State) -> bool {
    s.panels.search_open || !s.archive_query.text.is_empty()
}

pub(crate) fn open_search(s: &mut State, tx: &mut Tx) {
    if !s.visible_sidebars(s.compact()).0 {
        s.toggle_sidebar(Dock::Runs);
    }
    s.panels.history_closed = false;
    s.panels.search_open = true;
    tx.focus_when_shown("archive-search", true);
    tx.scroll_to_instant(SCROLL, 0., 0.);
}

pub(super) fn reveal_history(s: &mut State, tx: &mut Tx) {
    s.panels.history_closed = false;
    // With a long queue, revealing just the heading can leave every match offscreen.
    tx.scroll_key_to("run-history", RELATED_GAP);
}

pub(super) fn refresh(s: &mut State) {
    s.archive_limit = ARCHIVE_PAGE_SIZE;
    s.projects.collapsed.clear();
}

fn close_search(s: &mut State, tx: &mut Tx) {
    s.panels.search_open = false;
    s.archive_query = rune::TextEdit::default();
    refresh(s);
    tx.return_focus(
        if s.records.is_empty() {
            "new-analysis"
        } else {
            "archive-find"
        },
        tx.by_keys(),
    );
}

pub(super) fn search_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    // The project editor and open menus own their own Escape handling.
    if event.key != Key::Escape
        || !searching(s)
        || s.run_menu.is_some()
        || (s.projects.editor.is_some() && tx.focused() != Some("archive-search"))
    {
        return false;
    }
    close_search(s, tx);
    true
}

pub(super) fn header(s: &State, t: Theme) -> El {
    let lang = s.ui.language;
    let hint = lang.choose(
        "Search project, recording, run, notes, date or #ID",
        "搜索项目、录制、运行、备注、日期或编号",
    );
    let mut header = row().key("runs-header").center_y().gap(ITEM_GAP).h(32.);
    let scope = organizer::scope_name(s);
    let filtered = s.projects.favorites || s.archive_filter.is_some();
    let filters = || {
        let menu = RunMenu::Filters;
        let open = s.run_menu.as_ref() == Some(&menu);
        let button = icon_button(
            t,
            "archive-filters",
            &menu.title(s),
            if s.records.is_empty() {
                Icon::Folder
            } else {
                Icon::Filters
            },
            scope.is_some() || filtered || s.projects.group_recordings || open,
            s.records.is_empty() && s.projects.editor.is_some(),
        );
        menu.bind(button.expanded(open).radius(NAV_RADIUS))
    };
    if searching(s) {
        let query = crate::workbench::input_field(t, &s.archive_query, ROW_LABEL)
            .key("archive-search")
            .label(i18n::tr("Search runs"))
            .single_line()
            .w(0.)
            .grow(1.)
            .h(CONTROL_SIZE)
            .px(RELATED_GAP)
            .placeholder(lang.choose("Search runs", "搜索记录"), t.quiet)
            .description(hint)
            .on_edit(|s: &mut State| &mut s.archive_query)
            .on_input_change(|s: &mut State, tx| {
                refresh(s);
                tx.scroll_to_instant(SCROLL, 0., 0.);
            });
        let close = toolbar_button(
            t,
            "archive-close-search",
            lang.choose("Close search", "关闭搜索"),
            Icon::Close,
            false,
            false,
        )
        .help_above()
        .help_keys(["Esc"]);
        header = header
            .child(query)
            .child(filters())
            .child(activate_button(close.radius(NAV_RADIUS), close_search));
    } else {
        header = header.child(label("Runs", DOCK_TITLE, t.ink).pl(RELATED_GAP).grow(1.));
        if !s.records.is_empty() || (s.archive.is_some() && !s.projects.unavailable) {
            header = header.child(filters());
        }
        if !s.records.is_empty() {
            let find = toolbar_button(t, "archive-find", "Search runs", Icon::Search, false, false)
                .controls("archive-search")
                .help_keys([command_key('F')])
                .help_row(hint);
            header = header.child(activate_button(find.radius(NAV_RADIUS), open_search));
        }
    }
    let new = nav_action(
        t,
        Icon::Compose,
        &i18n::tr("New analysis"),
        matches!(s.selection, Selection::Draft),
    )
    .key("new-analysis")
    .help_keys([command_key('N')])
    .child(
        literal(command_key('N'), NAV_DETAIL, t.quiet)
            .group_opacity(0., 1.)
            .a11y_hidden(),
    );
    let mut nav = col()
        .padding(RELATED_GAP)
        .pb(if s.compact() { 0. } else { RELATED_GAP })
        .gap(if s.compact() { ITEM_GAP } else { RELATED_GAP })
        .child(header)
        .child(activate_button(new, |s, _| s.open_draft()));
    if let Some(name) = scope {
        let clear = lang.choose("Clear project filter", "清除项目筛选");
        let chip = filter_chip(t, "project-clear", name, clear);
        nav = nav.child(activate_button(chip, |s, tx| {
            s.project_scope(Scope::All);
            reveal_history(s, tx);
            tx.return_focus("archive-filters", tx.by_keys());
        }));
    }
    if filtered {
        nav.child(clear_filters(s, t))
    } else {
        nav
    }
}

pub(super) fn tools(s: &State, t: Theme, summary: String) -> El {
    let lang = s.ui.language;
    let closed = s.panels.history_closed;
    let name = if searching(s) {
        lang.choose("Results", "搜索结果")
    } else if s.projects.group_recordings {
        lang.choose("Recordings", "录制文件")
    } else {
        lang.choose("Recent", "最近")
    };
    let bytes = s.archive.as_ref().and_then(|a| a.file_bytes());
    let size = storage_text(lang.choose("Library files", "库文件占用"), bytes, lang);
    let detail = lang.choose(
        "Database, WAL and shared memory at last refresh. Original recordings are stored separately.",
        "上次刷新时数据库、WAL 和共享内存文件的总大小。原始录制文件单独存放。",
    );
    let count = literal(&summary, SECONDARY, t.quiet)
        .key("archive-count")
        .min_w(0.)
        .truncate();
    let storage = format!("{size}\n{}", storage_help(bytes, lang, detail));
    if s.records.is_empty() {
        return literal(name, SECONDARY, t.quiet)
            .px(RELATED_GAP)
            .py(6.)
            .help(storage);
    }
    if searching(s) {
        return row()
            .h(CONTROL_SIZE)
            .center_y()
            .px(RELATED_GAP)
            .gap(ITEM_GAP)
            .child(literal(name, SECONDARY, t.quiet).grow(1.))
            .child(count.help(storage));
    }
    let title = if closed {
        lang.choose("Show history", "展开历史记录")
    } else {
        lang.choose("Hide history", "收起历史记录")
    };
    let toggle = heading(t, "archive-toggle", name, closed)
        .label(format!("{title} · {summary}"))
        .help(format!("{title}\n{storage}"))
        .child(count.group_opacity(
            if closed
                || s.archive_filter.is_some()
                || s.projects.favorites
                || s.projects.scope != Scope::All
            {
                1.
            } else {
                0.
            },
            1.,
        ));
    activate_button(toggle, |s, _| {
        s.panels.history_closed = !s.panels.history_closed
    })
}

fn clear_filters(s: &State, t: Theme) -> El {
    let lang = s.ui.language;
    let mut conditions = Vec::new();
    if let Some(outcome) = s.archive_filter {
        conditions.push(i18n::tr(outcome.label()));
    }
    if s.projects.favorites {
        conditions.push(lang.choose("Favorites", "收藏").into());
    }
    let conditions = conditions.join(" · ");
    let clear = lang.choose("Clear status and favorites", "清除状态和收藏筛选");
    let reset = filter_chip(t, "archive-clear-filters", &conditions, clear);
    activate_button(reset, |s, tx| {
        s.archive_filter = None;
        s.projects.favorites = false;
        refresh(s);
        reveal_history(s, tx);
        tx.return_focus("archive-filters", tx.by_keys());
    })
}

fn filter_chip(t: Theme, key: &'static str, name: &str, clear: &str) -> El {
    let title = format!("{clear} · {name}");
    navigation(row(), t, true)
        .key(key)
        .label(&title)
        .help(title)
        .center_y()
        .h(CONTROL_SIZE)
        .px(RELATED_GAP)
        .gap(ITEM_GAP)
        .child(
            literal(name, NAV_DETAIL, t.ink)
                .min_w(0.)
                .grow(1.)
                .truncate_middle(),
        )
        .child(Icon::Close.draw(14., t.muted))
}

pub(super) fn filters(s: &State, t: Theme, mut popup: El) -> El {
    if s.records.is_empty() {
        return organizer::projects(s, t, popup);
    }
    let lang = s.ui.language;
    for (outcome, key, title) in [
        (None, "archive-all", lang.choose("All statuses", "全部状态")),
        (Some(Outcome::Complete), "archive-complete", "Complete"),
        (Some(Outcome::Cancelled), "archive-cancelled", "Cancelled"),
        (Some(Outcome::Failed), "archive-failed", "Failed"),
    ] {
        let item = organizer::choice(t, key, &i18n::tr(title), s.archive_filter == outcome)
            .role("menuitemradio");
        popup = popup.child(activate_button(item, move |s, tx| {
            s.archive_filter = outcome;
            refresh(s);
            reveal_history(s, tx);
            RunMenu::dismiss(s, tx);
        }));
    }
    let favorites = organizer::choice(
        t,
        "archive-favorites",
        lang.choose("Favorites only", "仅看收藏"),
        s.projects.favorites,
    );
    let grouped = organizer::choice(
        t,
        "archive-group",
        lang.choose("Group by recording", "按录制分组"),
        s.projects.group_recordings,
    );
    let popup = popup
        .child(col().py(ITEM_GAP).child(divider(t)))
        .child(activate_button(
            favorites
                .role("menuitemcheckbox")
                .disabled(s.projects.unavailable)
                .focusable(!s.projects.unavailable),
            |s, tx| {
                s.projects.favorites = !s.projects.favorites;
                refresh(s);
                reveal_history(s, tx);
                RunMenu::dismiss(s, tx);
            },
        ))
        .child(activate_button(
            grouped.role("menuitemcheckbox"),
            |s, tx| {
                s.projects.group_recordings = !s.projects.group_recordings;
                refresh(s);
                reveal_history(s, tx);
                RunMenu::dismiss(s, tx);
            },
        ));
    if s.projects.unavailable {
        popup
    } else {
        organizer::projects(s, t, popup.child(col().py(ITEM_GAP).child(divider(t))))
    }
}

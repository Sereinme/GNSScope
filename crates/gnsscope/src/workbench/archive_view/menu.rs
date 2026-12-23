use super::*;
use crate::projects::Editor;
use rune::{Align, Cx, Side, Tx};

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum RunMenu {
    Projects,
    Filters,
    History(i64),
    Queue(usize),
    Confirm { id: i64, error: Option<String> },
}

impl RunMenu {
    fn key(&self) -> String {
        match self {
            Self::Projects => "project-switch".into(),
            Self::Filters => "archive-filters".into(),
            Self::History(id) | Self::Confirm { id, .. } => format!("run-more-{id}"),
            Self::Queue(index) => format!("queue-more-{index}"),
        }
    }

    pub(super) fn title(&self, lang: Language) -> String {
        match self {
            Self::Projects => lang.choose("Projects", "项目").into(),
            Self::Filters => lang.choose("Filter and group runs", "筛选与分组").into(),
            Self::History(id) | Self::Confirm { id, .. } => format!(
                "{} #{id}",
                lang.choose("Actions for run", "更多操作 · 分析")
            ),
            Self::Queue(i) => format!(
                "{} {}",
                lang.choose("Actions for queued analysis", "更多操作 · 排队任务"),
                i + 1
            ),
        }
    }

    pub(super) fn trigger(self, s: &State, t: Theme) -> El {
        let open = s.run_menu.as_ref() == Some(&self);
        let control = icon_button(
            t,
            self.key(),
            &self.title(s.ui.language),
            Icon::More,
            open,
            false,
        )
        .radius(NAV_RADIUS)
        .group_opacity(if open { 1. } else { 0. }, 1.)
        .expanded(open);
        self.bind(control)
    }

    pub(super) fn bind(self, control: El) -> El {
        let control = control
            .has_popup(rune::HasPopup::Menu)
            .controls("run-actions")
            .keyboard_focus_only()
            .preserve_focus_on_press(true);
        activate_button(control, move |s, tx| {
            let target = match self {
                Self::Filters => Some("archive-all".into()),
                Self::Projects => Some("project-select-all".into()),
                _ => self
                    .items(s)
                    .into_iter()
                    .find(|item| !item.disabled)
                    .map(|i| i.key),
            };
            s.run_menu = Some(self.clone());
            if let Some(key) = target {
                tx.focus_when_shown(key, tx.by_keys());
            }
        })
    }

    pub(crate) fn dismiss(s: &mut State, tx: &mut Tx) {
        if let Some(menu) = s.run_menu.take() {
            tx.return_focus(menu.key(), tx.by_keys() || tx.focus_visible());
        }
    }

    fn items(&self, s: &State) -> [Item; 3] {
        let lang = s.ui.language;
        match *self {
            Self::History(id) => {
                let favorite = if s.projects.favorite(id) {
                    lang.choose("Remove from favorites", "取消收藏")
                } else {
                    lang.choose("Add to favorites", "添加到收藏")
                };
                let damaged = s.projects.unavailable || s.projects.catalog.damaged.contains(&id);
                let editing = s.projects.editor.is_some();
                [
                    Item::new(
                        format!("run-favorite-{id}"),
                        favorite,
                        Icon::Star,
                        damaged,
                        move |s, tx| {
                            Self::dismiss(s, tx);
                            s.toggle_run_favorite(id);
                            if s.projects.failure.is_some() {
                                tx.scroll_into_view("project-error");
                            } else if s.projects.favorites && !s.projects.favorite(id) {
                                tx.focus_when_shown("archive-filters", tx.by_keys());
                            }
                        },
                    ),
                    Item::new(
                        format!("run-edit-{id}"),
                        lang.choose("Edit details…", "编辑名称、备注与项目…"),
                        Icon::Edit,
                        damaged || editing,
                        move |s, tx| organizer::edit(s, tx, Editor::Run(id)),
                    ),
                    Item::new(
                        format!("run-delete-{id}"),
                        lang.choose("Delete analysis…", "删除分析记录…"),
                        Icon::Trash,
                        editing || s.archive.is_none(),
                        move |s, tx| {
                            s.run_menu = Some(Self::Confirm { id, error: None });
                            tx.focus_when_shown("run-delete-cancel", true);
                        },
                    ),
                ]
            }
            Self::Queue(i) => [
                Item::new(
                    format!("queue-up-{i}"),
                    "Move up",
                    Icon::Up,
                    i == 0,
                    move |s, tx| {
                        s.run_menu = None;
                        s.move_queued(i, true);
                        tx.return_focus(Self::Queue(i.saturating_sub(1)).key(), tx.by_keys());
                    },
                ),
                Item::new(
                    format!("queue-down-{i}"),
                    "Move down",
                    Icon::Down,
                    i + 1 >= s.queue.len(),
                    move |s, tx| {
                        s.run_menu = None;
                        s.move_queued(i, false);
                        tx.return_focus(Self::Queue(i + 1).key(), tx.by_keys());
                    },
                ),
                Item::new(
                    format!("queue-remove-{i}"),
                    lang.choose("Remove from queue", "移出队列"),
                    Icon::Close,
                    false,
                    move |s, tx| {
                        s.run_menu = None;
                        s.remove_queued(i);
                        let target = s.queue.len().checked_sub(1).map_or_else(
                            || "new-analysis".into(),
                            |last| Self::Queue(i.min(last)).key(),
                        );
                        tx.return_focus(target, tx.by_keys());
                    },
                ),
            ],
            Self::Confirm { .. } | Self::Projects | Self::Filters => {
                unreachable!("only rows have actions")
            }
        }
    }
}

type Action = std::rc::Rc<dyn Fn(&mut State, &mut Tx)>;

struct Item {
    key: String,
    title: &'static str,
    icon: Icon,
    disabled: bool,
    action: Action,
}

impl Item {
    fn new(
        key: String,
        title: &'static str,
        icon: Icon,
        disabled: bool,
        action: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> Self {
        Self {
            key,
            title,
            icon,
            disabled,
            action: std::rc::Rc::new(action),
        }
    }

    fn view(self, t: Theme, menu: &RunMenu, destructive: bool) -> El {
        let ink = if self.disabled {
            t.quiet
        } else if destructive {
            t.danger
        } else {
            t.ink
        };
        let row = row()
            .key(self.key)
            .role("menuitem")
            .label(i18n::tr(self.title))
            .focusable(!self.disabled)
            .disabled(self.disabled)
            .center_y()
            .gap(RELATED_GAP)
            .px(RELATED_GAP)
            .h(30.)
            .radius(CONTROL_RADIUS)
            .child(self.icon.draw(16., ink))
            .child(label(self.title, UI_BODY, ink).truncate());
        if self.disabled {
            return row.layer_opacity(0.65);
        }
        let owner = menu.clone();
        activate_button(
            row.cursor(Cursor::Pointer)
                .hover(ink.alpha(0.08))
                .press(ink.alpha(0.14))
                .focus_ring(1., -1., t.cyan),
            move |s, tx| {
                // An automatic handoff may have invalidated this queue index.
                if s.run_menu.as_ref() == Some(&owner) {
                    (self.action)(s, tx);
                }
            },
        )
    }
}

fn card(t: Theme) -> El {
    col().radius(8.).fill(t.chrome).border(1., t.border).shadow(
        4.,
        16.,
        Color::BLACK.alpha(if t.light { 0.16 } else { 0.45 }),
    )
}

pub(in crate::workbench) fn overlay(s: &State, t: Theme, cx: &Cx<State>) -> Option<El> {
    let menu = s.run_menu.as_ref()?;
    if let RunMenu::Confirm { id, error } = menu {
        return confirm(s, t, *id, error.as_deref(), cx);
    }
    let align = if matches!(menu, RunMenu::Projects) {
        Align::Start
    } else {
        Align::End
    };
    let popup = card(t)
        .key("run-actions")
        .role("menu")
        .focus_group()
        .label(menu.title(s.ui.language))
        .w(200.)
        .padding(ITEM_GAP)
        .anchored(menu.key(), Side::Bottom, align, ITEM_GAP)
        .anchored_in("runs-dock")
        .anchored_round()
        .raise()
        .modal_tx(true, RunMenu::dismiss)
        .modal_secondary_repost(false);
    if matches!(menu, RunMenu::Projects) {
        return Some(organizer::projects(s, t, popup));
    }
    if matches!(menu, RunMenu::Filters) {
        return Some(controls::filters(s, t, popup));
    }
    let [first, second, last] = menu.items(s);
    Some(
        popup
            .child(first.view(t, menu, false))
            .child(second.view(t, menu, false))
            .child(col().py(ITEM_GAP).child(divider(t)))
            .child(last.view(t, menu, true)),
    )
}

fn confirm(s: &State, t: Theme, id: i64, error: Option<&str>, cx: &Cx<State>) -> Option<El> {
    let record = s.records.iter().find(|entry| entry.id == id)?;
    let lang = s.ui.language;
    let title = lang.choose("Delete this analysis?", "删除这条分析记录？");
    let name = s
        .projects
        .run_name(id)
        .map_or_else(|| run_title(&record.source, record.settings), str::to_owned);
    let detail = lang.choose(
        "This permanently removes its saved results, annotations and notes. Your original IQ file, other analyses and exports are kept.",
        "将永久删除这次分析的结果、标注及备注。原始 IQ 文件、其他分析记录和已导出的文件都会保留。",
    );
    let cancel = activate_button(
        button(t, "run-delete-cancel", "Cancel", false, false).h(30.),
        RunMenu::dismiss,
    );
    let delete = if error.is_some() {
        lang.choose("Retry deletion", "重试删除")
    } else {
        lang.choose("Delete analysis", "删除分析记录")
    };
    let remove = activate_button(
        row()
            .role("button")
            .key("run-delete-confirm")
            .label(delete)
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_ring(1.5, 1., t.danger)
            .h(30.)
            .center()
            .px(12.)
            .radius(CONTROL_RADIUS)
            .fill(t.danger.alpha(0.12))
            .hover(t.danger.alpha(0.18))
            .press(t.danger.alpha(0.24))
            .child(literal(delete, UI_BODY, t.danger)),
        move |s, tx| delete_record(s, tx, id),
    );
    let chrome = cx.chrome_insets();
    Some(
        el().pin(
            Some(0.),
            Some(chrome.top + chrome.height),
            Some(0.),
            Some(0.),
        )
        .raise()
        .center()
        .fill(Color::BLACK.alpha(0.28))
        .child(
            card(t)
                .key("run-delete-dialog")
                .role("alertdialog")
                .label(title)
                .modal_tx(true, RunMenu::dismiss)
                .modal_secondary_repost(false)
                .w((s.width - 32.).clamp(180., 392.))
                .padding(18.)
                .gap(14.)
                .child(
                    row()
                        .center_y()
                        .gap(RELATED_GAP)
                        .child(Icon::Trash.draw(18., t.danger))
                        .child(literal(title, TITLE, t.ink)),
                )
                .child(
                    col()
                        .gap(ITEM_GAP)
                        .child(literal(&name, UI_BODY, t.ink).help(name).truncate_middle())
                        .child(literal(
                            format!("#{id}  ·  {}", record.date()),
                            MONO,
                            t.muted,
                        )),
                )
                .child(literal(detail, UI_BODY, t.muted).wrap())
                .children(error.map(|message| {
                    let reason = if record.settings.l5() && record.outcome == Outcome::Complete {
                        lang.choose("Run kept. Check library access and restore the matching GPS-L5 archive before retrying.", "记录已保留。请检查库的写入权限，恢复匹配的 GPS-L5 归档后重试。")
                    } else {
                        lang.choose("Run kept. Check library access and retry when the current write finishes.", "记录已保留。请检查库的写入权限，待当前写入完成后重试。")
                    };
                    literal(reason, UI_BODY, t.danger).wrap().role("alert")
                        .key("run-delete-error").help(message)
                }))
                .child(
                    row()
                        .gap(RELATED_GAP)
                        .child(el().grow(1.))
                        .child(cancel)
                        .child(remove),
                ),
        ),
    )
}

fn delete_record(s: &mut State, tx: &mut Tx, id: i64) {
    if !matches!(s.run_menu, Some(RunMenu::Confirm { id: target, .. }) if target == id) {
        return;
    }
    let (Some(db), Some(record)) = (&s.archive, s.records.iter().find(|entry| entry.id == id))
    else {
        return RunMenu::dismiss(s, tx);
    };
    let lang = s.ui.language;
    match db.delete_record(record) {
        Ok(warning) => {
            s.run_menu = None;
            s.forget_record(id);
            if let Some(path) = warning {
                let reason = lang.choose(
                    "Run deleted. Close archive readers and check the remaining GPS-L5 files",
                    "记录已删除。请关闭读取归档的程序，检查剩余的 GPS-L5 文件",
                );
                s.archive_error = Some(format!("{reason} · {path}"));
            }
            if s.records.is_empty() {
                organizer::clear_filters(s);
            }
            let target = if !s.visible_sidebars(s.compact()).0 {
                "nav-runs"
            } else if s.records.is_empty() {
                "new-analysis"
            } else if controls::searching(s) {
                "archive-search"
            } else {
                "archive-toggle"
            };
            tx.return_focus(target, tx.by_keys());
        }
        Err(error) => {
            s.run_menu = Some(RunMenu::Confirm {
                id,
                error: Some(error.to_string()),
            });
            tx.focus("run-delete-cancel", true);
        }
    }
}

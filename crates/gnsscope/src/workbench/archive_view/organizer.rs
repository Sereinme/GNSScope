use super::*;
use crate::projects::{Editor, Scope};
use rune::{ScrollSpec, Tx};

pub(super) fn project_name(s: &State, project: Option<i64>) -> &str {
    project
        .and_then(|id| s.projects.catalog.names.get(&id))
        .map(String::as_str)
        .unwrap_or_else(|| s.ui.language.choose("Unassigned", "未归组"))
}

fn scope_name(s: &State, scope: Scope) -> &str {
    match scope {
        Scope::All => s.ui.language.choose("All projects", "全部项目"),
        Scope::Unassigned => project_name(s, None),
        Scope::Project(id) => project_name(s, Some(id)),
    }
}

fn choice(t: Theme, key: impl Into<String>, name: &str, selected: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(name)
        .help(name)
        .checked(selected)
        .focusable(true)
        .focus_ring(1., 0., t.cyan)
        .cursor(Cursor::Pointer)
        .center_y()
        .gap(ITEM_GAP)
        .h(28.)
        .px(ITEM_GAP)
        .radius(CONTROL_RADIUS)
        .fill(selection_fill(t, selected))
        .hover(t.ink.alpha(0.08))
        .child(
            literal(name, UI_BODY, if selected { t.cyan } else { t.ink })
                .min_w(0.)
                .grow(1.)
                .truncate(),
        )
}

fn tool(
    t: Theme,
    key: impl Into<String>,
    title: &str,
    icon: Icon,
    active: bool,
    disabled: bool,
) -> El {
    icon_button(t, key, title, icon, active, disabled)
        .size(24., 24.)
        .min_w(24.)
        .keyboard_focus_only()
        .preserve_focus_on_press(true)
}

pub(super) fn edit_button(
    s: &State,
    t: Theme,
    key: String,
    title: &str,
    icon: Icon,
    editor: Editor,
) -> El {
    let p = &s.projects;
    let disabled = p.unavailable
        || p.editor.is_some()
        || matches!(editor, Editor::Run(id) if p.catalog.damaged.contains(&id));
    let button = tool(t, key, title, icon, p.editor == Some(editor), disabled);
    if disabled {
        return button;
    }
    activate_button(button, move |s, tx| {
        s.edit_project_item(editor);
        tx.scroll_into_view("project-editor");
        if !matches!(editor, Editor::Recording(_)) {
            tx.focus("config-project-name", true);
        }
    })
}

pub(super) fn run_tools(s: &State, t: Theme, id: i64) -> El {
    let lang = s.ui.language;
    let favorite = s.projects.favorite(id);
    let title = if favorite {
        lang.choose("Remove from favorites", "取消收藏")
    } else {
        lang.choose("Add to favorites", "收藏运行")
    };
    let disabled = s.projects.unavailable || s.projects.catalog.damaged.contains(&id);
    let flag = tool(
        t,
        format!("run-favorite-{id}"),
        title,
        Icon::Flag,
        favorite,
        disabled,
    )
    .checked(favorite);
    let flag = if disabled {
        flag
    } else {
        activate_button(flag, move |s, tx| {
            s.toggle_run_favorite(id);
            if s.projects.failure.is_some() {
                tx.scroll_into_view("project-error");
            }
        })
    };
    let edit = edit_button(
        s,
        t,
        format!("run-edit-{id}"),
        lang.choose("Edit name, notes and project", "编辑名称、备注与项目"),
        Icon::Edit,
        Editor::Run(id),
    );
    col().gap(ITEM_GAP).child(flag).child(edit)
}

pub(super) fn view(s: &State, t: Theme) -> El {
    let lang = s.ui.language;
    let p = &s.projects;
    let mut panel = col().key("projects").gap(RELATED_GAP);
    if p.unavailable {
        let retry = tool(
            t,
            "projects-reload",
            lang.choose("Reload projects", "重新加载项目"),
            Icon::Reset,
            false,
            false,
        );
        return panel.child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(
                    literal(
                        lang.choose("Projects unavailable", "项目暂不可用"),
                        UI_DETAIL,
                        t.danger,
                    )
                    .role("status")
                    .min_w(0.)
                    .grow(1.)
                    .wrap(),
                )
                .child(activate_button(retry, |s, _| s.load_projects())),
        );
    }
    let scope = choice(t, "project-switch", scope_name(s, p.scope), false)
        .expanded(p.picker)
        .w(0.)
        .min_w(0.)
        .grow(1.)
        .child(super::super::icons::disclosure(!p.picker, t));
    let favorite = tool(
        t,
        "archive-favorites",
        lang.choose("Favorites only", "仅看收藏"),
        Icon::Flag,
        p.favorites,
        false,
    )
    .checked(p.favorites);
    let order = tool(
        t,
        "archive-chronological",
        if p.chronological {
            lang.choose("Group by project and recording", "按项目与录制分组")
        } else {
            lang.choose("Show by date", "按日期查看")
        },
        Icon::Clock,
        p.chronological,
        false,
    )
    .checked(p.chronological);
    let new = edit_button(
        s,
        t,
        "project-new".into(),
        lang.choose("New project", "新建项目"),
        Icon::Plus,
        Editor::Project(None),
    );
    panel = panel.child(
        row()
            .center_y()
            .gap(ITEM_GAP)
            .child(activate_button(scope, |s, _| {
                s.projects.picker = !s.projects.picker
            }))
            .child(new)
            .child(activate_button(order, |s, _| {
                s.projects.chronological = !s.projects.chronological
            }))
            .child(activate_button(favorite, |s, _| {
                s.projects.favorites = !s.projects.favorites;
                s.projects.collapsed.clear();
                s.archive_limit = crate::ARCHIVE_PAGE_SIZE;
            })),
    );
    if p.picker {
        panel = panel.child(project_list(s, t, false));
    } else if p.editor.is_none()
        && let Scope::Project(id) = p.scope
    {
        let add = choice(
            t,
            "project-add-recording",
            lang.choose("Add from history", "从历史记录归入"),
            false,
        )
        .child(Icon::Plus.draw(16., t.muted));
        panel = panel.child(activate_button(add, move |s, _| {
            clear_filters(s);
            s.projects.chronological = false;
            s.projects.adding_to = Some(id);
        }));
    } else if p.editor.is_none()
        && let Some(id) = p.adding_to
    {
        let back = tool(
            t,
            "project-add-cancel",
            lang.choose("Return to project", "返回项目"),
            Icon::Close,
            false,
            false,
        );
        let prompt = lang.choose(
            "Choose a recording folder or edit a run to add it to",
            "点击录制文件夹或编辑单次运行，归入",
        );
        panel = panel.child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(
                    literal(
                        format!("{prompt} {}", project_name(s, Some(id))),
                        UI_DETAIL,
                        t.muted,
                    )
                    .min_w(0.)
                    .grow(1.)
                    .wrap(),
                )
                .child(activate_button(back, move |s, _| {
                    s.project_scope(Scope::Project(id))
                })),
        );
    }
    if let Some(editor) = p.editor {
        panel = panel.child(form(s, t, editor));
    }
    if p.catalog.skipped > 0 {
        panel = panel.child(
            literal(
                format!(
                    "{} · {}",
                    lang.choose("Unreadable project data", "无法读取的项目数据"),
                    p.catalog.skipped
                ),
                UI_DETAIL,
                t.amber,
            )
            .key("project-warning")
            .role("status")
            .wrap(),
        );
    }
    if let Some(error) = &p.failure {
        panel = panel.child(
            literal(error, UI_DETAIL, t.danger)
                .key("project-error")
                .role("status")
                .wrap(),
        );
    } else if let Some(editor) = p.saved {
        let text = match editor {
            Editor::Project(None) => lang.choose("Project created", "项目已创建"),
            Editor::Project(Some(_)) => lang.choose("Project renamed", "项目已重命名"),
            Editor::Run(_) => lang.choose("Run details saved", "运行信息已保存"),
            Editor::Recording(_) => lang.choose("Recording moved", "录制已移动"),
        };
        panel = panel.child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(Icon::Check.draw(16., t.cyan))
                .child(
                    literal(text, UI_DETAIL, t.muted)
                        .key("project-saved")
                        .role("status")
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                )
                .child(activate_button(
                    tool(
                        t,
                        "project-dismiss",
                        lang.choose("Dismiss", "关闭提示"),
                        Icon::Close,
                        false,
                        false,
                    ),
                    |s, _| s.projects.saved = None,
                )),
        );
    }
    panel
}

fn project_list(s: &State, t: Theme, destination: bool) -> El {
    let lang = s.ui.language;
    let mut list = col();
    let scopes = [Scope::All, Scope::Unassigned]
        .into_iter()
        .chain(s.projects.catalog.names.keys().copied().map(Scope::Project));
    for scope in scopes {
        let (suffix, id) = match scope {
            Scope::All if destination => continue,
            Scope::All => ("all".to_owned(), None),
            Scope::Unassigned => ("none".to_owned(), None),
            Scope::Project(id) => (id.to_string(), Some(id)),
        };
        let (prefix, selected) = if destination {
            ("project-target", s.projects.destination == id)
        } else {
            ("project-select", s.projects.scope == scope)
        };
        let mut item = choice(
            t,
            format!("{prefix}-{suffix}"),
            scope_name(s, scope),
            selected,
        )
        .min_w(0.)
        .w(0.)
        .grow(1.);
        if selected {
            item = item.child(Icon::Check.draw(16., t.cyan));
        }
        let mut line = row()
            .gap(ITEM_GAP)
            .center_y()
            .child(activate_button(item, move |s, _| {
                if destination {
                    s.projects.destination = id;
                    s.projects.choosing = false;
                } else {
                    s.project_scope(scope);
                }
            }));
        if !destination && let Some(id) = id {
            line = line.child(edit_button(
                s,
                t,
                format!("project-rename-{id}"),
                lang.choose("Rename project", "重命名项目"),
                Icon::Edit,
                Editor::Project(Some(id)),
            ));
        }
        list = list.child(line);
    }
    col()
        .key(if destination {
            "project-destinations"
        } else {
            "project-list"
        })
        .max_h(140.)
        .scroll(ScrollSpec::default())
        .child(list)
}

fn form(s: &State, t: Theme, editor: Editor) -> El {
    let lang = s.ui.language;
    let title = match editor {
        Editor::Project(None) => lang.choose("New project", "新建项目").to_owned(),
        Editor::Project(Some(_)) => lang.choose("Rename project", "重命名项目").to_owned(),
        Editor::Run(id) => format!("{} #{id}", lang.choose("Edit run", "编辑运行")),
        Editor::Recording(_) => lang.choose("Move recording", "移动录制").to_owned(),
    };
    let mut form = col()
        .key("project-editor")
        .on_key_preview(|s: &mut State, event, tx| {
            if event.key != rune::Key::Escape {
                return false;
            }
            if s.projects.choosing {
                s.projects.choosing = false;
            } else {
                s.projects.close();
                tx.blur();
            }
            true
        })
        .gap(RELATED_GAP)
        .child(divider(t))
        .child(literal(title, UI_BODY, t.ink));
    if !matches!(editor, Editor::Recording(_)) {
        let prompt = if matches!(editor, Editor::Run(_)) {
            lang.choose("Run name (optional)", "运行名称（可选）")
        } else {
            lang.choose("Project name", "项目名称")
        };
        // The workbench routes history and Escape away from config-* text fields.
        form = form.child(
            field(t, "config-project-name", prompt, &s.projects.name)
                .single_line()
                .on_edit(|s: &mut State| &mut s.projects.name)
                .on_submit(save),
        );
    }
    if matches!(editor, Editor::Run(_)) {
        form = form.child(
            field(
                t,
                "config-run-note",
                lang.choose("Notes", "备注"),
                &s.projects.note,
            )
            .h(64.)
            .on_edit(|s: &mut State| &mut s.projects.note),
        );
    }
    if let Editor::Recording(id) = editor
        && let Some(r) = s.records.iter().find(|r| r.id == id)
    {
        let detail = library::source_detail(&r.source);
        form = form
            .child(
                literal(&detail, UI_DETAIL, t.ink)
                    .help(&detail)
                    .truncate_middle(),
            )
            .child(
                literal(
                    lang.choose(
                        "Moves all runs of this recording, including future runs.",
                        "移动此录制的全部运行，包括今后新增的运行。",
                    ),
                    UI_DETAIL,
                    t.muted,
                )
                .wrap(),
            );
    }
    if !matches!(editor, Editor::Project(_)) {
        let chooser = choice(
            t,
            "project-destination",
            project_name(s, s.projects.destination),
            false,
        )
        .expanded(s.projects.choosing)
        .child(super::super::icons::disclosure(!s.projects.choosing, t));
        form = form.child(activate_button(chooser, |s, _| {
            s.projects.choosing = !s.projects.choosing
        }));
        if s.projects.choosing {
            form = form.child(project_list(s, t, true));
        }
        if s.projects.catalog.names.is_empty() {
            form = form.child(
                literal(
                    lang.choose("Create a project with + first.", "请先用 + 新建项目。"),
                    UI_DETAIL,
                    t.muted,
                )
                .wrap(),
            );
        }
    }
    let cancel = button(
        t,
        "project-cancel",
        lang.choose("Cancel", "取消"),
        false,
        false,
    )
    .grow(1.);
    let submit = button(t, "project-save", lang.choose("Save", "保存"), true, false).grow(1.);
    form.child(
        row()
            .gap(ITEM_GAP)
            .child(activate_button(cancel, |s, tx| {
                s.projects.close();
                tx.blur();
            }))
            .child(activate_button(submit, save)),
    )
    .child(divider(t))
}

fn save(s: &mut State, tx: &mut Tx) {
    s.save_project_item();
    if s.projects.editor.is_none() {
        tx.blur();
    } else {
        tx.scroll_into_view("project-error");
    }
}

fn field(t: Theme, key: &'static str, prompt: &'static str, edit: &rune::TextEdit) -> El {
    text_input(edit, UI_BODY)
        .key(key)
        .label(prompt)
        .w_full()
        .min_w(0.)
        .padding(RELATED_GAP)
        .radius(CONTROL_RADIUS)
        .fill(t.field)
        .border(1., t.border)
        .color(t.ink)
        .focus_ring(1., 1., t.cyan)
        .placeholder(prompt, t.quiet)
}

pub(super) fn reset_filters(s: &State, t: Theme) -> El {
    let reset = button(
        t,
        "project-reset-filters",
        s.ui.language.choose("Show all runs", "显示全部运行"),
        false,
        false,
    );
    activate_button(reset, |s, _| clear_filters(s))
}

fn clear_filters(s: &mut State) {
    s.project_scope(Scope::All);
    s.projects.favorites = false;
    s.archive_query = rune::TextEdit::default();
    s.archive_filter = None;
}

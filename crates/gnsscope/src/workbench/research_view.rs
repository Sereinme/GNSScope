use super::*;
use crate::research::{Form, INPUT, Panel};
use rune::text_input;

pub(super) fn view(s: &State, t: Theme, active: Panel) -> El {
    let (title, add, action, can_add) = match active {
        Panel::Notes => (
            "Annotations",
            "Add annotation at cursor",
            Icon::Plus,
            s.completed_run_id().is_some() && s.display_run().is_some_and(|r| !r.epochs.is_empty()),
        ),
        Panel::Presets => (
            "Workspace presets",
            "Save new preset",
            Icon::Plus,
            s.display_run().is_some(),
        ),
    };
    let header = row()
        .center_y()
        .gap(ITEM_GAP)
        .child(label(title, TITLE, t.ink).grow(1.))
        .child(
            icon_button(t, "research-add", add, action, false, !can_add).on_press_tx(
                move |s: &mut State, tx| match active {
                    Panel::Notes => s.edit_annotation(None, tx),
                    Panel::Presets => s.edit_preset(None, tx),
                },
            ),
        )
        .child(
            icon_button(
                t,
                "research-close",
                "Close panel",
                Icon::Close,
                false,
                false,
            )
            .help_keys(["Esc"])
            .on_press(|s: &mut State| {
                s.close_research();
            }),
        );
    let mut body = panel(t)
        .key("research-panel")
        .min_w(0.)
        .gap(RELATED_GAP)
        .child(header);
    if let Some(error) = s.research.error {
        body = body.child(
            label(error, UI_BODY, t.danger)
                .key("research-status")
                .role("status")
                .wrap(),
        );
    }
    if let Some(form) = s.research.form {
        body = body.child(editor(s, t, form));
    }
    let mut list = col().gap(ITEM_GAP).min_w(0.);
    match active {
        Panel::Notes => {
            if s.annotations().is_empty() {
                list = list.child(label("No annotations for this run", UI_BODY, t.muted).wrap());
            }
            for item in s.annotations() {
                let id = item.id;
                let when = note_time(s, item.sample, item.prn);
                let jump = entry(t, format!("annotation-jump-{id}"), &item.text, Some(when))
                    .on_press(move |s: &mut State| s.jump_to_annotation(id));
                list = list.child(research_row(s, t, active, id, jump));
            }
        }
        Panel::Presets => {
            if s.research.presets.is_empty() {
                list = list.child(label("No saved workspace presets", UI_BODY, t.muted).wrap());
            }
            for saved in &s.research.presets {
                let id = saved.id;
                let apply = entry(t, format!("preset-apply-{id}"), &saved.name, None)
                    .disabled(s.display_run().is_none())
                    .help(i18n::tr("Apply workspace preset"))
                    .on_press(move |s: &mut State| s.apply_workspace_preset(id));
                list = list.child(research_row(s, t, active, id, apply));
            }
        }
    }
    scroll_pane("research-scroll", body.child(divider(t)).child(list))
}

fn note_time(s: &State, sample: usize, prn: Option<u8>) -> String {
    let time = format!(
        "{:.3} s",
        sample as f64 / s.shown_settings().sample_rate_hz.max(1) as f64
    );
    if let Some(prn) = prn {
        format!("{time} · G{prn:02}")
    } else {
        time
    }
}

fn editor(s: &State, t: Theme, form: Form) -> El {
    let title = match form {
        Form::Note { .. } => "Annotation text",
        Form::Preset(_) => "Preset name",
    };
    let input = text_input(&s.research.text, UI_BODY)
        .key(INPUT)
        .label(i18n::tr(title))
        .w_full()
        .min_w(0.)
        .padding(RELATED_GAP)
        .radius(CONTROL_RADIUS)
        .fill(t.field)
        .border(1., t.border)
        .color(t.ink)
        .placeholder(i18n::tr(title), t.quiet)
        .on_edit(|s: &mut State| &mut s.research.text);
    let mut controls = row().center_y().gap(ITEM_GAP).flex_wrap();
    let input = match form {
        Form::Preset(_) => input
            .single_line()
            .on_submit(|s: &mut State, _| s.save_research()),
        Form::Note {
            sample,
            prn,
            scoped,
            ..
        } => {
            controls = controls.child(literal(
                note_time(s, sample, prn.filter(|_| scoped)),
                MONO,
                t.muted,
            ));
            if let Some(prn) = prn {
                controls = controls.child(
                    button(t, "annotation-prn", "Attach satellite", false, false)
                        .label(format!("{} G{prn:02}", i18n::tr("Attach satellite")))
                        .checked(scoped)
                        .child(label(
                            format!("G{prn:02}"),
                            MONO,
                            if scoped { t.cyan } else { t.muted },
                        ))
                        .on_press(|s: &mut State| {
                            if let Some(Form::Note { scoped, .. }) = &mut s.research.form {
                                *scoped = !*scoped;
                            }
                        }),
                );
            }
            input.h(64.)
        }
    };
    col().gap(ITEM_GAP).child(input).child(
        controls
            .child(el().grow(1.))
            .child(
                button(t, "research-cancel", "Cancel", false, false)
                    .on_press(|s: &mut State| s.research.form = None),
            )
            .child(button(t, "research-save", "Save", true, false).on_press(State::save_research)),
    )
}

fn entry(t: Theme, key: String, text: &str, detail: Option<String>) -> El {
    col()
        .key(key)
        .role("button")
        .label(text)
        .min_w(0.)
        .grow(1.)
        .focusable(true)
        .focus_ring(1., 0., t.cyan)
        .cursor(Cursor::Pointer)
        .px(RELATED_GAP)
        .py(ITEM_GAP)
        .gap(ITEM_GAP)
        .radius(CONTROL_RADIUS)
        .hover(t.ink.alpha(0.08))
        .children(detail.map(|when| literal(when, MONO, t.muted)))
        .child(literal(text, UI_BODY, t.ink).min_w(0.).wrap())
}

fn research_row(s: &State, t: Theme, active: Panel, id: i64, entry: El) -> El {
    let prefix = if active == Panel::Notes {
        "annotation"
    } else {
        "preset"
    };
    let mut row = row().center_y().gap(ITEM_GAP).min_w(0.).child(entry);
    if s.research.confirm == Some(id) {
        return row
            .child(
                icon_button(
                    t,
                    "research-cancel-delete",
                    "Cancel deletion",
                    Icon::Close,
                    false,
                    false,
                )
                .on_press(|s: &mut State| s.research.confirm = None),
            )
            .child(
                button(t, "research-confirm-delete", "Confirm delete", false, false)
                    .on_press(move |s: &mut State| s.delete_research(id)),
            );
    }
    if active == Panel::Presets {
        row = row.child(
            icon_button(
                t,
                format!("preset-update-{id}"),
                "Update with current workspace",
                Icon::SaveLayout,
                false,
                s.display_run().is_none(),
            )
            .on_press(move |s: &mut State| s.update_workspace_preset(id)),
        );
    }
    row.child(
        icon_button(
            t,
            format!("{prefix}-edit-{id}"),
            if active == Panel::Notes {
                "Edit annotation"
            } else {
                "Rename preset"
            },
            Icon::Edit,
            false,
            false,
        )
        .on_press_tx(move |s: &mut State, tx| match active {
            Panel::Notes => s.edit_annotation(Some(id), tx),
            Panel::Presets => s.edit_preset(Some(id), tx),
        }),
    )
    .child(
        icon_button(
            t,
            format!("{prefix}-delete-{id}"),
            if active == Panel::Notes {
                "Delete annotation"
            } else {
                "Delete preset"
            },
            Icon::Trash,
            false,
            false,
        )
        .on_press_tx(move |s: &mut State, tx| {
            s.research.form = None;
            s.research.confirm = Some(id);
            tx.focus_when_shown("research-cancel-delete", tx.by_keys());
        }),
    )
}

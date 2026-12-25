use super::*;
use crate::actions::{EventPicker, EventSatellite, EventView};
use crate::loss::{History, Incident};
use crate::preferences::Language;
use crate::receiver::Run;
use crate::telemetry::{event_kind, event_prn};
use rune::{Align, HasPopup, Side, Tx};
use std::collections::{BTreeMap, BTreeSet};

const VIEWPORT: &str = "event-rows";
const WINDOW: usize = 120;
const TYPE_FILTER: &str = "event-type-filter";
const SATELLITE_FILTER: &str = "event-satellite-filter";
const PICKER: &str = "event-filter-options";
const PICKER_WIDTH: f32 = 296.;
const FILTER_ROW_HEIGHT: f32 = 26.;

struct Entry<'a> {
    id: usize,
    ordinal: usize,
    kind: &'a str,
    text: &'a str,
    incident: Option<Incident>,
}

impl Entry<'_> {
    fn category(&self) -> &str {
        self.incident.map(Incident::key).unwrap_or(self.kind)
    }
}

struct Group<'a> {
    epoch: usize,
    prn: Option<u8>,
    entries: Vec<Entry<'a>>,
}

impl Group<'_> {
    fn id(&self) -> usize {
        self.entries[0].id
    }

    fn priority(&self) -> u8 {
        self.entries
            .iter()
            .map(|entry| match entry.kind {
                "FIX" if entry.text.split_whitespace().nth(1) != Some("lost") => 3,
                // Short viewports may show fewer rows than satellites. Keep
                // the diagnosis button reachable ahead of reacquisition notices.
                "LOSS" => 2,
                "FIX" | "NOFIX" | "RECOVERY" | "REACQ" => 1,
                _ => 0,
            })
            .max()
            .unwrap_or(0)
    }

    fn categories(&self) -> Vec<(&str, usize)> {
        let mut counts = Vec::<(&str, usize)>::new();
        for entry in &self.entries {
            if let Some((_, count)) = counts
                .iter_mut()
                .find(|(kind, _)| *kind == entry.category())
            {
                *count += 1;
            } else {
                counts.push((entry.category(), 1));
            }
        }
        counts
    }
}

#[derive(Default)]
struct Rows<'a> {
    groups: Vec<Group<'a>>,
    kinds: BTreeSet<&'a str>,
    prns: BTreeSet<Option<u8>>,
    matched: usize,
    incidents: [usize; Incident::FILTERS.len()],
}

impl<'a> Rows<'a> {
    fn new(run: &'a Run, view: &EventView) -> Self {
        let mut rows = Self::default();
        let mut offset = 0;
        let raw_total: usize = run
            .epochs
            .iter()
            .map(|epoch| epoch.telemetry.events.len())
            .sum();
        let mut history = History::default();
        let satellite_view = EventView {
            satellite: view.satellite,
            ..EventView::default()
        };
        for (epoch, snapshot) in run.epochs.iter().enumerate() {
            let frame = history.advance(epoch, &snapshot.telemetry);
            let mut by_prn = BTreeMap::new();
            let mut add = |entry: Entry<'a>, prn| {
                if let Some(index) = Incident::FILTERS
                    .iter()
                    .position(|&class| Some(class) == entry.incident)
                    && satellite_view.matches(entry.kind, prn)
                {
                    rows.incidents[index] += 1;
                }
                let kind = if view.kind.as_deref() == Some(entry.category()) {
                    entry.category()
                } else {
                    entry.kind
                };
                if !view.matches(kind, prn) || (view.raw && entry.ordinal == 0) {
                    return;
                }
                rows.matched += 1;
                let slot = if view.raw {
                    rows.groups.len()
                } else {
                    *by_prn.entry(prn).or_insert(rows.groups.len())
                };
                if slot == rows.groups.len() {
                    rows.groups.push(Group {
                        epoch,
                        prn,
                        entries: vec![entry],
                    });
                } else {
                    rows.groups[slot].entries.push(entry);
                }
            };
            for (index, message) in snapshot.telemetry.events.iter().enumerate() {
                let kind = event_kind(message);
                let prn = event_prn(message);
                add(
                    Entry {
                        id: offset + index,
                        ordinal: index + 1,
                        kind,
                        text: message,
                        incident: frame.class(index),
                    },
                    prn,
                );
            }
            for prn in frame.snapshot_recoveries() {
                add(
                    Entry {
                        id: raw_total + epoch * 32 + usize::from(prn - 1),
                        ordinal: 0,
                        kind: Incident::Restored.key(),
                        text: "",
                        incident: Some(Incident::Restored),
                    },
                    Some(prn),
                );
            }
            for message in &snapshot.telemetry.events {
                rows.kinds.insert(event_kind(message));
                rows.prns.insert(event_prn(message));
            }
            offset += snapshot.telemetry.events.len();
        }
        rows
    }
}

fn prn_text(prn: u8) -> String {
    format!("G{prn:02}")
}

fn kind_text<'a>(kind: &'a str, lang: Language) -> std::borrow::Cow<'a, str> {
    if let Some(class) = Incident::from_key(kind) {
        i18n::translated(lang, class.short()).into()
    } else if kind.is_empty() {
        lang.choose("Unknown", "未知").into()
    } else {
        kind.into()
    }
}

fn satellite_text(satellite: EventSatellite, lang: Language) -> String {
    match satellite {
        EventSatellite::All => lang.choose("All satellites", "全部卫星").into(),
        EventSatellite::Receiver => lang.choose("Receiver", "接收机").into(),
        EventSatellite::Prn(prn) => prn_text(prn),
    }
}

fn picker_key(picker: EventPicker) -> &'static str {
    match picker {
        EventPicker::Kind => TYPE_FILTER,
        EventPicker::Satellite => SATELLITE_FILTER,
    }
}

fn filter_changed(s: &mut State) {
    s.transport.events.expanded = None;
    s.transport.event_reveal = s.transport.event_reveal.wrapping_add(1);
}

fn close_picker(s: &mut State, tx: &mut Tx) {
    if let Some(picker) = s.transport.events.picker.take() {
        tx.return_focus(picker_key(picker), tx.by_keys() || tx.focus_visible());
    }
}

fn control(t: Theme, key: impl Into<String>, title: &str, active: bool) -> El {
    navigation(row(), t, active)
        .key(key.into())
        .label(title)
        .center_y()
        .h(FILTER_ROW_HEIGHT)
        .px(RELATED_GAP)
        .gap(ITEM_GAP)
}

fn choice(t: Theme, key: impl Into<String>, title: &str, active: bool) -> El {
    control(t, key, title, active).child(literal(title, BODY, t.ink))
}

fn filter_bar(t: Theme, view: &EventView, lang: Language) -> El {
    let chooser = |picker, title: &str, active| {
        let key = picker_key(picker);
        let label = match picker {
            EventPicker::Kind => lang.choose("Filter by event type", "按事件类型筛选"),
            EventPicker::Satellite => lang.choose("Filter by satellite", "按卫星筛选"),
        };
        let open = view.picker.is_some_and(|open| picker_key(open) == key);
        let trigger = controls::choice_trigger(t, active || open)
            .key(key)
            .child(literal(title, BODY, t.ink))
            .label(label)
            .a11y_value(title)
            .has_popup(HasPopup::Menu)
            .controls(PICKER)
            .expanded(open)
            .child(controls::picker_arrow(t, open, active));
        let button = activate_button(trigger, move |s, tx| {
            s.transport.events.picker = Some(picker);
            tx.focus(format!("{key}-all"), tx.by_keys());
        });
        row().key(controls::menu_anchor(key)).child(button)
    };
    let raw = lang.choose("Original order", "原始顺序");
    let kind = view.kind.as_deref().map_or_else(
        || lang.choose("All types", "全部类型").into(),
        |kind| kind_text(kind, lang),
    );
    row()
        .key("event-filters")
        .gap(ITEM_GAP)
        .flex_wrap()
        .child(chooser(EventPicker::Kind, &kind, view.kind.is_some()))
        .child(chooser(
            EventPicker::Satellite,
            &satellite_text(view.satellite, lang),
            view.satellite != EventSatellite::All,
        ))
        .child(activate_button(
            controls::choice_trigger(t, view.raw)
                .checked(view.raw)
                .key("event-raw-order")
                .label(raw)
                .child(literal(raw, BODY, if view.raw { t.cyan } else { t.ink })),
            |s, _| {
                s.transport.events.raw = !s.transport.events.raw;
                filter_changed(s);
            },
        ))
}

fn filter_menu(t: Theme, view: &EventView, rows: &Rows<'_>, lang: Language) -> Option<El> {
    let picker = view.picker?;
    let key = picker_key(picker);
    let mut options = Vec::new();
    let mut semantic = Vec::new();
    match picker {
        EventPicker::Kind => {
            let choices = std::iter::once(None).chain(rows.kinds.iter().copied().map(Some));
            for kind in choices {
                let suffix = kind.map_or_else(
                    || "all".into(),
                    |kind| {
                        if kind.is_empty() {
                            "unknown".into()
                        } else {
                            kind.to_ascii_lowercase()
                        }
                    },
                );
                let title = kind.map_or_else(
                    || lang.choose("All types", "全部类型").into(),
                    |kind| kind_text(kind, lang),
                );
                let selected = view.kind.as_deref() == kind;
                let kind = kind.map(str::to_owned);
                options.push(
                    choice(t, format!("{key}-{suffix}"), &title, selected)
                        .role("menuitemradio")
                        .checked(selected)
                        .help(if kind.as_deref() == Some("LOSS") {
                            lang.choose("All original LOSS events", "全部原始 LOSS 事件")
                        } else {
                            &title
                        })
                        .on_press_tx(move |s: &mut State, tx| {
                            s.transport.events.kind.clone_from(&kind);
                            filter_changed(s);
                            close_picker(s, tx);
                        }),
                );
            }
            for (class, count) in Incident::FILTERS.into_iter().zip(rows.incidents) {
                let kind = class.key();
                let selected = view.kind.as_deref() == Some(kind);
                let title = format!("{} · {count}", i18n::translated(lang, class.label()));
                semantic.push(
                    choice(t, format!("{key}-{kind}"), &title, selected)
                        .role("menuitemradio")
                        .checked(selected)
                        .help(&title)
                        .on_press_tx(move |s: &mut State, tx| {
                            s.transport.events.kind = Some(kind.into());
                            if class == Incident::Restored {
                                s.transport.events.raw = false;
                            }
                            filter_changed(s);
                            close_picker(s, tx);
                        }),
                );
            }
        }
        EventPicker::Satellite => {
            let choices = std::iter::once(EventSatellite::All).chain(
                rows.prns
                    .iter()
                    .map(|prn| prn.map_or(EventSatellite::Receiver, EventSatellite::Prn)),
            );
            for satellite in choices {
                let suffix = match satellite {
                    EventSatellite::All => "all".into(),
                    EventSatellite::Receiver => "receiver".into(),
                    EventSatellite::Prn(prn) => prn_text(prn).to_ascii_lowercase(),
                };
                let selected = view.satellite == satellite;
                options.push(
                    choice(
                        t,
                        format!("{key}-{suffix}"),
                        &satellite_text(satellite, lang),
                        selected,
                    )
                    .role("menuitemradio")
                    .checked(selected)
                    .on_press_tx(move |s: &mut State, tx| {
                        s.transport.events.satellite = satellite;
                        filter_changed(s);
                        close_picker(s, tx);
                    }),
                );
            }
        }
    }
    let columns = match picker {
        EventPicker::Kind => 3,
        EventPicker::Satellite => 4,
    };
    let tile_width = (PICKER_WIDTH - 2. * RELATED_GAP + ITEM_GAP) / columns as f32 - ITEM_GAP;
    let visible_rows = (1 + (options.len() - 1).div_ceil(columns) + semantic.len()).min(8);
    let height = visible_rows as f32 * (FILTER_ROW_HEIGHT + ITEM_GAP) - ITEM_GAP;
    let mut options = options.into_iter();
    let mut tiles = col().gap(ITEM_GAP).children(options.by_ref().take(1));
    while let Some(first) = options.next() {
        tiles = tiles.child(
            row().gap(ITEM_GAP).children(
                std::iter::once(first)
                    .chain(options.by_ref().take(columns - 1))
                    .map(|option| option.w(tile_width).px(ITEM_GAP)),
            ),
        );
    }
    tiles = tiles.children(semantic);

    // Give the anchor a preferred height and let its fitted bounds shrink the scroll viewport.
    Some(
        popup(t)
            .key(PICKER)
            .role("menu")
            .w(PICKER_WIDTH)
            .h(height + 2. * RELATED_GAP)
            .min_h(0.)
            .padding(RELATED_GAP)
            .anchored_fit(
                controls::menu_anchor(key),
                Side::Bottom,
                Align::Start,
                ITEM_GAP,
            )
            .anchored_in("event-list")
            .anchored_round()
            .raise()
            .modal_tx(true, close_picker)
            .modal_secondary_repost(false)
            .modal_wheel_outside(true)
            .child(
                col()
                    .key("event-filter-scroll")
                    .h(height)
                    .min_h(0.)
                    .shrink()
                    .scroll(ScrollSpec::default())
                    .child(tiles),
            ),
    )
}

fn event_count(count: usize, lang: Language) -> String {
    match (lang, count) {
        (Language::Chinese, _) => format!("{count} 条"),
        (_, 1) => "1 event".into(),
        _ => format!("{count} events"),
    }
}

fn event_row(group: &Group<'_>, ms: usize, s: &State, t: Theme) -> El {
    let id = group.id();
    let epoch = group.epoch;
    let prn = group.prn;
    let active = epoch == s.cursor();
    let view = &s.transport.events;
    let lang = s.ui.language;
    let expanded = view.expanded == Some(id);
    let detail_key = format!("event-details-{id}");
    let time = time_readout(ms);
    let satellite = satellite_text(
        prn.map_or(EventSatellite::Receiver, EventSatellite::Prn),
        lang,
    );
    let count = event_count(group.entries.len(), lang);
    let categories = group.categories();
    let types = categories
        .iter()
        .map(|&(kind, n)| format!("{} ×{n}", kind_text(kind, lang)))
        .collect::<Vec<_>>()
        .join(" · ");
    let heading = if view.raw {
        format!("{time} · {satellite} · {types} · {}", group.entries[0].text)
    } else {
        format!("{time} · {satellite} · {types} · {count}")
    };
    let target_prn = prn.filter(|prn| (1..=32).contains(prn));
    let diagnosis = target_prn.and_then(|prn| {
        group.entries.iter().find_map(|entry| {
            let incident = entry.incident.filter(|class| class.loss())?;
            let loss = crate::loss::Loss::at_event(epoch, prn, entry.ordinal - 1);
            Some((incident, loss))
        })
    });
    let open = move |s: &mut State, tx: &mut Tx| {
        if let Some((_, loss)) = diagnosis {
            s.investigate_loss(loss);
            tx.focus_when_shown(
                s.control_key(s.active_side(), "loss-review-event"),
                tx.by_keys(),
            );
        } else if let Some(prn) = target_prn {
            s.navigate(|s| {
                s.open_single_tracking(prn);
                s.diagnostics.review_loss(None);
                s.seek(epoch);
            });
            tx.focus_when_shown(
                s.control_key(s.active_side(), "tracking-single-compare"),
                tx.by_keys(),
            );
        } else {
            s.locate_event(epoch, prn);
        }
    };
    let mut jump = navigation(row(), t, false)
        .key(format!("event-{id}"))
        .label(format!(
            "{} · {heading}",
            if target_prn.is_some() {
                lang.choose("Open tracking diagnosis", "打开跟踪诊断")
            } else {
                lang.choose("Jump to snapshot", "跳转到快照")
            }
        ))
        .description(if active {
            lang.choose("Current snapshot", "当前快照")
        } else {
            ""
        })
        .center_y()
        .grow(1.)
        .min_w(0.)
        .gap(RELATED_GAP)
        .px(RELATED_GAP)
        .py(4.)
        .min_h(24.)
        .child(
            literal(time, MONO, t.muted)
                .key(format!("event-time-{id}"))
                .w(76.),
        )
        .child(
            literal(satellite, BODY, t.ink)
                .key(format!("event-satellite-{id}"))
                .w(54.),
        );
    jump = crate::workbench::activate_button(jump, open);
    jump = crate::workbench::ContextMenu::event(jump, epoch, prn, format!("event-{id}"));
    if view.raw {
        let entry = &group.entries[0];
        let original = literal(
            format!("{}  {}", entry.ordinal, entry.text),
            MONO,
            ink(entry.category(), t),
        )
        .key(format!("event-original-{id}"))
        .help(&types)
        .wrap()
        .min_w(0.);
        let status = entry.incident.filter(|class| {
            class.loss()
                || matches!(
                    class,
                    Incident::Reacquiring
                        | Incident::ReacquisitionDetected
                        | Incident::ReacquisitionUnconfirmed
                        | Incident::Restored
                )
        });
        jump = jump.child(
            col()
                .grow(1.)
                .min_w(0.)
                .child(original)
                .children(status.map(|class| {
                    literal(
                        i18n::translated(lang, class.short()),
                        MONO,
                        ink(class.key(), t),
                    )
                    .wrap()
                })),
        );
    } else {
        let color = if categories.len() == 1 {
            ink(categories[0].0, t)
        } else {
            t.ink
        };
        let types = literal(&types, MONO, color)
            .key(format!("event-types-{id}"))
            .help(&types);
        if let [entry] = group.entries.as_slice()
            && entry.incident.is_none()
        {
            let detail = entry
                .text
                .strip_prefix(entry.kind)
                .unwrap_or(entry.text)
                .trim();
            jump = jump
                .child(types)
                .child(literal(detail, MONO, t.ink).truncate().min_w(0.).grow(1.));
        } else {
            jump = jump.child(types.truncate().min_w(0.).grow(1.));
        }
        jump = jump.child(literal(count, MONO, t.muted).key(format!("event-count-{id}")));
    }

    let mut header = row().center_y().child(jump);
    if let Some((incident, _)) = diagnosis {
        header = header.child(crate::workbench::activate_button(
            icon_button(
                t,
                format!("diagnose-loss-{id}"),
                if incident == Incident::ConfirmedLoss {
                    "Investigate loss of lock"
                } else {
                    "Inspect recorded LOSS"
                },
                Icon::Trace,
                false,
                false,
            ),
            open,
        ));
    }
    if !view.raw {
        let title = if expanded {
            lang.choose("Collapse original events", "收起原始事件")
        } else {
            lang.choose("Expand original events", "展开原始事件")
        };
        let first_detail = format!("event-detail-{id}");
        header = header.child(
            control(t, format!("event-expand-{id}"), title, false)
                .help(title)
                .help_delay(HELP_DELAY)
                .h(24.)
                .px(6.)
                .expanded(expanded)
                .controls(detail_key.clone())
                .child(if expanded { Icon::Up } else { Icon::Down }.draw(14., t.muted))
                .on_press_tx(move |s: &mut State, tx| {
                    let open = s.transport.events.expanded != Some(id);
                    s.transport.events.expanded = open.then_some(id);
                    if open {
                        tx.scroll_into_view_in(VIEWPORT, &first_detail);
                    }
                }),
        );
    }
    let mut card = col()
        .key(format!("event-group-{id}"))
        .fill(if active {
            selection_fill(t, true)
        } else {
            t.field
        })
        .transition(Transition::none())
        .child(header);
    if !view.raw && expanded {
        let mut details = col()
            .key(detail_key)
            .px(RELATED_GAP)
            .py(ITEM_GAP)
            .gap(ITEM_GAP);
        for entry in &group.entries {
            let original = if entry.ordinal == 0 {
                lang.choose("Saved Healthy snapshot", "已保存的确认锁定快照")
            } else {
                entry.text
            };
            details = details.child(
                row()
                    .gap(RELATED_GAP)
                    .child(
                        literal(
                            if entry.ordinal == 0 {
                                String::new()
                            } else {
                                entry.ordinal.to_string()
                            },
                            MONO,
                            t.muted,
                        )
                        .key(format!("event-ordinal-{}", entry.id))
                        .w(24.),
                    )
                    .child(
                        literal(original, MONO, t.ink)
                            .key(format!("event-detail-{}", entry.id))
                            .wrap()
                            .grow(1.)
                            .min_w(0.),
                    ),
            );
        }
        card = card.child(details);
    }
    card
}

pub(super) fn body(s: &State, t: Theme, cx: &Cx<State>, mut list: El) -> El {
    let Some(run) = s.display_run() else {
        return list;
    };
    let view = &s.transport.events;
    let lang = s.ui.language;
    let rows = Rows::new(run, view);
    if rows.kinds.is_empty() {
        return list.child(
            label(
                "No receiver events saved for this recording.",
                BODY,
                t.quiet,
            )
            .py(10.),
        );
    }
    let filters = filter_bar(t, view, lang).center_y();
    let loss_counts = (view.kind.as_deref() == Some("LOSS")).then(|| {
        row()
            .key("event-loss-stats")
            .gap(RELATED_GAP)
            .flex_wrap()
            .children(
                Incident::FILTERS
                    .into_iter()
                    .zip(rows.incidents)
                    .filter(|(class, _)| class.loss())
                    .map(|(class, count)| {
                        literal(
                            format!("{} · {count}", i18n::translated(lang, class.short())),
                            MONO,
                            ink(class.key(), t),
                        )
                    }),
            )
    });
    let rule = el().w_full().h(1.).fill(t.separator);
    let menu = filter_menu(t, view, &rows, lang);
    let total = rows.groups.len();
    if total == 0 {
        list = list.child(filters).children(loss_counts).child(rule).child(
            empty_message(t, lang.choose("No matching events", "没有符合条件的事件"))
                .key("event-no-matches")
                .py(10.),
        );
    } else {
        let cursor = s.cursor();
        let before = rows.groups.partition_point(|group| group.epoch < cursor);
        let skip = before.saturating_sub(40).min(total.saturating_sub(WINDOW));
        let end = (skip + WINDOW).min(total);
        let range = match (lang, view.raw) {
            (Language::Chinese, true) => format!("第 {}–{end} 条，共 {total} 条事件", skip + 1),
            (Language::Chinese, false) => format!(
                "第 {}–{end} 组，共 {total} 组 · {}",
                skip + 1,
                event_count(rows.matched, lang)
            ),
            (_, true) => format!("{}–{end} of {total} events", skip + 1),
            (_, false) => format!(
                "{}–{end} of {total} groups · {}",
                skip + 1,
                event_count(rows.matched, lang)
            ),
        };
        list = list
            .child(filters.child(literal(range, MONO, t.quiet).key("event-range")))
            .children(loss_counts)
            .child(rule);
        let mut content = col().gap(ITEM_GAP);
        let first = rows.groups[before.min(total - 1)].id();
        let mut important = first;
        let mut priority = 0;
        for group in &rows.groups[skip..end] {
            if group.epoch == cursor {
                let rank = group.priority();
                if rank > priority {
                    priority = rank;
                    important = group.id();
                }
            }
            content = content.child(event_row(
                group,
                run.epoch_ms(group.epoch, s.shown_settings()),
                s,
                t,
            ));
        }
        // Anchor the full row, including its taller diagnostic action.
        let first = format!("event-group-{first}");
        let important = format!("event-group-{important}");
        let (target, offset) = match (
            cx.layout_size(VIEWPORT),
            cx.layout_with(&first, |r| r[1]),
            cx.layout(&important),
        ) {
            (Some([_, height]), Some(first_top), Some([_, top, _, row_height]))
                if top + row_height - first_top > height =>
            {
                (important, (height - row_height - 1.).max(0.))
            }
            // A jump outside the previous 120-row window has no measured row
            // bounds yet. Anchor the actionable row on its first mounted frame.
            (Some([_, height]), _, None) if priority > 0 => {
                (important, (height - 28. - 1.).max(0.))
            }
            _ => (first, 0.),
        };
        let automatic = s.transport.playing
            || (s.busy() && s.follow && matches!(s.selection, Selection::Latest));
        // Remount the reveal trigger only for a new cursor or an explicit reveal.
        let reveal = if automatic {
            "event-reveal-follow".into()
        } else {
            format!("event-reveal-{cursor}-{}", s.transport.event_reveal)
        };
        list = list.child(scroll_pane(VIEWPORT, content)).child(
            el().key(reveal)
                .absolute(0., 0.)
                .size(0., 0.)
                .inert()
                .a11y_hidden()
                .on_mount(move |_: &mut State, tx| {
                    tx.scroll_key_to(target.clone(), offset);
                    tx.live_only();
                }),
        );
    }
    // Event rows must update instantly while scrubbing. Keep the anchored
    // menu outside that subtree so its entrance can run independently.
    col()
        .grow(1.)
        .min_w(0.)
        .min_h(0.)
        .transition(Transition::none())
        .child(list)
        .children(menu)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{receiver::Epoch, telemetry::Telemetry};

    #[test]
    fn saved_recovery_without_a_trk_line_is_available_in_the_grouped_log() {
        let mut run = crate::demo::run();
        run.epochs[64]
            .telemetry
            .events
            .retain(|event| event_kind(event) != "TRK");
        let mut view = EventView {
            kind: Some(Incident::Restored.key().into()),
            ..EventView::default()
        };
        let grouped = Rows::new(&run, &view);
        assert_eq!(grouped.matched, 1);
        let row = &grouped.groups[0];
        assert_eq!((row.epoch, row.prn), (64, Some(16)));
        assert_eq!(row.entries[0].ordinal, 0);
        view.raw = true;
        assert_eq!(Rows::new(&run, &view).matched, 0);
    }

    #[test]
    fn sparse_trial_failures_remain_in_the_raw_loss_filter_without_confirmed_losses() {
        use crate::telemetry::{Channel, Satellite};
        let mut run = Run::default();
        for attempt in 0..414 {
            let prn = (attempt % 23) as u8 + 1;
            for (offset, channel) in [(0, Channel::Tracking), (147, Channel::Lost)] {
                run.epochs.push(Epoch {
                    start_sample: attempt * 500 + offset,
                    samples: 1,
                    rms_dbfs: 0.,
                    spectrum_dbfs: None,
                    telemetry: Telemetry {
                        satellites: vec![Satellite {
                            prn,
                            channel,
                            cn0: None,
                            doppler: None,
                            pseudorange: None,
                            angles: None,
                        }],
                        events: (channel == Channel::Lost)
                            .then(|| format!("LOSS G{prn:02}"))
                            .into_iter()
                            .collect(),
                        ..Telemetry::default()
                    },
                });
            }
        }
        for (filter, expected) in [
            ("LOSS", 414),
            ("trial-failed", 414),
            ("confirmed-loss", 0),
            ("lock-restored", 0),
        ] {
            let rows = Rows::new(
                &run,
                &EventView {
                    kind: Some(filter.into()),
                    ..EventView::default()
                },
            );
            assert_eq!(rows.matched, expected);
            assert_eq!(rows.incidents[0..3], [414, 0, 0]);
        }
        let rows = Rows::new(
            &run,
            &EventView {
                kind: Some("LOSS".into()),
                raw: true,
                ..EventView::default()
            },
        );
        assert_eq!(rows.groups[0].entries[0].text, "LOSS G01");
        assert_eq!(rows.groups.last().unwrap().entries[0].text, "LOSS G23");
    }

    #[test]
    fn groups_use_snapshot_identity_keep_category_counts_and_filter_original_entries() {
        let settings = State::default().shown_settings();
        let snapshot = |start_sample, events: &[&str]| Epoch {
            start_sample,
            samples: 1,
            rms_dbfs: -25.,
            spectrum_dbfs: None,
            telemetry: Telemetry {
                events: events.iter().map(|event| (*event).to_owned()).collect(),
                ..Telemetry::default()
            },
        };
        let sample = 7 * settings.samples_per_ms();
        let run = Run {
            epochs: vec![
                snapshot(
                    sample,
                    &[
                        "TRK G10 weak",
                        "TRK G16 recovered",
                        "LOSS G10",
                        "TRK G10 recovered",
                        "FIX lost",
                        "FIX Kalman 6 sats",
                        "MORE +3 events",
                    ],
                ),
                snapshot(sample + 1, &["TRK G10 weak"]),
            ],
            ..Run::default()
        };
        assert_eq!(run.epoch_ms(0, settings), run.epoch_ms(1, settings));
        let mut view = EventView::default();
        let grouped = Rows::new(&run, &view);
        assert_eq!(grouped.matched, 8);
        assert_eq!(
            grouped
                .groups
                .iter()
                .map(|g| (g.epoch, g.prn, g.id()))
                .collect::<Vec<_>>(),
            [
                (0, Some(10), 0),
                (0, Some(16), 1),
                (0, None, 4),
                (1, Some(10), 7)
            ]
        );
        assert_eq!(
            grouped.groups[0].categories(),
            [("TRK", 1), ("unconfirmed-loss", 1), ("lock-unconfirmed", 1)]
        );
        assert_eq!(grouped.groups[2].categories(), [("FIX", 2), ("MORE", 1)]);
        assert_eq!(grouped.groups[2].priority(), 3);
        assert_eq!(grouped.groups[0].priority(), 2);
        let jump = Run {
            epochs: vec![snapshot(sample, &["REACQ G22", "TRK G16 weak", "LOSS G13"])],
            ..Run::default()
        };
        let rows = Rows::new(&jump, &view);
        assert!(rows.groups[2].priority() > rows.groups[0].priority());
        assert_eq!(
            grouped.groups[0]
                .entries
                .iter()
                .map(|e| e.ordinal)
                .collect::<Vec<_>>(),
            [1, 3, 4]
        );

        view.raw = true;
        let raw = Rows::new(&run, &view);
        assert_eq!(
            raw.groups.iter().map(Group::id).collect::<Vec<_>>(),
            (0..8).collect::<Vec<_>>()
        );
        view.raw = false;
        view.kind = Some("TRK".into());
        view.satellite = EventSatellite::Prn(10);
        let filtered = Rows::new(&run, &view);
        assert_eq!(filtered.matched, 3);
        assert_eq!(
            filtered.groups[0].categories(),
            [("TRK", 1), ("lock-unconfirmed", 1)]
        );
        assert!(
            filtered.groups[0]
                .entries
                .iter()
                .all(|entry| entry.kind == "TRK")
        );
        assert_eq!(filtered.groups[0].entries[1].ordinal, 4);
        assert_eq!(filtered.groups[1].id(), 7);
        view.satellite = EventSatellite::Receiver;
        assert!(Rows::new(&run, &view).groups.is_empty());
    }
}

//! Controls and plots shared by the diagnostic pages.
use super::data::{AcqSort, Basis, Metric, Reference, Timebase, fix_source};
use crate::State;
use crate::i18n;
use crate::telemetry::{event_kind, event_prn};
use crate::workbench::{
    BODY, CAPTION, CONTROL_RADIUS, GROUP_GAP as SECTION_GAP, ITEM_GAP as CONTROL_GAP, MONO,
    PANEL_INSET as INSET, PLOT_PAD, RELATED_GAP, SatelliteFocus, TITLE, Theme, dot, label, panel,
};
use rune::tok::TextStyle;
use rune::{Color, Cursor, El, Phase, col, el, row};
use std::f32::consts::TAU;

/// Everything a pressable diagnostic control can do. `Copy` so closures stay trivial.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    None,
    Toggle(u8),
    Jump(usize),
    Sort(AcqSort),
    Metric(Metric),
    Reference(Reference),
    Basis(Basis),
    Pin,
    Unpin,
}

impl Action {
    pub fn apply(self, state: &mut State) {
        match self {
            Self::None => {}
            Self::Toggle(prn) => state.set_focus_prn((state.focus_prn != Some(prn)).then_some(prn)),
            Self::Jump(epoch) => state.select(epoch),
            Self::Sort(sort) => {
                let diagnostics = &mut state.diagnostics;
                if diagnostics.acq_sort == sort {
                    diagnostics.acq_descending = !diagnostics.acq_descending;
                } else {
                    diagnostics.acq_sort = sort;
                    diagnostics.acq_descending = matches!(sort, AcqSort::Ratio | AcqSort::Time);
                }
            }
            Self::Metric(metric) => {
                if state.diagnostics.metric != metric {
                    state.diagnostics.charts.reset_tracking_axis();
                    state.diagnostics.metric = metric;
                }
            }
            Self::Reference(mode) => state.diagnostics.reference = mode,
            Self::Basis(basis) => state.diagnostics.basis = basis,
            Self::Pin => {
                if let Some(source) = state.display_run().and_then(|run| {
                    fix_source(
                        run,
                        Timebase::of(run, state.shown_settings()),
                        state.cursor(),
                    )
                }) {
                    state.diagnostics.pinned = Some(source);
                }
            }
            Self::Unpin => state.diagnostics.pinned = None,
        }
    }
}

/// Flat diagnostic section with a single shared content inset.
pub fn card(t: Theme, key: &'static str) -> El {
    panel(t).key(key).min_w(0.0)
}

pub fn heading(t: Theme, title: &str, detail: impl Into<String>) -> El {
    row()
        .center_y()
        .justify_between()
        .flex_wrap()
        .gap(RELATED_GAP)
        .child(label(title, TITLE, t.ink))
        .child(label(detail, CAPTION, t.quiet))
}

pub fn missing(t: Theme, text: impl Into<String>) -> El {
    label(text, BODY, t.quiet).wrap()
}

pub fn stat(t: Theme, name: &str, value: impl Into<String>) -> El {
    col()
        .gap(CONTROL_GAP)
        .grow(1.0)
        .min_w(0.0)
        .child(label(name, CAPTION, t.quiet))
        .child(label(value, MONO, t.ink))
}

pub fn number(value: Option<f64>, decimals: usize, unit: &str) -> String {
    value.map_or_else(|| "—".into(), |value| format!("{value:.decimals$}{unit}"))
}

pub fn signed(value: Option<f64>, decimals: usize, unit: &str) -> String {
    value.map_or_else(|| "—".into(), |value| format!("{value:+.decimals$}{unit}"))
}

pub fn event_ink(kind: &str, t: Theme) -> Color {
    crate::workbench::timeline::ink(kind, t)
}

/// Side by side when there is room, otherwise one above the other.
pub fn split(stacked: bool, left: El, right: El) -> El {
    if stacked {
        col().gap(SECTION_GAP).child(left).child(right)
    } else {
        row()
            .gap(SECTION_GAP)
            .child(left.min_w(0.0).grow(1.0))
            .child(right.min_w(0.0).grow(1.0))
    }
}

pub fn circle(x: f32, y: f32, radius: f32) -> Vec<[f32; 2]> {
    (0..=32)
        .map(|step| {
            let angle = TAU * step as f32 / 32.0;
            [x + radius * angle.cos(), y + radius * angle.sin()]
        })
        .collect()
}

pub fn diamond(x: f32, y: f32, radius: f32) -> Vec<[f32; 2]> {
    vec![
        [x - radius, y],
        [x, y - radius],
        [x + radius, y],
        [x, y + radius],
    ]
}

pub(super) const SIMULATED_DETAIL: &str =
    "Example run · Eight GPS channels, with a G16 tracking interruption from 5.2 to 6.4 seconds.";

/// Notice for values from the display fixture.
pub fn simulated_notice(state: &State, t: Theme) -> Option<El> {
    let simulated = state
        .display_run()
        .and_then(|run| run.epochs.get(state.cursor()))
        .is_some_and(|epoch| epoch.telemetry.simulated);
    simulated.then(|| {
        row()
            .key("simulated-notice")
            .role("status")
            .center_y()
            .gap(RELATED_GAP)
            .px(INSET)
            .py(CONTROL_GAP)
            .child(label("SIMULATED", CAPTION, t.amber))
            .child(label(SIMULATED_DETAIL, TextStyle::new(11.0, 500.0), t.muted).wrap())
    })
}

// ------------------------------------------------------------------ controls

pub fn segmented(t: Theme, prefix: &'static str, options: Vec<(&'static str, Action, bool)>) -> El {
    let mut bar = row().key(prefix).flex_wrap().gap(CONTROL_GAP);
    for (index, (title, action, active)) in options.into_iter().enumerate() {
        let enabled = action != Action::None;
        bar = bar.child(
            row()
                .key(format!("{prefix}-{index}"))
                .role("button")
                .label(i18n::tr(title))
                .checked(active)
                .a11y_value(if active {
                    i18n::tr("Selected")
                } else {
                    String::new()
                })
                .disabled(!enabled)
                .focusable(enabled)
                .focus_ring(1.0, 1.0, t.cyan)
                .cursor(if enabled {
                    Cursor::Pointer
                } else {
                    Cursor::Default
                })
                .px(CONTROL_GAP)
                .h(24.0)
                .radius(CONTROL_RADIUS)
                .press(t.cyan.alpha(0.18))
                .center_y()
                .fill(if active {
                    t.cyan.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                })
                .hover(t.cyan.alpha(0.09))
                .child(label(
                    title,
                    TextStyle::new(11.0, 640.0),
                    if active {
                        t.cyan
                    } else if enabled {
                        t.muted
                    } else {
                        t.quiet
                    },
                ))
                .on_press(move |state: &mut State| action.apply(state)),
        );
    }
    bar
}

/// Channel legend; pressing a PRN selects that satellite for every page.
pub fn prn_chips(
    side: crate::workspace::Side,
    selected: Option<u8>,
    t: Theme,
    prefix: &'static str,
    prns: &[u8],
    selection_ink: impl Fn(u8) -> Color,
) -> El {
    let focus = SatelliteFocus::among(selected, prns.iter().copied());
    let mut chips = row().key(prefix).flex_wrap().gap(CONTROL_GAP).center_y();
    for &prn in prns {
        let active = focus.selected(prn);
        let ink = selection_ink(prn);
        let chip = row()
            .key(format!("{prefix}-g{prn:02}"))
            .role("button")
            .label(format!("Satellite G{prn:02}"))
            .checked(active)
            .a11y_value(if active {
                i18n::tr("Selected")
            } else {
                String::new()
            })
            .focusable(true)
            .focus_ring(1.0, 1.0, ink)
            .cursor(Cursor::Pointer)
            .center_y()
            .gap(CONTROL_GAP)
            .w(48.0)
            .min_w(48.0)
            .h(22.0)
            .pr(CONTROL_GAP)
            .radius(CONTROL_RADIUS)
            .fill(if active {
                ink.alpha(0.12)
            } else {
                Color::TRANSPARENT
            })
            .hover(t.cyan.alpha(0.12))
            .press(ink.alpha(0.18))
            .child(dot(focus.ink(
                prn,
                crate::workbench::satellite_color(prn, t),
                t,
            )))
            .child(label(
                format!("G{prn:02}"),
                if active {
                    TextStyle::new(11.5, 700.0).mono().tracking(0.13)
                } else {
                    MONO
                },
                if active {
                    ink
                } else {
                    focus.text(prn, t.ink, t)
                },
            ));
        let chip = crate::workbench::activate_button(chip, move |state, _| {
            Action::Toggle(prn).apply(state)
        });
        chips = chips.child(crate::workbench::ContextMenu::satellite(chip, side, prn));
    }
    chips
}

// -------------------------------------------------------------------- table

pub struct Column {
    pub title: &'static str,
    pub width: f32,
    pub right: bool,
    pub sort: Option<AcqSort>,
}

impl Column {
    pub fn left(title: &'static str, width: f32) -> Self {
        Self {
            title,
            width,
            right: false,
            sort: None,
        }
    }

    pub fn right(title: &'static str, width: f32) -> Self {
        Self {
            right: true,
            ..Self::left(title, width)
        }
    }

    pub fn sortable(self, sort: AcqSort) -> Self {
        Self {
            sort: Some(sort),
            ..self
        }
    }
}

pub struct Cell {
    pub text: String,
    pub ink: Option<Color>,
}

pub fn cell(text: impl Into<String>) -> Cell {
    Cell {
        text: text.into(),
        ink: None,
    }
}

impl Cell {
    pub fn ink(self, ink: Color) -> Self {
        Self {
            ink: Some(ink),
            ..self
        }
    }
}

pub struct TableRow {
    pub key: String,
    pub cells: Vec<Cell>,
    pub action: Action,
    pub selected: bool,
}

pub struct Table<'a> {
    pub key: &'static str,
    pub caption: &'static str,
    pub columns: &'a [Column],
    pub rows: Vec<TableRow>,
    pub max_height: f32,
    pub empty: &'a str,
    /// Active sort column and whether it is descending.
    pub sorted: Option<(AcqSort, bool)>,
}

/// Fixed-width cell; numeric cells push their text to the right edge so digits line up.
fn cell_el(text: String, width: f32, right: bool, style: TextStyle, ink: Color) -> El {
    let content = label(text, style, ink);
    if right {
        row()
            .w(width)
            .min_w(width)
            .grow(1.0)
            .justify_between()
            .child(el())
            .child(content)
    } else {
        content.w(width).min_w(width).grow(1.0)
    }
}

pub fn table(t: Theme, spec: Table<'_>) -> El {
    let Table {
        key,
        caption,
        columns,
        rows,
        max_height,
        empty,
        sorted,
    } = spec;
    let total = columns.iter().map(|column| column.width).sum::<f32>()
        + CONTROL_GAP * columns.len().saturating_sub(1) as f32;
    let mut header = row()
        .role("row")
        .center_y()
        .gap(CONTROL_GAP)
        .py(CONTROL_GAP)
        .child(
            el().pin(Some(0.0), None, Some(0.0), Some(0.0))
                .h(1.0)
                .fill(t.border),
        );
    for (index, column) in columns.iter().enumerate() {
        let active = column.sort.is_some() && column.sort == sorted.map(|(sort, _)| sort);
        let arrow = match sorted {
            Some((_, descending)) if active => {
                if descending {
                    " ▼"
                } else {
                    " ▲"
                }
            }
            _ => "",
        };
        let mut head = cell_el(
            format!("{}{arrow}", column.title),
            column.width,
            column.right,
            CAPTION,
            if active { t.cyan } else { t.quiet },
        );
        if let Some(sort) = column.sort {
            head = head
                .key(format!("{key}-sort-{index}"))
                .role("button")
                .label(format!("Sort by {}", column.title))
                .focusable(true)
                .focus_ring(1.0, 0.0, t.cyan)
                .cursor(Cursor::Pointer)
                .on_press(move |state: &mut State| Action::Sort(sort).apply(state));
        }
        header = header.child(head);
    }
    let mut body = col()
        .key(key)
        .role("table")
        .label(caption)
        .min_w(total.max(t.content_width - 2.0 * INSET))
        .w_full()
        .child(header);
    let empty_table = rows.is_empty();
    let focus = SatelliteFocus(rows.iter().find_map(|row| match row.action {
        Action::Toggle(prn) if row.selected => Some(prn),
        _ => None,
    }));
    for spec in rows {
        let action = spec.action;
        let ink = match action {
            Action::Toggle(prn) => focus.text(prn, t.ink, t),
            _ => t.ink,
        };
        let mut line = row()
            .key(spec.key)
            .role("row")
            .center_y()
            .gap(CONTROL_GAP)
            .py(CONTROL_GAP)
            .fill(if spec.selected {
                t.amber.alpha(0.12)
            } else {
                Color::TRANSPARENT
            });
        for (value, column) in spec.cells.into_iter().zip(columns) {
            line = line.child(cell_el(
                value.text,
                column.width,
                column.right,
                MONO,
                value.ink.unwrap_or(ink),
            ));
        }
        if action != Action::None {
            line = line
                .a11y_value(if spec.selected { "Selected" } else { "" })
                .focusable(true)
                .focus_ring(1.5, 0.0, t.amber)
                .cursor(Cursor::Pointer)
                .hover(t.cyan.alpha(0.12))
                .on_press(move |state: &mut State| action.apply(state));
        }
        body = body.child(line);
    }
    if empty_table {
        body = body.child(label(empty, BODY, t.quiet).py(RELATED_GAP).wrap());
    }
    col()
        .key(format!("{key}-scroll"))
        .max_h(max_height)
        .scroll_xy()
        .child(body)
}

// ------------------------------------------------------------------- charts

/// Dragging the element moves the shared cursor across `duration_ms`.
pub fn scrubbable(element: El, duration_ms: usize) -> El {
    element
        .cursor(Cursor::Crosshair)
        .on_drag(move |state: &mut State, drag, _| {
            if drag.phase == Phase::Down {
                drag.data = state.cursor() as f32;
            }
            if drag.cancelled() {
                state.seek(drag.data as usize);
                return;
            }
            let fraction = (drag.x - PLOT_PAD) / (drag.w - 2.0 * PLOT_PAD).max(1.0);
            let ms = (fraction.clamp(0.0, 1.0) * duration_ms as f32).round() as usize;
            let index = state
                .display_run()
                .map(|run| run.index_at_ms(ms, state.shown_settings()));
            if let Some(index) = index {
                state.seek(index);
                if drag.phase == Phase::Up {
                    state.finish_seek(drag.data as usize);
                }
            }
        })
}

pub fn legend(t: Theme, items: Vec<(String, Color)>) -> El {
    let mut legend = row().gap(RELATED_GAP).flex_wrap().center_y();
    for (name, ink) in items {
        legend = legend.child(
            row()
                .gap(CONTROL_GAP)
                .center_y()
                .child(dot(ink))
                .child(label(name, MONO, t.ink)),
        );
    }
    legend
}

// ---------------------------------------------------------------- event log

/// Clickable list of events of the given categories around the cursor.
pub fn event_log(
    state: &crate::workspace::Analysis<'_>,
    t: Theme,
    key: &'static str,
    kinds: &[&str],
) -> El {
    let focus = state.focus_prn;
    let cursor = state.cursor();
    let mut entries = Vec::new();
    if let Some(run) = state.display_run() {
        let base = Timebase::of(run, state.shown_settings());
        let mut history = crate::loss::History::default();
        for (index, epoch) in run.epochs.iter().enumerate() {
            let frame = history.advance(index, &epoch.telemetry);
            for (ordinal, event) in epoch.telemetry.events.iter().enumerate() {
                let kind = event_kind(event);
                let relevant = focus.is_none_or(|prn| event_prn(event).is_none_or(|id| id == prn));
                if kinds.contains(&kind) && relevant {
                    entries.push((index, base.ms(epoch), event.as_str(), frame.class(ordinal)));
                }
            }
        }
    }
    let total = entries.len();
    let first = entries.partition_point(|entry| entry.0 < cursor);
    let start = first.saturating_sub(10);
    let rows: Vec<_> = entries
        .into_iter()
        .enumerate()
        .skip(start)
        .take(60)
        .map(|(order, (index, ms, event, incident))| {
            let kind = event_kind(event);
            let detail = event.strip_prefix(kind).unwrap_or(event).trim();
            TableRow {
                key: format!("{key}-{order}"),
                cells: vec![
                    cell(format!("{:.3} s", ms as f64 / 1_000.0)),
                    cell(kind).ink(event_ink(
                        incident.map(crate::loss::Incident::key).unwrap_or(kind),
                        t,
                    )),
                    cell(incident.map_or_else(
                        || detail.to_owned(),
                        |class| format!("{} · {detail}", i18n::tr(class.short())),
                    )),
                ],
                action: Action::Jump(index),
                selected: index == cursor,
            }
        })
        .collect();
    let columns = [
        Column::right("TIME", 72.0),
        Column::left("KIND", 54.0),
        Column::left("DETAIL", 180.0),
    ];
    let detail = match focus {
        Some(prn) => format!("{total} · G{prn:02} + GLOBAL"),
        None => format!("{total} EVENTS"),
    };
    card(t, key)
        .child(heading(t, "Events", detail))
        .child(table(
            t,
            Table {
                key: "event-table",
                caption: "Receiver events",
                columns: &columns,
                rows,
                max_height: 210.0,
                empty: "Nothing of this kind happened in the recorded epochs",
                sorted: None,
            },
        ))
}

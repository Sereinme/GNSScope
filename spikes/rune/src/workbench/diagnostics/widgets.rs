//! Controls and plots shared by the diagnostic pages.
use super::data::{AcqSort, Basis, Metric, Points, Reference, Timebase};
use crate::State;
use crate::telemetry::{event_kind, event_prn};
use crate::workbench::{
    BODY, CAPTION, MONO, PLOT_PAD, TITLE, Theme, dot, grid, label, panel, scale_x, scale_y,
    time_readout,
};
use rune::tok::TextStyle;
use rune::{Color, Cursor, El, Phase, canvas_with, col, el, row};
use std::f32::consts::TAU;

pub const AXIS_WIDTH: f32 = 46.0;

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
            Self::Toggle(prn) => state.focus_prn = (state.focus_prn != Some(prn)).then_some(prn),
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
            Self::Metric(metric) => state.diagnostics.metric = metric,
            Self::Reference(mode) => state.diagnostics.reference = mode,
            Self::Basis(basis) => state.diagnostics.basis = basis,
            Self::Pin => state.diagnostics.pinned = Some(state.cursor()),
            Self::Unpin => state.diagnostics.pinned = None,
        }
    }
}

/// Panel with the diagnostics page padding and gap.
pub fn card(t: Theme, key: &'static str) -> El {
    panel(t).key(key).padding(10.0).gap(6.0)
}

pub fn heading(t: Theme, title: &str, detail: impl Into<String>) -> El {
    row()
        .center_y()
        .justify_between()
        .flex_wrap()
        .gap(5.0)
        .child(label(title, TITLE, t.ink))
        .child(label(detail, CAPTION, t.quiet))
}

pub fn missing(t: Theme, text: impl Into<String>) -> El {
    label(text, BODY, t.quiet).padding(8.0).wrap()
}

pub fn stat(t: Theme, name: &str, value: impl Into<String>) -> El {
    col()
        .gap(3.0)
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

pub fn signal_color(prn: u8) -> Color {
    crate::workbench::observations::signal(prn)
}

pub fn event_ink(kind: &str, t: Theme) -> Color {
    crate::workbench::timeline::ink(kind, t)
}

/// Side by side when there is room, otherwise one above the other.
pub fn split(stacked: bool, left: El, right: El) -> El {
    if stacked {
        col().gap(8.0).child(left).child(right)
    } else {
        row()
            .gap(8.0)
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

/// Notice shown on every page whose values come from the display fixture.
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
            .gap(8.0)
            .px(10.0)
            .py(6.0)
            .radius(4.0)
            .border(1.0, t.amber.alpha(0.45))
            .fill(t.amber.alpha(0.08))
            .child(label("SIMULATED", CAPTION, t.amber))
            .child(
                label(
                    "Example run · Eight GPS channels, with a G16 tracking interruption from 5.2 to 6.4 seconds.",
                    TextStyle::new(11.0, 500.0),
                    t.muted,
                )
                .wrap(),
            )
    })
}

// ------------------------------------------------------------------ controls

pub fn segmented(t: Theme, prefix: &'static str, options: Vec<(&'static str, Action, bool)>) -> El {
    let mut bar = row()
        .key(prefix)
        .flex_wrap()
        .gap(4.0)
        .px(4.0)
        .py(3.0)
        .fill(t.field)
        .border(1.0, t.border)
        .radius(4.0);
    for (index, (title, action, active)) in options.into_iter().enumerate() {
        bar = bar.child(
            row()
                .key(format!("{prefix}-{index}"))
                .role("button")
                .label(title)
                .a11y_value(if active { "Selected" } else { "" })
                .focusable(true)
                .focus_ring(1.0, 1.0, t.cyan)
                .cursor(Cursor::Pointer)
                .px(9.0)
                .py(4.0)
                .radius(3.0)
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
                    if active { t.cyan } else { t.muted },
                ))
                .on_press(move |state: &mut State| action.apply(state)),
        );
    }
    bar
}

/// One chip per satellite; pressing selects that satellite for every page.
pub fn prn_chips(state: &State, t: Theme, prefix: &'static str, prns: &[u8]) -> El {
    let mut chips = row().key(prefix).flex_wrap().gap(5.0).center_y();
    for &prn in prns {
        let active = state.focus_prn == Some(prn);
        chips = chips.child(
            row()
                .key(format!("{prefix}-g{prn:02}"))
                .role("button")
                .label(format!("Satellite G{prn:02}"))
                .a11y_value(if active { "Selected" } else { "" })
                .focusable(true)
                .focus_ring(1.0, 1.0, t.amber)
                .cursor(Cursor::Pointer)
                .center_y()
                .gap(5.0)
                .px(8.0)
                .py(4.0)
                .radius(12.0)
                .border(1.0, if active { t.amber } else { t.border })
                .fill(if active { t.amber.alpha(0.12) } else { t.field })
                .hover(t.cyan.alpha(0.12))
                .child(dot(signal_color(prn)))
                .child(label(
                    format!("G{prn:02}"),
                    MONO,
                    if active { t.amber } else { t.ink },
                ))
                .on_press(move |state: &mut State| Action::Toggle(prn).apply(state)),
        );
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
        + 4.0 * columns.len().saturating_sub(1) as f32
        + 16.0;
    let mut header = row()
        .role("row")
        .center_y()
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .fill(t.field);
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
                .cursor(Cursor::Pointer)
                .on_press(move |state: &mut State| Action::Sort(sort).apply(state));
        }
        header = header.child(head);
    }
    let mut body = col()
        .key(key)
        .role("table")
        .label(caption)
        .min_w(total.max(t.content_width - 26.))
        .w_full()
        .child(header);
    let empty_table = rows.is_empty();
    for (index, spec) in rows.into_iter().enumerate() {
        let action = spec.action;
        let mut line = row()
            .key(spec.key)
            .role("row")
            .center_y()
            .gap(4.0)
            .px(8.0)
            .py(5.0)
            .fill(if spec.selected {
                t.amber.alpha(0.12)
            } else if index.is_multiple_of(2) {
                t.field
            } else {
                t.panel
            });
        for (value, column) in spec.cells.into_iter().zip(columns) {
            line = line.child(cell_el(
                value.text,
                column.width,
                column.right,
                MONO,
                value.ink.unwrap_or(t.ink),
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
        body = body.child(label(empty, BODY, t.quiet).padding(10.0).wrap());
    }
    col()
        .key(format!("{key}-scroll"))
        .max_h(max_height)
        .border(1.0, t.border)
        .radius(8.0)
        .scroll_xy()
        .child(body)
}

// ------------------------------------------------------------------- charts

pub struct Line {
    pub ink: Color,
    pub width: f32,
    pub points: Points,
}

pub struct Chart {
    pub key: &'static str,
    pub lines: Vec<Line>,
    pub range: (f32, f32),
    pub decimals: usize,
    pub height: f32,
    /// Timeline fraction of the cursor.
    pub cursor_x: Option<f32>,
    /// Epoch whose value is marked on every line.
    pub selected: Option<usize>,
    /// Event ticks along the top edge.
    pub marks: Vec<(f32, Color)>,
    pub duration_ms: usize,
}

/// Dragging the element moves the shared cursor across `duration_ms`.
pub fn scrubbable(element: El, duration_ms: usize) -> El {
    element
        .cursor(Cursor::Crosshair)
        .on_drag(move |state: &mut State, drag, _| {
            if drag.phase == Phase::Down {
                drag.data = state.cursor() as f32;
            }
            if drag.cancelled() {
                state.select(drag.data as usize);
                return;
            }
            let fraction = (drag.x - PLOT_PAD) / (drag.w - 2.0 * PLOT_PAD).max(1.0);
            let ms = (fraction.clamp(0.0, 1.0) * duration_ms as f32).round() as usize;
            let index = state
                .display_run()
                .map(|run| run.index_at_ms(ms, state.shown_settings()));
            if let Some(index) = index {
                state.select(index);
            }
        })
}

/// Time-series plot sharing the timeline axis; dragging it moves the cursor.
pub fn chart(t: Theme, spec: Chart) -> El {
    let Chart {
        key,
        lines,
        range: (low, high),
        decimals,
        height,
        cursor_x,
        selected,
        marks,
        duration_ms,
    } = spec;
    let plot = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 4, t);
        for line in &lines {
            for segment in line.points.split(Option::is_none) {
                let trace: Vec<_> = segment
                    .iter()
                    .flatten()
                    .map(|[x, y]| [scale_x(*x, width), scale_y(*y, low, high, height)])
                    .collect();
                match trace.as_slice() {
                    [] => {}
                    &[[x, y]] => shape = shape.fill(diamond(x, y, 2.6), line.ink),
                    _ => shape = shape.stroke(trace, line.width, line.ink),
                }
            }
        }
        for (x, ink) in &marks {
            let x = scale_x(*x, width);
            shape = shape.stroke(vec![[x, PLOT_PAD], [x, PLOT_PAD + 9.0]], 1.6, *ink);
        }
        if let Some(fraction) = cursor_x {
            let x = scale_x(fraction, width);
            shape = shape.stroke(vec![[x, PLOT_PAD], [x, height - PLOT_PAD]], 1.4, t.amber);
            for line in &lines {
                if let Some(Some([_, value])) = selected.and_then(|index| line.points.get(index)) {
                    shape =
                        shape.fill(circle(x, scale_y(*value, low, high, height), 3.2), line.ink);
                }
            }
        }
        shape
    })
    .key(key)
    .h(height)
    .grow(1.0)
    .min_w(0.0);
    let plot = if duration_ms > 0 {
        scrubbable(plot, duration_ms)
    } else {
        plot
    };
    let axis = [high, (high + low) * 0.5, low].into_iter().fold(
        col().size(AXIS_WIDTH, height).justify_between(),
        |column, value| column.child(label(format!("{value:.decimals$}"), MONO, t.quiet)),
    );
    col()
        .gap(4.0)
        .padding(8.0)
        .radius(8.0)
        .border(1.0, t.grid)
        .fill(t.field)
        .child(row().gap(6.0).child(axis).child(plot))
        .child(
            row().gap(6.0).child(el().w(AXIS_WIDTH)).child(
                row()
                    .grow(1.0)
                    .justify_between()
                    .px(PLOT_PAD)
                    .child(label("0", MONO, t.quiet))
                    .child(label(time_readout(duration_ms), MONO, t.quiet)),
            ),
        )
}

pub fn legend(t: Theme, items: Vec<(String, Color)>) -> El {
    let mut legend = row().gap(10.0).flex_wrap().center_y();
    for (name, ink) in items {
        legend = legend.child(
            row()
                .gap(5.0)
                .center_y()
                .child(dot(ink))
                .child(label(name, MONO, t.ink)),
        );
    }
    legend
}

// ---------------------------------------------------------------- event log

/// Clickable list of events of the given categories around the cursor.
pub fn event_log(state: &State, t: Theme, key: &'static str, kinds: &[&str]) -> El {
    let focus = state.focus_prn;
    let cursor = state.cursor();
    let mut entries = Vec::new();
    if let Some(run) = state.display_run() {
        let base = Timebase::of(run, state.shown_settings());
        for (index, epoch) in run.epochs.iter().enumerate() {
            for event in &epoch.telemetry.events {
                let kind = event_kind(event);
                let relevant = focus.is_none_or(|prn| event_prn(event).is_none_or(|id| id == prn));
                if kinds.contains(&kind) && relevant {
                    entries.push((index, base.ms(epoch), event.as_str()));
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
        .map(|(order, (index, ms, event))| {
            let kind = event_kind(event);
            let detail = event.strip_prefix(kind).unwrap_or(event).trim();
            TableRow {
                key: format!("{key}-{order}"),
                cells: vec![
                    cell(format!("{:.3} s", ms as f64 / 1_000.0)),
                    cell(kind).ink(event_ink(kind, t)),
                    cell(detail),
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

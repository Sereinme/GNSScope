//! Sortable satellite table. The Overview shows the live columns; the
//! Observations page adds run-wide statistics from the C/N₀ history.

use super::{MONO, Model, SortKey, analysis_section, dot, heading, label, number};
use super::{locked, signed, toggle_focus};
use crate::i18n;
use crate::telemetry::Satellite;
use crate::workbench::{
    ITEM_GAP as COLUMN_GAP, PANEL_INSET, activate_button, controls::row_target, empty_message,
    row_fill, satellite_color, sort_header, table_header,
};
use rune::{Color, El, col, row};

#[derive(Clone, Copy)]
struct Column {
    key: SortKey,
    title: &'static str,
    width: f32,
    right: bool,
}

const fn column(key: SortKey, title: &'static str, width: f32, right: bool) -> Column {
    Column {
        key,
        title,
        width,
        right,
    }
}

const LIVE: [Column; 7] = [
    column(SortKey::Prn, "PRN", 44.0, false),
    column(SortKey::Cn0, "C/N₀ dB-Hz", 80.0, true),
    column(SortKey::Doppler, "DOPPLER Hz", 88.0, true),
    column(SortKey::Range, "PSEUDORANGE m", 118.0, true),
    column(SortKey::Azimuth, "AZ °", 60.0, true),
    column(SortKey::Elevation, "EL °", 50.0, true),
    column(SortKey::Used, "PVT", 44.0, true),
];
const RUN: [Column; 3] = [
    column(SortKey::Mean, "MEAN", 66.0, true),
    column(SortKey::Peak, "PEAK", 66.0, true),
    column(SortKey::Seen, "SEEN %", 66.0, true),
];

struct Entry<'a> {
    prn: u8,
    confirmed: Option<&'a Satellite>,
    cn0: Option<f64>,
    mean: Option<f32>,
    peak: Option<f32>,
    seen: Option<f32>,
}

impl Entry<'_> {
    fn value(&self, key: SortKey) -> Option<f64> {
        let angles = self.confirmed.and_then(locked::angles);
        match key {
            SortKey::Prn => Some(f64::from(self.prn)),
            SortKey::Cn0 => self.cn0,
            SortKey::Doppler => self.confirmed?.doppler,
            SortKey::Range => self.confirmed?.pseudorange,
            SortKey::Azimuth => angles.map(|a| a.azimuth_deg),
            SortKey::Elevation => angles.map(|a| a.elevation_deg),
            SortKey::Used => angles.map(|a| if a.used { 1.0 } else { 0.0 }),
            SortKey::Mean => self.mean.map(f64::from),
            SortKey::Peak => self.peak.map(f64::from),
            SortKey::Seen => self.seen.map(f64::from),
        }
        .filter(|v| v.is_finite())
    }
}

fn natural_descending(key: SortKey) -> bool {
    matches!(
        key,
        SortKey::Cn0
            | SortKey::Elevation
            | SortKey::Used
            | SortKey::Mean
            | SortKey::Peak
            | SortKey::Seen
    )
}

fn cell(content: El, column: &Column) -> El {
    let cell = row()
        .w(column.width)
        .min_w(column.width)
        .grow(1.0)
        .center_y()
        .gap(COLUMN_GAP);
    if column.right {
        cell.justify_end().child(content)
    } else {
        cell.child(content)
    }
}

fn text(value: impl Into<String>, ink: Color, column: &Column) -> El {
    cell(label(value, MONO, ink).truncate(), column)
}

pub(super) fn view(pane: &crate::workspace::Analysis<'_>, m: &Model, full: bool) -> El {
    let t = m.t;
    let mut columns = LIVE.to_vec();
    if full {
        columns.extend(RUN);
    }
    let layout = crate::workbench::table::Columns::new(
        m.page - 2. * PANEL_INSET,
        columns.iter().map(|c| c.width),
    );
    for (column, &width) in columns.iter_mut().zip(&layout.widths) {
        column.width = width;
    }
    // Keep the Overview rows steady when a channel still reports C/N₀.
    // The full Observations table retains its confirmed-only scope.
    let confirmed = m.sats.iter().map(|&sat| (sat.prn, Some(sat), sat.cn0));
    let weak = m.hist.prns.iter().copied().filter_map(|prn| {
        if full {
            return None;
        }
        Some((prn, None, Some(f64::from(m.weak_cn0(prn)?))))
    });
    let mut entries: Vec<Entry> = confirmed
        .chain(weak)
        .map(|(prn, confirmed, cn0)| {
            let index = m.hist.index(prn);
            Entry {
                prn,
                confirmed,
                cn0,
                mean: index.map(|i| m.hist.mean[i]),
                peak: index.map(|i| m.hist.max[i]),
                seen: index.map(|i| m.hist.seen[i] * 100.0),
            }
        })
        .collect();
    let (sort, descending) = (m.sort, m.descending);
    entries.sort_by(|a, b| {
        let order = match (a.value(sort), b.value(sort)) {
            (Some(x), Some(y)) => {
                let order = x.total_cmp(&y);
                if descending { order.reverse() } else { order }
            }
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        order.then(a.prn.cmp(&b.prn))
    });

    let mut header = table_header(t).gap(COLUMN_GAP).px(layout.gutter);
    for column in &columns {
        let key = column.key;
        let head = sort_header(
            t,
            column.title,
            None,
            column.width,
            column.right,
            (sort == key).then_some(descending),
        )
        .key(format!("sat-sort-{}", column.title));
        header = header.child(activate_button(head, move |state, _| {
            let overview = &mut state.overview;
            if overview.sort == key {
                overview.descending = !overview.descending;
            } else {
                overview.sort = key;
                overview.descending = natural_descending(key);
            }
        }));
    }

    let mut table = col()
        .key("satellite-table")
        .role("table")
        .label("Satellite observations")
        .w_full()
        .min_w(layout.total)
        .child(header);
    let focus = crate::workbench::SatelliteFocus::among(m.focus, entries.iter().map(|e| e.prn));
    for (index, entry) in entries.iter().enumerate() {
        let prn = entry.prn;
        let ink = focus.text(prn, t.ink, t);
        let selected = focus.selected(prn);
        let angles = entry.confirmed.and_then(locked::angles);
        let mut line = row_target(row(), t, false)
            .key(format!("sat-g{prn:02}"))
            .transition(rune::Transition::none())
            .role("row")
            .label(format!("{} G{prn:02}", i18n::tr("Satellite")))
            .a11y_value(if selected {
                i18n::tr("Selected")
            } else {
                String::new()
            })
            .center_y()
            .gap(COLUMN_GAP)
            .px(layout.gutter)
            .h(22.0)
            .radius(4.)
            .fill(row_fill(t, selected, index));
        line = activate_button(line, move |state, tx| toggle_focus(state, prn, tx));
        line = super::super::ContextMenu::satellite(line, m.side, prn);
        let values: Vec<El> = columns
            .iter()
            .map(|column| match column.key {
                SortKey::Prn => cell(
                    row()
                        .center_y()
                        .gap(COLUMN_GAP)
                        .child(dot(focus.ink(prn, satellite_color(prn, t), t)))
                        .child(label(
                            format!("G{prn:02}"),
                            MONO,
                            focus.prn_text(prn, t.ink, t),
                        )),
                    column,
                ),
                SortKey::Cn0 => {
                    let mut value = number(entry.cn0, 1);
                    let weak = entry.confirmed.is_none();
                    if weak {
                        value.push('*');
                    }
                    let reading = label(value, MONO, if weak { t.amber } else { ink })
                        .key(format!("sat-cn0-g{prn:02}"));
                    cell(
                        if weak {
                            reading.help(i18n::tr("Weak tracking"))
                        } else {
                            reading
                        },
                        column,
                    )
                }
                SortKey::Doppler => text(signed(entry.value(column.key), 1), ink, column),
                SortKey::Range => text(number(entry.value(column.key), 1), ink, column),
                SortKey::Azimuth => text(number(angles.map(|a| a.azimuth_deg), 1), ink, column),
                SortKey::Elevation => text(number(angles.map(|a| a.elevation_deg), 1), ink, column),
                SortKey::Used => match angles {
                    Some(a) if a.used => text("USED", t.cyan, column),
                    Some(_) => text("EXCL", t.muted, column),
                    None => text("—", t.quiet, column),
                },
                SortKey::Mean => text(number(entry.mean.map(f64::from), 1), ink, column),
                SortKey::Peak => text(number(entry.peak.map(f64::from), 1), ink, column),
                SortKey::Seen => text(number(entry.seen.map(f64::from), 0), ink, column),
            })
            .collect();
        for value in values {
            line = line.child(value);
        }
        table = table.child(line);
    }
    if entries.is_empty() {
        table = table.child(
            empty_message(t, m.missing_lock().unwrap_or(locked::NO_LOCK_AT_CURSOR))
                .py(8.0)
                .px(layout.gutter)
                .key("satellite-lock-empty"),
        );
    }
    let tracking = m.tracked();
    let used = m
        .sats
        .iter()
        .filter(|s| locked::angles(s).is_some_and(|a| a.used))
        .count();
    let mut summary = i18n::display(format!("{tracking} tracked · {used} used"));
    if entries.len() > tracking {
        summary.push_str(&format!(" · * {}", i18n::tr("Weak tracking")));
    }
    let frame = col().min_w(0.0);
    let frame = if layout.overflows() {
        frame.scroll_xy()
    } else {
        frame
    };
    let panel = analysis_section(if full {
        "observations-panel"
    } else {
        "satellites-panel"
    });
    let heading = heading(
        t,
        super::Icon::Table,
        if full {
            "Satellite observations"
        } else {
            "Satellites"
        },
        summary,
    );
    layout.section(t, pane, "satellite-table", panel, heading, (frame, table))
}

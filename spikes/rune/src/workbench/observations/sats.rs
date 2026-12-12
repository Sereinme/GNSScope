//! Sortable satellite table. The Overview shows the live columns; the
//! Observations page adds run-wide statistics from the C/N₀ history.

use super::{
    CAPTION, MONO, Model, SortKey, dot, heading, label, number, panel as instrument_frame, signal,
    tone,
};
use super::{is_tracked, toggle_focus};
use crate::State;
use crate::telemetry::{Channel, Satellite};
use rune::{Color, Cursor, El, col, row};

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

const LIVE: [Column; 8] = [
    column(SortKey::Prn, "PRN", 54.0, false),
    column(SortKey::State, "STATE", 100.0, false),
    column(SortKey::Cn0, "C/N₀ dB-Hz", 90.0, true),
    column(SortKey::Doppler, "DOPPLER Hz", 90.0, true),
    column(SortKey::Range, "PSEUDORANGE m", 118.0, true),
    column(SortKey::Azimuth, "AZ °", 62.0, true),
    column(SortKey::Elevation, "EL °", 62.0, true),
    column(SortKey::Used, "PVT", 60.0, true),
];
const RUN: [Column; 3] = [
    column(SortKey::Mean, "MEAN", 66.0, true),
    column(SortKey::Peak, "PEAK", 66.0, true),
    column(SortKey::Seen, "SEEN %", 66.0, true),
];

struct Entry<'a> {
    sat: &'a Satellite,
    mean: Option<f32>,
    peak: Option<f32>,
    seen: Option<f32>,
}

impl Entry<'_> {
    fn value(&self, key: SortKey) -> Option<f64> {
        let angles = self.sat.angles;
        match key {
            SortKey::Prn => Some(f64::from(self.sat.prn)),
            SortKey::State => Some(match self.sat.channel {
                Channel::Healthy => 0.0,
                Channel::Tracking => 1.0,
                Channel::Suspect => 2.0,
                Channel::Reacquiring => 3.0,
                Channel::Acquiring => 4.0,
                Channel::Lost => 5.0,
                Channel::Searching => 6.0,
            }),
            SortKey::Cn0 => self.sat.cn0,
            SortKey::Doppler => self.sat.doppler,
            SortKey::Range => self.sat.pseudorange,
            SortKey::Azimuth => angles.map(|a| a.azimuth_deg),
            SortKey::Elevation => angles.map(|a| a.elevation_deg),
            SortKey::Used => angles.map(|a| if a.used { 1.0 } else { 0.0 }),
            SortKey::Mean => self.mean.map(f64::from),
            SortKey::Peak => self.peak.map(f64::from),
            SortKey::Seen => self.seen.map(f64::from),
        }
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
        .gap(6.0);
    if column.right {
        cell.justify_end().child(content)
    } else {
        cell.child(content)
    }
}

fn text(value: impl Into<String>, ink: Color, column: &Column) -> El {
    cell(label(value, MONO, ink).truncate(), column)
}

pub(super) fn view(m: &Model, full: bool) -> El {
    let t = m.t;
    let columns: Vec<&Column> = if full {
        LIVE.iter().chain(RUN.iter()).collect()
    } else {
        LIVE.iter().collect()
    };
    let total: f32 =
        columns.iter().map(|c| c.width).sum::<f32>() + 6.0 * (columns.len() - 1) as f32 + 16.0;
    let mut entries: Vec<Entry> = m
        .sats
        .iter()
        .map(|sat| {
            let index = m.hist.index(sat.prn);
            Entry {
                sat,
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
        order.then(a.sat.prn.cmp(&b.sat.prn))
    });

    let mut header = row()
        .center_y()
        .gap(6.0)
        .px(8.0)
        .h(22.0)
        .role("row")
        .fill(t.field);
    for column in &columns {
        let key = column.key;
        let active = sort == key;
        let arrow = if !active {
            ""
        } else if descending {
            " ▼"
        } else {
            " ▲"
        };
        let head = row()
            .key(format!("sat-sort-{}", column.title))
            .role("button")
            .label(format!("Sort by {}", column.title))
            .a11y_value(if active { "Sorted" } else { "" })
            .focusable(true)
            .focus_ring(1.0, 0.0, t.cyan)
            .cursor(Cursor::Pointer)
            .w(column.width)
            .min_w(column.width)
            .grow(1.0)
            .h(22.0)
            .center_y()
            .hover(t.cyan.alpha(0.10))
            .child(
                label(
                    format!("{}{arrow}", column.title),
                    CAPTION,
                    if active { t.cyan } else { t.quiet },
                )
                .truncate(),
            )
            .on_press(move |state: &mut State| {
                let overview = &mut state.overview;
                if overview.sort == key {
                    overview.descending = !overview.descending;
                } else {
                    overview.sort = key;
                    overview.descending = natural_descending(key);
                }
            });
        header = header.child(if column.right {
            head.justify_end()
        } else {
            head
        });
    }

    let mut table = col()
        .key("satellite-table")
        .role("table")
        .label("Satellite observations")
        .w_full()
        .min_w(total)
        .child(header);
    for (index, entry) in entries.iter().enumerate() {
        let sat = entry.sat;
        let prn = sat.prn;
        let live = is_tracked(sat.channel);
        let ink = if live { t.ink } else { t.quiet };
        let selected = m.focus == Some(prn);
        let angles = sat.angles;
        let mut line = row()
            .key(format!("sat-g{prn:02}"))
            .role("row")
            .a11y_value(if selected { "Selected" } else { "" })
            .focusable(true)
            .focus_ring(1.5, 0.0, t.amber)
            .cursor(Cursor::Pointer)
            .center_y()
            .gap(6.0)
            .px(8.0)
            .h(20.0)
            .fill(if selected {
                t.amber.alpha(0.12)
            } else if index % 2 == 0 {
                t.panel
            } else {
                t.field.alpha(0.55)
            })
            .hover(t.cyan.alpha(0.10))
            .on_press(move |state: &mut State| toggle_focus(state, prn));
        let values: Vec<El> = columns
            .iter()
            .map(|column| match column.key {
                SortKey::Prn => cell(
                    row()
                        .center_y()
                        .gap(6.0)
                        .child(dot(signal(prn)))
                        .child(label(
                            format!("G{prn:02}"),
                            MONO,
                            if selected { t.amber } else { t.ink },
                        )),
                    column,
                ),
                SortKey::State => cell(
                    row()
                        .center_y()
                        .gap(6.0)
                        .child(dot(tone(sat.channel, t)))
                        .child(label(sat.channel.label(), MONO, tone(sat.channel, t)).truncate()),
                    column,
                ),
                SortKey::Cn0 => text(number(sat.cn0, 1), ink, column),
                SortKey::Doppler => text(
                    sat.doppler.map_or("—".into(), |v| format!("{v:+.1}")),
                    ink,
                    column,
                ),
                SortKey::Range => text(number(sat.pseudorange, 1), ink, column),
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
            label(
                m.missing().unwrap_or("NO SATELLITE OBSERVATIONS AT CURSOR"),
                MONO,
                t.quiet,
            )
            .padding(10.0),
        );
    }
    let tracking = m.tracked();
    let used = entries
        .iter()
        .filter(|e| e.sat.angles.is_some_and(|a| a.used))
        .count();
    let frame = col().radius(4.0).border(1.0, t.border).min_w(0.0);
    let frame = if m.page < total + 24.0 {
        frame.scroll_xy()
    } else {
        frame
    };
    instrument_frame(t)
        .key(if full {
            "observations-panel"
        } else {
            "satellites-panel"
        })
        .child(heading(
            if full {
                "Satellite observations"
            } else {
                "Satellites"
            },
            format!("{} CH · {tracking} TRK · {used} USED", entries.len()),
            t,
        ))
        .child(frame.child(table))
}

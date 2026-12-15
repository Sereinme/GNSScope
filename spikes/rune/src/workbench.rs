use crate::receiver::Source;
use crate::{Dock, Selection, State, Status};

mod archive_view;
pub(crate) mod comparison;
mod config_view;
pub(crate) mod diagnostics;
mod draft;
mod icons;
use icons::{HELP_DELAY, Icon, command_key, icon_button};
mod launch;
pub(crate) mod observations;
pub(crate) mod preferences_view;
pub(crate) use launch::Launch;
mod locked;
mod shell;
use crate::{i18n, preferences::Preferences};
mod timeline;
use crate::Page;
use rune::color::hex;
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, Cx, El, Phase, ScrollSpec, Shape, Transition, canvas, canvas_with, col, el, row,
    text,
};
pub(crate) use timeline::Scrub;

const MONO: TextStyle = TextStyle::new(11.5, 540.0).mono().tracking(0.13);
const CAPTION: TextStyle = TextStyle::new(10.0, 650.0).mono().tracking(1.25);
const BODY: TextStyle = TextStyle::new(12.5, 485.0);
const TITLE: TextStyle = TextStyle::new(14.0, 650.0).tracking(-0.15);
pub(crate) const TITLEBAR_HEIGHT: f32 = 44.0;
const GUTTER: f32 = 6.0;
const PLOT_PAD: f32 = 7.0;
const SPECTRUM_FLOOR: f32 = -100.0;

#[derive(Clone, Copy)]
struct Theme {
    light: bool,
    content_width: f32,
    base: Color,
    panel: Color,
    field: Color,
    border: Color,
    grid: Color,
    ink: Color,
    muted: Color,
    quiet: Color,
    amber: Color,
    cyan: Color,
    danger: Color,
}

fn theme(ui: Preferences, system_dark: bool) -> Theme {
    let light = ui.scheme.is_light(system_dark);
    let accent = color(ui.accent.hex(light));
    if light {
        return Theme {
            light,
            content_width: 0.,
            base: color("#e6edf3"),
            panel: color("#fdfefe"),
            field: color("#f2f6fa"),
            border: color("#cbd8e3"),
            grid: color("#dce5ed"),
            ink: color("#112438"),
            muted: color("#38536a"),
            quiet: color("#526d83"),
            amber: color("#a75a0b"),
            cyan: accent,
            danger: color("#bf394e"),
        };
    }
    Theme {
        light,
        content_width: 0.,
        base: color("#0c121b"),
        panel: color("#131e2b"),
        field: color("#101925"),
        border: color("#273748"),
        grid: color("#263747"),
        ink: color("#eaf2fa"),
        muted: color("#b6c7d9"),
        quiet: color("#8da4bb"),
        amber: color("#f4bd6a"),
        cyan: accent,
        danger: color("#ff8293"),
    }
}

fn color(value: &str) -> Color {
    hex(value).expect("valid palette color")
}

#[derive(Clone, Copy)]
struct SatelliteFocus(Option<u8>);

impl SatelliteFocus {
    fn among(selected: Option<u8>, prns: impl IntoIterator<Item = u8>) -> Self {
        Self(selected.filter(|&prn| prns.into_iter().any(|visible| visible == prn)))
    }

    fn selected(self, prn: u8) -> bool {
        self.0 == Some(prn)
    }

    fn muted(self, prn: u8) -> bool {
        self.0.is_some() && !self.selected(prn)
    }

    fn ink(self, prn: u8, normal: Color, t: Theme) -> Color {
        if self.muted(prn) {
            satellite_gray(t)
        } else {
            normal
        }
    }

    fn text(self, prn: u8, normal: Color, t: Theme) -> Color {
        if self.muted(prn) {
            t.ink.mix(satellite_gray(t), 0.55)
        } else {
            normal
        }
    }
}

fn satellite_gray(t: Theme) -> Color {
    color(if t.light { "#9a9a9a" } else { "#606060" })
}

fn satellite_color(prn: u8, t: Theme) -> Color {
    let hue = (f32::from(prn) * 137.508).rem_euclid(360.0);
    let (lightness, chroma) = if t.light { (0.48, 0.14) } else { (0.78, 0.09) };
    rune::color::oklch(lightness, chroma, hue)
}

fn label(value: impl Into<String>, style: TextStyle, ink: Color) -> El {
    literal(i18n::display(value.into()), style, ink)
}
// A file can be named "Settings" or "Signal". Keep user-owned labels literal.
fn source_title(source: &Source) -> String {
    if matches!(source, Source::File { .. }) {
        source.name()
    } else {
        i18n::display(source.name())
    }
}
fn literal(value: impl Into<String>, style: TextStyle, ink: Color) -> El {
    text(value.into()).font(style).color(ink)
}
fn panel(t: Theme) -> El {
    col()
        .padding(10.0)
        .gap(6.0)
        .radius(8.0)
        .border(1.0, t.border)
        .fill(t.panel)
}
fn divider(t: Theme) -> El {
    el().w_full().h(1.0).fill(t.border)
}
fn dot(ink: Color) -> El {
    el().size(7.0, 7.0).radius(3.5).fill(ink)
}

fn button(t: Theme, key: &'static str, title: &'static str, accent: bool, disabled: bool) -> El {
    // Reserve the solid accent for commands that advance the workflow.
    let choice = matches!(
        key,
        "format-int8"
            | "format-int16"
            | "archive-all"
            | "archive-complete"
            | "archive-cancelled"
            | "archive-failed"
    );
    let tool = matches!(
        key,
        "metric" | "play-rate" | "reference-iq" | "synthetic-iq" | "demo-observations"
    );
    let primary = accent && !choice && !disabled;
    let selected = choice && accent && !disabled;
    let fill = if primary {
        t.cyan
    } else if selected {
        t.cyan.alpha(0.13)
    } else if tool || choice {
        Color::TRANSPARENT
    } else {
        t.field
    };
    let fg = if disabled {
        t.quiet.mix(t.panel, 0.28)
    } else if primary {
        if t.light { t.panel } else { t.base }
    } else if selected {
        t.cyan
    } else if tool || choice {
        t.muted
    } else {
        t.ink
    };
    let icon = match key {
        "settings-reset" => Some(Icon::Reset),
        "choose-data" => Some(Icon::Folder),
        "settings-done" => Some(Icon::Check),
        "start-analysis" | "launch-file" => Some(Icon::Play),
        "pin-baseline" => Some(Icon::Pin),
        _ => None,
    };
    let mut control = row()
        .key(key)
        .role("button")
        .label(i18n::tr(title))
        .disabled(disabled)
        .focusable(!disabled)
        .cursor(if disabled {
            Cursor::Default
        } else {
            Cursor::Pointer
        })
        .center()
        .gap(5.)
        .px(if tool || choice { 6. } else { 9. })
        .h(26.)
        .radius(6.)
        .fill(fill)
        .hover(if disabled {
            fill
        } else if primary {
            t.cyan.mix(t.ink, 0.10)
        } else {
            t.cyan.alpha(0.11)
        })
        .press(if disabled {
            fill
        } else if primary {
            t.cyan.mix(t.base, 0.14)
        } else {
            t.cyan.alpha(0.19)
        })
        .focus_ring(1.5, 1., t.cyan);
    if !primary && !choice && !tool {
        control = control.border(1., t.border);
    }
    if let Some(glyph) = icon {
        control = control.child(glyph.draw(14., fg));
    }
    let font = TextStyle::new(11.5, if primary || selected { 640. } else { 550. });
    control.child(label(title, font, fg))
}

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    i18n::render(state.ui.language, || {
        let t = theme(state.ui, cx.system_dark());
        cx.help_look(icons::help_look(t));
        let launch = state
            .launch
            .as_ref()
            .filter(|_| !cx.system_reduced_motion() && !cx.is_reduced_motion());
        let root = shell::view(state, t, cx.chrome_insets(), launch.is_some());
        let root = if let Some(chart) = diagnostics::expanded(state, t, cx.chrome_insets().height) {
            root.child(chart)
        } else {
            root
        };
        match launch {
            Some(launch) => root.child(launch.overlay(t, cx)),
            None if state.launch.is_some() => root.on_mount(|s: &mut State, _| s.launch = None),
            None => root,
        }
    })
}

fn scroll_pane(key: &'static str, content: El) -> El {
    col()
        .key(key)
        .transition(Transition::none())
        .min_h(0.0)
        .grow(1.0)
        .scroll(ScrollSpec::default())
        .child(content)
}

fn spectrum_panel(state: &State, t: Theme, compact: bool) -> El {
    let selected = state
        .display_run()
        .and_then(|run| run.epochs.get(state.cursor()));
    let values = selected.and_then(|epoch| epoch.spectrum_dbfs.clone());
    let note = match (selected, &values) {
        (None, _) => Some("Open a recording or run the built-in example"),
        (Some(_), None) => Some("No FFT available at this epoch"),
        (_, Some(_)) => None,
    };
    let height = if compact { 152.0 } else { 180.0 };
    let nyquist_mhz = state.shown_settings().sample_rate_hz as f64 / 2_000_000.0;
    let chart = canvas_with(move |[width, height], _| {
        let mut shape = grid(width, height, 8, 4, t);
        if let Some(values) = &values {
            let trace: Vec<_> = values
                .iter()
                .enumerate()
                .map(|(bin, db)| {
                    let x = scale_x(bin as f32 / values.len() as f32, width);
                    [x, scale_y(*db, SPECTRUM_FLOOR, 0.0, height)]
                })
                .collect();
            shape = profile(shape, trace, height, t.cyan);
        }
        shape
    })
    .key("spectrum")
    .w_full()
    .h(height);
    let mut plot = col().min_w(0.0).grow(1.0).child(chart);
    if let Some(note) = note {
        plot = plot.child(
            el().pin(Some(8.0), Some(height * 0.45), Some(8.0), None)
                .center()
                .child(label(note, BODY, t.muted)),
        );
    }
    let field = col()
        .padding(9.0)
        .gap(6.0)
        .radius(8.0)
        .border(1.0, t.grid)
        .fill(t.field)
        .child(
            row()
                .gap(7.0)
                .child(y_ticks(height, [0.0, -50.0, SPECTRUM_FLOOR], t))
                .child(plot),
        )
        .child(row().gap(7.0).child(el().w(28.0)).child(axis_labels(
            [-1.0, -0.5, 0.0, 0.5, 1.0].map(|factor| format!("{:.2}", factor * nyquist_mhz)),
            t,
        )));
    panel(t)
        .key("spectrum-panel")
        .child(
            row()
                .justify_between()
                .center_y()
                .gap(9.0)
                .child(
                    col()
                        .gap(4.0)
                        .child(label("Spectrum", TITLE, t.ink))
                        .child(label("Power per FFT bin (dBFS) · MHz", BODY, t.muted)),
                )
                .child(label("256-POINT FFT", CAPTION, t.cyan)),
        )
        .child(field)
}

fn time_readout(ms: usize) -> String {
    if ms < 1_000 {
        format!("{ms:02} ms")
    } else {
        format!("{:.3} s", ms as f64 / 1000.0)
    }
}

fn inspector_panel(state: &State, t: Theme) -> El {
    let run = state.display_run();
    let hit = run.and_then(|run| run.detection);
    let epoch = run.and_then(|run| run.epochs.get(state.cursor()));
    let (title, ink) = match (run, hit) {
        (_, Some(_)) => ("Detected", t.cyan),
        (Some(run), None) if run.scans == 0 => ("Scan window not reached", t.muted),
        (Some(_), None) => ("No detection", t.muted),
        _ => ("Awaiting data", t.muted),
    };
    let (doppler, code, peak) = hit.map_or_else(
        || ("—".into(), "—".into(), "—".into()),
        |hit| {
            (
                format!("{:+.0} Hz", hit.doppler_hz),
                format!("{:.1} chips", hit.code_phase),
                format!("{:.2}×", hit.peak_ratio),
            )
        },
    );
    let (rms, samples) = epoch.map_or_else(
        || ("—".into(), "—".into()),
        |epoch| {
            (
                format!("{:.1} dBFS", epoch.rms_dbfs),
                format!(
                    "{}–{}",
                    epoch.start_sample,
                    epoch.start_sample + epoch.samples - 1
                ),
            )
        },
    );
    panel(t)
        .key("inspector-panel")
        .child(label("Receiver", TITLE, t.ink))
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(dot(ink))
                .child(label(title, BODY, ink).key("detection-status")),
        )
        .child(readout_row(
            "Search",
            if state.shown_settings().prn == 0 {
                "All GPS · PCPS".into()
            } else {
                format!("G{:02} · PCPS", state.shown_settings().prn)
            },
            t,
        ))
        .child(readout_row("Doppler", doppler, t))
        .child(readout_row("Code phase", code, t))
        .child(readout_row("Peak / mean", peak, t))
        .child(divider(t))
        .child(label("AT CURSOR", CAPTION, t.amber))
        .child(readout_row("RMS", rms, t))
        .child(readout_row("Samples", samples, t))
}

fn readout_row(name: &str, value: impl Into<String>, t: Theme) -> El {
    row()
        .justify_between()
        .center_y()
        .gap(8.0)
        .child(label(name, BODY, t.muted))
        .child(label(value, MONO, t.ink))
}

fn y_ticks(height: f32, ticks: [f32; 3], t: Theme) -> El {
    ticks.into_iter().fold(
        col().size(28.0, height).justify_between(),
        |column, value| column.child(label(format!("{value:.0}"), MONO, t.quiet)),
    )
}

fn axis_labels<const N: usize>(labels: [String; N], t: Theme) -> El {
    labels.into_iter().fold(
        row().grow(1.0).justify_between().px(PLOT_PAD),
        |row, value| row.child(label(value, MONO, t.quiet)),
    )
}

fn scale_x(fraction: f32, width: f32) -> f32 {
    PLOT_PAD + fraction * (width - 2.0 * PLOT_PAD).max(1.0)
}
fn scale_y(value: f32, low: f32, high: f32, height: f32) -> f32 {
    let fraction = ((value - low) / (high - low)).clamp(0.0, 1.0);
    height - PLOT_PAD - fraction * (height - 2.0 * PLOT_PAD)
}

fn grid(width: f32, height: f32, columns: usize, rows: usize, t: Theme) -> Shape {
    let mut shape = Shape::new();
    for column in 0..=columns {
        let x = scale_x(column as f32 / columns as f32, width);
        let ink = if column == columns / 2 {
            t.border
        } else {
            t.grid
        };
        shape = shape.stroke(vec![[x, PLOT_PAD], [x, height - PLOT_PAD]], 1.0, ink);
    }
    for row in 0..=rows {
        let y = scale_y(row as f32, 0.0, rows as f32, height);
        shape = shape.stroke(vec![[PLOT_PAD, y], [width - PLOT_PAD, y]], 1.0, t.grid);
    }
    shape
}

fn profile(shape: Shape, trace: Vec<[f32; 2]>, height: f32, ink: Color) -> Shape {
    match trace.as_slice() {
        [] => shape,
        &[[x, y]] => shape.fill(
            vec![[x - 3.0, y], [x, y - 3.0], [x + 3.0, y], [x, y + 3.0]],
            ink,
        ),
        [first, .., last] => {
            let mut area = trace.clone();
            area.extend([[last[0], height - PLOT_PAD], [first[0], height - PLOT_PAD]]);
            shape.fill(area, ink.alpha(0.16)).stroke(trace, 1.45, ink)
        }
    }
}

fn timeline_range(values: &[f32]) -> (f32, f32) {
    if values.is_empty() {
        return (-120.0, 0.0);
    }
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let low = (min / 10.0).floor() * 10.0;
    let high = ((max / 10.0).ceil() * 10.0).max(low + 10.0);
    (low, high)
}

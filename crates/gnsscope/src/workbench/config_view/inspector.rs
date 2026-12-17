//! Right dock readouts for the chosen processing run and snapshot.
use super::*;
use crate::preferences::Language;
use crate::receiver::Run;
use crate::telemetry::{Channel, Telemetry, event_prn};
use crate::workbench::{
    GROUP_GAP, diagnostics::inspector as context, literal, locked, satellite_color, source_title,
};
use crate::{Page, i18n};

const MISSING: &str = "—";

pub(super) fn tabs(state: &State, run: &Run, t: Theme) -> El {
    let language = state.ui.language;
    let inspector = &state.diagnostics.inspector;
    let pinned = inspector.pinned();
    let mut tabs = row()
        .key("inspector-tabs")
        .role("tablist")
        .label(language.choose("Right dock", "右侧栏"))
        .focus_group()
        .center_y()
        .gap(ITEM_GAP)
        .grow(1.);
    for (configuration, key, name) in [
        (
            false,
            "inspector-tab",
            language.choose("Inspector", "检查器"),
        ),
        (
            true,
            "configuration-tab",
            language.choose("Configuration", "配置"),
        ),
    ] {
        let active = configuration == inspector.configuration;
        tabs = tabs.child(
            row()
                .key(key)
                .role("tab")
                .label(name)
                .a11y_value(if active {
                    language.choose("Selected", "已选中")
                } else {
                    ""
                })
                .cursor(Cursor::Pointer)
                .focusable(true)
                .focus_selected(active)
                .focus_ring(1., 0., t.cyan)
                .h(28.)
                .px(ITEM_GAP)
                .center()
                .radius(CONTROL_RADIUS)
                .fill(if active {
                    t.cyan.alpha(0.12)
                } else {
                    Color::TRANSPARENT
                })
                .hover(t.cyan.alpha(if active { 0.17 } else { 0.09 }))
                .child(literal(
                    name,
                    UI_DETAIL,
                    if active { t.ink } else { t.muted },
                ))
                .on_press(move |s: &mut State| {
                    s.diagnostics.inspector.configuration = configuration
                }),
        );
    }
    row().center_y().gap(ITEM_GAP).child(tabs).child(
        icon_button(
            t,
            "inspector-pin",
            if pinned {
                language.choose("Unpin inspector", "取消固定检查器")
            } else {
                language.choose("Pin inspector snapshot", "固定检查器快照")
            },
            Icon::Pin,
            pinned,
            !pinned && run.epochs.get(state.cursor()).is_none(),
        )
        .checked(pinned)
        .help_row(language.choose(
            "Hold this epoch and satellite in the inspector",
            "固定检查器的当前历元和卫星",
        ))
        .help_row(language.choose(
            "Acquisition and A/B readouts follow their plots",
            "捕获与 A/B 读数随各自图表更新",
        ))
        .on_press(context::Inspector::toggle_pin),
    )
}

pub(super) fn view(state: &State, run: &Run, t: Theme) -> El {
    let l = state.ui.language;
    let inspector = &state.diagnostics.inspector;
    let ctx = inspector.context(state);
    let snapshot = run.epochs.get(ctx.index);
    let title = if inspector.pinned() {
        l.choose("Pinned epoch", "已固定历元")
    } else {
        l.choose("Cursor epoch", "游标历元")
    };
    let summary = section(t, "inspector-run", l.choose("Run summary", "运行摘要"))
        .child(
            state
                .displayed_source()
                .map_or_else(
                    || literal(MISSING, TITLE, t.ink),
                    |source| {
                        let name = source_title(source);
                        literal(&name, TITLE, t.ink)
                            .truncate()
                            .help_when_truncated(name)
                    },
                )
                .key("inspector-source"),
        )
        .child(value_row(
            t,
            "inspector-run-id",
            l.choose("Run ID", "运行编号"),
            state
                .history()
                .map_or_else(|| MISSING.into(), |replay| format!("#{}", replay.entry.id)),
        ))
        .child(value_row(
            t,
            "inspector-time",
            title,
            snapshot.map_or_else(
                || MISSING.into(),
                |_| {
                    format!(
                        "{:.3} s",
                        run.epoch_ms(ctx.index, state.shown_settings()) as f64 / 1000.
                    )
                },
            ),
        ))
        .child(value_row(
            t,
            "inspector-epoch",
            l.choose("Snapshot", "快照"),
            snapshot.map_or_else(
                || MISSING.into(),
                |_| format!("{} / {}", ctx.index + 1, run.epochs.len()),
            ),
        ))
        .child(value_row(
            t,
            "inspector-locked",
            l.choose("Confirmed locks", "确认锁定星数"),
            snapshot
                .and_then(|e| locked::count(&e.telemetry.satellites))
                .map_or_else(|| MISSING.into(), |count| count.to_string()),
        ));
    let mut view = col()
        .key("inspector-panel")
        .gap(GROUP_GAP)
        .min_w(0.)
        .child(summary);
    let Some(epoch) = snapshot else {
        return view.child(
            literal(
                l.choose(
                    "No stored snapshot at the cursor.",
                    "游标处无已保存的快照。",
                ),
                UI_DETAIL,
                t.muted,
            )
            .key("inspector-empty")
            .wrap(),
        );
    };
    if matches!(state.page, Page::Acquisition) {
        view = view.child(provider_section(
            t,
            "inspector-acquisition",
            l.choose("Acquisition scan", "捕获扫描"),
            context::acquisition_rows(state),
        ));
    }
    let interval = context::chart_rows(state);
    if !interval.is_empty() {
        view = view.child(provider_section(
            t,
            "inspector-interval",
            l.choose("A/B interval", "A/B 区间"),
            interval,
        ));
    }
    let telem = &epoch.telemetry;
    view.child(satellite(state, run, ctx, telem, t))
        .child(navigation(l, ctx.prn, telem, t))
        .child(position(l, telem, t))
        .child(events(l, ctx.prn, telem, t))
}

fn satellite(state: &State, run: &Run, ctx: context::Context, telem: &Telemetry, t: Theme) -> El {
    let l = state.ui.language;
    let card = section(
        t,
        "inspector-satellite",
        l.choose("Satellite at epoch", "历元卫星"),
    );
    let Some(prn) = ctx.prn else {
        return card.child(
            literal(
                l.choose(
                    "Select a satellite to inspect its channel.",
                    "选择卫星以查看其通道。",
                ),
                UI_DETAIL,
                t.muted,
            )
            .key("inspector-no-satellite")
            .wrap(),
        );
    };
    let sat = telem.satellites.iter().find(|sat| sat.prn == prn);
    let status = sat.map_or_else(
        || MISSING.into(),
        |sat| i18n::translated(l, sat.channel.label()),
    );
    let status_ink = match sat.map(|sat| sat.channel) {
        Some(Channel::Healthy) => t.cyan,
        Some(Channel::Lost | Channel::Suspect) => t.danger,
        _ => t.muted,
    };
    let mut card = card.child(
        row()
            .center_y()
            .justify_between()
            .gap(RELATED_GAP)
            .child(
                literal(format!("G{prn:02}"), TITLE, satellite_color(prn, t)).key("inspector-prn"),
            )
            .child(literal(status, UI_DETAIL, status_ink).key("inspector-channel")),
    );
    for track in context::tracking(state, run, ctx, prn) {
        let name = track.name;
        let format = |value| number(value, track.decimals, track.unit);
        card = card.child(value_row(
            t,
            format!("inspector-{}", track.key),
            name,
            format(track.value.map(f64::from)),
        ));
        if let Some((value, age)) = track.prior {
            card = card.child(value_row(
                t,
                format!("inspector-{}-prior", track.key),
                &format!("{} · {name}", l.choose("Last valid", "上次有效")),
                format!("{} · {age} ms", format(Some(f64::from(value)))),
            ));
        }
    }
    let angles = sat
        .filter(|sat| locked::is_locked(sat))
        .and_then(locked::angles);
    let residual = sat
        .filter(|sat| locked::is_locked(sat))
        .and_then(|_| telem.residuals.iter().find(|r| r.prn == prn));
    let usage = match residual {
        Some(r) if r.excluded => l.choose("RAIM excluded", "RAIM 排除"),
        Some(r) if r.used => l.choose("Used", "使用"),
        Some(_) => l.choose("Not used", "未使用"),
        None => angles.map_or(MISSING, |a| {
            if a.used {
                l.choose("Used", "使用")
            } else {
                l.choose("Not used", "未使用")
            }
        }),
    };
    card.child(value_row(
        t,
        "inspector-azimuth",
        l.choose("Azimuth", "方位角"),
        number(angles.map(|a| a.azimuth_deg), 1, "°"),
    ))
    .child(value_row(
        t,
        "inspector-elevation",
        l.choose("Elevation", "仰角"),
        number(angles.map(|a| a.elevation_deg), 1, "°"),
    ))
    .child(value_row(
        t,
        "inspector-usage",
        l.choose("PVT use", "定位使用"),
        usage,
    ))
}

fn navigation(l: Language, prn: Option<u8>, telem: &Telemetry, t: Theme) -> El {
    let mut card = section(
        t,
        "inspector-navigation",
        l.choose("Navigation message", "导航电文"),
    );
    if let Some(prn) = prn {
        let nav = locked::satellites(&telem.satellites)
            .any(|sat| sat.prn == prn)
            .then(|| telem.nav.iter().find(|nav| nav.prn == prn))
            .flatten();
        let status = match nav {
            Some(nav) if nav.ephemeris.is_some() => l.choose("Ephemeris decoded", "星历已解码"),
            Some(nav) if nav.subframes > 0 => l.choose("Decoding subframes", "正在解码子帧"),
            Some(nav) if nav.bit_sync.is_some() => l.choose("Bit synchronised", "已位同步"),
            Some(_) => l.choose("Awaiting bit sync", "等待位同步"),
            None => MISSING,
        };
        card = card.child(value_row(
            t,
            "inspector-nav-state",
            l.choose("Decoding", "解码状态"),
            status,
        ));
        if let Some(nav) = nav {
            card = card
                .child(value_row(
                    t,
                    "inspector-nav-subframes",
                    l.choose("Subframes", "子帧数"),
                    nav.subframes.to_string(),
                ))
                .child(value_row(
                    t,
                    "inspector-nav-tow",
                    "TOW",
                    number(nav.tow_sow, 0, "s"),
                ))
                .child(value_row(
                    t,
                    "inspector-nav-age",
                    l.choose("Message age", "电文时龄"),
                    millis(nav.age_ms),
                ));
        }
    }
    let ephemerides = telem
        .nav_global
        .as_ref()
        .map_or_else(|| MISSING.into(), |nav| nav.ephemerides.to_string());
    card.child(value_row(
        t,
        "inspector-nav-available",
        l.choose("Available ephemerides", "可用星历数"),
        ephemerides,
    ))
}

fn position(l: Language, telem: &Telemetry, t: Theme) -> El {
    let fix = telem.position.as_ref();
    let kind = fix.map_or_else(
        || l.choose("No fix", "未定位").into(),
        |fix| i18n::translated(l, &fix.kind),
    );
    let mut card = section(
        t,
        "inspector-position",
        l.choose("PVT solution", "PVT 解算"),
    )
    .child(value_row(
        t,
        "inspector-pvt-kind",
        l.choose("Selected solution", "最终选中解"),
        kind,
    ))
    .child(value_row(
        t,
        "inspector-pvt-age",
        l.choose("Solution age", "解算时龄"),
        millis(fix.and_then(|fix| fix.age_ms.or(telem.pvt_age_ms))),
    ));
    if let Some(fix) = fix {
        card = card
            .child(value_row(
                t,
                "inspector-latitude",
                l.choose("Latitude", "纬度"),
                number(Some(fix.latitude_deg), 6, "°"),
            ))
            .child(value_row(
                t,
                "inspector-longitude",
                l.choose("Longitude", "经度"),
                number(Some(fix.longitude_deg), 6, "°"),
            ))
            .child(value_row(
                t,
                "inspector-altitude",
                l.choose("Ellipsoidal height", "椭球高"),
                number(Some(fix.altitude_m), 1, "m"),
            ))
            .child(value_row(
                t,
                "inspector-pvt-used",
                l.choose("Satellites used", "参与定位星数"),
                fix.used.to_string(),
            ))
            .child(value_row(
                t,
                "inspector-pdop",
                "PDOP",
                number(fix.pdop, 2, ""),
            ));
    }
    card
}

fn events(l: Language, prn: Option<u8>, telem: &Telemetry, t: Theme) -> El {
    let mut card = section(
        t,
        "inspector-events",
        l.choose("Events at epoch", "历元事件"),
    );
    let mut entries = telem
        .events
        .iter()
        .enumerate()
        .filter(|(_, event)| prn.is_none_or(|prn| event_prn(event).is_none_or(|id| id == prn)))
        .peekable();
    if entries.peek().is_none() {
        return card.child(
            literal(
                l.choose("No events for this selection.", "当前选择无事件。"),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        );
    }
    let mut grouped = false;
    while let Some((index, event)) = entries.next() {
        let mut count = 1;
        while entries.next_if(|(_, next)| *next == event).is_some() {
            count += 1;
        }
        let (kind, detail) = event.split_once(' ').unwrap_or((event, ""));
        let mut entry = row()
            .key(format!("inspector-event-{index}"))
            .gap(ITEM_GAP)
            .child(literal(kind, MONO, t.muted))
            .child(
                literal(i18n::translated(l, detail), UI_DETAIL, t.ink)
                    .grow(1.)
                    .min_w(0.)
                    .wrap(),
            );
        if count > 1 {
            grouped = true;
            entry = entry.child(
                literal(format!("×{count}"), MONO, t.muted)
                    .key(format!("inspector-event-{index}-count")),
            );
        }
        card = card.child(entry);
    }
    if grouped {
        card = card.child(
            literal(
                l.choose(
                    "See the event log for the full sequence.",
                    "完整顺序见事件日志。",
                ),
                UI_DETAIL,
                t.muted,
            )
            .key("inspector-events-log-hint")
            .wrap(),
        );
    }
    card
}

fn section(t: Theme, key: &'static str, heading: &str) -> El {
    col()
        .key(key)
        .gap(ITEM_GAP)
        .min_w(0.)
        .child(divider(t))
        .child(literal(heading, SECTION, t.muted).py(ITEM_GAP))
}

fn provider_section(t: Theme, key: &'static str, heading: &str, rows: Vec<(String, String)>) -> El {
    rows.into_iter()
        .enumerate()
        .fold(section(t, key, heading), |group, (i, (name, value))| {
            let row_key = format!("{key}-{i}");
            let readout = if key == "inspector-interval"
                && let Some((coordinate, measurement)) = value.split_once("  ·  ")
            {
                row()
                    .gap(RELATED_GAP)
                    .min_w(0.)
                    .child(
                        literal(name, UI_DETAIL, t.muted)
                            .w(0.)
                            .grow(1.)
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(
                        literal(format!("{coordinate}\n{measurement}"), MONO, t.ink)
                            .key(row_key)
                            .nowrap()
                            .align(Align::End),
                    )
            } else {
                value_row(t, row_key, &name, value)
            };
            group.child(readout)
        })
}

fn value_row(t: Theme, key: impl Into<String>, name: &str, value: impl Into<String>) -> El {
    row()
        .gap(RELATED_GAP)
        .center_y()
        .min_w(0.)
        .child(
            literal(name, UI_DETAIL, t.muted)
                .w(0.)
                .grow(1.)
                .min_w(0.)
                .wrap(),
        )
        .child(
            literal(value, MONO, t.ink)
                .key(key)
                .w(0.)
                .grow(1.1)
                .min_w(0.)
                .wrap()
                .align(Align::End),
        )
}

fn number(value: Option<f64>, decimals: usize, unit: &str) -> String {
    value.filter(|value| value.is_finite()).map_or_else(
        || MISSING.into(),
        |value| {
            if unit.is_empty() || unit == "°" {
                format!("{value:.decimals$}{unit}")
            } else {
                format!("{value:.decimals$} {unit}")
            }
        },
    )
}

fn millis(value: Option<u32>) -> String {
    value.map_or_else(|| MISSING.into(), |value| format!("{value} ms"))
}

#[cfg(test)]
mod tests;

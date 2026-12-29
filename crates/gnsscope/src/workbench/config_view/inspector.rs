//! Right dock readouts for the chosen processing run and snapshot.
use super::*;
use crate::Page;
use crate::preferences::Language;
use crate::receiver::Run;
use crate::telemetry::{Channel, Telemetry, event_prn};
use crate::workbench::{diagnostics::inspector as context, locked, satellite_color};

const MISSING: &str = "—";

pub(super) fn tabs(state: &State, run: &Run, t: Theme) -> El {
    let language = state.ui.language;
    let inspector = &state.diagnostics.inspector;
    let pinned = inspector.pinned();
    let mut tabs = segment_bar(t)
        .key("inspector-tabs")
        .role("tablist")
        .label(language.choose("Right dock", "右侧栏"));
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
        let tab = text_segment(t, "inspector-tabs", key, name, active).role("tab");
        tabs = tabs.child(activate_choice(tab, move |s, _| {
            s.diagnostics.inspector.configuration = configuration;
        }));
    }
    let disabled = !pinned && run.epochs.get(state.cursor()).is_none();
    let pin = icon_button(
        t,
        "inspector-pin",
        if pinned {
            language.choose("Unpin inspector", "取消固定检查器")
        } else {
            language.choose("Pin inspector snapshot", "固定检查器快照")
        },
        Icon::Pin,
        pinned,
        disabled,
    )
    .checked(pinned)
    .help_row(language.choose(
        "Hold this epoch and satellite in the inspector",
        "固定检查器的当前历元和卫星",
    ))
    .help_row(language.choose(
        "Acquisition and A/B readouts follow their plots",
        "捕获与 A/B 读数随各自图表更新",
    ));
    row()
        .h(32.)
        .center_y()
        .justify_between()
        .gap(ITEM_GAP)
        .child(tabs)
        .child(if disabled {
            pin
        } else {
            activate_button(pin, |s, _| context::Inspector::toggle_pin(s))
        })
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
    let mut summary = measurements().key("inspector-run").child(value_row(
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
    ));
    // The status bar follows the cursor. A pinned snapshot can be a different epoch.
    if inspector.pinned() {
        summary = summary.child(value_row(
            t,
            "inspector-epoch",
            l.choose("Snapshot", "快照"),
            snapshot.map_or_else(
                || MISSING.into(),
                |_| format!("{} / {}", ctx.index + 1, run.epochs.len()),
            ),
        ));
    }
    if inspector.pinned() || state.compact() {
        summary = summary.child(value_row(
            t,
            "inspector-locked",
            l.choose("Confirmed locks", "确认锁定星数"),
            snapshot
                .and_then(|e| locked::count(&e.telemetry.satellites))
                .map_or_else(|| MISSING.into(), |count| count.to_string()),
        ));
    }
    let mut view = col()
        .key("inspector-panel")
        .gap(if state.compact() { RELATED_GAP } else { 12. })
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
            .px(RELATED_GAP)
            .wrap(),
        );
    };
    if matches!(state.page, Page::Acquisition) {
        view = view.child(Group::Acquisition.section(state, t, None, || {
            provider_rows(t, "inspector-acquisition", context::acquisition_rows(state))
        }));
    }
    let interval = context::chart_rows(state);
    if !interval.is_empty() {
        view = view.child(Group::Interval.section(state, t, None, || {
            provider_rows(t, "inspector-interval", interval)
        }));
    }
    let telem = &epoch.telemetry;
    // A loss warning stays visible when channel measurements are folded.
    if let Some(prn) = ctx.prn {
        view = view.child(Group::Satellite.section(
            state,
            t,
            Some(channel_status(l, prn, telem, t)),
            || satellite(state, run, ctx, prn, telem, t),
        ));
    } else {
        view = view.child(
            literal(
                l.choose(
                    "Select a satellite to inspect its channel.",
                    "选择卫星以查看其通道。",
                ),
                SECONDARY,
                t.muted,
            )
            .key("inspector-no-satellite")
            .px(RELATED_GAP)
            .wrap(),
        );
    }
    let kind = telem.position.as_ref().map_or_else(
        || l.choose("No fix", "未定位").into(),
        |fix| i18n::translated(l, &fix.kind),
    );
    let solution = literal(
        &kind,
        SECONDARY,
        if telem.position.is_some() {
            t.ink
        } else {
            t.amber
        },
    )
    .key("inspector-pvt-kind")
    .min_w(0.)
    .truncate()
    .help(format!(
        "{} · {kind}",
        l.choose("Selected solution", "最终选中解")
    ));
    view = view
        .child(Group::Navigation.section(state, t, None, || navigation(l, ctx.prn, telem, t)))
        .child(Group::Position.section(state, t, Some(solution), || position(l, telem, t)));
    if let Some(entries) = events(l, ctx.prn, telem, t) {
        view = view.child(Group::Events.section(state, t, None, || entries));
    }
    view
}

fn channel_status(l: Language, prn: u8, telem: &Telemetry, t: Theme) -> El {
    let sat = telem.satellites.iter().find(|sat| sat.prn == prn);
    let status = sat.map_or_else(
        || MISSING.into(),
        |sat| {
            i18n::translated(
                l,
                if sat.channel == Channel::Suspect {
                    "Weak tracking"
                } else {
                    sat.channel.label()
                },
            )
        },
    );
    let status_ink = match sat.map(|sat| sat.channel) {
        Some(Channel::Healthy) => t.cyan,
        Some(Channel::Lost) => t.danger,
        Some(Channel::Suspect) => t.amber,
        _ => t.muted,
    };
    row()
        .center_y()
        .gap(RELATED_GAP)
        .child(literal(format!("G{prn:02}"), TITLE, satellite_color(prn, t)).key("inspector-prn"))
        .child(literal(status, SECONDARY, status_ink).key("inspector-channel"))
}

fn satellite(
    state: &State,
    run: &Run,
    ctx: context::Context,
    prn: u8,
    telem: &Telemetry,
    t: Theme,
) -> El {
    let l = state.ui.language;
    let mut card = measurements();
    let sat = telem.satellites.iter().find(|sat| sat.prn == prn);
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
    let track = sat
        .filter(|sat| locked::is_locked(sat) || locked::weak_track(&run.epochs, ctx.index, sat))
        .and_then(|_| telem.tracks.iter().find(|v| v.prn == prn));
    let sqm = track
        .filter(|_| sat.is_some_and(locked::is_locked))
        .map_or([None; 3], |track| track.sqm());
    if let Some(epoch) = run.epochs.get(ctx.index) {
        card = card.child(value_row(
            t,
            "inspector-sample",
            l.choose("Start sample", "起始样本"),
            epoch.start_sample.to_string(),
        ));
    }
    for ((key, name), value) in [
        ("delta-ratio", "Δ ratio"),
        ("delta-i", "Delta (I)"),
        ("ratio-i", "Ratio (I)"),
    ]
    .into_iter()
    .zip(sqm)
    {
        card = card.child(value_row(
            t,
            format!("inspector-{key}"),
            name,
            number(value, 5, ""),
        ));
    }
    if let Some(profile) = track.and_then(|v| v.measured()) {
        card = card.child(value_row(
            t,
            "inspector-taps",
            if telem.simulated
                || matches!(
                    state.displayed_source(),
                    Some(crate::receiver::Source::Reference)
                )
            {
                l.choose("Simulated", "模拟采样")
            } else {
                l.choose("Measured", "实测采样")
            },
            format!("{} × {:.2} chip", profile.iq.len(), profile.grid.step()),
        ));
    } else if let Some(track) = track {
        let reason = if track.profile_limited {
            l.choose("Limit reached", "已达上限")
        } else if telem.simulated {
            l.choose("Simulated E/P/L", "模拟 E/P/L")
        } else if state.shown_settings().profile_grid.off() {
            l.choose("E/P/L only", "仅 E/P/L")
        } else {
            l.choose("Missing", "缺测")
        };
        card = card.child(value_row(
            t,
            "inspector-taps",
            l.choose("Delay grid", "延迟采样"),
            reason,
        ));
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
    let mut card = measurements();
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
    let mut card = measurements().child(value_row(
        t,
        "inspector-pvt-age",
        l.choose("Solution age", "解算时龄"),
        millis(fix.and_then(|fix| fix.age_ms.or(telem.pvt_age_ms))),
    ));
    if let Some(fix) = fix {
        let time = crate::workbench::fix_time::FixTime::at(Some(telem));
        card = card
            .child(value_row(
                t,
                "inspector-gps-week",
                l.choose("GPS week", "GPS 周"),
                time.week,
            ))
            .child(value_row(
                t,
                "inspector-gps-sow",
                l.choose("GPS SOW", "GPS 周内秒"),
                time.sow,
            ))
            .child(
                row()
                    .center_y()
                    .gap(RELATED_GAP)
                    .child(literal("UTC", SECONDARY, t.muted))
                    .child(
                        literal(time.utc, UI_DETAIL.features("'tnum' 1"), t.ink)
                            .key("inspector-utc")
                            .grow(1.)
                            .align(Align::End)
                            .help(time.help),
                    ),
            )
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

fn events(l: Language, prn: Option<u8>, telem: &Telemetry, t: Theme) -> Option<El> {
    let mut card = measurements();
    let mut entries = telem
        .events
        .iter()
        .enumerate()
        .filter(|(_, event)| prn.is_none_or(|prn| event_prn(event).is_none_or(|id| id == prn)))
        .peekable();
    entries.peek()?;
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
    Some(card)
}

// Use stable indices even when a page has no scan or no A/B interval.
#[derive(Clone, Copy)]
enum Group {
    Acquisition,
    Interval,
    Satellite,
    Navigation,
    Position,
    Events,
}

impl Group {
    fn section(
        self,
        state: &State,
        t: Theme,
        status: Option<El>,
        content: impl FnOnce() -> El,
    ) -> El {
        let l = state.ui.language;
        let (key, title) = match self {
            Self::Acquisition => (
                "inspector-acquisition",
                l.choose("Acquisition scan", "捕获扫描"),
            ),
            Self::Interval => ("inspector-interval", l.choose("A/B interval", "A/B 区间")),
            Self::Satellite => ("inspector-satellite", l.choose("Satellite", "卫星")),
            Self::Navigation => (
                "inspector-navigation",
                l.choose("Navigation message", "导航电文"),
            ),
            Self::Position => ("inspector-position", l.choose("PVT solution", "PVT 解算")),
            Self::Events => ("inspector-events", l.choose("Events at epoch", "历元事件")),
        };
        // Only the full overview already shows the same PVT readouts. An explicit
        // fold choice travels across pages and takes precedence over this default.
        let closed = state.panels.inspector_closed[self as usize].unwrap_or_else(|| {
            matches!(self, Self::Position)
                && state.page == Page::Overview
                && !state.diagnostics.inspector.pinned()
                && !state.compact()
                && !t.stacked()
                && !state.split()
                && !state.transport.event_log
                && !state.experiments_open
                && state.research.panel.is_none()
        });
        let head = sidebar::heading(t, format!("{key}-toggle"), title, closed).children(status);
        col()
            .key(key)
            .gap(ROW_GAP)
            .min_w(0.)
            .child(activate_button(head, move |s, _| {
                s.panels.inspector_closed[self as usize] = Some(!closed)
            }))
            .children((!closed).then(content))
    }
}

fn measurements() -> El {
    col().gap(6.).px(RELATED_GAP).min_w(0.)
}

fn provider_rows(
    t: Theme,
    key: &'static str,
    rows: impl IntoIterator<Item = impl Into<context::Readout>>,
) -> El {
    rows.into_iter()
        .enumerate()
        .fold(measurements(), |group, (i, item)| {
            let context::Readout { name, value, prn } = item.into();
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
                let ink = prn.map_or(t.ink, |prn| satellite_color(prn, t));
                value_row(Theme { ink, ..t }, row_key, &name, value)
            };
            group.child(readout)
        })
}

fn value_row(t: Theme, key: impl Into<String>, name: &str, value: impl Into<String>) -> El {
    row()
        .gap(RELATED_GAP)
        .center_y()
        .min_w(0.)
        .child(literal(name, SECONDARY, t.muted).grow(1.).min_w(56.).wrap())
        .child(
            crate::workbench::reading(t, value.into(), t.ink)
                .key(key)
                .max_w(150.)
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

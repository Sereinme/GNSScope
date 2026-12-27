//! A satellite, rather than each of its tracks, owns the range and PVT decision.
use super::sidebar::ROW_GAP;
use super::*;
use crate::{
    components::{Epoch, Qualification, Satellite, Snapshot, Track},
    l2c::Number,
    preferences::Language,
};
use gnss_core::receiver::component::State as Lock;

fn reading(t: Theme, key: &str, title: &str, text: impl Into<String>) -> El {
    row()
        .center_y()
        .gap(RELATED_GAP)
        .flex_wrap()
        .child(literal(title, UI_DETAIL, t.muted).min_w(120.))
        .child(literal(text, MONO, t.ink).key(key).wrap())
}

fn time(value: Option<(u16, Number)>) -> String {
    value.map_or_else(|| "—".into(), |(w, n)| format!("{w}   {:.9} s", n.0))
}

fn solution(s: &State, e: &Epoch, t: Theme) -> El {
    let l = s.ui.language;
    let settings = s.shown_settings();
    let scale = settings.time_scale();
    let utc = e.system.and_then(|(week, Number(sow))| {
        if settings.bds() {
            let gps = gnss_core::pvt::time::bdt_to_gps_time(week, sow)?;
            crate::telemetry::utc_stamp(gps.week, gps.sow)
        } else {
            crate::telemetry::utc_stamp(week, sow)
        }
    });
    let mut rows = col()
        .gap(ROW_GAP)
        .child(reading(
            t,
            "component-receiver",
            l.choose("Receiver time", "接收机时刻"),
            time(e.receiver),
        ))
        .child(reading(
            t,
            "component-system",
            &format!("{scale} {}", l.choose("week / SOW", "周 / 周内秒")),
            time(e.system),
        ))
        .child(reading(
            t,
            "component-utc",
            "UTC",
            utc.as_deref().unwrap_or("—"),
        ));
    if let Some(p) = &e.position {
        let [lat, lon, h] = p.lla_deg_m;
        let [x, y, z] = p.ecef;
        rows = rows
            .child(reading(
                t,
                "component-position",
                l.choose("Lat / Lon / Height", "纬度 / 经度 / 高程"),
                format!("{:.8}°   {:.8}°   {:.3} m", lat.0, lon.0, h.0),
            ))
            .child(reading(
                t,
                "component-ecef",
                "ECEF · m",
                format!("{:.3}   {:.3}   {:.3}", x.0, y.0, z.0),
            ))
            .child(reading(
                t,
                "component-velocity",
                "ENU · m/s",
                e.velocity.as_ref().map_or_else(
                    || "—".into(),
                    |v| {
                        let [a, b, c] = v.enu_mps;
                        format!("{:.3}   {:.3}   {:.3}", a.0, b.0, c.0)
                    },
                ),
            ))
            .child(reading(
                t,
                "component-quality",
                "GDOP / RMS",
                format!("{:.2}   /   {:.3} m", p.gdop.0, p.residual_rms_m.0),
            ))
            .child(reading(
                t,
                "component-clock",
                l.choose("Clock bias", "接收机钟差"),
                format!("{:.6e} s", p.clock_bias_s.0),
            ));
    } else {
        let why = match e.stage() {
            0 => l.choose("No confirmed lock at this epoch.", "本历元未确认锁定。"),
            1 if s.shown_settings().bds() => l.choose(
                "Waiting for a verified D1 or D2 subframe.",
                "等待通过校验的 D1 或 D2 子帧。",
            ),
            1 => l.choose(
                "No verified CNAV-2 frame. Pilot lock alone cannot establish transmit time.",
                "尚无通过校验的 CNAV-2 帧。仅锁定导频无法确定发射时刻。",
            ),
            2 => l.choose(
                "No qualified range. Check the selected satellite’s timing and ephemeris.",
                "尚无合格伪距。请检查所选卫星的时标与星历。",
            ),
            _ if e.sats.iter().filter(|r| r.range.is_some()).count() < 4 => l.choose(
                "A fix needs qualified ranges from at least four satellites.",
                "定位至少需要四颗卫星提供合格伪距。",
            ),
            _ => l.choose("The solution failed quality checks.", "解未通过质量检查。"),
        };
        rows = rows.child(
            literal(why, UI_BODY, t.muted)
                .wrap()
                .key("component-reason"),
        );
    }
    rows
}

fn lock(l: Language, track: &Track) -> &'static str {
    match track.state {
        Lock::Miss => l.choose("Searching", "搜索中"),
        Lock::Candidate => l.choose("Candidate", "候选"),
        Lock::Confirming => l.choose("Confirming", "确认中"),
        Lock::Rejected => l.choose("Rejected", "未通过确认"),
        Lock::Locked => l.choose("Locked", "锁定"),
        Lock::Weak => l.choose("Weak", "弱信号"),
        Lock::Lost => l.choose("Lost", "失锁"),
    }
}

fn reason(l: Language, why: Qualification) -> &'static str {
    use Qualification::*;
    match why {
        NoLock => l.choose("No valid data track", "无有效数据跟踪"),
        AwaitingTime => l.choose("Awaiting time", "等待时标"),
        AwaitingOrbit => l.choose("Awaiting ephemeris", "等待星历"),
        AwaitingFrame => l.choose("Awaiting CNAV-2", "等待 CNAV-2"),
        Unhealthy => l.choose("Unhealthy", "不健康"),
        NoAccuracy => l.choose("URA unavailable", "URA 不可用"),
        MissingBias => l.choose("Missing signal bias", "缺少信号偏差"),
        InvalidOrbit => l.choose("Invalid orbit", "轨道无效"),
        TimeMismatch => l.choose("Time mismatch", "时标冲突"),
        ComponentMismatch => l.choose("Component mismatch", "分量时标冲突"),
        Stale => l.choose("Stale navigation data", "导航数据过期"),
        Available => l.choose("Qualified", "合格"),
    }
}

fn selected(s: &State, sat: &Satellite, t: Theme) -> El {
    let l = s.ui.language;
    let cfg = s.shown_settings();
    let title = cfg.satellite(sat.prn);
    let status = reason(l, sat.status);
    let used = if sat.used {
        l.choose("Used in fix", "已入解")
    } else {
        l.choose("Not used", "未入解")
    };
    let mut content = col().gap(ROW_GAP).child(
        row()
            .flex_wrap()
            .center_y()
            .gap(RELATED_GAP)
            .child(literal(title, TITLE, t.ink).key("component-satellite"))
            .child(
                literal(
                    status,
                    UI_BODY,
                    if sat.range.is_some() { t.cyan } else { t.amber },
                )
                .key("component-qualification"),
            )
            .child(literal(used, UI_BODY, t.muted).key("component-used")),
    );
    for (key, track) in [
        ("component-data", Some(&sat.data)),
        ("component-pilot", sat.pilot.as_ref()),
    ] {
        let Some(track) = track else { continue };
        let mut detail = lock(l, track).to_string();
        if let (Some(c), Some(d)) = (track.cn0, track.doppler) {
            detail.push_str(&format!("   {:.1} dB-Hz   {:+.2} Hz", c.0, d.0));
        }
        if let Some(n) = track.overlay {
            detail.push_str(&format!("   L1CO {n}"));
        }
        content = content.child(reading(t, key, &track.component, detail));
        if !track.profile.is_empty() {
            let taps = track.profile.clone();
            let grid_desc = cfg.profile_grid.detail(cfg.signal, l);
            content = content
                .child(
                    literal(
                        format!(
                            "{} · {grid_desc}",
                            l.choose("Measured correlation", "实测相关峰")
                        ),
                        UI_DETAIL,
                        t.muted,
                    )
                    .wrap(),
                )
                .child(
                    canvas_with(move |[w, h], _| {
                        let trace = taps
                            .iter()
                            .enumerate()
                            .map(|(i, &v)| {
                                [
                                    scale_x(i as f32 / (taps.len() - 1) as f32, w),
                                    scale_y(v, 0., 1., h),
                                ]
                            })
                            .collect();
                        profile(grid(w, h, 4, 2, t), trace, h, t.cyan)
                    })
                    .key(format!("{key}-profile"))
                    .w_full()
                    .h(66.),
                );
        }
    }
    let mut nav = "—".to_owned();
    if let Some(f) = &sat.nav {
        let kind = if let Some(n) = f.subframe {
            format!("SF{n}")
        } else {
            format!("CNAV-2 · TOI {}", f.toi.unwrap_or_default())
        };
        let page = f.page.map_or_else(String::new, |n| {
            format!(" · {} {n}", l.choose("page", "页"))
        });
        nav = format!(
            "{kind}{page}   {:.3} s   ·   {} {}",
            f.start_sow.0,
            l.choose("corrected", "纠错"),
            f.corrected
        );
    }
    let mut health = match sat.unhealthy {
        None => "—",
        Some(true) => l.choose("Unhealthy", "不健康"),
        Some(false) => l.choose("Healthy", "健康"),
    }
    .to_owned();
    if let Some(ura) = sat.ura_index {
        health.push_str(&format!("   URA {ura}"));
    }
    if let Some(orbit) = &sat.orbit {
        health.push_str(&format!("   {orbit}"));
    }
    content
        .child(reading(
            t,
            "component-nav",
            l.choose("Latest message", "最新电文"),
            nav,
        ))
        .child(reading(
            t,
            "component-health",
            l.choose("Broadcast health", "广播健康状态"),
            health,
        ))
        .child(reading(
            t,
            "component-range",
            l.choose("Pseudorange", "伪距"),
            sat.range.as_ref().map_or_else(
                || "—".into(),
                |r| format!("{:.3} m   ·   {}", r.metres.0, r.component),
            ),
        ))
        .child(reading(
            t,
            "component-tx",
            l.choose("Transmit time", "发射时刻"),
            time(sat.range.as_ref().map(|r| r.time)),
        ))
}

fn satellites(s: &State, e: &Epoch, t: Theme) -> El {
    let cfg = s.shown_settings();
    let l = s.ui.language;
    let Some(active) = e
        .sats
        .iter()
        .find(|r| Some(r.prn) == s.focus_prn)
        .or_else(|| e.sats.first())
    else {
        return col();
    };
    let mut choices = row()
        .key("component-picker")
        .role("radiogroup")
        .label(l.choose("Select a satellite", "选择卫星"))
        .flex_wrap()
        .gap(ITEM_GAP);
    for sat in &e.sats {
        let prn = sat.prn;
        let name = cfg.satellite(prn);
        let focus = prn == active.prn;
        let (mark, ink) = if sat.used {
            ("✓", t.cyan)
        } else if sat.range.is_some() {
            ("ρ", t.cyan)
        } else if sat.nav.is_some() {
            ("N", t.ink)
        } else if sat.locked() {
            ("L", t.ink)
        } else {
            ("·", t.quiet)
        };
        let label = format!(
            "{name} · {} · {}",
            sat.data.component,
            if sat.used {
                l.choose("Used in fix", "已入解")
            } else {
                reason(l, sat.status)
            }
        );
        let chip = choice_chip(t, focus)
            .key(format!("component-{name}"))
            .role("radio")
            .label(&label)
            .help(label)
            .help_delay(HELP_DELAY)
            .child(literal(name, MONO, if focus { t.cyan } else { t.ink }))
            .child(literal(mark, UI_DETAIL, ink));
        choices = choices.child(activate_button(chip, move |s, _| {
            s.set_focus_prn(Some(prn))
        }));
    }
    col()
        .gap(RELATED_GAP)
        .child(section_title(
            t,
            Icon::Table,
            l.choose("Satellite observations", "卫星观测量"),
        ))
        .child(
            literal(
                l.choose(
                    "L  Locked     N  Navigation     ρ  Qualified range     ✓  Used in fix",
                    "L  锁定     N  电文     ρ  合格伪距     ✓  已入解",
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
        .child(choices)
        .child(selected(s, active, t))
}

pub(super) fn view(s: &State, data: &Snapshot, t: Theme) -> El {
    let l = s.ui.language;
    let i = s.cursor();
    let Some(e) = data.epochs.get(i) else {
        return col();
    };
    let live = s.busy() && matches!(s.selection, Selection::Latest);
    let status = match e.stage() {
        0 => l.choose("No lock", "尚未锁定"),
        1 => l.choose("Tracking", "跟踪中"),
        2 => l.choose("Navigation decoded", "已解码电文"),
        3 => l.choose("Ranging", "已测距"),
        _ => l.choose("Position fix", "已定位"),
    };
    let mut bar = row()
        .center_y()
        .flex_wrap()
        .gap(RELATED_GAP)
        .child(section_title(t, Icon::Signal, data.signal.title()))
        .child(
            literal(s.shown_settings().time_scale(), UI_DETAIL, t.muted)
                .key("component-time-scale"),
        )
        .child(
            literal(
                status,
                TITLE,
                if e.position.is_some() {
                    t.cyan
                } else {
                    t.amber
                },
            )
            .key("component-status")
            .role("status"),
        )
        .child(el().grow(1.));
    if live {
        bar = bar
            .child(
                literal(
                    format!(
                        "{:.1}%",
                        100. * s.processed as f64 / s.total_samples.max(1) as f64
                    ),
                    MONO,
                    t.muted,
                )
                .key("component-progress"),
            )
            .child(timeline::follow_button(s, t))
            .child(activate_button(
                button(
                    t,
                    "component-pause",
                    if s.paused {
                        l.choose("Resume", "继续")
                    } else {
                        l.choose("Pause", "暂停")
                    },
                    false,
                    s.stopping(),
                ),
                |s, _| s.pause_toggle(),
            ))
            .child(activate_button(
                icon_button(
                    t,
                    "component-cancel",
                    "Cancel analysis",
                    Icon::Stop,
                    false,
                    s.stopping(),
                ),
                |s, _| s.cancel(),
            ));
    } else {
        bar = bar.child(activate_button(
            button(
                t,
                "component-export",
                l.choose("Export epochs CSV", "导出历元 CSV"),
                false,
                false,
            ),
            State::export_csv,
        ));
    }
    let count = data.epochs.len();
    let controls = row()
        .center_y()
        .gap(ITEM_GAP)
        .flex_wrap()
        .child(timeline::epoch_controls(
            s,
            t,
            t.content_width < 640.,
            [
                "component-first",
                "component-prev",
                "component-next",
                "component-last",
            ],
        ))
        .child(
            literal(
                format!("{} {} / {count}", l.choose("Epoch", "历元"), i + 1),
                MONO,
                t.muted,
            )
            .key("receiver-status"),
        )
        .child(el().grow(1.))
        .child(
            literal(
                format!("{:.6} s", e.sample as f64 / data.rate as f64),
                MONO,
                t.ink,
            )
            .key("cursor-time"),
        );
    let mut stats = row().center_y().gap(GROUP_GAP).flex_wrap();
    for (label, key, value) in [
        (
            l.choose("Locked", "锁定"),
            "locks",
            e.sats.iter().filter(|r| r.locked()).count(),
        ),
        (
            l.choose("Decoded", "电文"),
            "decoded",
            e.sats.iter().filter(|r| r.nav.is_some()).count(),
        ),
        (
            l.choose("Ranges", "伪距"),
            "ranges",
            e.sats.iter().filter(|r| r.range.is_some()).count(),
        ),
        (
            l.choose("Used", "入解"),
            "fix-count",
            e.sats.iter().filter(|r| r.used).count(),
        ),
    ] {
        stats = stats.child(
            row()
                .center_y()
                .gap(ITEM_GAP)
                .child(literal(label, UI_DETAIL, t.muted))
                .child(literal(value.to_string(), MONO, t.ink).key(format!("component-{key}"))),
        );
    }
    analysis_section("component-diagnostics")
        .child(bar)
        .child(divider(t))
        .child(controls)
        .children(
            (!live).then(|| l2c_view::l5::timeline(s, e.sample, data.epochs[count - 1].sample, t)),
        )
        .child(stats)
        .child(section_rule(t))
        .child(solution(s, e, t))
        .child(section_rule(t))
        .child(satellites(s, e, t))
}

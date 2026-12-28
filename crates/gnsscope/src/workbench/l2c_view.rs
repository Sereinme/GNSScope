use super::*;
use crate::{
    config::L5Policy,
    l2c::{Channel, Epoch, Number, Snapshot},
};

pub(super) mod l5;

fn status(s: &State, e: &Epoch) -> &'static str {
    let l = s.ui.language;
    if e.policy().strict()
        && !e.channels.is_empty()
        && e.channels
            .iter()
            .all(|c| c.pilot.as_ref().is_some_and(|p| p.healthy == Some(false)))
    {
        return l.choose(
            "MT10 · All L5 signals unhealthy",
            "MT10 · 全部 L5 信号不健康",
        );
    }
    match e.status.as_str() {
        "fix" => l.choose("Position fix", "已定位"),
        "rejected" => l.choose("Solution rejected", "解未通过质量检查"),
        "insufficient" => l.choose("Too few observations", "观测量不足"),
        "cnav" => l.choose("Decoding CNAV", "解码 CNAV"),
        _ => l.choose("Tracking", "跟踪中"),
    }
}

fn solution(s: &State, e: &Epoch, t: Theme) -> El {
    let l = s.ui.language;
    let p = e.solution.as_ref();
    let value = |key: &'static str, title: &'static str, text: Option<String>| {
        row()
            .center_y()
            .gap(RELATED_GAP)
            .flex_wrap()
            .child(label(title, UI_DETAIL, t.muted).w(116.))
            .child(
                literal(text.unwrap_or_else(|| "—".into()), MONO, t.ink)
                    .key(key)
                    .wrap(),
            )
    };
    let triple =
        |[Number(x), Number(y), Number(z)]: [Number; 3]| format!("{x:.3}   {y:.3}   {z:.3}");
    col()
        .gap(RELATED_GAP)
        .children(e.candidates.as_ref().filter(|c| c.raw.is_some()).map(|c| {
            let mut fits = col()
                .gap(RELATED_GAP)
                .child(value(
                    "cnav-selected",
                    l.choose("Selected", "选中解"),
                    Some(c.selected().into()),
                ))
                .child(value(
                    "cnav-raw",
                    "Raw WLS · m",
                    c.raw.as_ref().map(|p| triple(p.ecef)),
                ));
            if let Some(p) = &c.smoothed {
                fits = fits.child(value("cnav-hatch", "Hatch WLS · m", Some(triple(p.ecef))));
            }
            if c.kalman_selected {
                fits = fits.child(
                    literal(
                        l.choose(
                            "Geometry and residuals refer to the WLS input to Kalman.",
                            "卫星几何和残差取自送入 Kalman 的 WLS 解。",
                        ),
                        UI_DETAIL,
                        t.muted,
                    )
                    .wrap(),
                );
            }
            fits
        }))
        .child(value(
            "l2c-position",
            l.choose("Lat / Lon / Height", "纬度 / 经度 / 高程"),
            p.map(|p| {
                let [Number(lat), Number(lon), Number(h)] = p.lla_deg_m;
                format!("{lat:.8}°   {lon:.8}°   {h:.3} m")
            }),
        ))
        .child(value("l2c-ecef", "ECEF · m", p.map(|p| triple(p.ecef))))
        .child(value(
            "l2c-velocity",
            l.choose("Velocity · m/s", "速度 · m/s"),
            e.velocity.as_ref().map(|v| {
                format!(
                    "ECEF   {}     ENU   {}",
                    triple(v.ecef_mps),
                    triple(v.enu_mps)
                )
            }),
        ))
        .child(value(
            "l2c-time",
            l.choose("GPS week / TOW", "GPS 周 / 周内秒"),
            e.gps_time
                .map(|(week, Number(sow))| format!("{week}   {sow:.9} s")),
        ))
        .child(value(
            "l2c-utc",
            "UTC",
            e.gps_time
                .and_then(|(week, Number(sow))| crate::telemetry::utc_stamp(week, sow)),
        ))
        .child(value(
            "l2c-clock",
            l.choose("Bias / drift", "钟差 / 钟漂"),
            p.map(|p| {
                let drift = e.velocity.as_ref().map_or_else(
                    || "—".into(),
                    |v| format!("{:.4e} s/s", v.clock_drift_sps.0),
                );
                format!("{:.4e} s   /   {drift}", p.clock_bias_s.0)
            }),
        ))
        .child(value(
            "l2c-dop",
            l.choose("Geometry", "卫星几何"),
            p.map(|p| {
                format!(
                    "GDOP {:.2}   PDOP {:.2}   HDOP {:.2}   VDOP {:.2}",
                    p.gdop.0, p.pdop.0, p.hdop.0, p.vdop.0
                )
            }),
        ))
        .child(value(
            "l2c-quality",
            l.choose("Used / RMS", "入解数 / RMS"),
            p.map(|p| format!("{}   /   {:.3} m", p.n_sats, p.residual_rms_m.0)),
        ))
}

fn profiles(s: &State, e: &Epoch, fifth: bool, t: Theme) -> Option<El> {
    let (radius, step) = e.profile_grid?;
    let l = s.ui.language;
    let per_chip = if fifth { 3.0 } else { 20.0 };
    let name = if fifth { "Q5 · 1 ms" } else { "CM · 20 ms" };
    let mut body = col()
        .gap(RELATED_GAP)
        .key("cnav-profiles")
        .child(section_rule(t))
        .child(section_title(
            t,
            Icon::Signal,
            l.choose("Measured correlation", "实测相关峰"),
        ))
        .child(
            literal(
                format!(
                    "{name} · ±{:.1} chip · Δ {:.3} chip · {}",
                    radius as f64 / per_chip,
                    step as f64 / per_chip,
                    l.choose("Magnitude / peak", "幅度 / 峰值")
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        );
    let mut any = false;
    for c in &e.channels {
        if c.profile.is_empty() {
            continue;
        }
        any = true;
        let taps = c.profile.clone();
        let peak = taps
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.0.total_cmp(&b.1.0))
            .unwrap()
            .0;
        let delay = ((peak * step) as f64 - radius as f64) / per_chip;
        let plot = canvas_with(move |[w, h], _| {
            let trace: Vec<_> = taps
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    [
                        scale_x(i as f32 / (taps.len() - 1) as f32, w),
                        scale_y(v.0 as f32, 0., 1., h),
                    ]
                })
                .collect();
            let mut graph = profile(grid(w, h, 4, 2, t), trace.clone(), h, t.cyan);
            for [x, y] in trace {
                graph = graph.rounded_rect([x - 1.5, y - 1.5, 3., 3.], 1.5, t.cyan);
            }
            graph
        })
        .h(66.)
        .grow(1.)
        .min_w(0.)
        .key(format!("cnav-profile-g{:02}", c.prn));
        body = body.child(
            row()
                .center_y()
                .gap(RELATED_GAP)
                .child(literal(format!("G{:02}", c.prn), MONO, t.ink))
                .child(plot)
                .child(literal(format!("{delay:+.3} chip"), MONO, t.muted)),
        );
    }
    any.then_some(body)
}

fn satellites(s: &State, e: &Epoch, sigma_column: bool, t: Theme) -> El {
    let l = s.ui.language;
    let l5 = s.shown_settings().l5();
    let title = [
        "PRN",
        if l5 { "Q5 · NH" } else { "CM" },
        if l5 {
            l.choose("I5 symbols", "I5 符号")
        } else {
            "CL"
        },
        "CNAV · CRC / MT",
        if e.l5_health_policy.is_some() {
            l.choose("Healthy L5 / L1", "健康 L5 / L1")
        } else if l5 {
            l.choose("L5 health", "L5 健康")
        } else {
            l.choose("Eph.", "星历")
        },
        l.choose("Pseudorange · m", "伪距 · m"),
        l.choose("Doppler · Hz", "多普勒 · Hz"),
        "C/N₀ · dB-Hz",
        l.choose("Used", "入解"),
        l.choose("Residual · m", "残差 · m"),
    ];
    let health_width = if e.l5_health_policy.is_some() {
        108.
    } else if l5 {
        76.
    } else {
        52.
    };
    let widths = [
        48.,
        72.,
        72.,
        116.,
        health_width,
        112.,
        100.,
        100.,
        52.,
        100.,
    ];
    let sigma_width = if sigma_column { 80. } else { 0. };
    let sigma_label = || {
        label("σρ (m)", UI_DETAIL, t.muted)
            .help(l.choose("Pseudorange standard deviation (m)", "伪距标准差（米）"))
            .help_delay(HELP_DELAY)
    };
    let wide = t.content_width >= widths.iter().sum::<f32>() + sigma_width + 2. * PANEL_INSET + 16.;
    let lock = |locked| {
        if locked {
            l.choose("Locked", "锁定")
        } else {
            l.choose("Unlocked", "未锁定")
        }
    };
    let yes = |flag| {
        if flag {
            l.choose("Yes", "是")
        } else {
            l.choose("No", "否")
        }
    };
    let number = |v: Option<Number>, digits| {
        v.map_or_else(|| "—".into(), |Number(n)| format!("{n:.digits$}"))
    };
    let fields = |c: &Channel| {
        [
            format!("G{:02}", c.prn),
            c.pilot
                .as_ref()
                .map_or_else(|| lock(c.cm_locked).into(), |p| format!("✓ · {}", p.nh20)),
            c.pilot
                .as_ref()
                .map_or_else(|| lock(c.cl_locked).into(), |p| p.symbols.to_string()),
            format!(
                "{} / {}",
                c.frames,
                c.message_type
                    .map_or_else(|| "—".into(), |mt| mt.to_string())
            ),
            match &c.pilot {
                Some(p) if e.l5_health_policy.is_some() => format!(
                    "{} / {}",
                    p.healthy.map_or("—", yes),
                    p.l1_healthy.map_or("—", yes)
                ),
                Some(p) => p.healthy.map_or("—", yes).into(),
                None => yes(c.ephemeris).into(),
            },
            number(c.pseudorange_m, 3),
            number(c.doppler_hz, 2),
            number(c.cn0_dbhz, 1),
            yes(c.used).into(),
            number(c.residual_m, 3),
        ]
    };
    let column = |i: usize, content: El| {
        let slot = row()
            .center_y()
            .px(ITEM_GAP)
            .w(widths[i])
            .min_w(widths[i])
            .grow(1.);
        let slot = match i {
            0 => slot,
            1 | 2 | 4 | 8 => slot.center(),
            _ => slot.justify_end(),
        };
        slot.child(content)
    };
    let mut table = col()
        .key("l2c-satellites")
        .role("table")
        .label(l.choose("Satellite observations", "卫星观测量"));
    if wide {
        let mut header = table_header(t).key("l2c-satellite-header").px(ITEM_GAP);
        for (i, name) in title.iter().enumerate() {
            header = header.child(column(i, label(*name, UI_DETAIL, t.muted)));
        }
        if sigma_column {
            header = header.child(
                sigma_label()
                    .w(sigma_width)
                    .align(rune::Align::End)
                    .key("l2c-sigma-heading"),
            );
        }
        table = table.child(header);
    }
    if e.channels.is_empty() {
        let message =
            if s.busy() && matches!(s.selection, Selection::Latest) && s.cursor() == s.last() {
                l.choose("Searching for satellites…", "正在搜索卫星…")
            } else {
                l.choose(
                    "No satellite observations at this epoch.",
                    "本历元没有卫星观测量。",
                )
            };
        return table.child(empty_message(t, message).role("status").py(RELATED_GAP));
    }
    for (index, c) in e.channels.iter().enumerate() {
        let mut cells = fields(c).into_iter().enumerate().map(|(i, value)| {
            let ink = if (i == 8 && c.used) || (i == 1 && c.cm_locked) || (i == 2 && c.cl_locked) {
                t.cyan
            } else if value == "—" {
                t.quiet
            } else {
                t.ink
            };
            let mut cell = literal(value, MONO, ink);
            if i == 0 {
                cell = row()
                    .center_y()
                    .gap(ITEM_GAP)
                    .child(dot(satellite_color(c.prn, t)))
                    .child(cell);
            } else if wide
                && i == 7
                && let Some(Number(db)) = c.cn0_dbhz.filter(|db| db.0.is_finite())
            {
                cell = row()
                    .center_y()
                    .gap(ITEM_GAP)
                    .child(
                        el().size(40., 4.)
                            .radius(2.)
                            .fill(t.grid)
                            .child(
                                el().size(40. * (db / 60.).clamp(0., 1.) as f32, 4.)
                                    .radius(2.)
                                    .fill(satellite_color(c.prn, t)),
                            )
                            .help("0–60 dB-Hz")
                            .help_delay(HELP_DELAY),
                    )
                    .child(cell.w(40.).align(rune::Align::End));
            }
            if wide {
                column(i, cell)
            } else {
                row()
                    .center_y()
                    .gap(ITEM_GAP)
                    .child(label(title[i], UI_DETAIL, t.muted))
                    .child(cell)
            }
        });
        let line = if wide {
            row().center_y().children(cells)
        } else {
            // Keep the lock state, ranges and quality on separate lines. A
            // longer negative Doppler must not move C/N₀ between rows.
            let group = || row().center_y().gap(RELATED_GAP).flex_wrap();
            col()
                .gap(ITEM_GAP)
                .w(0.)
                .child(group().children(cells.by_ref().take(5)))
                .child(group().children(cells.by_ref().take(2)))
                .child(group().children(cells))
        }
        .grow(1.)
        .min_w(0.)
        .key(format!("l2c-g{:02}", c.prn));
        let mut entry = row()
            .role("row")
            .center_y()
            .px(ITEM_GAP)
            .py(if wide { 6. } else { RELATED_GAP })
            .radius(4.)
            .fill(row_fill(t, false, index))
            .child(line);
        if sigma_column {
            let value = literal(
                c.sigma_m
                    .map_or_else(String::new, |Number(v)| format!("{v:.3}")),
                MONO,
                t.ink,
            )
            .key(format!("l2c-sigma-g{:02}", c.prn));
            let sigma = if wide {
                value.w(sigma_width).align(rune::Align::End)
            } else {
                col()
                    .w(sigma_width)
                    .gap(ITEM_GAP)
                    .child(sigma_label().align(rune::Align::End))
                    .child(value.align(rune::Align::End))
            };
            entry = entry.child(sigma);
        }
        table = table.child(entry);
    }
    table
}

pub(super) fn v01_notice(s: &State, t: Theme) -> El {
    literal(
        s.ui.language.choose(
            "L5 V01 · Read-only, no payload checksums. Checks cover structure, ownership, the last epoch and fields shared with events. Other changes can go undetected in replay and exports. To verify, start a new run from the original IQ file.",
            "L5 V01 · 只读，无内容校验值。可核对结构、归属、末历元及与事件共有的字段。其他中间值的变化可能在回放和导出时漏检。如需核实，请用原始 IQ 文件新建运行。",
        ),
        UI_DETAIL,
        t.amber,
    )
    .role("status")
    .wrap()
}

pub(super) fn view(s: &State, data: &Snapshot, t: Theme) -> El {
    let l = s.ui.language;
    let i = s.cursor();
    let Some(ref e) = data.at(i) else {
        return label(
            l.choose("L5 replay segment unavailable", "L5 回放分段不可用"),
            UI_BODY,
            t.amber,
        );
    };
    let live = s.busy() && matches!(s.selection, Selection::Latest);
    let bar = row()
        .center_y()
        .gap(RELATED_GAP)
        .flex_wrap()
        .child(section_title(
            t,
            Icon::Signal,
            if data.l5 { "GPS-L5" } else { "GPS-L2C" },
        ))
        .child(
            literal(
                status(s, e),
                TITLE,
                if e.solution.is_some() {
                    t.cyan
                } else {
                    t.amber
                },
            )
            .key("l2c-status")
            .role("status"),
        )
        .child(el().grow(1.))
        .child(timeline::run_actions(
            s,
            t,
            live,
            ["l2c-progress", "l2c-pause", "l2c-cancel", "l2c-export"],
        ));
    let end = data.epochs.last().map_or(e.sample, |last| last.sample);
    let seconds = |sample| l5::seconds(sample, data.rate(), data.step());
    let controls = timeline::epoch_bar(
        s,
        t,
        ["l2c-first", "l2c-prev", "l2c-next", "l2c-last"],
        seconds(e.sample),
        (!live).then(|| {
            (
                if data.l5 {
                    "l5-duration"
                } else {
                    "l2c-duration"
                },
                seconds(end),
            )
        }),
    );
    let mut body = analysis_section("l2c-diagnostics")
        .child(bar)
        .child(divider(t));
    if data.is_l5_v01() {
        body = body.child(v01_notice(s, t).key("l5-v01-notice"));
    }
    if data.l5 {
        body = body.child(
            literal(
                e.policy().description(l),
                UI_DETAIL,
                if e.policy().strict() {
                    t.muted
                } else {
                    t.amber
                },
            )
            .key("l5-result-policy")
            .role("status")
            .wrap(),
        );
    }
    body = body.child(controls);
    if !live {
        body = body.child(l5::timeline(s, e.sample, end, t));
    }
    if data.l5 {
        body = body.child(divider(t)).child(l5::summary(s, e, t));
    }
    if !data.l5 || e.solution.is_some() {
        body = body
            .child(section_rule(t))
            .child(section_title(t, Icon::Position, "PVT solution"))
            .child(solution(s, e, t));
    }
    body
        .child(section_rule(t))
        .child(section_title(t, Icon::Table, l.choose("Satellite observations", "卫星观测量")))
        .child(satellites(s, e, data.sigma_column, t))
        .children(profiles(s, e, data.l5, t))
        .child(literal(if data.l5 {
            l.choose("C/N₀ comes from Q5. Health shows the broadcast MT10 flags. Used marks satellites in the position fix.",
                     "载噪比来自 Q5 导频。健康状态取自 MT10 广播，入解列表示该星是否参与本历元定位。")
        } else if e.profile_grid.is_some() {
            l.choose("Each trace uses one complete CM symbol. The centre line is the tracking prompt.", "每条曲线取一个完整 CM 符号，中心线为跟踪准时点。")
        } else {
            l.choose("No FFT or E / |P| / L snapshots in GPS-L2C. Compare C/N₀, residuals and tracks in Run comparison.","GPS-L2C 未保存 FFT 或 E / |P| / L 快照。可在实验对照中查看载噪比、残差与轨迹。")
        },UI_DETAIL,t.muted).key("l2c-figure-availability").wrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Language, Scheme};
    use rune::{Env, Runtime};

    fn l5_run(fix: bool) -> crate::receiver::Run {
        use crate::l2c::{Channel, Epoch, Number, Pilot, Position, Snapshot, Velocity};
        let step = gnss_core::l5::FS / 5;
        let epochs = (1..=5u64)
            .map(|i| {
                let sample = i * step;
                Epoch {
                    l5_health_policy: None,
                    candidates: None,
                    profile_grid: None,
                    sample,
                    processed_samples: sample,
                    status: if fix { "fix" } else { "insufficient" }.into(),
                    receiver_time: None,
                    gps_time: fix.then_some((2321, Number(345678.5))),
                    solution: fix.then(|| Position {
                        lla_deg_m: [Number(0.71), Number(-1.2), Number(123.45)],
                        ecef: [Number(1.0), Number(2.0), Number(3.0)],
                        clock_bias_s: Number(0.0001),
                        n_sats: 6,
                        gdop: Number(2.5),
                        pdop: Number(2.0),
                        hdop: Number(1.2),
                        vdop: Number(1.6),
                        residual_rms_m: Number(1.1),
                    }),
                    velocity: fix.then(|| Velocity {
                        ecef_mps: [Number(1.0), Number(-2.0), Number(3.0)],
                        enu_mps: [Number(1.0), Number(2.0), Number(3.0)],
                        clock_drift_sps: Number(0.0002),
                    }),
                    channels: [3, 10, 25, 26, 28, 32]
                        .into_iter()
                        .map(|prn| Channel {
                            prn,
                            pilot: Some(Pilot {
                                nh20: 19,
                                symbols: 100 * i,
                                healthy: Some(fix),
                                l1_healthy: None,
                                coherence: Number(0.9),
                            }),
                            frames: 9,
                            message_type: Some(10),
                            ephemeris: fix,
                            pseudorange_m: fix.then_some(Number(22_000_000.5)),
                            doppler_hz: Some(Number(1234.56)),
                            cn0_dbhz: Some(Number(45.5)),
                            used: fix,
                            residual_m: fix.then_some(Number(1.25)),
                            segment: 1,
                            ..Default::default()
                        })
                        .collect(),
                }
            })
            .collect();
        crate::receiver::Run {
            samples: (5 * step) as usize,
            l2c: Some(Box::new(Snapshot {
                l5: true,
                epochs,
                ..Default::default()
            })),
            ..Default::default()
        }
    }

    fn l5_state(run: crate::receiver::Run, size: (f32, f32)) -> State {
        let mut state = State {
            width: size.0,
            run: Some(run),
            selected: 1,
            selection: Selection::Latest,
            dock: Dock::Analysis,
            ..Default::default()
        };
        state.active_settings = crate::config::Settings {
            signal: crate::config::Signal::L5,
            sample_rate_hz: gnss_core::l5::FS as usize,
            ..Default::default()
        };
        state
    }

    #[test]
    fn live_epoch_range_appears_only_after_the_first_epoch() {
        let size = (540., 520.);
        let mut s = l5_state(l5_run(false), size);
        s.status = Status::Running;
        s.selected = 0;
        let data = s.run.as_mut().unwrap().l2c.as_mut().unwrap();
        data.epochs.truncate(2);
        let second = data.epochs.pop().unwrap();
        let mut rt = Runtime::new(s, super::super::view, size, Env::default());
        rt.frame(0.2);
        rt.update(|_, tx| tx.focus("l2c-pause", true));
        rt.frame(0.2);
        assert_eq!(rt.presented_focus_key(), Some("l2c-pause"));
        assert!(rt.find("live-epoch-range").is_none());
        rt.update(move |s, _| {
            let data = s.run.as_mut().unwrap().l2c.as_mut().unwrap();
            data.epochs.push(second);
            s.selected = s.last();
        });
        rt.frame(0.2);
        assert!(rt.find("live-epoch-range").is_some());
        assert_eq!(rt.presented_focus_key(), Some("l2c-pause"));
        rt.update(|s, _| s.status = Status::Complete);
        rt.frame(0.2);
        assert!(rt.find("live-epoch-range").is_none() && rt.find("l5-duration").is_some());
    }

    #[test]
    fn live_controls_follow_the_selected_run_and_stop_together() {
        for size in [(540., 520.), (1080., 700.), (1568., 900.)] {
            for language in [Language::English, Language::Chinese] {
                let mut state = l5_state(l5_run(false), size);
                state.status = Status::Running;
                state.cancellation = Some(Default::default());
                state.ui.language = language;
                state.follow = true;
                state.selected = state.last();
                let mut rt = Runtime::new(state, super::super::view, size, Env::new(true, 2.));
                rt.on_key = Some(crate::actions::on_key);
                rt.set_full_keyboard_access(true);
                rt.frame(0.2);
                let controls = ["follow", "l2c-pause", "l2c-cancel"];
                let nodes = rt.elements();
                for key in controls {
                    let mut matching = nodes.iter().filter(|node| node.key.as_deref() == Some(key));
                    let node = matching.next().unwrap();
                    let [x, y, w, h] = node.rect;
                    assert!(x >= 0. && x + w <= size.0 && y >= 0. && y + h <= size.1);
                    assert!(node.focusable && matching.next().is_none(), "{key}");
                }
                assert!(rt.find("l2c-export").is_none());
                let mut activate = |key: &'static str| {
                    rt.update(move |_, tx| tx.focus(key, true));
                    rt.frame(0.2);
                    let event = rune::KeyEvent {
                        key: rune::Key::Text(" ".into()),
                        mods: Default::default(),
                    };
                    rt.key(event.clone());
                    rt.key_up(event);
                    rt.frame(0.2);
                    (
                        rt.state.paused,
                        rt.state.follow,
                        rt.state.cursor(),
                        rt.state.transport.playing,
                    )
                };
                assert_eq!(activate("l2c-pause"), (true, true, 4, false));
                assert_eq!(activate("l2c-first"), (true, false, 0, false));
                assert_eq!(activate("follow"), (true, true, 4, false));
                assert_eq!(activate("l2c-pause"), (false, true, 4, false));
                assert_eq!(activate("l2c-pause"), (true, true, 4, false));
                assert_eq!(activate("l2c-cancel"), (false, true, 4, false));
                assert!(rt.state.stopping());
                for key in controls {
                    assert!(
                        rt.elements()
                            .iter()
                            .any(|node| node.key.as_deref() == Some(key)
                                && node.inert
                                && !node.focusable)
                    );
                }
            }
        }
    }

    #[test]
    fn l5_refusal_keeps_reason_metrics_and_controls_readable() {
        for size in [(540., 520.), (1568., 900.)] {
            for language in [Language::English, Language::Chinese] {
                for scheme in [Scheme::Light, Scheme::Dark] {
                    let zh = language == Language::Chinese;
                    let mut state = l5_state(l5_run(false), size);
                    state.ui.language = language;
                    state.ui.scheme = scheme;
                    let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                    rt.frame(0.2);
                    let elements = rt.elements();
                    let find = |key: &str| {
                        elements
                            .iter()
                            .find(|e| e.key.as_deref() == Some(key))
                            .unwrap_or_else(|| panic!("missing {key} at {size:?}"))
                    };
                    let status = find("l2c-status");
                    assert_eq!(
                        status.text.as_deref(),
                        Some(if zh {
                            "MT10 · 全部 L5 信号不健康"
                        } else {
                            "MT10 · All L5 signals unhealthy"
                        })
                    );
                    assert!(!status.text_cut);
                    let reason = find("l5-reason");
                    assert_eq!(
                        reason.text.as_deref(),
                        Some(if zh {
                            "未定位 · MT10 将全部跟踪信号标为不健康，无法用于测距。"
                        } else {
                            "No fix · MT10 excludes all tracked signals from ranging."
                        })
                    );
                    assert!(!reason.text_cut, "{size:?} {language:?} {scheme:?}");
                    for (key, text) in [
                        ("l5-q5-locks", "6"),
                        ("l5-i5-frames", "54"),
                        ("l5-ranges", "0"),
                        ("l2c-utc", "—"),
                    ] {
                        let cell = find(key);
                        assert_eq!(cell.text.as_deref(), Some(text), "{key}");
                        assert!(!cell.text_cut, "{key} at {size:?}");
                    }
                    let health = find("l5-health").text.clone().unwrap_or_default();
                    assert_eq!(
                        health,
                        if zh {
                            "6 不健康".to_owned()
                        } else {
                            "6 unhealthy".to_owned()
                        }
                    );
                    for key in ["l5-timeline", "l2c-export", "l2c-figure-availability"] {
                        let [_, _, w, h] = find(key).rect;
                        assert!(w > 0. && h > 0., "{key} at {size:?}");
                    }
                    assert!(rt.find("export").is_none());
                    let (x, y) = rt.find("l2c-next").unwrap();
                    rt.pointer_move(x, y);
                    rt.frame(0.02);
                    rt.frame(0.4);
                    assert_eq!(
                        rt.help_tooltip().map(|(text, _)| text),
                        Some(if zh {
                            "下一历元 →"
                        } else {
                            "Next epoch →"
                        })
                    );
                    rt.pointer_leave();
                    rt.frame(0.02);
                    assert!(rt.help_tooltip().is_none());
                }
            }
        }
    }

    #[test]
    fn l5_research_fixes_distinguish_health_from_ranging_in_both_languages() {
        for size in [(540., 520.), (1568., 900.)] {
            for language in [Language::English, Language::Chinese] {
                for policy in [L5Policy::Research, L5Policy::L1Reference] {
                    let mut run = l5_run(true);
                    let data = run.l2c.as_mut().unwrap();
                    for e in &mut data.epochs {
                        e.l5_health_policy = Some(policy);
                        for c in &mut e.channels {
                            let p = c.pilot.as_mut().unwrap();
                            p.healthy = Some(false);
                            p.l1_healthy = Some(true);
                        }
                    }
                    let mut state = l5_state(run, size);
                    state.active_settings.l5_health_policy = policy;
                    state.ui.language = language;
                    let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                    rt.frame(0.2);
                    let elements = rt.elements();
                    for (key, text) in [
                        ("l5-result-policy", policy.description(language)),
                        ("l5-health", language.choose("6 unhealthy", "6 不健康")),
                        ("l5-ranges", "6"),
                        ("l2c-status", language.choose("Position fix", "已定位")),
                    ] {
                        let el = elements
                            .iter()
                            .find(|e| e.key.as_deref() == Some(key))
                            .unwrap();
                        assert!(
                            !el.text_cut && el.text.as_deref() == Some(text),
                            "{key} {size:?}"
                        );
                    }
                    assert!(rt.find("l5-reason").is_none());
                }
            }
        }
    }

    #[test]
    fn l5_fix_shows_solution_values_instead_of_refusal_reason() {
        for size in [(540., 520.), (1568., 900.)] {
            for language in [Language::English, Language::Chinese] {
                let zh = language == Language::Chinese;
                let mut state = l5_state(l5_run(true), size);
                state.ui.language = language;
                let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                rt.frame(0.2);
                let elements = rt.elements();
                let text = |key: &str| {
                    elements
                        .iter()
                        .find(|e| e.key.as_deref() == Some(key))
                        .and_then(|e| e.text.clone())
                };
                assert_eq!(
                    text("l2c-status").as_deref(),
                    Some(if zh { "已定位" } else { "Position fix" })
                );
                assert_eq!(
                    text("l2c-position").as_deref(),
                    Some("0.71000000°   -1.20000000°   123.450 m")
                );
                assert!(text("l5-reason").is_none());
                for key in [
                    "l2c-ecef",
                    "l2c-velocity",
                    "l2c-time",
                    "l2c-utc",
                    "l2c-clock",
                    "l2c-dop",
                    "l2c-quality",
                ] {
                    assert!(text(key).is_some_and(|value| value != "—"), "{key}");
                }
            }
        }
    }

    #[test]
    fn l5_timeline_keyboard_steps_and_compact_keeps_new_run_entry() {
        use rune::{Key, KeyEvent};
        for size in [(540., 520.), (1568., 900.)] {
            let mut rt = Runtime::new(
                l5_state(l5_run(false), size),
                super::super::view,
                size,
                Env::default(),
            );
            rt.frame(0.2);
            rt.update(|_, tx| tx.focus("l5-timeline", true));
            rt.frame(0.2);
            assert!(
                rt.elements().iter().any(|node| {
                    node.key.as_deref() == Some("l5-timeline") && node.focus_visible
                })
            );
            let send = |rt: &mut Runtime<State>, key: Key| {
                let event = KeyEvent {
                    key,
                    mods: Default::default(),
                };
                rt.key(event.clone());
                rt.key_up(event);
                rt.frame(0.2);
            };
            let cursor = |rt: &Runtime<State>| {
                rt.elements()
                    .into_iter()
                    .find(|e| e.key.as_deref() == Some("cursor-time"))
                    .and_then(|e| e.text)
                    .unwrap()
            };
            assert_eq!(cursor(&rt), "0.400 s");
            send(&mut rt, Key::Right);
            assert_eq!(cursor(&rt), "0.600 s");
            send(&mut rt, Key::End);
            assert_eq!(cursor(&rt), "1.000 s");
            send(&mut rt, Key::Left);
            assert_eq!(cursor(&rt), "0.800 s");
            send(&mut rt, Key::Home);
            assert_eq!(cursor(&rt), "0.200 s");
            for (key, action, expected, disabled) in [
                (
                    "l2c-last",
                    Key::Text(" ".into()),
                    "1.000 s",
                    ["l2c-next", "l2c-last"],
                ),
                (
                    "l2c-first",
                    Key::Enter,
                    "0.200 s",
                    ["l2c-prev", "l2c-first"],
                ),
            ] {
                rt.update(move |_, tx| tx.focus(key, true));
                rt.frame(0.2);
                send(&mut rt, action);
                assert_eq!(cursor(&rt), expected);
                assert!(!rt.state.transport.playing);
                for name in disabled {
                    assert!(
                        rt.elements()
                            .iter()
                            .any(|n| n.key.as_deref() == Some(name) && !n.focusable)
                    );
                }
            }
        }
        let mut rt = Runtime::new(
            l5_state(l5_run(false), (540., 520.)),
            super::super::view,
            (540., 520.),
            Env::default(),
        );
        rt.frame(0.2);
        let (x, y) = rt.find("nav-runs").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.2);
        assert!(rt.find("new-analysis").is_some());
    }

    #[test]
    fn sigma_stays_beside_its_satellite_across_layouts() {
        for size in [(540., 520.), (1568., 900.)] {
            for language in [Language::English, Language::Chinese] {
                for scheme in [Scheme::Light, Scheme::Dark] {
                    let mut state = State {
                        width: size.0,
                        run: Some(crate::l2c::tests::fixture()),
                        selected: 1,
                        selection: Selection::Latest,
                        dock: Dock::Analysis,
                        ..Default::default()
                    };
                    state.ui.language = language;
                    state.ui.scheme = scheme;
                    state.draft.select_signal(crate::config::Signal::L2c);
                    state.active_settings = state.draft.settings().unwrap();
                    let mut rt = Runtime::new(state, super::super::view, size, Env::default());
                    rt.frame(0.2);
                    let elements = rt.elements();
                    let find = |key: &str| {
                        elements
                            .iter()
                            .find(|e| e.key.as_deref() == Some(key))
                            .unwrap()
                    };
                    let [left, _, width, _] = find("l2c-scroll").rect;
                    for node in &elements {
                        if node.path.contains("/l2c-satellites/") {
                            assert!(!node.text_cut, "{:?} at {size:?}", node.text);
                        }
                    }
                    for (prn, text) in [
                        (5, "7.123"),
                        (8, "4.125"),
                        (12, ""),
                        (23, ""),
                        (28, "3.250"),
                    ] {
                        let cell = find(&format!("l2c-sigma-g{prn:02}"));
                        let [x, y, w, h] = cell.rect;
                        let [rx, ry, rw, rh] = find(&format!("l2c-g{prn:02}")).rect;
                        assert_eq!(cell.text.as_deref().unwrap_or_default(), text);
                        assert!(
                            !cell.text_cut && x >= rx + rw - 1. && x + w <= left + width + 1.,
                            "{:?} {:?}",
                            cell.rect,
                            (rx, ry, rw, rh)
                        );
                        assert!(y >= ry - 1. && y + h <= ry + rh + 1.);
                    }
                    assert!(
                        elements
                            .iter()
                            .any(|e| e.text.as_deref() == Some("σρ (m)") && !e.text_cut)
                    );
                }
            }
        }
    }
}

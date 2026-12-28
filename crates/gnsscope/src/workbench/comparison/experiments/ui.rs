use super::*;
mod summary;
pub(super) use summary::statistic_labels;

const PAGE: usize = 5;
const GPS_LIMITS: [&str; 2] = [
    "Increasing GPS time · interpolate ≤ 2 s · no extrapolation",
    "GPS 时间严格递增 · 间隔 ≤ 2 秒可插值 · 不外推",
];
fn line() -> El {
    row().center_y().gap(ITEM_GAP).min_w(0.)
}
fn action(
    t: Theme,
    key: impl Into<String>,
    title: &str,
    icon: Icon,
    active: bool,
    f: impl Fn(&mut State) + Clone + 'static,
) -> El {
    activate_button(
        icon_button(t, key, title, icon, active, false),
        move |s, _| f(s),
    )
}
fn name(s: &State, r: &Record) -> String {
    s.projects
        .run_name(r.id)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| source_title(&r.source))
}
fn input(s: &State, t: Theme, i: usize, key: &'static str, hint: &'static str) -> El {
    crate::workbench::value_input(t, &s.experiments.edits[i])
        .key(key)
        .label(hint)
        .placeholder(hint, t.quiet)
        .help(hint)
        .on_edit(move |s: &mut State| &mut s.experiments.edits[i])
        .on_input_change(move |s: &mut State, _| {
            if i == 0 {
                s.experiments.page = 0
            } else {
                s.experiments.validation = None
            }
        })
        .on_submit(move |s: &mut State, _| match i {
            1 | 2 => apply(s),
            3 => stationary(s),
            _ => (),
        })
        .w(0.)
        .min_w(0.)
        .grow(1.)
}
fn toggle(s: &mut State, id: i64) {
    let p = &mut s.experiments.prefs;
    if p.ids.contains(&id) {
        p.ids.retain(|x| *x != id)
    } else if p.ids.len() < LIMIT {
        p.ids.push(id)
    } else {
        return;
    }
    refresh(s, true)
}
fn history(s: &State, t: Theme) -> El {
    let l = s.ui.language;
    let e = &s.experiments;
    let p = &e.prefs;
    let q = e.edits[0].text.trim().to_lowercase();
    let entries: Vec<_> = s
        .records
        .iter()
        .filter(|r| {
            eligible(r)
                && e.signal_filter.is_none_or(|f| r.settings.signal == f)
                && (q.is_empty()
                    || r.id.to_string() == q.trim_start_matches('#')
                    || name(s, r).to_lowercase().contains(&q)
                    || r.matches(&q))
        })
        .skip(e.page * PAGE)
        // Look one page ahead so keyboard focus never stays on a disabled arrow.
        .take(2 * PAGE + 1)
        .collect();
    let mut search = line().child(input(
        s,
        t,
        0,
        "experiments-search",
        l.choose("Name, signal or #ID", "名称、信号或编号"),
    ));
    if e.page > 0 || entries.len() > PAGE {
        let previous = icon_button(
            t,
            "experiments-prev",
            l.choose("Previous page", "上一页"),
            Icon::Previous,
            false,
            e.page == 0,
        );
        let next = icon_button(
            t,
            "experiments-next",
            l.choose("Next page", "下一页"),
            Icon::Next,
            false,
            entries.len() <= PAGE,
        );
        let next_is_last = entries.len() <= 2 * PAGE;
        search = search
            .child(activate_button(previous, |s, tx| {
                s.experiments.page = s.experiments.page.saturating_sub(1);
                if tx.by_keys() && s.experiments.page == 0 {
                    tx.return_focus("experiments-next", true);
                }
            }))
            .child(literal((e.page + 1).to_string(), MONO, t.muted))
            .child(activate_button(next, move |s, tx| {
                s.experiments.page += 1;
                if tx.by_keys() && next_is_last {
                    tx.return_focus("experiments-prev", true);
                }
            }));
    }
    let mut signals = segment_bar(t)
        .key("experiments-filter")
        .role("radiogroup")
        .label(l.choose("Filter by signal", "按信号筛选"))
        .min_w(0.)
        .flex_wrap();
    for (filter, key, title) in [
        (None, "all", l.choose("All GPS", "全部 GPS")),
        (Some(Signal::L1), "l1", "L1 C/A"),
        (Some(Signal::L2c), "l2c", "L2C CM+CL"),
        (Some(Signal::L5), "l5", "L5 Q5 / I5"),
    ] {
        let active = e.signal_filter == filter;
        let item = text_segment(
            t,
            "experiments-filter",
            format!("experiments-filter-{key}"),
            title,
            active,
        )
        .role("radio")
        .help(l.choose(
            "Filter completed runs by GPS signal and stored component",
            "按 GPS 信号及已存分量筛选已完成运行",
        ));
        signals = signals.child(activate_choice(item, move |s, _| {
            s.experiments.signal_filter = filter;
            s.experiments.page = 0
        }));
    }
    let block = panel()
        .child(
            line()
                .child(
                    section_title(t, Icon::Events, l.choose("Completed runs", "已完成运行"))
                        .grow(1.),
                )
                .child(literal(format!("{} / {LIMIT}", p.ids.len()), MONO, t.muted)),
        )
        .child(line().child(signals))
        .child(search)
        .child(divider(t));
    let mut runs = col().gap(ITEM_GAP);
    if entries.is_empty() {
        runs = runs.child(empty_message(
            t,
            l.choose("No matching GPS runs", "没有匹配的 GPS 运行"),
        ))
    }
    for r in entries.into_iter().take(PAGE) {
        let id = r.id;
        let picked = p.ids.contains(&id);
        let title = format!("#{id}  {}", name(s, r));
        let disabled = !picked && p.ids.len() == LIMIT;
        let action = if disabled {
            l.choose("Remove a run to add another", "请先移除一条运行记录")
        } else if picked {
            l.choose("Remove run", "移除运行")
        } else {
            l.choose("Add run", "加入运行")
        };
        let icon = if picked { Icon::Check } else { Icon::Plus };
        let item = if disabled {
            crate::workbench::controls::disable(line().role("button"))
        } else {
            navigation(line(), t, picked)
        };
        let item = item
            .key(format!("experiments-run-{id}"))
            .label(format!("{action} · {title}"))
            .help(format!("{action} · {title}"))
            .checked(picked)
            .py(2.)
            .px(RELATED_GAP)
            .gap(RELATED_GAP)
            .child(icon.draw(16., if picked { t.cyan } else { t.quiet }))
            .child(
                col()
                    .min_w(0.)
                    .grow(1.)
                    .child(
                        literal(title, UI_BODY, if disabled { t.quiet } else { t.ink })
                            .truncate_middle(),
                    )
                    .child(
                        literal(
                            if r.settings.l5() {
                                format!(
                                    "L5 · {} · {}",
                                    r.settings.l5_health_policy.title(l),
                                    r.date()
                                )
                            } else {
                                format!("{} · {}", r.settings.signal.title(), r.date())
                            },
                            UI_DETAIL,
                            t.muted,
                        )
                        .truncate(),
                    ),
            );
        runs = runs.child(if disabled {
            item
        } else {
            activate_button(item, move |s, _| toggle(s, id))
        });
    }
    block.child(runs)
}

fn reset(s: &mut State) {
    let e = &mut s.experiments;
    e.prefs.window = None;
    e.edits[1] = TextEdit::default();
    e.edits[2] = TextEdit::default();
    refresh(s, true)
}
fn apply(s: &mut State) {
    let e = &mut s.experiments;
    if e.edits[1].text.trim().is_empty() && e.edits[2].text.trim().is_empty() {
        reset(s);
        return;
    }
    let parse = |i: usize| e.edits[i].text.trim().parse::<f64>().ok();
    let Some((a, b)) = parse(1)
        .zip(parse(2))
        .filter(|&(a, b)| a >= 0. && b.is_finite() && a < b)
    else {
        e.validation = Some(Failure::Interval);
        return;
    };
    e.prefs.window = Some([a, b]);
    refresh(s, true)
}
fn stationary(s: &mut State) {
    let e = &mut s.experiments;
    let parts: Vec<_> = e.edits[3].text.split(',').map(str::trim).collect();
    let Some(p) = truth::point(&parts) else {
        e.validation = Some(Failure::Coordinates);
        return;
    };
    e.input = Input::Static(p);
    refresh(s, false)
}
fn time_basis(s: &State, t: Theme) -> El {
    let l = s.ui.language;
    let p = &s.experiments.prefs;
    let elapsed = l.choose("Elapsed · s", "录制时间 · s");
    let title = l.choose("Time basis", "时间基准");
    if s.records
        .iter()
        .any(|r| r.settings.l5() && p.ids.contains(&r.id))
    {
        return col()
            .gap(ITEM_GAP)
            .child(
                line()
                    .key("experiments-time-readout")
                    .child(Icon::Clock.draw(14., t.muted))
                    .child(literal(title, UI_DETAIL, t.muted))
                    .child(literal(elapsed, NAV_DETAIL, t.ink)),
            )
            .child(
                literal(
                    l.choose(
                        "L5 · File time only. No shared clock or dual-frequency fix.",
                        "L5 仅按录制时间并排查看。未验证共钟，不做双频解算。",
                    ),
                    UI_DETAIL,
                    t.muted,
                )
                .key("l5-relative-only")
                .wrap(),
            );
    }
    let mut modes = segment_bar(t)
        .key("experiments-time")
        .role("radiogroup")
        .label(title)
        .flex_wrap();
    for (gps, key, icon, name) in [
        (false, "experiments-elapsed", Icon::Clock, elapsed),
        (
            true,
            "experiments-gps",
            Icon::Globe,
            l.choose("GPS · s since epoch", "GPS 起算秒 · s"),
        ),
    ] {
        let active = p.gps == gps;
        let ink = if active { t.ink } else { t.muted };
        let item = controls::segment_target(t)
            .role("radio")
            .label(name)
            .child(icon.draw(14., ink))
            .child(literal(name, NAV_DETAIL, ink).group_color(t.ink));
        modes = modes.child(activate_choice(
            controls::sliding(item, t, "experiments-time", key, active),
            move |s, _| {
                if s.experiments.prefs.gps != gps {
                    s.experiments.prefs.gps = gps;
                    reset(s)
                }
            },
        ));
    }
    line().child(modes)
}

fn controls(s: &State, t: Theme) -> El {
    let l = s.ui.language;
    let e = &s.experiments;
    let p = &e.prefs;
    let mut block = panel().child(section_title(
        t,
        Icon::Flag,
        l.choose("Baseline & alignment", "基线与对齐"),
    ));
    let mut baseline = col().gap(ITEM_GAP);
    for (i, &id) in p.ids.iter().enumerate() {
        let Some(r) = s.records.iter().find(|r| r.id == id) else {
            continue;
        };
        let base = p.base == Some(id);
        let title = format!("#{id}  {} · {}", name(s, r), r.settings.signal.title());
        baseline = baseline.child(
            line()
                .child(dot(plots::ink(i, t)))
                .child(
                    literal(title.clone(), UI_BODY, t.ink)
                        .min_w(0.)
                        .grow(1.)
                        .truncate_middle()
                        .help_when_truncated(title),
                )
                .child(action(
                    t,
                    format!("experiments-base-{id}"),
                    l.choose("Set baseline", "设为基线"),
                    Icon::Flag,
                    base,
                    move |s| {
                        s.experiments.prefs.base = Some(id);
                        refresh(s, true)
                    },
                ))
                .child(activate_button(
                    icon_button(
                        t,
                        format!("experiments-remove-{id}"),
                        l.choose("Remove run", "移除运行"),
                        Icon::Close,
                        false,
                        false,
                    ),
                    move |s, tx| {
                        toggle(s, id);
                        let ids = &s.experiments.prefs.ids;
                        if let Some(other) = ids.get(i).or_else(|| ids.last()) {
                            tx.return_focus(format!("experiments-remove-{other}"), tx.by_keys());
                        } else {
                            tx.return_focus("experiments-search", tx.by_keys());
                        }
                    },
                )),
        );
    }
    if !p.ready(e.input != Input::None) {
        baseline = baseline.child(literal(
            l.choose(
                "Select 2–8 runs and flag a baseline, or select one run with independent truth.",
                "选 2–8 个运行，用旗标指定基线。单个运行可配合独立真值分析。",
            ),
            UI_DETAIL,
            t.muted,
        ).wrap())
    }
    block = block.child(baseline);
    let mut timing = col().gap(ITEM_GAP).child(time_basis(s, t)).child(
        line()
            .child(input(
                s,
                t,
                1,
                "experiments-start",
                l.choose("Start · s", "起点 · s"),
            ))
            .child(input(
                s,
                t,
                2,
                "experiments-end",
                l.choose("End · s", "终点 · s"),
            ))
            .child(action(
                t,
                "experiments-apply",
                l.choose("Apply common interval", "应用公共区间"),
                Icon::Check,
                false,
                apply,
            ))
            .child(action(
                t,
                "experiments-reset",
                l.choose("Full overlap", "整个重叠区间"),
                Icon::Reset,
                false,
                reset,
            )),
    );
    if p.gps {
        timing = timing.child(
            literal(
                l.choose(
                    "GPS week × 604800 + SOW · timed epochs only",
                    "GPS 周 × 604800 + 周内秒 · 仅有时标的历元",
                ),
                UI_DETAIL,
                t.amber,
            )
            .wrap(),
        )
    }
    block = block.child(divider(t)).child(timing);
    let title = l.choose(
        "Import static or dynamic ECEF CSV",
        "导入静态或动态 ECEF CSV",
    );
    let open = activate_button(
        icon_button(t, "experiments-import", title, Icon::Folder, false, false),
        move |_, tx| {
            tx.open_file(
                rune::FileDialogOptions {
                    title: title.into(),
                    ..Default::default()
                },
                |s: &mut State, result, _| match result {
                    Ok(Some(path)) => {
                        let e = &mut s.experiments;
                        e.revision += 1;
                        e.input = Input::File(path, e.revision);
                        refresh(s, false)
                    }
                    Err(_) => s.experiments.validation = Some(Failure::File),
                    Ok(None) => (),
                },
            );
        },
    );
    let status = match &e.input {
        Input::None => l
            .choose("Relative to baseline only", "仅相对基线")
            .to_owned(),
        Input::Static([x, y, z]) => format!("ECEF · {x}, {y}, {z} m"),
        Input::File(path, _) => format!(
            "{} · {}",
            if e.busy || e.problem.is_some() {
                "CSV"
            } else if e.dynamic {
                l.choose("Dynamic", "动态")
            } else {
                l.choose("Static", "静态")
            },
            path.display()
        ),
    };
    let mut truth = col()
        .gap(ITEM_GAP)
        .child(
            line()
                .child(literal(l.choose("Independent truth", "独立真值"), SECTION, t.ink).grow(1.))
                .child(open)
                .children(
                    (e.input != Input::None || !e.edits[3].text.is_empty()).then(|| {
                        activate_button(
                            icon_button(
                                t,
                                "experiments-clear",
                                l.choose("Clear truth", "清除真值"),
                                Icon::Close,
                                false,
                                false,
                            ),
                            |s, tx| {
                                s.experiments.input = Input::None;
                                s.experiments.edits[3] = TextEdit::default();
                                refresh(s, false);
                                tx.return_focus("experiments-xyz", tx.by_keys());
                            },
                        )
                    }),
                ),
        )
        .child(
            line()
                .child(input(s, t, 3, "experiments-xyz", "ECEF · x_m,y_m,z_m"))
                .child(action(
                    t,
                    "experiments-static",
                    l.choose("Use static ECEF (m)", "采用静态 ECEF 坐标（米）"),
                    Icon::Check,
                    false,
                    stationary,
                )),
        )
        .child(
            literal(status.clone(), UI_DETAIL, t.ink)
                .truncate()
                .help_when_truncated(status),
        );
    if matches!(e.input, Input::File(..)) {
        truth =
            truth.child(literal(l.choose(GPS_LIMITS[0], GPS_LIMITS[1]), UI_DETAIL, t.muted).wrap());
    }
    block.child(divider(t)).child(truth)
}

fn comparison_help(s: &State, t: Theme) -> El {
    let l = s.ui.language;
    let pairing = if s.experiments.input == Input::None {
        l.choose(
            "Pairing uses equal elapsed times or nearest GPS time within 1 ms. Relative differences only.",
            "录制时间要求相同，GPS 时间取 1 毫秒内最近点。只报告相对差异。",
        )
    } else {
        l.choose(
            "ENU is solution minus truth. Coverage counts matched fixes in the shared interval.",
            "ENU 为定位解减真值。覆盖率按公共区间内匹配到真值的定位数计算。",
        )
    };
    let help = icon_button(
        t, "experiments-help", l.choose("Comparison metrics and truth data", "对照指标与真值数据"),
        Icon::Info, false, false,
    )
    .help_row(pairing)
    .help_row(l.choose(
        "L1 confirmed lock · L2C CM lock · L5 Q5 pilot. Mean locked C/N₀ and RMS of used pseudorange residuals. PRN leaves PVT unchanged.",
        "L1 取确认锁定，L2C 取 CM，L5 取 Q5 导频。统计锁定通道平均载噪比与参与解算的伪距残差 RMS。PRN 筛选不影响 PVT。",
    ))
    .help_row(l.choose(
        "L1 scans grouped by best scan time (elapsed only). L2C stores peak ratios only. Height, speed and PDOP are means.",
        "L1 按组内最佳扫描时间统计，仅限录制时间。L2C 仅有峰值比。高程、速度和 PDOP 取均值。",
    ))
    .help_row("CSV · gps_week,gps_sow,x_m,y_m,z_m")
    .help_row(l.choose(GPS_LIMITS[0], GPS_LIMITS[1]));
    activate_button(help, |_, tx| tx.focus("experiments-help", true))
}

pub(super) fn error(l: Language, f: Failure) -> String {
    match f {
        Failure::Library => l
            .choose("Library or worker unavailable", "运行库或后台线程不可用")
            .into(),
        Failure::Snapshot(id) => format!(
            "#{id} · {}",
            l.choose("Snapshot unavailable or invalid", "快照缺失或无效")
        ),
        Failure::Segments(id) => format!(
            "#{id} · {}",
            l.choose(
                "L5 snapshot or indexed segments missing or invalid. Restore the matching .l5-<id> directory and retry.",
                "L5 快照或索引分段缺失或损坏。请恢复匹配的 .l5-<id> 目录后重试。"
            )
        ),
        Failure::NoGps(id) => format!(
            "#{id} · {}",
            l.choose(
                "No verified GPS time. Choose elapsed time.",
                "无可靠 GPS 时间，请切换到录制时间。"
            )
        ),
        Failure::Order(id) => format!(
            "#{id} · {}",
            l.choose("GPS times repeat or reverse", "GPS 时间重复或倒退")
        ),
        Failure::Overlap => l
            .choose(
                "No shared interval. Reset or change alignment.",
                "没有公共区间，请重置或切换对齐方式。",
            )
            .into(),
        Failure::File => l
            .choose("Cannot open truth file", "无法打开真值文件")
            .into(),
        Failure::Line(n) => format!(
            "{} {n}",
            l.choose("Invalid truth CSV at line", "真值 CSV 无效，行号")
        ),
        Failure::Interval => l
            .choose(
                "Enter 0 ≤ start < end in seconds",
                "请按秒输入，满足 0 ≤ 起点 < 终点",
            )
            .into(),
        Failure::Coordinates => l
            .choose(
                "Enter three finite ECEF coordinates in metres",
                "请输入三个有效的 ECEF 坐标，单位米",
            )
            .into(),
    }
}
pub(super) fn content(s: &State, t: Theme) -> El {
    let e = &s.experiments;
    let l = s.ui.language;
    let boxes = if e.width >= 820. {
        section_pair(
            t,
            history(s, t).w(0.).grow(1.),
            controls(s, t).w(0.).grow(1.),
        )
    } else {
        section_stack(t, [history(s, t), controls(s, t)])
    };
    let body = col()
        .min_w(0.)
        .pb(PANEL_INSET)
        .child(
            line()
                .px(PANEL_INSET)
                .py(RELATED_GAP)
                .child(section_title(
                    t,
                    Icon::Compare,
                    l.choose("Run comparison", "多运行实验对照"),
                ))
                .child(comparison_help(s, t)),
        )
        .child(section_rule(t))
        .child(boxes);
    let mut details = col().min_w(0.).px(PANEL_INSET).gap(RELATED_GAP);
    if e.prefs
        .ids
        .iter()
        .filter_map(|id| s.records.iter().find(|r| r.id == *id))
        .map(|r| r.settings.signal)
        .collect::<Vec<_>>()
        .windows(2)
        .any(|p| p[0] != p[1])
    {
        details=details.child(literal(l.choose("Compare the same GPS PRN across L1 C/A, L2C and L5. Elapsed time measures offsets from each file start. L5 uses file time only. No synchronized dual-frequency solution.","同一 GPS PRN 可跨 L1 C/A、L2C 和 L5 对照。录制时间从各文件起点计起，L5 仅支持相对时间，不进行双频联合解算。"),UI_DETAIL,t.muted).key("experiments-signal-timing").wrap());
    }
    if e.save_failed {
        details = details.child(literal(
            l.choose("Experiment preferences unavailable", "实验偏好读写失败"),
            UI_DETAIL,
            t.amber,
        ))
    }
    if e.busy {
        details = details.child(literal(
            l.choose("Preparing comparison…", "正在准备对照…"),
            UI_BODY,
            t.cyan,
        ))
    }
    if let Some(err) = e.validation {
        details = details.child(literal(error(l, err), UI_BODY, t.danger).wrap());
    }
    if let Some(err) = e.problem {
        details = details.child(
            line()
                .child(
                    literal(error(l, err), UI_BODY, t.danger)
                        .key("experiments-error")
                        .role("status")
                        .min_w(0.)
                        .grow(1.)
                        .wrap(),
                )
                .child(action(
                    t,
                    "experiments-retry",
                    l.choose("Retry analysis", "重试分析"),
                    Icon::Reset,
                    false,
                    |s| refresh(s, false),
                )),
        )
    }
    if let Some(report) = &e.report {
        let summary = col()
            .gap(GROUP_GAP)
            .child(export::publication::control(s, t, report))
            .child(summary::view(s, t, report));
        return body
            .child(section_rule(t))
            .child(details.py(PANEL_INSET).child(summary))
            .child(section_rule(t))
            .child(plots::view(s, t, report));
    }
    body.child(details)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::{Outcome, Record};
    use crate::config::Signal;
    use crate::preferences::{Language, Scheme};
    use rune::{Env, Runtime};

    fn record(id: i64, signal: Signal, rate: usize) -> Record {
        Record {
            id,
            source: Source::File {
                path: std::path::PathBuf::from(format!("synthetic-{id}.dat")),
                format: gnss_core::io::IqFormat::Int8,
            },
            settings: Settings {
                signal,
                sample_rate_hz: rate,
                ..Default::default()
            },
            outcome: Outcome::Complete,
            started_at: 0,
            samples: 1000,
            scans: 0,
            detected: true,
            message: None,
        }
    }

    #[test]
    fn comparison_translates_both_encoding_names() {
        let mut base = record(1, Signal::L1, 4_000_000);
        base.source = Source::Demo;
        let mut other = record(2, Signal::L1, 4_000_000);
        other.source = Source::File {
            path: "Settings".into(),
            format: gnss_core::io::IqFormat::RealInt8,
        };
        let changes = summary::differences(&base, &other, Language::Chinese);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].contains("模拟观测量 → Int8 仅 I 路"));
    }

    #[test]
    fn profile_only_changes_appear_in_the_correct_tracking_units() {
        use crate::config::ProfileGrid;
        for (signal, grid, expected) in [
            (
                Signal::L2c,
                ProfileGrid::WideFine,
                "CM · 61 · ±1.5 / 0.05 chip · 20 ms",
            ),
            (
                Signal::L5,
                ProfileGrid::Wide,
                "Q5 · 13 · ±2 / ⅓ chip · 1 ms",
            ),
        ] {
            let mut draft = crate::Draft::default();
            draft.select_signal(signal);
            let mut base = record(1, signal, 0);
            base.settings = draft.settings().unwrap();
            draft.cnav_switches[usize::from(signal == Signal::L5)].profile_grid = grid;
            let mut edited = record(2, signal, 0);
            edited.settings = draft.settings().unwrap();
            for language in [Language::Chinese, Language::English] {
                let changes = summary::differences(&base, &edited, language);
                assert_eq!(changes.len(), 1, "{changes:?}");
                assert!(changes[0].contains(expected));
                assert!(changes[0].contains(language.choose("Correlation profile", "相关峰采样")));
            }
        }
    }

    fn fixture(size: (f32, f32), language: Language, scheme: Scheme) -> State {
        let mut state = State {
            width: size.0,
            experiments_open: true,
            records: vec![
                record(1, Signal::L5, gnss_core::l5::FS as usize),
                record(2, Signal::L2c, 10_230_000),
            ],
            dock: Dock::Analysis,
            ..Default::default()
        };
        state.ui.language = language;
        state.ui.scheme = scheme;
        state.experiments.prefs.ids = vec![1, 2];
        state.experiments.prefs.base = Some(1);
        state.experiments.prefs.prn = Some(28);
        state.experiments.report = Some(Arc::new(report::Report {
            truth: None,
            gps_bounds: None,
            window: [0., 1.],
            rows: vec![
                report::Row {
                    index: Some(indexed::Window {
                        archive: 42,
                        end: gnss_core::l5::FS,
                        step: gnss_core::l5::FS / 5,
                        rate: gnss_core::l5::FS,
                        v01: true,
                    }),
                    stats: [Some(1.0); report::STATS],
                    ..Default::default()
                },
                report::Row::default(),
            ],
            prns: [5u8, 28].into_iter().collect(),
            origin: None,
            ranges: [None; report::PLOTS],
        }));
        state
    }

    #[test]
    fn comparison_pages_and_whole_run_rows_follow_the_filter() {
        let size = (1568., 900.);
        let mut s = fixture(size, Language::English, Scheme::Dark);
        s.records
            .extend((3..=7).map(|id| record(id, Signal::L1, 4_000_000)));
        let mut rt = Runtime::new(s, crate::workbench::view, size, Env::default());
        rt.frame(0.2);
        let click = |rt: &mut Runtime<State>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.2);
        };
        assert!(rt.find("experiments-run-6").is_none());
        click(&mut rt, "experiments-next");
        assert!(rt.find("experiments-run-6").is_some());
        assert!(rt.find("experiments-run-1").is_none());
        click(&mut rt, "experiments-filter-l1");
        for key in [
            "experiments-next",
            "experiments-prev",
            "experiments-clear",
            "experiments-run-1",
        ] {
            assert!(rt.find(key).is_none(), "{key}");
        }
        let row = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("experiments-run-3"))
            .unwrap();
        assert!(row.rect[2] > 240. && row.focusable);
        click(&mut rt, "experiments-run-3");
        assert_eq!(rt.state.experiments.prefs.ids, [1, 2, 3]);
        click(&mut rt, "experiments-run-3");
        assert_eq!(rt.state.experiments.prefs.ids, [1, 2]);
    }

    #[test]
    fn comparison_keyboard_can_page_remove_and_clear_truth_at_the_limit() {
        use rune::{Key, KeyEvent};
        let size = (1568., 900.);
        let mut s = fixture(size, Language::English, Scheme::Dark);
        s.records
            .extend((3..=9).map(|id| record(id, Signal::L1, 4_000_000)));
        s.experiments.prefs.ids = (1..=8).collect();
        s.experiments.report = None;
        s.experiments.input = Input::Static([1., 2., 3.]);
        let mut rt = Runtime::new(s, crate::workbench::view, size, Env::default());
        rt.frame(0.2);
        let activate = |rt: &mut Runtime<State>, target: &'static str, key: Key| {
            rt.update(move |_, tx| tx.focus(target, true));
            rt.frame(0.2);
            assert_eq!(rt.presented_focus_key(), Some(target));
            let event = KeyEvent {
                key,
                mods: Default::default(),
            };
            rt.key(event.clone());
            rt.key_up(event);
            rt.frame(0.2);
            assert!(!rt.state.transport.playing);
        };
        activate(&mut rt, "experiments-next", Key::Enter);
        assert_eq!(rt.presented_focus_key(), Some("experiments-prev"));
        let enabled = |rt: &Runtime<State>| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some("experiments-run-9"))
                .unwrap()
                .focusable
        };
        assert!(!enabled(&rt));
        activate(&mut rt, "experiments-remove-7", Key::Text(" ".into()));
        assert_eq!(rt.presented_focus_key(), Some("experiments-remove-8"));
        assert!(enabled(&rt));
        activate(&mut rt, "experiments-run-9", Key::Enter);
        assert_eq!(rt.state.experiments.prefs.ids, [1, 2, 3, 4, 5, 6, 8, 9]);
        activate(&mut rt, "experiments-prev", Key::Text(" ".into()));
        assert_eq!(rt.presented_focus_key(), Some("experiments-next"));
        activate(&mut rt, "experiments-clear", Key::Enter);
        assert_eq!(rt.presented_focus_key(), Some("experiments-xyz"));
        assert!(rt.find("experiments-clear").is_none());
        assert!(rt.state.experiments.input == Input::None);
    }

    #[test]
    fn comparison_page_keeps_chips_focusable_and_l5_file_time_only() {
        for size in [(540., 520.), (1568., 900.)] {
            for language in [Language::English, Language::Chinese] {
                for scheme in [Scheme::Light, Scheme::Dark] {
                    let zh = language == Language::Chinese;
                    let mut rt = Runtime::new(
                        fixture(size, language, scheme),
                        crate::workbench::view,
                        size,
                        Env::default(),
                    );
                    // The first layout reports the scroll pane's actual width.
                    rt.frame(0.2);
                    rt.frame(0.2);
                    let elements = rt.elements();
                    let find = |key: &str| {
                        elements
                            .iter()
                            .find(|e| e.key.as_deref() == Some(key))
                            .unwrap_or_else(|| panic!("missing {key} at {size:?}"))
                    };
                    assert!(
                        elements.iter().any(|e| {
                            e.text.as_deref()
                                == Some(if zh {
                                    "多运行实验对照"
                                } else {
                                    "Run comparison"
                                })
                        }),
                        "missing page title"
                    );
                    for key in ["experiments-filter-all", "experiments-filter-l5"] {
                        let chip = find(key);
                        assert!(chip.focusable, "{key} focusable at {size:?}");
                        assert_eq!(chip.radius, CONTROL_RADIUS, "{key}");
                    }
                    let export = find("experiments-report-export");
                    assert!(export.focusable && !export.text_cut);
                    for kind in ["unknown", "recorded", "synthetic"] {
                        let chip = find(&format!("experiments-origin-1-{kind}"));
                        assert!(chip.focusable && !chip.text_cut);
                    }
                    let basis = find("experiments-time-readout");
                    assert!(!basis.focusable && basis.role != "radio");
                    assert!(elements.iter().any(|e| e.path.starts_with(&basis.path)
                        && e.text.as_deref()
                            == Some(language.choose("Elapsed · s", "录制时间 · s"))
                        && !e.text_cut));
                    assert!(!elements.iter().any(|e| matches!(
                        e.key.as_deref(),
                        Some("experiments-time" | "experiments-gps" | "experiments-elapsed")
                    )));
                    let first = find("experiments-columns-1");
                    let second = find("experiments-columns-2");
                    if size.0 == 540. {
                        assert!(second.rect[1] > find("experiments-stat-1-16").rect[1]);
                    } else {
                        assert!(
                            second.rect[0] > first.rect[0],
                            "{:?} {:?}",
                            first.rect,
                            second.rect
                        );
                        assert_eq!(second.rect[1], first.rect[1]);
                        for i in 0..report::STATS {
                            let y = |id| find(&format!("experiments-stat-{id}-{i}")).rect[1];
                            assert_eq!(y(1), y(2));
                        }
                    }
                    for id in [1, 2] {
                        let head = find(&format!("experiments-columns-{id}"));
                        let row = |i| find(&format!("experiments-stat-{id}-{i}"));
                        assert_ne!(row(0).fill, row(1).fill);
                        for i in 0..report::STATS {
                            let item = row(i);
                            assert_eq!((item.rect[0], item.rect[2]), (head.rect[0], head.rect[2]));
                            assert!(
                                !elements
                                    .iter()
                                    .any(|e| e.path.starts_with(&item.path) && e.text_cut)
                            );
                        }
                    }
                    let only = find("l5-relative-only");
                    assert!(
                        only.text.as_deref().is_some_and(|t| t.contains(if zh {
                            "仅按录制时间"
                        } else {
                            "No shared clock"
                        })),
                        "missing L5 alignment note at {size:?}"
                    );
                    assert!(!only.text_cut);
                    let note = find("experiments-v01-1");
                    assert!(!note.text_cut && note.text.as_deref().unwrap().contains("V01"));
                    assert!(
                        !elements
                            .iter()
                            .any(|e| e.key.as_deref() == Some("experiments-v01-2"))
                    );
                    let prn = find("experiments-prn-28");
                    for key in ["experiments-component-cm", "experiments-component-cm-cl"] {
                        let help = find(key).help.as_deref().unwrap();
                        assert!(help.contains(language.choose("CL C/N₀", "CL 载噪比")));
                    }
                    assert!(prn.focusable, "PRN chip focusable at {size:?}");
                    assert_eq!(prn.radius, CONTROL_RADIUS, "PRN chip radius at {size:?}");
                    assert_ne!(
                        prn.fill,
                        find("experiments-prn-5").fill,
                        "selected PRN chip differs from others at {size:?}"
                    );
                    let (x, y) = rt.find("experiments-help").unwrap();
                    rt.pointer_move(x, y);
                    rt.frame(0.02);
                    rt.frame(0.4);
                    let help = find("experiments-help").help.as_deref().unwrap();
                    assert_eq!(rt.help_tooltip().map(|(text, _)| text), Some(help));
                    rt.pointer_leave();
                    rt.frame(0.02);
                    assert!(rt.help_tooltip().is_none());
                    rt.update(|_, tx| tx.focus("experiments-filter-l5", true));
                    rt.frame(0.02);
                    assert!(rt.elements().iter().any(|node| {
                        node.key.as_deref() == Some("experiments-filter-l5") && node.focus_visible
                    }));
                }
            }
        }
    }

    #[test]
    fn comparison_only_updates_the_filter_or_time_basis_on_confirmation() {
        use rune::{Key, KeyEvent};
        let size = (540., 520.);
        let mut s = fixture(size, Language::English, Scheme::Dark);
        s.records[0] = record(1, Signal::L1, 4_000_000);
        s.experiments.report = None;
        let mut rt = Runtime::new(s, crate::workbench::view, size, Env::new(true, 2.));
        rt.on_key = Some(crate::actions::on_key);
        rt.set_full_keyboard_access(true);
        rt.frame(0.25);
        let send = |rt: &mut Runtime<State>, key| {
            let event = KeyEvent {
                key,
                mods: Default::default(),
            };
            rt.key(event.clone());
            rt.key_up(event);
            rt.frame(0.25);
        };
        rt.update(|_, tx| tx.focus("experiments-filter-all", true));
        rt.frame(0.25);
        send(&mut rt, Key::End);
        assert_eq!(rt.presented_focus_key(), Some("experiments-filter-l5"));
        assert_eq!(rt.state.experiments.signal_filter, None);
        send(&mut rt, Key::Text(" ".into()));
        assert_eq!(rt.state.experiments.signal_filter, Some(Signal::L5));
        assert!(rt.find("experiments-gps").is_some());
        send(&mut rt, Key::Tab);
        assert_eq!(rt.presented_focus_key(), Some("experiments-search"));
        rt.update(|_, tx| tx.focus("experiments-elapsed", true));
        rt.frame(0.25);
        send(&mut rt, Key::Right);
        assert_eq!(rt.presented_focus_key(), Some("experiments-gps"));
        assert!(!rt.state.experiments.prefs.gps);
        send(&mut rt, Key::Enter);
        assert!(rt.state.experiments.prefs.gps);
        assert_eq!(rt.state.experiments.prefs.ids, [1, 2]);
        assert!(!rt.state.transport.playing);
    }

    #[test]
    fn compact_comparison_page_still_reaches_a_new_run() {
        let mut rt = Runtime::new(
            fixture((540., 520.), Language::English, Scheme::Dark),
            crate::workbench::view,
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
}

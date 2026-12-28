use super::*;
use crate::config::Field;

pub(super) fn differences(a: &Record, b: &Record, l: Language) -> Vec<String> {
    let mut out = vec![];
    let mut compare = |label: &str, x: String, y: String, unit: &str| {
        if x != y {
            out.push(format!("{label}  {x} → {y} {unit}"))
        }
    };
    let (x, y) = (a.settings.resolved(), b.settings.resolved());
    if x.l1ca() && y.l1ca() {
        let source = |s: crate::Settings| {
            let mode = s.week_mode().title(l);
            match s.recording_time {
                Some(crate::config::RecordingTime::Date(date)) => format!("{mode} · {date}"),
                Some(crate::config::RecordingTime::Utc(time)) => format!("{mode} · UTC {time}"),
                Some(crate::config::RecordingTime::UtcLockTime(time)) => {
                    format!("{mode} · UTC_LOCK_TIME {time}")
                }
                Some(crate::config::RecordingTime::Conflict) => {
                    format!("{mode} · {}", l.choose("Week conflict", "周号冲突"))
                }
                None => mode.into(),
            }
        };
        compare(
            l.choose("Week source", "周号来源"),
            source(x),
            source(y),
            "",
        );
    }
    if x.l5() && y.l5() {
        compare(
            l.choose("L5 health", "L5 健康检查"),
            x.l5_health_policy.title(l).into(),
            y.l5_health_policy.title(l).into(),
            "",
        );
    }
    compare(
        l.choose("Signal", "信号"),
        x.signal.title().into(),
        y.signal.title().into(),
        "",
    );
    compare(
        l.choose("Encoding", "编码"),
        i18n::translated(l, a.source.format()),
        i18n::translated(l, b.source.format()),
        "",
    );
    compare(
        l.choose("Correlation profile", "相关峰采样"),
        x.profile_grid.detail(x.signal, l),
        y.profile_grid.detail(y.signal, l),
        "",
    );
    for f in Field::ALL {
        let (_, mut title, unit) = f.info();
        if (Field::QUALITY.contains(&f)
            || matches!(
                f,
                Field::CodeGain
                    | Field::CarrierGain
                    | Field::TapRadius
                    | Field::Coherence
                    | Field::Confirmation
                    | Field::LossPeriods
            ))
            && !(x.cnav() && y.cnav())
        {
            continue;
        }
        if x.cnav() && y.cnav() {
            if !Field::CNAV.contains(&f) {
                continue;
            }
            if x.signal == y.signal {
                title = f.title(x.signal);
            }
        }
        compare(&i18n::translated(l, title), x.value(f), y.value(f), unit);
    }
    let on = |b| {
        if b {
            l.choose("On", "开")
        } else {
            l.choose("Off", "关")
        }
        .to_owned()
    };
    for (title, u, v) in [
        (
            l.choose("Carrier smoothing", "载波平滑"),
            x.enable_carrier_smoothing,
            y.enable_carrier_smoothing,
        ),
        ("Kalman", x.enable_kalman, y.enable_kalman),
        (
            l.choose("Integer ms ambiguity", "整毫秒模糊度"),
            x.enable_integer_ms_ambiguity_resolution,
            y.enable_integer_ms_ambiguity_resolution,
        ),
        ("RAIM", x.enable_raim, y.enable_raim),
        (
            l.choose("Mean Doppler", "多普勒平均"),
            x.average_doppler_over_pvt_epoch,
            y.average_doppler_over_pvt_epoch,
        ),
        (
            l.choose("Carrier aiding", "载波辅助"),
            x.carrier_aiding,
            y.carrier_aiding,
        ),
        (
            l.choose("Parallel acquisition", "并行捕获"),
            x.parallel_acquisition,
            y.parallel_acquisition,
        ),
        (
            l.choose("Parallel tracking", "并行跟踪"),
            x.parallel_tracking,
            y.parallel_tracking,
        ),
        (
            l.choose("Local NAV", "同目录导航文件"),
            x.auto_discover_colocated_nav,
            y.auto_discover_colocated_nav,
        ),
        (
            l.choose("RINEX environment", "RINEX 环境变量"),
            x.use_rinex_nav_environment,
            y.use_rinex_nav_environment,
        ),
    ] {
        compare(title, on(u), on(v), "")
    }
    let pos = |p: Option<[f64; 3]>| {
        p.map_or_else(|| "—".into(), |[a, b, c]| format!("{a}°, {b}°, {c} m"))
    };
    compare(
        l.choose("Initial LLA", "初始经纬高"),
        pos(x.initial_position_lla_deg_m),
        pos(y.initial_position_lla_deg_m),
        "",
    );
    out
}

fn file_origin(s: &State, t: Theme, id: i64) -> El {
    let l = s.ui.language;
    let help = l.choose(
        "Label this file in the HTML report. The declaration lasts until removal or restart. The saved run stays unchanged.",
        "为 HTML 报告声明文件来源。移除运行或重启后清除声明，已保存的运行保持不变。",
    );
    let origins = line().flex_wrap().child(literal(
        l.choose("File origin", "文件来源"),
        UI_DETAIL,
        t.muted,
    ));
    let group = format!("experiments-origin-{id}");
    let mut choices = segment_bar(t)
        .key(group.clone())
        .role("radiogroup")
        .label(format!("{} #{id}", l.choose("File origin", "文件来源")))
        .flex_wrap();
    for (value, key, title) in [
        (None, "unknown", l.choose("Unknown", "未核实")),
        (
            Some(FileOrigin::Recorded),
            "recorded",
            l.choose("Recorded", "实录"),
        ),
        (
            Some(FileOrigin::Synthetic),
            "synthetic",
            l.choose("Synthetic", "仿真"),
        ),
    ] {
        let active = s.experiments.prefs.declared.get(&id).copied() == value;
        let button = text_segment(t, &group, format!("{group}-{key}"), title, active)
            .role("radio")
            .help(help);
        choices = choices.child(activate_choice(button, move |s, _| {
            let origins = &mut s.experiments.prefs.declared;
            if let Some(value) = value {
                origins.insert(id, value);
            } else {
                origins.remove(&id);
            }
            s.paper.close();
        }));
    }
    origins.child(choices)
}

fn table(s: &State, t: Theme, r: &report::Report, i: usize, base: usize) -> (El, El) {
    let e = &s.experiments;
    let l = s.ui.language;
    let id = e.prefs.ids[i];
    let a = &r.rows[i];
    let rec = |id: i64| s.records.iter().find(|r| r.id == id);
    let Some(record) = rec(id) else {
        return (col(), col());
    };
    let heading = format!("#{id}  {}", name(s, record));
    let mut block = col().min_w(0.).gap(ITEM_GAP).child(
        line()
            .child(dot(plots::ink(i, t)))
            .child(
                literal(heading.clone(), SECTION, t.ink)
                    .min_w(0.)
                    .grow(1.)
                    .truncate()
                    .help_when_truncated(heading),
            )
            .children((i == base).then(|| literal(l.choose("Baseline", "基线"), MONO, t.muted))),
    );
    if a.simulated || matches!(record.source, Source::Demo) {
        block = block.child(literal(
            l.choose("Simulated observations", "模拟观测"),
            UI_DETAIL,
            t.amber,
        ))
    } else if matches!(record.source, Source::File { .. }) {
        block = block.child(file_origin(s, t, id))
    } else {
        block = block.child(literal(
            l.choose("Synthetic IQ", "合成 IQ"),
            UI_DETAIL,
            t.amber,
        ))
    }
    let paired = if e.input == Input::None {
        l.choose("Paired fixes", "配对定位")
    } else {
        l.choose("Truth coverage", "真值覆盖")
    };
    let pct = if a.fixes == 0 {
        "—".to_owned()
    } else {
        format!("{:.1}%", 100. * a.matched as f64 / a.fixes as f64)
    };
    if let Some(index) = a.index {
        let policy = record.settings.l5_health_policy;
        block = block.child(
            literal(
                policy.description(l),
                UI_DETAIL,
                if policy.strict() { t.muted } else { t.amber },
            )
            .wrap(),
        );
        if index.v01 {
            block = block.child(l2c_view::v01_notice(s, t).key(format!("experiments-v01-{id}")));
        }
        let coverage = if r.static_reference().is_some() && a.fixes > 0 {
            format!("{paired}  {}/{}  ·  {pct}", a.matched, a.fixes)
        } else {
            l.choose(
                "L5 · File time only, no GPS pairing",
                "L5 · 仅录制时间，无 GPS 配对",
            )
            .to_owned()
        };
        block = block
            .child(literal(coverage, UI_DETAIL, t.muted).wrap())
            .child(
                literal(
                    format!(
                        "{}  {}",
                        l.choose("Published epochs · interval", "区间发布历元"),
                        a.publications
                    ),
                    UI_DETAIL,
                    t.muted,
                )
                .key(format!("experiments-l5-epochs-{id}"))
                .wrap(),
            );
    } else {
        let coverage = if e.input == Input::None && r.rows[base].index.is_some() {
            l.choose("No pairing with L5 baseline", "不与 L5 基线配对")
                .to_owned()
        } else {
            format!("{paired}  {}/{}  ·  {pct}", a.matched, a.fixes)
        };
        block = block
            .child(literal(coverage, UI_DETAIL, t.muted).wrap())
            .child(literal(
                format!(
                    "{}  {}/{}",
                    l.choose("GPS-tagged fixes · full run", "带 GPS 时标的定位 · 全程"),
                    a.timed,
                    a.total
                ),
                UI_DETAIL,
                t.muted,
            ));
    }
    let delta_cell = |cell: El| cell.min_w(84.).align(rune::Align::End);
    let header = table_header(t)
        .key(format!("experiments-columns-{id}"))
        .gap(ITEM_GAP)
        .px(ITEM_GAP)
        .child(literal(l.choose("Metric", "指标"), UI_DETAIL, t.muted).grow(1.))
        .child(literal(l.choose("Value", "读数"), UI_DETAIL, t.muted))
        .children((i != base).then(|| {
            delta_cell(literal(
                format!("Δ #{}", e.prefs.ids[base]),
                UI_DETAIL,
                t.muted,
            ))
        }));
    let mut metrics = col()
        .role("table")
        .label(format!("{} #{id}", l.choose("Run statistics", "运行统计")))
        .gap(ITEM_GAP)
        .child(header);
    let labels = statistic_labels(l);
    for (k, title) in labels.into_iter().enumerate() {
        if matches!(k, 3 | 6 | 11 | 15) {
            metrics = metrics.child(divider(t))
        }
        if k == 11 {
            metrics = metrics.child(literal(
                if e.input == Input::None {
                    l.choose("Relative to baseline", "相对基线")
                } else {
                    l.choose("Truth error", "真值误差")
                },
                UI_DETAIL,
                t.muted,
            ))
        }
        let n = if matches!(k, 0 | 1 | 6 | 15 | 16) {
            0
        } else {
            3
        };
        let value = a.stats[k];
        let diff = value.zip(r.rows[base].stats[k]);
        let mut item = line()
            .role("row")
            .key(format!("experiments-stat-{id}-{k}"))
            .min_h(22.)
            .px(ITEM_GAP)
            .fill(row_fill(t, false, k))
            .child(literal(title, UI_DETAIL, t.muted).grow(1.).min_w(0.).wrap())
            .child(literal(
                value.map_or_else(|| "—".into(), |x| format!("{x:.n$}")),
                MONO,
                t.ink,
            ));
        if i != base {
            item = item.child(delta_cell(literal(
                diff.map_or_else(|| "—".into(), |(x, y)| format!("{:+.n$}", x - y)),
                MONO,
                t.muted,
            )))
        }
        metrics = metrics.child(item);
    }
    let mut body = col().min_w(0.).gap(ITEM_GAP).child(metrics);
    if i != base
        && let Some(b) = rec(e.prefs.ids[base])
    {
        let changes = differences(b, record, l);
        body = body.child(divider(t)).child(literal(
            l.choose("Settings · baseline → run", "参数 · 基线 → 运行"),
            UI_BODY,
            t.ink,
        ));
        if changes.is_empty() {
            body = body.child(literal(
                l.choose("Identical settings", "参数一致"),
                UI_DETAIL,
                t.muted,
            ))
        }
        for v in changes {
            body = body.child(literal(v, UI_DETAIL, t.muted).wrap())
        }
    }
    (block, body)
}

pub(in super::super) fn statistic_labels(l: Language) -> [&'static str; report::STATS] {
    [
        l.choose("Stored scans", "记录扫描数"),
        l.choose("Detected groups", "检出组数"),
        l.choose("Max peak ratio", "最大峰值比"),
        l.choose("Mean locks", "平均锁定数"),
        "C/N₀ · dB-Hz",
        l.choose("Residual RMS · m", "残差 RMS · m"),
        l.choose("Fixes", "定位数"),
        l.choose("Fix rate · %", "定位率 · %"),
        l.choose("Height · m", "高程 · m"),
        l.choose("Speed · m/s", "速度 · m/s"),
        "PDOP",
        "E RMS · m",
        "N RMS · m",
        "U RMS · m",
        "3D RMS · m",
        l.choose("Residuals · n", "残差数"),
        "C/N₀ · n",
    ]
}

pub(super) fn view(s: &State, t: Theme, r: &report::Report) -> El {
    let e = &s.experiments;
    let l = s.ui.language;
    let p = &e.prefs;
    let base = p.ids.iter().position(|id| Some(*id) == p.base).unwrap_or(0);
    let [a, b] = r.window;
    let mode = if p.gps {
        "GPS"
    } else {
        l.choose("Elapsed", "录制时间")
    };
    let mut interval = line()
        .gap(RELATED_GAP)
        .flex_wrap()
        .child(literal(format!("{mode}  {a:.6} – {b:.6} s"), SECTION, t.ink).wrap());
    if r.rows.len() > 1 {
        interval = interval.child(literal(
            l.choose("Δ is run minus baseline.", "Δ 为当前运行减基线。"),
            UI_DETAIL,
            t.muted,
        ));
    }
    let mut head = col().gap(RELATED_GAP).child(interval);
    let mut prns = line()
        .flex_wrap()
        .focus_group()
        .role("radiogroup")
        .label(l.choose("Channel metrics", "通道指标"))
        .child(literal(
            l.choose("Channel metrics", "通道指标"),
            UI_DETAIL,
            t.muted,
        ));
    for prn in std::iter::once(None).chain(r.prns.iter().copied().map(Some)) {
        let title = prn.map_or_else(
            || l.choose("All", "全部").to_owned(),
            |n| format!("G{n:02}"),
        );
        let picked = prn == p.prn;
        let button = choice_chip(t, picked)
            .key(format!("experiments-prn-{}", prn.unwrap_or(0)))
            .role("radio")
            .focus_selected(picked)
            .label(&title)
            .help(&title)
            .child(literal(title, MONO, if picked { t.ink } else { t.muted }));
        prns = prns.child(activate_choice(button, move |s, _| {
            s.experiments.prefs.prn = prn;
            refresh(s, true)
        }));
    }
    head = head.child(prns);
    if s.records
        .iter()
        .any(|record| p.ids.contains(&record.id) && record.settings.signal == Signal::L2c)
    {
        let help = l.choose(
            "Filter L2C channel metrics by recorded lock flags. No separate CL C/N₀ or PVT recomputation.",
            "按已记录的锁定标志筛选 L2C 通道指标。没有单独的 CL 载噪比，也不重新解算 PVT。",
        );
        let components = line().flex_wrap().child(literal(
            l.choose("L2C channel filter", "L2C 通道筛选"),
            UI_DETAIL,
            t.muted,
        ));
        let mut choices = segment_bar(t)
            .key("experiments-component")
            .role("radiogroup")
            .label(l.choose("L2C channel filter", "L2C 通道筛选"))
            .flex_wrap();
        for (require, key, title) in [
            (false, "cm", l.choose("CM tracking", "CM 跟踪")),
            (true, "cm-cl", l.choose("CM + CL locked", "CM + CL 均锁定")),
        ] {
            let active = p.require_cl == require;
            let button = text_segment(
                t,
                "experiments-component",
                format!("experiments-component-{key}"),
                title,
                active,
            )
            .role("radio")
            .help(help);
            choices = choices.child(activate_choice(button, move |s, _| {
                s.experiments.prefs.require_cl = require;
                refresh(s, false)
            }));
        }
        head = head.child(components.child(choices));
    }
    let (alignment, ink) = if p.gps {
        (
            l.choose(
                "Fix rate and statistics cover GPS-tagged epochs only.",
                "定位率与统计仅覆盖有 GPS 时标的历元。",
            ),
            t.amber,
        )
    } else {
        let mut sources = p
            .ids
            .iter()
            .filter_map(|id| s.records.iter().find(|r| r.id == *id))
            .map(|r| {
                (
                    crate::projects::Recording::of(&r.source),
                    r.settings.sample_rate_hz,
                )
            });
        let first = sources.next();
        if sources.all(|source| Some(&source) == first.as_ref()) {
            (
                l.choose(
                    "Shared recording interval from sample zero.",
                    "同一录制的公共区间，从样本零起算。",
                ),
                t.muted,
            )
        } else {
            (l.choose("Different sources or sample rates. Elapsed alignment compares offsets from each start only.","录制或采样率不同，仅按各自起点后的相对时间对齐。"), t.amber)
        }
    };
    head = head.child(literal(alignment, UI_DETAIL, ink).wrap());
    // Reserve space for each metric label and two right-aligned numeric columns.
    const MIN_TABLE: f32 = 304.;
    let room = e.width - 2. * PANEL_INSET;
    let cols = ((room + RELATED_GAP) / (MIN_TABLE + RELATED_GAP))
        .floor()
        .clamp(1., 3.) as usize;
    let mut tables = col().gap(RELATED_GAP);
    for start in (0..r.rows.len()).step_by(cols) {
        // Policy and archive notices can wrap. Share their row height so a
        // metric lines up with the same metric in the neighbouring runs.
        let (details, metrics): (Vec<_>, Vec<_>) = (start..(start + cols).min(r.rows.len()))
            .map(|i| table(s, t, r, i, base))
            .unzip();
        let group = panel()
            .equal_columns(details.len())
            .gaps(ITEM_GAP, RELATED_GAP + 2. * PANEL_INSET)
            .children(details)
            .children(metrics);
        tables = tables.child(group)
    }
    col().gap(GROUP_GAP).child(head).child(tables)
}

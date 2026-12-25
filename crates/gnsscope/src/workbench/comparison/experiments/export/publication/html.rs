use super::*;

const KEYS: [&str; report::STATS] = [
    "stored_scans",
    "detected_groups",
    "max_peak_ratio",
    "mean_locks",
    "cn0_mean_dbhz",
    "residual_rms_m",
    "fixes",
    "fix_rate_percent",
    "mean_height_m",
    "mean_speed_mps",
    "mean_pdop",
    "east_rms_m",
    "north_rms_m",
    "up_rms_m",
    "rms_3d_m",
    "residual_count",
    "cn0_count",
];

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// These are inert data blocks. Escape '<' even in JSON strings so a recording
// name can never close a block or introduce HTML.
fn block(value: &impl Serialize) -> io::Result<String> {
    Ok(serde_json::to_string(value)?.replace('<', "\\u003c"))
}

fn results(recipe: &Recipe, p: &Prefs, r: &Report, runs: &[Identity], plots: &[Plot]) -> Value {
    let baseline_l5 = r.truth.is_none()
        && r.rows
            .iter()
            .zip(&p.ids)
            .any(|(row, &id)| Some(id) == p.base && row.index.is_some());
    let rows: Vec<_> = r
        .rows
        .iter()
        .zip(runs)
        .zip(&recipe.runs)
        .map(|((row, run), key)| {
            let mut info = run.metadata();
            info["declared_origin"] = json!(key.declared_origin);
            if !row.snapshot.defaulted_settings.is_empty() {
                info["defaulted_settings"] = json!(row.snapshot.defaulted_settings);
            }
            let stats: serde_json::Map<_, _> = KEYS
                .iter()
                .zip(row.stats)
                .map(|(&k, v)| (k.to_owned(), json!(v)))
                .collect();
            info["statistics"] = Value::Object(stats);
            info["epochs"] = json!(row.publications.max(row.raw.len()));
            info["matched_fixes"] = json!(
                (!baseline_l5
                    && (row.index.is_none() || (r.static_reference().is_some() && row.fixes > 0)))
                    .then_some(row.matched)
            );
            info["full_run_fixes"] = json!(row.index.is_none().then_some(row.total));
            info["full_run_timed_fixes"] = json!(row.index.is_none().then_some(row.timed));
            info["l5_archive"] = json!(row.index.map(|i| if i.v01 { "V01" } else { "V02" }));
            info
        })
        .collect();
    let figures: Vec<_> = plots
        .iter()
        .enumerate()
        .map(|(k, plot)| {
            let (x, y) = units(k, p);
            json!({"metric":METRICS[k].0,"x_unit":x,"y_unit":y,"series":plot.coverage})
        })
        .collect();
    json!({"time_basis":clock(p),"common_window_s":r.window,"gps_week_sow_bounds":r.gps_bounds,
        "trajectory_origin_ecef_m":r.origin,"static_reference_ecef_m":r.static_reference(),
        "max_interpolation_gap_s":matches!(r.truth, Some(truth::Truth::Dynamic(_))).then_some(truth::GAP),
        "runs":rows,"figures":figures})
}

pub(super) fn render(
    out: &mut dyn Write,
    recipe: &Recipe,
    p: &Prefs,
    r: &Report,
    runs: &[Identity],
    plots: [Plot; PLOTS],
    cancel: &AtomicBool,
) -> io::Result<()> {
    let l = recipe.language;
    let title = l.choose("Experiment report", "实验对照报告");
    let lang = l.choose("en", "zh-Hans");
    let header = format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>GNSScope · {title}</title>\n{RECIPE}{}</script>\n",
        block(recipe)?
    );
    if header.len() as u64 > HEADER_LIMIT {
        return Err(io::Error::other("Experiment recipe too large"));
    }
    out.write_all(header.as_bytes())?;
    let data = results(recipe, p, r, runs, &plots);
    writeln!(
        out,
        "<script type=\"application/json\" id=\"gnsscope-results\">{}</script>",
        block(&data)?
    )?;
    writeln!(
        out,
        "<style>{}</style></head><body><main><header><div>GNSScope · v{VERSION}</div><h1>{title}</h1>",
        include_str!("style.css")
    )?;
    let time = if let Some([(wa, a), (wb, b)]) = r.gps_bounds {
        format!("GPS · W{wa} + {a} s – W{wb} + {b} s")
    } else {
        format!(
            "{} · {} – {} s",
            l.choose("Elapsed", "录制时间"),
            r.window[0],
            r.window[1]
        )
    };
    let prn = p.prn.map_or_else(
        || l.choose("All PRNs", "全部卫星").into(),
        |prn| format!("G{prn:02}"),
    );
    writeln!(
        out,
        "<p>{time} · {} #{} · {prn}</p></header>",
        if r.truth.is_some() {
            l.choose("Selected baseline", "选定基线")
        } else {
            l.choose("Baseline", "基线")
        },
        recipe.baseline_id
    )?;
    writeln!(
        out,
        "<p>{}</p>",
        if p.gps {
            l.choose(
                "Only epochs with verified GPS week and seconds of week enter the common interval.",
                "公共区间仅计入具有可靠 GPS 周和周内秒的历元。",
            )
        } else {
            l.choose("Elapsed time starts at sample zero in each file. Equal offsets do not establish a shared clock.", "录制时间从各文件的样本零起算。相同时间偏移不能证明共钟。")
        }
    )?;
    let comparison = match &recipe.reference {
        Reference::Baseline => l.choose("Baseline differences", "相对基线差值"),
        Reference::Static { .. } => l.choose("Error against static truth", "静态真值误差"),
        Reference::Trajectory { .. } => l.choose("Error against trajectory truth", "动态真值误差"),
    };
    write!(out, "<section><h2>{comparison}</h2><p>")?;
    match &recipe.reference {
        Reference::Baseline => write!(out, "{}", l.choose("ENU measures solution minus baseline. Pairing uses equal elapsed times or the nearest GPS time within 1 ms. These differences cannot establish absolute accuracy.", "ENU 为定位解减基线。录制时间取相同时刻，GPS 时间取 1 毫秒内最近点。相对差值不能说明绝对精度。"))?,
        Reference::Static { ecef_m: [x,y,z] } => write!(out, "{} · WGS84 ECEF ({}, {}, {}) m", l.choose("Solution minus supplied independent reference", "定位解减用户提供的独立真值"), x.0, y.0, z.0)?,
        Reference::Trajectory { rows, points_sha256 } => write!(out, "{}<br>{rows} {} · SHA-256 <code>{points_sha256}</code>", l.choose("Each error is the solution minus the supplied trajectory at the same GPS time. Linear interpolation in WGS84 ECEF is limited to gaps of 2 s or less, with no extrapolation.", "误差为定位解减同一 GPS 时刻的轨迹真值。仅在间隔不超过 2 秒时对 WGS84 ECEF 坐标做线性插值，不外推。"),l.choose("trajectory points", "个轨迹点"))?,
    }
    writeln!(out, "</p></section>")?;
    if r.rows
        .iter()
        .all(|row| row.raw.is_empty() && row.publications == 0)
    {
        writeln!(
            out,
            "<p class=\"warning\">{}</p>",
            l.choose(
                "The common interval contains no saved epochs.",
                "公共区间内没有已保存的历元。"
            )
        )?;
    }
    if r.rows.iter().any(|row| row.index.is_some()) {
        writeln!(out, "<p>{}</p>", l.choose("L5 uses elapsed time only. Only static truth supports L5 position errors. L5 runs cannot be paired with a baseline.", "L5 仅按录制时间对齐，仅支持静态真值误差，不与基线配对。"))?;
        for run in runs
            .iter()
            .filter(|r| r.settings.l5() && !r.settings.l5_health_policy.strict())
        {
            writeln!(
                out,
                "<p class=\"warning\">#{} · {}</p>",
                run.id.unwrap_or_default(),
                run.settings.l5_health_policy.description(l)
            )?;
        }
    }
    if r.rows.iter().any(|row| row.index.is_some_and(|i| i.v01)) {
        writeln!(out, "<p class=\"warning\">{}</p>", l.choose("L5 V01 has no payload checksums. Confirm measurements against an independent copy.", "L5 V01 缺少载荷校验和，请用独立副本核对测量值。"))?;
    }
    writeln!(
        out,
        "<h2>{}</h2><div class=\"scroll\"><table class=\"sources\"><thead><tr><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th><th>{}</th></tr></thead><tbody>",
        l.choose("Sources and coverage", "来源与覆盖"),
        l.choose("Run", "运行"),
        l.choose("Source", "来源"),
        l.choose("Signal", "信号"),
        l.choose("Epochs", "历元数"),
        l.choose("Matched / fixes", "匹配数 / 定位数"),
        l.choose(
            "GPS-tagged / all fixes · full run",
            "带 GPS 时标 / 全程定位数"
        )
    )?;
    let show = |v: &Value| v.as_f64().map_or_else(|| "—".into(), |n| n.to_string());
    for (i, run) in runs.iter().enumerate() {
        let row = &data["runs"][i];
        let kind = match (run.provenance(), recipe.runs[i].declared_origin) {
            ("simulated", _) => l.choose("Simulated observations", "模拟观测"),
            ("synthetic_iq", _) => l.choose("Synthetic IQ", "合成 IQ"),
            (_, Some(FileOrigin::Recorded)) => {
                l.choose("Recorded · user-declared", "实录 · 用户声明")
            }
            (_, Some(FileOrigin::Synthetic)) => {
                l.choose("Synthetic · user-declared", "仿真 · 用户声明")
            }
            _ => l.choose("File · origin unverified", "文件来源未核实"),
        };
        writeln!(
            out,
            "<tr><th>#{}</th><td>{}<br>{kind}</td><td>{}<br>{}</td><td>{}</td><td>{} / {}</td><td>{} / {}</td></tr>",
            p.ids[i],
            escape(&run.name),
            run.component(),
            run.source.format(),
            row["epochs"],
            show(&row["matched_fixes"]),
            show(&row["statistics"]["fixes"]),
            show(&row["full_run_timed_fixes"]),
            show(&row["full_run_fixes"])
        )?;
    }
    writeln!(out, "</tbody></table></div><p>{}</p>", l.choose("The report cannot verify how external files were produced. Dashes mark unavailable values. The PRN filter applies to channel metrics only.", "报告无法独立核实外部文件的来源。破折号表示不可用。PRN 筛选仅作用于通道指标。"))?;
    for (i, row) in r.rows.iter().enumerate() {
        let missing = &row.snapshot.defaulted_settings;
        if missing.is_empty() {
            continue;
        }
        write!(out, "<p class=\"warning\">#{} · ", p.ids[i])?;
        if data["runs"][i]["settings"]
            .as_object()
            .is_some_and(|s| s.len() == missing.len())
        {
            write!(out, "{}", l.choose("No processing settings were saved. This comparison uses GNSScope defaults, including the sample rate.", "此运行没有保存处理参数。对照时采用了 GNSScope 默认值，包括采样率。"))?;
        } else {
            write!(
                out,
                "{} <code>{}</code>",
                l.choose(
                    "The comparison uses defaults for these missing settings.",
                    "以下参数未保存，对照时采用了默认值。"
                ),
                escape(&missing.join(", "))
            )?;
        }
        writeln!(out, "</p>")?;
    }
    if runs.iter().any(|r| r.settings.signal == Signal::L2c) {
        writeln!(
            out,
            "<p>GPS-L2C · {}</p>",
            if p.require_cl {
                l.choose("CM and CL both locked", "CM 与 CL 均锁定")
            } else {
                l.choose("CM tracking", "CM 跟踪")
            }
        )?;
    }
    statistics(out, l, p, r, comparison)?;
    writeln!(out, "<h2>{}</h2><p>{}</p>", l.choose("Measurements", "测量曲线"), l.choose("Counts use every selected epoch. Lines retain ordered extrema and break at missing measurements. Epochs between scheduled fixes are unsampled.", "按所选区间全部历元计数。绘图按时序保留极值，缺测处断线。两次计划定位之间的历元在定位曲线上计为未采样。"))?;
    if let Some([x, y, z]) = r.origin {
        writeln!(
            out,
            "<p>{} · ECEF ({x}, {y}, {z}) m</p>",
            l.choose("Trajectory origin", "轨迹原点")
        )?;
    }
    for (k, plot) in plots.into_iter().enumerate() {
        check(cancel)?;
        figure(out, l, p, r, runs, k, plot)?;
    }
    writeln!(
        out,
        "<h2>{}</h2>",
        l.choose("Processing settings", "处理参数")
    )?;
    for (key, run) in recipe.runs.iter().zip(runs) {
        writeln!(
            out,
            "<details><summary>#{} · {} · {} {}</summary><p>{} {} ms<br>{} · SHA-256 <code>{}</code></p><pre>{}</pre></details>",
            key.id,
            escape(&key.source),
            key.samples,
            l.choose("samples", "个样本"),
            l.choose("Run start · Unix time", "运行开始 · Unix 时间"),
            key.started_at_ms,
            l.choose("SQLite snapshot", "SQLite 快照"),
            key.snapshot_sha256,
            escape(&serde_json::to_string_pretty(&run.settings)?)
        )?;
    }
    let extra = if matches!(recipe.reference, Reference::Trajectory { .. }) {
        " trajectory.csv"
    } else {
        ""
    };
    writeln!(out, "<footer><h2>{}</h2><p>{}</p><pre>gnsscope --recompute-report report.html verified.html{extra}</pre></footer></main></body></html>", l.choose("Recompute in another workspace", "在另一工作区复算"), l.choose("Use the same GNSScope version. Set GNSSCOPE_RUNE_LIBRARY to a copy of the completed run library with its L5 sidecars. The command writes a new file only if the recomputed report matches byte for byte.", "请使用相同的 GNSScope 版本。将 GNSSCOPE_RUNE_LIBRARY 指向已完成运行库的副本，并保留配套的 L5 分段文件。复算结果逐字节一致后才会生成新文件。"))
}

fn statistics(
    out: &mut dyn Write,
    l: Language,
    p: &Prefs,
    r: &Report,
    comparison: &str,
) -> io::Result<()> {
    writeln!(out, "<h2>{}</h2><p>{}</p><div class=\"scroll\"><table><thead><tr><th>{}</th>", l.choose("Common interval statistics", "公共区间统计"), l.choose("C/N₀ is averaged over locked observations. Residual RMS uses observations in selected PVT solutions. Height, speed and PDOP are means.", "载噪比取锁定观测的均值，残差 RMS 取参与最终选中解的观测。高程、速度和 PDOP 取均值。"), l.choose("Metric", "指标"))?;
    for id in &p.ids {
        write!(out, "<th>#{id}</th>")?;
    }
    write!(out, "</tr></thead><tbody>")?;
    for (k, label) in ui::statistic_labels(l).iter().enumerate() {
        let prefix = if (11..=14).contains(&k) {
            format!("{comparison} · ")
        } else {
            String::new()
        };
        write!(out, "<tr><th>{prefix}{label}</th>")?;
        for row in &r.rows {
            let n = if matches!(k, 0 | 1 | 6 | 15 | 16) {
                0
            } else {
                3
            };
            write!(
                out,
                "<td>{}</td>",
                row.stats[k].map_or_else(|| "—".into(), |x| format!("{x:.n$}"))
            )?;
        }
        writeln!(out, "</tr>")?;
    }
    writeln!(out, "</tbody></table></div>")
}

fn figure(
    out: &mut dyn Write,
    l: Language,
    p: &Prefs,
    r: &Report,
    runs: &[Identity],
    k: usize,
    plot: Plot,
) -> io::Result<()> {
    let (x, y) = units(k, p);
    let title = figure_title(k, p, r);
    write!(out, "<figure>")?;
    if plot.lines.iter().any(|line| !line.points.is_empty()) {
        let curves = plot
            .lines
            .into_iter()
            .enumerate()
            .map(|(i, line)| Curve {
                run: i,
                label: label(k, p, runs, i),
                rows: line.into_rows(),
                raw_only: false,
            })
            .collect();
        let doc = paper::Document {
            title,
            x,
            y,
            clock: clock(p),
            runs: runs.to_vec(),
            curves,
            baseline: p.base,
            heat: None,
            equal: k == 9,
            details: Value::Null,
        };
        paper::render(&doc, "svg", OPTIONS, out)?;
    } else {
        write!(
            out,
            "<p>{title} · {}</p>",
            l.choose("No measured points", "没有有效测量值")
        )?;
    }
    write!(
        out,
        "<figcaption><strong>{}</strong>",
        l.choose(
            "Observed / missing / unsampled / segments",
            "有效值 / 缺测 / 未采样 / 连续段"
        )
    )?;
    for (id, c) in p.ids.iter().zip(&plot.coverage) {
        let count = |k: &str| c["status"][k].as_u64().unwrap_or_default();
        write!(
            out,
            "<span>#{id} · {} / {} / {} / {}</span>",
            count("observed"),
            count("missing"),
            count("not_sampled"),
            c["breaks"]
        )?;
    }
    writeln!(out, "</figcaption></figure>")
}

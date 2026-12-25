use super::*;
use report::Report;

pub(super) fn ink(i: usize, t: Theme) -> Color {
    let hue = [245., 45., 155., 310., 93., 195., 5., 275.][i];
    rune::color::oklch(
        if t.light { 0.49 } else { 0.78 },
        if t.light { 0.15 } else { 0.12 },
        hue,
    )
}
fn limits([mut x, mut y]: [f64; 2]) -> [f64; 2] {
    if x == y {
        x -= 0.5;
        y += 0.5
    }
    [x, y]
}
fn axes(a: String, b: String, t: Theme) -> El {
    row()
        .justify_between()
        .child(literal(a, MONO, t.muted))
        .child(literal(b, MONO, t.muted))
}
const TRAJECTORY: usize = 9;
const TRACE_HEIGHT: f32 = 148.;

fn draw(s: &State, t: Theme, report: &Arc<Report>, k: usize, title: &str, height: f32) -> El {
    let e = &s.experiments;
    let l = s.ui.language;
    let p = &e.prefs;
    let icon = if k == TRAJECTORY {
        Icon::Route
    } else {
        Icon::Trace
    };
    let mut chart = panel().child(section_title(t, icon, title));
    let Some([left, right, bottom, top]) = report.ranges[k] else {
        return chart.child(literal(
            l.choose("No samples in this interval", "此区间没有样本"),
            UI_DETAIL,
            t.muted,
        ));
    };
    let xy = k == TRAJECTORY;
    let ([x0, x1], [y0, y1]) = if xy {
        let half = (right - left).max(top - bottom).max(0.01) * 0.5;
        let x = (left + right) * 0.5;
        let y = (bottom + top) * 0.5;
        ([x - half, x + half], [y - half, y + half])
    } else {
        (limits(report.window), limits([bottom, top]))
    };
    let mut legend = row().gap(RELATED_GAP).flex_wrap();
    for (i, &id) in p.ids.iter().enumerate() {
        let active = report.rows[i].plots[k].range.is_some();
        let suffix = if active { "" } else { " —" };
        let mut entry = row()
            .gap(ITEM_GAP)
            .center_y()
            .child(dot(ink(i, t)))
            .child(literal(
                format!("#{id}{suffix}"),
                MONO,
                if active { t.ink } else { t.quiet },
            ));
        if Some(id) == p.base {
            entry = entry.child(Icon::Flag.draw(12., t.muted))
        }
        legend = legend.child(entry);
    }
    chart = chart.child(legend);
    if xy && let Some([x, y, z]) = report.origin {
        chart = chart.child(
            literal(
                format!(
                    "{}  {x:.3}, {y:.3}, {z:.3} m",
                    l.choose("Origin · ECEF", "原点 · ECEF")
                ),
                UI_DETAIL,
                t.muted,
            )
            .wrap(),
        )
    }
    let r = report.clone();
    let canvas = canvas_with(move |[w, h], _| {
        let mut shape = grid(w, h, 4, 4, t);
        if y0 < 0. && y1 > 0. {
            let y = scale_y((-y0 / (y1 - y0)) as f32, 0., 1., h);
            shape = shape.stroke(vec![[PLOT_PAD, y], [w - PLOT_PAD, y]], 1., t.muted)
        }
        for (i, row) in r.rows.iter().enumerate() {
            let color = ink(i, t);
            for segment in row.plots[k].points.chunk_by(|a, b| a.0 == b.0) {
                let pts: Vec<_> = segment
                    .iter()
                    .map(|&(_, [x, y])| {
                        [
                            scale_x(((x - x0) / (x1 - x0)) as f32, w),
                            scale_y(((y - y0) / (y1 - y0)) as f32, 0., 1., h),
                        ]
                    })
                    .collect();
                shape = if pts.len() == 1 || (xy && pts.iter().all(|v| *v == pts[0])) {
                    profile(shape, vec![pts[0]], h, color)
                } else {
                    shape.stroke(pts, 1.6, color)
                };
            }
        }
        shape
    })
    .key(format!("experiments-plot-{k}"));
    let axis = if xy { "N · m" } else { "" };
    let vertical = axes(format!("{axis}  ↑ {y1:.3}"), format!("↓ {y0:.3}"), t);
    if xy {
        chart
            .child(vertical)
            .child(canvas.w_full().aspect_ratio(1.))
            .child(axes(format!("E · m  {x0:.3}"), format!("{x1:.3}"), t))
    } else {
        let label = if p.gps {
            "GPS"
        } else {
            l.choose("Elapsed", "录制时间")
        };
        let [a, b] = report.window;
        chart
            .child(vertical)
            .child(canvas.w_full().h(height))
            .child(axes(format!("{label}  {a:.3} s"), format!("{b:.3} s"), t))
    }
}
pub(super) fn view(s: &State, t: Theme, r: &Arc<Report>) -> El {
    let e = &s.experiments;
    let l = s.ui.language;
    let scope = e.prefs.prn.map_or_else(
        || l.choose("All PRNs", "全部卫星").to_owned(),
        |p| format!("G{p:02}"),
    );
    let residual = if e.prefs.prn.is_some() {
        l.choose("Pseudorange residual", "伪距残差")
    } else {
        l.choose("Pseudorange residual RMS", "伪距残差 RMS")
    };
    let kind = if e.input == Input::None {
        l.choose("Baseline difference", "基线差值")
    } else {
        l.choose("Truth error", "真值误差")
    };
    let titles = [
        format!("{scope} · {}", l.choose("Locks · count", "锁定数")),
        format!("{scope} · C/N₀ · dB-Hz"),
        format!("{scope} · {residual} · m"),
        l.choose("Height · m", "高程 · m").to_owned(),
        l.choose("Speed · m/s", "速度 · m/s").to_owned(),
        "PDOP".into(),
        format!("{kind} · E · m"),
        format!("{kind} · N · m"),
        format!("{kind} · U · m"),
        l.choose(
            "Horizontal trajectory · E / N · m",
            "水平轨迹 · 东 / 北 · m",
        )
        .to_owned(),
    ];
    let chart = |k: usize, height| {
        let plot = draw(s, t, r, k, &titles[k], height);
        if r.ranges[k].is_some() {
            plot.child(export::tray(s, t, r, k))
        } else {
            plot
        }
    };
    let trajectory = chart(TRAJECTORY, TRACE_HEIGHT);
    if e.width < 840. {
        return section_stack(
            t,
            std::iter::once(trajectory).chain((0..TRAJECTORY).map(|k| chart(k, TRACE_HEIGHT))),
        );
    }

    // Prefer height and PDOP. Use available traces when a recording lacks either.
    let mut available = [3, 5, 2, 4, 0, 1, 6, 7, 8]
        .into_iter()
        .filter(|&k| r.ranges[k].is_some());
    let mut remaining: Vec<_> = (0..TRAJECTORY).collect();
    let mut rows = Vec::new();
    if r.ranges[TRAJECTORY].is_some()
        && let (Some(a), Some(b)) = (available.next(), available.next())
    {
        let width = ((e.width - SECTION_RULE) * 0.46).min(560.);
        // Allow for the second title, legend and axes.
        let height = ((width - 2. * PANEL_INSET - 108.) / 2.).max(112.);
        let trends = section_stack(t, [chart(a, height), chart(b, height)])
            .w(0.)
            .min_w(0.)
            .grow(1.);
        rows.push(section_pair(t, trajectory.w(width), trends));
        remaining.retain(|&k| k != a && k != b);
    } else {
        rows.push(trajectory);
    }
    for group in remaining.chunks(2) {
        let left = chart(group[0], TRACE_HEIGHT);
        rows.push(if let Some(&right) = group.get(1) {
            section_pair(
                t,
                left.w(0.).grow(1.),
                chart(right, TRACE_HEIGHT).w(0.).grow(1.),
            )
        } else {
            left
        });
    }
    section_stack(t, rows)
}

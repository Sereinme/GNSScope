use super::*;
use rune::TextEdit;
use std::rc::Rc;

const SIZES: [[u32; 2]; 3] = [[2400, 1500], [3600, 2250], [3000, 3000]];
enum Notice {
    Saved(String),
    Failed(String),
    Cancelled,
    Summary(String, bool),
}
const PRESET_KEY: &str = "paper.preset.v1";

#[derive(serde::Serialize, serde::Deserialize)]
struct Preset {
    axes: String,
    options: Options,
}

impl Preset {
    fn valid(&self) -> bool {
        let o = self.options;
        SIZES.contains(&[o.width, o.height])
            && [o.x, o.y]
                .into_iter()
                .flatten()
                .all(|[a, b]| a < b && (b - a).is_finite())
    }
}

impl State {
    pub(crate) fn restore_figure_preset(&mut self) {
        self.paper.preset = self
            .archive
            .as_ref()
            .and_then(|db| db.preference(PRESET_KEY).ok().flatten())
            .and_then(|json| serde_json::from_str::<Preset>(&json).ok())
            .filter(Preset::valid);
    }
}

#[derive(Default)]
pub(crate) struct Panel {
    owner: String,
    fields: [TextEdit; 4],
    size: usize,
    style: Style,
    preset: Option<Preset>,
    pub(crate) busy: bool,
    cancel: Option<std::sync::Arc<AtomicBool>>,
    notice: Option<Notice>,
}
impl Panel {
    fn apply(&mut self, axes: &str) -> bool {
        let Some(preset) = &self.preset else {
            return false;
        };
        let o = preset.options;
        self.size = SIZES
            .iter()
            .position(|size| *size == [o.width, o.height])
            .unwrap_or(0);
        self.style = o.style;
        if axes != preset.axes {
            return false;
        }
        self.fields = std::array::from_fn(|index| {
            let range = [o.x, o.y][index / 2];
            TextEdit::new(range.map_or_else(String::new, |r| r[index % 2].to_string()))
        });
        true
    }
    pub(crate) fn close(&mut self) {
        self.owner.clear();
        self.fields = Default::default();
        self.notice = None;
    }
    fn options(&self, defaults: [Option<Range>; 2]) -> Option<Options> {
        let range = |i: usize| {
            let a = self.fields[i * 2].text.trim();
            let b = self.fields[i * 2 + 1].text.trim();
            if a.is_empty() && b.is_empty() {
                return Some(defaults[i]);
            }
            let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
            (a < b && (b - a).is_finite()).then_some(Some([a, b]))
        };
        let [width, height] = SIZES[self.size];
        Some(Options {
            style: self.style,
            width,
            height,
            x: range(0)?,
            y: range(1)?,
        })
    }
}

fn export(
    s: &mut State,
    tx: &mut rune::Tx,
    stem: &str,
    ext: &'static str,
    options: Options,
    job: Export,
) {
    if s.paper.busy {
        return;
    }
    let Some(handle) = s.handle.clone() else {
        return;
    };
    let l = s.ui.language;
    let batch = matches!(job, Export::Batch(_));
    let (title, name) = if batch {
        (
            l.choose("Save a new batch manifest", "保存新的批量导出清单"),
            format!("GNSScope-{stem}-batch.json"),
        )
    } else if ext == "html" {
        (
            l.choose("Export experiment report", "导出实验报告"),
            format!("GNSScope-{stem}.html"),
        )
    } else {
        (
            l.choose("Export research figure or data", "导出科研图或数据"),
            format!("GNSScope-{stem}-{}x{}.{ext}", options.width, options.height),
        )
    };
    let dialog = rune::FileDialogOptions {
        title: title.into(),
        file_name: Some(name),
        ..Default::default()
    }
    .filter(ext, &[ext]);
    let origin = stem.to_owned();
    s.paper.notice = None;
    s.save_dialog(tx, dialog, move |s, result| {
        let path = match result {
            Ok(Some(p)) => p,
            Ok(None) => return,
            Err(err) => {
                s.paper.notice = Some(Notice::Failed(err.to_string()));
                return;
            }
        };
        if s.paper.busy {
            return;
        }
        let path = if path.extension().is_none() {
            path.with_extension(ext)
        } else {
            path
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case(std::ffi::OsStr::new(ext)))
        {
            s.paper.notice = Some(Notice::Failed(format!(
                "{} .{ext}",
                l.choose("Expected", "扩展名应为")
            )));
            return;
        }
        s.paper.busy = true;
        let cancel = std::sync::Arc::<AtomicBool>::default();
        s.paper.cancel = (!matches!(job, Export::Figure(_))).then(|| cancel.clone());
        let worker = std::thread::Builder::new()
            .name("paper-export".into())
            .spawn(move || {
                let result = match job {
                    Export::Figure(make) => save(&path, ext, make(), options).map(|_| None),
                    Export::Stream(write) => {
                        publish(&path, &cancel, |out| write(out, options, &cancel)).map(|_| None)
                    }
                    Export::Batch(plan) => plan.run(&path, options, &cancel).map(Some),
                };
                handle.update(move |s, _| {
                    s.paper.busy = false;
                    s.paper.cancel = None;
                    if let Ok(Some(counts)) = &result {
                        let batch::Counts {
                            saved,
                            conflict,
                            failed,
                            cancelled,
                        } = counts;
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        let message = format!(
                            "{name} · {saved} {} · {conflict} {} · {failed} {} · {cancelled} {}",
                            l.choose("saved", "已保存"),
                            l.choose("conflicts", "冲突"),
                            l.choose("failed", "失败"),
                            l.choose("cancelled", "已取消")
                        );
                        if s.paper.owner == origin {
                            s.paper.notice = Some(Notice::Summary(
                                message,
                                *conflict + *failed + *cancelled > 0,
                            ));
                        } else {
                            s.notice = Some(message);
                        }
                        return;
                    }
                    if result
                        .as_ref()
                        .is_err_and(|e| e.kind() == io::ErrorKind::Interrupted)
                        && cancel.load(Ordering::Acquire)
                    {
                        if s.paper.owner == origin {
                            s.paper.notice = Some(Notice::Cancelled)
                        } else {
                            s.notice = Some(l.choose("Export cancelled", "导出已取消").to_owned())
                        }
                        return;
                    }
                    if s.paper.owner != origin {
                        s.notice = Some(match &result {
                            Ok(_) => format!(
                                "{} · {}",
                                l.choose("Saved", "已保存"),
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ),
                            Err(e) => format!("{} · {e}", l.choose("Export failed", "导出失败")),
                        });
                        return;
                    }
                    s.paper.notice = Some(match result {
                        Ok(_) => Notice::Saved(path.display().to_string()),
                        Err(e) if batch && e.kind() == io::ErrorKind::AlreadyExists => {
                            Notice::Failed(
                                l.choose(
                                    "Manifest exists. Choose a new name.",
                                    "清单已存在，请换一个文件名。",
                                )
                                .into(),
                            )
                        }
                        Err(e) => Notice::Failed(e.to_string()),
                    })
                });
            });
        if let Err(err) = worker {
            s.paper.busy = false;
            s.paper.cancel = None;
            s.paper.notice = Some(Notice::Failed(err.to_string()))
        }
    });
}
pub(in crate::workbench) fn report_control(
    s: &State,
    t: Theme,
    prepare: impl Fn(&State) -> Export + Clone + 'static,
) -> El {
    const OWNER: &str = "experiment-report";
    let title =
        s.ui.language
            .choose("Export experiment report · HTML", "导出实验报告 · HTML");
    let button = activate_button(
        icons::labeled_button(
            t,
            "experiments-report-export",
            title,
            Icon::Export,
            false,
            s.paper.busy,
        ),
        move |s, tx| {
            if !s.paper.busy {
                s.paper.close();
                s.paper.owner = OWNER.into();
                let options = Options {
                    style: Default::default(),
                    width: SIZES[0][0],
                    height: SIZES[0][1],
                    x: None,
                    y: None,
                };
                export(s, tx, OWNER, "html", options, prepare(s));
            }
        },
    );
    let mut body = col().min_w(0.).gap(ITEM_GAP).child(row().child(button));
    if s.paper.owner == OWNER {
        body = progress(s, t, body);
    }
    body
}
pub(in crate::workbench) fn tray(
    s: &State,
    t: Theme,
    owner: String,
    units: &str,
    defaults: [Option<Range>; 2],
    enabled: bool,
    prepare: impl Fn(&State) -> Job + 'static,
) -> El {
    let (button, editor) = tray_parts(s, t, owner, units, defaults, enabled, prepare);
    col().min_w(0.).gap(ITEM_GAP).child(button).children(editor)
}
pub(in crate::workbench) fn tray_parts(
    s: &State,
    t: Theme,
    owner: String,
    units: &str,
    defaults: [Option<Range>; 2],
    enabled: bool,
    prepare: impl Fn(&State) -> Job + 'static,
) -> (El, Option<El>) {
    let axes = owner.strip_prefix("right-").unwrap_or(&owner).to_owned();
    parts(
        s,
        t,
        Target {
            owner,
            axes,
            plots: 0,
        },
        units,
        defaults,
        enabled,
        move |s, fmt| {
            if fmt == "batch" {
                Export::Batch(batch::Plan::Figure(prepare(s)))
            } else {
                Export::Figure(prepare(s))
            }
        },
    )
}
pub(in crate::workbench) fn comparison_tray(
    s: &State,
    t: Theme,
    owner: String,
    units: &str,
    axes: String,
    plots: usize,
    prepare: impl Fn(&State, &'static str) -> Export + 'static,
) -> El {
    let (button, editor) = parts(
        s,
        t,
        Target { owner, axes, plots },
        units,
        [None, None],
        true,
        prepare,
    );
    col().min_w(0.).gap(ITEM_GAP).child(button).children(editor)
}
struct Target {
    owner: String,
    axes: String,
    plots: usize,
}
fn parts(
    s: &State,
    t: Theme,
    target: Target,
    units: &str,
    defaults: [Option<Range>; 2],
    enabled: bool,
    prepare: impl Fn(&State, &'static str) -> Export + 'static,
) -> (El, Option<El>) {
    let Target { owner, axes, plots } = target;
    let p = &s.paper;
    let l = s.ui.language;
    let open = p.owner == owner;
    let title = if owner.ends_with("waterfall") {
        l.choose("Export waterfall", "导出瀑布图")
    } else if owner.ends_with("spectrum") {
        l.choose("Export spectrum", "导出频谱")
    } else if owner.ends_with("correlator-taps") {
        l.choose("Export saved correlation taps", "导出已保存的相关点")
    } else {
        l.choose(
            "Export figure, raw CSV or report",
            "导出论文图、原始 CSV 或报告",
        )
    };
    let target = owner.clone();
    let compact = if owner.ends_with("waterfall") {
        Some(l.choose("Waterfall", "瀑布图"))
    } else if owner.ends_with("spectrum") {
        Some(l.choose("Spectrum", "频谱"))
    } else {
        None
    };
    let key = format!("{owner}-export");
    let button = icons::labeled_button(
        t,
        key,
        compact.unwrap_or(title),
        Icon::Export,
        open,
        !enabled,
    )
    .label(title)
    .help(title);
    let toggle = activate_button(button.expanded(open), move |s, tx| {
        s.paper.close();
        if !open {
            s.paper.owner = target.clone();
            tx.focus_when_shown("paper-svg", tx.by_keys())
        }
    })
    .on_key(move |s: &mut State, event, _| {
        if open && event.key == rune::Key::Escape {
            s.paper.close();
            true
        } else {
            false
        }
    });
    let toggle = if compact.is_some() {
        toggle
    } else {
        row().min_w(0.).child(toggle)
    };
    if !open || !enabled {
        return (toggle, None);
    }
    let mut body = col().min_w(0.).w_full().gap(ITEM_GAP);
    let [w, h] = SIZES[p.size];
    let size = l.choose("Cycle figure size (300 dpi)", "切换图片尺寸（300 dpi）");
    body = body.child(el().h(1.).w_full().fill(t.separator)).child(
        row()
            .gap(RELATED_GAP)
            .center_y()
            .flex_wrap()
            .child(activate_button(
                icon_button(t, "paper-size", size, Icon::Focus, false, false),
                |s, _| s.paper.size = (s.paper.size + 1) % SIZES.len(),
            ))
            .child(
                literal(format!("{w} × {h} px"), MONO, t.ink)
                    .min_w(0.)
                    .wrap(),
            )
            .child(literal("300 dpi", UI_DETAIL, t.muted))
            .child(literal(units, UI_DETAIL, t.muted).min_w(0.).wrap()),
    );
    for (axis, start) in [("X", 0), ("Y", 2)] {
        let mut fields = row()
            .center_y()
            .gap(ITEM_GAP)
            .child(literal(axis, MONO, t.muted));
        for (j, tag) in ["min", "max"].into_iter().enumerate() {
            let i = start + j;
            let hint = defaults[start / 2].map_or_else(
                || format!("{tag} · {}", l.choose("auto", "自动")),
                |r| r[j].to_string(),
            );
            fields = fields.child(
                crate::workbench::value_input(t, &p.fields[i])
                    .key(format!("paper-axis-{}-{tag}", axis.to_lowercase()))
                    .label(format!("{axis} {tag}"))
                    .placeholder(hint, t.quiet)
                    .w(0.)
                    .grow(1.)
                    .on_edit(move |s: &mut State| &mut s.paper.fields[i]),
            );
        }
        body = body.child(fields)
    }
    let options = p.options(defaults);
    let mut formats = option_row(t, l.choose("Export", "导出"));
    let prepare = Rc::new(prepare);
    for ext in ["svg", "pdf", "png", "csv", "json"] {
        let name = ext.to_uppercase();
        let disabled = p.busy || options.is_none();
        let help = match ext {
            "csv" => l.choose(
                "Original interval observations, including gaps",
                "区间原始观测，包含缺测标记",
            ),
            "json" => l.choose(
                "Run settings, time basis and coverage",
                "运行参数、时间基准与覆盖情况",
            ),
            "png" => l.choose("High resolution PNG", "高分辨率 PNG"),
            _ => l.choose("Vector figure on white", "白底矢量论文图"),
        };
        let button = ButtonStyle::Secondary
            .row(t, disabled)
            .key(format!("paper-{ext}"))
            .label(&name)
            .help(help)
            .help_delay(HELP_DELAY)
            .px(RELATED_GAP)
            .center()
            .child(literal(name, MONO, ButtonStyle::Secondary.ink(t, disabled)));
        let get = prepare.clone();
        let stem = owner.clone();
        formats = formats.child(activate_button(button, move |s, tx| {
            if let Some(o) = options
                && !s.paper.busy
            {
                export(s, tx, &stem, ext, o, get(s, ext))
            }
        }));
    }
    body = progress(s, t, body.child(formats));
    body = styling(s, t, body, axes, options);
    let mut batches = option_row(t, l.choose("Batch", "批量"));
    for (scope, key, name) in [
        (
            "batch",
            "paper-batch",
            l.choose("All 5 formats", "全部 5 种格式").to_owned(),
        ),
        (
            "plots",
            "paper-plots",
            format!("{plots} {} · SVG", l.choose("plots", "张图")),
        ),
    ] {
        if scope == "plots" && plots == 0 {
            continue;
        }
        let disabled = p.busy || options.is_none();
        let action = ButtonStyle::Secondary
            .row(t, disabled)
            .key(key)
            .label(&name)
            .px(RELATED_GAP)
            .center()
            .child(literal(
                name,
                UI_DETAIL,
                ButtonStyle::Secondary.ink(t, disabled),
            ));
        let get = prepare.clone();
        let stem = owner.clone();
        batches = batches.child(activate_button(action, move |s, tx| {
            if let Some(o) = options
                && !s.paper.busy
            {
                export(s, tx, &stem, "json", o, get(s, scope));
            }
        }));
    }
    body = body.child(batches);
    let hint = if plots == 0 {
        l.choose(
            "Batch saves this figure beside a new JSON manifest. Existing files are skipped.",
            "批量导出当前图，文件与新建的 JSON 清单同目录。跳过已有文件。",
        )
    } else {
        l.choose(
            "Save this plot in five formats or all available plots as SVG. Only time plots share X. Choose a new JSON manifest. Existing files are skipped.",
            "导出当前图的五种格式，或将全部可用图导出为 SVG。仅时间图共享横轴。新建 JSON 清单，跳过已有文件。",
        )
    };
    body = body.child(literal(hint, UI_DETAIL, t.muted).wrap());
    let info = if options.is_none() {
        l.choose(
            "Enter both limits, minimum < maximum.",
            "请填写一对上下限，下限须小于上限。",
        )
    } else {
        l.choose("Blank axes follow the plot. Limits crop the figure. Time and frequency also select CSV rows.","留空沿用图轴。坐标限制裁剪论文图，时间和频率同时筛选 CSV。")
    };
    body = body.child(
        literal(
            info,
            UI_DETAIL,
            if options.is_none() { t.danger } else { t.muted },
        )
        .wrap(),
    );
    let editor = body.on_key_preview(move |s: &mut State, event, tx| {
        if event.key == rune::Key::Escape {
            s.paper.close();
            tx.return_focus(format!("{owner}-export"), tx.by_keys());
            true
        } else {
            false
        }
    });
    (toggle, Some(editor))
}

fn option_row(t: Theme, title: &str) -> El {
    row()
        .flex_wrap()
        .gap(ITEM_GAP)
        .center_y()
        .child(literal(title, UI_DETAIL, t.muted).w(52.))
}

fn styling(s: &State, t: Theme, body: El, axes: String, options: Option<Options>) -> El {
    let l = s.ui.language;
    let p = &s.paper;
    let mut style = option_row(t, l.choose("Style", "样式"));
    for (key, name, checked) in [
        (
            "paper-mono",
            l.choose("Grayscale", "灰度"),
            p.style.monochrome,
        ),
        (
            "paper-bold",
            l.choose("Bold lines", "加粗曲线"),
            p.style.bold,
        ),
        ("paper-grid", l.choose("Grid", "网格"), !p.style.hide_grid),
    ] {
        let toggle = text_segment(t, key, name, checked)
            .role("checkbox")
            .checked(checked);
        style = style.child(activate_button(toggle, move |s, _| {
            let v = &mut s.paper.style;
            match key {
                "paper-mono" => v.monochrome = !v.monochrome,
                "paper-bold" => v.bold = !v.bold,
                _ => v.hide_grid = !v.hide_grid,
            }
        }));
    }
    let save_key = axes.clone();
    let save = button(
        t,
        "paper-preset-save",
        l.choose("Save preset", "保存预设"),
        false,
        options.is_none(),
    );
    let apply = button(
        t,
        "paper-preset-apply",
        l.choose("Apply preset", "应用预设"),
        false,
        p.preset.is_none(),
    );
    let reset = button(t, "paper-reset", l.choose("Reset", "重置"), false, false);
    let controls = option_row(t, l.choose("Preset", "预设"))
        .child(activate_button(save, move |s, _| {
            let Some(options) = options else { return };
            let preset = Preset {
                axes: save_key.clone(),
                options,
            };
            let saved = s.archive.as_ref().is_some_and(|db| {
                serde_json::to_string(&preset)
                    .is_ok_and(|value| db.remember(PRESET_KEY, &value).is_ok())
            });
            s.paper.preset = Some(preset);
            let text = if saved {
                l.choose("Figure preset saved", "已保存图表预设")
            } else {
                l.choose(
                    "Preset available for this session only",
                    "预设仅在本次使用期间有效",
                )
            };
            s.paper.notice = Some(Notice::Summary(text.into(), !saved));
        }))
        .child(activate_button(apply, move |s, _| {
            if s.paper.preset.is_none() {
                return;
            }
            let text = if s.paper.apply(&axes) {
                l.choose("Preset applied", "已应用预设")
            } else {
                l.choose(
                    "Different axes. Applied size and style only.",
                    "坐标轴不同，仅应用尺寸和样式。",
                )
            };
            s.paper.notice = Some(Notice::Summary(text.into(), false));
        }))
        .child(activate_button(reset, |s, _| {
            s.paper.size = 0;
            s.paper.style = Style::default();
            s.paper.fields = Default::default();
            s.paper.notice = None;
        }));
    body.child(el().h(1.).w_full().fill(t.separator))
        .child(style)
        .child(controls)
}

fn progress(s: &State, t: Theme, mut body: El) -> El {
    let p = &s.paper;
    let l = s.ui.language;
    if p.busy {
        if let Some(cancel) = p.cancel.clone() {
            let button = icon_button(
                t,
                "paper-cancel",
                l.choose("Cancel export", "取消导出"),
                Icon::Stop,
                false,
                false,
            );
            body = body.child(activate_button(button, move |_, _| {
                cancel.store(true, Ordering::Release)
            }));
        }
        body = body.child(
            literal(l.choose("Writing…", "正在写入…"), UI_DETAIL, t.cyan)
                .key("paper-writing")
                .role("status")
                .wrap(),
        );
    } else if let Some(notice) = &p.notice {
        let (prefix, msg, summary, color) = match notice {
            Notice::Summary(message, warning) => (
                "",
                message.as_str(),
                message.as_str(),
                if *warning { t.amber } else { t.cyan },
            ),
            Notice::Saved(path) => (
                l.choose("Saved", "已保存"),
                path.as_str(),
                Path::new(path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(path),
                t.cyan,
            ),
            Notice::Failed(e) => (
                l.choose("Export failed", "导出失败"),
                e.as_str(),
                e.as_str(),
                t.danger,
            ),
            Notice::Cancelled => {
                let retry = l.choose("Choose a format to retry", "选择格式重试");
                (
                    l.choose("Export cancelled", "导出已取消"),
                    retry,
                    retry,
                    t.muted,
                )
            }
        };
        let status = |value: &str| {
            if prefix.is_empty() {
                value.to_owned()
            } else {
                format!("{prefix} · {value}")
            }
        };
        body = body.child(
            literal(status(summary), UI_DETAIL, color)
                .key("paper-status")
                .role("status")
                .min_w(0.)
                .w_full()
                .wrap()
                .help(status(msg)),
        );
    }
    body
}

#[test]
fn figure_preset_reuses_only_matching_axes_and_valid_sizes() {
    let mut p = Panel::default();
    let defaults = [Some([10., 20.]), Some([-1., 1.])];
    p.style.bold = true;
    p.size = 2;
    let options = p.options(defaults).unwrap();
    p.preset = Some(Preset {
        axes: "sqm".into(),
        options,
    });
    p.size = 0;
    p.style = Style::default();
    p.close();
    assert!(p.apply("sqm"));
    assert_eq!(p.options([None; 2]), Some(options));
    p.close();
    p.fields[0] = TextEdit::new("0");
    p.fields[1] = TextEdit::new("1");
    assert!(!p.apply("correlator"));
    assert_eq!(
        p.options([None; 2]),
        Some(Options {
            x: Some([0., 1.]),
            y: None,
            ..options
        })
    );
    let preset = p.preset.as_mut().unwrap();
    assert!(preset.valid());
    preset.options.x = Some([1., 1.]);
    assert!(!preset.valid());
    preset.options.x = None;
    preset.options.width = u32::MAX;
    assert!(!preset.valid());
}

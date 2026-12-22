use super::*;
use rune::{TextEdit, text_input};
use std::rc::Rc;

const SIZES: [[u32; 2]; 3] = [[2400, 1500], [3600, 2250], [3000, 3000]];
enum Notice {
    Saved(String),
    Failed(String),
    Cancelled,
}
#[derive(Default)]
pub(crate) struct Panel {
    owner: String,
    fields: [TextEdit; 4],
    size: usize,
    pub(crate) busy: bool,
    cancel: Option<std::sync::Arc<AtomicBool>>,
    notice: Option<Notice>,
}
impl Panel {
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
    let (title, name) = if ext == "html" {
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
        s.paper.cancel = matches!(job, Export::Stream(_)).then(|| cancel.clone());
        let worker = std::thread::Builder::new()
            .name("paper-export".into())
            .spawn(move || {
                let result = match job {
                    Export::Figure(make) => save(&path, ext, make(), options),
                    Export::Stream(write) => {
                        publish(&path, &cancel, |out| write(out, options, &cancel))
                    }
                };
                handle.update(move |s, _| {
                    s.paper.busy = false;
                    s.paper.cancel = None;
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
                            Ok(()) => format!(
                                "{} · {}",
                                l.choose("Saved", "已保存"),
                                path.file_name().unwrap_or_default().to_string_lossy()
                            ),
                            Err(e) => format!("{} · {e}", l.choose("Export failed", "导出失败")),
                        });
                        return;
                    }
                    s.paper.notice = Some(match result {
                        Ok(()) => Notice::Saved(path.display().to_string()),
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
        icon_button(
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
                    width: SIZES[0][0],
                    height: SIZES[0][1],
                    x: None,
                    y: None,
                };
                export(s, tx, OWNER, "html", options, prepare(s));
            }
        },
    );
    let mut body = col().min_w(0.).gap(ITEM_GAP).child(
        row()
            .center_y()
            .gap(RELATED_GAP)
            .child(button)
            .child(literal(title, UI_DETAIL, t.ink).min_w(0.).wrap()),
    );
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
    parts(s, t, owner, units, defaults, enabled, move |s, _| {
        Export::Figure(prepare(s))
    })
}
pub(in crate::workbench) fn comparison_tray(
    s: &State,
    t: Theme,
    owner: String,
    units: &str,
    prepare: impl Fn(&State, &'static str) -> Export + 'static,
) -> El {
    let (button, editor) = parts(s, t, owner, units, [None, None], true, prepare);
    col().min_w(0.).gap(ITEM_GAP).child(button).children(editor)
}
fn parts(
    s: &State,
    t: Theme,
    owner: String,
    units: &str,
    defaults: [Option<Range>; 2],
    enabled: bool,
    prepare: impl Fn(&State, &'static str) -> Export + 'static,
) -> (El, Option<El>) {
    let p = &s.paper;
    let l = s.ui.language;
    let open = p.owner == owner;
    let title = if owner.ends_with("waterfall") {
        l.choose("Export waterfall", "导出瀑布图")
    } else if owner.ends_with("spectrum") {
        l.choose("Export spectrum", "导出频谱")
    } else if owner.ends_with("correlator-taps") {
        l.choose("Export three measured taps", "导出三个实测相关点")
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
    let button = if let Some(short) = compact {
        let ink = if !enabled {
            t.quiet
        } else if open {
            t.cyan
        } else {
            t.muted
        };
        row()
            .key(key)
            .role("button")
            .label(title)
            .help(title)
            .disabled(!enabled)
            .focusable(enabled)
            .focus_ring(1., 1., t.cyan)
            .cursor(Cursor::Pointer)
            .center_y()
            .gap(ITEM_GAP)
            .h(28.)
            .px(8.)
            .radius(CONTROL_RADIUS)
            .fill(if open {
                t.cyan.alpha(0.12)
            } else {
                rune::Color::TRANSPARENT
            })
            .hover_fill(t.ink.alpha(0.08))
            .child(Icon::Export.draw(16., ink))
            .child(literal(short, UI_DETAIL, ink))
    } else {
        icon_button(t, key, title, Icon::Export, open, !enabled)
    };
    let toggle = activate_button(button.expanded(open), move |s, tx| {
        s.paper.close();
        if !open {
            s.paper.owner = target.clone();
            tx.focus_when_shown("paper-svg", false)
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
        row()
            .center_y()
            .gap(ITEM_GAP)
            .child(toggle)
            .child(literal(title, UI_DETAIL, t.muted).min_w(0.).wrap())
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
                text_input(&p.fields[i], MONO)
                    .key(format!("paper-axis-{}-{tag}", axis.to_lowercase()))
                    .label(format!("{axis} {tag}"))
                    .single_line()
                    .placeholder(hint, t.quiet)
                    .color(t.ink)
                    .fill(t.field)
                    .border(1., t.border)
                    .radius(CONTROL_RADIUS)
                    .padding(4.)
                    .w(0.)
                    .min_w(0.)
                    .grow(1.)
                    .focus_ring(1., 1., t.cyan)
                    .on_edit(move |s: &mut State| &mut s.paper.fields[i]),
            );
        }
        body = body.child(fields)
    }
    let options = p.options(defaults);
    let mut formats = row().gap(ITEM_GAP).flex_wrap();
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
        let button = el()
            .key(format!("paper-{ext}"))
            .role("button")
            .label(&name)
            .help(help)
            .disabled(disabled)
            .focusable(!disabled)
            .focus_ring(1., 1., t.cyan)
            .cursor(Cursor::Pointer)
            .radius(CONTROL_RADIUS)
            .px(8.)
            .py(4.)
            .hover_fill(t.cyan.alpha(0.12))
            .fill(t.field)
            .child(literal(name, MONO, if disabled { t.quiet } else { t.ink }));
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
            tx.focus_when_shown(format!("{owner}-export"), false);
            true
        } else {
            false
        }
    });
    (toggle, Some(editor))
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
        body = body.child(
            literal(format!("{prefix} · {summary}"), UI_DETAIL, color)
                .key("paper-status")
                .role("status")
                .min_w(0.)
                .w_full()
                .wrap()
                .help(format!("{prefix} · {msg}")),
        );
    }
    body
}

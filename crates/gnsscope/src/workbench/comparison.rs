//! Pin a reduced, immutable copy of one experiment for relative-time comparisons.
pub(crate) mod experiments;
use super::*;
use crate::{config::Settings, receiver::Run};

const METRICS: [(&str, usize); 6] = [
    ("Satellites tracked", 0),
    ("Mean C/N₀ · dB-Hz", 3),
    ("Height · m", 3),
    ("Speed · m/s", 3),
    ("PDOP", 3),
    ("Residual RMS · m", 3),
];

#[derive(Clone, Copy)]
struct Sample {
    ms: usize,
    values: [Option<f64>; 6],
}
impl Sample {
    fn at(r: &Run, i: usize, settings: Settings) -> Option<Self> {
        let epoch = r.epochs.get(i)?;
        let svs = &epoch.telemetry.satellites;
        let fix = epoch.telemetry.position.as_ref();
        Some(Self {
            ms: r.epoch_ms(i, settings),
            values: [
                locked::count(svs).map(|count| count as f64),
                locked::mean_cn0(svs, None),
                fix.map(|p| p.altitude_m),
                fix.and_then(|p| p.speed_mps),
                fix.and_then(|p| p.pdop),
                fix.and_then(|p| p.residual_rms_m),
            ],
        })
    }
}
pub(crate) struct Reference {
    run_id: Option<i64>,
    source: Source,
    settings: Settings,
    samples: Vec<Sample>,
}
impl Reference {
    fn pin(s: &mut State) {
        let (Some(r), Some(source)) = (s.display_run(), s.displayed_source()) else {
            return;
        };
        let settings = s.shown_settings();
        let samples = (0..r.epochs.len())
            .filter_map(|i| Sample::at(r, i, settings))
            .collect();
        s.reference = Some(Self {
            run_id: s.completed_run_id(),
            source: source.clone(),
            settings,
            samples,
        });
        if !s.compact() {
            s.runs_open = true;
        }
    }
    fn aligned(&self, ms: usize) -> Option<Sample> {
        // A reference observation must exist at precisely this recorded time. Never extrapolate.
        self.samples
            .binary_search_by_key(&ms, |sample| sample.ms)
            .ok()
            .map(|idx| self.samples[idx])
    }

    fn neighboring_matches(
        &self,
        run: &Run,
        cursor: usize,
        settings: Settings,
    ) -> [Option<usize>; 2] {
        let current = run.epoch_ms(cursor, settings);
        let matched_time = |index| {
            let ms = run.epoch_ms(index, settings);
            (ms != current && self.aligned(ms).is_some()).then_some(index)
        };
        [
            (0..cursor).rev().find_map(matched_time),
            (cursor + 1..run.epochs.len()).find_map(matched_time),
        ]
    }
}

fn measurement(base: Option<Sample>, current: Sample, metric: usize) -> [Option<f64>; 3] {
    let a = base.and_then(|sample| sample.values[metric]);
    let b = current.values[metric];
    [a, b, a.zip(b).map(|(a, b)| b - a)]
}

// Render both sides in the current language, even if the reference was pinned
// before a language change. A recording name is always literal.
fn source_caption(run_id: Option<i64>, source: Option<&Source>) -> String {
    let id = run_id.map_or_else(|| i18n::tr("Current"), |id| format!("#{id}"));
    match source {
        Some(source) => format!(
            "{id} · {} · {}",
            source_title(source),
            i18n::tr(source.format())
        ),
        None => id,
    }
}

pub(super) fn view(s: &State, t: Theme) -> El {
    let mut controls = row().gap(ITEM_GAP).flex_wrap().child(activate_button(
        button(
            t,
            "pin-baseline",
            if s.reference.is_none() {
                "Pin this run"
            } else {
                "Replace reference"
            },
            s.reference.is_none(),
            s.display_run().is_none(),
        ),
        |s, _| Reference::pin(s),
    ));
    if s.reference.is_some() {
        controls = controls.child(activate_button(
            button(t, "unpin-baseline", "Clear", false, false),
            |s, tx| {
                s.reference = None;
                tx.return_focus("pin-baseline", tx.by_keys());
            },
        ));
    }
    let title = section_title(t, Icon::Compare, "Run comparison");
    let heading = if s.reference.is_some() {
        title
    } else {
        row()
            .center_y()
            .flex_wrap()
            .gap(RELATED_GAP)
            .child(title)
            .child(
                label(
                    s.ui.language.choose(
                        "Pin a run, then open another from History.",
                        "设定参考后，从历史记录打开另一次运行。",
                    ),
                    BODY,
                    t.muted,
                )
                .wrap(),
            )
    };
    let head = row()
        .gap(RELATED_GAP)
        .center_y()
        .justify_between()
        .flex_wrap()
        .child(heading)
        .child(controls);
    let root = analysis_section("compare-runs").child(head);
    let Some(reference) = &s.reference else {
        return root;
    };
    let source_row = |key: &str, tag: &str, name: String, ink| {
        row()
            .key(key)
            .min_w(0.0)
            .center_y()
            .gap(ITEM_GAP)
            .child(label(tag, MONO, ink))
            .child(
                literal(&name, UI_BODY, t.ink)
                    .min_w(0.0)
                    .grow(1.0)
                    .truncate_middle()
                    .help_when_truncated(name),
            )
    };
    let baseline = source_row(
        "compare-run-reference",
        "A",
        source_caption(reference.run_id, Some(&reference.source)),
        t.cyan,
    );
    let settings = s.shown_settings();
    let Some(run) = s.display_run() else {
        return root.child(baseline);
    };
    let cursor = s.cursor();
    let Some(current) = Sample::at(run, cursor, settings) else {
        return root.child(baseline);
    };
    let base = reference.aligned(current.ms);
    let current_source = source_caption(s.completed_run_id(), s.displayed_source());
    let sources = if t.content_width >= 800.0 {
        row()
            .gap(GROUP_GAP)
            .child(baseline.grow(1.0))
            .child(source_row("compare-run-current", "B", current_source, t.muted).grow(1.0))
    } else {
        col().gap(ITEM_GAP).child(baseline).child(source_row(
            "compare-run-current",
            "B",
            current_source,
            t.muted,
        ))
    };
    let [previous, next] = reference.neighboring_matches(run, cursor, settings);
    let prev_help =
        s.ui.language
            .choose("Previous matched snapshot", "上一个匹配快照");
    let next_help =
        s.ui.language
            .choose("Next matched snapshot", "下一个匹配快照");
    let jump = |key: &str, title: &str, icon, target: Option<usize>| {
        activate_button(
            icon_button(t, key, title, icon, false, target.is_none()),
            move |state, _| {
                if let Some(index) = target {
                    state.select(index);
                }
            },
        )
    };
    let time = row()
        .center_y()
        .flex_wrap()
        .gap(RELATED_GAP)
        .child(label("Elapsed-time match", CAPTION, t.quiet))
        .child(jump(
            "compare-run-prev-match",
            prev_help,
            Icon::Previous,
            previous,
        ))
        .child(
            label(format!("T + {}", time_readout(current.ms)), MONO, t.ink).key("compare-run-time"),
        )
        .child(jump("compare-run-next-match", next_help, Icon::Next, next));
    let mut root = root.child(sources).child(time);
    if base.is_none() {
        root = root.child(
            label(
                s.ui.language.choose(
                    "No reference snapshot at this elapsed time.",
                    "此时刻没有对应的参考快照。",
                ),
                BODY,
                t.amber,
            )
            .wrap()
            .key("compare-run-unmatched"),
        );
    }
    let measurements = if t.content_width >= 800.0 {
        row()
            .gap(GROUP_GAP)
            .child(measurement_table(t, base, current, 0..3))
            .child(measurement_table(t, base, current, 3..METRICS.len()))
    } else {
        measurement_table(t, base, current, 0..METRICS.len())
    };
    let changed = serde_json::to_value(reference.settings)
        .ok()
        .zip(serde_json::to_value(settings).ok())
        .map_or_else(Vec::new, |(a, b)| {
            a.as_object()
                .into_iter()
                .flat_map(|v| v.iter())
                .filter(|&(k, v)| v != &b[k])
                .map(|(k, _)| k.replace('_', " "))
                .collect::<Vec<_>>()
        });
    let detail = if changed.is_empty() {
        "Same receiver settings".to_string()
    } else {
        format!(
            "{} · {}",
            s.ui.language.choose("Changed settings", "配置差异"),
            changed.join(", ")
        )
    };
    root.child(measurements.key("compare-run-measurements"))
        .child(label(detail, BODY, t.muted).wrap())
}

fn measurement_table(
    t: Theme,
    base: Option<Sample>,
    current: Sample,
    indices: std::ops::Range<usize>,
) -> El {
    let label_cell = |text: String, ink, grow| {
        label(text, MONO, ink)
            .w(0.0)
            .min_w(0.0)
            .grow(grow)
            .align(rune::Align::End)
            .truncate()
    };
    let header = table_header(t)
        .px(ITEM_GAP)
        .gap(ITEM_GAP)
        .child(
            label("Metric", UI_DETAIL, t.muted)
                .w(0.)
                .min_w(0.)
                .grow(2.0),
        )
        .child(label_cell("A".into(), t.cyan, 1.0))
        .child(label_cell("B".into(), t.ink, 1.0))
        .child(label_cell("B − A".into(), t.amber, 1.0));
    let mut table = col()
        .role("table")
        .label(i18n::tr("Run comparison"))
        .min_w(0.0)
        .grow(1.0)
        .gap(ITEM_GAP)
        .child(header);
    for (row_index, i) in indices.enumerate() {
        let (title, digits) = METRICS[i];
        let [a, b, delta] = measurement(base, current, i);
        let render = |x: Option<f64>| x.map_or_else(|| "—".into(), |x| format!("{x:.digits$}"));
        let delta = delta.map_or_else(|| "—".into(), |x| format!("{x:+.digits$}"));
        table = table.child(
            row()
                .role("row")
                .min_h(22.)
                .px(ITEM_GAP)
                .fill(row_fill(t, false, row_index))
                .gap(ITEM_GAP)
                .center_y()
                .child(
                    label(title, BODY, t.muted)
                        .w(0.0)
                        .min_w(0.0)
                        .grow(2.0)
                        .wrap(),
                )
                .child(label_cell(render(a), t.cyan, 1.0))
                .child(
                    label_cell(render(b), t.ink, 1.0).key(format!("compare-run-current-value-{i}")),
                )
                .child(label_cell(delta, t.amber, 1.0).key(format!("compare-run-delta-{i}"))),
        );
    }
    table
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{Language, Scheme};
    use crate::receiver::Epoch;
    use crate::telemetry::Telemetry;
    use rune::{Env, Runtime};

    #[test]
    fn comparison_localizes_built_in_sources_but_keeps_filenames_literal() {
        let file = Source::File {
            path: "Satellite & PVT demo".into(),
            format: gnss_core::io::IqFormat::RealInt8,
        };
        i18n::render(Language::Chinese, || {
            assert_eq!(
                source_caption(Some(1), Some(&Source::Demo)),
                "#1 · 卫星与定位示例 · 模拟观测量"
            );
            assert_eq!(
                source_caption(None, Some(&file)),
                "当前 · Satellite & PVT demo · Int8 仅 I 路"
            );
        });
    }

    #[test]
    fn reference_does_not_interpolate_or_extrapolate() {
        let mut s = State::default();
        s.show_example();
        Reference::pin(&mut s);
        s.open_draft();
        let r = s.reference.unwrap();
        assert_eq!(r.aligned(5700).unwrap().values[0], Some(7.));
        assert!(r.aligned(5750).is_none());
        assert!(r.aligned(15000).is_none());
    }

    #[test]
    fn cross_run_alignment_uses_elapsed_time_and_preserves_missing_values() {
        let settings_a = Settings::default();
        let settings_b = Settings {
            sample_rate_hz: settings_a.sample_rate_hz * 2,
            ..settings_a
        };
        let run_at = |times: [usize; 3], settings: Settings| Run {
            epochs: times
                .into_iter()
                .map(|ms| Epoch {
                    start_sample: ms * settings.samples_per_ms(),
                    samples: settings.samples_per_ms(),
                    rms_dbfs: -20.0,
                    spectrum_dbfs: None,
                    telemetry: Telemetry::default(),
                })
                .collect(),
            ..Run::default()
        };
        let a = run_at([0, 40, 120], settings_a);
        let b = run_at([40, 60, 120], settings_b);
        let reference = Reference {
            run_id: None,
            source: Source::Demo,
            settings: settings_a,
            samples: (0..3)
                .map(|index| {
                    let mut sample = Sample::at(&a, index, settings_a).unwrap();
                    sample.values[0] = Some(4.0 + index as f64);
                    sample
                })
                .collect(),
        };
        let mut current = Sample::at(&b, 0, settings_b).unwrap();
        current.values[0] = Some(8.0);
        let base = reference.aligned(current.ms);
        assert_eq!(
            measurement(base, current, 0),
            [Some(5.0), Some(8.0), Some(3.0)]
        );
        assert_eq!(measurement(base, current, 1), [None, None, None]);
        let mut unmatched = Sample::at(&b, 1, settings_b).unwrap();
        unmatched.values[0] = Some(8.0);
        assert_eq!(
            measurement(reference.aligned(unmatched.ms), unmatched, 0),
            [None, Some(8.0), None]
        );
        assert_eq!(
            reference.neighboring_matches(&b, 1, settings_b),
            [Some(0), Some(2)]
        );
        assert_eq!(
            reference.neighboring_matches(&b, 2, settings_b),
            [Some(0), None]
        );
    }

    #[test]
    fn matched_snapshot_controls_move_the_shared_compare_cursor() {
        for (size, language, scheme) in [
            ((1568.0, 900.0), Language::English, Scheme::Dark),
            ((540.0, 520.0), Language::Chinese, Scheme::Light),
        ] {
            let mut state = State {
                width: size.0,
                ..State::default()
            };
            state.show_example();
            state.ui.language = language;
            state.ui.scheme = scheme;
            state.page = Page::Compare;
            Reference::pin(&mut state);
            let per_ms = state.shown_settings().samples_per_ms();
            let run = state.run.as_mut().unwrap();
            run.epochs
                .retain(|epoch| (4_000..=4_200).contains(&(epoch.start_sample / per_ms)));
            assert_eq!(run.epochs.len(), 3);
            run.epochs[1].start_sample += 50 * per_ms;
            for epoch in &mut run.epochs {
                epoch.telemetry.simulated = false;
            }
            state.select(1);
            let mut rt = Runtime::new(state, super::super::view, size, Env::default());
            rt.frame(0.4);
            rt.settle_all();
            rt.frame(0.3);
            let node = |rt: &Runtime<State>, key: &str| {
                rt.elements()
                    .into_iter()
                    .find(|el| !el.exiting && el.key.as_deref() == Some(key))
                    .unwrap_or_else(|| panic!("missing {key}"))
            };
            assert!(rt.find("compare-run-unmatched").is_some());
            assert_eq!(node(&rt, "compare-run-delta-0").text.as_deref(), Some("—"));
            assert_ne!(
                node(&rt, "compare-run-current-value-0").text.as_deref(),
                Some("—")
            );
            let (x, y) = rt.find("compare-run-next-match").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.3);
            rt.settle_all();
            rt.frame(0.3);
            assert_eq!(rt.state.cursor(), 2);
            assert!(rt.find("compare-run-unmatched").is_none());
            assert_eq!(
                node(&rt, "compare-run-time").text.as_deref(),
                Some("T + 4.200 s")
            );
            assert_eq!(node(&rt, "compare-run-delta-0").text.as_deref(), Some("+0"));
            for (locale, caption) in [
                (Language::Chinese, "当前 · 卫星与定位示例 · 模拟观测量"),
                (
                    Language::English,
                    "Current · Satellite & PVT demo · Simulated observations",
                ),
            ] {
                rt.update(move |s, _| s.ui.language = locale);
                rt.frame(0.3);
                rt.settle_all();
                rt.frame(0.3);
                for key in ["compare-run-reference", "compare-run-current"] {
                    let row = node(&rt, key);
                    assert!(
                        rt.elements().iter().any(|e| !e.exiting
                            && e.path.starts_with(&row.path)
                            && e.text.as_deref() == Some(caption)),
                        "{key} {caption}"
                    );
                }
                assert_eq!(rt.state.cursor(), 2);
                assert_eq!(node(&rt, "compare-run-delta-0").text.as_deref(), Some("+0"));
            }
            let plot = node(&rt, "compare-differences");
            let scatter = node(&rt, "compare-offset-plot");
            if size.0 > 540.0 {
                assert!(plot.visible[3] + 0.5 >= plot.rect[3]);
                assert!(plot.rect[0] < scatter.rect[0]);
            } else {
                assert!(plot.rect[1] < scatter.rect[1]);
            }
        }
    }
}

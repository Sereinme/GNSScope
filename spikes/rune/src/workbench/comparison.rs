//! Pin a reduced, immutable copy of one experiment for relative-time comparisons.
use super::*;
use crate::{config::Settings, receiver::Run};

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
        let (sum, n) = svs
            .iter()
            .filter_map(|sv| sv.cn0)
            .fold((0., 0), |(sum, n), v| (sum + v, n + 1));
        Some(Self {
            ms: r.epoch_ms(i, settings),
            values: [
                Some(svs.iter().filter(|s| s.doppler.is_some()).count() as f64),
                (n > 0).then(|| sum / n as f64),
                fix.map(|p| p.altitude_m),
                fix.and_then(|p| p.speed_mps),
                fix.and_then(|p| p.pdop),
                fix.and_then(|p| p.residual_rms_m),
            ],
        })
    }
}
pub(crate) struct Reference {
    name: String,
    settings: Settings,
    samples: Vec<Sample>,
}
impl Reference {
    fn pin(s: &mut State) {
        let (Some(r), Some(source)) = (s.display_run(), s.displayed_source()) else {
            return;
        };
        let settings = s.shown_settings();
        let id = s
            .history()
            .map_or_else(|| "Current".to_string(), |h| format!("#{}", h.entry.id));
        let name = format!("{id} · {} · {}", source.name(), source.format());
        let samples = (0..r.epochs.len())
            .filter_map(|i| Sample::at(r, i, settings))
            .collect();
        s.reference = Some(Self {
            name,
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
}
pub(super) fn view(s: &State, t: Theme) -> El {
    let mut head = row()
        .gap(7.)
        .center_y()
        .flex_wrap()
        .child(label("Run comparison", TITLE, t.ink))
        .child(el().grow(1.));
    head = head.child(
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
        )
        .on_press(Reference::pin),
    );
    let Some(reference) = &s.reference else {
        return panel(t).key("compare-runs").child(head).child(label("Pin a reference, then open another run in History. Samples are matched by elapsed time from the start of each file.",BODY,t.muted).wrap());
    };
    let head = head.child(
        button(t, "unpin-baseline", "Clear", false, false)
            .on_press(|s: &mut State| s.reference = None),
    );
    let mut root = panel(t)
        .gap(5.)
        .key("compare-runs")
        .child(head)
        .child(label(format!("A    {}", reference.name), MONO, t.cyan).truncate());
    let settings = s.shown_settings();
    let Some(current) = s
        .display_run()
        .and_then(|r| Sample::at(r, s.cursor(), settings))
    else {
        return root;
    };
    let Some(base) = reference.aligned(current.ms) else {
        return root.child(
            label(
                "No reference snapshot at this elapsed time. Choose a shared time on the ruler.",
                BODY,
                t.amber,
            )
            .wrap(),
        );
    };
    root = root.child(
        label(
            format!(
                "B    {}   ·   T + {}",
                s.displayed_source().map_or_else(String::new, Source::name),
                time_readout(current.ms)
            ),
            MONO,
            t.muted,
        )
        .truncate(),
    );
    let line = |title: &str, a: String, b: String, delta: String| {
        row()
            .gap(5.)
            .center_y()
            .child(label(title, BODY, t.muted).grow(1.).min_w(0.).truncate())
            .child(label(a, MONO, t.cyan).w(88.))
            .child(label(b, MONO, t.ink).w(88.))
            .child(label(delta, MONO, t.amber).w(86.))
    };
    root = root.child(divider(t)).child(line(
        "Elapsed-time match",
        "A".into(),
        "B".into(),
        "B − A".into(),
    ));
    let render =
        |x: Option<f64>, digits: usize| x.map_or_else(|| "—".into(), |v| format!("{v:.digits$}"));
    for (i, title) in [
        "Satellites tracked",
        "Mean C/N₀ · dB-Hz",
        "Height · m",
        "Speed · m/s",
        "PDOP",
        "Residual RMS · m",
    ]
    .into_iter()
    .enumerate()
    {
        let (a, b) = (base.values[i], current.values[i]);
        let digits = if i == 0 { 0 } else { 3 };
        let diff = a
            .zip(b)
            .map_or_else(|| "—".to_string(), |(a, b)| format!("{:+.digits$}", b - a));
        root = root.child(line(title, render(a, digits), render(b, digits), diff));
    }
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
        format!("Changed settings · {}", changed.join(", "))
    };
    root.child(divider(t)).child(
        label(
            format!("{detail}   ·   Relative differences at matched elapsed times"),
            BODY,
            t.muted,
        )
        .wrap(),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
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
}

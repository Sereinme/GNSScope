use super::*;
use crate::{Draft, Settings};
use gnss_core::io::IqFormat;
use rune::{FileDialogOptions, Tx};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize)]
struct Preset {
    version: u8,
    int16: bool,
    receiver: Settings,
}
impl Preset {
    fn draft(self) -> Result<Draft, String> {
        if self.version != 1 {
            return Err("Unsupported preset version".into());
        }
        let format = if self.int16 {
            IqFormat::Int16
        } else {
            IqFormat::Int8
        };
        if let Some([lat, lon, h]) = self.receiver.initial_position_lla_deg_m
            && (!(-90.0..=90.0).contains(&lat)
                || !(-180.0..=180.0).contains(&lon)
                || !h.is_finite())
        {
            return Err("Invalid initial coordinates".into());
        }
        let draft = Draft::new(self.receiver, format);
        draft.settings()?;
        Ok(draft)
    }
    fn read(path: &Path) -> Result<Draft, String> {
        let info = path.metadata().map_err(|e| e.to_string())?;
        if !info.is_file() || info.len() > 1024 * 1024 {
            return Err("Choose a GNSScope JSON preset under 1 MB".into());
        }
        let bytes = fs::read(path).map_err(|e| e.to_string())?;
        serde_json::from_slice::<Preset>(&bytes)
            .map_err(|e| e.to_string())?
            .draft()
    }
}
fn dialog(s: &State, title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: i18n::translated(s.ui.language, title),
        ..Default::default()
    }
    .filter("Receiver settings", &["json"])
}
pub(super) fn save(s: &mut State, tx: &mut Tx) {
    let (receiver, format) = if matches!(s.selection, Selection::Draft) {
        let Ok(settings) = s.draft.settings() else {
            s.draft_error = Some("Fix invalid settings before exporting".into());
            return;
        };
        (settings, s.draft.format)
    } else {
        (
            s.shown_settings(),
            s.displayed_source()
                .map_or(IqFormat::Int8, Source::encoding),
        )
    };
    let preset = Preset {
        version: 1,
        int16: matches!(format, IqFormat::Int16),
        receiver,
    };
    let mut opts = dialog(s, "Save receiver settings");
    opts.file_name = Some("GNSScope-receiver.json".into());
    tx.save_file(opts, move |s: &mut State, result, _| {
        let path = match result {
            Ok(Some(p)) => p,
            Ok(None) => return,
            Err(e) => {
                s.archive_error = Some(e.to_string());
                return;
            }
        };
        match serde_json::to_vec_pretty(&preset)
            .map_err(|e| e.to_string())
            .and_then(|bytes| fs::write(path, bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => s.notice = Some("Receiver preset saved".into()),
            Err(e) => s.archive_error = Some(e),
        }
    });
}
pub(super) fn load(s: &mut State, tx: &mut Tx) {
    tx.open_file(
        dialog(s, "Open receiver settings"),
        |s: &mut State, result, _| {
            let path = match result {
                Ok(Some(p)) => p,
                Ok(None) => return,
                Err(e) => {
                    s.archive_error = Some(e.to_string());
                    return;
                }
            };
            match Preset::read(&path) {
                Ok(draft) => {
                    s.open_draft();
                    s.draft.use_preset(draft);
                    s.notice = Some(
                        "Receiver preset loaded · Review the IQ format and sample rate".into(),
                    );
                }
                Err(e) => s.archive_error = Some(format!("Preset was not loaded · {e}")),
            }
        },
    );
}
pub(super) fn details(s: &State, t: Theme) -> El {
    let mut body = panel(t).key("draft-check").child(
        row()
            .center_y()
            .gap(ITEM_GAP)
            .flex_wrap()
            .child(label("Recording check", TITLE, t.ink).grow(1.))
            .child(
                icon_button(
                    t,
                    "load-settings",
                    "Load preset…",
                    Icon::Folder,
                    false,
                    false,
                )
                .on_press_tx(load),
            )
            .child(
                icon_button(
                    t,
                    "save-settings",
                    "Save preset…",
                    Icon::Export,
                    false,
                    s.draft.settings().is_err(),
                )
                .on_press_tx(save),
            ),
    );
    let cfg = match s.draft.file_settings(s.draft_path.as_deref()) {
        Ok(v) => v,
        Err(e) => {
            return body.child(
                label(e, BODY, t.danger)
                    .key("recording-check-error")
                    .role("status")
                    .wrap(),
            );
        }
    };
    let (encoding, bytes) = match s.draft.format {
        IqFormat::Int16 => ("Int16 LE", 4_u64),
        IqFormat::Int8 => ("Int8", 2),
    };
    let line = |title: &str, value: String| {
        row()
            .center_y()
            .gap(RELATED_GAP)
            .child(label(title, BODY, t.muted).grow(1.).min_w(0.).truncate())
            .child(label(value, MONO, t.ink))
    };
    let mut span = cfg.duration_ms as f64 / 1000.;
    if let Some(path) = &s.draft_path {
        let m = match path.metadata() {
            Ok(m) if m.is_file() => m,
            _ => {
                return body.child(
                    label(
                        "File is unavailable. Choose a readable IQ recording.",
                        BODY,
                        t.danger,
                    )
                    .wrap(),
                );
            }
        };
        let duration = (m.len() / bytes) as f64 / cfg.sample_rate_hz as f64;
        body = body.child(line(
            "Input file",
            format!("{:.2} MiB   /   {duration:.3} s", m.len() as f64 / 1048576.),
        ));
        if m.len() % bytes != 0 || m.len() < bytes {
            body = body.child(
                label(
                    "File size is inconsistent with the selected interleaved IQ format.",
                    BODY,
                    t.amber,
                )
                .wrap(),
            );
        }
        if cfg.l2() {
            span = duration;
        }
        let fraction = (span / duration.max(0.000001)).min(1.0) as f32;
        body = body.child(
            canvas_with(move |[w, h], _| {
                Shape::new().fill(
                    vec![[0., 0.], [w * fraction, 0.], [w * fraction, h], [0., h]],
                    t.cyan,
                )
            })
            .w_full()
            .h(4.)
            .radius(2.)
            .fill(t.grid),
        );
        span = span.min(duration);
    }
    let search = if cfg.prn == 0 {
        "All 32 GPS satellites".to_string()
    } else {
        format!("G{:02} · single channel", cfg.prn)
    };
    let summary = col()
        .gap(ITEM_GAP)
        .child(line("Encoding", format!("{encoding} · interleaved I/Q")))
        .child(line(
            "Sampling",
            format!("{:.3} Msps", cfg.sample_rate_hz as f64 / 1e6),
        ))
        .child(line("Window", format!("{span:.3} s")))
        .child(line(
            "Expected input",
            format!(
                "{:.1} MiB",
                span * cfg.sample_rate_hz as f64 * bytes as f64 / 1048576.
            ),
        ))
        .grow(1.)
        .min_w(0.);
    if cfg.l2c() {
        return body
            .child(line("GPS-L2C", "CM / CL · CNAV · PVT".into()))
            .child(summary);
    }
    if cfg.cm() {
        return body
            .child(line("GPS L2C CM", format!("G{:02}", cfg.prn)))
            .child(summary)
            .child(super::cm_view::limits(s, t));
    }
    let yes = |flag| if flag { "On" } else { "Off" };
    let receiver = col()
        .gap(ITEM_GAP)
        .child(line("Search", search))
        .child(line(
            "Doppler",
            format!(
                "±{:.0} Hz  /  {:.0} Hz",
                cfg.doppler_max_hz, cfg.doppler_step_hz
            ),
        ))
        .child(line(
            "PVT interval",
            format!("{} ms", cfg.pvt_output_rate_ms),
        ))
        .child(line(
            "Hatch  /  Kalman",
            format!(
                "{}  /  {}",
                yes(cfg.enable_carrier_smoothing),
                yes(cfg.enable_kalman)
            ),
        ))
        .grow(1.)
        .min_w(0.);
    let layout = if t.content_width >= 640. {
        row().gap(GROUP_GAP)
    } else {
        col().gap(GROUP_GAP)
    };
    body = body
        .child(divider(t))
        .child(layout.child(summary).child(receiver));
    if cfg.prn != 0 || span < 2. {
        body=body.child(label("Short or single-channel runs are for signal inspection. Use all PRNs and a longer recording for a position fix.",BODY,t.amber).wrap());
    }
    if let Some([lat, lon, h]) = cfg.initial_position_lla_deg_m {
        body = body.child(line(
            "Initial position",
            format!("{lat:.6}°  {lon:.6}°  {h:.1} m"),
        ));
    }
    body
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_preset_cannot_start_a_receiver() {
        let receiver = Settings {
            sample_rate_hz: 0,
            ..Default::default()
        };
        assert!(
            Preset {
                version: 1,
                int16: true,
                receiver
            }
            .draft()
            .is_err()
        );
        let receiver = Draft::default().settings().unwrap();
        let draft = Preset {
            version: 1,
            int16: true,
            receiver,
        }
        .draft()
        .unwrap();
        assert_eq!(draft.settings().unwrap(), receiver);
        assert!(matches!(draft.format, IqFormat::Int16));
    }
}

//! Compact PVT readout for the cursor epoch (two key/value columns).

use super::{
    ITEM_GAP, Model, READING_HEIGHT, RELATED_GAP, SECTION_RULE, analysis_section, clock, heading,
    kv, number,
};
use crate::workbench::{READING_LABEL, UI_DETAIL, fix_time::FixTime, literal};
use rune::{Align, El, col, el, row};

// The adjacent history has the same space as seven readings, a rule, and
// two quality rows. Its contents must never resize the pair during replay.
pub(super) const BODY_HEIGHT: f32 =
    9. * READING_HEIGHT + 2. * RELATED_GAP + SECTION_RULE + ITEM_GAP;

pub(super) fn view(m: &Model) -> El {
    let t = m.t;
    let fix = m.fix;
    let enu = m.track.points.get(m.cursor).copied().flatten();
    let dash = || "—".to_owned();
    let degrees = |value: Option<f64>| value.map_or_else(dash, |v| format!("{v:.7}°"));
    let metres = |value: Option<f64>, decimals: usize| {
        value.map_or_else(dash, |v| format!("{v:.decimals$} m"))
    };
    let time = FixTime::at(m.epochs.get(m.cursor).map(|e| &e.telemetry));
    let left = col()
        .min_w(176.0)
        .grow(1.0)
        .child(kv(
            "Fix",
            fix.map_or_else(
                || if m.has_run { "No fix".into() } else { dash() },
                |f| f.kind.clone(),
            ),
            if fix.is_some() { t.ink } else { t.quiet },
            t,
        ))
        .child(
            kv("GPS week", time.week, t.ink, t)
                .key("pvt-week")
                .help(&time.help),
        )
        .child(kv("GPS SOW", time.sow, t.ink, t).key("pvt-sow"))
        .child(
            row()
                .h(READING_HEIGHT)
                .center_y()
                .gap(ITEM_GAP)
                .child(literal("UTC", READING_LABEL, t.quiet))
                .child(
                    literal(time.utc, UI_DETAIL.features("'tnum' 1"), t.ink)
                        .key("pvt-utc")
                        .grow(1.)
                        .align(Align::End)
                        .help(time.help),
                ),
        )
        .child(kv(
            "Latitude",
            degrees(fix.map(|f| f.latitude_deg)),
            t.ink,
            t,
        ))
        .child(kv(
            "Longitude",
            degrees(fix.map(|f| f.longitude_deg)),
            t.ink,
            t,
        ))
        .child(kv("Height", metres(fix.map(|f| f.altitude_m), 2), t.ink, t));
    let right = col()
        .min_w(176.0)
        .grow(1.0)
        .child(kv("East", metres(enu.map(|p| p[0]), 2), t.ink, t))
        .child(kv("North", metres(enu.map(|p| p[1]), 2), t.ink, t))
        .child(kv("Up", metres(enu.map(|p| p[2]), 2), t.ink, t))
        .child(kv(
            "Speed",
            fix.and_then(|f| f.speed_mps)
                .map_or_else(dash, |v| format!("{v:.3} m/s")),
            t.ink,
            t,
        ))
        .child(kv("PDOP", number(fix.and_then(|f| f.pdop), 2), t.ink, t))
        .child(kv(
            "SVs used",
            fix.map_or_else(dash, |f| f.used.to_string()),
            t.ink,
            t,
        ))
        .child(kv(
            "Trk / vis",
            if m.has_run && m.telemetry {
                format!("{} / {}", m.tracked(), m.visible())
            } else {
                dash()
            },
            t.ink,
            t,
        ));
    let note = match m.track.reference {
        Some(k) => format!("ENU origin   ·   First fix at T+{}", clock(m.times[k])),
        None if m.has_run && m.telemetry => "No converged PVT fix in this run".into(),
        None => String::new(),
    };
    analysis_section("pvt-panel")
        .child(
            heading(t, super::Icon::Position, "PVT solution", note)
                .min_h(crate::workbench::CONTROL_SIZE),
        )
        .child(row().flex_wrap().gaps(8.0, 16.0).child(left).child(right))
        .child(el().w_full().h(SECTION_RULE).fill(t.grid))
        .child(
            col()
                .gap(ITEM_GAP)
                .child(
                    row()
                        .gaps(4.0, 16.0)
                        .flex_wrap()
                        .child(
                            kv("HDOP", number(fix.and_then(|p| p.hdop), 2), t.ink, t)
                                .min_w(176.0)
                                .grow(1.0),
                        )
                        .child(
                            kv("VDOP", number(fix.and_then(|p| p.vdop), 2), t.ink, t)
                                .min_w(176.0)
                                .grow(1.0),
                        ),
                )
                .child(
                    row()
                        .gaps(4.0, 16.0)
                        .flex_wrap()
                        .child(
                            kv(
                                "RMS",
                                metres(fix.and_then(|p| p.residual_rms_m), 2),
                                t.ink,
                                t,
                            )
                            .min_w(176.0)
                            .grow(1.0),
                        )
                        .child(
                            kv(
                                "Fix age",
                                fix.and_then(|p| p.age_ms)
                                    .map_or_else(dash, |a| format!("{a} ms")),
                                t.ink,
                                t,
                            )
                            .min_w(176.0)
                            .grow(1.0),
                        ),
                ),
        )
}

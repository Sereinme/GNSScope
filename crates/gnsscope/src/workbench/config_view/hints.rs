use super::*;

pub(super) fn field(state: &State, field: Field) -> Option<String> {
    let s = state.draft.options;
    if let Some(profile) = s.signal.search_profile() {
        return Some(cnav(state, field, profile));
    }
    let l = state.ui.language;
    if s.cm() {
        return Some("G01–G32".into());
    }
    if s.l1ca() {
        return Some(
            match field {
                Field::Rate => "1023–24000 kSps",
                Field::If => l.choose(
                    "Up to half the sample rate in either direction",
                    "绝对值不超过采样率的一半",
                ),
                Field::Duration => l.choose("At least 1 ms", "至少 1 ms"),
                Field::Prn => l.choose(
                    "0 for all or one PRN from 1 to 32",
                    "0 表示全部，或输入 1–32 中的单颗卫星号",
                ),
                Field::Integration => "1–40 ms",
                Field::Threshold => "1–100 ×",
                Field::DopplerMax => "1–100000 Hz",
                Field::DopplerStep => l.choose(
                    "1 Hz to the search half-width, at most 201 bins",
                    "1 Hz 至搜索半宽，最多 201 个频点",
                ),
                Field::Cold | Field::Reacq => "1–600000 ms",
                Field::Batch => "1–32",
                Field::Dll | Field::Pll => "0.05–100 Hz",
                Field::Spacing => "0.05–1 chip",
                Field::Cn0 => "2–1000",
                Field::Alpha | Field::Lock => "0–1",
                Field::MinCn0 => "0–80 dB-Hz",
                Field::Probation => "1–1000 ms",
                Field::Pvt => "1–60000 ms",
                Field::Week => l.choose(
                    "0–65535 · Enter a full GPS week within 511 weeks of the recording to resolve the 10-bit week. Leave blank if unknown.",
                    "0–65535 · 输入与录制日期相差不超过 511 周的完整 GPS 周号，用于展开 10 位广播周号。未知时留空。",
                ),
                _ => return None,
            }
            .into(),
        );
    }
    let bds = s.bds();
    let hint = match field {
        Field::Rate => "4092–40000 kSps",
        Field::If if state.draft.format.is_real() => l.choose(
            "Leave 2.046 MHz plus the Doppler range to DC and Nyquist.",
            "与零频和奈奎斯特频率均需相隔至少 2.046 MHz 加多普勒搜索半宽。",
        ),
        Field::If => l.choose("Carrier minus recording centre", "载频减去录制中心频率"),
        Field::Duration => l.choose("0 uses the entire recording", "0 表示处理整段录制"),
        Field::Prn if bds => l.choose(
            "C01–C63 · 0 or a list such as 1,6,11",
            "C01–C63 · 输入 0 或列表，如 1,6,11",
        ),
        Field::Prn => l.choose(
            "G01–G32 · 0 or a list such as 3,28",
            "G01–G32 · 输入 0 或列表，如 3,28",
        ),
        Field::Integration if bds => "1 / 2 / 3 / 4 ms",
        Field::Integration => "10 / 20 / 30 / 40 ms",
        Field::DopplerMax => l.choose(
            "Up to 10000 Hz in whole Doppler steps",
            "不超过 10000 Hz，须为多普勒步长的整数倍",
        ),
        Field::DopplerStep if bds => "125 / 250 / 500 Hz",
        Field::DopplerStep => "10 / 25 / 50 Hz",
        Field::Threshold => "8–100 ×",
        Field::Cold | Field::Reacq => l.choose(
            "Integration plus one code period to 60000 ms",
            "最短为积分时间加一个主码周期，最长 60000 ms",
        ),
        Field::Batch if bds => l.choose("1–63 · Round robin", "1–63 · 轮换搜索"),
        Field::Batch => l.choose("1–32 · Round robin", "1–32 · 轮换搜索"),
        Field::CodeGain => "0.01–0.5",
        Field::CarrierGain => "0.1–1",
        Field::Spacing if bds => l.choose(
            "0.05–0.5 chip per side, rounded to a sample",
            "每侧 0.05–0.5 码片，取整至采样点",
        ),
        Field::Spacing => l.choose(
            "0.05–0.2 chip per side, rounded to a sample",
            "每侧 0.05–0.2 码片，取整至采样点",
        ),
        Field::Cn0 => l.choose("1–1000 primary code periods", "1–1000 个主码周期"),
        Field::Alpha => l.choose(
            "0.01–1 · Weight of a new power correction",
            "0.01–1 · 新功率修正量的权重",
        ),
        Field::Lock => l.choose(
            "0–1 · Absolute cosine of carrier phase error",
            "0–1 · 载波相位误差余弦的绝对值",
        ),
        Field::MinCn0 => "0–80 dB-Hz",
        Field::Confirmation => l.choose("4–20 consecutive periods", "连续 4–20 个周期"),
        Field::LossPeriods => l.choose("1–3 consecutive failures", "连续 1–3 个不合格周期"),
        Field::TrackingPower => "6–100 ×",
        Field::Pvt if bds => "20–3000 ms",
        Field::Pvt => l.choose("20–3000 ms in 10 ms steps", "20–3000 ms，步长 10 ms"),
        _ => return None,
    };
    Some(hint.into())
}

fn cnav(state: &State, field: Field, profile: SearchProfile) -> String {
    let lang = state.ui.language;
    let l5 = state.draft.options.l5();
    let unit = field.info().2;
    let grid = |step, max| {
        format!(
            "{step}–{max} {unit} · {} {step} {unit}",
            lang.choose("step", "步长")
        )
    };
    let range = |r: std::ops::RangeInclusive<f64>| format!("{}–{} {unit}", r.start(), r.end());
    match field {
        Field::Rate => if l5 {
            "22000–80000 kSps"
        } else {
            "2500–32000 kSps"
        }
        .into(),
        Field::If => {
            if state.draft.format.is_real() {
                lang.choose(
                    "Signed IF · Keep the image outside the signal band",
                    "有符号中频 · 镜像须位于信号带外",
                )
                .into()
            } else {
                lang.choose("Carrier minus recording centre", "载频减去录制中心频率")
                    .into()
            }
        }
        Field::Duration => lang
            .choose("0 uses the entire recording", "0 表示处理整段录制")
            .into(),
        Field::Prn => lang
            .choose(
                "0–32 · A single PRN cannot give a fix",
                "0–32 · 单星无法定位",
            )
            .into(),
        Field::Integration => if l5 { "4–20 ms" } else { "20 / 40 / 60 ms" }.into(),
        Field::DopplerMax => grid(
            state.draft.inputs[Field::DopplerStep as usize]
                .text
                .trim()
                .parse::<u32>()
                .ok()
                .filter(|v| *v > 0)
                .unwrap_or(profile.doppler_step_hz),
            SearchProfile::MAX_HZ,
        ),
        Field::DopplerStep => if l5 {
            "125 / 250 / 500 Hz"
        } else {
            "5 / 10 / 25 Hz"
        }
        .into(),
        Field::Reacq if l5 => format!(
            "{} · {}",
            grid(profile.rescan_step_ms, SearchProfile::MAX_RESCAN_MS),
            lang.choose(
                "Without lock, blind scans run every second. Other PRNs still check interference.",
                "无锁定时每秒盲搜，仍用其他 PRN 检查干扰。"
            )
        ),
        Field::Cold | Field::Reacq => grid(profile.rescan_step_ms, SearchProfile::MAX_RESCAN_MS),
        Field::Batch => lang.choose("1–32 · Round robin", "1–32 · 轮换搜索").into(),
        Field::Cn0 => lang
            .choose("1–100 · 20 ms per sample", "1–100 · 每个样本 20 ms")
            .into(),
        Field::MinCn0 => "0–60 dB-Hz".into(),
        Field::Coherence => if l5 { "0.3–1" } else { "0.6–1" }.into(),
        Field::Confirmation => lang
            .choose("3–7 consecutive CM symbols", "连续 3–7 个 CM 符号")
            .into(),
        Field::LossPeriods => lang
            .choose("1–3 consecutive failures", "连续 1–3 个不合格周期")
            .into(),
        Field::Pvt => grid(20, gnss_core::receiver::CnavConfig::MAX_OUTPUT_MS),
        Field::CodeGain => "0.01–0.35".into(),
        Field::CarrierGain => format!(
            "0.1–0.8 · {}",
            if l5 {
                lang.choose("frequency correction", "频率修正")
            } else {
                lang.choose("phase correction", "相位修正")
            }
        ),
        Field::TapRadius => format!(
            "1–{} · {}",
            if l5 { 2 } else { 4 },
            lang.choose("samples on each side", "准时点两侧各自的采样数")
        ),
        Field::Alpha => lang
            .choose("0.01–1 · 1 disables smoothing", "0.01–1 · 1 关闭平滑")
            .into(),
        Field::Threshold => format!(
            "{}–{} ×",
            profile.defaults.min_peak_ratio,
            SearchProfile::MAX_RATIO
        ),
        Field::TrackingPower => format!(
            "{} · {}",
            range(CnavQuality::TRACKING_POWER),
            lang.choose("20 ms power / energy", "20 ms 相关功率 / 输入能量")
        ),
        Field::RangeCn0 => format!(
            "{} · {}",
            range(CnavQuality::RANGE_CN0),
            lang.choose("minimum for a range", "伪距准入下限")
        ),
        Field::FixSatellites => format!(
            "{}–{} · {}",
            CnavQuality::FIX_SATELLITES.start(),
            CnavQuality::FIX_SATELLITES.end(),
            lang.choose("after exclusions", "剔除异常值后的卫星数")
        ),
        Field::VelocityResidual => format!(
            "{} · {}",
            range(CnavQuality::VELOCITY_RESIDUAL),
            lang.choose("limit per satellite", "单星上限，仅约束速度解")
        ),
        _ => unreachable!(),
    }
}

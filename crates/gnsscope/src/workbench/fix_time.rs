//! All L1 C/A readouts use the selected solution's clock, including during replay.
use crate::{
    i18n,
    telemetry::{Telemetry, utc_stamp},
};

pub(super) struct FixTime {
    pub week: String,
    pub sow: String,
    pub utc: String,
    pub help: String,
    pub gps: String,
}

impl FixTime {
    pub fn at(epoch: Option<&Telemetry>) -> Self {
        let Some((epoch, fix)) = epoch.and_then(|e| Some((e, e.position.as_ref()?))) else {
            return Self {
                week: "—".into(),
                sow: "—".into(),
                utc: "—".into(),
                gps: "—".into(),
                help: i18n::tr("Needs a position fix"),
            };
        };
        let sow = fix.gps_time.filter(|s| (0.0..604_800.).contains(s));
        let ms = sow.map(|s| (s * 1000.).round() / 1000.);
        let next = u16::from(ms == Some(604_800.));
        let sow = ms.map_or_else(
            || "—".into(),
            |s| format!("{:.3} s", s.rem_euclid(604_800.)),
        );
        let full = fix.gps_week.and_then(|w| w.checked_add(next));
        let mut week = "—".to_owned();
        let mut gps = format!("SOW {sow}");
        let mut help = "UTC at the clock-corrected solution epoch.";
        let utc = if fix.week_conflict {
            help = "Check the recording date, reference week and navigation file. The week sources disagree or the reference is ambiguous.";
            i18n::tr("Week conflict")
        } else if let Some(absolute) = full {
            week = absolute.to_string();
            gps = format!("wk {week} {sow}");
            fix.utc
                .clone()
                .or_else(|| utc_stamp(fix.gps_week?, ms?))
                .unwrap_or_else(|| "—".into())
        } else if ms.is_some() {
            // Older snapshots contain raw LNAV fields but no modulo week at the
            // solution epoch. Only show a unanimous broadcast value as such.
            let low = fix
                .gps_week_mod_1024
                .filter(|&w| w < 1024)
                .map(|w| (w + next) % 1024)
                .or_else(|| {
                    let mut weeks = epoch
                        .nav
                        .iter()
                        .filter_map(|nav| Some(nav.ephemeris.as_ref()?.week));
                    let first = weeks.next()?;
                    (first < 1024 && weeks.all(|w| w == first)).then_some(first)
                });
            if let Some(low) = low {
                week = format!("{low} ({})", i18n::tr("10-bit"));
                gps = format!("{week} {sow}");
            }
            help = "LNAV repeats every 1024 weeks. Choose a recording date or reference week under PVT and run again to resolve UTC.";
            fix.utc
                .clone()
                .unwrap_or_else(|| i18n::tr("Need reference week"))
        } else {
            gps = "—".into();
            help = "Solution time was not recorded.";
            fix.utc.clone().unwrap_or_else(|| "—".into())
        };
        Self {
            week,
            sow,
            utc,
            gps,
            help: i18n::tr(help),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::Language;

    #[test]
    fn milliseconds_carry_across_a_leap_second_midnight_and_week_boundary() {
        for (sow, expected) in [
            (16.9994, "2016-12-31 23:59:59.999"),
            (16.9996, "2016-12-31 23:59:60.000"),
            (17.9996, "2017-01-01 00:00:00.000"),
            (86417.9996, "2017-01-02 00:00:00.000"),
        ] {
            assert_eq!(utc_stamp(1930, sow).as_deref(), Some(expected));
        }
        let mut epoch = crate::demo::run().epochs.pop().unwrap().telemetry;
        let fix = epoch.position.as_mut().unwrap();
        fix.utc = None;
        fix.gps_time = Some(604_799.999_6);
        fix.gps_week = Some(2047);
        let time = FixTime::at(Some(&epoch));
        assert_eq!(time.week, "2048");
        assert_eq!(time.sow, "0.000 s");
        assert_eq!(time.utc, "2019-04-06 23:59:42.000");
        let fix = epoch.position.as_mut().unwrap();
        fix.gps_week = None;
        fix.gps_week_mod_1024 = Some(1023);
        let time = i18n::render(Language::Chinese, || FixTime::at(Some(&epoch)));
        assert_eq!(time.week, "0 (10 位)");
        assert_eq!(time.utc, "需参考周");
    }

    #[test]
    fn legacy_week_readout_requires_agreement_and_does_not_modify_the_snapshot() {
        let mut epoch = crate::demo::run().epochs.pop().unwrap().telemetry;
        let fix = epoch.position.as_mut().unwrap();
        fix.utc = None;
        fix.gps_week = None;
        for n in epoch.nav.iter_mut().take(2) {
            n.ephemeris = Some(crate::telemetry::EphemerisInfo {
                iode: 1,
                iodc: 1,
                toe: 115200.,
                week: 387,
                health: 0,
                accuracy: 1,
            });
        }
        let json = serde_json::to_string(&epoch).unwrap();
        assert!(!json.contains("week_conflict") && !json.contains("gps_week_mod_1024"));
        let mut replay: Telemetry = serde_json::from_str(&json).unwrap();
        let before = serde_json::to_string(&replay).unwrap();
        let time = FixTime::at(Some(&replay));
        assert_eq!(time.week, "387 (10-bit)");
        assert_eq!(time.utc, "Need reference week");
        assert_eq!(serde_json::to_string(&replay).unwrap(), before);
        replay
            .nav
            .iter_mut()
            .find_map(|n| n.ephemeris.as_mut())
            .unwrap()
            .week = 388;
        assert_eq!(FixTime::at(Some(&replay)).week, "—");
        replay.position.as_mut().unwrap().week_conflict = true;
        assert_eq!(FixTime::at(Some(&replay)).utc, "Week conflict");
        replay.position = None;
        let empty = FixTime::at(Some(&replay));
        assert_eq!([empty.week, empty.sow, empty.utc, empty.gps], ["—"; 4]);
    }
}

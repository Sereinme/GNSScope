//! L1 C/A rollover inputs. Only automatic timestamps are tied to a source file.
use super::{Draft, Settings};
use chrono::{NaiveDate, NaiveDateTime, Timelike};
use gnss_core::pvt::{continuous::RecordingTime as Check, time::gps_time_from_unix_utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WeekMode {
    Auto,
    Date,
    Manual,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Field, Signal};
    use rune::TextEdit;

    #[test]
    fn valid_dates_supply_only_a_coarse_week_and_invalid_dates_never_fall_back() {
        let mut draft = Draft {
            week_mode: WeekMode::Date,
            ..Draft::default()
        };
        draft.inputs[Field::Week as usize] = TextEdit::new("1999");
        for bad in [
            "",
            "1979-12-31",
            "1980-01-05",
            "2026-02-29",
            "2026-00-00",
            "2026-9-7",
            "2026/09/07",
            "9999-01-01",
        ] {
            draft.recording_date = TextEdit::new(bad);
            assert!(draft.settings().is_err(), "{bad}");
        }
        for (date, week) in [
            ("1980-01-06", 0),
            ("2019-04-06", 2047),
            ("2019-04-07", 2048),
            ("2024-02-29", 2303),
            ("2026-07-01", 2425),
            ("2026-09-07", 2435),
        ] {
            draft.recording_date = TextEdit::new(date);
            let cfg = draft.settings().unwrap();
            assert_eq!(cfg.week_mode(), WeekMode::Date);
            assert_eq!(cfg.gps_week_rollover_reference, None);
            assert_eq!(cfg.reference_week(), Some(week));
            let pvt = cfg.receiver().continuous_pvt;
            assert_eq!(pvt.gps_week_rollover_reference, Some(week));
            assert!(pvt.recording_time.is_none());
        }
        for signal in [
            Signal::L2c,
            Signal::L5,
            Signal::L1c,
            Signal::B1i,
            Signal::Cm,
        ] {
            draft.select_signal(signal);
            assert!(draft.settings().unwrap().recording_time.is_none());
        }
        draft.select_signal(Signal::L1);
        assert_eq!(draft.settings().unwrap().reference_week(), Some(2435));
        draft.week_mode = WeekMode::Manual;
        assert_eq!(draft.settings().unwrap().reference_week(), Some(1999));
        draft.week_mode = WeekMode::Auto;
        assert_eq!(draft.settings().unwrap().reference_week(), None);
    }

    #[test]
    fn only_explicit_unambiguous_utc_is_automatic() {
        let parse = RecordingTime::parse;
        for ignored in [
            "DATE=19/11/2021\nTIME=17:22",
            "[channel C]\nUTC=2026-09-07T08:12:00Z",
            "# UTC=2026-09-07T08:12:00Z",
        ] {
            assert_eq!(parse(ignored), None);
        }
        for invalid in [
            "UTC=2026-02-29T00:00:00Z",
            "UTC=1979-01-01T00:00:00Z",
            "UTC=2026-09-07T08:12:00",
            "UTC_LOCK_TIME=",
            "UTC=2026-09-07T08:12:00Z\nutc=2026-09-07T08:12:00Z",
            "UTC=2026-09-07T08:12:00Z\nUTC_LOCK_TIME=2021-11-19 08:12:00",
        ] {
            assert_eq!(parse(invalid), Some(RecordingTime::Conflict));
        }
        for (text, week) in [
            ("\u{feff}[notes]\r\nUTC=2026-12-18T02:32:40Z", 2449),
            (
                "[Notes]\nDATE=19/11/2021\n UTC_LOCK_TIME =2026-09-07 08:15:12",
                2435,
            ),
            (
                "[recording]\nutc=2019-04-07T07:59:41+08:00\nUTC_LOCK_TIME=2019-04-07 00:00:12",
                2047,
            ),
            ("UTC=2019-04-06T23:59:42.500Z", 2048),
        ] {
            assert_eq!(parse(text).unwrap().week(), Some(week));
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) enum RecordingTime {
    Date(NaiveDate),
    Utc(NaiveDateTime),
    UtcLockTime(NaiveDateTime),
    Conflict,
}

pub(crate) fn date_week(day: NaiveDate) -> Option<u16> {
    let midnight = day.and_hms_opt(0, 0, 0)?.and_utc();
    Some(gps_time_from_unix_utc(midnight.timestamp())?.week)
}

impl Draft {
    pub fn date(&self) -> Option<NaiveDate> {
        let text = self.recording_date.text.trim();
        let date = text.parse::<NaiveDate>().ok()?;
        (date.to_string() == text && date_week(date).is_some()).then_some(date)
    }
}

impl Settings {
    pub fn week_mode(self) -> WeekMode {
        match self.recording_time {
            Some(RecordingTime::Date(_)) => WeekMode::Date,
            None if self.gps_week_rollover_reference.is_some() => WeekMode::Manual,
            _ => WeekMode::Auto,
        }
    }

    pub fn reference_week(self) -> Option<u16> {
        match self.recording_time {
            Some(time) => time.week(),
            None => self.gps_week_rollover_reference,
        }
    }
}

impl RecordingTime {
    pub fn week(self) -> Option<u16> {
        match self {
            Self::Date(day) => date_week(day),
            Self::Utc(time) | Self::UtcLockTime(time) => {
                Some(gps_time_from_unix_utc(time.and_utc().timestamp())?.week)
            }
            Self::Conflict => None,
        }
    }

    pub(super) fn check(self) -> Option<Check> {
        match self {
            Self::Date(_) => None,
            Self::Conflict => Some(Check::Conflict),
            Self::Utc(time) | Self::UtcLockTime(time) => {
                gps_time_from_unix_utc(time.and_utc().timestamp()).map(Check::Known)
            }
        }
    }

    /// Only explicitly UTC fields from a unique, same-stem sidecar. The LabSat
    /// DATE/TIME pair may reflect an unset recorder clock. A lock can follow
    /// sample zero, so compare timestamps across midnight, not their date strings.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut section = "";
        let mut start = None;
        let mut lock = None;
        for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
            if line.starts_with('[') {
                section = line;
                continue;
            }
            if !["", "[notes]", "[recording]"]
                .iter()
                .any(|s| section.eq_ignore_ascii_case(s))
            {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            let (slot, parsed) = if key.trim().eq_ignore_ascii_case("UTC") {
                (
                    &mut start,
                    chrono::DateTime::parse_from_rfc3339(value)
                        .ok()
                        .map(|t| t.naive_utc()),
                )
            } else if key.trim().eq_ignore_ascii_case("UTC_LOCK_TIME") {
                (
                    &mut lock,
                    NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S%.f").ok(),
                )
            } else {
                continue;
            };
            let Some(time) = parsed.filter(|t| {
                t.nanosecond() < 1_000_000_000
                    && gps_time_from_unix_utc(t.and_utc().timestamp()).is_some()
            }) else {
                return Some(Self::Conflict);
            };
            if slot.replace(time).is_some() {
                return Some(Self::Conflict);
            }
        }
        match (start, lock) {
            (Some(a), Some(b)) if (b - a).num_seconds().abs() >= 302_400 => Some(Self::Conflict),
            (Some(time), _) => Some(Self::Utc(time)),
            (_, Some(time)) => Some(Self::UtcLockTime(time)),
            _ => None,
        }
    }
}

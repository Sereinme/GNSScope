use super::*;
use crate::config::{RecordingTime, WeekMode, date_week};
use crate::preferences::Language;
use crate::workbench::{controls, popup, value_input};
use chrono::{Datelike, Days, Months, NaiveDate};
use rune::{HasPopup, Key, Side, TextEdit, Tx};

const PICK: &str = "pick-recording-date";
const CALENDAR: &str = "recording-calendar";

pub(super) fn title(l: Language) -> &'static str {
    l.choose("Week source", "周号来源")
}

impl WeekMode {
    pub(in crate::workbench) fn title(self, l: Language) -> &'static str {
        match self {
            Self::Auto => l.choose("Auto", "自动识别"),
            Self::Date => l.choose("Recording date", "指定录制日期"),
            Self::Manual => l.choose("Manual week", "手动参考周"),
        }
    }

    pub(super) fn description(self, l: Language) -> &'static str {
        match self {
            Self::Auto => l.choose("Use UTC in the matching INI or a matching RINEX ephemeris.", "使用同名 INI 中的 UTC 或匹配的 RINEX 星历。"),
            Self::Date => l.choose("Choose an approximate date within 511 weeks of the recording. The signal supplies the fix time.", "日期与录制时间相差不超过 511 周即可。定位时间由信号解算。"),
            Self::Manual => l.choose("Enter a full GPS week within 511 weeks of the recording.", "输入与录制时间相差不超过 511 周的完整 GPS 周号。"),
        }
    }
}

pub(super) fn controls(state: &State, t: Theme, settings: Settings, editing: bool) -> El {
    let l = state.ui.language;
    let draft = &state.draft;
    let mode = if editing {
        draft.week_mode
    } else {
        settings.week_mode()
    };
    let source = if editing {
        row()
            .center_y()
            .gap(ITEM_GAP)
            .child(
                literal(title(l), UI_BODY, t.muted)
                    .key("week-source-label")
                    .grow(1.),
            )
            .child(policy::trigger(state, t))
    } else {
        readout_row(title(l), mode.title(l), t).key("snapshot-week-source")
    };
    let mut group = col().gap(ITEM_GAP).child(source);
    let reference = |week: u16| {
        readout_row("GPS reference week", week.to_string(), t).key(if editing {
            "reference-week-preview"
        } else {
            "snapshot-gps-week-reference"
        })
    };
    let hint = |text: &str, warn| {
        literal(text, SECONDARY, if warn { t.amber } else { t.muted })
            .key("week-source-description")
            .role("status")
            .wrap()
    };
    if !editing && let Some(week) = settings.reference_week() {
        group = group.child(reference(week));
    }
    match mode {
        WeekMode::Manual if editing => group.child(input(state, Field::Week, t)),
        WeekMode::Manual => group,
        WeekMode::Date if editing => group
            .child(date_editor(state, t))
            .children(draft.date().and_then(date_week).map(reference))
            .child(hint(mode.description(l), false)),
        WeekMode::Date => {
            if let Some(RecordingTime::Date(date)) = settings.recording_time {
                group = group.child(
                    readout_row(l.choose("Date", "录制日期"), date.to_string(), t)
                        .key("snapshot-recording-date"),
                );
            }
            group
        }
        WeekMode::Auto => {
            let time = if editing {
                draft.detected_time
            } else {
                settings.recording_time
            };
            if editing && let Some(week) = time.and_then(RecordingTime::week) {
                group = group.child(reference(week));
            }
            let nav = if editing {
                None
            } else {
                state
                    .display_run()
                    .and_then(|r| r.epochs.get(state.cursor()))
                    .and_then(|e| e.telemetry.nav_global.as_ref())
            };
            let mut message = match time {
                Some(RecordingTime::Utc(utc)) => format!("INI · UTC · {utc}"),
                Some(RecordingTime::UtcLockTime(utc)) => format!("INI · UTC_LOCK_TIME · {utc}"),
                Some(RecordingTime::Conflict) => l.choose(
                    "Invalid or conflicting INI times. Check the file or choose a recording date.",
                    "INI 时间无效或存在冲突。请核对文件或指定录制日期。" ).into(),
                _ if !editing => String::new(),
                _ if state.draft_path.is_none() => return group.child(hint(mode.description(l), false)),
                _ => l.choose("No INI time. A matching RINEX ephemeris or a recording date can resolve UTC.", "未找到 INI 授时信息。可用匹配的 RINEX 星历或指定录制日期来确定 UTC。" ).into(),
            };
            if let Some(nav) = nav
                && let Some(path) = nav.rinex_week_source.as_ref().or(nav.rinex_source.as_ref())
            {
                let label = if nav.rinex_week_source.is_some() {
                    l.choose("RINEX week check", "RINEX 周号核对")
                } else {
                    l.choose("RINEX loaded", "已加载 RINEX")
                };
                let name = std::path::Path::new(path)
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                if !message.is_empty() {
                    message.push('\n');
                }
                message.push_str(&format!("{label} · {name}"));
            }
            if message.is_empty() {
                message = l
                    .choose("No recording date supplied", "未提供录制日期")
                    .into();
            }
            group.child(hint(&message, time == Some(RecordingTime::Conflict)))
        }
    }
}

fn date_editor(state: &State, t: Theme) -> El {
    let l = state.ui.language;
    let title = l.choose("Recording date", "录制日期");
    let open = state.panels.calendar.is_some();
    let help = WeekMode::Date.description(l);
    let field = value_input(t, &state.draft.recording_date)
        .key("config-recording-date")
        .label(title)
        .description(help)
        .help(help)
        .help_delay(super::super::HELP_DELAY)
        .w(104.)
        .min_w(104.)
        .placeholder("YYYY-MM-DD", t.quiet)
        .on_edit(|s: &mut State| &mut s.draft.recording_date)
        .on_input_change(|s: &mut State, _| s.draft_error = None);
    let choose = icon_button(
        t,
        PICK,
        l.choose("Choose recording date", "选择录制日期"),
        Icon::Calendar,
        open,
        false,
    )
    .has_popup(HasPopup::Dialog)
    .controls(CALENDAR)
    .expanded(open);
    row()
        .center_y()
        .gap(ITEM_GAP)
        .child(literal(l.choose("Date", "录制日期"), ROW_LABEL, t.muted).grow(1.))
        .child(field)
        .child(
            row()
                .key(controls::menu_anchor(PICK))
                .child(activate_button(choose, |s, tx| {
                    // Today's month is only a browsing position. Opening or cancelling the
                    // calendar must never supply a timestamp to the receiver.
                    let day = s
                        .draft
                        .date()
                        .or_else(|| match s.draft.detected_time {
                            Some(RecordingTime::Utc(time) | RecordingTime::UtcLockTime(time)) => {
                                Some(time.date())
                            }
                            _ => None,
                        })
                        .unwrap_or_else(|| chrono::Utc::now().date_naive());
                    s.panels.calendar = Some(day);
                    tx.focus(day_key(day), tx.by_keys());
                })),
        )
}

fn day_key(date: NaiveDate) -> String {
    format!("calendar-{date}")
}

fn dismiss(s: &mut State, tx: &mut Tx) {
    s.panels.calendar = None;
    tx.return_focus(PICK, tx.by_keys() || tx.focus_visible());
}

fn change_month(date: NaiveDate, delta: i32) -> Option<NaiveDate> {
    let months = Months::new(delta.unsigned_abs());
    let next = if delta > 0 {
        date.checked_add_months(months)?
    } else {
        date.checked_sub_months(months)?
    };
    let start = NaiveDate::from_ymd_opt(1980, 1, 6).unwrap();
    let end = start + Days::new(65536 * 7 - 1);
    (next.with_day(1)? <= end && next >= start.with_day(1)?).then(|| next.clamp(start, end))
}

pub(super) fn calendar(state: &State, t: Theme, date: NaiveDate) -> El {
    let l = state.ui.language;
    let selected = state.draft.date();
    let nav = |key, title, icon, delta| {
        let next = change_month(date, delta);
        let button = icon_button(t, key, title, icon, false, next.is_none());
        activate_button(button, move |s, _| {
            if let Some(day) = next {
                s.panels.calendar = Some(day);
            }
        })
    };
    let header = row()
        .center_y()
        .child(nav(
            "calendar-prev-year",
            l.choose("Previous year", "上一年"),
            Icon::First,
            -12,
        ))
        .child(nav(
            "calendar-prev-month",
            l.choose("Previous month", "上个月"),
            Icon::Previous,
            -1,
        ))
        .child(
            literal(date.format("%Y-%m").to_string(), MONO, t.ink)
                .key("calendar-month")
                .align(Align::Center)
                .grow(1.),
        )
        .child(nav(
            "calendar-next-month",
            l.choose("Next month", "下个月"),
            Icon::Next,
            1,
        ))
        .child(nav(
            "calendar-next-year",
            l.choose("Next year", "下一年"),
            Icon::Last,
            12,
        ));
    let mut popup = popup(t)
        .key(CALENDAR)
        .role("dialog")
        .label(l.choose("Recording date", "录制日期"))
        .w(212.)
        .padding(8.)
        .gap(2.)
        .anchored_fit(
            controls::menu_anchor(PICK),
            Side::Bottom,
            Align::End,
            ITEM_GAP,
        )
        .anchored_in("configuration-dock")
        .anchored_round()
        .raise()
        .modal_tx(true, dismiss)
        .modal_secondary_repost(false)
        .modal_wheel_outside(true)
        .child(header);
    let mut weekdays = row();
    for name in l
        .choose("Su Mo Tu We Th Fr Sa", "日 一 二 三 四 五 六")
        .split_whitespace()
    {
        weekdays = weekdays.child(
            literal(name, SECONDARY, t.muted)
                .w(28.)
                .align(Align::Center),
        );
    }
    popup = popup.child(weekdays);
    let first = date.with_day(1).unwrap();
    let mut day = first - Days::new(u64::from(first.weekday().num_days_from_sunday()));
    while day <= date || day.month() == date.month() {
        let mut week = row();
        for _ in 0..7 {
            let d = day;
            day = day.succ_opt().unwrap();
            if d.month() != date.month() || date_week(d).is_none() {
                week = week.child(rune::el().size(28., 24.));
                continue;
            }
            let active = selected == Some(d);
            let mut button = controls::choice_target(t, active)
                .key(day_key(d))
                .label(d.to_string())
                .w(28.)
                .center()
                .child(literal(
                    d.day().to_string(),
                    UI_BODY,
                    if active { t.cyan } else { t.ink },
                ))
                .on_key(move |s: &mut State, event, tx| {
                    let step = if event.mods.shift { 12 } else { 1 };
                    let next = match event.key {
                        Key::Left => d.pred_opt(),
                        Key::Right => d.succ_opt(),
                        Key::Up => d.checked_sub_days(Days::new(7)),
                        Key::Down => d.checked_add_days(Days::new(7)),
                        Key::PageUp => change_month(d, -step),
                        Key::PageDown => change_month(d, step),
                        _ => return false,
                    };
                    if let Some(next) = next.filter(|&d| date_week(d).is_some()) {
                        s.panels.calendar = Some(next);
                        tx.focus(day_key(next), true);
                    }
                    true
                });
            if active {
                button = button.fill(t.cyan.alpha(0.12));
            }
            week = week.child(activate_button(button, move |s, tx| {
                s.draft.recording_date = TextEdit::new(d.to_string());
                s.draft_error = None;
                dismiss(s, tx);
            }));
        }
        popup = popup.child(week);
    }
    popup
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_clamps_to_day_of_month_and_never_selects_an_invalid_week() {
        let day = |text: &str| text.parse::<NaiveDate>().unwrap();
        assert_eq!(change_month(day("2024-01-31"), 1), Some(day("2024-02-29")));
        assert_eq!(
            change_month(day("2024-02-29"), -12),
            Some(day("2023-02-28"))
        );
        assert_eq!(change_month(day("1980-02-01"), -1), Some(day("1980-01-06")));
        assert_eq!(change_month(day("1980-01-31"), -1), None);
        assert_eq!(change_month(day("3235-12-31"), 1), Some(day("3236-01-12")));
        assert_eq!(change_month(day("3236-01-12"), 1), None);
    }
}

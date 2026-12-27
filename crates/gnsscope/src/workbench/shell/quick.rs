use super::*;
use crate::actions::EventSatellite;
use crate::loss::{History, Incident};
use crate::preferences::Language;
use crate::telemetry::{event_kind, event_prn};

#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
enum Metric {
    Cn0 = 0,
    Doppler = 1,
    Pll = 2,
    Dll = 3,
}

impl Metric {
    fn label(self, language: Language) -> &'static str {
        match self {
            Self::Cn0 => "C/N₀",
            Self::Doppler => language.choose("Doppler", "多普勒"),
            Self::Pll => "PLL",
            Self::Dll => "DLL",
        }
    }
}

enum Query {
    Tracking(u8, Option<Metric>),
    Time(f64),
    Pdop,
    Incident(Option<Incident>),
}

pub(super) struct Jump {
    target: Target,
    pub(super) title: String,
}

enum Target {
    Component(u8),
    Tracking {
        prn: u8,
        metric: Option<Metric>,
        epoch: usize,
    },
    Time(usize),
    Position,
    Event {
        epoch: usize,
        prn: Option<u8>,
        filter: &'static str,
    },
}

impl Jump {
    pub(super) fn apply(self, s: &mut State) {
        s.experiments_open = false;
        s.dock = Dock::Analysis;
        s.close_research();
        s.navigate(|s| self.apply_jump(s));
    }

    fn apply_jump(self, s: &mut State) {
        s.shortcuts = false;
        match self.target {
            Target::Component(prn) => s.set_focus_prn(Some(prn)),
            Target::Tracking { prn, metric, epoch } => {
                s.choose_page(Page::Tracking);
                s.select(epoch);
                s.set_focus_prn(Some(prn));
                if let Some(metric) = metric {
                    s.diagnostics.set_tracking_metric(metric as usize);
                }
            }
            Target::Time(ms) => {
                s.goto_ms(ms);
                s.transport.event_reveal = s.transport.event_reveal.wrapping_add(1);
            }
            Target::Position => s.choose_page(Page::Position),
            Target::Event { epoch, prn, filter } => {
                s.choose_page(Page::Tracking);
                s.select(epoch);
                s.set_focus_prn(prn);
                s.transport.events.kind = Some(filter.into());
                if filter == Incident::Restored.key() {
                    s.transport.events.raw = false;
                }
                s.transport.events.satellite = EventSatellite::All;
                s.transport.events.picker = None;
                s.transport.events.expanded = None;
                s.transport.event_log = true;
            }
        }
    }
}

fn parse(text: &str, language: Language) -> Option<Result<Query, &'static str>> {
    let text = text.trim().to_ascii_lowercase();
    match text.as_str() {
        "pdop" => return Some(Ok(Query::Pdop)),
        "loss" | "失锁" => return Some(Ok(Query::Incident(None))),
        "reacq" | "重捕" => return Some(Ok(Query::Incident(Some(Incident::Reacquiring)))),
        _ => {}
    }
    if let Some(incident) = Incident::FILTERS.into_iter().find(|class| {
        text == class.key()
            || text == class.label().to_ascii_lowercase()
            || text == i18n::translated(language, class.label()).to_ascii_lowercase()
    }) {
        return Some(Ok(Query::Incident(Some(incident))));
    }
    let mut words = text.split_whitespace();
    let first = words.next()?;
    if let Some(digits) = first
        .strip_prefix('g')
        .filter(|s| s.starts_with(|c: char| c.is_ascii_digit()))
    {
        let Some(prn) = digits
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=32).contains(n) && digits.len() <= 2)
        else {
            return Some(Err(language.choose(
                "Use a GPS satellite from G01 to G32.",
                "请输入 G01 至 G32 的 GPS 卫星号。",
            )));
        };
        let metric = words.next();
        let metric = match (metric, words.next()) {
            (None, _) => None,
            (Some("c/n0" | "cn0" | "c/n₀" | "cn₀"), None) => Some(Metric::Cn0),
            (Some("doppler" | "多普勒"), None) => Some(Metric::Doppler),
            (Some("pll"), None) => Some(Metric::Pll),
            (Some("dll"), None) => Some(Metric::Dll),
            _ => {
                return Some(Err(language.choose(
                    "Use C/N0, Doppler, PLL or DLL after the satellite.",
                    "卫星号后可输入 C/N0、多普勒（Doppler）、PLL 或 DLL。",
                )));
            }
        };
        return Some(Ok(Query::Tracking(prn, metric)));
    }
    let seconds = text.strip_suffix('s').unwrap_or(&text).trim();
    let parsed = seconds.parse::<f64>();
    if first.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '+' | '-'))
        || parsed.is_ok()
    {
        return Some(
            parsed
                .ok()
                .filter(|s| s.is_finite() && *s >= 0.)
                .map(Query::Time)
                .ok_or_else(|| {
                    language.choose(
                        "Enter a nonnegative time in seconds, for example 46.999 s.",
                        "请输入非负秒数，例如 46.999 s。",
                    )
                }),
        );
    }
    None
}

pub(super) fn resolve(s: &State) -> Option<Result<Jump, String>> {
    if s.shown_settings().components() {
        let settings = s.shown_settings();
        let language = s.ui.language;
        let run = s.display_run()?;
        let command = s.command.text.trim().to_ascii_uppercase();
        if let Some(digits) = command
            .strip_prefix(['G', 'C'])
            .filter(|d| d.starts_with(|c: char| c.is_ascii_digit()))
        {
            let prn = digits.parse::<u8>().ok().filter(|p| {
                digits.len() <= 2
                    && settings.prns().contains(p)
                    && command.starts_with(if settings.bds() { 'C' } else { 'G' })
            });
            return Some(
                prn.map(|p| Jump {
                    target: Target::Component(p),
                    title: format!("{} · {}", settings.signal.title(), settings.satellite(p)),
                })
                .ok_or_else(|| {
                    language
                        .choose("Satellite is not in this run.", "当前任务未选择这颗卫星。")
                        .into()
                }),
            );
        }
        return match parse(&command, language)? {
            Ok(Query::Time(seconds)) if seconds <= run.duration_ms(settings) as f64 / 1000. => {
                Some(Ok(Jump {
                    target: Target::Time((1000. * seconds).round() as usize),
                    title: format!("{seconds:.3} s"),
                }))
            }
            Ok(Query::Time(_)) => Some(Err(language
                .choose("Time is outside this run.", "时间超出当前任务范围。")
                .into())),
            Err(message) => Some(Err(message.into())),
            _ => None,
        };
    }
    if !s.shown_settings().l1ca() {
        return None;
    }
    let language = s.ui.language;
    let query = parse(&s.command.text, language)?;
    Some(
        query
            .map_err(str::to_owned)
            .and_then(|query| resolve_query(s, language, query)),
    )
}

fn resolve_query(s: &State, language: Language, query: Query) -> Result<Jump, String> {
    let run = s
        .display_run()
        .filter(|run| !run.epochs.is_empty())
        .ok_or_else(|| {
            language
                .choose(
                    "Open a run with recorded observations first.",
                    "请先打开包含观测记录的解算任务。",
                )
                .to_owned()
        })?;
    let settings = s.shown_settings();
    let (target, title) = match query {
        Query::Tracking(prn, metric) => {
            let origin = run.epochs[s.cursor().min(run.epochs.len() - 1)].start_sample;
            let epoch = run
                .epochs
                .iter()
                .enumerate()
                .filter(|(_, epoch)| {
                    let Some(sat) =
                        locked::satellites(&epoch.telemetry.satellites).find(|sat| sat.prn == prn)
                    else {
                        return false;
                    };
                    match metric {
                        None => true,
                        Some(Metric::Cn0) => sat.cn0.is_some_and(|v| (v as f32).is_finite()),
                        Some(Metric::Doppler) => {
                            sat.doppler.is_some_and(|v| (v as f32).is_finite())
                        }
                        Some(Metric::Pll) => locked::track_at(epoch, prn)
                            .is_some_and(|track| track.pll_lock.is_finite()),
                        Some(Metric::Dll) => locked::track_at(epoch, prn)
                            .is_some_and(|track| track.dll_error.is_finite()),
                    }
                })
                .min_by_key(|(_, epoch)| epoch.start_sample.abs_diff(origin))
                .map(|(i, _)| i);
            let name = metric.map_or_else(
                || format!("G{prn:02}"),
                |metric| format!("G{prn:02} · {}", metric.label(language)),
            );
            let epoch = epoch.ok_or_else(|| {
                format!(
                    "{} · {name}",
                    language.choose(
                        "No matching confirmed tracking data in this run",
                        "当前解算任务没有匹配的确认锁定跟踪数据"
                    )
                )
            })?;
            (
                Target::Tracking { prn, metric, epoch },
                format!("{} · {name}", language.choose("Tracking", "跟踪")),
            )
        }
        Query::Time(seconds) => {
            let end = run.duration_ms(settings);
            let ms = (seconds * 1000.).round();
            if ms > end as f64 {
                return Err(format!(
                    "{} · {}",
                    language.choose(
                        "Time is outside this run. Run duration",
                        "时间超出当前解算任务范围，时长"
                    ),
                    time_readout(end)
                ));
            }
            let ms = ms as usize;
            (
                Target::Time(ms),
                format!(
                    "{} · {}",
                    language.choose("Jump to elapsed time", "跳转到经过时间"),
                    time_readout(ms)
                ),
            )
        }
        Query::Pdop => (
            Target::Position,
            language.choose("Position · PDOP", "定位 · PDOP").into(),
        ),
        Query::Incident(filter) => {
            let mut history = History::default();
            let mut first = None;
            let next = run.epochs.iter().enumerate().find_map(|(index, epoch)| {
                let frame = history.advance(index, &epoch.telemetry);
                let hit = epoch
                    .telemetry
                    .events
                    .iter()
                    .enumerate()
                    .find_map(|(ordinal, event)| {
                        let class = frame.class(ordinal)?;
                        filter
                            .map_or_else(|| event_kind(event) == "LOSS", |filter| class == filter)
                            .then(|| (index, event_prn(event), class))
                    })
                    .or_else(|| {
                        (filter == Some(Incident::Restored))
                            .then(|| frame.snapshot_recoveries().next())
                            .flatten()
                            .map(|prn| (index, Some(prn), Incident::Restored))
                    });
                first = first.or(hit);
                hit.filter(|_| index > s.cursor())
            });
            let (epoch, prn, class) = next.or(first).ok_or_else(|| {
                i18n::translated(
                    language,
                    if filter.is_some() {
                        "No matching events in this run."
                    } else {
                        "No recorded LOSS events in this run."
                    },
                )
            })?;
            (
                Target::Event {
                    epoch,
                    prn,
                    filter: filter.map_or("LOSS", Incident::key),
                },
                format!(
                    "{} · {}",
                    i18n::translated(language, class.label()),
                    time_readout(run.epoch_ms(epoch, settings))
                ),
            )
        }
    };
    Ok(Jump { target, title })
}

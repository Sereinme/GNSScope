//! Bounded, sample-indexed CM diagnostics. No L1 telemetry is synthesized.
use crate::{Run, Settings, config::Signal};
use gnss_core::l2cm::{self, EventKind, State, Update};
use gnss_core::signal::{SignalId, SignalKey};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fmt::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

const EPOCH_LIMIT: usize = 32_768;
const EVENT_LIMIT: usize = 4096;
const PERIOD: u64 = l2cm::SAMPLE_RATE * SignalId::GpsL2Cm.spec().period_ms as u64 / 1000;

#[derive(Serialize, Deserialize)]
#[serde(remote = "State")]
enum Status {
    Searching,
    PullIn,
    Locked,
    Weak,
    Lost,
}

#[derive(Serialize, Deserialize)]
#[serde(remote = "EventKind")]
enum Kind {
    Acquired,
    Reacquired,
    Locked,
    TrialFailed,
    Lost,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Epoch {
    pub sample: u64,
    pub delay_samples: u32,
    pub doppler_hz: f64,
    pub ratio: f64,
    pub coherence: f64,
    pub phase_error_rad: f64,
    #[serde(with = "Status")]
    pub state: State,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    #[serde(with = "Kind")]
    pub kind: EventKind,
    pub sample: u64,
    pub decision_sample_exclusive: u64,
    pub delay_samples: u32,
    pub doppler_hz: f64,
    pub ratio: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Preview {
    signal: Signal,
    pub prn: u8,
    #[serde(with = "Status")]
    pub state: State,
    pub epoch_count: u64,
    pub locked_epochs: u64,
    pub candidates: u32,
    pub trial_failures: u32,
    pub losses: u32,
    pub reacquisition_candidates: u32,
    pub reacquisitions: u32,
    pub event_count: u64,
    pub epochs: VecDeque<Epoch>,
    pub events: VecDeque<Event>,
}

impl Preview {
    fn new(prn: u8) -> Self {
        Self {
            signal: Signal::Cm,
            prn,
            state: State::Searching,
            epoch_count: 0,
            locked_epochs: 0,
            candidates: 0,
            trial_failures: 0,
            losses: 0,
            reacquisition_candidates: 0,
            reacquisitions: 0,
            event_count: 0,
            epochs: VecDeque::new(),
            events: VecDeque::new(),
        }
    }

    pub fn key(&self) -> String {
        format!("{}-G{:02}", SignalId::GpsL2Cm.as_str(), self.prn)
    }

    pub fn index(&self, sample: u64) -> usize {
        let i = self.epochs.partition_point(|e| e.sample < sample);
        if i > 0
            && self
                .epochs
                .get(i)
                .is_none_or(|e| sample - self.epochs[i - 1].sample <= e.sample - sample)
        {
            i - 1
        } else {
            i
        }
    }

    pub fn valid(&self, settings: Settings, samples: u64) -> bool {
        self.signal == Signal::Cm
            && settings.cm()
            && settings.prn == self.prn
            && SignalKey::new(SignalId::GpsL2Cm, self.prn).is_some()
            && self.locked_epochs <= self.epoch_count
            && self.reacquisitions <= self.losses
            && self.reacquisition_candidates <= self.candidates
            && self.epochs.len() as u64 == self.epoch_count.min(EPOCH_LIMIT as u64)
            && self.events.len() as u64 == self.event_count.min(EVENT_LIMIT as u64)
            && self
                .epochs
                .iter()
                .zip(self.epochs.iter().skip(1))
                .all(|(a, b)| a.sample < b.sample)
            && self.epochs.iter().all(|e| {
                e.sample < samples
                    && e.sample % PERIOD == u64::from(e.delay_samples)
                    && (0.0..=1.0).contains(&e.coherence)
                    && e.ratio >= 0.
            })
            && self.events.iter().all(|e| {
                e.sample < e.decision_sample_exclusive
                    && e.decision_sample_exclusive <= samples
                    && e.sample % PERIOD == u64::from(e.delay_samples)
                    && e.ratio >= 0.
            })
    }

    // Only events carry an exact decision boundary in the core API.
    pub fn csv(&self) -> String {
        let mut out = String::from(
            "signal_key,signal,prn,row,index,sample,decision_sample_exclusive,state,event,delay_samples,doppler_hz,ratio,ratio_kind,coherence,phase_error_rad\n",
        );
        let prefix = format!(
            "{},{},G{:02}",
            self.key(),
            SignalId::GpsL2Cm.as_str(),
            self.prn
        );
        for (i, e) in self.epochs.iter().enumerate() {
            let index = self.epoch_count - self.epochs.len() as u64 + i as u64;
            let state = state_name(e.state);
            writeln!(
                out,
                "{prefix},epoch,{index},{},,{state},,{},{:.9},{:.9},prompt,{:.9},{:.9}",
                e.sample, e.delay_samples, e.doppler_hz, e.ratio, e.coherence, e.phase_error_rad
            )
            .unwrap();
        }
        for (i, e) in self.events.iter().enumerate() {
            let index = self.event_count - self.events.len() as u64 + i as u64;
            let kind = event_name(e.kind);
            let ratio = if matches!(e.kind, EventKind::Acquired | EventKind::Reacquired) {
                "peak_mean"
            } else {
                "prompt"
            };
            writeln!(
                out,
                "{prefix},event,{index},{},{},,{kind},{},{:.9},{:.9},{ratio},,",
                e.sample, e.decision_sample_exclusive, e.delay_samples, e.doppler_hz, e.ratio
            )
            .unwrap();
        }
        if self.epochs.is_empty() && self.events.is_empty() {
            writeln!(out, "{prefix},summary,,,,{},,,,,,,", state_name(self.state)).unwrap();
        }
        out
    }
}

pub fn state_name(state: State) -> &'static str {
    match state {
        State::Searching => "Searching",
        State::PullIn => "PullIn",
        State::Locked => "Locked",
        State::Weak => "Weak",
        State::Lost => "Lost",
    }
}

pub fn event_name(kind: EventKind) -> &'static str {
    match kind {
        EventKind::Acquired => "Acquired",
        EventKind::Reacquired => "Reacquired",
        EventKind::Locked => "Locked",
        EventKind::TrialFailed => "TrialFailed",
        EventKind::Lost => "Lost",
    }
}

fn append<T>(rows: &mut VecDeque<T>, value: T, limit: usize) {
    if rows.len() == limit {
        rows.pop_front();
    }
    rows.push_back(value);
}

pub fn process(
    path: &Path,
    settings: Settings,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, &Run),
) -> Result<Option<Run>, String> {
    let config = l2cm::Config {
        prn: settings.prn,
        ..Default::default()
    };
    let mut run = Run {
        cm: Some(Box::new(Preview::new(settings.prn))),
        ..Run::default()
    };
    let summary = l2cm::preview(
        path,
        &config,
        || cancelled.load(Ordering::Relaxed),
        |update| {
            let cm = run.cm.as_mut().unwrap();
            match update {
                Update::Progress {
                    processed_samples, ..
                } => {
                    run.samples = processed_samples as usize;
                    progress(run.samples, &run);
                }
                Update::Epoch(e) => {
                    cm.epoch_count += 1;
                    cm.state = e.state;
                    append(
                        &mut cm.epochs,
                        Epoch {
                            sample: e.sample,
                            delay_samples: e.delay_samples,
                            doppler_hz: e.doppler_hz,
                            ratio: e.ratio,
                            coherence: e.coherence,
                            phase_error_rad: e.phase_error_rad,
                            state: e.state,
                        },
                        EPOCH_LIMIT,
                    );
                }
                Update::Event(e) => {
                    cm.event_count += 1;
                    if matches!(e.kind, EventKind::Acquired | EventKind::Reacquired) {
                        cm.state = State::PullIn;
                    }
                    append(
                        &mut cm.events,
                        Event {
                            kind: e.kind,
                            sample: e.sample,
                            decision_sample_exclusive: e.decision_sample_exclusive,
                            delay_samples: e.delay_samples,
                            doppler_hz: e.doppler_hz,
                            ratio: e.ratio,
                        },
                        EVENT_LIMIT,
                    );
                }
            }
        },
    )
    .map_err(|e| e.to_string())?;
    if summary.cancelled || cancelled.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let cm = run.cm.as_mut().unwrap();
    if Some(summary.key) != SignalKey::new(SignalId::GpsL2Cm, settings.prn)
        || cm.epoch_count != summary.epochs
        || summary.total_samples != summary.processed_samples
    {
        return Err("Inconsistent L2C CM summary".into());
    }
    run.samples = summary.processed_samples as usize;
    cm.state = summary.state;
    cm.locked_epochs = summary.locked_epochs;
    cm.candidates = summary.acquisitions;
    cm.losses = summary.losses;
    cm.trial_failures = summary.trial_failures;
    cm.reacquisition_candidates = summary.reacquisition_candidates;
    cm.reacquisitions = summary.reacquisitions;
    Ok(Some(run))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Archive, Outcome, Record, Source, archive, receiver};
    use gnss_core::io::IqFormat;

    #[test]
    fn cm_zero_input_and_l1_same_prn_reopen_without_aliasing() -> archive::Result<()> {
        let dir = archive::test_directory("cm-signals");
        let path = dir.join("runs.sqlite3");
        let db = Archive::at(path.clone())?;
        let iq = dir.join("manual.iq");
        std::fs::write(&iq, vec![0; 818_400])?;
        let source = Source::File {
            path: iq,
            format: IqFormat::Int8,
        };
        let mut entry = Record {
            id: 0,
            source: source.clone(),
            settings: Settings {
                prn: 28,
                ..Default::default()
            },
            outcome: Outcome::Complete,
            started_at: 0,
            samples: 409_200,
            scans: 0,
            detected: false,
            message: None,
        };
        let l1 = Run {
            samples: entry.samples,
            ..Default::default()
        };
        assert!(!serde_json::to_string(&entry.settings)?.contains("signal"));
        assert_eq!(
            serde_json::to_string(&l1)?,
            r#"{"samples":409200,"scans":0,"detection":null,"epochs":[]}"#
        );
        db.save(&mut entry, Some(&l1))?;
        entry.settings = Settings {
            signal: Signal::Cm,
            sample_rate_hz: l2cm::SAMPLE_RATE as usize,
            duration_ms: 0,
            ..entry.settings
        };
        let cancel = AtomicBool::new(true);
        assert!(
            receiver::process_live(source.clone(), entry.settings, &cancel, |_, _| {})?.is_none()
        );
        cancel.store(false, Ordering::Relaxed);
        let mut read = 0;
        let run =
            receiver::process_live(source, entry.settings, &cancel, |n, _| read = n)?.unwrap();
        assert_eq!(read, 409_200);
        assert!(run.epochs.is_empty() && run.detection.is_none());
        assert!(db.save(&mut entry, Some(&l1)).is_err());
        db.save(&mut entry, Some(&run))?;
        let db = Archive::at(path)?;
        let rows = db.records()?;
        assert_eq!(rows.len(), 2);
        assert_eq!(
            (rows[0].settings.signal, rows[1].settings.signal),
            (Signal::Cm, Signal::L1)
        );
        assert!(db.load(1)?.unwrap().cm.is_none());
        let cm = db.load(2)?.unwrap().cm.unwrap();
        assert_eq!(cm.state, State::Searching);
        assert!(cm.epochs.is_empty() && cm.events.is_empty());
        assert!(
            cm.csv()
                .contains("GPS-L2CM-G28,GPS-L2CM,G28,summary,,,,Searching")
        );
        assert!(
            serde_json::from_str::<Settings>(r#"{"signal":"GPS-L5"}"#)
                .unwrap()
                .l5()
        );
        assert!(serde_json::from_str::<Settings>(r#"{"signal":"GPS-unknown"}"#).is_err());
        Ok(())
    }

    #[test]
    fn cm_csv_keeps_candidates_trials_losses_and_decisions_distinct() {
        let mut cm = Preview::new(28);
        for (i, kind) in [
            EventKind::Acquired,
            EventKind::TrialFailed,
            EventKind::Locked,
            EventKind::Lost,
            EventKind::Reacquired,
        ]
        .into_iter()
        .enumerate()
        {
            let sample = i as u64 * PERIOD + 28;
            cm.events.push_back(Event {
                kind,
                sample,
                decision_sample_exclusive: sample + PERIOD + 3,
                delay_samples: 28,
                doppler_hz: -451.,
                ratio: 11.,
            });
            cm.event_count += 1;
        }
        let csv = cm.csv();
        assert!(csv.contains("28,204631,,Acquired,28"));
        assert!(
            csv.contains(",TrialFailed,") && csv.contains(",Lost,") && csv.contains(",Reacquired,")
        );
        assert!(csv.lines().all(|line| line.split(',').count() == 15));
        assert!(!csv.contains("cn0") && !csv.contains("pseudorange"));
        let mut rows = VecDeque::new();
        for i in 0..=EPOCH_LIMIT {
            append(&mut rows, i, EPOCH_LIMIT);
        }
        assert_eq!(
            (rows.len(), rows[0], rows[EPOCH_LIMIT - 1]),
            (EPOCH_LIMIT, 1, EPOCH_LIMIT)
        );
    }
}

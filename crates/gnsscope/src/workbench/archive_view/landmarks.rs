use crate::loss::{History, Incident};
use crate::receiver::Run;
use crate::telemetry::{Channel, event_kind, event_prn};
use rune::Color;

use super::Theme;
use crate::workbench::timeline;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Acquisition,
    Trial,
    Lock,
    Navigation,
    Fix,
    Loss,
    TrialFailure,
    UnconfirmedLoss,
    ReacquisitionStart,
    ReacquisitionSuccess,
}

impl Kind {
    pub(super) fn display(self, theme: Theme) -> (&'static str, &'static str, Color) {
        match self {
            Self::Acquisition => ("jump-ACQ", "First acquisition", timeline::ink("ACQ", theme)),
            Self::Trial => ("jump-TRK-START", "First tracking trial", theme.quiet),
            Self::Lock => ("jump-TRK", "First lock", theme.cyan),
            Self::Navigation => ("jump-NAV", "Navigation", timeline::ink("NAV", theme)),
            Self::Fix => ("jump-FIX", "First fix", timeline::ink("FIX", theme)),
            Self::Loss => (
                "jump-LOSS",
                Incident::ConfirmedLoss.label(),
                timeline::ink(Incident::ConfirmedLoss.key(), theme),
            ),
            Self::TrialFailure => (
                "jump-TRIAL-FAILED",
                Incident::TrialFailed.label(),
                timeline::ink(Incident::TrialFailed.key(), theme),
            ),
            Self::UnconfirmedLoss => (
                "jump-LOSS-UNCONFIRMED",
                Incident::UnconfirmedLoss.label(),
                timeline::ink(Incident::UnconfirmedLoss.key(), theme),
            ),
            Self::ReacquisitionStart => (
                "jump-REACQ-START",
                Incident::Reacquiring.label(),
                timeline::ink("REACQ", theme),
            ),
            Self::ReacquisitionSuccess => (
                "jump-REACQ",
                Incident::Restored.label(),
                timeline::ink(Incident::Restored.key(), theme),
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Jump {
    pub idx: usize,
    pub kind: Kind,
    pub prn: Option<u8>,
}

pub(super) fn for_run(run: &Run) -> Vec<Jump> {
    let mut jumps = Vec::<Jump>::new();
    let mut history = History::default();
    let mut add = |idx, kind, prn| {
        if !jumps.iter().any(|jump| jump.kind == kind) {
            jumps.push(Jump { idx, kind, prn });
        }
    };
    for (idx, epoch) in run.epochs.iter().enumerate() {
        let telemetry = &epoch.telemetry;
        let frame = history.advance(idx, telemetry);
        for (ordinal, event) in telemetry.events.iter().enumerate() {
            let prn = event_prn(event);
            let kind = match frame.class(ordinal) {
                Some(Incident::TrialTracking) => Some(Kind::Trial),
                Some(Incident::LockConfirmed) => Some(Kind::Lock),
                Some(Incident::TrialFailed) => Some(Kind::TrialFailure),
                Some(Incident::ConfirmedLoss) => Some(Kind::Loss),
                Some(Incident::UnconfirmedLoss) => Some(Kind::UnconfirmedLoss),
                Some(Incident::Reacquiring) => Some(Kind::ReacquisitionStart),
                Some(Incident::Restored) => Some(Kind::ReacquisitionSuccess),
                _ => None,
            };
            if let Some(kind) = kind {
                add(idx, kind, prn);
            }
            match event_kind(event) {
                "ACQ" => add(idx, Kind::Acquisition, prn),
                "NAV" => add(idx, Kind::Navigation, prn),
                "FIX" if event.split_whitespace().nth(1) != Some("lost") => {
                    add(idx, Kind::Fix, prn);
                }
                _ => {}
            }
        }
        for (prn, channel) in frame.channels() {
            let kind = match channel {
                Channel::Tracking => Some(Kind::Trial),
                Channel::Healthy if frame.recovered(prn).is_some() => {
                    Some(Kind::ReacquisitionSuccess)
                }
                Channel::Healthy => Some(Kind::Lock),
                Channel::Reacquiring => Some(Kind::ReacquisitionStart),
                _ => None,
            };
            if let Some(kind) = kind {
                add(idx, kind, Some(prn));
            }
        }
    }
    jumps
}

#[cfg(test)]
mod tests {
    use super::Kind::*;
    use super::*;
    use crate::preferences::Language;
    use crate::receiver::Epoch;
    use crate::telemetry::{Satellite, Telemetry};

    fn epoch(events: &[&str], channels: &[(u8, Channel)]) -> Epoch {
        Epoch {
            start_sample: 0,
            samples: 1,
            rms_dbfs: 0.0,
            spectrum_dbfs: None,
            telemetry: Telemetry {
                events: events.iter().map(|event| (*event).into()).collect(),
                satellites: channels
                    .iter()
                    .map(|&(prn, channel)| Satellite {
                        prn,
                        channel,
                        cn0: None,
                        doppler: None,
                        pseudorange: None,
                        angles: None,
                    })
                    .collect(),
                ..Telemetry::default()
            },
        }
    }

    fn targets(run: &Run) -> Vec<(usize, Kind, Option<u8>)> {
        for_run(run)
            .into_iter()
            .map(|jump| (jump.idx, jump.kind, jump.prn))
            .collect()
    }

    #[test]
    fn trial_failures_and_searches_have_separate_landmarks_from_lock() {
        let mut run = Run {
            epochs: vec![
                epoch(
                    &["ACQ G02 +900 Hz", "TRK G02 start"],
                    &[(2, Channel::Tracking)],
                ),
                epoch(&["LOSS G02", "FIX lost"], &[(2, Channel::Lost)]),
                epoch(
                    &["REACQ G02 searching", "REACQ G02 +910 Hz"],
                    &[(2, Channel::Tracking)],
                ),
                epoch(&["TRK G09", "NAV G09 bit sync 4 ms"], &[]),
            ],
            ..Run::default()
        };
        assert_eq!(
            targets(&run),
            [
                (0, Acquisition, Some(2)),
                (0, Trial, Some(2)),
                (1, TrialFailure, Some(2)),
                (2, ReacquisitionStart, Some(2)),
                (3, Navigation, Some(9))
            ]
        );
        run.epochs.extend([
            epoch(&["TRK G09 locked"], &[(9, Channel::Healthy)]),
            epoch(
                &["TRK G09 weak", "TRK G09 recovered"],
                &[(9, Channel::Healthy)],
            ),
            epoch(&["LOSS G02", "LOSS G09", "FIX Raw 6 sats"], &[]),
            epoch(&["REACQ G02 searching", "REACQ G09 searching"], &[]),
            epoch(
                &["REACQ G09 +850 Hz", "TRK G09 start"],
                &[(9, Channel::Tracking)],
            ),
            epoch(&["TRK G02 locked"], &[(2, Channel::Healthy)]),
        ]);
        let before_relock = targets(&run);
        assert_eq!(
            before_relock,
            [
                (0, Acquisition, Some(2)),
                (0, Trial, Some(2)),
                (1, TrialFailure, Some(2)),
                (2, ReacquisitionStart, Some(2)),
                (3, Navigation, Some(9)),
                (4, Lock, Some(9)),
                (6, UnconfirmedLoss, Some(2)),
                (6, Loss, Some(9)),
                (6, Fix, None),
            ]
        );
        run.epochs
            .push(epoch(&["TRK G09 locked"], &[(9, Channel::Healthy)]));
        assert_eq!(
            targets(&run).last(),
            Some(&(10, ReacquisitionSuccess, Some(9)))
        );
    }

    #[test]
    fn missing_loss_events_and_buffered_lock_text_do_not_confirm_an_interruption() {
        let run = Run {
            epochs: vec![
                epoch(&["TRK G01"], &[(1, Channel::Tracking)]),
                epoch(&[], &[(1, Channel::Healthy)]),
                epoch(&[], &[(1, Channel::Lost)]),
                epoch(&["REACQ G01"], &[(1, Channel::Reacquiring)]),
                epoch(&[], &[(1, Channel::Healthy)]),
            ],
            ..Run::default()
        };
        assert_eq!(
            targets(&run),
            [
                (0, Trial, Some(1)),
                (1, Lock, Some(1)),
                (3, ReacquisitionStart, Some(1)),
            ]
        );
        let buffered = Run {
            epochs: vec![epoch(
                &["TRK G07 start", "LOSS G07", "TRK G08 locked", "LOSS G08"],
                &[(7, Channel::Healthy), (8, Channel::Lost)],
            )],
            ..Run::default()
        };
        assert_eq!(
            targets(&buffered),
            [
                (0, Trial, Some(7)),
                (0, TrialFailure, Some(7)),
                (0, UnconfirmedLoss, Some(8)),
                (0, Lock, Some(7))
            ]
        );
    }

    #[test]
    fn demo_jumps_land_on_confirmed_epochs_and_identifiers_have_bilingual_labels() {
        let run = crate::demo::run();
        let jumps = targets(&run);
        for expected in [
            (5, Acquisition, Some(3)),
            (5, Lock, Some(3)),
            (20, Fix, None),
            (52, Loss, Some(16)),
            (64, ReacquisitionSuccess, Some(16)),
        ] {
            assert!(jumps.contains(&expected));
        }
        assert!(
            !jumps
                .iter()
                .any(|&(_, kind, _)| matches!(kind, Trial | ReacquisitionStart))
        );
        assert_eq!(run.epoch_ms(64, crate::demo::settings()), 6_400);
        let theme = crate::workbench::theme(Default::default(), true);
        for (kind, key, english, chinese) in [
            (
                Trial,
                "jump-TRK-START",
                "First tracking trial",
                "首次试跟踪",
            ),
            (Lock, "jump-TRK", "First lock", "首次锁定"),
            (
                ReacquisitionStart,
                "jump-REACQ-START",
                "Reacquisition search",
                "正在重捕",
            ),
            (
                ReacquisitionSuccess,
                "jump-REACQ",
                "Lock restored",
                "恢复锁定",
            ),
        ] {
            let (actual_key, title, _) = kind.display(theme);
            assert_eq!(actual_key, key);
            assert_eq!(crate::i18n::translated(Language::English, title), english);
            assert_eq!(crate::i18n::translated(Language::Chinese, title), chinese);
        }
    }
}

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
            Self::Loss => ("jump-LOSS", "Loss of lock", timeline::ink("LOSS", theme)),
            Self::ReacquisitionStart => (
                "jump-REACQ-START",
                "Reacq. started",
                timeline::ink("REACQ", theme),
            ),
            Self::ReacquisitionSuccess => ("jump-REACQ", "Reacq. succeeded", theme.cyan),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Jump {
    pub idx: usize,
    pub kind: Kind,
    pub prn: Option<u8>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum LockHistory {
    #[default]
    Unconfirmed,
    Locked,
    Interrupted,
}

impl LockHistory {
    fn confirm(&mut self) -> Option<Kind> {
        match std::mem::replace(self, Self::Locked) {
            Self::Unconfirmed => Some(Kind::Lock),
            Self::Locked => None,
            Self::Interrupted => Some(Kind::ReacquisitionSuccess),
        }
    }
}

pub(super) fn for_run(run: &Run) -> Vec<Jump> {
    let mut jumps = Vec::<Jump>::new();
    let mut history = [LockHistory::Unconfirmed; 256];
    let mut add = |idx, kind, prn| {
        if !jumps.iter().any(|jump| jump.kind == kind) {
            jumps.push(Jump { idx, kind, prn });
        }
    };
    for (idx, epoch) in run.epochs.iter().enumerate() {
        let telemetry = &epoch.telemetry;
        // Buffered events are ordered before the channel snapshot at the end of the epoch.
        for event in &telemetry.events {
            let prn = event_prn(event);
            match event_kind(event) {
                "ACQ" => add(idx, Kind::Acquisition, prn),
                "NAV" => add(idx, Kind::Navigation, prn),
                "FIX" if event.split_whitespace().nth(1) != Some("lost") => {
                    add(idx, Kind::Fix, prn);
                }
                _ => {}
            }
            let Some(prn) = prn else { continue };
            let state = &mut history[usize::from(prn)];
            let kind = match (event_kind(event), event.split_whitespace().nth(2)) {
                ("TRK", Some("start")) => Some(Kind::Trial),
                ("TRK", Some("locked" | "recovered")) => state.confirm(),
                ("LOSS", _) if *state != LockHistory::Unconfirmed => {
                    *state = LockHistory::Interrupted;
                    Some(Kind::Loss)
                }
                ("REACQ", phase) if *state != LockHistory::Unconfirmed => {
                    // A detection (including the demo's REACQ +Hz) still needs a lock confirmation.
                    *state = LockHistory::Interrupted;
                    (phase == Some("searching")).then_some(Kind::ReacquisitionStart)
                }
                _ => None,
            };
            if let Some(kind) = kind {
                add(idx, kind, Some(prn));
            }
        }
        for satellite in &telemetry.satellites {
            let state = &mut history[usize::from(satellite.prn)];
            let kind = match satellite.channel {
                Channel::Tracking => Some(Kind::Trial),
                Channel::Healthy => state.confirm(),
                Channel::Lost if *state != LockHistory::Unconfirmed => {
                    *state = LockHistory::Interrupted;
                    Some(Kind::Loss)
                }
                Channel::Reacquiring if *state != LockHistory::Unconfirmed => {
                    *state = LockHistory::Interrupted;
                    Some(Kind::ReacquisitionStart)
                }
                _ => None,
            };
            if let Some(kind) = kind {
                add(idx, kind, Some(satellite.prn));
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
    fn trial_failures_and_redetections_do_not_count_as_lock_milestones() {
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
                (3, Navigation, Some(9)),
                (4, Lock, Some(9)),
                (6, Loss, Some(9)),
                (6, Fix, None),
                (7, ReacquisitionStart, Some(9)),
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
    fn legacy_snapshots_and_buffered_transition_events_supply_missing_evidence() {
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
                (2, Loss, Some(1)),
                (3, ReacquisitionStart, Some(1)),
                (4, ReacquisitionSuccess, Some(1)),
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
            [(0, Trial, Some(7)), (0, Lock, Some(8)), (0, Loss, Some(8))]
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
                "Reacq. started",
                "开始重捕",
            ),
            (
                ReacquisitionSuccess,
                "jump-REACQ",
                "Reacq. succeeded",
                "重捕成功",
            ),
        ] {
            let (actual_key, title, _) = kind.display(theme);
            assert_eq!(actual_key, key);
            assert_eq!(crate::i18n::translated(Language::English, title), english);
            assert_eq!(crate::i18n::translated(Language::Chinese, title), chinese);
        }
    }
}

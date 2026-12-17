//! Evidence derived from saved snapshots for a satellite-specific LOSS event.
use crate::State;
use crate::receiver::{Epoch, Run};
use crate::telemetry::{Channel, Satellite, Telemetry, event_kind, event_prn};
use crate::workbench::diagnostics::TrackingMetric as Metric;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Loss {
    pub epoch: usize,
    pub prn: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    event_ordinal: Option<usize>,
}

pub(crate) struct Evidence<'a> {
    pub message: &'a str,
    pub incident: Incident,
    pub prior: Option<PriorSnapshot>,
    pub before: Option<usize>,
    pub recovery: Option<usize>,
    pub after: Option<(usize, Option<Channel>)>,
    pub observed_until: usize,
    pub previous: Option<Loss>,
    pub next: Option<Loss>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Incident {
    TrialFailed,
    ConfirmedLoss,
    UnconfirmedLoss,
    Reacquiring,
    ReacquisitionDetected,
    ReacquisitionUnconfirmed,
    Restored,
    LockConfirmed,
    LockUnconfirmed,
    TrialTracking,
}

impl Incident {
    pub const FILTERS: [Self; 7] = [
        Self::TrialFailed,
        Self::ConfirmedLoss,
        Self::UnconfirmedLoss,
        Self::Reacquiring,
        Self::ReacquisitionDetected,
        Self::ReacquisitionUnconfirmed,
        Self::Restored,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::TrialFailed => "trial-failed",
            Self::ConfirmedLoss => "confirmed-loss",
            Self::UnconfirmedLoss => "unconfirmed-loss",
            Self::Reacquiring => "reacquiring",
            Self::ReacquisitionDetected => "reacq-detected",
            Self::ReacquisitionUnconfirmed => "reacq-unconfirmed",
            Self::Restored => "lock-restored",
            Self::LockConfirmed => "lock-confirmed",
            Self::LockUnconfirmed => "lock-unconfirmed",
            Self::TrialTracking => "trial-tracking",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::TrialFailed => "Trial tracking failed",
            Self::ConfirmedLoss => "Confirmed loss of lock",
            Self::UnconfirmedLoss => "Loss unconfirmed",
            Self::Reacquiring => "Reacquisition search",
            Self::ReacquisitionDetected => "Reacquisition detection",
            Self::ReacquisitionUnconfirmed => "Reacquisition unconfirmed",
            Self::Restored => "Lock restored",
            Self::LockConfirmed => "Lock confirmed",
            Self::LockUnconfirmed => "Lock unconfirmed",
            Self::TrialTracking => "Trial tracking",
        }
    }

    pub fn short(self) -> &'static str {
        match self {
            Self::TrialFailed => "Trial failed",
            Self::ConfirmedLoss => "Confirmed loss",
            Self::ReacquisitionDetected => "Reacq. detection",
            Self::ReacquisitionUnconfirmed => "Reacq. unconfirmed",
            Self::Reacquiring => "Reacquiring",
            _ => self.label(),
        }
    }

    pub fn filter(key: &str) -> Option<Self> {
        Self::FILTERS.into_iter().find(|class| class.key() == key)
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::filter(key).or_else(|| {
            [
                Self::LockConfirmed,
                Self::LockUnconfirmed,
                Self::TrialTracking,
            ]
            .into_iter()
            .find(|class| class.key() == key)
        })
    }

    pub fn loss(self) -> bool {
        matches!(
            self,
            Self::TrialFailed | Self::ConfirmedLoss | Self::UnconfirmedLoss
        )
    }
}

#[derive(Default)]
struct Lock {
    healthy: Option<usize>,
    trial: bool,
    pending_loss: Option<usize>,
}

#[derive(Default)]
pub(crate) struct History {
    locks: [Lock; 32],
}

pub(crate) struct Frame {
    classes: Vec<Option<Incident>>,
    before: [Option<usize>; 32],
    recovered_from: [Option<usize>; 32],
    interrupted: [bool; 32],
    snapshot_recovery: [bool; 32],
    channels: [Option<Channel>; 32],
}

impl Frame {
    pub fn class(&self, ordinal: usize) -> Option<Incident> {
        self.classes[ordinal]
    }

    pub fn recovered(&self, prn: u8) -> Option<usize> {
        self.recovered_from[usize::from(prn - 1)]
    }

    pub fn interrupted(&self, prn: u8) -> bool {
        self.interrupted[usize::from(prn - 1)]
    }

    pub fn snapshot_recoveries(&self) -> impl Iterator<Item = u8> + '_ {
        self.snapshot_recovery
            .iter()
            .enumerate()
            .filter(|&(_, &yes)| yes)
            .map(|(i, _)| i as u8 + 1)
    }

    pub fn channels(&self) -> impl Iterator<Item = (u8, Channel)> + '_ {
        self.channels
            .iter()
            .enumerate()
            .filter_map(|(i, &channel)| channel.map(|channel| (i as u8 + 1, channel)))
    }
}

impl History {
    pub fn advance(&mut self, epoch: usize, telemetry: &Telemetry) -> Frame {
        let mut classes = Vec::with_capacity(telemetry.events.len());
        let mut before = [None; 32];
        let mut lock_event = [None; 32];
        // Buffered events are ordered before the saved channel snapshot.
        for (ordinal, event) in telemetry.events.iter().enumerate() {
            let kind = event_kind(event);
            let payload = event.split_whitespace().nth(2);
            let class = if let Some(prn) = event_prn(event).filter(|prn| (1..=32).contains(prn)) {
                let i = usize::from(prn - 1);
                let lock = &mut self.locks[i];
                match (kind, payload) {
                    ("LOSS", _) => {
                        let healthy = lock.healthy.take();
                        before[i] = before[i].or(healthy);
                        lock.pending_loss = healthy.map(|_| epoch);
                        lock_event[i] = None;
                        Some(if healthy.is_some() {
                            Incident::ConfirmedLoss
                        } else if std::mem::take(&mut lock.trial) {
                            Incident::TrialFailed
                        } else {
                            Incident::UnconfirmedLoss
                        })
                    }
                    ("REACQ", _) => {
                        lock.healthy = None;
                        lock.trial = false;
                        lock_event[i] = None;
                        Some(reacquisition_class(payload))
                    }
                    ("TRK", Some("start")) => {
                        lock.healthy = None;
                        lock.trial = true;
                        lock_event[i] = None;
                        Some(Incident::TrialTracking)
                    }
                    ("TRK", Some("locked" | "recovered")) => {
                        lock_event[i] = Some(ordinal);
                        Some(Incident::LockUnconfirmed)
                    }
                    ("TRK", Some("weak")) => {
                        lock_event[i] = None;
                        None
                    }
                    _ => None,
                }
            } else {
                match kind {
                    "LOSS" => Some(Incident::UnconfirmedLoss),
                    "REACQ" => Some(Incident::ReacquisitionUnconfirmed),
                    _ => None,
                }
            };
            classes.push(class);
        }
        let mut channels = [None; 32];
        let mut seen = [false; 32];
        for sat in &telemetry.satellites {
            if (1..=32).contains(&sat.prn) {
                let i = usize::from(sat.prn - 1);
                channels[i] = (!std::mem::replace(&mut seen[i], true)).then_some(sat.channel);
            }
        }
        let mut recovered_from = [None; 32];
        let mut snapshot_recovery = [false; 32];
        for (i, (lock, channel)) in self.locks.iter_mut().zip(channels).enumerate() {
            lock.trial = channel == Some(Channel::Tracking);
            match channel {
                Some(Channel::Healthy) => {
                    lock.healthy = Some(epoch);
                    recovered_from[i] = lock.pending_loss.take();
                    let restored = recovered_from[i].is_some();
                    if let Some(ordinal) = lock_event[i] {
                        classes[ordinal] = Some(if restored {
                            Incident::Restored
                        } else {
                            Incident::LockConfirmed
                        });
                    } else {
                        snapshot_recovery[i] = restored;
                    }
                }
                Some(Channel::Suspect) => {}
                None if !seen[i] => {}
                _ => lock.healthy = None,
            }
        }
        Frame {
            classes,
            before,
            recovered_from,
            interrupted: std::array::from_fn(|i| self.locks[i].pending_loss.is_some()),
            snapshot_recovery,
            channels,
        }
    }
}

fn reacquisition_class(payload: Option<&str>) -> Incident {
    match payload {
        Some("searching") => Incident::Reacquiring,
        Some(value) if value.parse::<f64>().is_ok_and(f64::is_finite) => {
            Incident::ReacquisitionDetected
        }
        _ => Incident::ReacquisitionUnconfirmed,
    }
}

pub(crate) struct PriorSnapshot {
    pub epoch: usize,
    pub gap_samples: Option<usize>,
    pub channel: Option<Channel>,
    pub values: [Option<f32>; 4],
}

impl Loss {
    #[cfg(test)]
    pub fn new(epoch: usize, prn: u8) -> Self {
        Self {
            epoch,
            prn,
            event_ordinal: None,
        }
    }

    pub fn at_event(epoch: usize, prn: u8, event_ordinal: usize) -> Self {
        Self {
            epoch,
            prn,
            event_ordinal: Some(event_ordinal),
        }
    }

    fn satellite(self, snapshot: &Epoch) -> Option<&Satellite> {
        let mut rows = snapshot
            .telemetry
            .satellites
            .iter()
            .filter(|sat| sat.prn == self.prn);
        let sat = rows.next()?;
        rows.next().is_none().then_some(sat)
    }

    fn prior_snapshot(self, run: &Run, snapshot: &Epoch) -> Option<PriorSnapshot> {
        let epoch = self.epoch.checked_sub(1)?;
        let prior = &run.epochs[epoch];
        let satellite = self.satellite(prior);
        let values = satellite.map_or([None; 4], |sat| {
            let mut tracks = prior
                .telemetry
                .tracks
                .iter()
                .filter(|track| track.prn == self.prn);
            let track = tracks.next().filter(|_| tracks.next().is_none());
            Metric::ALL.map(|metric| metric.value(sat, track))
        });
        Some(PriorSnapshot {
            epoch,
            gap_samples: snapshot.start_sample.checked_sub(prior.start_sample),
            channel: satellite.map(|sat| sat.channel),
            values,
        })
    }

    fn matches(self, event: &str) -> bool {
        event_kind(event) == "LOSS" && event_prn(event) == Some(self.prn)
    }

    pub fn evidence(self, run: &Run) -> Option<Evidence<'_>> {
        if !(1..=32).contains(&self.prn) {
            return None;
        }
        let snapshot = run.epochs.get(self.epoch)?;
        let events = &snapshot.telemetry.events;
        let ordinal = self
            .event_ordinal
            .or_else(|| events.iter().position(|event| self.matches(event)))?;
        let message = events.get(ordinal).filter(|event| self.matches(event))?;
        let previous = (0..=self.epoch).rev().find_map(|epoch| {
            let events = &run.epochs[epoch].telemetry.events;
            let end = if epoch == self.epoch {
                ordinal
            } else {
                events.len()
            };
            let index = events[..end]
                .iter()
                .rposition(|event| self.matches(event))?;
            Some(Self::at_event(epoch, self.prn, index))
        });
        let next = (self.epoch..run.epochs.len()).find_map(|epoch| {
            let start = if epoch == self.epoch { ordinal + 1 } else { 0 };
            let index = run.epochs[epoch].telemetry.events[start..]
                .iter()
                .position(|event| self.matches(event))?;
            Some(Self::at_event(epoch, self.prn, start + index))
        });
        let mut history = History::default();
        let end = next.map_or(run.epochs.len(), |next| next.epoch.max(self.epoch + 1));
        let mut frames = run
            .epochs
            .iter()
            .enumerate()
            .take(end)
            .map(|(i, epoch)| (i, history.advance(i, &epoch.telemetry)));
        let (_, frame) = frames.nth(self.epoch)?;
        let incident = frame.class(ordinal)?;
        let before = frame.before[usize::from(self.prn - 1)]
            .filter(|_| incident == Incident::ConfirmedLoss)
            .filter(|&i| run.epochs[i].start_sample <= snapshot.start_sample);
        let recovery = std::iter::once((self.epoch, frame))
            .chain(frames)
            .find(|(i, frame)| {
                before.is_some()
                    && frame.recovered(self.prn) == Some(self.epoch)
                    && run.epochs[*i].start_sample >= snapshot.start_sample
            })
            .map(|(i, _)| i);
        let observed_until = next.map_or(run.epochs.len() - 1, |next| next.epoch);
        let after = (self.epoch + 1 < run.epochs.len()).then(|| {
            let i = self.epoch + 1;
            (i, self.satellite(&run.epochs[i]).map(|sat| sat.channel))
        });
        Some(Evidence {
            message,
            incident: if incident == Incident::ConfirmedLoss && before.is_none() {
                Incident::UnconfirmedLoss
            } else {
                incident
            },
            prior: self.prior_snapshot(run, snapshot),
            before,
            recovery,
            after,
            observed_until,
            previous,
            next,
        })
    }

    pub fn interval(self, run: &Run, evidence: &Evidence<'_>, rate: f64) -> [f64; 2] {
        let sample_time = |i: usize| run.epochs[i].start_sample as f64 / rate;
        let start = sample_time(self.epoch);
        let end = evidence.recovery.map_or(start, sample_time);
        let before = evidence
            .before
            .into_iter()
            .chain(evidence.prior.as_ref().map(|prior| prior.epoch))
            .map(sample_time)
            .fold(start, f64::min);
        [(start - 2.).min(before).max(0.), end + 2.]
    }

    pub fn comparisons(self, run: &Run, range: [f64; 2], rate: f64) -> Vec<u8> {
        let mut available = [false; 33];
        for epoch in &run.epochs {
            let time = epoch.start_sample as f64 / rate;
            if time < range[0] || time > range[1] {
                continue;
            }
            for sat in &epoch.telemetry.satellites {
                if sat.prn == self.prn
                    || sat.channel != Channel::Healthy
                    || !(1..=32).contains(&sat.prn)
                {
                    continue;
                }
                let track = epoch
                    .telemetry
                    .tracks
                    .iter()
                    .find(|track| track.prn == sat.prn);
                available[usize::from(sat.prn)] |= Metric::ALL
                    .iter()
                    .any(|metric| metric.value(sat, track).is_some());
            }
        }
        (1..=32)
            .filter(|&prn| available[prn])
            .map(|prn| prn as u8)
            .collect()
    }
}

impl State {
    pub fn investigate_loss(&mut self, loss: Loss) {
        if !(1..=32).contains(&loss.prn)
            || !self
                .display_run()
                .is_some_and(|run| loss.evidence(run).is_some())
        {
            return;
        }
        self.navigate(|s| {
            s.open_single_tracking(loss.prn);
            s.diagnostics.review_loss(Some(loss));
            if s.split() {
                let peer = s.pane_diagnostics_mut(s.active_side().other());
                if peer.loss.is_none() {
                    peer.reset_single_range();
                }
            }
            s.seek(loss.epoch);
        });
    }

    pub fn compare_loss(&mut self, prn: u8) {
        let Some(loss) = self.diagnostics.loss else {
            return;
        };
        let Some(run) = self.display_run() else {
            return;
        };
        let Some(evidence) = loss.evidence(run) else {
            return;
        };
        let rate = self.shown_settings().sample_rate_hz.max(1) as f64;
        if !loss
            .comparisons(run, loss.interval(run, &evidence, rate), rate)
            .contains(&prn)
        {
            return;
        }
        self.navigate(|s| {
            let side = s.active_side();
            s.diagnostics.reset_single_range();
            s.open_other(crate::Page::Tracking, Some(prn), true, None);
            s.diagnostics.review_loss(None);
            s.diagnostics.reset_single_range();
            s.activate_side(side);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffered_events_precede_healthy_and_repeated_loss_cancels_the_prior_recovery() {
        let mut run = crate::demo::run();
        run.epochs.truncate(6);
        let frames: [(Option<Channel>, &[&str]); 6] = [
            (Some(Channel::Healthy), &["TRK G16 locked"]),
            (None, &[]),
            (
                Some(Channel::Lost),
                &["LOSS G16", "REACQ G16 searching", "TRK G16 recovered"],
            ),
            (
                Some(Channel::Healthy),
                &["LOSS G16", "REACQ G16 +510 Hz", "TRK G16 locked"],
            ),
            (
                Some(Channel::Healthy),
                &["LOSS G16", "REACQ G16 searching", "TRK G16 locked"],
            ),
            (
                Some(Channel::Healthy),
                &["LOSS G16", "TRK G16 locked", "LOSS G16"],
            ),
        ];
        let mut history = History::default();
        let mut classes = Vec::new();
        for (i, (epoch, (channel, events))) in run.epochs.iter_mut().zip(frames).enumerate() {
            epoch.telemetry.events = events.iter().map(|event| (*event).to_owned()).collect();
            epoch.telemetry.satellites.retain_mut(|sat| {
                if sat.prn != 16 {
                    return true;
                }
                if let Some(channel) = channel {
                    sat.channel = channel;
                    true
                } else {
                    false
                }
            });
            let frame = history.advance(i, &epoch.telemetry);
            classes.push(frame.classes);
        }
        use Incident::*;
        assert_eq!(classes[0], [Some(LockConfirmed)]);
        assert_eq!(
            classes[2],
            [
                Some(ConfirmedLoss),
                Some(Reacquiring),
                Some(LockUnconfirmed)
            ]
        );
        assert_eq!(
            classes[3],
            [
                Some(UnconfirmedLoss),
                Some(ReacquisitionDetected),
                Some(LockConfirmed)
            ]
        );
        assert_eq!(
            classes[4],
            [Some(ConfirmedLoss), Some(Reacquiring), Some(Restored)]
        );
        assert_eq!(
            classes[5],
            [
                Some(ConfirmedLoss),
                Some(LockUnconfirmed),
                Some(UnconfirmedLoss)
            ]
        );
        for (epoch, before, recovery) in [
            (2, Some(0), None),
            (3, None, None),
            (4, Some(3), Some(4)),
            (5, Some(4), None),
        ] {
            let evidence = Loss::new(epoch, 16).evidence(&run).unwrap();
            assert_eq!((evidence.before, evidence.recovery), (before, recovery));
        }
        let first = Loss::new(5, 16).evidence(&run).unwrap();
        let repeated = first.next.unwrap().evidence(&run).unwrap();
        assert_eq!(repeated.incident, UnconfirmedLoss);
        assert_eq!((repeated.before, repeated.recovery), (None, None));
        assert_eq!(repeated.previous, Some(Loss::at_event(5, 16, 0)));
    }

    #[test]
    fn recovery_requires_the_same_satellite_to_be_healthy_in_a_saved_snapshot() {
        let mut run = crate::demo::run();
        run.epochs.truncate(7);
        for (epoch, (channel, event)) in run.epochs.iter_mut().zip([
            (Some(Channel::Healthy), ""),
            (Some(Channel::Lost), "LOSS G16 first"),
            (Some(Channel::Reacquiring), "REACQ G16 searching"),
            (Some(Channel::Tracking), "TRK G16 recovered"),
            (None, "TRK G31 locked"),
            (Some(Channel::Lost), "LOSS G16 second"),
            (Some(Channel::Healthy), ""),
        ]) {
            epoch.telemetry.events = (!event.is_empty())
                .then(|| event.to_owned())
                .into_iter()
                .collect();
            if let Some(channel) = channel {
                epoch
                    .telemetry
                    .satellites
                    .iter_mut()
                    .find(|sat| sat.prn == 16)
                    .unwrap()
                    .channel = channel;
            } else {
                epoch.telemetry.satellites.retain(|sat| sat.prn != 16);
            }
        }
        let first = Loss::new(1, 16).evidence(&run).unwrap();
        assert_eq!(
            (
                first.before,
                first.recovery,
                first.next.map(|loss| loss.epoch),
                first.observed_until
            ),
            (Some(0), None, Some(5), 5)
        );
        assert_eq!(first.after, Some((2, Some(Channel::Reacquiring))));
        let second = Loss::new(5, 16).evidence(&run).unwrap();
        assert_eq!(
            (second.previous.map(|loss| loss.epoch), second.recovery),
            (Some(1), None)
        );
        assert_eq!(second.incident, Incident::UnconfirmedLoss);
        assert_eq!(second.before, None);
        let prior = second.prior.unwrap();
        assert_eq!(prior.epoch, 4);
        assert_eq!(prior.channel, None);
        assert_eq!(prior.values, [None; 4]);
        assert!(Loss::new(1, 31).evidence(&run).is_none());
    }

    #[test]
    fn preceding_evidence_does_not_fill_missing_duplicate_or_nonfinite_rows() {
        let mut run = crate::demo::run();
        run.epochs = run.epochs.drain(40..43).collect();
        let loss = Loss::new(1, 16);
        run.epochs[0]
            .telemetry
            .events
            .push("LOSS G16 at the first snapshot".into());
        run.epochs[1].telemetry.events.push("LOSS G16 next".into());
        let initial = Loss { epoch: 0, ..loss }.evidence(&run).unwrap();
        assert!(initial.prior.is_none());
        let prior = &mut run.epochs[0];
        let sat = prior
            .telemetry
            .satellites
            .iter_mut()
            .find(|sat| sat.prn == 16)
            .unwrap();
        sat.channel = Channel::Tracking;
        sat.cn0 = Some(f64::NAN);
        sat.doppler = Some(425.);
        let track = prior
            .telemetry
            .tracks
            .iter_mut()
            .find(|track| track.prn == 16)
            .unwrap();
        track.pll_lock = f32::INFINITY;
        track.dll_error = 0.2;
        let evidence = loss.evidence(&run).unwrap();
        assert_eq!(evidence.before, None);
        assert_eq!(
            evidence.prior.unwrap().values,
            [None, Some(425.), None, Some(0.2)]
        );

        run.epochs[0].start_sample = run.epochs[1].start_sample + 1;
        let prior = &mut run.epochs[0];
        let copy = prior
            .telemetry
            .satellites
            .iter()
            .find(|sat| sat.prn == 16)
            .unwrap()
            .clone();
        prior.telemetry.satellites.push(copy);
        let evidence = loss.evidence(&run).unwrap().prior.unwrap();
        assert_eq!(evidence.gap_samples, None);
        assert_eq!(evidence.channel, None);
        assert_eq!(evidence.values, [None; 4]);
    }
}

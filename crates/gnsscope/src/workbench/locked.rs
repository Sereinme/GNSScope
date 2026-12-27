//! Confirmed receiver lock as recorded at each epoch, for analysis displays.

use crate::receiver::Epoch;
use crate::telemetry::{Angles, Channel, Satellite, TrackDiag, event_kind, event_prn};

pub(super) const NO_LOCK: &str = "NO CONFIRMED LOCK IN THIS RUN";
pub(super) const NO_LOCK_AT_CURSOR: &str = "NO CONFIRMED LOCK AT CURSOR";

pub(super) fn is_locked(sat: &Satellite) -> bool {
    sat.channel == Channel::Healthy
}

/// Events are buffered before a snapshot. A new tracking segment may already
/// be locked by the time the receiver saves the next set of channel values.
pub(super) fn segment_break(event: &str) -> Option<u8> {
    match event_kind(event) {
        "LOSS" | "REACQ" => event_prn(event),
        "TRK" if event.split_whitespace().nth(2) == Some("start") => event_prn(event),
        _ => None,
    }
}

/// A suspect channel can still deliver current measurements. Require a track
/// at this epoch and a continuous segment back to its last confirmed lock.
pub(super) fn weak_track(epochs: &[Epoch], index: usize, sat: &Satellite) -> bool {
    if sat.channel != Channel::Suspect
        || !epochs
            .get(index)
            .is_some_and(|e| e.telemetry.tracks.iter().any(|t| t.prn == sat.prn))
    {
        return false;
    }
    for epoch in epochs[..=index].iter().rev() {
        let data = &epoch.telemetry;
        match data
            .satellites
            .iter()
            .find(|s| s.prn == sat.prn)
            .map(|s| s.channel)
        {
            Some(Channel::Healthy) => return true,
            Some(Channel::Suspect) => {}
            _ => return false,
        }
        if data
            .events
            .iter()
            .any(|event| segment_break(event) == Some(sat.prn))
        {
            return false;
        }
    }
    false
}

pub(super) fn weak_cn0(epochs: &[Epoch], index: usize, sat: &Satellite) -> Option<f64> {
    sat.cn0
        .filter(|v| v.is_finite() && *v > 0. && weak_track(epochs, index, sat))
}

pub(super) fn weak_cn0_at(epochs: &[Epoch], index: usize, prn: u8) -> Option<f64> {
    let sat = epochs
        .get(index)?
        .telemetry
        .satellites
        .iter()
        .find(|s| s.prn == prn)?;
    weak_cn0(epochs, index, sat)
}

pub(super) fn satellites(sats: &[Satellite]) -> impl Iterator<Item = &Satellite> {
    sats.iter().filter(|sat| is_locked(sat))
}

pub(super) fn count(sats: &[Satellite]) -> Option<usize> {
    (!sats.is_empty()).then(|| satellites(sats).count())
}

pub(super) fn prns(epochs: &[Epoch]) -> [bool; 256] {
    let mut locked = [false; 256];
    for sat in epochs
        .iter()
        .flat_map(|e| satellites(&e.telemetry.satellites))
    {
        locked[usize::from(sat.prn)] = true;
    }
    locked
}

pub(super) fn mean_cn0(sats: &[Satellite], prn: Option<u8>) -> Option<f64> {
    let (sum, count) = satellites(sats)
        .filter(|sat| prn.is_none_or(|prn| sat.prn == prn))
        .filter_map(|sat| sat.cn0.filter(|value| value.is_finite()))
        .fold((0.0, 0), |(sum, count), value| (sum + value, count + 1));
    (count > 0 && sum.is_finite()).then(|| sum / f64::from(count))
}

pub(super) fn angles(sat: &Satellite) -> Option<Angles> {
    sat.angles
        .filter(|a| a.azimuth_deg.is_finite() && a.elevation_deg.is_finite())
}

pub(super) fn track_at(epoch: &Epoch, prn: u8) -> Option<&TrackDiag> {
    satellites(&epoch.telemetry.satellites).find(|sat| sat.prn == prn)?;
    epoch.telemetry.tracks.iter().find(|track| track.prn == prn)
}

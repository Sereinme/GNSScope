//! Confirmed receiver lock as recorded at each epoch, for analysis displays.

use crate::receiver::Epoch;
use crate::telemetry::{Angles, Channel, Satellite, TrackDiag};

pub(super) const NO_LOCK: &str = "NO CONFIRMED LOCK IN THIS RUN";
pub(super) const NO_LOCK_AT_CURSOR: &str = "NO CONFIRMED LOCK AT CURSOR";

pub(super) fn is_locked(sat: &Satellite) -> bool {
    sat.channel == Channel::Healthy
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

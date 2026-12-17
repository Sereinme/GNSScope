//! Preserve archived decimal observations in the experiment worker. Enabling
//! float_roundtrip globally also changes 0.6 replay CSV bytes. Read just the
//! numeric columns used by the L1 comparison, one epoch at a time. L2C already
//! stores its own round-trip strings. No duplicate run or matrix is retained.
use crate::receiver::{Epoch, Run};
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::value::RawValue;
use std::sync::atomic::AtomicBool;

pub(crate) fn decode_experiment(json: &str, cancel: &AtomicBool) -> serde_json::Result<Run> {
    super::decode::snapshot::<true>(json, cancel)
}

struct Reading(f64);
impl<'de> Deserialize<'de> for Reading {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = <&RawValue>::deserialize(d)?;
        raw.get().parse().map(Self).map_err(D::Error::custom)
    }
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(default)]
    telemetry: Columns,
}
#[derive(Default, Deserialize)]
struct Columns {
    satellites: Vec<Channel>,
    position: Option<Fix>,
}
#[derive(Deserialize)]
struct Channel {
    cn0: Option<Reading>,
}
#[derive(Deserialize)]
struct Fix {
    altitude_m: Reading,
    speed_mps: Option<Reading>,
    pdop: Option<Reading>,
    gps_time: Option<Reading>,
    ecef: Option<[Reading; 3]>,
}

pub(super) fn epoch(raw: &str) -> serde_json::Result<Epoch> {
    let mut epoch: Epoch = serde_json::from_str(raw)?;
    let columns = serde_json::from_str::<Snapshot>(raw)?.telemetry;
    let telemetry = &mut epoch.telemetry;
    for (sat, channel) in telemetry.satellites.iter_mut().zip(columns.satellites) {
        sat.cn0 = channel.cn0.map(|v| v.0);
    }
    if let (Some(p), Some(fix)) = (&mut telemetry.position, columns.position) {
        p.altitude_m = fix.altitude_m.0;
        p.speed_mps = fix.speed_mps.map(|v| v.0);
        p.pdop = fix.pdop.map(|v| v.0);
        p.gps_time = fix.gps_time.map(|v| v.0);
        p.ecef = fix.ecef.map(|xyz| xyz.map(|v| v.0));
    }
    Ok(epoch)
}

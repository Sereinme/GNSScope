//! Keep serde_json's fast slice decoder (including borrowed matrix strings).
//! A seed passes the cancellation flag down to the unbounded epoch sequence.
use crate::receiver::{Epoch, Run};
use serde::de::{DeserializeSeed, Deserializer, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::{
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};

pub(crate) fn decode(json: &str, cancel: &AtomicBool) -> serde_json::Result<Run> {
    snapshot::<false>(json, cancel)
}

pub(super) fn snapshot<const RESEARCH: bool>(
    json: &str,
    cancel: &AtomicBool,
) -> serde_json::Result<Run> {
    let mut de = serde_json::Deserializer::from_str(json);
    let run = (&mut de).deserialize_map(Snapshot::<RESEARCH>(cancel))?;
    de.end()?;
    Ok(run)
}

struct Snapshot<'a, const RESEARCH: bool>(&'a AtomicBool);
struct Epochs<'a, const RESEARCH: bool>(&'a AtomicBool);

impl<'de, const RESEARCH: bool> Visitor<'de> for Snapshot<'_, RESEARCH> {
    type Value = Run;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a receiver snapshot")
    }
    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Run, M::Error> {
        let mut l2c = None;
        let mut components = None;
        let (mut cm, mut samples, mut scans, mut detection, mut epochs) =
            (None, None, None, None, None);
        while let Some(key) = map.next_key::<String>()? {
            if self.0.load(Ordering::Acquire) {
                return Err(M::Error::custom("Replay cancelled"));
            }
            match key.as_str() {
                "components" if components.is_none() => components = Some(map.next_value()?),
                "l2c" if l2c.is_none() => l2c = Some(map.next_value()?),
                "cm" if cm.is_none() => cm = Some(map.next_value()?),
                "samples" if samples.is_none() => samples = Some(map.next_value()?),
                "scans" if scans.is_none() => scans = Some(map.next_value()?),
                "detection" if detection.is_none() => detection = Some(map.next_value()?),
                "epochs" if epochs.is_none() => {
                    epochs = Some(map.next_value_seed(Epochs::<RESEARCH>(self.0))?)
                }
                "components" | "l2c" | "cm" | "samples" | "scans" | "detection" | "epochs" => {
                    return Err(M::Error::custom(format!("duplicate field {key}")));
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(Run {
            components: components.flatten(),
            l2c: l2c.flatten(),
            cm: cm.flatten(),
            samples: samples.ok_or_else(|| M::Error::missing_field("samples"))?,
            scans: scans.ok_or_else(|| M::Error::missing_field("scans"))?,
            detection: detection.flatten(),
            epochs: epochs.ok_or_else(|| M::Error::missing_field("epochs"))?,
        })
    }
}

impl<'de, const RESEARCH: bool> DeserializeSeed<'de> for Epochs<'_, RESEARCH> {
    type Value = Vec<Epoch>;
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        de.deserialize_seq(self)
    }
}

impl<'de, const RESEARCH: bool> Visitor<'de> for Epochs<'_, RESEARCH> {
    type Value = Vec<Epoch>;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("receiver epochs")
    }
    fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> Result<Self::Value, S::Error> {
        let mut epochs = Vec::new();
        loop {
            let next = if RESEARCH {
                seq.next_element::<&serde_json::value::RawValue>()?
                    .map(|raw| super::precision::epoch(raw.get()))
                    .transpose()
                    .map_err(S::Error::custom)?
            } else {
                seq.next_element()?
            };
            let Some(epoch) = next else { break };
            if self.0.load(Ordering::Acquire) {
                return Err(S::Error::custom("Replay cancelled"));
            }
            epochs.push(epoch);
        }
        Ok(epochs)
    }
}

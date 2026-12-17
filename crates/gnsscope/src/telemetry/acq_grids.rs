use super::{AcqGrid, AcqRecord};
use serde::{Deserialize, Deserializer, Serializer, ser::SerializeSeq};
use std::sync::Arc;

pub(crate) const MAX_GRID_FLOATS: usize = 170_000;
pub(crate) const MAX_MISS_GRIDS: usize = 3;
pub(crate) const MAX_REACQUISITION_GRIDS: usize = 4;
pub(crate) const MAX_RUN_GRIDS: usize = 32 + MAX_MISS_GRIDS + MAX_REACQUISITION_GRIDS;
const HEADER_BYTES: usize = 24;
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

impl AcqGrid {
    pub(crate) fn matches(&self, record: &AcqRecord) -> bool {
        self.prn == record.prn
            && self.at_ms == record.at_ms
            && self.doppler_hz.get(self.peak_row) == Some(&record.doppler_hz)
            && self.code_chips.get(self.peak_col) == Some(&record.code_phase)
    }

    fn valid(&self) -> bool {
        let (rows, cols) = (self.doppler_hz.len(), self.code_chips.len());
        let axis_valid = |axis: &[f32]| {
            axis.iter().all(|value| value.is_finite())
                && axis.windows(2).all(|pair| pair[0] < pair[1])
        };
        if !(1..=32).contains(&self.prn)
            || dimensions(rows, cols) != Some(self.power.len())
            || self.peak_row >= rows
            || self.peak_col >= cols
            || !axis_valid(&self.doppler_hz)
            || !axis_valid(&self.code_chips)
            || self.code_chips[0] < 0.0
            || self.code_chips[cols - 1] >= 1023.0
        {
            return false;
        }
        let peak = self.power[self.peak_row * cols + self.peak_col];
        self.power.iter().all(|value| (0.0..=peak).contains(value)) && peak.is_finite()
    }

    fn encode(&self) -> String {
        // Version, PRN, simulation flag, reserved byte, then little-endian u32
        // window time, dimensions and peak indices. Three f32 arrays follow.
        let floats = self.doppler_hz.len() + self.code_chips.len() + self.power.len();
        let mut bytes = Vec::with_capacity(HEADER_BYTES + 4 * floats);
        bytes.extend([1, self.prn, u8::from(self.simulated), 0]);
        for value in [
            self.at_ms,
            self.doppler_hz.len() as u32,
            self.code_chips.len() as u32,
            self.peak_row as u32,
            self.peak_col as u32,
        ] {
            bytes.extend(value.to_le_bytes());
        }
        for value in self
            .doppler_hz
            .iter()
            .chain(&self.code_chips)
            .chain(&self.power)
        {
            bytes.extend(value.to_le_bytes());
        }
        encode_base64(&bytes)
    }

    fn decode(text: &str) -> Option<Self> {
        let max_bytes = HEADER_BYTES + 4 * MAX_GRID_FLOATS;
        if text.len() > (max_bytes * 4).div_ceil(3) {
            return None;
        }
        let bytes = decode_base64(text)?;
        let &[1, prn, simulated @ (0 | 1), 0] = bytes.get(..4)? else {
            return None;
        };
        let words = bytes.get(4..)?.as_chunks::<4>();
        if !words.1.is_empty() {
            return None;
        }
        let mut words = words.0.iter();
        let at_ms = u32::from_le_bytes(*words.next()?);
        let rows = u32::from_le_bytes(*words.next()?) as usize;
        let cols = u32::from_le_bytes(*words.next()?) as usize;
        let peak_row = u32::from_le_bytes(*words.next()?) as usize;
        let peak_col = u32::from_le_bytes(*words.next()?) as usize;
        let cells = dimensions(rows, cols)?;
        if words.len() != rows + cols + cells {
            return None;
        }
        let mut values = words.map(|word| f32::from_le_bytes(*word));
        let grid = Self {
            prn,
            at_ms,
            doppler_hz: values.by_ref().take(rows).collect(),
            code_chips: values.by_ref().take(cols).collect(),
            power: values.collect(),
            peak_row,
            peak_col,
            simulated: simulated == 1,
        };
        grid.valid().then_some(grid)
    }
}

fn dimensions(rows: usize, cols: usize) -> Option<usize> {
    let cells = rows.checked_mul(cols)?;
    let floats = cells.checked_add(rows)?.checked_add(cols)?;
    (cells > 0 && floats <= MAX_GRID_FLOATS).then_some(cells)
}

pub(super) fn serialize<S: Serializer>(grids: &[Arc<AcqGrid>], ser: S) -> Result<S::Ok, S::Error> {
    let mut seq = ser.serialize_seq(Some(grids.len()))?;
    for grid in grids {
        if !grid.valid() {
            return Err(serde::ser::Error::custom("invalid acquisition grid"));
        }
        seq.serialize_element(&grid.encode())?;
    }
    seq.end()
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<Vec<Arc<AcqGrid>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry<'a> {
        Encoded(#[serde(borrow)] std::borrow::Cow<'a, str>),
        Ignored(serde::de::IgnoredAny),
    }
    Ok(Option::<Vec<Entry<'_>>>::deserialize(de)?
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Encoded(text) => AcqGrid::decode(&text).map(Arc::new),
            Entry::Ignored(_) => None,
        })
        .take(MAX_RUN_GRIDS)
        .collect())
}

fn encode_base64(bytes: &[u8]) -> String {
    let mut text = String::with_capacity((bytes.len() * 4).div_ceil(3));
    for chunk in bytes.chunks(3) {
        let mut group = [0; 4];
        group[1..1 + chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes(group);
        for shift in [18, 12, 6, 0].into_iter().take(chunk.len() + 1) {
            text.push(char::from(BASE64[((bits >> shift) & 63) as usize]));
        }
    }
    text
}

fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.as_bytes().chunks(4) {
        if chunk.len() < 2 {
            return None;
        }
        let mut bits = 0_u32;
        for (index, byte) in chunk.iter().copied().enumerate() {
            let digit = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'-' => 62,
                b'_' => 63,
                _ => return None,
            };
            bits |= u32::from(digit) << (18 - index * 6);
        }
        bytes.extend_from_slice(&bits.to_be_bytes()[1..chunk.len()]);
    }
    Some(bytes)
}

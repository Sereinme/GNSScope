//! Desktop L5 runs publish an event stream and an epoch stream. The SQLite
//! tail is independent evidence even for V01, which has no payload checksums.
use super::{Epoch, Number, Snapshot, sidecar};
use gnss_core::l5::{
    FS,
    archive::{DEFAULT_SPAN, Reader},
};
use std::{
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

const STEP: u64 = FS / 5;

#[cfg(test)]
mod v01;

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "GPS-L5 history, event and epoch archives disagree",
    )
}

// Reader::open validates each seal's CRC and terminal index. Keep the two
// independent seal tags in order, so replacing even an entire archive fails.
pub(super) fn seals(dir: &Path) -> io::Result<Option<[u64; 2]>> {
    fn tag(path: &Path) -> io::Result<Option<u64>> {
        let mut file = std::fs::File::open(path.join("complete"))?;
        let mut header = [0; 32];
        file.read_exact(&mut header)?;
        if header[8..16] != DEFAULT_SPAN.to_le_bytes() {
            return Err(invalid());
        }
        match (&header[..8], file.metadata()?.len()) {
            (b"GNSL5V01", 32) => Ok(None),
            (b"GNSL5V02", 48) => {
                let mut suffix = [0; 16];
                file.read_exact(&mut suffix)?;
                Ok(Some(u64::from_le_bytes(suffix[8..].try_into().unwrap())))
            }
            _ => Err(invalid()),
        }
    }
    match (tag(dir)?, tag(&dir.join("epochs"))?) {
        (None, None) => Ok(None),
        (Some(a), Some(b)) => Ok(Some([a, b])),
        _ => Err(invalid()),
    }
}

pub(crate) struct Indexed {
    events: Reader,
    rows: Reader,
    policy: Option<super::L5Policy>,
    tail: Vec<u8>,
    legacy: bool,
}

impl Snapshot {
    // The library is attached when reading a saved run. Live L5 snapshots
    // also lack seal tags until both streams have finished.
    pub(crate) fn is_l5_v01(&self) -> bool {
        self.l5 && self.archive_id.is_some() && self.library.is_some() && self.seals.is_none()
    }

    fn open_at(&self, library: &Path) -> io::Result<Indexed> {
        let dir = sidecar(library, self.archive_id.ok_or_else(invalid)?);
        let events = Reader::open(&dir)?;
        let rows = Reader::open(&dir.join("epochs"))?;
        if events.samples() != rows.samples()
            || !self.valid(rows.samples())
            || seals(&dir)? != self.seals
        {
            return Err(invalid());
        }
        Ok(Indexed {
            events,
            rows,
            policy: self.epochs[0].l5_health_policy,
            tail: serde_json::to_vec(&self.epochs[0])?,
            legacy: self.seals.is_none(),
        })
    }

    pub(super) fn reader(&self) -> io::Result<Indexed> {
        if let Some(path) = &self.library {
            self.open_at(path)
        } else {
            self.open_at(&crate::Archive::location().map_err(io::Error::other)?)
        }
    }

    pub(crate) fn check_archive(
        &self,
        library: &Path,
        replay: Option<&AtomicBool>,
    ) -> io::Result<()> {
        let mut reader = self.open_at(library)?;
        let end = reader.samples();
        // Only the replay worker preflights the whole history. New writes were
        // verified by Writer::finish. Comparison workers validate their windows.
        let mut from = if replay.is_some() {
            0
        } else {
            (end - 1) / STEP * STEP
        };
        while from < end {
            if replay.is_some_and(|c| c.load(Ordering::Acquire)) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let through = (from + DEFAULT_SPAN * 10).min(end);
            reader.epochs(from, through, |_| Ok(()))?;
            from = through;
        }
        Ok(())
    }
}

pub(crate) fn open_l5(id: u64) -> io::Result<Indexed> {
    crate::Archive::l5_snapshot(id)
        .map_err(io::Error::other)?
        .reader()
}

impl Indexed {
    pub(crate) fn samples(&self) -> u64 {
        self.rows.samples()
    }

    pub(crate) fn visit(
        &mut self,
        from: u64,
        through: u64,
        mut emit: impl FnMut(u64, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        self.checked(from, through, |e, bytes| emit(e.sample, bytes))
    }

    pub(super) fn epochs(
        &mut self,
        from: u64,
        through: u64,
        mut emit: impl FnMut(Epoch) -> io::Result<()>,
    ) -> io::Result<()> {
        self.checked(from, through, |e, _| emit(e))
    }

    fn checked(
        &mut self,
        mut from: u64,
        through: u64,
        mut emit: impl FnMut(Epoch, &[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let end = self.samples();
        if from >= through || through > end {
            return Err(invalid());
        }
        // Stage one 3 s block at most. Do not hand a mismatched publication to
        // the UI or a streaming exporter before the independent checks pass.
        while from < through {
            let stop = ((from / DEFAULT_SPAN + 1) * DEFAULT_SPAN).min(through);
            let mut previous = from / STEP * STEP;
            let mut block = Vec::new();
            self.rows.visit(from, stop, |sample, bytes| {
                if sample != (previous + STEP).min(end) {
                    return Err(invalid());
                }
                let epoch: Epoch = serde_json::from_slice(bytes)?;
                if epoch.sample != sample
                    || epoch.l5_health_policy != self.policy
                    || !epoch.valid(sample, true, true)
                {
                    return Err(invalid());
                }
                if sample == end && serde_json::to_vec(&epoch)? != self.tail {
                    return Err(invalid());
                }
                block.push((epoch, bytes.to_vec()));
                previous = sample;
                Ok(())
            })?;
            if previous != if stop == end { end } else { stop / STEP * STEP } {
                return Err(invalid());
            }
            let mut epochs = block.iter();
            self.events.visit(from, stop, |sample, bytes| {
                let (epoch, _) = epochs.next().ok_or_else(invalid)?;
                if epoch.sample != sample {
                    return Err(invalid());
                }
                if self.legacy || sample == end {
                    verify_event(epoch, bytes)?;
                }
                Ok(())
            })?;
            if epochs.next().is_some() {
                return Err(invalid());
            }
            for (epoch, bytes) in block {
                emit(epoch, &bytes)?;
            }
            from = stop;
        }
        Ok(())
    }
}

// These lines are the independently saved prefix of Writer::epoch. In V01
// nothing authenticates fields present only in an intermediate JSON row.
fn verify_event(e: &Epoch, bytes: &[u8]) -> io::Result<()> {
    let mut expected = Vec::new();
    let t = e.sample;
    writeln!(
        expected,
        "{t},epoch,{},{}",
        e.channels.len(),
        e.solution.is_some()
    )?;
    let number = |v: Option<Number>| v.map(String::from).unwrap_or_default();
    for c in &e.channels {
        let p = c.pilot.as_ref().ok_or_else(invalid)?;
        writeln!(
            expected,
            "{t},channel,{},{},{},{},{},{},{},{},{},{},{},{},{}",
            c.prn,
            c.segment,
            number(c.symbol_sample),
            p.nh20,
            number(c.cn0_dbhz),
            number(c.doppler_hz),
            p.symbols,
            c.frames,
            p.healthy.map(|v| v.to_string()).unwrap_or_default(),
            c.ephemeris,
            c.transmit_time.map(|v| v.0.to_string()).unwrap_or_default(),
            number(c.transmit_time.map(|v| v.1)),
            number(c.pseudorange_m)
        )?;
    }
    if let Some(p) = &e.solution {
        writeln!(
            expected,
            "{t},fix,{},{},{},{},{},{}",
            p.ecef[0].0, p.ecef[1].0, p.ecef[2].0, p.clock_bias_s.0, p.n_sats, p.residual_rms_m.0
        )?;
    }
    if !bytes.starts_with(&expected) {
        return Err(invalid());
    }
    Ok(())
}

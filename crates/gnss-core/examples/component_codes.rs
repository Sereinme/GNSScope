//! Emit signed chips and subcarrier samples for scripts/component_reference.py.
use gnss_core::signal::{Replica, SignalId, SignalKey};
use std::io::{self, Write};

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    let gps = [SignalId::GpsL1Cd, SignalId::GpsL1Cp]
        .into_iter()
        .flat_map(|id| (1..=32).map(move |prn| SignalKey::new(id, prn).unwrap()));
    for key in gps.chain((1..=63).map(|prn| SignalKey::b1i(prn).unwrap())) {
        let r = Replica::new(key).unwrap();
        let secondary = key.secondary_code().unwrap_or_default();
        writeln!(
            out,
            "{} {} {} {} {}",
            key.signal().as_str(),
            key.prn(),
            r.primary.len(),
            r.waveform.len(),
            secondary.len()
        )?;
        for chips in [&r.primary[..], &r.waveform, secondary] {
            out.write_all(&chips.iter().map(|&s| s as u8).collect::<Vec<_>>())?;
        }
    }
    out.flush()
}

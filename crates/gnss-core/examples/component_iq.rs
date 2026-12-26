//! Replay an Int8 IQ file, emitting component diagnostics as CSV on stdout.
use gnss_core::{
    receiver::component::{process, Config},
    signal::{SignalId, SignalKey},
};
use std::{
    fs::File,
    io::{self, Write},
    sync::atomic::AtomicBool,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<_> = std::env::args_os().skip(1).collect();
    if !(5..=9).contains(&a.len()) {
        return Err("expected IQ_PATH B1I|L1CD|L1CP PRN FS_HZ IF_HZ [DURATION_MS [CHUNK_SAMPLES [DOPPLER_MAX_HZ [RETRY_MS]]]]".into());
    }
    let arg = |i: usize| a[i].to_str().ok_or("Expected an ASCII argument");
    let prn = arg(2)?.parse()?;
    let key = match arg(1)? {
        "B1I" => SignalKey::b1i(prn),
        "L1CD" => SignalKey::new(SignalId::GpsL1Cd, prn),
        "L1CP" => SignalKey::new(SignalId::GpsL1Cp, prn),
        _ => None,
    }
    .ok_or("Invalid component or PRN")?;
    let mut cfg = Config::new(key, arg(3)?.parse()?);
    cfg.if_hz = arg(4)?.parse()?;
    if a.len() > 5 {
        cfg.duration_ms = arg(5)?.parse()?;
    }
    if a.len() > 6 {
        cfg.chunk_samples = arg(6)?.parse()?;
    }
    if a.len() > 7 {
        cfg.doppler_max_hz = arg(7)?.parse()?;
    }
    if a.len() > 8 {
        cfg.retry_ms = arg(8)?.parse()?;
    }
    cfg.validate()?;
    let file = File::open(&a[0])?;
    if !file.metadata()?.len().is_multiple_of(2) {
        return Err("Incomplete IQ pair".into());
    }
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(out,"component,prn,sample_rate_hz,if_hz,segment,state,sample,decision_sample_exclusive,doppler_hz,peak_ratio,power,soft,carrier_cycles,phase_error_rad,code_error_samples,peak_shift_samples,secondary_index,pilot_polarity")?;
    let summary = process(file, cfg, &AtomicBool::new(false), |e| {
        write!(
            out,
            "{},{},{},{},{},{:?},{},{},{},{},",
            e.key.signal().as_str(),
            e.key.prn(),
            cfg.sample_rate_hz,
            cfg.if_hz,
            e.segment,
            e.state,
            e.sample,
            e.decision_sample_exclusive,
            e.doppler_hz,
            e.peak_ratio
        )?;
        if let Some(t) = e.tracking {
            writeln!(
                out,
                "{},{},{},{},{},{},{},{}",
                t.power,
                t.soft,
                t.carrier_cycles,
                t.phase_error_rad,
                t.code_error_samples,
                t.peak_shift_samples,
                t.secondary_index.map(|v| v.to_string()).unwrap_or_default(),
                t.pilot_polarity.map(|v| v.to_string()).unwrap_or_default()
            )
        } else {
            writeln!(out, ",,,,,,,")
        }
    })?;
    out.flush()?;
    eprintln!("{summary:?}");
    Ok(())
}

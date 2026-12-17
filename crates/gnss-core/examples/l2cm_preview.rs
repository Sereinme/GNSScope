//! `l2cm_preview IQ_PATH [PRN [CHUNK_SAMPLES [BLANK_START BLANK_END]]]`
//! CSV on stdout, events and bounded summary on stderr. Sample ranges are half-open.
use gnss_core::l2cm::{preview, Config, Update};
use std::io::{self, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if !matches!(args.len(), 1..=3 | 5) {
        return Err("expected IQ_PATH [PRN [CHUNK_SAMPLES [BLANK_START BLANK_END]]]".into());
    }
    let mut config = Config::default();
    if let Some(prn) = args.get(1) {
        config.prn = prn.parse()?;
    }
    if let Some(chunk) = args.get(2) {
        config.chunk_samples = chunk.parse()?;
    }
    if args.len() == 5 {
        config.interruption = Some(args[3].parse()?..args[4].parse()?);
    }
    eprintln!("{config:?} GPS L2C CM preview only, no PVT");
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(
        out,
        "sample,delay_samples,doppler_hz,ratio,coherence,phase_error_rad,state"
    )?;
    let mut last = 0;
    let summary = preview(
        &args[0],
        &config,
        || false,
        |update| match update {
            Update::Epoch(e) => writeln!(
                out,
                "{},{},{},{},{},{},{:?}",
                e.sample,
                e.delay_samples,
                e.doppler_hz,
                e.ratio,
                e.coherence,
                e.phase_error_rad,
                e.state
            )
            .expect("write epoch"),
            Update::Event(e) => eprintln!("{e:?}"),
            Update::Progress {
                processed_samples,
                total_samples,
            } => {
                assert!(last < processed_samples && processed_samples <= total_samples);
                last = processed_samples;
            }
        },
    )?;
    out.flush()?;
    assert_eq!(last, summary.total_samples);
    eprintln!("{summary:?}");
    Ok(())
}

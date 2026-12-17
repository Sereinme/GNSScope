//! cargo run --release -p gnss-core --example l2c_tracking -- INPUT.dat [--cl-carrier NEW.csv] > symbols.csv
use gnss_core::l2cm::multi::{track_with_carrier, ClCarrier};
use std::{
    io::{self, Write},
    path::Path,
    sync::atomic::AtomicBool,
};

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().expect("expected IQ path");
    let mut diagnostics = match (args.next(), args.next(), args.next()) {
        (None, None, None) => None,
        (Some(flag), Some(name), None) if flag == "--cl-carrier" => {
            let mut w = io::BufWriter::new(std::fs::File::create_new(name)?);
            writeln!(w,"prn,segment,sample,center_sample,origin_sample,cycles,split_hz,step_minus_split_cycles")?;
            Some(w)
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected INPUT [--cl-carrier NEW.csv]",
            ))
        }
    };
    let mut previous = [None::<ClCarrier>; 33];
    let mut diagnostic_result = Ok(());
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut counts = [[0_u64; 3]; 33];
    let mut processed = 0;
    let cancelled = AtomicBool::new(false);
    let mut result = Ok(());
    writeln!(
        out,
        "prn,sample,soft,doppler_hz,cn0_dbhz,locked,cl_locked,cl_phase,ratio,segment"
    )?;
    let status = track_with_carrier(
        Path::new(&path),
        &cancelled,
        |n, batch| {
            processed = n;
            for s in batch {
                let c = &mut counts[s.prn as usize];
                c[0] += 1;
                c[1] += s.cl_locked as u64;
                c[2] = s.segment + 1;
                result = writeln!(
                    out,
                    "{},{:.6},{:.6},{:.6},{:.3},{},{},{},{:.3},{}",
                    s.prn,
                    s.sample,
                    s.soft,
                    s.doppler_hz,
                    s.cn0_dbhz,
                    s.locked,
                    s.cl_locked,
                    s.cl_phase.map(|p| p.to_string()).unwrap_or_default(),
                    s.ratio,
                    s.segment
                );
                if result.is_err() {
                    cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
                    break;
                }
            }
        },
        |s, c| {
            let Some(w) = diagnostics.as_mut() else {
                return;
            };
            if diagnostic_result.is_err() {
                return;
            }
            let check = previous[s.prn as usize]
                .replace(c)
                .filter(|p| p.origin_sample == c.origin_sample)
                .map(|p| {
                    let dt =
                        (c.center_sample - p.center_sample) / gnss_core::l2cm::SAMPLE_RATE as f64;
                    format!(
                        "{:.9}",
                        c.cycles - p.cycles - 0.5 * (p.split_hz + c.split_hz) * dt
                    )
                })
                .unwrap_or_default();
            diagnostic_result = writeln!(
                w,
                "{},{},{:.6},{},{},{:.9},{:.6},{}",
                s.prn,
                s.segment,
                s.sample,
                c.center_sample,
                c.origin_sample,
                c.cycles,
                c.split_hz,
                check
            );
            if diagnostic_result.is_err() {
                cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        },
    );
    diagnostic_result?;
    if let Some(w) = diagnostics.as_mut() {
        w.flush()?;
    }
    result?;
    status?;
    out.flush()?;
    eprintln!("processed={processed}");
    for (prn, [cm, cl, arcs]) in counts.into_iter().enumerate().filter(|(_, c)| c[0] > 0) {
        eprintln!("G{prn:02} cm={cm} cl={cl} arcs={arcs}");
    }
    Ok(())
}

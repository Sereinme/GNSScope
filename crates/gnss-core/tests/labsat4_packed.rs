//! Full-file comparisons. Use `--release --ignored --nocapture` with the
//! private pairs in GNSSCOPE_LS4_DIR and a clean L1 pair in GNSSCOPE_LS4_L1.
use gnss_core::{
    io::{labsat::Recording, IqFormat, IqReader},
    l2c, l2cm, l5,
    receiver::{StreamingPvtConfig, StreamingPvtEvent, StreamingPvtRunner},
};
use std::{
    env,
    fs::File,
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

fn pair(key: &str, name: &str) -> Option<[PathBuf; 2]> {
    let path = match env::var_os(key) {
        Some(p) if name.is_empty() => PathBuf::from(p),
        Some(p) => PathBuf::from(p).join(name),
        None => {
            eprintln!("SKIP {name}: set {key} to the local fixture");
            return None;
        }
    };
    let pair = [path.with_extension("dat"), path.with_extension("LS4")];
    assert!(
        pair.iter().all(|p| p.is_file()),
        "missing paired input for {key}"
    );
    Some(pair)
}

fn samples([raw, packed]: &[PathBuf; 2], count: u64) -> io::Result<()> {
    let mut input = File::open(raw)?;
    let mut reader = IqReader::open(packed, IqFormat::Ls4Int8)?;
    assert_eq!(reader.total_samples(), count);
    assert_eq!(input.metadata()?.len(), count * 2);
    let mut buf = vec![num_complex::Complex::default(); 131_071];
    let mut bytes = vec![0; buf.len() * 2];
    let mut next = 0;
    loop {
        let n = reader.read(&mut buf, 131_071)?;
        if n == 0 {
            break;
        }
        input.read_exact(&mut bytes[..2 * n])?;
        for (sample, &[i, q]) in buf[..n].iter().zip(bytes.as_chunks::<2>().0) {
            assert_eq!(
                (sample.re, sample.im),
                (i as i8 as f64, q as i8 as f64),
                "sample {next}"
            );
            next += 1;
        }
    }
    assert_eq!(next, count);
    Ok(())
}

// Hash each full debug record independently in the same executable. Includes
// signed Doppler, acquisition decisions, tracking, navigation, all observables,
// and the absence or presence of each solution. No archive nonces or paths.
fn digest(value: impl std::fmt::Debug) -> u64 {
    let mut hash = DefaultHasher::new();
    format!("{value:?}").hash(&mut hash);
    hash.finish()
}

#[test]
#[ignore = "200 s paired L2C fixture"]
fn l2c_and_cm() -> io::Result<()> {
    let Some(pair) = pair("GNSSCOPE_LS4_DIR", "GPS_L2C_STATIC_200S_10P23MSPS_IQ8") else {
        return Ok(());
    };
    samples(&pair, 2_046_000_000)?;
    let run = |path: &Path| -> io::Result<_> {
        let mut epochs = vec![];
        let mut fixes = vec![];
        l2c::process(path, &AtomicBool::new(false), |e| {
            if e.status == "fix" {
                fixes.push(e.sample);
            }
            epochs.push(digest(e));
        })?;
        assert_eq!(
            (epochs.len(), fixes.len(), fixes[0]),
            (1000, 700, 493_086_000)
        );
        let mut cm = vec![];
        let config = l2cm::Config {
            prn: 28,
            chunk_samples: 131_071,
            ..Default::default()
        };
        let summary = l2cm::preview(path, &config, || false, |u| cm.push(u))?;
        assert!(summary.locked_epochs > 0);
        Ok((epochs, cm, summary))
    };
    assert_eq!(run(&pair[0])?, run(&pair[1])?);
    Ok(())
}

#[test]
#[ignore = "200 s paired L5 fixture"]
fn l5_pvt() -> io::Result<()> {
    let Some(pair) = pair("GNSSCOPE_LS4_DIR", "GPS_L5_STATIC_200S_30P69MSPS_IQ8") else {
        return Ok(());
    };
    samples(&pair, 6_138_000_000)?;
    let run = |path: &Path| -> io::Result<_> {
        let mut epochs = vec![];
        let mut fixes = vec![];
        let n = l5::process(Recording::cnav(path, true)?, &AtomicBool::new(false), |e| {
            // Seven channels can still produce the same fix count if the
            // eighth pilot locks onto an NH20 alias and never decodes I5.
            if let Some(position) = e.solution.as_ref().filter(|s| s.converged) {
                let velocity = e.velocity.as_ref().unwrap();
                assert_eq!(e.channels.len(), 8);
                for ch in &e.channels {
                    assert!(position.used_prns.contains(&ch.prn));
                    assert!(velocity.used_prns.contains(&ch.prn));
                }
                fixes.push(e.sample);
            }
            if e.sample == 6_138_000_000 {
                assert_eq!(e.channels.len(), 8);
                assert!(e.channels.iter().all(|ch| ch.frames == 32));
            }
            epochs.push(digest(e));
            Ok(())
        })?;
        assert_eq!(n, 6_138_000_000);
        assert_eq!(
            (epochs.len(), fixes.len(), fixes[0]),
            (1000, 790, 742_698_000)
        );
        Ok(epochs)
    };
    assert_eq!(run(&pair[0])?, run(&pair[1])?);
    Ok(())
}

#[test]
#[ignore = "independent clean L1 fixture at 5 Msps"]
fn l1_pvt() -> io::Result<()> {
    let Some(pair) = pair("GNSSCOPE_LS4_L1", "") else {
        return Ok(());
    };
    let count = pair[0].metadata()?.len() / 2;
    samples(&pair, count)?;
    let run = |path: &Path, format| -> io::Result<_> {
        let mut reader = IqReader::open(path, format)?;
        let mut c = StreamingPvtConfig {
            sample_rate_hz: 5e6,
            iq_format: format,
            chunk_ms: 13,
            ..Default::default()
        };
        c.acquisition.max_acq_prns_per_scan = 32;
        c.acquisition.cold_acq_interval_ms = 300_000;
        // The noiseless signal has unusually strong cross-correlation peaks.
        c.acquisition.threshold = 15.;
        c.tracking.fs = c.sample_rate_hz;
        c.tracking.carrier_aiding = true;
        c.tracking.dll_bw = 4.;
        c.tracking.pll_bw = 50.;
        c.continuous_pvt.integer_ms_ambiguity = Some(Default::default());
        // Ensure that both formats exercise successful and unsuccessful epochs
        // independently of the separate, unaided cold-start regression.
        c.continuous_pvt.initial_position_lla_rad =
            Some([35.27_f64.to_radians(), 137.01_f64.to_radians(), 100.]);
        let mut runner = StreamingPvtRunner::new(c);
        runner.enable_timing();
        let mut epochs = vec![];
        let mut fixes = 0;
        let summary = runner
            .stream_iq_reader_until_ms(&mut reader, count.div_ceil(5000) as usize, |step| {
                for event in &step.events {
                    if let StreamingPvtEvent::PvtOutput(p) = event {
                        fixes += usize::from(p.quality.converged);
                    }
                }
                epochs.push(digest(step.events));
            })
            .unwrap();
        let timing = runner.timing().unwrap();
        assert_eq!(summary.samples_read as u64, count);
        assert!(summary.event_counts.nav_subframes > 0 && timing.raw_observations > 0);
        assert!(fixes > 0 && fixes < summary.event_counts.pvt_outputs);
        eprintln!(
            "L1 {format:?}: {count} samples, {fixes} fixes, {} raw observations",
            timing.raw_observations
        );
        Ok((epochs, timing.observation_hash()))
    };
    assert_eq!(
        run(&pair[0], IqFormat::Int8)?,
        run(&pair[1], IqFormat::Ls4Int8)?
    );
    Ok(())
}

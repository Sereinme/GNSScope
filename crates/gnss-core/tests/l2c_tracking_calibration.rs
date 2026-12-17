//! Deterministic Int8 IQ controls for the L2C frontend, including acquisition.
use gnss_core::l2cm::multi::{track_with_carrier, Symbol};
use std::{fs::File, io::Write, path::PathBuf, sync::atomic::AtomicBool};

const PERIOD: usize = 204600;
const FS: f64 = 10_230_000.;
const L2: f64 = 1_227_600_000.;
const DELAY: usize = 1230;

fn code(mut r: u32, n: usize) -> Vec<i8> {
    (0..n)
        .map(|_| {
            let bit = r & 1;
            r = (r >> 1) ^ (bit * 0o445112474);
            1 - 2 * bit as i8
        })
        .collect()
}

// Independent triangular I,Q, each a difference of two U{0,...,63}.
// E|noise|² = 4*(64²-1)/12 = 1365. No clipping or DC offset.
fn noise(rng: &mut fastrand::Rng) -> [i8; 2] {
    let [a, b, c, d] = rng.u32(..).to_le_bytes();
    [
        (a & 63) as i8 - (b & 63) as i8,
        (c & 63) as i8 - (d & 63) as i8,
    ]
}

fn fixture(amplitude: i8, pilot: bool, dynamic: bool, epochs: usize) -> (Vec<Symbol>, Vec<f64>) {
    let path =
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("cm-{}.iq", fastrand::u64(..)));
    let mut f = File::create_new(&path).unwrap();
    let cm = code(0o124510070, 10230);
    let cl = code(0o652521276, 767250);
    let mut rng = fastrand::Rng::with_seed(0x445112474);
    let mut data = fastrand::Rng::with_seed(987);
    let mut buf = vec![0u8; 2 * PERIOD];
    f.write_all(&vec![0; 2 * DELAY]).unwrap();
    let mut truth = vec![];
    let mut prev = 0;
    let mut cursor = 0;
    // Solve t + integrated Doppler(t)/L2 = nominal transmit time.
    let edge = |i: usize| {
        if !dynamic {
            return i as f64;
        }
        let mut s = i as f64 + 0.375;
        for _ in 0..3 {
            s = i as f64 + 0.375 - (-1200. + 3. * s / FS) * s / L2;
        }
        s
    };
    for k in 0..epochs {
        let sign = if data.bool() { 1 } else { -1 };
        truth.push(DELAY as f64 + edge(k * PERIOD));
        for j in 0..PERIOD / 10 {
            let level = if j % 2 == 0 {
                cm[j / 2] * sign
            } else if pilot {
                cl[(k % 75) * 10230 + j / 2]
            } else {
                0
            };
            let i = k * PERIOD + j * 10;
            let t = edge(i);
            let end = edge(i + 10).floor() as usize;
            let mid = (t + 5.) / FS;
            let (sin, cos) = if dynamic {
                (std::f64::consts::TAU * (-1200. + 3. * mid) * mid).sin_cos()
            } else {
                (0., 1.)
            };
            for n in cursor..end {
                let x = if n == cursor {
                    level as f64 + (prev - level) as f64 * t.fract()
                } else {
                    level as f64
                };
                let a = x * amplitude as f64;
                let [u, v] = noise(&mut rng);
                let pos = 2 * (n % PERIOD);
                buf[pos] = (u + (a * cos).round() as i8) as u8;
                buf[pos + 1] = (v + (a * sin).round() as i8) as u8;
                if pos + 2 == buf.len() {
                    f.write_all(&buf).unwrap();
                }
            }
            prev = level;
            cursor = end;
        }
    }
    f.write_all(&buf[..2 * (cursor % PERIOD)]).unwrap();
    f.write_all(&[0; 32]).unwrap();
    drop(f);
    let mut out = vec![];
    let mut phase_error = 0_f64;
    let mut observations = 0;
    track_with_carrier(
        &path,
        &AtomicBool::new(false),
        |_, s| out.extend(s.iter().filter(|s| s.prn == 7).cloned()),
        |s, c| {
            if s.prn != 7 {
                return;
            }
            observations += 1;
            if dynamic {
                let cycles = |sample: f64| {
                    let t = (sample - DELAY as f64) / FS;
                    (-1200. + 3. * t) * t
                };
                let error = c.cycles - (cycles(c.center_sample) - cycles(c.origin_sample));
                phase_error = phase_error.max(error.abs());
                assert!(
                    (c.split_hz - (-1200. + 6. * (c.center_sample - DELAY as f64) / FS)).abs() < 4.
                );
            }
        },
    )
    .unwrap();
    if dynamic && pilot {
        eprintln!("CL max accumulated phase error={phase_error:.6} cycles over {observations} observations");
        assert_eq!(observations, epochs - 2);
        assert!(phase_error < 0.05);
    }
    assert_eq!(out.len(), epochs);
    assert!(out.iter().all(|s| s.segment == 0));
    (out, truth)
}

fn stats(x: &[f64]) -> (f64, f64) {
    let mean = x.iter().sum::<f64>() / x.len() as f64;
    (
        mean,
        (x.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / x.len() as f64).sqrt(),
    )
}

#[test]
#[ignore = "release deterministic multi-level CM/CL IQ"]
fn component_power() {
    let mut worst = 0_f64;
    for a in [1, 2, 4, 8, 16] {
        let (out, truth) = fixture(a, true, false, 100);
        let expected = 10. * ((a as f64).powi(2) * FS / (2. * 1365.)).log10();
        let (bias, spread) = stats(
            &out.iter()
                .map(|s| s.cn0_dbhz - expected)
                .collect::<Vec<_>>(),
        );
        let (offset, jitter) = stats(
            &out.iter()
                .zip(&truth)
                .map(|(s, t)| s.sample - t)
                .collect::<Vec<_>>(),
        );
        eprintln!("A={a} CM={expected:.3} bias={bias:.4} spread={spread:.4} delay={offset:.5} jitter={jitter:.5}");
        worst = worst.max(bias.abs());
    }
    assert!(worst < 0.35, "worst CM error {worst} dB");
}

#[test]
#[ignore = "release Doppler ramp, fractional edges, CM alone and CM+CL"]
fn moving_code() {
    let mut cm_only = 0.;
    for pilot in [false, true] {
        let (out, truth) = fixture(6, pilot, true, 240);
        let err = out
            .iter()
            .zip(&truth)
            .map(|(s, t)| s.sample - t)
            .collect::<Vec<_>>();
        let (mean, jitter) = stats(&err);
        let (bias, _) = stats(
            &out.iter()
                .map(|s| s.cn0_dbhz - 10. * (36. * FS / (2. * 1365.)).log10())
                .collect::<Vec<_>>(),
        );
        eprintln!(
            "pilot={pilot} offset={mean:.5} jitter={jitter:.5} cn0_bias={bias:.4} peak={:.5}",
            err.iter().copied().map(f64::abs).fold(0., f64::max)
        );
        assert!(out.iter().skip(2).all(|s| s.cl_locked == pilot));
        assert!(mean.abs() < 0.03 && jitter < 0.02 && bias.abs() < 0.35);
        if pilot {
            assert!(jitter < cm_only);
        } else {
            cm_only = jitter;
        }
    }
}

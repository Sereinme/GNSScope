use super::*;
use crate::l2cm::{code::replica, SAMPLE_RATE};

// Fibonacci recurrence seeded with PocketSDR's first 27 G07 output bits.
// The receiver uses the ICD Galois initial state instead.
fn reference() -> Vec<i8> {
    let mut bits: Vec<_> = b"000111101011011111001011000"
        .iter()
        .map(|b| b - b'0')
        .collect();
    for k in 27..10230 {
        let next = [3, 4, 5, 6, 9, 11, 13, 16, 19, 21, 24, 27]
            .iter()
            .fold(0, |a, &j| a ^ bits[k - j]);
        bits.push(next);
    }
    bits.into_iter()
        .flat_map(|b| {
            let mut chip = [0; 20];
            chip[..10].fill(1 - 2 * b as i8);
            chip
        })
        .collect()
}

fn vector(lag: f64, hz: f64, strength: f64, noise: f64) -> Vec<u8> {
    let code = reference();
    let n = code.len();
    let mut state = 1234567_u32;
    let mut random = || {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        noise * (2.0 * state as f64 / u32::MAX as f64 - 1.0)
    };
    let mut iq = Vec::with_capacity(4 * n);
    for t in 0..2 * n {
        let k = (t + n - lag as usize) % n;
        let x = strength
            * ((1.0 - lag.fract()) * code[k] as f64 + lag.fract() * code[(k + n - 1) % n] as f64);
        let (s, c) = (std::f64::consts::TAU * hz * t as f64 / SAMPLE_RATE as f64).sin_cos();
        iq.push((x * c + random()).round() as i8 as u8);
        iq.push((x * s + random()).round() as i8 as u8);
    }
    iq
}

#[test]
fn aligned_symbol_resolves_frequency_across_sign_edges() {
    let code = reference();
    let lag = code.len() / 2 - 71;
    let mut iq = vector(lag as f64, 716., 50., 0.);
    for pair in &mut iq[2 * lag..2 * (lag + code.len())] {
        *pair = pair.wrapping_neg();
    }
    let scan = scan(&iq, &code, 26..=31, &mut || false).unwrap();
    assert_ne!(scan.full.hz, scan.split.hz);
    let peak = scan.aligned_candidate(&iq, &code).unwrap();
    assert_eq!((peak.lag, peak.hz), (lag, 725.));
    iq.fill(0);
    assert!(scan.aligned_candidate(&iq, &code).is_none());
}

#[test]
fn single_bin_memory() {
    let code = replica(7, 10230, 20).unwrap();
    let iq = vector(1234., -1500., 60., 0.);
    let found = scan(&iq, &code, -60..=-60, &mut || false).unwrap();
    println!("single PRN, one bin: {found:?}");
    assert_eq!(found.full.lag, 1234);
    assert_eq!(found.split.lag, 1234);
    assert!(found.power_bytes <= 2 * 204600 * size_of::<f32>());
}

#[test]
fn small_fft_lag_and_split_reversal() {
    let code = &reference()[..640];
    let mut iq = vec![0; 4 * code.len()];
    for (i, x) in iq.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        x[0] = (code[(i + 1) % code.len()] * if i % 640 < 320 { 40 } else { -40 }) as u8;
    }
    let got = scan(&iq, code, 0..=0, &mut || false).unwrap();
    assert_eq!(got.split.lag, 639);
    assert!(got.split.ratio > got.full.ratio);
}

#[test]
#[ignore = "full 401-bin release controls"]
fn full_grid_controls() {
    let code = replica(7, 10230, 20).unwrap();
    for (lag, hz, amp, noise) in [
        (1234., -1500., 60., 0.),
        (204599., 5000., 60., 0.),
        (204599.5, -4987.5, 60., 0.),
        (0., 0., 0., 65.),
        (1734., 125., 0.1, 65.),
    ] {
        let iq = vector(lag, hz, amp, noise);
        let got = scan(&iq, &code, -200..=200, &mut || false).unwrap();
        println!("lag={lag} hz={hz} amp={amp} noise={noise} {got:?}");
        if amp < 1. {
            assert!(got.candidate().is_none());
            continue;
        }
        let peak = got.candidate().unwrap();
        let error = (peak.lag as f64 - lag + 102300.).rem_euclid(204600.) - 102300.;
        assert!(error.abs() <= 0.5 && (peak.hz - hz).abs() <= 12.5);
    }
}

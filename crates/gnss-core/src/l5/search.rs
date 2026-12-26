use super::{code, CnavConfig, SignalId, FS, MS, Z};
use rayon::prelude::*;
use rustfft::{Fft, FftPlanner};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, Default)]
pub struct Peak {
    pub prn: u8,
    pub delay: usize,
    pub hz: f64,
    pub ratio: f64,
}

/// One millisecond coherent, twelve noncoherent. No NH assumption. Store only
/// the input spectra and one power row per worker, never a search cube.
pub fn search(iq: &[Z], prns: &[u8]) -> Vec<Peak> {
    within(iq, prns, CnavConfig::l5())
}

#[test]
fn selected_q5_grid_and_dwell_end_before_nh_confirmation() {
    let q = code(SignalId::GpsL5Q, 7).unwrap();
    for (step, dwell, hz) in [(125, 4, -375), (250, 12, 750), (500, 20, -1500)] {
        let mut cfg = CnavConfig::l5();
        cfg.search.doppler_max_hz = 3 * step;
        cfg.doppler_step_hz = step;
        cfg.integration_ms = dwell;
        let mut x = vec![Z::default(); 21 * MS];
        let start = (dwell as usize - 1) * MS;
        for (i, z) in x.iter_mut().enumerate().skip(start) {
            let (amp, freq) = if i < start + MS { (1., hz) } else { (50., -hz) };
            *z = Z::from_polar(
                amp * q[((i + MS - 14) % MS) / 3] as f32,
                std::f32::consts::TAU * freq as f32 * i as f32 / FS as f32,
            );
        }
        assert!(within(&x[..start + MS - 1], &[7], cfg).is_empty());
        let p = within(&x, &[7], cfg)[0];
        assert_eq!((p.prn, p.hz, p.delay), (7, hz as f64, 14));
    }
}

pub(super) fn within(iq: &[Z], prns: &[u8], config: CnavConfig) -> Vec<Peak> {
    let dwell = config.integration_ms as usize * MS;
    if prns.is_empty() || iq.len() < dwell || iq[..dwell].iter().all(|z| *z == Z::default()) {
        return vec![];
    }
    // Immutable plans and at most 32 replicas (~7.5 MiB), shared between
    // repeated sweeps. Never cache input spectra or prior peak decisions.
    type Plan = Arc<dyn Fft<f32>>;
    static PLANS: OnceLock<(Plan, Plan)> = OnceLock::new();
    static CODES: [OnceLock<Vec<Z>>; 32] = [const { OnceLock::new() }; 32];
    let (fft, inv) = PLANS.get_or_init(|| {
        let mut planner = FftPlanner::new();
        (planner.plan_fft_forward(MS), planner.plan_fft_inverse(MS))
    });
    // Integer kHz offsets are cyclic shifts of a shared fractional-bin FFT.
    let subdivisions = (1_000 / config.doppler_step_hz) as i32;
    let bins = (config.search.doppler_max_hz / config.doppler_step_hz) as i32;
    let spectra: Vec<_> = (0..subdivisions)
        .map(|fraction| {
            let hz = f64::from(fraction) * f64::from(config.doppler_step_hz);
            let mut data = iq[..dwell].to_vec();
            if hz != 0. {
                for (i, x) in data.iter_mut().enumerate() {
                    *x *= Z::from_polar(
                        1.,
                        (-std::f64::consts::TAU * hz * i as f64 / FS as f64) as f32,
                    );
                }
            }
            fft.process(&mut data);
            data
        })
        .collect();
    prns.par_iter()
        .filter_map(|&prn| {
            let replica = CODES.get(prn.checked_sub(1)? as usize)?.get_or_init(|| {
                let mut replica: Vec<_> = code(SignalId::GpsL5Q, prn)
                    .unwrap()
                    .into_iter()
                    .flat_map(|x| [Z::new(x as f32, 0.); 3])
                    .collect();
                fft.process(&mut replica);
                replica.iter_mut().for_each(|z| *z = z.conj());
                replica
            });
            let mut best = Peak {
                prn,
                ..Peak::default()
            };
            let mut row = vec![0f32; MS];
            let mut buf = vec![Z::default(); MS];
            let mut scratch = vec![Z::default(); inv.get_inplace_scratch_len()];
            for bin in -bins..=bins {
                row.fill(0.);
                let shift = bin.div_euclid(subdivisions).rem_euclid(MS as i32) as usize;
                for x in spectra[bin.rem_euclid(subdivisions) as usize]
                    .as_chunks::<MS>()
                    .0
                {
                    let cut = MS - shift;
                    multiply(&mut buf[..cut], &replica[..cut], &x[shift..]);
                    multiply(&mut buf[cut..], &replica[cut..], &x[..shift]);
                    inv.process_with_scratch(&mut buf, &mut scratch);
                    for (p, z) in row.iter_mut().zip(&buf) {
                        *p += z.norm_sqr();
                    }
                }
                let mut delay = 0;
                let mut power = 0.;
                let mut sum = 0.;
                for (j, &p) in row.iter().enumerate() {
                    sum += p as f64;
                    if p >= power {
                        power = p;
                        delay = j;
                    }
                }
                let ratio = power as f64 * MS as f64 / sum;
                if ratio > best.ratio {
                    best = Peak {
                        prn,
                        delay,
                        hz: bin as f64 * config.doppler_step_hz as f64,
                        ratio,
                    };
                }
            }
            Some(best)
        })
        .collect()
}

fn multiply(dst: &mut [Z], a: &[Z], b: &[Z]) {
    for ((out, x), y) in dst.iter_mut().zip(a).zip(b) {
        *out = *x * *y;
    }
}

use super::{code, SignalId, FS, L5_SEARCH, MS, Z};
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
    within(iq, prns, L5_SEARCH.defaults.doppler_max_hz)
}

pub(super) fn within(iq: &[Z], prns: &[u8], doppler_max_hz: u32) -> Vec<Peak> {
    if prns.is_empty() || iq.len() < 12 * MS || iq[..12 * MS].iter().all(|z| *z == Z::default()) {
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
    // Integer kHz bins are cyclic shifts of either of two input transforms.
    let bins = (doppler_max_hz / L5_SEARCH.doppler_step_hz) as i32;
    let spectra = [0., L5_SEARCH.doppler_step_hz as f64].map(|hz| {
        let mut data = iq[..12 * MS].to_vec();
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
    });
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
                let shift = bin.div_euclid(2).rem_euclid(MS as i32) as usize;
                for x in spectra[bin.rem_euclid(2) as usize].as_chunks::<MS>().0 {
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
                        hz: bin as f64 * L5_SEARCH.doppler_step_hz as f64,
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

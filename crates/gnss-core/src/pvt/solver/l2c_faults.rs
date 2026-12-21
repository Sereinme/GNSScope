//! Paired single-fault audit (#38). The fault location and sign are known
//! only to the scorer. Both solvers start cold with identical measurements.
use super::*;
use crate::pvt::SatPos;
use std::{collections::BTreeMap, f64::consts::TAU};

const TRUTH: [f64; 3] = [6_378_137., 0., 0.];

fn normal(rng: &mut fastrand::Rng) -> f64 {
    (-2. * (1. - rng.f64()).ln()).sqrt() * (TAU * rng.f64()).cos()
}

fn sky(
    n: u8,
    seed: u64,
    iono: &IonoParams,
) -> (Vec<Pseudorange>, BTreeMap<u8, (SatPos, &IonoParams)>) {
    let mut rng = fastrand::Rng::with_seed(seed);
    let offset = TAU * rng.f64();
    let mut sats = BTreeMap::new();
    let mut ranges = Vec::new();
    for prn in 1..=n {
        let az = offset + TAU * (f64::from(prn) + 0.45 * rng.f64()) / f64::from(n);
        let el = if prn == n {
            65. + 19. * rng.f64()
        } else {
            8. + 50. * rng.f64()
        };
        let (s, c) = el.to_radians().sin_cos();
        // Intersect the local ray with a GPS orbital sphere. Approximate a dry
        // atmosphere separately from the inverse model. No broadcast ionosphere.
        let a = TRUTH[0] * s;
        let distance = (a * a + 26_560_000_f64.powi(2) - TRUTH[0].powi(2)).sqrt() - a;
        let path = distance + 2.37 / (s * s + 0.001).sqrt();
        let (sin, cos) = (7.292_115_146_7e-5 * path / 299_792_458.).sin_cos();
        let x = TRUTH[0] + distance * s;
        let y = distance * c * az.sin();
        let sat = SatPos {
            ecef: [
                cos * x - sin * y,
                sin * x + cos * y,
                distance * c * az.cos(),
            ],
            clock_correction_s: 0.,
            eccentric_anomaly: 0.,
        };
        sats.insert(prn, (sat, iono));
        let error = 1.5 * normal(&mut rng) + (1. + 7. * (1. - s).powi(2)) * (TAU * rng.f64()).sin();
        ranges.push(Pseudorange {
            prn,
            pseudorange_m: path + 150_000. + error,
            transmit_time_sow: 10_000. - path / 299_792_458.,
            receive_time_sow: 10_000. + 150_000. / 299_792_458.,
            cn0_db_hz: (33. + 15. * s + 3. * normal(&mut rng)).clamp(29., 51.),
            doppler_hz: 0.,
            tracking_jitter_chips: 0.,
        });
    }
    (ranges, sats)
}

#[derive(Default)]
struct Scores {
    accepted: usize,
    missed: usize,
    wrong_exclusion: usize,
    errors: Vec<f64>,
}

impl Scores {
    fn record(&mut self, solution: &PvtSolution, fault: Option<u8>) {
        self.wrong_exclusion +=
            usize::from(solution.excluded_prns.iter().any(|&p| Some(p) != fault));
        if l2c_acceptable(solution) {
            self.accepted += 1;
            self.missed += usize::from(fault.is_some_and(|p| solution.used_prns.contains(&p)));
            let distance = solution
                .ecef
                .iter()
                .zip(TRUTH)
                .map(|(x, y)| (x - y).powi(2))
                .sum::<f64>()
                .sqrt();
            self.errors.push(distance);
        }
    }
    fn p95(&mut self) -> f64 {
        self.errors.sort_by(f64::total_cmp);
        self.errors[(self.errors.len() * 95).div_ceil(100) - 1]
    }
}

#[test]
fn paired_single_satellite_faults() {
    let cfg = l2c_screening_config();
    let iono = IonoParams::default();
    println!("n,offset_m,trials,accepted,missed,wrong_exclusion,screen_p95_m,production_p95_m");
    for n in [4, 5, 6, 7, 8, 10, 12] {
        let mut rows: [(Scores, Scores); 3] = Default::default();
        for seed in 0..256 {
            let (mut ranges, sats) = sky(n, 0x0810_0000 + 1000 * u64::from(n) + seed, &iono);
            let index = seed as usize % ranges.len();
            let clean = ranges[index].pseudorange_m;
            for ((old, current), offset) in rows.iter_mut().zip([0., 85., -140.]) {
                let fault = (offset != 0.).then_some(ranges[index].prn);
                ranges[index].pseudorange_m = clean + offset;
                let screen = solve_model(
                    &ranges,
                    Model::L2c(&sats, L2cWeights::Screening),
                    [0.; 3],
                    &cfg,
                );
                let solution = solve_l2c(&ranges, &sats);
                // CM may refine a clean solution, never change the screening
                // verdict, exclusion identities or bring a rejected SV back.
                assert_eq!(l2c_acceptable(&screen), l2c_acceptable(&solution));
                assert_eq!(screen.excluded_prns, solution.excluded_prns);
                assert_eq!(screen.used_prns, solution.used_prns);
                if n <= 6 || !screen.excluded_prns.is_empty() {
                    assert_eq!(screen.ecef, solution.ecef);
                }
                old.record(&screen, fault);
                current.record(&solution, fault);
            }
        }
        for ((mut old, mut current), offset) in rows.into_iter().zip([0, 85, -140]) {
            let p95 = current.p95();
            println!(
                "{n},{offset},256,{},{},{},{:.2},{p95:.2}",
                current.accepted,
                current.missed,
                current.wrong_exclusion,
                old.p95()
            );
        }
    }
}

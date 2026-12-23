//! Release benchmark for the production-shaped batched PCPS acquisition path.

use gnss_core::acquisition::{PcpsAcquisition, PcpsConfig};
use std::hint::black_box;
use std::time::Instant;

#[path = "support/labsat_2023.rs"]
mod labsat;
const PRNS: &[usize] = &[9, 11, 22, 27];

#[test]
#[ignore = "requires June 2023 LabSat IQ (GNSSCOPE_LABSAT_2023_IQ), release PCPS benchmark"]
fn benchmark_batched_pcps_on_real_labsat_iq() {
    let iterations = std::env::var("GNSSCOPE_ACQUISITION_BENCHMARK_RUNS").map_or(5, |value| {
        value.parse::<usize>().expect("integer scan count")
    });
    assert!(iterations > 0, "at least one acquisition scan is required");
    let integrations = 10;
    let samples = labsat::window(&labsat::recording(), integrations);

    let config = PcpsConfig {
        fs: labsat::FS,
        if_freq: 0.0,
        doppler_center_hz: 0.0,
        doppler_max: 10_000.0,
        doppler_step: 250.0,
        coherent_integration_ms: 1.0,
        noncoherent_integrations: integrations,
        threshold: 3.0,
    };
    let mut acquisition = PcpsAcquisition::new(config);
    black_box(acquisition.acquire_many_at_sample(PRNS, black_box(&samples), 0));

    let started = Instant::now();
    for _ in 0..iterations {
        black_box(acquisition.acquire_many_at_sample(PRNS, black_box(&samples), 0));
    }
    let elapsed = started.elapsed();
    eprintln!(
        "completed {iterations} batched LabSat acquisitions in {:.6} s ({:.3} ms/scan)",
        elapsed.as_secs_f64(),
        elapsed.as_secs_f64() * 1e3 / iterations as f64,
    );
}

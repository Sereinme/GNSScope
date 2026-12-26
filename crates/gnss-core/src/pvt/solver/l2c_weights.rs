//! L2 CM code variance, independent of the L1 C/A receiver calibration.
//! The run settings supply the DLL gain and correlator spacing.
use super::{CnavLoops, PseudorangeSigmaModel, C_LIGHT};
use crate::l2cm::multi::dll_spacing_slots;

const SLOT_M: f64 = C_LIGHT / 1_023_000.0;
const INTEGRATION_S: f64 = 0.020;

fn thermal_m(cn0_db_hz: f64, loops: CnavLoops) -> f64 {
    // Budget CM alone since the CL pilot can be absent. E and L share
    // 1-D of their noise. Projecting L-E onto L+E gives D/(4 S) slots²
    // after linearization, with a finite-SNR loss for the noisy sum.
    // A one-pole filter with gain k passes k/(2-k) of white input variance.
    let snr = INTEGRATION_S * 10f64.powf(cn0_db_hz / 10.0);
    let spacing = dll_spacing_slots(loops);
    let loss = 1.0 + 2.0 / ((2.0 - spacing) * snr);
    SLOT_M * (loops.dll_gain / (2.0 - loops.dll_gain) * spacing / (4.0 * snr) * loss).sqrt()
}

fn multipath_m(cn0_db_hz: f64, loops: CnavLoops) -> f64 {
    // With a weak delayed replica of relative amplitude a and random
    // carrier phase, E/L balance can shift by half the spacing times
    // a*cos(phase). The RMS envelope is half_spacing * a / sqrt(2).
    // For fixed scattered power, a² grows inversely with direct power.
    // C/N0 only proxies attenuation; these are receiver priors, not a
    // measurement of reflected power. Retain the old 5 m scale as a
    // weak-signal slope: half amplitude for diffuse scatter, remaining
    // variance for excess loss beyond a factor of two below 45 dB-Hz.
    let loss = 10f64.powf((45.0 - cn0_db_hz) / 10.0);
    let variance = 25.0 * (0.25 * loss + 0.75 * (loss - 2.0).max(0.0));
    // Stop extrapolating the weak-echo approximation at a = 0.5.
    let envelope = 0.5 * dll_spacing_slots(loops) * SLOT_M / 2f64.sqrt();
    variance.sqrt().min(0.5 * envelope)
}

pub(super) fn sigma(
    loops: CnavLoops,
    cn0_db_hz: f64,
    elevation_rad: Option<f64>,
    iono_valid: bool,
) -> PseudorangeSigmaModel {
    // Zenith for the first Earth-centre iteration only. Preserve the
    // receiver's 1 m zenith ground term with bounded low-elevation mapping.
    let el = elevation_rad.unwrap_or(std::f64::consts::FRAC_PI_2);
    let elevation_m = 1.0 / el.sin().max(0.1);
    // A 350 km thin shell, not the neutral atmosphere's cosecant mapping.
    // Start with the existing 3 m L1 zenith prior and assume half the RMS
    // remains after Klobuchar (IS-GPS-200N §20.3.3.5.2.5). Scale delay
    // sigma by gamma, not its square. MT30 does not eliminate this error.
    let mapping = (1.0 - (6371.0 / 6721.0 * el.cos()).powi(2)).sqrt().recip();
    let iono_m = (if iono_valid { 1.5 } else { 3.0 }) * (77f64 / 60.0).powi(2) * mapping;
    let cn0_m = thermal_m(cn0_db_hz, loops);
    let scatter_m = multipath_m(cn0_db_hz, loops);
    // Independent 1.5 m broadcast/receiver range floor. The carrier-aided
    // code step is an innovation of this same DLL, not another observation.
    let total_m = (1.5 * 1.5
        + cn0_m * cn0_m
        + elevation_m * elevation_m
        + iono_m * iono_m
        + scatter_m * scatter_m)
        .sqrt()
        .clamp(0.5, 50.0);
    PseudorangeSigmaModel {
        total_m,
        cn0_m,
        elevation_m,
        iono_m,
        tracking_jitter_m: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thermal_prediction_matches_overlapping_cm_correlators() {
        // Draw complex noise at the native sample spacing. The two sums
        // share eight of ten samples at the steady-state radius of one.
        // Use the CM-only power discriminator with zero carrier drift.
        let mut rng = fastrand::Rng::with_seed(867);
        for db in [35.0, 45.0] {
            let amplitude = (0.02 * 10f64.powf(db / 10.0)).sqrt();
            let mut offset = 0.0;
            let mut energy = 0.0;
            for step in 0..20_100 {
                let noise: [num_complex::Complex64; 12] = std::array::from_fn(|_| {
                    let radius = (-(1.0 - rng.f64()).ln() / 10.0).sqrt();
                    num_complex::Complex64::from_polar(radius, std::f64::consts::TAU * rng.f64())
                });
                let correlate = |start, prompt| {
                    noise[start..start + 10]
                        .iter()
                        .sum::<num_complex::Complex64>()
                        + num_complex::Complex64::new(prompt, 0.0)
                };
                let early = correlate(0, amplitude * (0.9 + offset));
                let late = correlate(2, amplitude * (0.9 - offset));
                let delta =
                    9.0 * (late.norm_sqr() - early.norm_sqr()) / (late + early).norm_sqr().max(1.0);
                offset += CnavLoops::L2C.dll_gain * delta.clamp(-2.0, 2.0) / 10.0;
                if step >= 100 {
                    energy += offset * offset;
                }
            }
            let rms_m = (energy / 20_000.0_f64).sqrt() * 299_792_458.0 / 1_023_000.0;
            assert!(
                (rms_m / thermal_m(db, CnavLoops::L2C) - 1.0).abs() < 0.08,
                "{db}: {rms_m}"
            );
        }
    }

    #[test]
    fn weak_echo_cap_uses_one_native_sample_radius() {
        let limit = 0.5 * (299_792_458.0 / 10_230_000.0) / 2f64.sqrt();
        assert!((multipath_m(25.0, CnavLoops::L2C) - limit).abs() < 1e-12);
        assert_eq!(multipath_m(45.0, CnavLoops::L2C), 2.5);
        let wider = CnavLoops {
            tap_radius_samples: 2,
            ..CnavLoops::L2C
        };
        assert!((multipath_m(25., wider) - 2. * limit).abs() < 1e-12);
        let faster = CnavLoops {
            dll_gain: 0.18,
            ..wider
        };
        assert!(thermal_m(45., faster) > thermal_m(45., wider));
        assert!(thermal_m(45., wider) > thermal_m(45., CnavLoops::L2C));
    }

    #[test]
    fn mt30_leaves_slant_error_and_weak_signals_remain_bounded() {
        let sigma = |cn0, el, iono| super::sigma(CnavLoops::L2C, cn0, el, iono);
        let high = sigma(45.0, Some(1.4), true);
        let low = sigma(45.0, Some(5f64.to_radians()), true);
        let missing = sigma(45.0, Some(1.4), false);
        assert!(high.iono_m > 0.0 && low.iono_m > high.iono_m);
        assert_eq!(missing.iono_m, 2.0 * high.iono_m);
        assert!(high.total_m < low.total_m && high.total_m < missing.total_m);
        let mut previous = 50.0;
        for db in 25..=60 {
            let s = sigma(f64::from(db), Some(0.4), true);
            assert!((0.5..=previous).contains(&s.total_m));
            previous = s.total_m;
        }
    }
}

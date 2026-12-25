//! Independent quality limits for standalone L2C and L5 runs.
use std::ops::RangeInclusive;

/// A run can tighten the original gates. Signal-specific confirmation, health,
/// time, geometry and outlier checks continue to apply independently.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CnavQuality {
    /// Linear prompt power divided by input energy over a 20 ms tracking step.
    pub min_tracking_power: f64,
    /// Minimum C/N₀ for a pseudorange, independent of tracking and CNAV decoding.
    pub min_range_cn0_dbhz: f64,
    /// Distinct satellites remaining after the position solver's exclusions.
    pub min_fix_satellites: usize,
    /// Maximum absolute per-satellite range-rate residual for velocity only.
    pub max_velocity_residual_mps: f64,
}

impl Default for CnavQuality {
    fn default() -> Self {
        Self {
            min_tracking_power: 6.,
            min_range_cn0_dbhz: 25.,
            min_fix_satellites: 4,
            max_velocity_residual_mps: 10.,
        }
    }
}

impl CnavQuality {
    pub const TRACKING_POWER: RangeInclusive<f64> = 6.0..=100.0;
    pub const RANGE_CN0: RangeInclusive<f64> = 25.0..=60.0;
    pub const FIX_SATELLITES: RangeInclusive<usize> = 4..=32;
    pub const VELOCITY_RESIDUAL: RangeInclusive<f64> = 0.01..=10.0;

    pub fn validate(self) -> Result<(), &'static str> {
        if !Self::TRACKING_POWER.contains(&self.min_tracking_power) {
            return Err("Tracking power must be 6–100 ×.");
        }
        if !Self::RANGE_CN0.contains(&self.min_range_cn0_dbhz) {
            return Err("Range C/N₀ must be 25–60 dB-Hz.");
        }
        if !Self::FIX_SATELLITES.contains(&self.min_fix_satellites) {
            return Err("A fix requires 4–32 satellites.");
        }
        if !Self::VELOCITY_RESIDUAL.contains(&self.max_velocity_residual_mps) {
            return Err("Velocity residual must be 0.01–10 m/s.");
        }
        Ok(())
    }
}

#[test]
fn quality_limits_reject_invalid_values_before_reading_iq() {
    use crate::acquisition::{L2C_SEARCH, L5_SEARCH};
    use std::sync::atomic::AtomicBool;
    let defaults = CnavQuality::default();
    assert!(defaults.validate().is_ok());
    assert!(CnavQuality {
        min_tracking_power: 100.,
        min_range_cn0_dbhz: 60.,
        min_fix_satellites: 32,
        max_velocity_residual_mps: 0.01
    }
    .validate()
    .is_ok());
    for invalid in [
        CnavQuality {
            min_tracking_power: 5.99,
            ..defaults
        },
        CnavQuality {
            min_range_cn0_dbhz: f64::NAN,
            ..defaults
        },
        CnavQuality {
            min_fix_satellites: 3,
            ..defaults
        },
        CnavQuality {
            max_velocity_residual_mps: f64::INFINITY,
            ..defaults
        },
    ] {
        let cancel = AtomicBool::new(false);
        let l2c = crate::l2c::process_configured(
            std::path::Path::new(""),
            L2C_SEARCH.defaults,
            invalid,
            &cancel,
            |_| unreachable!(),
        );
        let l5 = crate::l5::process_configured(
            std::io::empty(),
            L5_SEARCH.defaults,
            invalid,
            crate::l5::HealthPolicy::Strict,
            &cancel,
            |_| unreachable!(),
        );
        assert_eq!(l2c.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(l5.unwrap_err().kind(), std::io::ErrorKind::InvalidInput);
    }
}

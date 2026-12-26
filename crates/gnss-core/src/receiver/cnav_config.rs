//! Options common to the standalone CNAV receivers. The coherent integration
//! and symbol clocks belong to the signal, independently of the PCPS dwell.
use super::CnavQuality;
use crate::acquisition::{CnavSearch, SearchProfile, L2C_SEARCH, L5_SEARCH};
use std::io;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CnavLoops {
    /// Steady-state fraction of the measured delay error applied every 20 ms.
    pub dll_gain: f64,
    /// CM/CL phase correction or Q5 split-prompt frequency correction.
    pub carrier_gain: f64,
    /// Distance from prompt to each of the two code discriminators.
    pub tap_radius_samples: usize,
    /// New sample weight in the linear C/N0 smoother. One disables smoothing.
    pub cn0_alpha: f64,
}

impl CnavLoops {
    pub const L2C: Self = Self {
        dll_gain: 0.09,
        carrier_gain: 0.52,
        tap_radius_samples: 1,
        cn0_alpha: 0.06,
    };
    pub const L5: Self = Self {
        dll_gain: 0.32,
        carrier_gain: 0.32,
        tap_radius_samples: 1,
        cn0_alpha: 1.,
    };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CnavConfig {
    pub search: CnavSearch,
    pub quality: CnavQuality,
    /// Zero processes all GPS satellites. A single satellite cannot give a fix.
    pub prn: u8,
    /// Zero consumes the full recording, otherwise stop at this file time.
    pub duration_ms: u32,
    pub doppler_step_hz: u32,
    /// Noncoherent sum of complete CM (20 ms) or Q5 (1 ms) periods.
    pub integration_ms: u32,
    /// Interval between searches for a previously tracked satellite.
    pub retry_ms: u32,
    pub loops: CnavLoops,
}

impl CnavConfig {
    pub fn l2c() -> Self {
        Self {
            search: L2C_SEARCH.defaults,
            quality: CnavQuality::default(),
            prn: 0,
            duration_ms: 0,
            doppler_step_hz: L2C_SEARCH.doppler_step_hz,
            integration_ms: 40,
            retry_ms: 320,
            loops: CnavLoops::L2C,
        }
    }

    pub fn l5() -> Self {
        Self {
            search: L5_SEARCH.defaults,
            quality: CnavQuality::default(),
            prn: 0,
            duration_ms: 0,
            doppler_step_hz: L5_SEARCH.doppler_step_hz,
            integration_ms: 12,
            retry_ms: 1_000,
            loops: CnavLoops::L5,
        }
    }

    pub fn validate_l2c(self) -> Result<(), &'static str> {
        if !matches!(self.doppler_step_hz, 5 | 10 | 25) {
            return Err("L2C Doppler step must be 5, 10 or 25 Hz.");
        }
        if !matches!(self.integration_ms, 20 | 40 | 60) {
            return Err("L2C integration must be 20, 40 or 60 ms.");
        }
        self.validate(L2C_SEARCH, 4)
    }

    pub fn validate_l5(self) -> Result<(), &'static str> {
        if !matches!(self.doppler_step_hz, 125 | 250 | 500) {
            return Err("L5 Doppler step must be 125, 250 or 500 Hz.");
        }
        // NH confirmation starts at 20 ms. Never reuse a PCPS sample for it.
        if !(4..=20).contains(&self.integration_ms) {
            return Err("L5 integration must be 4–20 ms.");
        }
        self.validate(L5_SEARCH, 2)
    }

    fn validate(self, profile: SearchProfile, max_radius: usize) -> Result<(), &'static str> {
        profile.validate_grid(self.search, self.doppler_step_hz)?;
        self.quality.validate()?;
        if self.prn > 32 {
            return Err("GPS PRN must be 0–32 (0 searches all satellites).");
        }
        if !(profile.rescan_step_ms..=SearchProfile::MAX_RESCAN_MS).contains(&self.retry_ms)
            || !self.retry_ms.is_multiple_of(profile.rescan_step_ms)
        {
            return Err(
                "Reacquisition must align with the receiver clock and be at most 60000 ms.",
            );
        }
        // At the CM limit, a DLL step is <= 0.875 samples. Keep the one-sample
        // ordering guard between adjacent blocks in l2cm::multi.
        if !(0.01..=0.35).contains(&self.loops.dll_gain) {
            return Err("Code gain must be 0.01–0.35.");
        }
        if !(0.1..=0.8).contains(&self.loops.carrier_gain) {
            return Err("Carrier gain must be 0.1–0.8.");
        }
        if !(1..=max_radius).contains(&self.loops.tap_radius_samples) {
            return Err("Use 1–4 samples for L2C or 1–2 samples for L5 tap spacing.");
        }
        if !(0.01..=1.).contains(&self.loops.cn0_alpha) {
            return Err("CNAV C/N0 alpha must be 0.01–1.");
        }
        Ok(())
    }

    pub(crate) fn invalid(message: &'static str) -> io::Error {
        io::Error::new(io::ErrorKind::InvalidInput, message)
    }

    pub fn sample_limit(self, fs: u64) -> u64 {
        if self.duration_ms == 0 {
            u64::MAX
        } else {
            (fs / 1000).saturating_mul(self.duration_ms.into())
        }
    }

    pub(crate) fn selects(self, prn: u8) -> bool {
        self.prn == 0 || self.prn == prn
    }
}

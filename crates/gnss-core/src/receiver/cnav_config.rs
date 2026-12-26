//! Options common to the standalone CNAV receivers. The coherent integration
//! and symbol clocks belong to the signal, independently of the PCPS dwell.
use super::CnavQuality;
use crate::acquisition::{CnavSearch, SearchProfile, L2C_SEARCH, L5_SEARCH};
use std::io;

/// Independent correlation magnitudes on the native sample grid. No
/// interpolated taps. CM has 20 samples per CM chip, Q5 has three.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CnavProfile {
    #[default]
    Off,
    Standard,
    Wide,
    Fine,
    WideFine,
}

impl CnavProfile {
    pub fn grid(self, fifth: bool) -> Option<(usize, usize)> {
        use CnavProfile::*;
        match (self, fifth) {
            (Standard, false) => Some((20, 2)),
            (Wide, false) => Some((30, 2)),
            (Fine, false) => Some((20, 1)),
            (WideFine, false) => Some((30, 1)),
            (Standard, true) => Some((3, 1)),
            (Wide, true) => Some((6, 1)),
            _ => None,
        }
    }

    pub(crate) fn measure(self, fifth: bool, mut magnitude: impl FnMut(isize) -> f64) -> Vec<f64> {
        let Some((radius, step)) = self.grid(fifth) else {
            return Vec::new();
        };
        let mut taps: Vec<_> = (0..=2 * radius)
            .step_by(step)
            .map(|i| magnitude(i as isize - radius as isize))
            .collect();
        let peak = taps.iter().copied().fold(0., f64::max);
        if !peak.is_finite() || peak <= 0. {
            return Vec::new();
        }
        taps.iter_mut().for_each(|v| *v /= peak);
        taps
    }
}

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
    /// Publication clock in file time. Tracking still advances every 20 ms.
    pub output_ms: u32,
    /// Round-robin limit on nominated PRNs. Interference references are separate.
    pub prns_per_scan: usize,
    pub parallel_acquisition: bool,
    pub parallel_tracking: bool,
    pub raim: bool,
    pub hatch: bool,
    pub kalman: bool,
    pub profile: CnavProfile,
    pub average_doppler: bool,
    pub carrier_aiding: bool,
    /// Mean linear power over this many complete tracking steps, before the IIR.
    pub cn0_window: usize,
    /// CM half-window squared coherence, or Q5 coherent amplitude fraction.
    pub min_coherence: f64,
    pub min_tracking_cn0: f64,
    /// CM symbols required for admission or Q5 NH20 periods for confirmation.
    pub confirmation: usize,
    /// Consecutive low-power or incoherent periods before loss.
    pub loss_periods: u8,
}

impl CnavConfig {
    pub const DEFAULT_OUTPUT_MS: u32 = 200;
    pub const MAX_OUTPUT_MS: u32 = 3_000;

    pub fn valid_output(ms: u32) -> bool {
        (20..=Self::MAX_OUTPUT_MS).contains(&ms) && ms.is_multiple_of(20)
    }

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
            output_ms: Self::DEFAULT_OUTPUT_MS,
            prns_per_scan: 32,
            parallel_acquisition: true,
            parallel_tracking: true,
            raim: true,
            hatch: false,
            kalman: false,
            profile: CnavProfile::Off,
            average_doppler: false,
            carrier_aiding: true,
            cn0_window: 1,
            min_coherence: 0.60,
            min_tracking_cn0: 0.,
            confirmation: 3,
            loss_periods: 1,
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
            min_coherence: 0.3,
            confirmation: 5,
            loss_periods: 3,
            ..Self::l2c()
        }
    }

    pub fn validate_l2c(self) -> Result<(), &'static str> {
        if !(3..=7).contains(&self.confirmation) || self.loss_periods != 1 {
            return Err(
                "L2C requires 3–7 confirmation periods and immediate loss on a bad symbol.",
            );
        }
        if !(0.6..=1.).contains(&self.min_coherence) {
            return Err("CM squared coherence must be 0.6–1.");
        }
        if !matches!(self.doppler_step_hz, 5 | 10 | 25) {
            return Err("L2C Doppler step must be 5, 10 or 25 Hz.");
        }
        if !matches!(self.integration_ms, 20 | 40 | 60) {
            return Err("L2C integration must be 20, 40 or 60 ms.");
        }
        self.validate(L2C_SEARCH, 4)
    }

    pub fn validate_l5(self) -> Result<(), &'static str> {
        if matches!(self.profile, CnavProfile::Fine | CnavProfile::WideFine) {
            return Err("Q5 correlation taps are one third of a chip apart.");
        }
        if self.confirmation != 5 || !(1..=3).contains(&self.loss_periods) {
            return Err("L5 requires five NH20 periods and a loss threshold of 1–3 periods.");
        }
        if !(0.3..=1.).contains(&self.min_coherence) {
            return Err("Q5 coherence must be 0.3–1.");
        }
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
        if !Self::valid_output(self.output_ms) {
            return Err("CNAV output must be 20–3000 ms in steps of 20 ms.");
        }
        if !(1..=32).contains(&self.prns_per_scan) {
            return Err("Use 1–32 PRNs per scan.");
        }
        if !(1..=100).contains(&self.cn0_window) || !(0.0..=60.).contains(&self.min_tracking_cn0) {
            return Err("Use 1–100 C/N₀ samples and a tracking minimum of 0–60 dB-Hz.");
        }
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

    pub(crate) fn nominate(self, pending: &mut Vec<u8>, cursor: &mut u8) {
        if pending.len() > self.prns_per_scan {
            let start = pending.partition_point(|p| *p <= *cursor);
            pending.rotate_left(start);
            pending.truncate(self.prns_per_scan);
            *cursor = *pending.last().unwrap();
            pending.sort_unstable();
        }
    }
}

#[derive(Default)]
pub(crate) struct PowerWindow {
    samples: std::collections::VecDeque<f64>,
}

impl PowerWindow {
    pub(crate) fn mean(&mut self, estimate: f64, width: usize) -> f64 {
        if width == 1 {
            return estimate;
        }
        if self.samples.len() == width {
            self.samples.pop_front();
        }
        self.samples.push_back(estimate);
        self.samples.iter().sum::<f64>() / self.samples.len() as f64
    }
}

#[test]
fn budget_rotates_pending_prns_and_never_reorders_results() {
    let mut cfg = CnavConfig::l5();
    cfg.prns_per_scan = 3;
    let mut cursor = 0;
    for expected in [[1, 2, 5], [6, 8, 9], [1, 2, 32], [5, 6, 8]] {
        let mut pending = vec![1, 2, 5, 6, 8, 9, 32];
        cfg.nominate(&mut pending, &mut cursor);
        assert_eq!(pending, expected);
    }
    let mut window = PowerWindow::default();
    assert_eq!(
        [1., 3., 7., 10.].map(|x| window.mean(x, 2)),
        [1., 2., 5., 8.5]
    );
}

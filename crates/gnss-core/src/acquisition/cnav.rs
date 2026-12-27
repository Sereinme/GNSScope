//! Configurable coarse acquisition for the standalone CM/CL and I5/Q5 receivers.
//! Refinement and tracking may follow a carrier outside the initial search grid.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CnavSearch {
    /// Positive half-width of the symmetric PCPS grid, including both endpoints.
    pub doppler_max_hz: u32,
    /// Minimum linear peak-to-mean power ratio before confirmation.
    pub min_peak_ratio: f64,
    /// Repeat a blind scan for satellites that have not yet locked.
    pub rescan_ms: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct SearchProfile {
    pub defaults: CnavSearch,
    pub doppler_step_hz: u32,
    pub rescan_step_ms: u32,
}

pub const L2C_SEARCH: SearchProfile = SearchProfile {
    defaults: CnavSearch {
        doppler_max_hz: 5_000,
        min_peak_ratio: 15.,
        rescan_ms: 11_520,
    },
    doppler_step_hz: 25,
    rescan_step_ms: 160,
};

pub const L5_SEARCH: SearchProfile = SearchProfile {
    defaults: CnavSearch {
        doppler_max_hz: 5_000,
        min_peak_ratio: 3.4,
        rescan_ms: 5_000,
    },
    doppler_step_hz: 500,
    rescan_step_ms: 1_000,
};

impl SearchProfile {
    pub const MAX_HZ: u32 = 10_000;
    pub const MAX_RATIO: f64 = 100.;
    pub const MAX_RESCAN_MS: u32 = 60_000;

    /// Validate before reading IQ. Reject off-grid values instead of rounding them.
    pub fn validate(self, search: CnavSearch) -> Result<(), &'static str> {
        self.validate_grid(search, self.doppler_step_hz)
    }

    pub(crate) fn validate_grid(self, search: CnavSearch, step: u32) -> Result<(), &'static str> {
        if step == 0
            || !(step..=Self::MAX_HZ).contains(&search.doppler_max_hz)
            || !search.doppler_max_hz.is_multiple_of(step)
        {
            return Err("Select a Doppler range on the acquisition grid.");
        }
        if !(self.defaults.min_peak_ratio..=Self::MAX_RATIO).contains(&search.min_peak_ratio) {
            return Err("Peak / mean is outside the supported range.");
        }
        if !(self.rescan_step_ms..=Self::MAX_RESCAN_MS).contains(&search.rescan_ms)
            || !search.rescan_ms.is_multiple_of(self.rescan_step_ms)
        {
            return Err("Select a rescan interval aligned to the receiver clock.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_receivers_require_aligned_bounded_searches() {
        for p in [L2C_SEARCH, L5_SEARCH] {
            let default = p.defaults;
            assert!(p.validate(default).is_ok());
            for doppler_max_hz in [0, 501, 10_001, u32::MAX] {
                assert!(p
                    .validate(CnavSearch {
                        doppler_max_hz,
                        ..default
                    })
                    .is_err());
            }
            for min_peak_ratio in [
                f64::NAN,
                f64::INFINITY,
                default.min_peak_ratio.next_down(),
                101.,
            ] {
                assert!(p
                    .validate(CnavSearch {
                        min_peak_ratio,
                        ..default
                    })
                    .is_err());
            }
            for rescan_ms in [0, 1, default.rescan_ms + 1, 60_001, u32::MAX] {
                assert!(p
                    .validate(CnavSearch {
                        rescan_ms,
                        ..default
                    })
                    .is_err());
            }
            assert!(p
                .validate(CnavSearch {
                    doppler_max_hz: 10_000,
                    min_peak_ratio: 100.,
                    rescan_ms: 60_000
                })
                .is_ok());
        }
    }
}

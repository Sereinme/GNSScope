//! The receiver integrates on a fixed 1 ms grid. A satellite's C/A epochs
//! drift through that grid. LNAV bits contain 20 code periods, even when a
//! bit straddles 19 or 21 receiver integrations.
use crate::pvt::TowSample;
use gnss_data::gps_l1ca::CODE_LENGTH;

#[derive(Default)]
pub(super) struct LnavClock {
    // Number of whole codes since the start of this bit, plus the fractional
    // code observed at the end of the most recent integration.
    codes: u32,
    fraction: Option<f64>,
    partial: bool,
    sum: f64,
    coast_failed: bool,
    pub tags: Option<[TowSample; 2]>,
}

impl LnavClock {
    pub fn synchronize(&mut self, elapsed_prompts: Option<usize>) {
        *self = Self {
            codes: elapsed_prompts.unwrap_or_default() as u32,
            // The public manual override declares the next integration to
            // be the first full millisecond, independent of the sign detector.
            fraction: elapsed_prompts.map(|_| 0.0),
            partial: elapsed_prompts.is_some_and(|n| n != 0),
            // Finding a transition alone cannot restore a failed TOW check.
            coast_failed: self.coast_failed,
            ..Self::default()
        };
    }

    /// A sign change locates the nearest code boundary to the *start* of
    /// the first prompt with the new sign. Count from that edge, not the
    /// later confirmation. Unwrap subsequent NCO measurements by continuity.
    pub fn push(&mut self, prompt: f64, chips: f64) -> Option<f64> {
        let phase = chips / CODE_LENGTH as f64;
        let previous = self.fraction.replace(phase).unwrap_or(phase);
        let advance = (1.0 + previous - phase).round() as u32;
        self.codes += advance;
        if self.codes < 20 {
            self.sum += prompt;
            return None;
        }
        self.codes -= 20;
        // A prompt crossing an edge belongs to the bit covering its midpoint.
        let next = if self.offset_ms() > 0.5 { prompt } else { 0.0 };
        let symbol = self.sum + (prompt - next);
        self.sum = next;
        (!std::mem::take(&mut self.partial)).then_some(symbol)
    }

    pub fn offset_ms(&self) -> f64 {
        f64::from(self.codes) + self.fraction.unwrap_or_default()
    }

    /// Reacquisition can use a recent decoded edge while waiting for the new
    /// HOW. One subframe at 10 kHz carrier Doppler drifts by under 0.04 ms.
    /// Require agreement within 0.1 ms and never bridge a longer gap.
    pub fn coast(&mut self, edge: TowSample, sample: u64, chips: f64, samples_per_ms: usize) {
        if self.coast_failed {
            return;
        }
        let phase = chips / CODE_LENGTH as f64;
        let elapsed = (sample as f64 - edge.rx_sample) / samples_per_ms as f64;
        let codes = (elapsed - phase).round();
        let agreement = (elapsed - codes - phase).abs() <= 0.1;
        if !(0.0..=6000.0).contains(&elapsed) || !agreement {
            self.tags = None;
            self.coast_failed = true;
            return;
        }
        self.record(sample, edge.tow_sow + (codes + phase) * 0.001);
    }

    /// Attach the current code phase exactly once. Retain only the two
    /// latest measurements for interpolation. The separate nav history
    /// records the physical bit edges and their decoded TOW.
    pub fn measure(&mut self, sample: u64, tow_ms: u64, latency_ms: usize) {
        self.record(
            sample,
            (tow_ms as f64 + self.offset_ms() + latency_ms as f64) * 0.001,
        );
    }

    fn record(&mut self, sample: u64, tow_sow: f64) {
        let tag = TowSample {
            rx_sample: sample as f64,
            tow_sow: tow_sow.rem_euclid(604_800.0),
        };
        self.tags = Some([self.tags.map_or(tag, |pair| pair[1]), tag]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_discards_the_partial_bit_and_counts_from_the_edge() {
        for elapsed in 0..20 {
            for (phase, extra) in [(0.12, 0), (0.87, 1)] {
                let mut clock = LnavClock::default();
                clock.synchronize(Some(elapsed));
                let first = if elapsed == 0 { 20 } else { 40 } + extra;
                for ms in (elapsed + 1)..=first {
                    let symbol = clock.push(1.0, phase * 1023.0);
                    if ms == first {
                        assert_eq!(symbol, Some(20.0));
                        assert!((clock.offset_ms() - phase).abs() < 1e-9);
                    } else {
                        assert_eq!(symbol, None);
                    }
                }
            }
        }
    }

    #[test]
    fn unwrapped_codes_keep_the_bit_edge_continuous_in_both_directions() {
        for (start, end, count) in [(0.999, 0.001, 19), (0.001, 0.999, 21)] {
            let mut clock = LnavClock::default();
            clock.synchronize(None);
            for ms in 1..=count {
                let phase = if ms < 10 { start } else { end };
                let symbol = clock.push(1.0, phase * 1023.0);
                assert_eq!(symbol.is_some(), ms == count);
            }
            assert!((clock.offset_ms() - end).abs() < 1e-9);
        }
    }

    #[test]
    fn reacquisition_checks_age_phase_and_week_wrap_before_reusing_time() {
        let mut clock = LnavClock::default();
        let edge = TowSample {
            rx_sample: 750.0,
            tow_sow: 604799.98,
        };
        clock.coast(edge, 21_000, 0.25 * 1023.0, 1_000);
        assert!((clock.tags.unwrap()[1].tow_sow - 0.00025).abs() < 1e-9);
        for (sample, phase) in [(0, 0.25), (22_000, 0.6), (6_001_000, 0.25)] {
            let mut clock = LnavClock::default();
            clock.coast(edge, 21_000, 0.25 * 1023.0, 1_000);
            clock.coast(edge, sample, phase * 1023.0, 1_000);
            assert!(clock.tags.is_none());
            clock.synchronize(Some(0));
            clock.coast(edge, 23_000, 0.25 * 1023.0, 1_000);
            assert!(clock.tags.is_none());
            clock.measure(24_000, 600_000, 0);
            assert_eq!(clock.tags.unwrap()[1].tow_sow, 600.0);
        }
        clock.synchronize(None);
        clock.push(1.0, 0.0);
        clock.measure(23_000, 604_799_980, 19);
        assert_eq!(clock.tags.unwrap()[1].tow_sow, 0.0);
    }
}

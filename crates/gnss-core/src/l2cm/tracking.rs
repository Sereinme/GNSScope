use super::{Epoch, State, CHIP, PERIOD, SAMPLE_RATE, SPEC};
use num_complex::Complex64 as C;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const RADIUS: usize = 3;

pub(super) struct Tracker {
    prediction: f64,
    earliest: u64,
    hz: f64,
    phase: f64,
    initialized: bool,
    good: u8,
    bad: u8,
    pub announced: bool,
    prefix: Vec<C>,
}

impl Tracker {
    pub fn new(sample: u64, hz: f64, earliest: u64) -> Self {
        Self {
            prediction: sample as f64,
            earliest,
            hz,
            phase: 0.,
            initialized: false,
            good: 0,
            bad: 0,
            announced: false,
            prefix: Vec::with_capacity(PERIOD + 2 * RADIUS + 1),
        }
    }

    pub fn window(&self, total: u64) -> (u64, u64) {
        let center = self.prediction.round() as u64;
        let first = center.saturating_sub(RADIUS as u64).max(self.earliest);
        let end = center + PERIOD as u64;
        // A final complete period may have fewer late taps. Never pad a short symbol.
        (
            first,
            if end > total {
                end
            } else {
                (end + RADIUS as u64).min(total)
            },
        )
    }

    pub fn advance(&mut self, iq: &[u8], start: u64, code: &[i8]) -> Epoch {
        let center = self.prediction.round() as u64;
        let step = TAU * self.hz / SAMPLE_RATE as f64;
        let mut oscillator = C::from_polar(1., -self.phase + step * (center - start) as f64);
        let rotation = C::from_polar(1., -step);
        // Integrate once. Each tap then needs just two prefix values per CM slot.
        self.prefix.clear();
        let mut sum = C::default();
        self.prefix.push(sum);
        let mut energy = 0.;
        for x in iq.as_chunks::<2>().0 {
            let value = C::new(x[0] as i8 as f64, x[1] as i8 as f64);
            energy += value.norm_sqr();
            sum += value * oscillator;
            oscillator *= rotation;
            self.prefix.push(sum);
        }
        let mut peak = 0.;
        let mut sample = center;
        let mut parts = [C::default(); 2];
        for offset in 0..=iq.len() / 2 - PERIOD {
            let mut taps = [C::default(); 2];
            for i in (0..PERIOD).step_by(CHIP) {
                let a = offset + i;
                taps[i / (PERIOD / 2)] +=
                    (self.prefix[a + CHIP / 2] - self.prefix[a]) * code[i] as f64;
            }
            let power = (taps[0] + taps[1]).norm_sqr();
            if power > peak {
                peak = power;
                parts = taps;
                sample = start + offset as u64;
            }
        }
        let prompt = parts[0] + parts[1];
        let ratio = if energy > 0. {
            peak * iq.len() as f64 / (PERIOD as f64 * energy)
        } else {
            0.
        };
        // Normalize by RMS rather than mean amplitude: one empty half must
        // not look perfectly coherent when a recording drops out mid-symbol.
        let bound = (2. * (parts[0].norm_sqr() + parts[1].norm_sqr())).sqrt();
        let coherence = (prompt.norm() / bound.max(f64::EPSILON)).min(1.);
        // Within one CM symbol no data wipeoff is needed. The two half prompts
        // are 10 ms apart. Between symbols remove the unknown BPSK polarity.
        let residual = (parts[1] * parts[0].conj()).arg() / (TAU * 0.0005 * SPEC.period_ms as f64);
        let innovation = (prompt.arg() + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2;
        let phase_error_rad = if self.initialized && peak > 0. {
            innovation
        } else {
            0.
        };
        let valid = ratio >= 12.
            && coherence >= 0.80
            && residual.abs() <= 20.
            && (!self.announced || phase_error_rad.abs() < 1.2);
        let mut correction = 0.;
        let mut phase_adjust = 0.;
        let state = if valid {
            self.bad = 0;
            self.good = self.good.saturating_add(1);
            let gain = if self.initialized { 0.2 } else { 1.0 };
            // Refer the integrated phase to the center NCO's time origin.
            phase_adjust = (innovation
                - residual * TAU * PERIOD as f64 / (2. * SAMPLE_RATE as f64))
                * if self.initialized { 0.55 } else { 1.0 };
            self.hz += gain * residual;
            self.initialized = true;
            correction = 0.35 * (sample as f64 - self.prediction);
            if self.good >= 3 || self.announced {
                State::Locked
            } else {
                State::PullIn
            }
        } else {
            self.good = 0;
            self.bad += 1;
            if self.bad < 2 {
                State::Weak
            } else if self.announced {
                State::Lost
            } else {
                State::Searching
            }
        };
        // Keep sub-sample code remainder; advance carrier by the actual integer
        // difference between origins, independent of the file read boundaries.
        self.prediction += PERIOD as f64 * (1. - self.hz / SPEC.carrier_hz as f64) + correction;
        let elapsed = self.prediction.round() - center as f64;
        self.phase = (self.phase + phase_adjust + TAU * self.hz * elapsed / SAMPLE_RATE as f64)
            .rem_euclid(TAU);
        Epoch {
            sample,
            delay_samples: (sample % PERIOD as u64) as u32,
            doppler_hz: self.hz,
            ratio,
            coherence,
            phase_error_rad,
            state,
        }
    }
}

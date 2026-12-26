use super::{Config, SignalFamily, State, Tracking, Update};
use num_complex::Complex64 as Z;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const CONFIRM: u8 = 4;

pub(super) struct Channel {
    seed: Update,
    next: f64,
    phase: f64,
    hz: f64,
    good: u8,
    weak: u8,
    secondary: super::secondary::Sync,
    wiped: Vec<Z>,
}

/// Integrate one arm, with a circular code offset but a fixed input window.
/// Only a full prompt period can advance the channel or release a symbol.
fn arm(wiped: &[Z], local: &[i8], offset: i32) -> [Z; 2] {
    let start = (-offset).rem_euclid(local.len() as i32) as usize;
    let signs = local[start..].iter().chain(&local[..start]);
    let mut halves = [Z::default(); 2];
    for (i, (x, &c)) in wiped.iter().zip(signs).enumerate() {
        halves[usize::from(i >= wiped.len() / 2)] += *x * c as f64;
    }
    halves
}

impl Channel {
    pub fn new(seed: Update, n: usize) -> Self {
        // Confirmation is disjoint from both PCPS integrations at any lag.
        Self {
            seed,
            next: seed.sample + 3. * n as f64,
            phase: 0.,
            hz: seed.doppler_hz,
            good: 0,
            weak: 0,
            secondary: Default::default(),
            wiped: vec![Z::default(); n],
        }
    }

    pub fn start(&self) -> u64 {
        self.next.round() as u64
    }

    pub fn step(&mut self, iq: &[[u8; 2]], local: &[i8], cfg: Config, end: u64) -> Update {
        let spec = cfg.key.signal().spec();
        let fs = f64::from(cfg.sample_rate_hz);
        let n = local.len();
        let start = self.start() as f64;
        let t = n as f64 / fs;
        let chip = fs / f64::from(spec.code_rate_hz);
        let boc = spec.family == SignalFamily::L1C;
        let tap = cfg.tap_samples() as i32;
        let freq = (cfg.if_hz + self.hz) / fs;
        let mut osc = Z::from_polar(1., -TAU * (self.phase.fract() + freq * (start - self.next)));
        let rot = Z::from_polar(1., -TAU * freq);
        let mut energy = [0.; 2];
        for (j, (z, &[i, q])) in self.wiped.iter_mut().zip(iq).enumerate() {
            let raw = Z::new(i as i8 as f64, q as i8 as f64);
            *z = raw * osc;
            osc *= rot;
            energy[usize::from(j >= n / 2)] += raw.norm_sqr();
        }
        let noise = (energy[0] + energy[1]).max(1.);
        let corr = |offset| arm(&self.wiped, local, offset);
        let power = |[a, b]: [Z; 2]| (a + b).norm_sqr() / noise;
        let mut shift = 0;
        let mut prompt = corr(0);
        let mut same_peak = true;
        if boc {
            // BOC(1,1) has opposite-polarity secondary maxima half a chip away.
            // A winning neighbour must also pass the aligned split-prompt test.
            let half = (chip / 2.).round() as i32;
            let threshold = (power(prompt) * 1.8).max(16.);
            let mut halves = [0; 2];
            let mut limits = std::array::from_fn::<_, 2, _>(|j| {
                (prompt[j].norm_sqr() * 1.8).max(16. * energy[j])
            });
            for side in [-half, half] {
                let other = corr(side);
                for j in 0..2 {
                    if other[j].norm_sqr() > limits[j] {
                        limits[j] = other[j].norm_sqr();
                        halves[j] = side;
                    }
                }
                if power(other) > threshold && power(other) > power(prompt) {
                    shift = side;
                    prompt = other;
                }
            }
            // A discontinuity inside this window may give a strong prompt
            // with the wrong sign. Do not use it to update either loop.
            same_peak = halves == [shift; 2];
        }
        let [a, b] = prompt;
        let z = a + b;
        let snr = power(prompt);
        let error = (z.arg() + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2;
        let split = (b * a.conj()).arg() / (PI * t);
        let missing = energy.contains(&0.);
        let valid = !missing
            && same_peak
            && snr >= 6.
            && z.norm_sqr() > 1.1 * (a.norm_sqr() + b.norm_sqr())
            && split.abs() < 0.48 / t;
        let early = power(corr(shift - tap)).sqrt();
        let late = power(corr(shift + tap)).sqrt();
        let slope = if boc { chip / 3. } else { chip };
        let delay =
            ((slope - f64::from(tap)) * (late - early) / (late + early).max(1.)).clamp(-1., 1.);
        let code_error = start - self.next + delay;
        let initial = self.good == 0;
        let state = if valid {
            self.good = (self.good + 1).min(CONFIRM);
            self.weak = 0;
            if self.good == CONFIRM {
                State::Locked
            } else {
                State::Confirming
            }
        } else if self.good < CONFIRM {
            State::Rejected
        } else {
            self.weak += 1;
            if missing || self.weak >= 3 {
                State::Lost
            } else {
                State::Weak
            }
        };
        let mut origin = self.next;
        let mut phase_adjust = 0.;
        if valid {
            origin += f64::from(shift) + code_error * if initial { 0.8 } else { 0.18 };
            let gain = if initial { 0.85 } else { 0.08 };
            let delta = gain * split
                + if initial {
                    0.
                } else {
                    0.075 * error / (TAU * t)
                };
            self.hz += delta;
            // Phase was measured at the centre of the coherent interval.
            phase_adjust = error / TAU * if initial { 1. } else { 0.6 } - 0.5 * t * delta;
        }
        let cycles = self.phase + (origin - self.next) * freq;
        let advance = n as f64 * (1. - self.hz / spec.carrier_hz as f64);
        self.next = origin + advance;
        self.phase = cycles + phase_adjust + (cfg.if_hz + self.hz) * advance / fs;
        let soft = z.re.signum() * snr.sqrt();
        let (secondary_index, pilot_polarity) = if state == State::Locked {
            self.secondary.push(cfg.key, soft.signum() as i8)
        } else if state == State::Weak && spec.family == SignalFamily::B1I {
            // A weak but complete primary period is an erasure. It advances
            // NH20 time without voting for a sign or steering either loop.
            self.secondary.push(cfg.key, 0)
        } else {
            self.secondary = Default::default();
            (None, None)
        };
        Update {
            sample: origin,
            decision_sample_exclusive: end,
            state,
            doppler_hz: self.hz,
            tracking: Some(Tracking {
                power: snr,
                soft,
                carrier_cycles: cycles,
                phase_error_rad: error,
                code_error_samples: code_error,
                peak_shift_samples: if valid { shift } else { 0 },
                secondary_index,
                pilot_polarity,
            }),
            ..self.seed
        }
    }
}

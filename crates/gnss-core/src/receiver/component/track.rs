use super::{Config, SignalFamily, State, Tracking, Update};
use num_complex::Complex64 as Z;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const POWER_WINDOW: usize = 12;

pub(super) struct Channel {
    seed: Update,
    next: f64,
    phase: f64,
    hz: f64,
    good: u8,
    weak: u8,
    power: f64,
    periods: u64,
    recent_power: [f64; POWER_WINDOW],
    secondary: super::secondary::Sync,
    wiped: Vec<Z>,
    waveform: Option<Vec<i8>>,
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
    pub fn new(seed: Update, search_samples: usize) -> Self {
        // Confirmation starts after all PCPS integrations, at any lag.
        Self {
            seed,
            next: seed.sample + search_samples as f64,
            phase: 0.,
            hz: seed.doppler_hz,
            good: 0,
            weak: 0,
            power: 0.,
            periods: 0,
            recent_power: [0.; POWER_WINDOW],
            secondary: Default::default(),
            wiped: vec![],
            waveform: None,
        }
    }

    pub fn start(&self) -> u64 {
        self.next.round() as u64
    }

    /// Evaluate the original B1I / BOC / TMBOC replica at each requested
    /// fractional code delay. No interpolation of previously measured taps.
    fn profile(&mut self, cfg: Config, shift: i32, end: u64) -> Option<super::Profile> {
        cfg.profile.grid(false)?;
        let n = self.wiped.len() as i64;
        let epoch = cfg.samples(cfg.output_ms);
        if end.div_ceil(epoch) == (self.start() + n as u64).div_ceil(epoch) {
            return None;
        }
        let code = self
            .waveform
            .get_or_insert_with(|| super::Replica::new(cfg.key).unwrap().waveform);
        let length = code.len() as i64;
        let units = length / i64::from(cfg.key.signal().spec().code_length);
        let taps = cfg.profile.measure(false, |delay| {
            let offset = i64::from(shift) * length * 20 + delay as i64 * units * n;
            let mut sum = Z::default();
            for (i, z) in self.wiped.iter().enumerate() {
                let k = (i as i64 * length * 20 - offset)
                    .div_euclid(n * 20)
                    .rem_euclid(length);
                sum += *z * f64::from(code[k as usize]);
            }
            sum.norm()
        });
        let mut profile = super::Profile {
            values: [0.; 61],
            count: taps.len(),
        };
        for (v, tap) in profile.values.iter_mut().zip(taps) {
            *v = tap as f32;
        }
        (profile.count > 0).then_some(profile)
    }

    pub fn step(
        &mut self,
        iq: &[[i16; 2]],
        local: &[i8],
        cfg: Config,
        end: u64,
        pilot: Option<&Update>,
    ) -> Update {
        let spec = cfg.key.signal().spec();
        let loops = cfg.tracking;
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
        self.wiped.resize(n, Z::default());
        for (j, (z, &[i, q])) in self.wiped.iter_mut().zip(iq).enumerate() {
            let raw = Z::new(f64::from(i), f64::from(q));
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
        // A data-only outage can leave a large cross-correlation if an
        // exceptionally strong same-SV pilot is still present. Reject a
        // prompt more than 20 dB below that pilot, including on confirmation.
        let detectable = pilot
            .and_then(|p| p.tracking)
            .is_none_or(|p| snr * 100. >= p.power);
        self.periods += 1;
        loops.update_power(&mut self.power, snr, self.periods);
        let cn0 = 10. * ((self.power - 1.).max(0.001) / t).log10();
        let strong = !missing
            && detectable
            && same_peak
            && snr >= loops.min_power
            && (loops.min_cn0 == 0. || cn0 >= loops.min_cn0)
            // The initial sign-independent phase estimate seeds the loop.
            && (self.good == 0 || error.cos() >= loops.min_lock)
            && z.norm_sqr() > 1.1 * (a.norm_sqr() + b.norm_sqr())
            && split.abs() < 0.48 / t;
        self.recent_power.rotate_left(1);
        self.recent_power[POWER_WINDOW - 1] = if detectable && same_peak { snr } else { 0. };
        // A weak data symbol can still carry a reliable sign once L1CD has
        // independently locked. Require matching code and carrier, recent
        // data power and a measured in-phase prompt in this window. Never
        // steer either data loop with the weak discriminator.
        let aiding = pilot.filter(|p| {
            let period = n as f64 * (1. - p.doppler_hz / spec.carrier_hz as f64);
            let delta = self.next - p.sample;
            self.good == loops.confirmation
                && (self.hz - p.doppler_hz).abs() < 0.15 / t
                && (delta - (delta / period).round() * period).abs() < 0.2 * chip
        });
        let aided = !strong
            && aiding.is_some()
            && detectable
            && !missing
            && same_peak
            && shift == 0
            && self.recent_power.iter().sum::<f64>() >= loops.min_power * POWER_WINDOW as f64
            && z.re * z.re >= noise;
        let early = power(corr(shift - tap)).sqrt();
        let late = power(corr(shift + tap)).sqrt();
        let slope = if boc { chip / 3. } else { chip };
        let delay =
            ((slope - f64::from(tap)) * (late - early) / (late + early).max(1.)).clamp(-1., 1.);
        let code_error = start - self.next + delay;
        let initial = self.good == 0;
        let state = if strong {
            self.good = (self.good + 1).min(loops.confirmation);
            self.weak = 0;
            if self.good == loops.confirmation {
                State::Locked
            } else {
                State::Confirming
            }
        } else if self.good < loops.confirmation {
            State::Rejected
        } else if aided {
            self.weak = 0;
            State::Weak
        } else {
            self.weak += 1;
            if missing || self.weak >= loops.loss_periods {
                State::Lost
            } else {
                State::Weak
            }
        };
        let mut origin = self.next;
        let mut phase_adjust = 0.;
        if strong {
            origin += f64::from(shift) + code_error * if initial { 0.8 } else { loops.code_gain };
            // The half-window frequency discriminator is noisy at low power.
            // Hold a narrower Costas loop with the stronger pilot as frequency
            // reference. The phase error and sign still come entirely from D.
            let (delta, gain) = if initial {
                (0.85 * split, 1.)
            } else if let Some(p) = aiding.filter(|p| {
                snr < 4. * loops.min_power && p.tracking.is_some_and(|t| t.power >= 2. * snr)
            }) {
                (
                    0.25 * (p.doppler_hz - self.hz) + 0.025 * error / (TAU * t),
                    0.5 * loops.carrier_gain,
                )
            } else {
                (0.08 * split + 0.075 * error / (TAU * t), loops.carrier_gain)
            };
            self.hz += delta;
            // Phase was measured at the centre of the coherent interval.
            phase_adjust = error / TAU * gain - 0.5 * t * delta;
        } else if let Some(p) = aiding.filter(|_| aided) {
            self.hz = p.doppler_hz;
        }
        let cycles = self.phase + (origin - self.next) * freq;
        let advance = if loops.carrier_aiding {
            n as f64 * (1. - self.hz / spec.carrier_hz as f64)
        } else {
            n as f64
        };
        self.next = origin + advance;
        self.phase = cycles + phase_adjust + (cfg.if_hz + self.hz) * advance / fs;
        let soft = if aided {
            z.re / noise.sqrt()
        } else {
            z.re.signum() * snr.sqrt()
        };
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
                pilot_aided_symbol: aided,
                carrier_cycles: cycles,
                phase_error_rad: error,
                code_error_samples: code_error,
                peak_shift_samples: if strong { shift } else { 0 },
                secondary_index,
                pilot_polarity,
                profile: if state == State::Locked {
                    self.profile(cfg, shift, end)
                } else {
                    None
                },
            }),
            ..self.seed
        }
    }
}

#[test]
fn weak_data_sign_requires_measured_power_and_an_aligned_pilot() {
    use crate::signal::{Replica, SignalId, SignalKey};
    let data = SignalKey::new(SignalId::GpsL1Cd, 18).unwrap();
    let cfg = Config::new(data, 4_092_000);
    let local: Vec<_> = Replica::new(data)
        .unwrap()
        .waveform
        .into_iter()
        .flat_map(|c| [c, c])
        .collect();
    let n = local.len();
    // Balanced quadrature interference contributes energy but no prompt.
    let window = |amplitude: i8| {
        local
            .iter()
            .enumerate()
            .map(|(i, &c)| {
                [
                    i16::from(amplitude * c),
                    i16::from(if i % 2 == 0 { 100 } else { -100 } * c),
                ]
            })
            .collect::<Vec<_>>()
    };
    let seed = Update {
        key: data,
        segment: 0,
        state: State::Candidate,
        sample: 0.,
        decision_sample_exclusive: (3 * n) as u64,
        doppler_hz: 0.,
        peak_ratio: 30.,
        tracking: None,
    };
    let mut track = Channel::new(seed, 3 * n);
    let mut step = |amplitude, pilot: Option<&Update>| {
        let end = track.start() + n as u64;
        track.step(&window(amplitude), &local, cfg, end, pilot)
    };
    let mut pilot = step(6, None);
    for _ in 1..12 {
        pilot = step(6, None);
    }
    assert_eq!(pilot.state, State::Locked);
    pilot.key = SignalKey::new(SignalId::GpsL1Cp, 18).unwrap();
    for x in [1, -1, 1, -1] {
        pilot.sample += n as f64;
        let row = step(x, Some(&pilot));
        let t = row.tracking.unwrap();
        assert_eq!(row.state, State::Weak);
        assert!(t.pilot_aided_symbol && t.power < cfg.tracking.min_power);
        assert_eq!(t.soft.signum(), f64::from(x));
    }
    for (offset, hz) in [(2., 0.), (0., 20.)] {
        pilot.sample += n as f64;
        let other = Update {
            sample: pilot.sample + offset,
            doppler_hz: hz,
            ..pilot
        };
        let row = step(1, Some(&other));
        assert_eq!(row.state, State::Weak);
        assert!(!row.tracking.unwrap().pilot_aided_symbol);
    }
    pilot.sample += n as f64;
    assert_eq!(step(0, Some(&pilot)).state, State::Lost);
}

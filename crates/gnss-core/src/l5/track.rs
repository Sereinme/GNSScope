use super::*;
use crate::{
    nav::cnav::Decoder,
    pvt::{normalize_gps_time, GpsTime},
};
use std::f64::consts::TAU;

pub(super) struct Track {
    profile: Vec<f64>,
    pub row: Channel,
    pub lost: bool,
    i: Vec<f32>,
    q: Vec<f32>,
    next: f64,
    phase: f64,
    hz: f64,
    cn0_linear: Option<f64>,
    power_window: crate::receiver::PowerWindow,
    hz_sum: f64,
    hz_count: u32,
    bad: u8,
    nh_misses: u8,
    soft: f64,
    partial: usize,
    origin: f64,
    pub nav: Decoder,
    anchor: Option<(u64, GpsTime)>,
}

fn phasor(turns: f64) -> Z {
    Z::from_polar(1., (TAU * turns.rem_euclid(1.)) as f32)
}

// Correlate one primary period. One mixer value per five chips (midpoint),
// shared between early, prompt, late and the quadrature data component.
fn correlate<const FULL: bool, const R: usize>(
    input: &[Z],
    q: &[f32],
    i: &[f32],
    phase: f64,
    hz: f64,
) -> ([Z; 4], f64) {
    let mut out = [Z::default(); 4];
    let mut energy = 0f32;
    let mut carrier = phasor(-phase - 7. * hz / FS as f64);
    let step = phasor(-15. * hz / FS as f64);
    for ((x, q), i) in input
        .windows(15 + 2 * R)
        .step_by(15)
        .zip(q.as_chunks::<5>().0)
        .zip(i.as_chunks::<5>().0)
    {
        let mut s = [Z::default(); 4];
        for j in 0..5 {
            let a = 3 * j;
            let c = q[j];
            let k = a + R;
            let p = x[k] + x[k + 1] + x[k + 2];
            s[1] += p * c;
            if FULL {
                energy += x[k].norm_sqr() + x[k + 1].norm_sqr() + x[k + 2].norm_sqr();
                s[0] += (x[a] + x[a + 1] + x[a + 2]) * c;
                let l = k + R;
                s[2] += (x[l] + x[l + 1] + x[l + 2]) * c;
                s[3] += p * i[j];
            }
        }
        for j in 0..4 {
            out[j] += s[j] * carrier;
        }
        carrier *= step;
    }
    (out, energy as f64)
}

#[derive(Clone, Copy)]
struct Pilot {
    nh: usize,
    hz: f64,
    power: f32,
    coherent_fraction: f32,
}

// The Q5 replica should fit NH20 better than a repeated I5 secondary code.
// Score both over identical 20 ms windows, including the adjacent carrier
// hypotheses. A wrong code can have a convincing peak at a *different* bin.
fn sync(prompts: &[Z; 100], nh10_peak: &mut f32) -> Option<Pilot> {
    let total = prompts.iter().map(|z| z.norm_sqr()).sum::<f32>();
    let mut best = (0, 0., 0.);
    let mut scores = [0f32; 20];
    for bin in -30..=30 {
        let hz = bin as f64 * 10.;
        let mut power = [0f32; 20];
        let mut alternate = [0f32; 10];
        for block in prompts.as_chunks::<20>().0 {
            let mut sums = [Z::default(); 20];
            let mut folded = [Z::default(); 10];
            for (j, x) in block.iter().enumerate() {
                let y = *x * phasor(-hz * j as f64 / 1000.);
                folded[j % 10] += y;
                for (n, s) in sums.iter_mut().enumerate() {
                    *s += y * NH20[(n + j) % 20] as f32;
                }
            }
            for (n, p) in alternate.iter_mut().enumerate() {
                let mut z = Z::default();
                for (j, &x) in folded.iter().enumerate() {
                    z += x * NH10[(n + j) % 10] as f32;
                }
                *p += z.norm_sqr();
            }
            for (s, x) in power.iter_mut().zip(sums) {
                *s += x.norm_sqr();
            }
        }
        *nh10_peak = alternate.into_iter().fold(*nh10_peak, f32::max);
        for (n, p) in power.into_iter().enumerate() {
            scores[n] = scores[n].max(p);
            if p > best.2 {
                best = (n, hz, p);
            }
        }
    }
    scores[best.0] = 0.;
    (best.2 > 4. * total && best.2 > 1.25 * scores.into_iter().fold(0., f32::max)).then(|| Pilot {
        nh: best.0,
        hz: best.1,
        power: best.2,
        coherent_fraction: best.2 / (20. * total),
    })
}

// Unlike a scalar coherence threshold, competing NH phases can identify
// leakage from a different, still coherent pilot after the desired one fades.
fn phase_wins(prompts: &[Z; 20], nh: usize, power: f32) -> bool {
    (0..20).filter(|&n| n != nh).all(|n| {
        let mut z = Z::default();
        for (j, &x) in prompts.iter().enumerate() {
            z += x * NH20[(n + j) % 20] as f32;
        }
        z.norm_sqr() < power
    })
}

#[test]
fn all_secondary_offsets_and_absent_pilot() {
    let detect = |prompts: &[Z; 100]| {
        let mut other = 0.;
        sync(prompts, &mut other).filter(|p| p.power > other)
    };
    assert!(detect(&[Z::default(); 100]).is_none());
    assert!(detect(&[Z::new(1., 0.); 100]).is_none());
    for n in 0..20 {
        let prompts =
            std::array::from_fn(|j| phasor(0.08 * j as f64) * (-NH20[(j + n) % 20] as f32));
        let pilot = detect(&prompts).unwrap();
        assert_eq!((pilot.nh, pilot.hz), (n, 80.));
        let wrong = std::array::from_fn(|j| phasor(-0.12 * j as f64) * NH10[(j + n) % 10] as f32);
        assert!(detect(&wrong).is_none());
    }
}

#[test]
fn half_khz_alias_with_a_one_sample_pcps_rounding_error() {
    // PCPS integrates the first 12 ms. At 2.84 kHz the code drifts by
    // almost one sample in that interval, before NH confirmation begins.
    for (prn, direction, nh) in [(8, -1., 2), (19, 1., 16)] {
        let q = code(SignalId::GpsL5Q, prn).unwrap();
        let hz = direction * 2840.;
        let lag = 1217;
        let mut iq = vec![Z::default(); 122 * MS];
        let step = phasor(hz / FS as f64);
        for (ms, block) in iq.as_chunks_mut::<MS>().0.iter_mut().enumerate() {
            let mut carrier = phasor(ms as f64 * hz / 1000.);
            for (k, sample) in block.iter_mut().enumerate() {
                let t = ((ms * MS + k) as f64 - lag as f64) * (1. + hz / RF);
                let at = (t.round() as isize + (20 * MS) as isize) as usize;
                let sign = NH20[(nh + at / MS) % 20];
                *sample = carrier * f32::from(q[at % MS / 3] * sign);
                carrier *= step;
            }
        }
        let peak = Peak {
            prn,
            delay: (lag as f64 - direction) as usize,
            hz: direction * 3000.,
            ratio: 1000.,
        };
        let track = Track::acquire(&iq, 0, peak, 0, HealthPolicy::Strict).unwrap();
        assert_eq!((track.hz, track.row.nh20 as usize), (hz, nh));
    }
}

impl Track {
    // The confirmation slice begins at 120 ms. Keep carrier and code time
    // relative to the original acquisition window on both confirmation passes.
    pub(super) fn confirms(&self, x: &[Z], lag: usize) -> bool {
        let mut prompts = [Z::default(); 20];
        let lag = if lag == 0 { MS } else { lag };
        // Start three primary periods beyond the acquisition dwell, even
        // when the two code NCOs round a boundary to different samples.
        let nh = (self.row.nh20 as usize + 3) % 20;
        for k in 6..9 {
            let mut sum = Z::default();
            let mut energy = 0.;
            for (j, v) in prompts.iter_mut().enumerate() {
                let at = (lag as f64 + (20 * k + j + 3) as f64 * MS as f64 * (1. - self.hz / RF))
                    .round() as usize;
                let local = at - 120 * MS;
                let Some(samples) = x.get(local - 1..local + MS + 1) else {
                    return false;
                };
                let (taps, p) = correlate::<true, 1>(
                    samples,
                    &self.q,
                    &self.i,
                    at as f64 * self.hz / FS as f64,
                    self.hz,
                );
                *v = taps[1];
                energy += p;
                sum += *v * NH20[(nh + j) % 20] as f32;
            }
            if (sum.norm_sqr() as f64) < 6. * energy || !phase_wins(&prompts, nh, sum.norm_sqr()) {
                return false;
            }
        }
        true
    }
    // Fit I5 and Q5 independently in every primary period. Complex amplitudes
    // absorb unknown data, NH sign and carrier phase. Never feed this temporary
    // acquisition residual back into a running channel's NCO or correlators.
    pub(super) fn subtract(&self, iq: &mut [Z], delay: usize, offset_ms: usize) {
        let rot: Vec<_> = (0..MS)
            .map(|j| phasor(j as f64 * self.hz / FS as f64))
            .collect();
        let period = MS as f64 * (1. - self.hz / RF);
        let mut origin = delay as f64 - period + offset_ms as f64 * (period - MS as f64);
        while origin.round() < iq.len() as f64 {
            let at = origin.round() as isize;
            let begin = at.max(0) as usize;
            let end = ((at + MS as isize).max(0) as usize).min(iq.len());
            origin += period;
            if end <= begin {
                continue;
            }
            let first = (begin as isize - at) as usize;
            let data = &mut iq[begin..end];
            let mut di = Z::default();
            let mut dq = Z::default();
            let mut cross = 0.;
            for (k, &x) in data.iter().enumerate() {
                let j = first + k;
                let z = x * rot[j].conj();
                di += z * self.i[j / 3];
                dq += z * self.q[j / 3];
                cross += self.i[j / 3] * self.q[j / 3];
            }
            // Invert the two-column Gram matrix, including partial periods.
            let n = data.len() as f32;
            let det = n * n - cross * cross;
            if det <= 0. {
                continue;
            }
            let ai = (di * n - dq * cross) / det;
            let aq = (dq * n - di * cross) / det;
            for (k, x) in data.iter_mut().enumerate() {
                let j = first + k;
                *x -= rot[j] * (ai * self.i[j / 3] + aq * self.q[j / 3]);
            }
        }
    }

    pub fn acquire(
        x: &[Z],
        start: u64,
        p: Peak,
        segment: u64,
        policy: HealthPolicy,
    ) -> Option<Self> {
        let replica = |id| {
            code(id, p.prn)
                .unwrap()
                .into_iter()
                .map(f32::from)
                .collect::<Vec<_>>()
        };
        let i = replica(SignalId::GpsL5I);
        let q = replica(SignalId::GpsL5Q);
        let lag = if p.delay == 0 { MS } else { p.delay };
        // An NH phase shifted by ten chips can imitate a half-kHz offset.
        // Re-mix both adjacent bins and compare coherent pilot power.
        let mut candidates = [None; 3];
        let mut nh10_peak = 0.;
        for (candidate, hz) in candidates.iter_mut().zip([p.hz, p.hz - 500., p.hz + 500.]) {
            let mut prompts = [Z::default(); 100];
            // Leave the PCPS interval out. A complete NH20 period preserves
            // the phase at the first tracked primary-code boundary.
            for (k, prompt) in prompts.iter_mut().enumerate() {
                let j = k + 20;
                let at = (lag as f64 + j as f64 * MS as f64 * (1. - hz / RF)).round() as usize;
                let (z, _) = correlate::<false, 1>(
                    x.get(at - 1..at + MS + 1)?,
                    &q,
                    &i,
                    at as f64 * hz / FS as f64,
                    hz,
                );
                *prompt = z[1];
            }
            *candidate = sync(&prompts, &mut nh10_peak).map(|s| Pilot { hz: hz + s.hz, ..s });
        }
        let pilots = candidates.into_iter().flatten();
        let strongest = pilots
            .clone()
            .reduce(|a, b| if b.power > a.power { b } else { a })?;
        // A chance fit among the many phase/frequency trials can be strong
        // relative to the prompt sequence but weak relative to the input.
        // Apply the tracking power floor over all five periods before Lock.
        let energy: f64 = x
            .get(lag + 20 * MS..lag + 120 * MS)?
            .iter()
            .map(|z| f64::from(z.norm_sqr()))
            .sum();
        let clears_gates = |s: &Pilot| s.power > nh10_peak && f64::from(s.power) >= 6. * energy;
        if !clears_gates(&strongest) {
            return None;
        }
        // Bin-specific code rates round to different sample boundaries. An
        // alias can therefore have more prompt energy even though the true
        // NH phase explains more of its own energy. Resolve only this pair,
        // allowing one 10 Hz residual step, after both clear the raw gates.
        let mut winner = strongest;
        for other in pilots.filter(clears_gates) {
            if strongest.nh.abs_diff(other.nh) == 10
                && ((strongest.hz - other.hz).abs() - 500.).abs() <= 10.
                && other.coherent_fraction > winner.coherent_fraction
            {
                winner = other;
            }
        }
        let Pilot { nh, hz, .. } = winner;
        let next = (start + lag as u64) as f64;
        let row = Channel {
            profile: Vec::new(),
            prn: p.prn,
            segment,
            sample: next,
            doppler_hz: hz,
            cn0_dbhz: 0.,
            nh20: nh as u8,
            coherent: 0.,
            soft: 0.,
            symbols: 0,
            frames: 0,
            health: None,
            l1_health: None,
            ephemeris: false,
            last: None,
            code_time: None,
            pseudorange_m: None,
            toe_s: None,
            frame_start: None,
        };
        Some(Self {
            row,
            profile: Vec::new(),
            lost: false,
            i,
            q,
            next,
            phase: 0.,
            hz,
            cn0_linear: None,
            power_window: Default::default(),
            hz_sum: 0.,
            hz_count: 0,
            bad: 0,
            nh_misses: 0,
            soft: 0.,
            partial: 0,
            origin: 0.,
            nav: Decoder::for_l5(p.prn, policy),
            anchor: None,
        })
    }

    fn symbol(&mut self, events: &mut Vec<Event>) {
        self.row.soft = self.soft;
        self.row.symbols += 1;
        events.push(Event::Symbol {
            sample: self.origin,
            prn: self.row.prn,
            segment: self.row.segment,
            soft: self.soft,
        });
        if let Some(f) = self.nav.push(self.origin, self.soft) {
            self.row.frames += 1;
            self.row.frame_start = Some(f.start_sample);
            self.row.last = Some((f.message_type, f.next_tow_s));
            if let Some((l5, l1)) = f.mt10_health() {
                self.row.health = Some(l5);
                self.row.l1_health = Some(l1);
                let week = f.bits[38..51].iter().fold(0u16, |v, &b| v * 2 + b as u16);
                self.anchor = Some((
                    self.row.symbols - 600,
                    GpsTime {
                        week,
                        sow: ((f.next_tow_s + 604800 - 6) % 604800) as f64,
                    },
                ));
            }
            events.push(Event::Frame(Box::new(f)));
        }
        self.soft = 0.;
        self.partial = 0;
    }

    pub fn snapshot(&mut self, end: u64, correction_s: f64) -> Channel {
        let mut row = self.row.clone();
        row.profile.clone_from(&self.profile);
        if self.hz_count > 0 {
            row.doppler_hz = self.hz_sum / f64::from(self.hz_count);
            self.hz_count = 0;
            self.hz_sum = 0.;
        }
        row.toe_s = self.nav.ephemeris().map(|e| e.eph.toe);
        row.ephemeris = row.toe_s.is_some();
        if let Some((index, time)) = self.anchor {
            let elapsed = (row.symbols - index) as f64 * 0.01
                + self.partial as f64 * 0.001
                + ((end as f64 - self.next) / FS as f64 + correction_s) * (1. + self.hz / RF);
            row.code_time = normalize_gps_time(time.week, time.sow + elapsed);
        }
        row
    }

    pub fn run(&mut self, x: &[Z], base: u64, end: u64, config: &CnavConfig) -> Vec<Event> {
        let loops = config.loops;
        let mut events = vec![];
        while self.next + 20. * MS as f64 + 6. <= end as f64 {
            let mixer = self.hz;
            let aiding_hz = if config.carrier_aiding { mixer } else { 0. };
            let period = MS as f64 * (1. - aiding_hz / RF);
            // At high negative Doppler, the last code can drift past the
            // nominal guard. Wait for its complete late tap in the next read.
            if (self.next + 19. * period).round() + (MS + loops.tap_radius_samples) as f64
                > end as f64
            {
                break;
            }
            let mut q = [Z::default(); 3];
            let mut halves = [Z::default(); 2];
            let mut data = [Z::default(); 20];
            let mut energy = 0.;
            let mut mag = 0.;
            let mut prompts = [Z::default(); 20];
            let mut quant = 0.;
            for j in 0..20 {
                let offset = self.next + j as f64 * period;
                let sample = offset.round();
                quant += sample - offset;
                let at = sample as usize - base as usize;
                let phase = self.phase + (sample - self.next) * self.hz / FS as f64;
                // The first origin may be one sample from the file boundary.
                // Pad only its unavailable early tap, never the prompt or data.
                let (z, p) = match loops.tap_radius_samples {
                    1 => correlate::<true, 1>(
                        &x[at - 1..at + MS + 1],
                        &self.q,
                        &self.i,
                        phase,
                        self.hz,
                    ),
                    _ if at >= 2 => correlate::<true, 2>(
                        &x[at - 2..at + MS + 2],
                        &self.q,
                        &self.i,
                        phase,
                        self.hz,
                    ),
                    _ => {
                        let mut first = vec![Z::default(); 2 - at];
                        first.extend_from_slice(&x[..at + MS + 2]);
                        correlate::<true, 2>(&first, &self.q, &self.i, phase, self.hz)
                    }
                };
                let n = (self.row.nh20 as usize + j) % 20;
                for k in 0..3 {
                    q[k] += z[k] * NH20[n] as f32;
                }
                halves[j / 10] += z[1] * NH20[n] as f32;
                data[j] = z[3] * NH10[n % 10] as f32;
                mag += z[1].norm();
                prompts[j] = z[1];
                energy += p;
            }
            let power = q[1].norm_sqr() as f64 / energy.max(1.);
            let coh = (q[1].norm() / mag.max(1.)) as f64;
            // A repeating sidelobe can intermittently pass the power gate.
            // Check NH identity over the same five periods as acquisition,
            // without letting one bad phase vote perturb a healthy NCO.
            let miss = !phase_wins(&prompts, self.row.nh20 as usize, q[1].norm_sqr());
            self.nh_misses = ((self.nh_misses << 1) | u8::from(miss)) & 0b11111;
            let estimate = self
                .power_window
                .mean((power - 1.).max(0.02) / 0.02, config.cn0_window);
            let smoothed = self.cn0_linear.map_or(estimate, |old| {
                (1. - loops.cn0_alpha) * old + loops.cn0_alpha * estimate
            });
            self.cn0_linear = Some(smoothed);
            self.row.cn0_dbhz = 10. * smoothed.log10();
            self.bad = if power < config.quality.min_tracking_power
                || coh < config.min_coherence
                || self.row.cn0_dbhz < config.min_tracking_cn0
            {
                self.bad + 1
            } else {
                0
            };
            if self.bad >= config.loss_periods || self.nh_misses.count_ones() >= 3 || energy == 0. {
                self.lost = true;
                events.push(Event::Loss {
                    sample: self.next.round() as u64,
                    prn: self.row.prn,
                });
                break;
            }
            let [early, _, late] = q.map(|z| z.norm() as f64);
            // A single complete Q5 primary period has constant NH sign. Use
            // equal support at every delay, including near the start of IQ.
            self.profile = config.profile.measure(true, |delay| {
                let start =
                    (self.next.round() as usize - base as usize + 6).wrapping_add_signed(delay);
                let mut carrier = Z::new(1., 0.);
                let rot = phasor(-3. * mixer / FS as f64);
                let mut sum = Z::default();
                for (triple, sign) in x[start..]
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .zip(&self.q[2..self.q.len() - 2])
                {
                    sum += (triple[0] + triple[1] + triple[2]) * *sign * carrier;
                    carrier *= rot;
                }
                f64::from(sum.norm())
            });
            let slope = (3 - loops.tap_radius_samples) as f64;
            let err =
                (slope * (late - early) / (late + early).max(1.) + quant / 20.).clamp(-1., 1.);
            let df = (halves[1] * halves[0].conj()).arg() as f64 / (TAU * 0.01);
            if self.bad == 0 {
                self.hz += loops.carrier_gain * df;
            }
            self.row.doppler_hz = self.hz;
            if config.average_doppler && self.bad == 0 {
                self.hz_sum += self.hz;
                self.hz_count += 1;
            }
            self.row.coherent = coh;
            self.row.sample = self.next;
            for (j, d) in data.into_iter().enumerate() {
                let n = (self.row.nh20 as usize + j) % 10;
                if n == 0 {
                    self.origin = self.next + j as f64 * period;
                }
                if self.partial != n {
                    continue;
                }
                self.soft += (d * q[1].conj()).im as f64 / energy.max(1.);
                self.partial += 1;
                if self.partial == 10 {
                    self.symbol(&mut events);
                }
            }
            events.push(Event::Prompt(self.row.clone()));
            let advance = period * 20.
                + if self.bad == 0 {
                    loops.dll_gain * err
                } else {
                    0.
                };
            self.phase = (self.phase + advance * mixer / FS as f64).rem_euclid(1.);
            self.next += advance;
        }
        events
    }
}

use super::*;

#[derive(Default)]
struct CmPower {
    sum: C,
    energy: f64,
}

impl CmPower {
    fn add(&mut self, x: C) {
        self.sum += x;
        self.energy += x.norm_sqr();
    }

    fn cn0(&self) -> f64 {
        // For N wiped slot sums, N times their unbiased sample variance
        // estimates the noise power of the coherent sum. The prompt itself
        // contains one noise power. Use the central 8/10 of each CM slot
        // to exclude fractional edge mixing with CL. For component power
        // averaged over 20 ms this gives T_eff=16 ms (complex BW 62.5 Hz).
        let power = self.sum.norm_sqr();
        let noise = (CHIPS as f64 * self.energy - power) / (CHIPS - 1) as f64;
        let effective = 0.02 * (SLOT - 2) as f64 / SLOT as f64;
        (power / noise.max(1.) - 1.).max(0.) / effective
    }
}

pub(super) struct Channel {
    pub(super) prn: u8,
    config: CnavConfig,
    cm: Vec<i8>,
    arc: Option<ArcState>,
    segment: u64,
    retry_at: u64,
    pub output: Vec<(Symbol, Option<ClCarrier>)>,
}

struct ArcState {
    sample: f64,
    // Carrier phase at the center of the next CM integration interval.
    phase: f64,
    hz: f64,
    ratio: f64,
    cn0: f64,
    power_window: crate::receiver::PowerWindow,
    pilot: pilot::Pilot,
    // CL origin and unwrapped NCO radians at the next integration center.
    cl_nco: Option<(f64, f64)>,
}

// A circular PCPS maximum can be displaced by a data transition. Search
// neighboring frequencies using aligned, independent 2 ms partial sums.
fn refine(block: &Block, cm: &[i8], seed: Seed) -> Seed {
    let mut best = seed;
    let mut power = 0.;
    let step = TAU * seed.hz / SAMPLE_RATE as f64;
    let rot = C::from_polar(1., -step * CHIP as f64);
    for offset in -4..=4 {
        let lag = (seed.delay as i32 + 2 * offset).rem_euclid(PERIOD as i32) as usize;
        let mut osc = C::new(1., 0.);
        let mut sums = [C::default(); 10];
        for (i, &c) in cm.iter().enumerate() {
            sums[i / (CHIPS / 10)] += block.slot(lag + i * CHIP) * osc * c as f64;
            osc *= rot;
        }
        for bin in -6..=6 {
            let df = bin as f64 * 12.5;
            let r = C::from_polar(1., -TAU * df * 0.002);
            let z = sums.iter().rev().fold(C::default(), |a, x| a * r + x);
            if z.norm_sqr() > power {
                power = z.norm_sqr();
                best.delay = lag as f64;
                best.hz = seed.hz + df;
            }
        }
    }
    // Resolve the residual within the 25 Hz BPSK ambiguity interval. Squaring
    // adjacent prompt products removes data signs without selecting polarity.
    let mut osc = C::new(1., 0.);
    let rot = C::from_polar(1., -TAU * best.hz * CHIP as f64 / SAMPLE_RATE as f64);
    let mut prev = C::default();
    let mut sum = C::default();
    for k in 0..3 {
        let start = best.delay as usize + k * PERIOD;
        if start + PERIOD > block.count {
            break;
        }
        let mut z = C::default();
        for (i, &c) in cm.iter().enumerate() {
            z += block.slot(start + i * CHIP) * osc * c as f64;
            osc *= rot;
        }
        let d = z * prev.conj();
        sum += d * d;
        prev = z;
    }
    best.hz += sum.arg() / (2. * TAU * 0.02);
    best
}

impl Channel {
    pub fn new(prn: u8, config: CnavConfig) -> Self {
        let cm = code::replica(prn, CHIPS, 2)
            .unwrap()
            .into_iter()
            .step_by(2)
            .collect();
        Self {
            prn,
            config,
            cm,
            arc: None,
            segment: 0,
            retry_at: 0,
            output: Vec::new(),
        }
    }
    pub fn due(&self, base: u64) -> bool {
        self.arc.is_none() && base >= self.retry_at
    }

    pub fn acquire(&mut self, b: &Block, grid: &acquire::Grid, cancel: &AtomicBool) {
        if self.due(b.base) {
            // Group blind scans so inactive PRNs share the FFT. A previously
            // locked PRN keeps its own retry cadence after a miss.
            let strides = if self.segment > 0 {
                self.config.retry_ms / L2C_SEARCH.rescan_step_ms
            } else {
                self.config.search.rescan_ms / L2C_SEARCH.rescan_step_ms
            };
            self.retry_at = b.base + STRIDE as u64 * u64::from(strides);
            let Some(seed) = grid.scan(&self.cm, cancel) else {
                return;
            };
            let seed = refine(b, &self.cm, seed);
            let mut arc = ArcState {
                sample: b.base as f64 + seed.delay,
                phase: 0.,
                hz: seed.hz,
                ratio: seed.ratio,
                cn0: 0.,
                power_window: Default::default(),
                pilot: pilot::Pilot::new(self.prn),
                cl_nco: None,
            };
            // The first block holds up to seven complete symbols at any code phase.
            for _ in 0..self.config.confirmation {
                let Some(symbol) = arc.step(b, &self.cm, self.prn, self.segment, &self.config)
                else {
                    self.output.clear();
                    self.retry_at = b.base + STRIDE as u64;
                    return;
                };
                self.output.push(symbol);
            }
            self.arc = Some(arc);
        }
    }

    pub fn track(&mut self, b: &Block, limit: u64, cancel: &AtomicBool) {
        let Some(arc) = self.arc.as_mut() else { return };
        while arc.sample < limit as f64 && !cancel.load(Ordering::Relaxed) {
            if arc.sample.round() + PERIOD as f64 > (b.base + b.count as u64) as f64 {
                break;
            }
            let Some(s) = arc.step(b, &self.cm, self.prn, self.segment, &self.config) else {
                self.arc = None;
                self.segment += 1;
                self.retry_at = b.base + STRIDE as u64;
                break;
            };
            self.output.push(s);
        }
    }
}

#[test]
fn blind_rescan_interval_does_not_delay_lost_channels() {
    let block = Block {
        base: 3 * STRIDE as u64,
        prefix: vec![],
        count: 0,
    };
    let mut config = CnavConfig::l2c();
    config.search.rescan_ms = 800;
    config.search.doppler_max_hz = 25;
    let grid = acquire::Grid::new(config);
    // Zero spectra guarantee a miss and avoid reading any tracking samples.
    for (segment, retry_ms, strides) in [(0, 320, 5), (1, 320, 2), (1, 640, 4)] {
        let mut channel = Channel::new(1, CnavConfig { retry_ms, ..config });
        channel.segment = segment;
        channel.acquire(&block, &grid, &AtomicBool::new(false));
        let next = block.base + strides * STRIDE as u64;
        assert!(!channel.due(next - 1));
        assert!(channel.due(next));
    }
}

impl ArcState {
    fn step(
        &mut self,
        b: &Block,
        cm: &[i8],
        prn: u8,
        segment: u64,
        config: &CnavConfig,
    ) -> Option<(Symbol, Option<ClCarrier>)> {
        let start = (self.sample.round() - b.base as f64) as usize;
        if start + PERIOD > b.count {
            return None;
        }
        let first = self.cn0 == 0.;
        let loops = config.loops;
        let radius = if first { 3 } else { loops.tap_radius_samples };
        // The correlation measures the midpoint delay. Refer the estimate
        // back to the leading edge before propagating the code NCO.
        let drift = -0.5 * PERIOD as f64 * self.hz / SPEC.carrier_hz as f64;
        let step = TAU * self.hz / SAMPLE_RATE as f64;
        let origin = self.phase
            + step * ((start as f64 + b.base as f64 - self.sample) + 4.5 - PERIOD as f64 / 2.);
        let mut osc = C::from_polar(1., -origin);
        let rot = C::from_polar(1., -step * CHIP as f64);
        let mut halves = [C::default(); 2];
        let mut edges = Edges::default();
        let mut cm_power = CmPower::default();
        let mut noise = 0.;
        for (i, &sign) in cm.iter().enumerate() {
            let j = start + i * CHIP;
            let wipe = osc * sign as f64;
            let x = b.slot(j);
            noise += x.norm_sqr();
            halves[i / (CHIPS / 2)] += x * wipe;
            cm_power.add(b.integral(j + 1, j + SLOT - 1) * wipe);
            // Exclude the endpoints unconditionally, including at EOF. No
            // tap may depend on availability of the following symbol.
            if i > 0 && i + 1 < CHIPS {
                edges.add(b, j, radius, wipe);
            }
            osc *= rot;
        }
        let z = halves[0] + halves[1];
        let power = z.norm_sqr();
        let snr = power / noise.max(1.);
        let innovation = (z.arg() + PI / 2.).rem_euclid(PI) - PI / 2.;
        let df = (halves[1] * halves[0].conj()).arg() / (TAU * 0.01);
        // Reject a partial dropout even if the remaining half alone gives
        // a large prompt. A single surviving half has coherence squared 0.5.
        let half_power = halves[0].norm_sqr() + halves[1].norm_sqr();
        if snr < config.quality.min_tracking_power
            || (first && snr < 14.)
            || power < 2. * config.min_coherence * half_power
            || (!first && innovation.abs() > 1.25)
            || df.abs() > 23.
        {
            return None;
        }
        let pilot = self
            .pilot
            .measure(b, start, self.hz, origin + innovation, radius);
        let phase_error = pilot
            .as_ref()
            .map_or(innovation, |p| innovation + 0.5 * p.prompt.arg());
        let delta = edges.error(pilot.as_ref().map(|p| &p.edges), radius) - drift;
        let error = start as f64 + b.base as f64 + delta.clamp(-2., 2.) - self.sample;
        let sample = (self.sample + error * if first { 1. } else { loops.dll_gain }).max(0.);
        let estimate = self
            .power_window
            .mean(cm_power.cn0().max(1.), config.cn0_window);
        self.cn0 = if first {
            estimate
        } else {
            (1. - loops.cn0_alpha) * self.cn0 + loops.cn0_alpha * estimate
        };
        if 10. * self.cn0.log10() < config.min_tracking_cn0 {
            return None;
        }
        // Use the same aligned CM integration as tracking. Drop two chips at
        // either end for every tap so no delay crosses a data transition.
        let profile = config.profile.measure(false, |delay| {
            let mut osc = C::from_polar(1., -origin) * rot * rot;
            let mut z = C::default();
            for (i, &sign) in cm.iter().enumerate().take(CHIPS - 2).skip(2) {
                let j = (start + i * CHIP).wrapping_add_signed(delay);
                z += b.slot(j) * osc * f64::from(sign);
                osc *= rot;
            }
            z.norm()
        });
        if !first {
            self.hz += 0.075 * phase_error / (TAU * 0.02) + 0.015 * df;
        }
        let aiding_hz = if config.carrier_aiding { self.hz } else { 0. };
        let next = sample + PERIOD as f64 * (1. - aiding_hz / SPEC.carrier_hz as f64);
        let advance = phase_error * if first { 1. } else { loops.carrier_gain }
            + TAU * self.hz * (next - self.sample) / SAMPLE_RATE as f64;
        let previous = self.cl_nco.take();
        let carrier = pilot.as_ref().map(|p| {
            // The pilot mixer removed both the center NCO and the CM phase
            // innovation. Restore both, retaining the complete NCO advance.
            let center_sample = b.base as f64 + start as f64 + PERIOD as f64 / 2. + 4.5;
            let residual = innovation
                + p.prompt.arg()
                + step * (center_sample - (self.sample + PERIOD as f64 / 2.));
            let (origin_sample, nco) = previous.unwrap_or((center_sample, -residual));
            self.cl_nco = Some((origin_sample, nco + advance));
            ClCarrier {
                center_sample,
                origin_sample,
                cycles: (nco + residual) / TAU,
                split_hz: p.split_hz,
            }
        });
        self.phase = (self.phase + advance).rem_euclid(TAU);
        self.sample = next;
        Some((
            Symbol {
                profile,
                prn,
                sample,
                soft: if first {
                    z.re.signum() * snr.sqrt()
                } else {
                    z.re / noise.sqrt()
                },
                doppler_hz: self.hz,
                cn0_dbhz: 10. * self.cn0.log10(),
                locked: true,
                cl_locked: pilot.is_some(),
                cl_phase: pilot.map(|p| p.index),
                ratio: self.ratio,
                segment,
            },
            carrier,
        ))
    }
}

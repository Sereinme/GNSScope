use super::{
    channel::{Channel, Code},
    Epoch, Gate, GpsTime, Range, RangeStatus, C, RF,
};
use crate::{
    nav::cnav2::{difference, Broadcast},
    pvt::{
        normalize_gps_time,
        solver::{l2c_acceptable, solve_l1c},
        velocity::{solve_at_wavelength, RangeRateModel},
        DopplerVelocityObservation, Pseudorange, SatPos,
    },
};
use std::collections::BTreeMap;

pub(super) struct Solver {
    fs: f64,
    raim: bool,
    filter: Option<crate::pvt::FixFilter>,
    spacing_chips: f64,
    clock: Option<(u64, GpsTime)>,
}

fn offset(t: GpsTime, delta: f64) -> Option<GpsTime> {
    normalize_gps_time(t.week, t.sow + delta)
}

fn propagate(b: &Broadcast, code: &Code) -> Result<(GpsTime, SatPos), Gate> {
    let mut t = code.time;
    for _ in 0..3 {
        let clk = b.position(code.key.signal(), t)?.clock_correction_s;
        if clk.abs() > 0.01 {
            return Err(Gate::TimeMismatch);
        }
        t = offset(code.time, -clk).ok_or(Gate::TimeMismatch)?;
    }
    Ok((t, b.position(code.key.signal(), t)?))
}

impl Solver {
    pub fn new(cfg: super::component::Config) -> Self {
        let fs = f64::from(cfg.sample_rate_hz);
        Self {
            fs,
            raim: cfg.raim,
            filter: cfg.kalman.then(Default::default),
            spacing_chips: 2. * f64::from(cfg.tap_samples()) * 1_023_000. / fs,
            clock: None,
        }
    }

    fn receive(&mut self, sample: u64, codes: &[Option<Code>]) -> Option<GpsTime> {
        let mut times: Vec<_> = codes.iter().flatten().map(|c| c.time).collect();
        if times.is_empty() {
            self.clock = None;
            return None;
        }
        times.sort_by(|a, b| a.week.cmp(&b.week).then(a.sow.total_cmp(&b.sow)));
        let t = times[times.len() / 2];
        if let Some((at, anchor)) = self.clock {
            let prediction = offset(anchor, (sample - at) as f64 / self.fs)?;
            if (0.045..0.105).contains(&difference(prediction, t))
                || times.len() < 4
                || times
                    .iter()
                    .filter(|&&v| difference(t, v).abs() < 0.03)
                    .count()
                    <= times.len() / 2
            {
                return Some(prediction);
            }
        }
        // An arbitrary common clock origin. WLS recovers its bias. Advancing
        // from the original sample keeps a changing satellite set continuous.
        let rx = offset(t, 0.075)?;
        self.clock = Some((sample, rx));
        Some(rx)
    }

    pub fn epoch(&mut self, sample: u64, channels: &[Channel]) -> Epoch {
        let (observations, codes): (Vec<_>, Vec<_>) =
            channels.iter().map(|c| c.snapshot(sample)).unzip();
        let receiver_time = self.receive(sample, &codes);
        let mut e = Epoch {
            sample,
            receiver_time,
            observations,
            system_time: None,
            position: None,
            velocity: None,
        };
        let mut filter = self.filter.take();
        if filter.is_some() {
            self.filter = Some(Default::default());
        }
        let Some(rx) = receiver_time else {
            return e;
        };
        let mut satellites = BTreeMap::new();
        let mut ranges = vec![];
        let mut rates = vec![];
        for ((row, channel), code) in e.observations.iter_mut().zip(channels).zip(codes) {
            let (Some(c), Some(b)) = (code, channel.broadcast()) else {
                continue;
            };
            let delay = difference(rx, c.time);
            if !(0.045..0.105).contains(&delay) {
                continue;
            }
            let (transmit, satellite) = match propagate(b, &c) {
                Ok(v) => v,
                Err(g) => {
                    row.status = RangeStatus::Rejected(g);
                    continue;
                }
            };
            let prn = c.key.prn();
            let pseudorange_m = C * delay;
            row.status = RangeStatus::Available;
            row.range = Some(Range {
                key: c.key,
                transmit,
                satellite,
                pseudorange_m,
                cn0_db_hz: c.cn0,
                doppler_hz: c.doppler,
            });
            ranges.push(Pseudorange {
                prn,
                pseudorange_m,
                transmit_time_sow: transmit.sow,
                receive_time_sow: rx.sow,
                cn0_db_hz: c.cn0,
                doppler_hz: c.doppler,
                tracking_jitter_chips: c.jitter,
            });
            satellites.insert(prn, (satellite, &channel.iono));
            let at =
                |delta| offset(transmit, delta).and_then(|t| b.position(c.key.signal(), t).ok());
            if let (Some(l), Some(r)) = (at(-0.5), at(0.5)) {
                rates.push(DopplerVelocityObservation {
                    prn,
                    doppler_hz: c.doppler,
                    cn0_db_hz: c.cn0,
                    satellite_ecef: satellite.ecef,
                    satellite_velocity_mps: std::array::from_fn(|i| r.ecef[i] - l.ecef[i]),
                    satellite_clock_drift_sps: r.clock_correction_s - l.clock_correction_s,
                    line_of_sight: [0.; 3],
                });
            }
        }
        if satellites.len() < 4 {
            return e;
        }
        let mut p = solve_l1c(&ranges, &satellites, self.spacing_chips, self.raim);
        if !l2c_acceptable(&p) {
            return e;
        }
        for row in &mut e.observations {
            row.used = p.used_prns.contains(&row.data.key.prn());
        }
        rates.retain(|s| p.used_prns.contains(&s.prn));
        for s in &mut rates {
            s.line_of_sight = std::array::from_fn(|i| s.satellite_ecef[i] - p.ecef[i]);
        }
        let v = solve_at_wavelength(&rates, p.ecef, C / RF, RangeRateModel::L2c);
        if v.converged && v.residuals_mps.iter().all(|r| r.abs() < 2.) {
            e.velocity = Some(v);
        }
        if let Some(f) = &mut filter {
            f.apply(sample as f64 / self.fs, &mut p, &mut e.velocity);
        }
        self.filter = filter;
        e.system_time = offset(rx, -p.clock_bias_s);
        e.position = Some(p);
        e
    }
}

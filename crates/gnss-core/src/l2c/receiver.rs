use super::{Channel, CnavConfig, Epoch};
use crate::{
    l2cm::{
        multi::{self, Symbol},
        SAMPLE_RATE,
    },
    nav::cnav::{CnavEphemeris, Decoder, Frame},
    pvt::{
        normalize_gps_time,
        satpos::cnav_position,
        solver::solve_l2c_with_loops,
        velocity::{solve_at_wavelength, RangeRateModel},
        CnavPvt, DopplerVelocityObservation, GpsTime, Pseudorange, PvtSolution, VelocitySolution,
    },
    signal::SignalId,
};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::atomic::{AtomicBool, Ordering},
};

const FS: f64 = SAMPLE_RATE as f64;
const L2: f64 = SignalId::GpsL2Cm.spec().carrier_hz as f64;
const C: f64 = 299_792_458.0;
const SYMBOL: f64 = 0.020;
const PERIOD: u64 = SAMPLE_RATE / 50;
const WEEK: f64 = 604_800.0;

fn symbol_end(start: f64) -> u64 {
    start.round() as u64 + PERIOD
}

pub(super) fn process(
    source: crate::io::cnav::Source<'_>,
    grid: crate::io::cnav::Clock,
    config: CnavConfig,
    cancelled: &AtomicBool,
    mut emit: impl FnMut(Epoch),
) -> io::Result<()> {
    let mut arcs = BTreeMap::<u8, Arc>::new();
    let mut pvt = CnavPvt::default();
    let step = SAMPLE_RATE / 1000 * u64::from(config.output_ms);
    let mut next = step;
    let mut last = 0;
    let mut pending = VecDeque::<Symbol>::new();
    let mut publish = |end: u64, processed: u64, pending: &mut VecDeque<Symbol>| {
        // The tracker may integrate across a batch boundary. Do not consume
        // such a symbol (including a frame's final parity) before its end.
        while let Some(s) = pending.pop_front_if(|s| symbol_end(s.sample) <= end) {
            let arc = arcs.entry(s.prn).or_insert_with(|| Arc {
                carrier_aiding: config.carrier_aiding,
                ..Arc::new(&s)
            });
            arc.push(&s);
        }
        let mut data = BTreeMap::new();
        let channels = arcs
            .values_mut()
            .filter_map(|arc| {
                // Don't expose the first prompt while admission still depends
                // on future CM symbols in this block.
                arc.correction_s = grid.correction(end);
                let (mut row, eph) = arc.row(end, pending);
                if config.average_doppler && row.locked && arc.hz_count != 0 {
                    row.doppler_hz = arc.hz_sum / f64::from(arc.hz_count);
                }
                arc.hz_sum = 0.;
                arc.hz_count = 0;
                if row.locked && arc.count < config.confirmation as u64 {
                    return None;
                }
                if let Some(e) = eph {
                    data.insert(row.prn, (e, arc.jitter_chips));
                }
                Some(row)
            })
            .collect();
        let mut result = epoch(end, channels, &data, &mut pvt, config, grid.correction(end));
        result.processed_samples = grid.at(processed);
        result.sample = grid.at(end);
        if grid.scaled() {
            for c in &mut result.channels {
                c.sample = grid.fractional(c.sample);
                c.frame_start_sample = c.frame_start_sample.map(|s| grid.fractional(s));
            }
        }
        emit(result);
    };
    multi::track_configured(
        source,
        grid.ticks,
        config,
        cancelled,
        |end, symbols| {
            pending.extend(
                symbols
                    .iter()
                    .filter(|s| (1..=32).contains(&s.prn) && (0.0..=end as f64).contains(&s.sample))
                    .cloned(),
            );
            last = end;
            while next <= end && !cancelled.load(Ordering::Relaxed) {
                publish(next, end, &mut pending);
                next += step;
            }
        },
        |_, _| {},
    )?;
    if last > next - step && !cancelled.load(Ordering::Relaxed) {
        publish(last, last, &mut pending);
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    Ok(())
}

struct Arc {
    last: Symbol,
    correction_s: f64,
    carrier_aiding: bool,
    hz_sum: f64,
    hz_count: u32,
    jitter_chips: f64,
    decoder: Decoder,
    count: u64,
    frames: u64,
    last_type: Option<u8>,
    frame: Option<Frame>,
    // MT10 provides the 13-bit transmission week. Keep the integer symbol
    // ordinal of its start, including every subsequent CRC-failed message.
    anchor: Option<(u64, GpsTime)>,
}

impl Arc {
    fn new(s: &Symbol) -> Self {
        Self {
            last: s.clone(),
            correction_s: 0.,
            carrier_aiding: true,
            hz_sum: 0.,
            hz_count: 0,
            jitter_chips: 0.0,
            decoder: Decoder::new(s.prn),
            count: 0,
            frames: 0,
            last_type: None,
            frame: None,
            anchor: None,
        }
    }

    fn invalidate(&mut self) {
        // The decoder's age counter stops when multi stops emitting this PRN.
        // Retain only the historical frame count and type across arcs.
        self.last.locked = false;
        self.decoder = Decoder::new(self.last.prn);
        self.count = 0;
        self.hz_sum = 0.;
        self.hz_count = 0;
        self.jitter_chips = 0.0;
        self.frame = None;
        self.anchor = None;
    }

    fn push(&mut self, s: &Symbol) {
        let interval = (s.sample - self.last.sample) / FS;
        if self.count > 0
            && (!s.locked
                || !self.last.locked
                || s.segment != self.last.segment
                || (interval - SYMBOL).abs() > 0.001)
        {
            self.invalidate();
        }
        if self.count > 0 {
            // Observed code-origin innovation relative to carrier-aided
            // propagation, in CM chips (not interleaved TDM slots).
            let predicted = SYMBOL * (1.0 - self.last.doppler_hz / L2);
            self.jitter_chips =
                (interval - predicted).abs() * SignalId::GpsL2Cm.spec().code_rate_hz as f64;
        }
        self.last = s.clone();
        if !s.locked {
            return;
        }
        self.count += 1;
        self.hz_sum += s.doppler_hz;
        self.hz_count += 1;
        if let Some(frame) = self.decoder.push(s.sample, s.soft) {
            self.accept(frame);
        }
    }

    fn accept(&mut self, frame: Frame) {
        if frame.message_type == 10 {
            let week = frame.bits[38..51]
                .iter()
                .fold(0u16, |w, &b| (w << 1) | u16::from(b));
            let sow = (f64::from(frame.next_tow_s) - 12.0).rem_euclid(WEEK);
            // Decoder emits on the 600th coded symbol, indexed from zero.
            self.anchor = Some((self.count - 600, GpsTime { week, sow }));
        }
        self.frames += 1;
        self.last_type = Some(frame.message_type);
        self.frame = Some(frame);
    }

    fn row(&mut self, end: u64, pending: &VecDeque<Symbol>) -> (Channel, Option<CnavEphemeris>) {
        // Mirror multi's carrier-aided next origin and rounded integration
        // window. A partial next symbol at EOF is still a valid open arc.
        let aiding_hz = if self.carrier_aiding {
            self.last.doppler_hz
        } else {
            0.
        };
        let next = self.last.sample + PERIOD as f64 * (1.0 - aiding_hz / L2);
        let deadline = symbol_end(next);
        // A DLL correction can move the queued origin across a rounding
        // boundary. Only its timing matters here, never its soft decision.
        if self.last.locked
            && end >= deadline
            && !(end == deadline
                && pending.iter().any(|s| {
                    s.prn == self.last.prn
                        && s.segment == self.last.segment
                        && (s.sample - next).abs() < 1.0
                        && symbol_end(s.sample) > end
                }))
        {
            self.invalidate();
        }
        let s = &self.last;
        let dt = (end as f64 - s.sample) / FS + self.correction_s;
        let locked = s.locked && symbol_end(s.sample) <= end;
        let transmit_time = self.anchor.and_then(|(first, t)| {
            let symbols = self.count - 1 - first;
            // A 12 s message begins at CL phase zero (eight 1.5 s cycles).
            // Independently verified CL can therefore veto a slipped CM count.
            if !locked || (s.cl_locked && s.cl_phase != Some((symbols % 75) as u8)) {
                return None;
            }
            // Only extrapolate the small fractional part. Counting whole
            // symbols from CNAV avoids a nearest-code-period ambiguity.
            let elapsed = symbols as f64 * SYMBOL + dt * (1.0 + s.doppler_hz / L2);
            normalize_gps_time(t.week, t.sow + elapsed)
        });
        let eph = transmit_time.and_then(|_| self.decoder.ephemeris());
        let frame = self.frame.as_ref();
        let row = Channel {
            profile: if locked {
                s.profile.clone()
            } else {
                Vec::new()
            },
            prn: s.prn,
            sample: s.sample,
            segment: s.segment,
            locked,
            cl_locked: locked && s.cl_locked,
            cl_phase: s.cl_phase.filter(|_| locked && s.cl_locked),
            ratio: if locked { s.ratio } else { f64::NAN },
            soft: if locked { s.soft } else { f64::NAN },
            doppler_hz: if locked { s.doppler_hz } else { f64::NAN },
            cn0_dbhz: if locked { s.cn0_dbhz } else { f64::NAN },
            frames: self.frames,
            message_type: self.last_type,
            frame_start_sample: frame.map(|f| f.start_sample),
            next_tow_s: frame.map(|f| f.next_tow_s),
            ephemeris: eph.is_some(),
            week: self.anchor.map(|(_, t)| t.week),
            toe_s: eph.as_ref().map(|e| e.eph.toe),
            transmit_time,
            measurement: None,
        };
        (row, eph)
    }
}

fn difference(a: GpsTime, b: GpsTime) -> f64 {
    (f64::from(a.week) - f64::from(b.week)) * WEEK + (a.sow - b.sow)
}

fn valid(row: &Channel, e: &CnavEphemeris, tx: GpsTime, min_cn0: f64) -> bool {
    let eph = &e.eph;
    let fresh = |t: f64| ((tx.sow - t + WEEK / 2.0).rem_euclid(WEEK) - WEEK / 2.0).abs() <= 7200.0;
    row.locked
        && row.cn0_dbhz >= min_cn0
        && row.cn0_dbhz.is_finite()
        && row.doppler_hz.abs() < 12_000.0
        && eph.prn == row.prn
        && eph.sv_health == 0
        && !eph.week_number_is_truncated
        && row.week == Some(eph.week_number)
        && fresh(eph.toe)
        && fresh(eph.toc)
        && (5000.0..5300.0).contains(&eph.sqrt_a)
        && (0.0..0.1).contains(&eph.eccentricity)
}

fn epoch(
    end: u64,
    mut channels: Vec<Channel>,
    data: &BTreeMap<u8, (CnavEphemeris, f64)>,
    pvt: &mut CnavPvt,
    config: CnavConfig,
    correction_s: f64,
) -> Epoch {
    let quality = config.quality;
    let mut ranges = Vec::new();
    let mut satellites = BTreeMap::new();
    let clock = &mut pvt.clock;
    let mut receiver_time = clock.and_then(|(sample, t)| {
        normalize_gps_time(t.week, t.sow + (end - sample) as f64 / FS + correction_s)
    });
    for row in &mut channels {
        let (Some(tx), Some((e, jitter))) = (row.transmit_time, data.get(&row.prn)) else {
            continue;
        };
        if !valid(row, e, tx, quality.min_range_cn0_dbhz) {
            continue;
        }
        let mut t = tx.sow;
        for _ in 0..2 {
            t = tx.sow - cnav_position(e, t).clock_correction_s;
        }
        let sat = cnav_position(e, t);
        if !sat.ecef.iter().all(|x| x.is_finite())
            || !(-0.01..=0.01).contains(&sat.clock_correction_s)
        {
            continue;
        }
        // Fix the arbitrary origin of the file's free-running receiver clock
        // once. The first SV's broadcast orbital radius supplies a scale only.
        // WLS estimates this common offset and removes it from GPS time.
        if clock.is_none() {
            receiver_time = normalize_gps_time(tx.week, t + e.eph.sqrt_a.powi(2) / C);
            *clock = receiver_time.map(|r| (end, r));
        }
        let Some(rx) = receiver_time else { continue };
        let travel = difference(rx, tx);
        if !(0.025..0.15).contains(&travel) {
            continue;
        }
        let pr = Pseudorange {
            prn: row.prn,
            pseudorange_m: travel * C,
            transmit_time_sow: t.rem_euclid(WEEK),
            receive_time_sow: rx.sow,
            cn0_db_hz: row.cn0_dbhz,
            doppler_hz: row.doppler_hz,
            tracking_jitter_chips: *jitter,
        };
        row.measurement = Some(pr);
        ranges.push(pr);
        // MT30 uploads can differ across satellites in the same epoch.
        satellites.insert(row.prn, (sat, &e.iono));
    }
    let enough_satellites = satellites.len() >= quality.min_fix_satellites;
    let output = pvt.solve(
        config,
        (end as f64 / FS + correction_s, L2),
        &ranges,
        channels.iter().map(|r| (r.prn, r.segment)),
        |input| solve_l2c_with_loops(input, &satellites, config),
        |p| velocity(p, &ranges, data, quality.max_velocity_residual_mps),
    );
    let solution = output.solution;
    let gps_time = solution.as_ref().and_then(|p| {
        let rx = receiver_time?;
        normalize_gps_time(rx.week, rx.sow - p.clock_bias_s)
    });
    let status = if solution.is_some() {
        "fix"
    } else if enough_satellites {
        "rejected"
    } else if !data.is_empty() {
        "insufficient"
    } else if channels.iter().any(|r| r.frame_start_sample.is_some()) {
        "cnav"
    } else {
        "tracking"
    };
    Epoch {
        sample: end,
        processed_samples: end,
        channels,
        status,
        receiver_time,
        gps_time,
        solution,
        velocity: output.velocity,
        candidates: output.candidates,
    }
}

fn velocity(
    p: &PvtSolution,
    ranges: &[Pseudorange],
    data: &BTreeMap<u8, (CnavEphemeris, f64)>,
    max_residual: f64,
) -> Option<VelocitySolution> {
    let observations: Vec<_> = ranges
        .iter()
        .filter(|r| p.used_prns.contains(&r.prn))
        .map(|r| {
            let e = &data[&r.prn].0;
            let t = r.transmit_time_sow;
            let sat = cnav_position(e, t);
            // Symmetric propagation differentiates all harmonics, rates and relativity.
            let before = cnav_position(e, t - 0.5);
            let after = cnav_position(e, t + 0.5);
            DopplerVelocityObservation {
                prn: r.prn,
                satellite_ecef: sat.ecef,
                line_of_sight: std::array::from_fn(|i| sat.ecef[i] - p.ecef[i]),
                satellite_velocity_mps: std::array::from_fn(|i| after.ecef[i] - before.ecef[i]),
                satellite_clock_drift_sps: after.clock_correction_s - before.clock_correction_s,
                doppler_hz: r.doppler_hz,
                cn0_db_hz: r.cn0_db_hz,
            }
        })
        .collect();
    let v = solve_at_wavelength(&observations, p.ecef, C / L2, RangeRateModel::L2c);
    (v.converged
        && v.clock_drift_mps.abs() < 3000.0
        && v.ecef_velocity_mps.iter().all(|x| x.abs() < 1000.0)
        && v.residuals_mps.iter().all(|x| x.abs() <= max_residual))
    .then_some(v)
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

//! Deterministic display fixture for the synchronized receiver views.
//!
//! Every epoch is flagged `simulated`. The diagnostics are not measurements, but they are
//! built from real sources so the views behave like a receiver would show them:
//! correlator amplitudes come from the circular autocorrelation of the actual GPS L1 C/A
//! PRN codes in `gnss-data`, the front-end block is a noisy Int8 capture of those same
//! codes, ECEF positions and UTC use the `gnss-core` coordinate and GPS time conversions,
//! and the event log is derived from the channel transitions in the fixture itself.
use crate::config::Settings;
use crate::receiver::{Epoch, Run};
use crate::telemetry::{
    AcqGrid, AcqRecord, Angles, Candidate, Channel, IqStats, NavDiag, NavGlobal, Position,
    SYMBOL_HISTORY, SatResidual, Satellite, Telemetry, TrackDiag,
};
use gnss_core::pvt::{gps_time_to_utc, lla_to_ecef};
use gnss_data::gps_l1ca::{CODE_LENGTH, PRN_CODES};
use rustfft::num_complex::Complex;
use std::f64::consts::TAU;
use std::sync::Arc;

const PRNS: [u8; 8] = [3, 7, 11, 16, 19, 22, 26, 31];
const STEP_MS: usize = 100;
const WEEK: u16 = 2447;
const WEEK_START_SOW: f64 = 172_800.0;
const SUBFRAME_SECONDS: f64 = 6.0;
const FRONT_END_SAMPLES: usize = 1_000;
const FRONT_END_RATE_HZ: f64 = 4_000_000.0;
const METERS_PER_DEGREE_LAT: f64 = 111_320.0;

pub fn settings() -> Settings {
    Settings {
        duration_ms: 12_000,
        pvt_output_rate_ms: STEP_MS as u64,
        enable_carrier_smoothing: true,
        enable_kalman: true,
        prn: 0,
        ..Settings::default()
    }
}

fn tracked(lane: usize, time: f64) -> bool {
    time >= 0.5 + lane as f64 * 0.16 && !(lane == 3 && (5.2..6.4).contains(&time))
}

fn start_time(lane: usize) -> f64 {
    0.5 + lane as f64 * 0.16
}

fn cn0(lane: usize, time: f64) -> f64 {
    33.0 + ((lane * 7) % 15) as f64 + 2.9 * (time * 0.7 + lane as f64 * 0.71).sin()
}

fn doppler(lane: usize, time: f64) -> f64 {
    -3_200.0 + lane as f64 * 970.0 + 90.0 * (time * 0.23 + lane as f64 * 0.71).cos()
}

/// Normalised circular autocorrelation of a PRN code one chip away from the peak.
fn autocorrelation_at_one_chip(prn: u8) -> f64 {
    let code = &PRN_CODES[usize::from(prn) - 1];
    let sum: i32 = (0..CODE_LENGTH)
        .map(|chip| i32::from(code[chip]) * i32::from(code[(chip + 1) % CODE_LENGTH]))
        .sum();
    f64::from(sum) / CODE_LENGTH as f64
}

/// Correlation magnitude at a code offset, interpolating between real integer-chip lags.
fn correlation(one_chip: f64, offset_chips: f64) -> f64 {
    let x = offset_chips.abs();
    if x < 1.0 {
        (1.0 - x) + x * one_chip
    } else {
        one_chip.abs()
    }
}

fn lcg(state: &mut u32) -> f64 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    f64::from(*state >> 8) / f64::from(1_u32 << 24)
}

fn acquisition_grid(record: &AcqRecord) -> Arc<AcqGrid> {
    let mut doppler_hz: Vec<_> = (-20..=20).map(|bin| (bin * 500) as f32).collect();
    doppler_hz.push(record.doppler_hz);
    doppler_hz.sort_by(f32::total_cmp);
    doppler_hz.dedup();
    let peak_row = doppler_hz.partition_point(|&hz| hz < record.doppler_hz);

    let mut code_chips: Vec<_> = (0..CODE_LENGTH)
        .step_by(4)
        .map(|chip| chip as f32)
        .collect();
    code_chips.extend(
        (-16..=16).map(|offset| {
            (record.code_phase + offset as f32 * 0.125).rem_euclid(CODE_LENGTH as f32)
        }),
    );
    code_chips.sort_by(f32::total_cmp);
    code_chips.dedup();
    let peak_col = code_chips.partition_point(|&chips| chips < record.code_phase);

    let code = &PRN_CODES[usize::from(record.prn) - 1];
    let correlation_at = |lag: usize| {
        let sum: i32 = code
            .iter()
            .enumerate()
            .map(|(index, &chip)| i32::from(chip) * i32::from(code[(index + lag) % CODE_LENGTH]))
            .sum();
        f64::from(sum) / CODE_LENGTH as f64
    };
    let code_power: Vec<_> = code_chips
        .iter()
        .map(|&phase| {
            let lag = f64::from(phase - record.code_phase).rem_euclid(CODE_LENGTH as f64);
            let whole = lag as usize;
            let fraction = lag.fract();
            let correlation = (1.0 - fraction) * correlation_at(whole)
                + fraction * correlation_at((whole + 1) % CODE_LENGTH);
            correlation * correlation
        })
        .collect();
    let mut seed = record.at_ms ^ (u32::from(record.prn) * 0x0101_0101);
    let mut power = Vec::with_capacity(doppler_hz.len() * code_chips.len());
    for (row, &hz) in doppler_hz.iter().enumerate() {
        // Each 1 ms coherent integration has this frequency response. The
        // accumulated signal power retains its sinc² shape across NAV signs.
        let x = std::f64::consts::PI * f64::from(hz - record.doppler_hz) / 1000.0;
        let sinc = if x == 0.0 { 1.0 } else { x.sin() / x };
        for (col, &code) in code_power.iter().enumerate() {
            let noise = (0..4).map(|_| lcg(&mut seed)).sum::<f64>() * 0.05 + 0.9;
            let value = if record.detected {
                let response = sinc * sinc * code;
                (1.0 - response) * noise + response * f64::from(record.peak_ratio)
            } else if (row, col) == (peak_row, peak_col) {
                f64::from(record.peak_ratio)
            } else {
                noise
            };
            power.push(value as f32);
        }
    }
    Arc::new(AcqGrid {
        prn: record.prn,
        at_ms: record.at_ms,
        doppler_hz,
        code_chips,
        power,
        peak_row,
        peak_col,
        simulated: true,
    })
}

/// One simulated 8-bit front-end block carrying every tracked PRN under receiver noise.
fn front_end(index: usize, carriers: &[(usize, f64, f64)]) -> Vec<Complex<f64>> {
    let mut state = 0x9e37_79b9_u32 ^ (index as u32).wrapping_mul(0x85eb_ca6b);
    (0..FRONT_END_SAMPLES)
        .map(|sample| {
            let time = sample as f64 / FRONT_END_RATE_HZ;
            let mut value = Complex::new(0.0, 0.0);
            for &(lane, amplitude, doppler_hz) in carriers {
                let code = &PRN_CODES[usize::from(PRNS[lane]) - 1];
                let chip = ((time * 1.023e6) as usize + lane * 131) % CODE_LENGTH;
                value +=
                    Complex::from_polar(amplitude * f64::from(code[chip]), TAU * doppler_hz * time);
            }
            let mut gaussian = || (0..4).map(|_| lcg(&mut state) - 0.5).sum::<f64>() * 38.0;
            // Small DC offsets and a 4 % quadrature gain error are typical of a cheap tuner.
            let re = (value.re + gaussian() + 1.6).round().clamp(-128.0, 127.0);
            let im = (0.96 * (value.im + gaussian()) - 0.9)
                .round()
                .clamp(-128.0, 127.0);
            Complex::new(re, im)
        })
        .collect()
}

/// Soft navigation symbols whose signs follow the real PRN chip sequence.
fn symbols(lane: usize, time: f64, snr: f64) -> Vec<i8> {
    let latest = (time * 50.0) as usize;
    let code = &PRN_CODES[usize::from(PRNS[lane]) - 1];
    (latest.saturating_sub(SYMBOL_HISTORY - 1)..=latest)
        .map(|bit| {
            let sign = f64::from(code[(bit * 37 + lane * 11) % CODE_LENGTH]);
            let jitter = 0.78 + 0.22 * ((bit * 13 + lane) % 7) as f64 / 6.0;
            (sign * jitter * (0.45 + 0.55 * snr) * 127.0).round() as i8
        })
        .collect()
}

fn metres_to_degrees(north_m: f64, east_m: f64, latitude_deg: f64) -> (f64, f64) {
    (
        north_m / METERS_PER_DEGREE_LAT,
        east_m / (METERS_PER_DEGREE_LAT * latitude_deg.to_radians().cos()),
    )
}

pub fn run() -> Run {
    let config = settings();
    let samples_per_ms = config.samples_per_ms();
    let measure = crate::receiver::signal_measurements(128.);
    let one_chip: Vec<_> = PRNS.map(autocorrelation_at_one_chip).to_vec();
    let steps = config.duration_ms / STEP_MS;
    let time_at = |index: usize| index as f64 * STEP_MS as f64 / 1_000.0;
    let mut previous_used = 0;
    let mut had_fix = false;
    let epochs = (0..steps)
        .map(|index| {
            let time = time_at(index);
            let before = (index > 0).then(|| time_at(index - 1));
            let mut events = Vec::new();
            let mut acquisitions = Vec::new();
            let mut tracks = Vec::new();
            let mut nav = Vec::new();
            let mut carriers = Vec::new();
            let satellites = PRNS
                .into_iter()
                .enumerate()
                .map(|(lane, prn)| {
                    let phase = lane as f64 * 0.71;
                    let is_tracked = tracked(lane, time);
                    let was_tracked = before.is_some_and(|before| tracked(lane, before));
                    let used = is_tracked && time >= 2.0 && lane != 6;
                    let level = cn0(lane, time);
                    let shift = doppler(lane, time);
                    let code_phase = (lane as f64 * 97.3 + time * 50.0).rem_euclid(1023.0);
                    if is_tracked && !was_tracked {
                        let reacquired = time > start_time(lane) + 0.2;
                        let ratio = 3.0 + (level - 33.0) / 5.0;
                        events.push(format!(
                            "{} G{prn:02} {shift:+.0} Hz {ratio:.1}×",
                            if reacquired { "REACQ" } else { "ACQ" }
                        ));
                        events.push(format!("TRK G{prn:02} locked"));
                        acquisitions.push(AcqRecord {
                            prn,
                            at_ms: (time * 1_000.0) as u32,
                            doppler_hz: shift as f32,
                            code_phase: code_phase as f32,
                            peak_ratio: ratio as f32,
                            detected: true,
                            scans: if reacquired { 3 } else { 1 + lane as u16 },
                        });
                    }
                    if !is_tracked && was_tracked {
                        events.push(format!("LOSS G{prn:02}"));
                    }
                    if is_tracked {
                        let wobble = 0.035 * (time * 1.3 + phase).sin();
                        let amplitude = 400.0 + 55.0 * (level - 33.0);
                        let spacing = 0.5;
                        let early = amplitude * correlation(one_chip[lane], spacing - wobble);
                        let late = amplitude * correlation(one_chip[lane], spacing + wobble);
                        let prompt = amplitude * correlation(one_chip[lane], wobble);
                        let angle = 0.1 * (time * 2.1 + phase).sin();
                        tracks.push(TrackDiag {
                            profile: None,
                            profile_limited: false,
                            prn,
                            prompt: [(prompt * angle.cos()) as f32, (prompt * angle.sin()) as f32],
                            early: early as f32,
                            late: late as f32,
                            code_phase_chips: code_phase as f32,
                            dll_error: wobble as f32,
                            pll_lock: (0.97 - 0.25 * angle.abs()).clamp(0.0, 1.0) as f32,
                            ms_in_bit: ((index * 7 + lane) % 20) as u8,
                        });
                        carriers.push((lane, 0.55 + 0.04 * (level - 33.0), shift));
                    }
                    let first_subframe = start_time(lane) + 1.2;
                    let boundaries = if time >= first_subframe {
                        ((time - first_subframe) / SUBFRAME_SECONDS).floor() as u32 + 1
                    } else {
                        0
                    };
                    let boundaries_before = before.map_or(0, |before| {
                        if before >= first_subframe {
                            ((before - first_subframe) / SUBFRAME_SECONDS).floor() as u32 + 1
                        } else {
                            0
                        }
                    });
                    let synced = time >= start_time(lane) + 1.0;
                    if is_tracked && synced && before.is_some_and(|b| b < start_time(lane) + 1.0) {
                        events.push(format!(
                            "NAV G{prn:02} bit sync {} ms",
                            (u32::from(prn) * 7) % 20
                        ));
                    }
                    if boundaries > boundaries_before {
                        let boundary =
                            first_subframe + f64::from(boundaries - 1) * SUBFRAME_SECONDS;
                        events.push(format!(
                            "NAV G{prn:02} SF{} TOW {}",
                            (boundaries as usize + lane) % 5 + 1,
                            (((WEEK_START_SOW + boundary) / SUBFRAME_SECONDS).floor() * 6.0) as u64
                        ));
                    }
                    if synced {
                        let boundary = first_subframe
                            + f64::from(boundaries.saturating_sub(1)) * SUBFRAME_SECONDS;
                        nav.push(NavDiag {
                            prn,
                            subframes: boundaries,
                            last_subframe: (boundaries > 0)
                                .then(|| (boundaries as usize + lane) % 5 + 1)
                                .map(|id| id as u8),
                            tow_sow: (boundaries > 0).then(|| {
                                ((WEEK_START_SOW + boundary) / SUBFRAME_SECONDS).floor() * 6.0
                            }),
                            age_ms: (boundaries > 0)
                                .then(|| ((time - boundary) * 1_000.0).round() as u32),
                            bit_sync: Some(((u32::from(prn) * 7) % 20) as u16),
                            ephemeris: None,
                            symbols: if is_tracked {
                                symbols(lane, time, ((level - 30.0) / 20.0).clamp(0.0, 1.0))
                            } else {
                                Vec::new()
                            },
                        });
                    }
                    Satellite {
                        prn,
                        channel: if is_tracked {
                            Channel::Healthy
                        } else if time < 2.0 {
                            Channel::Acquiring
                        } else {
                            Channel::Lost
                        },
                        cn0: is_tracked.then_some(level),
                        doppler: is_tracked.then_some(shift),
                        pseudorange: (is_tracked && time >= 2.0).then_some(
                            20_320_000.0
                                + lane as f64 * 818_000.0
                                + 184.0 * time / (lane + 1) as f64,
                        ),
                        angles: (is_tracked && time >= 2.0).then_some(Angles {
                            azimuth_deg: (18.0
                                + lane as f64 * 47.9
                                + (time * 0.34 + phase).sin() * 7.0)
                                .rem_euclid(360.0),
                            elevation_deg: 13.0
                                + ((lane * 23) % 71) as f64
                                + 3.0 * (time * 0.42 + phase).cos(),
                            used,
                        }),
                    }
                })
                .collect::<Vec<_>>();
            if index == 0 {
                // Searched but empty: the receiver scanned these PRNs and found nothing.
                for (prn, ratio) in [(1, 1.31), (5, 1.78), (9, 1.52)] {
                    acquisitions.push(AcqRecord {
                        prn,
                        at_ms: 0,
                        // Best noise peak of an empty search, as the real scanner also reports.
                        doppler_hz: (f32::from(prn) * 733.0) % 9_000.0 - 4_500.0,
                        code_phase: (f32::from(prn) * 211.0) % 1023.0,
                        peak_ratio: ratio,
                        detected: false,
                        scans: 4,
                    });
                }
            }
            let used = satellites
                .iter()
                .filter(|sat| sat.angles.is_some_and(|angles| angles.used))
                .count();
            let fix = time >= 2.0;
            let latitude = 40.001_71 + time * 0.000_013;
            let longitude = 116.326_08 + time * 0.000_008;
            let altitude = 49.8 + (time * 0.58).sin() * 2.9;
            let (jitter_lat, jitter_lon) = metres_to_degrees(
                0.8 * (time * 5.3).sin() + 0.4 * (time * 11.0).cos(),
                0.7 * (time * 4.1 + 1.0).sin() - 0.3 * (time * 9.0).sin(),
                latitude,
            );
            let (latitude, longitude) = (latitude + jitter_lat, longitude + jitter_lon);
            if fix && (!had_fix || used != previous_used) {
                events.push(format!("FIX Simulated {used} sats"));
            }
            had_fix |= fix;
            previous_used = used;
            let pdop = 1.72 + (time * 0.51).sin() * 0.17;
            let position = fix.then(|| {
                let sow = WEEK_START_SOW + time;
                Position {
                    kind: "Simulated".into(),
                    latitude_deg: latitude,
                    longitude_deg: longitude,
                    altitude_m: altitude,
                    speed_mps: Some(1.48 + (time * 0.6).sin() * 0.22),
                    pdop: Some(pdop),
                    used,
                    gps_week: Some(WEEK),
                    gps_time: Some(sow),
                    ecef: Some(lla_to_ecef([
                        latitude.to_radians(),
                        longitude.to_radians(),
                        altitude,
                    ])),
                    hdop: Some(pdop * 0.62),
                    vdop: Some((pdop * pdop * (1.0 - 0.62 * 0.62)).sqrt()),
                    horizontal_sigma_m: Some(1.1 * pdop * 0.62),
                    vertical_sigma_m: Some(1.1 * (pdop * pdop * (1.0 - 0.62 * 0.62)).sqrt()),
                    residual_rms_m: Some(1.9 + 0.5 * (time * 0.8).sin().abs()),
                    clock_bias_s: Some(1.8e-4 + time * 2.0e-9),
                    age_ms: Some(0),
                    utc: gps_time_to_utc(WEEK, sow).map(|(_, utc)| {
                        format!(
                            "{:04}-{:02}-{:02} {:02}:{:02}:{:06.3}",
                            utc.year, utc.month, utc.day, utc.hour, utc.minute, utc.second
                        )
                    }),
                }
            });
            let residuals = if fix {
                satellites
                    .iter()
                    .enumerate()
                    .filter_map(|(lane, sat)| {
                        let angles = sat.angles?;
                        let sigma = 0.8 + 3.2 / angles.elevation_deg.to_radians().sin().max(0.2);
                        let residual = if angles.used {
                            2.2 * (time * 0.9 + lane as f64 * 2.1).sin()
                        } else {
                            27.0 + 3.0 * (time * 0.4).sin()
                        };
                        Some(SatResidual {
                            prn: sat.prn,
                            residual_m: residual as f32,
                            standardized: (residual / sigma) as f32,
                            sigma_m: sigma as f32,
                            used: angles.used,
                            excluded: !angles.used,
                        })
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let candidates = if fix {
                let kalman_ready = time >= 3.0;
                [
                    ("Raw", 1.9, 1.0),
                    ("Smoothed", 0.95, 2.0),
                    ("Kalman", 0.0, 3.0),
                ]
                .into_iter()
                .map(|(kind, spread, seed)| {
                    let usable = kind != "Kalman" || kalman_ready;
                    let selected = kind == if kalman_ready { "Kalman" } else { "Smoothed" };
                    if let Some(p) = position.as_ref().filter(|_| selected) {
                        return Candidate {
                            kind: kind.into(),
                            selected,
                            status: "Selected".into(),
                            converged: true,
                            ecef: p.ecef,
                            geodetic: Some([p.latitude_deg, p.longitude_deg, p.altitude_m]),
                            clock_bias_s: p.clock_bias_s,
                            speed_mps: p.speed_mps,
                            pdop: p.pdop,
                            used: p.used,
                            residual_rms_m: p.residual_rms_m,
                        };
                    }
                    let (d_lat, d_lon) = metres_to_degrees(
                        spread * (time * (4.0 + seed)).sin(),
                        spread * 0.8 * (time * (3.0 + seed) + seed).cos(),
                        latitude,
                    );
                    let height = altitude + spread * 1.6 * (time * 2.5 + seed).sin();
                    let geodetic = usable.then_some([latitude + d_lat, longitude + d_lon, height]);
                    Candidate {
                        kind: kind.into(),
                        selected,
                        status: if usable { "Available" } else { "Not converged" }.into(),
                        converged: usable,
                        ecef: geodetic.map(|[lat, lon, h]| {
                            lla_to_ecef([lat.to_radians(), lon.to_radians(), h])
                        }),
                        geodetic,
                        clock_bias_s: usable.then_some(1.8e-4 + time * 2.0e-9 + seed * 1.0e-9),
                        speed_mps: usable.then_some(1.48 + spread * 0.05),
                        pdop: usable.then_some(pdop),
                        used,
                        residual_rms_m: usable.then_some(1.9 + spread * 0.3),
                    }
                })
                .collect()
            } else {
                Vec::new()
            };
            let block = front_end(index, &carriers);
            let iq = IqStats::measure(&block, gnss_core::io::IqFormat::Int8);
            let (rms_dbfs, spectrum_dbfs) = measure(&block);
            let acq_grids = acquisitions.iter().map(acquisition_grid).collect();
            Epoch {
                start_sample: index * STEP_MS * samples_per_ms,
                samples: STEP_MS * samples_per_ms,
                rms_dbfs,
                spectrum_dbfs,
                telemetry: Telemetry {
                    satellites,
                    position,
                    events,
                    simulated: true,
                    iq,
                    tracks,
                    acquisitions,
                    acq_grids,
                    nav,
                    nav_global: Some(NavGlobal {
                        ionosphere: false,
                        ionosphere_source: None,
                        rinex_source: None,
                        ephemerides: 0,
                    }),
                    residuals,
                    candidates,
                    pvt_age_ms: fix.then_some(0),
                },
            }
        })
        .collect();
    Run {
        epochs,
        ..Run::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telemetry::{event_kind, event_prn};

    #[test]
    fn overview_and_diagnostics_agree_on_all_simulated_epochs() {
        for e in run().epochs {
            assert!(
                e.spectrum_dbfs
                    .is_some_and(|bins| bins.len() == 256 && bins.iter().all(|x| x.is_finite()))
            );
            if let Some(p) = e.telemetry.position {
                let c = e.telemetry.candidates.iter().find(|v| v.selected).unwrap();
                assert_eq!(p.ecef, c.ecef);
                assert_eq!(p.residual_rms_m, c.residual_rms_m);
                assert_eq!(p.speed_mps, c.speed_mps);
            }
        }
    }
    #[test]
    fn elapsed_time_resolves_to_one_navigation_snapshot() {
        let run = run();
        let settings = settings();
        assert_eq!(run.duration_ms(settings), 12_000);
        assert_eq!(
            run.epoch_ms(run.index_at_ms(5_799, settings), settings),
            5_700
        );
        let at = |ms| &run.epochs[run.index_at_ms(ms, settings)].telemetry;
        assert!(at(1_500).position.is_none());
        assert!(at(4_000).position.is_some());
        assert!(at(4_000).satellites[3].pseudorange.is_some());
        let lost = &at(5_700).satellites[3];
        assert_eq!(lost.channel, Channel::Lost);
        assert!(lost.cn0.is_none() && lost.angles.is_none() && lost.pseudorange.is_none());
        assert!(at(6_500).satellites[3].angles.is_some());
    }

    #[test]
    fn every_epoch_is_flagged_as_simulated() {
        let run = run();
        assert!(run.epochs.iter().all(|epoch| epoch.telemetry.simulated));
    }

    #[test]
    fn events_record_only_what_happens() {
        let run = run();
        let events = |index: usize| &run.epochs[index].telemetry.events;
        assert!(events(1).is_empty() && events(30).is_empty());
        let first = events(5);
        assert!(first[0].starts_with("ACQ G03 -3") && first[0].ends_with('×'));
        assert_eq!(first[1], "TRK G03 locked");
        assert_eq!(events(52).as_slice(), ["LOSS G16", "FIX Simulated 6 sats"]);
        let back = events(64);
        assert_eq!(event_kind(&back[0]), "REACQ");
        assert_eq!(event_prn(&back[0]), Some(16));
        assert!(
            events(20)
                .iter()
                .any(|event| event == "FIX Simulated 7 sats")
        );
        assert!(events(53).is_empty());
        assert_eq!(back.last().unwrap(), "FIX Simulated 7 sats");
        let kinds: Vec<_> = run
            .epochs
            .iter()
            .flat_map(|epoch| &epoch.telemetry.events)
            .map(|event| event_kind(event))
            .collect();
        for expected in ["ACQ", "TRK", "NAV", "LOSS", "FIX", "REACQ"] {
            assert!(kinds.contains(&expected), "{expected} missing");
        }
    }

    #[test]
    fn lost_channel_has_no_diagnostics_or_geometry() {
        let run = run();
        let during = &run.epochs[55].telemetry;
        assert!(during.tracks.iter().all(|track| track.prn != 16));
        assert!(during.residuals.iter().all(|residual| residual.prn != 16));
        assert!(
            during
                .nav
                .iter()
                .all(|nav| nav.prn != 16 || nav.symbols.is_empty())
        );
        assert_eq!(during.satellites[3].angles.map(|angles| angles.used), None);
        let after = &run.epochs[70].telemetry;
        assert!(after.tracks.iter().any(|track| track.prn == 16));
    }

    #[test]
    fn correlators_follow_the_prn_autocorrelation_triangle() {
        let run = run();
        for epoch in &run.epochs[10..] {
            for track in &epoch.telemetry.tracks {
                let prompt = f64::from(track.prompt[0]).hypot(f64::from(track.prompt[1]));
                assert!(prompt > f64::from(track.early) && prompt > f64::from(track.late));
                let imbalance = f64::from(track.early - track.late);
                // The arm nearer the prompt is stronger: the sign of E-L follows the DLL error.
                assert_eq!(imbalance.signum(), f64::from(track.dll_error).signum());
                assert!((0.0..=1.0).contains(&track.pll_lock));
            }
        }
        let one_chip = autocorrelation_at_one_chip(3);
        assert!(one_chip.abs() < 0.1);
        assert_eq!(correlation(one_chip, 0.0), 1.0);
        assert!((correlation(0.0, 0.5) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn front_end_is_noisy_int8_with_the_configured_defects() {
        let run = run();
        let stats: Vec<_> = run
            .epochs
            .iter()
            .map(|epoch| epoch.telemetry.iq.as_ref().unwrap())
            .collect();
        let mean_rms = stats.iter().map(|iq| iq.rms_i).sum::<f32>() / stats.len() as f32;
        assert!((0.1..0.25).contains(&mean_rms), "{mean_rms}");
        let mean_i = stats.iter().map(|iq| iq.mean_i).sum::<f32>() / stats.len() as f32;
        let mean_q = stats.iter().map(|iq| iq.mean_q).sum::<f32>() / stats.len() as f32;
        assert!(mean_i > 0.0 && mean_q < 0.0);
        let imbalance = stats
            .iter()
            .filter_map(|iq| iq.gain_imbalance_db())
            .sum::<f32>()
            / stats.len() as f32;
        assert!((0.1..0.7).contains(&imbalance), "{imbalance}");
        assert!(stats.iter().all(|iq| iq.clipped == 0.0));
    }

    #[test]
    fn positions_candidates_and_age_are_consistent() {
        let run = run();
        let early = &run.epochs[10].telemetry;
        assert!(early.position.is_none() && early.candidates.is_empty());
        assert!(early.pvt_age_ms.is_none());
        let at_two = &run.epochs[25].telemetry;
        assert_eq!(at_two.candidates.len(), 3);
        let kalman = at_two
            .candidates
            .iter()
            .find(|c| c.kind == "Kalman")
            .unwrap();
        assert!(!kalman.converged && kalman.geodetic.is_none() && kalman.ecef.is_none());
        assert!(
            at_two
                .candidates
                .iter()
                .any(|c| c.kind == "Smoothed" && c.selected)
        );
        let late = &run.epochs[80].telemetry;
        assert_eq!(late.candidates.iter().filter(|c| c.selected).count(), 1);
        assert!(
            late.candidates
                .iter()
                .any(|c| c.kind == "Kalman" && c.selected)
        );
        let fix = late.position.as_ref().unwrap();
        assert_eq!(fix.age_ms, Some(0));
        let back = gnss_core::pvt::ecef_to_lla(fix.ecef.unwrap());
        assert!((back[0].to_degrees() - fix.latitude_deg).abs() < 1e-8);
        assert!(fix.utc.as_deref().unwrap().starts_with("20"));
        assert!(late.residuals.iter().any(|r| r.excluded));
    }

    #[test]
    fn acquisition_log_contains_misses_and_hits() {
        let run = run();
        let all: Vec<_> = run
            .epochs
            .iter()
            .flat_map(|epoch| &epoch.telemetry.acquisitions)
            .collect();
        assert!(all.iter().any(|record| !record.detected && record.prn == 5));
        assert_eq!(
            all.iter()
                .filter(|record| record.detected && record.prn == 16)
                .count(),
            2
        );
    }

    #[test]
    fn first_four_seconds_have_deterministic_acquisition_grids_for_all_demo_prns() {
        let run = run();
        let mut detected = Vec::new();
        for epoch in run.epochs.iter().take(4_000 / STEP_MS) {
            let telemetry = &epoch.telemetry;
            assert_eq!(telemetry.acquisitions.len(), telemetry.acq_grids.len());
            for (record, grid) in telemetry.acquisitions.iter().zip(&telemetry.acq_grids) {
                assert!(grid.simulated && grid.matches(record));
                assert_eq!(grid, &acquisition_grid(record));
                let peak = grid.power[grid.peak_row * grid.code_chips.len() + grid.peak_col];
                assert_eq!(peak, record.peak_ratio);
                assert!(grid.power.iter().all(|&value| value > 0.0 && value <= peak));
                if record.detected {
                    detected.push(record.prn);
                }
            }
        }
        assert_eq!(detected, PRNS);
    }
}

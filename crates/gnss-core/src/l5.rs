//! GPS L5 I5 data and Q5 pilot, IS-GPS-705J §§3,20. Absolute complex samples.
pub mod archive;
pub use crate::nav::cnav::L5HealthPolicy as HealthPolicy;
mod position;
mod search;
mod track;
use crate::{
    acquisition::{CnavSearch, L5_SEARCH},
    nav::cnav::Frame,
    receiver::{CnavConfig, CnavQuality},
    signal::SignalId,
};
use num_complex::Complex32 as Z;
use rayon::prelude::*;
pub use search::{search, Peak};
use std::{
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

pub const FS: u64 = 30_690_000;
const MS: usize = 30_690;
const RF: f64 = 1_176_450_000.;
pub const NH20: [i8; 20] = [
    1, 1, 1, 1, 1, -1, 1, 1, -1, -1, 1, -1, 1, -1, 1, 1, -1, -1, -1, 1,
];
pub const NH10: [i8; 10] = [1, 1, 1, 1, -1, -1, 1, -1, 1, -1];

/// Table 3-Ia. Both shift registers start with thirteen ones; XA omits chip 8191.
pub fn code(signal: SignalId, prn: u8) -> Option<Vec<i8>> {
    const I: [usize; 32] = [
        266, 365, 804, 1138, 1509, 1559, 1756, 2084, 2170, 2303, 2527, 2687, 2930, 3471, 3940,
        4132, 4332, 4924, 5343, 5443, 5641, 5816, 5898, 5918, 5955, 6243, 6345, 6477, 6518, 6875,
        7168, 7187,
    ];
    const Q: [usize; 32] = [
        1701, 323, 5292, 2020, 5429, 7136, 1041, 5947, 4315, 148, 535, 1939, 5206, 5910, 3595,
        5135, 6082, 6990, 3546, 1523, 4548, 4484, 1893, 3961, 7106, 5299, 4660, 276, 4389, 3783,
        1591, 1601,
    ];
    let table = match signal {
        SignalId::GpsL5I => I,
        SignalId::GpsL5Q => Q,
        _ => return None,
    };
    let advance = *table.get(prn.checked_sub(1)? as usize)?;
    fn seq(n: usize, taps: &[usize]) -> Vec<i8> {
        let mut v = vec![1; 13];
        for i in 0..n - 13 {
            v.push(taps.iter().fold(0, |b, k| b ^ v[i + k]));
        }
        v
    }
    let xa = seq(8190, &[0, 1, 3, 4]);
    let xb = seq(8191, &[0, 1, 5, 6, 7, 9, 10, 12]);
    Some(
        (0..10230)
            .map(|i| 1 - 2 * (xa[i % 8190] ^ xb[(i + advance) % 8191]))
            .collect(),
    )
}

#[derive(Clone, Debug)]
pub struct Channel {
    pub prn: u8,
    pub segment: u64,
    pub sample: f64,
    pub doppler_hz: f64,
    pub cn0_dbhz: f64,
    pub nh20: u8,
    pub coherent: f64,
    pub soft: f64,
    pub symbols: u64,
    pub frames: u64,
    /// Last decoded L5 broadcast flag, independent of the ranging policy.
    pub health: Option<bool>,
    /// L1 flag from that same I5 MT10, with no external L1 input.
    pub l1_health: Option<bool>,
    pub ephemeris: bool,
    pub last: Option<(u8, u32)>,
    pub code_time: Option<crate::pvt::GpsTime>,
    pub pseudorange_m: Option<f64>,
    pub toe_s: Option<f64>,
    pub frame_start: Option<f64>,
}
#[derive(Clone, Debug)]
pub enum Event {
    Search {
        sample: u64,
        peak: Peak,
    },
    Lock {
        sample: u64,
        prn: u8,
        segment: u64,
    },
    Loss {
        sample: u64,
        prn: u8,
    },
    Symbol {
        sample: f64,
        prn: u8,
        segment: u64,
        soft: f64,
    },
    Frame(Box<Frame>),
    Prompt(Channel),
}
#[derive(Clone, Debug)]
pub struct Epoch {
    pub sample: u64,
    pub channels: Vec<Channel>,
    pub events: Vec<Event>,
    pub solution: Option<crate::pvt::PvtSolution>,
    pub gps_time: Option<crate::pvt::GpsTime>,
    pub receiver_time: Option<crate::pvt::GpsTime>,
    pub velocity: Option<crate::pvt::VelocitySolution>,
}

const RELATIVE_FLOOR: f64 = 0.01; // 20 dB in linear peak/mean power

fn floor(peaks: &[Peak], minimum: f64) -> f64 {
    peaks
        .iter()
        .map(|p| p.ratio * RELATIVE_FLOOR)
        .fold(minimum, f64::max)
}

// PCPS normalizes each peak by the mean of MS nonnegative powers. Even
// if all power were in one cell, an omitted reference could have a ratio
// of at most MS. Equality with the resulting guard still admits the peak.
fn needs_retry_references(ratios: impl IntoIterator<Item = f64>) -> bool {
    ratios
        .into_iter()
        .any(|ratio| ratio < MS as f64 * RELATIVE_FLOOR)
}

#[test]
fn retry_references_at_the_strongest_possible_guard() {
    let guard = floor(
        &[Peak {
            ratio: MS as f64,
            ..Peak::default()
        }],
        L5_SEARCH.defaults.min_peak_ratio,
    );
    assert!(!needs_retry_references([]));
    assert!(!needs_retry_references([guard, guard.next_up()]));
    assert!(needs_retry_references([guard, guard.next_down()]));
}

// A cross-correlation can carry the correct NH modulation. Retain the raw
// 20 dB guard, but give blocked PRNs another PCPS + NH trial after removing
// a verified dominant source. Limit work to one cancellation per search.
fn acquire(
    window: &[Z],
    start: u64,
    config: CnavConfig,
    peaks: &[Peak],
    pending: &[u8],
    arcs: &[u64; 33],
    policy: HealthPolicy,
) -> Vec<(Peak, track::Track)> {
    let threshold = floor(peaks, config.search.min_peak_ratio);
    let mut admitted: Vec<_> = peaks
        .par_iter()
        .filter(|p| pending.contains(&p.prn) && p.ratio >= threshold)
        .filter_map(|&p| {
            track::Track::acquire(window, start, p, arcs[p.prn as usize], policy).map(|t| (p, t))
        })
        .collect();
    if threshold <= config.search.min_peak_ratio || window.len() < 184 * MS {
        return admitted;
    }
    let blocked: Vec<_> = peaks
        .iter()
        .filter(|p| pending.contains(&p.prn) && p.ratio < threshold)
        .map(|p| p.prn)
        .collect();
    if blocked.is_empty() {
        return admitted;
    }
    let strong = *peaks
        .iter()
        .max_by(|a, b| a.ratio.total_cmp(&b.ratio))
        .unwrap();
    // Reuse an admitted seed. A reference-only PRN must pass the same
    // fresh NH test, without touching its running state or creating events.
    let reference;
    let source = if pending.contains(&strong.prn) {
        admitted
            .iter()
            .find(|(p, _)| p.prn == strong.prn)
            .map(|(_, t)| t)
    } else {
        reference = track::Track::acquire(window, start, strong, 0, policy);
        reference.as_ref()
    };
    let Some(source) = source else {
        return admitted;
    };
    let mut residual = window[..122 * MS].to_vec();
    source.subtract(&mut residual, strong.delay, 0);
    // A noiseless single source leaves only roundoff. Do not normalize that
    // residue into a second, arbitrarily strong acquisition.
    let energy = |v: &[Z]| {
        v[..config.integration_ms as usize * MS]
            .iter()
            .map(|z| z.norm_sqr() as f64)
            .sum::<f64>()
    };
    let fraction = energy(&residual) / energy(window);
    if fraction < 1. / (20 * MS) as f64 {
        return admitted;
    }
    // For sparse retries, every omitted PRN can only raise the guard. Test
    // the candidates first. A failed NH or raw check cannot be rescued by
    // adding more references. Keep the single full search for dense sweeps.
    let sparse = blocked.len() < 16;
    let clean = if sparse {
        search::within(&residual, &blocked, config)
    } else {
        search::within(&residual, &(1..=32).collect::<Vec<_>>(), config)
    };
    let limit = floor(&clean, config.search.min_peak_ratio);
    let confirmation = &window[120 * MS..window.len().min(185 * MS)];
    let mut recovered: Vec<_> = clean
        .par_iter()
        .filter(|p| blocked.contains(&p.prn) && p.ratio >= limit)
        .filter_map(|&p| {
            let t = track::Track::acquire(&residual, start, p, arcs[p.prn as usize], policy)?;
            t.confirms(confirmation, p.delay).then_some((p, t))
        })
        .collect();
    if sparse && needs_retry_references(recovered.iter().map(|(p, _)| p.ratio)) {
        // Include admitted sources and subtraction leakage before any Lock.
        let references: Vec<_> = (1..=32).filter(|p| !blocked.contains(p)).collect();
        let guard = floor(&search::within(&residual, &references, config), limit);
        recovered.retain(|(p, _)| p.ratio >= guard);
    }
    // Another pilot can supply the same cross-code peak in both the residual
    // and the untouched confirmation interval. Within the 20 ms coherent
    // main lobe, require independent evidence after projecting that pilot out.
    // Never veto merely because two real signals share Doppler or NH.
    if !recovered.is_empty() {
        let mut projected = false;
        for &p in peaks.iter().filter(|p| p.ratio >= threshold) {
            let fresh;
            let reference = if let Some((_, t)) = admitted.iter().find(|(a, _)| a.prn == p.prn) {
                t
            } else if p.prn == strong.prn {
                source
            } else {
                fresh = track::Track::acquire(window, start, p, 0, policy);
                let Some(t) = fresh.as_ref() else { continue };
                t
            };
            if recovered
                .iter()
                .any(|(_, t)| (t.row.doppler_hz - reference.row.doppler_hz).abs() <= 1000. / 20.)
            {
                if !projected {
                    residual.clear();
                    residual.extend_from_slice(confirmation);
                    projected = true;
                }
                reference.subtract(&mut residual, p.delay, 120);
            }
        }
        if projected {
            recovered.retain(|(p, t)| t.confirms(&residual, p.delay));
        }
        admitted.extend(recovered);
    }
    admitted
}

/// A bounded receiver. Each callback owns only the events since its predecessor.
/// Input reads are independent of the fixed 200 ms publication clock.
pub fn process(
    input: impl Read,
    cancel: &AtomicBool,
    emit: impl FnMut(Epoch) -> io::Result<()>,
) -> io::Result<u64> {
    process_with_search(input, L5_SEARCH.defaults, cancel, emit)
}

fn blind_sweep(start: u64, no_locks: bool, config: CnavSearch) -> bool {
    no_locks || start.is_multiple_of(u64::from(config.rescan_ms) * MS as u64)
}

#[test]
fn configured_sweeps_keep_the_empty_receiver_fallback_and_relative_floor() {
    let config = CnavSearch {
        rescan_ms: 2_000,
        min_peak_ratio: 8.,
        ..L5_SEARCH.defaults
    };
    assert!(blind_sweep(0, false, config));
    assert!(blind_sweep(FS, true, config));
    assert!(blind_sweep(FS * 2, false, config));
    assert!(!blind_sweep(FS * 5, false, config));
    assert!(blind_sweep(FS * 5, false, L5_SEARCH.defaults));
    assert_eq!(floor(&[], config.min_peak_ratio), 8.);
    assert_eq!(
        floor(
            &[Peak {
                ratio: 900.,
                ..Peak::default()
            }],
            config.min_peak_ratio
        ),
        9.
    );
}

/// Configure blind acquisition. Lost channels and a receiver with no locks
/// still retry every second. All searches share the same grid and power floor.
pub fn process_with_search(
    input: impl Read,
    config: CnavSearch,
    cancel: &AtomicBool,
    emit: impl FnMut(Epoch) -> io::Result<()>,
) -> io::Result<u64> {
    process_with_policy(input, config, HealthPolicy::Strict, cancel, emit)
}

/// Process a complete recording with a fixed MT10 health policy. Every new
/// tracking segment must collect its own navigation data before ranging.
pub fn process_with_policy(
    input: impl Read,
    config: CnavSearch,
    policy: HealthPolicy,
    cancel: &AtomicBool,
    emit: impl FnMut(Epoch) -> io::Result<()>,
) -> io::Result<u64> {
    process_configured(input, config, CnavQuality::default(), policy, cancel, emit)
}

/// Apply per-run quality limits without changing acquisition confirmation or MT10.
pub fn process_configured(
    input: impl Read,
    config: CnavSearch,
    quality: CnavQuality,
    policy: HealthPolicy,
    cancel: &AtomicBool,
    emit: impl FnMut(Epoch) -> io::Result<()>,
) -> io::Result<u64> {
    process_with_config(
        input,
        CnavConfig {
            search: config,
            quality,
            ..CnavConfig::l5()
        },
        policy,
        cancel,
        emit,
    )
}

/// A selected satellite limits admissions and output. Reference-only searches
/// still cover all 32 PRNs to reject leakage from a stronger pilot.
pub fn process_with_config(
    input: impl Read,
    config: CnavConfig,
    policy: HealthPolicy,
    cancel: &AtomicBool,
    mut emit: impl FnMut(Epoch) -> io::Result<()>,
) -> io::Result<u64> {
    config.validate_l5().map_err(CnavConfig::invalid)?;
    let mut input = input.take(config.sample_limit(FS).saturating_mul(2));
    let step = MS * 200;
    let mut bytes = vec![0; step * 2];
    // Reuse the entire publication buffer. Convert disjoint IQ ranges in
    // parallel while leaving the preceding tracking overlap untouched.
    let mut buffer = vec![Z::default(); step + MS * 22];
    let mut keep = 0;
    let mut tracks: Vec<track::Track> = vec![];
    let mut arcs = [0u64; 33];
    let mut retry_at = [0u64; 33];
    let mut end = 0u64;
    let mut base = 0;
    let mut clock = None;
    loop {
        let mut count = 0;
        while count < bytes.len() {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let n = input.read(&mut bytes[count..])?;
            if n == 0 {
                break;
            }
            count += n;
        }
        if count % 2 != 0 || (count == 0 && end == 0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected complete L5 IQ pairs",
            ));
        }
        if count == 0 {
            break;
        }
        let start = end;
        end += count as u64 / 2;
        let iq = &mut buffer[..keep + count / 2];
        iq[keep..]
            .par_chunks_mut(MS)
            .zip(bytes[..count].par_chunks(2 * MS))
            .for_each(|(dst, src)| {
                for (z, p) in dst.iter_mut().zip(src.as_chunks::<2>().0) {
                    *z = Z::new(p[0] as i8 as f32, p[1] as i8 as f32);
                }
            });
        let mut events = vec![];
        if start.is_multiple_of(FS) {
            let sweep = blind_sweep(start, tracks.is_empty(), config.search);
            let missing = |p: u8| !tracks.iter().any(|t| t.row.prn == p);
            let pending: Vec<_> = (1..=32)
                .filter(|&p| {
                    config.selects(p)
                        && missing(p)
                        && (sweep || arcs[p as usize] > 0)
                        && start >= retry_at[p as usize]
                })
                .collect();
            let window = &iq[(start - base) as usize..];
            // Always include active PRNs alongside retries. A previously
            // unseen interferer can rise between blind sweeps, so complete
            // the reference set before applying either nomination gate.
            let initial: Vec<_> = (1..=32)
                .filter(|&p| !pending.is_empty() && (sweep || arcs[p as usize] > 0))
                .collect();
            let mut peaks = search::within(window, &initial, config);
            if !sweep
                && peaks
                    .iter()
                    .any(|p| p.ratio >= config.search.min_peak_ratio)
            {
                let references: Vec<_> = (1..=32).filter(|p| !initial.contains(p)).collect();
                peaks.extend(search::within(window, &references, config));
            }
            if cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let mut admitted = acquire(window, start, config, &peaks, &pending, &arcs, policy);
            for &prn in &pending {
                if arcs[prn as usize] > 0 {
                    retry_at[prn as usize] = start + u64::from(config.retry_ms) * MS as u64;
                }
            }
            for peak in peaks {
                if !pending.contains(&peak.prn) {
                    continue;
                }
                events.push(Event::Search {
                    sample: start,
                    peak,
                });
                let segment = &mut arcs[peak.prn as usize];
                // Search records the original PCPS result. Lock reports the
                // confirmed delay, which may come from the residual search.
                if let Some(i) = admitted.iter().position(|(p, _)| p.prn == peak.prn) {
                    let (seed, t) = admitted.swap_remove(i);
                    events.push(Event::Lock {
                        sample: start + seed.delay as u64,
                        prn: peak.prn,
                        segment: *segment,
                    });
                    tracks.push(t);
                    retry_at[peak.prn as usize] = 0;
                    *segment += 1;
                }
            }
            tracks.sort_by_key(|t| t.row.prn);
        }
        let updates: Vec<_> = tracks
            .par_iter_mut()
            .map(|t| t.run(iq, base, end, &config))
            .collect();
        for v in updates {
            events.extend(v);
        }
        tracks.retain(|t| !t.lost);
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        emit(position::epoch(
            end, &tracks, events, &mut clock, policy, config,
        ))?;
        keep = iq.len().min(22 * MS);
        let offset = iq.len() - keep;
        iq.copy_within(offset.., 0);
        base = end - keep as u64;
        if count < bytes.len() {
            break;
        }
    }
    Ok(end)
}

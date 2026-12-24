//! Single-channel GPS L2C CM file preview. No CL synchronization, NAV or PVT.
//! Input is signed interleaved I,Q at 10.23 Msps, complex baseband. Times are
//! absolute complex-sample indices, including across losses and file chunks.
mod code;
pub mod multi;
mod search;
mod tracking;

use crate::signal::{SignalId, SignalKey};
use std::io::{self, Read};
use std::ops::Range;
use std::path::Path;
use tracking::Tracker;

pub const SAMPLE_RATE: u64 = 10_230_000;
const SPEC: crate::signal::SignalSpec = SignalId::GpsL2Cm.spec();
const PERIOD: usize = (SPEC.period_ms as u64 * SAMPLE_RATE / 1000) as usize;
const CHIP: usize = (SAMPLE_RATE / SPEC.code_rate_hz as u64) as usize;
const _: () =
    assert!(SPEC.symbol_ms == SPEC.period_ms && PERIOD == CHIP * SPEC.code_length as usize);

#[derive(Clone, Debug)]
pub struct Config {
    pub prn: u8,
    /// Read granularity, 1..=1048576 complex samples. Does not change DSP boundaries.
    pub chunk_samples: usize,
    /// Optional fault injection only: blank IQ in this absolute half-open interval.
    pub interruption: Option<Range<u64>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            prn: 28,
            chunk_samples: 65536,
            interruption: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Searching,
    PullIn,
    Locked,
    Weak,
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventKind {
    Acquired,
    Locked,
    Lost,
    TrialFailed,
    /// A candidate after a confirmed loss. Wait for Locked before counting recovery.
    Reacquired,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub kind: EventKind,
    /// Absolute code origin, not when the result becomes knowable.
    pub sample: u64,
    /// Exclusive end of required IQ, including lookahead but not chunk read-ahead.
    pub decision_sample_exclusive: u64,
    pub doppler_hz: f64,
    pub delay_samples: u32,
    pub ratio: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Epoch {
    pub sample: u64,
    pub delay_samples: u32,
    pub doppler_hz: f64,
    /// Prompt power / (input mean power × active CM samples). Not C/N0.
    pub ratio: f64,
    pub coherence: f64,
    /// Carrier innovation folded modulo pi, zero without a prior valid prompt.
    pub phase_error_rad: f64,
    pub state: State,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Progress {
        processed_samples: u64,
        total_samples: u64,
    },
    Epoch(Epoch),
    Event(Event),
}

/// Independent maxima across all delays and frequencies for the most recent scan.
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    pub window_start: u64,
    pub full: SearchPeak,
    pub segmented: SearchPeak,
    pub power_bytes: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchPeak {
    /// Relative to window_start, unlike Event::delay_samples.
    pub lag: u32,
    pub doppler_hz: f64,
    pub ratio: f64,
}

impl From<search::Peak> for SearchPeak {
    fn from(p: search::Peak) -> Self {
        Self {
            lag: p.lag as u32,
            doppler_hz: p.hz,
            ratio: p.ratio,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub key: SignalKey,
    pub total_samples: u64,
    pub processed_samples: u64,
    pub epochs: u64,
    pub locked_epochs: u64,
    pub acquisitions: u32,
    pub losses: u32,
    pub trial_failures: u32,
    pub reacquisition_candidates: u32,
    /// Confirmed returns to lock after a loss.
    pub reacquisitions: u32,
    pub state: State,
    pub cancelled: bool,
    pub last_search: Option<Comparison>,
}

fn event(
    kind: EventKind,
    sample: u64,
    decision_sample_exclusive: u64,
    doppler_hz: f64,
    ratio: f64,
) -> Update {
    Update::Event(Event {
        kind,
        sample,
        decision_sample_exclusive,
        doppler_hz,
        delay_samples: (sample % PERIOD as u64) as u32,
        ratio,
    })
}

/// Run on a worker thread. The callback owns each observation. A cancelled run
/// returns its partial summary; exhausted files without a detection are valid.
pub fn preview(
    path: impl AsRef<Path>,
    config: &Config,
    mut cancelled: impl FnMut() -> bool,
    mut emit: impl FnMut(Update),
) -> io::Result<Summary> {
    let invalid = |text| io::Error::new(io::ErrorKind::InvalidInput, text);
    let key =
        SignalKey::new(SignalId::GpsL2Cm, config.prn).ok_or_else(|| invalid("expected G01–G32"))?;
    if !(1..=1_048_576).contains(&config.chunk_samples) {
        return Err(invalid("invalid chunk size"));
    }
    let mut file = crate::io::labsat::Recording::cnav(path.as_ref(), false)?;
    let bytes = file.byte_len();
    if bytes % 2 != 0 || bytes < 4 * PERIOD as u64 {
        return Err(invalid("need at least 40 ms of complete Int8 IQ pairs"));
    }
    let total = bytes / 2;
    if config
        .interruption
        .as_ref()
        .is_some_and(|r| r.is_empty() || r.end > total)
    {
        return Err(invalid("interruption outside recording"));
    }
    let code = code::replica(config.prn, SPEC.code_length as usize, CHIP)
        .ok_or_else(|| invalid("missing CM code"))?;
    let mut result = Summary {
        key,
        total_samples: total,
        processed_samples: 0,
        epochs: 0,
        locked_epochs: 0,
        acquisitions: 0,
        losses: 0,
        trial_failures: 0,
        reacquisition_candidates: 0,
        reacquisitions: 0,
        state: State::Searching,
        cancelled: false,
        last_search: None,
    };
    let mut tracker: Option<Tracker> = None;
    let mut buffer = Vec::with_capacity(2 * (2 * PERIOD + config.chunk_samples));
    let (mut base, mut next, mut progress) = (0_u64, 0_u64, 0_u64);
    loop {
        if cancelled() {
            result.cancelled = true;
            break;
        }
        let (start, end) = match &tracker {
            Some(channel) => channel.window(total),
            None => (next, next + 2 * PERIOD as u64),
        };
        // Drop only samples before the next required window. A read can end
        // anywhere within a symbol or span several symbols.
        let discard = start.min(result.processed_samples) - base;
        if discard > 0 {
            buffer.drain(..2 * discard as usize);
            base += discard;
        }
        if result.processed_samples < end {
            let first = result.processed_samples;
            if first == total {
                break;
            }
            let count = (total - first).min(config.chunk_samples as u64);
            let offset = buffer.len();
            buffer.resize(offset + 2 * count as usize, 0);
            let chunk = &mut buffer[offset..];
            file.read_exact(chunk)?;
            if let Some(gap) = &config.interruption {
                let a = gap.start.max(first);
                let b = gap.end.min(first + count);
                if a < b {
                    chunk[2 * (a - first) as usize..2 * (b - first) as usize].fill(0);
                }
            }
            result.processed_samples += count;
            if result.processed_samples >= progress || result.processed_samples == total {
                emit(Update::Progress {
                    processed_samples: result.processed_samples,
                    total_samples: total,
                });
                progress = result.processed_samples + SAMPLE_RATE / 10;
            }
            continue;
        }
        let window = &buffer[..2 * (end - start) as usize];
        if let Some(channel) = &mut tracker {
            let epoch = channel.advance(window, start, &code);
            result.epochs += 1;
            let kind = match epoch.state {
                State::Locked => {
                    result.locked_epochs += 1;
                    if channel.announced {
                        None
                    } else {
                        channel.announced = true;
                        if result.losses > result.reacquisitions {
                            result.reacquisitions += 1;
                        }
                        Some(EventKind::Locked)
                    }
                }
                State::Lost => {
                    result.losses += 1;
                    Some(EventKind::Lost)
                }
                State::Searching => {
                    result.trial_failures += 1;
                    Some(EventKind::TrialFailed)
                }
                _ => None,
            };
            if let Some(kind) = kind {
                emit(event(
                    kind,
                    epoch.sample,
                    end,
                    epoch.doppler_hz,
                    epoch.ratio,
                ));
            }
            result.state = epoch.state;
            if matches!(epoch.state, State::Lost | State::Searching) {
                next = epoch.sample + PERIOD as u64;
                tracker = None;
            }
            emit(Update::Epoch(epoch));
        } else {
            // A partially blank scan can yield a valid cyclic lag *inside* the
            // outage. Restart on live IQ instead, without consulting the fault
            // injection schedule. Ignore isolated quantized zero pairs.
            let blank = window
                .as_chunks::<2>()
                .0
                .iter()
                .take_while(|x| **x == [0, 0])
                .count();
            if blank >= CHIP {
                next = start + blank as u64;
                continue;
            }
            let Some(scan) = search::scan(window, &code, -200..=200, &mut cancelled) else {
                result.cancelled = true;
                break;
            };
            result.last_search = Some(Comparison {
                window_start: start,
                full: scan.full.into(),
                segmented: scan.split.into(),
                power_bytes: scan.power_bytes,
            });
            if let Some(peak) = scan.aligned_candidate(window, &code) {
                let sample = start + peak.lag as u64;
                let kind = if result.losses == result.reacquisitions {
                    EventKind::Acquired
                } else {
                    result.reacquisition_candidates += 1;
                    EventKind::Reacquired
                };
                result.acquisitions += 1;
                result.state = State::PullIn;
                emit(event(kind, sample, end, peak.hz, peak.ratio));
                tracker = Some(Tracker::new(sample, peak.hz, start));
            } else {
                // Limit repeated cold searches on recordings without this PRN.
                next = start + SAMPLE_RATE;
            }
        }
    }
    Ok(result)
}

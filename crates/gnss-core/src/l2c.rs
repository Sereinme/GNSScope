//! Standalone GPS L2C CM/CL and CNAV receiver. Samples count file time instants.
mod receiver;

use crate::acquisition::{CnavSearch, L2C_SEARCH};
use crate::pvt::{GpsTime, Pseudorange, PvtSolution, VelocitySolution};
use crate::receiver::{CnavConfig, CnavQuality};
use std::{io, path::Path, sync::atomic::AtomicBool};

#[derive(Clone, Debug)]
pub struct Channel {
    /// CM correlation magnitude, normalized to the strongest measured tap.
    pub profile: Vec<f64>,
    pub prn: u8,
    pub sample: f64,
    pub segment: u64,
    pub locked: bool,
    pub cl_locked: bool,
    pub cl_phase: Option<u8>,
    pub ratio: f64,
    pub soft: f64,
    pub doppler_hz: f64,
    pub cn0_dbhz: f64,
    pub frames: u64,
    pub message_type: Option<u8>,
    pub frame_start_sample: Option<f64>,
    pub next_tow_s: Option<u32>,
    pub ephemeris: bool,
    pub week: Option<u16>,
    pub toe_s: Option<f64>,
    pub transmit_time: Option<GpsTime>,
    pub measurement: Option<Pseudorange>,
}

#[derive(Clone, Debug)]
pub struct Epoch {
    /// Common observation epoch and exclusive input watermark, respectively.
    pub sample: u64,
    pub processed_samples: u64,
    pub channels: Vec<Channel>,
    pub status: &'static str,
    /// Local receiver clock and bias-corrected GPS receive time.
    pub receiver_time: Option<GpsTime>,
    pub gps_time: Option<GpsTime>,
    pub solution: Option<PvtSolution>,
    pub velocity: Option<VelocitySolution>,
    pub candidates: Option<Box<crate::pvt::CnavCandidates>>,
}

pub fn process(path: &Path, cancelled: &AtomicBool, emit: impl FnMut(Epoch)) -> io::Result<()> {
    process_with_search(path, L2C_SEARCH.defaults, cancelled, emit)
}

/// Configure coarse acquisition without changing integration or publication timing.
pub fn process_with_search(
    path: &Path,
    search: CnavSearch,
    cancelled: &AtomicBool,
    emit: impl FnMut(Epoch),
) -> io::Result<()> {
    process_configured(path, search, CnavQuality::default(), cancelled, emit)
}

/// Set this recording's tracking, ranging and solution gates before opening IQ.
pub fn process_configured(
    path: &Path,
    search: CnavSearch,
    quality: CnavQuality,
    cancelled: &AtomicBool,
    emit: impl FnMut(Epoch),
) -> io::Result<()> {
    process_with_config(
        path,
        CnavConfig {
            search,
            quality,
            ..CnavConfig::l2c()
        },
        cancelled,
        emit,
    )
}

pub fn process_with_config(
    path: &Path,
    config: CnavConfig,
    cancelled: &AtomicBool,
    emit: impl FnMut(Epoch),
) -> io::Result<()> {
    process_recording(
        path,
        crate::io::cnav::CnavInput::native(path, false),
        config,
        cancelled,
        emit,
    )
}

/// Explicit file layout, sample rate and IF. Epoch and channel samples use
/// the file's original sampling clock even when the internal grid differs.
pub fn process_recording(
    path: &Path,
    input: crate::io::cnav::CnavInput,
    config: CnavConfig,
    cancelled: &AtomicBool,
    emit: impl FnMut(Epoch),
) -> io::Result<()> {
    config.validate_l2c().map_err(CnavConfig::invalid)?;
    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let (source, grid) = input.open(path, false, config)?;
    receiver::process(source, grid, config, cancelled, emit)
}

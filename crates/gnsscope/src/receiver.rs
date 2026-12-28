use crate::config::Settings;
use crate::telemetry::{AcqRecord, Channel, Extras, IqStats, MAX_EVENTS, NavWatch, Telemetry};
use gnss_core::acquisition::AcquisitionResult;
use gnss_core::io::{IqFormat, IqReader};
use gnss_core::receiver::{StreamingPvtEvent, StreamingPvtRunner};
use gnss_data::gps_l1ca::{CODE_LENGTH, PRN_CODES};
use rustfft::{FftPlanner, num_complex::Complex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::f64::consts::TAU;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

mod acq_grids;
use acq_grids::GridCapture;

const FFT_LEN: usize = 256;
const DEMO_DOPPLER_HZ: f64 = 2_500.0;
const DEMO_CODE_PHASE: usize = 132;

#[derive(Serialize, Deserialize)]
#[serde(remote = "IqFormat")]
enum IqEncoding {
    Int8,
    Int16,
    RealInt8,
    RealInt16,
    Ls4Int8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    Reference,
    Demo,
    Zero,
    File {
        path: PathBuf,
        #[serde(with = "IqEncoding")]
        format: IqFormat,
    },
}

impl Source {
    pub fn encoding(&self) -> IqFormat {
        match self {
            Self::File { format, .. } => *format,
            _ => IqFormat::Int8,
        }
    }

    pub fn name(&self) -> String {
        match self {
            Self::Reference => "Synthetic GPS L1 C/A".into(),
            Self::Demo => "Satellite & PVT demo".into(),
            Self::Zero => "Zero IQ".into(),
            Self::File { path, .. } => path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
        }
    }

    pub fn format(&self) -> &'static str {
        match self {
            Self::Reference | Self::Zero => "Synthetic IQ",
            Self::Demo => "Simulated observations",
            Self::File { format, .. } => match format {
                IqFormat::Int8 => "Int8 IQ",
                IqFormat::Ls4Int8 => "LS4 · Int8 I/Q",
                IqFormat::Int16 => "Int16 LE IQ",
                IqFormat::RealInt8 => "Int8 I-only",
                IqFormat::RealInt16 => "Int16 LE I-only",
            },
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Epoch {
    pub start_sample: usize,
    pub samples: usize,
    pub rms_dbfs: f32,
    pub spectrum_dbfs: Option<Vec<f32>>,
    #[serde(default)]
    pub telemetry: Telemetry,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Detection {
    pub epoch: usize,
    pub doppler_hz: f64,
    pub code_phase: f64,
    pub peak_ratio: f64,
}

#[derive(Default, Debug, Serialize, Deserialize)]
pub struct Run {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<Box<crate::components::Snapshot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub l2c: Option<Box<crate::l2c::Snapshot>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cm: Option<Box<crate::cm::Preview>>,
    pub samples: usize,
    pub scans: usize,
    pub detection: Option<Detection>,
    pub epochs: Vec<Epoch>,
}

impl Run {
    pub fn len(&self) -> usize {
        if let Some(data) = &self.components {
            return data.epochs.len();
        }
        if let Some(data) = &self.l2c {
            return data.len();
        }
        self.cm
            .as_ref()
            .map_or(self.epochs.len(), |cm| cm.epochs.len())
    }

    pub fn epoch_ms(&self, index: usize, settings: Settings) -> usize {
        if let Some(data) = &self.components {
            return data.epochs.get(index).map_or(0, |e| {
                (e.sample as usize).div_ceil(settings.samples_per_ms())
            });
        }
        if let Some(data) = &self.l2c {
            return data
                .sample_at(index)
                .map_or(0, |n| (n as usize).div_ceil(settings.samples_per_ms()));
        }
        if let Some(cm) = &self.cm {
            return cm
                .epochs
                .get(index)
                .map_or(0, |e| e.sample as usize / settings.samples_per_ms());
        }
        self.epochs
            .get(index)
            .map_or(0, |epoch| epoch.start_sample / settings.samples_per_ms())
    }

    pub fn duration_ms(&self, settings: Settings) -> usize {
        if self.cm.is_some() || self.l2c.is_some() || self.components.is_some() {
            return self.samples.div_ceil(settings.samples_per_ms());
        }
        self.epochs.last().map_or(1, |epoch| {
            self.samples
                .max(epoch.start_sample + epoch.samples)
                .div_ceil(settings.samples_per_ms())
                .max(1)
        })
    }

    pub fn index_at_ms(&self, ms: usize, settings: Settings) -> usize {
        if let Some(data) = &self.components {
            let sample = ms.saturating_mul(settings.samples_per_ms());
            return data
                .epochs
                .partition_point(|e| e.sample <= sample as u64)
                .saturating_sub(1);
        }
        if let Some(data) = &self.l2c {
            let sample = ms.saturating_mul(settings.samples_per_ms()) as u64;
            if data.archive_id.is_some() {
                return if sample >= self.samples as u64 {
                    data.len().saturating_sub(1)
                } else {
                    (sample / data.step()).saturating_sub(1) as usize
                };
            }
            return data
                .epochs
                .partition_point(|e| e.sample <= sample)
                .saturating_sub(1);
        }
        if let Some(cm) = &self.cm {
            return cm
                .epochs
                .partition_point(|e| e.sample as usize / settings.samples_per_ms() <= ms)
                .saturating_sub(1);
        }
        let sample = ms.saturating_mul(settings.samples_per_ms());
        self.epochs
            .partition_point(|epoch| epoch.start_sample <= sample)
            .saturating_sub(1)
    }
}

const MAX_DISPLAY_EPOCHS: usize = 750;
/// Extra epochs that may be stored solely because an event happened there.
const MAX_EVENT_EPOCHS: usize = 500;
/// Acquisition records kept in one run; later scans keep only detections.
const MAX_ACQ_RECORDS: usize = 1_200;
const ACQ_PER_EPOCH: usize = 12;
const PROFILE_BYTES: usize = 32 << 20;

#[cfg(test)]
pub fn process(
    source: Source,
    settings: Settings,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> Result<Option<Run>, String> {
    process_live(source, settings, cancelled, |samples, _| progress(samples))
}

/// L1 lends its partial run each millisecond. CM reports samples read, which can
/// include read-ahead. Decision samples come exclusively from CM events.
pub fn process_live(
    source: Source,
    settings: Settings,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, &Run),
) -> Result<Option<Run>, String> {
    if let Source::File { path, format } = &source {
        crate::Draft::validate_file(path, settings, *format)?;
    }
    if settings.components() {
        let Source::File { path, format } = source else {
            return Err("Select an IQ recording.".into());
        };
        return crate::components::process(&path, format, settings, cancelled, progress);
    }
    if settings.l5() {
        let Source::File { path, format } = source else {
            return Err("GPS-L5 requires an IQ file".into());
        };
        return crate::l2c::process_l5(
            &path,
            settings.cnav_input(format),
            settings.cnav_config()?,
            settings.l5_health_policy,
            cancelled,
            progress,
        );
    }
    if settings.l2c() {
        let Source::File { path, format } = source else {
            return Err("GPS-L2C requires an IQ file".into());
        };
        return crate::l2c::process(
            &path,
            settings.cnav_input(format),
            settings.cnav_config()?,
            cancelled,
            progress,
        );
    }
    if settings.cm() {
        let Source::File { path, .. } = source else {
            return Err("L2C CM requires an IQ file".into());
        };
        return crate::cm::process(&path, settings, cancelled, progress);
    }
    if matches!(source, Source::Demo) {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let run = crate::demo::run();
        let samples = run
            .epochs
            .last()
            .map_or(0, |epoch| epoch.start_sample + epoch.samples);
        progress(samples, &run);
        return Ok(Some(run));
    }
    run_receiver(source, settings, cancelled, progress, PROFILE_BYTES)
}

/// Events and acquisition results gathered since the last stored epoch.
#[derive(Default)]
struct Pending {
    events: Vec<String>,
    acquisitions: BTreeMap<u8, AcqRecord>,
}

impl Pending {
    fn event(&mut self, text: String) {
        // Bounded here as well so long strides cannot grow without limit.
        if self.events.len() < MAX_EVENTS * 4 {
            self.events.push(text);
        }
    }

    fn acquisition(&mut self, result: &AcquisitionResult, at_ms: u32) -> bool {
        let next = AcqRecord {
            prn: result.prn,
            at_ms,
            doppler_hz: result.doppler_hz as f32,
            code_phase: result.code_phase_chips as f32,
            peak_ratio: result.peak_to_mean as f32,
            detected: result.detected,
            scans: 1,
        };
        let best = self
            .acquisitions
            .entry(result.prn)
            .or_insert(AcqRecord { scans: 0, ..next });
        let replaced = best.scans == 0 || outranks(result, best);
        let scans = best.scans.saturating_add(1);
        if replaced {
            *best = next;
        }
        best.scans = scans;
        replaced
    }

    /// Strongest records first, detections before misses; misses stop at `budget`.
    fn take_acquisitions(&mut self, budget: usize) -> Vec<AcqRecord> {
        let mut records: Vec<_> = std::mem::take(&mut self.acquisitions)
            .into_values()
            .collect();
        records.sort_by(|a, b| {
            (b.detected, b.peak_ratio)
                .partial_cmp(&(a.detected, a.peak_ratio))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        records.truncate(ACQ_PER_EPOCH);
        let mut room = budget;
        records.retain(|record| {
            if record.detected {
                true
            } else if room > 0 {
                room -= 1;
                true
            } else {
                false
            }
        });
        records
    }
}

fn outranks(result: &AcquisitionResult, best: &AcqRecord) -> bool {
    (result.detected, result.peak_to_mean as f32) > (best.detected, best.peak_ratio)
}

/// Event line for a channel state change, if the change is worth reporting.
fn transition(prn: u8, before: Channel, now: Channel) -> Option<String> {
    Some(match now {
        Channel::Tracking => format!("TRK G{prn:02} start"),
        Channel::Healthy if before == Channel::Suspect => format!("TRK G{prn:02} recovered"),
        Channel::Healthy => format!("TRK G{prn:02} locked"),
        Channel::Suspect => format!("TRK G{prn:02} weak"),
        Channel::Lost => format!("LOSS G{prn:02}"),
        Channel::Reacquiring => format!("REACQ G{prn:02} searching"),
        Channel::Searching | Channel::Acquiring => return None,
    })
}

fn run_receiver(
    source: Source,
    settings: Settings,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(usize, &Run),
    profile_bytes: usize,
) -> Result<Option<Run>, String> {
    let mut config = settings.receiver();
    let samples_per_ms = settings.samples_per_ms();
    let format = source.encoding();
    let mut reader = if let Source::File { path, .. } = &source {
        config.iq_path = Some(path.clone());
        config.iq_format = format;
        Some(
            IqReader::open(path, format)
                .map_err(|error| format!("Could not read recording: {error}"))?,
        )
    } else {
        None
    };
    let mut runner = StreamingPvtRunner::new(config);
    if settings.week_mode() == crate::config::WeekMode::Auto {
        runner.identify_week_from_adjacent_nav();
    }
    let sample_count = reader.as_ref().map_or_else(
        || settings.duration_ms.saturating_mul(samples_per_ms),
        |reader| settings.file_samples(reader.total_samples()),
    );
    let max_ms = sample_count.div_ceil(samples_per_ms);
    // Store the last full integration even when it falls between display
    // strides. An input shorter than 1 ms still gets its IQ-only snapshot.
    let last_epoch = (sample_count / samples_per_ms).saturating_sub(1);
    let stride = max_ms.div_ceil(MAX_DISPLAY_EPOCHS).max(1);
    let mut run = Run::default();
    let mut samples = vec![Complex::default(); samples_per_ms];
    let measure = signal_measurements(format.full_scale());
    let mut noise = 0x3a87_961b_u32;
    let mut latest_pvt = None;
    let mut last_pvt_ms = 0;
    let mut previous = [Channel::Searching; 33];
    let mut pending = Pending::default();
    let mut nav = NavWatch::default();
    let mut fix_state: Option<(String, usize)> = None;
    let mut event_epochs = 0;
    let mut acquisition_records = 0;
    let mut grid_capture = GridCapture::default();
    let delays: Vec<_> = settings.profile_grid.delays().collect();
    // Bound added complex f32 payload even at a 1 ms PVT interval. Live
    // updates share the arrays with the worker through Arc.
    let mut profiles_left = profile_bytes / ((delays.len() + 1) * size_of::<[f32; 2]>());

    for ms in 0..max_ms {
        if cancelled.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let count = if let Some(reader) = &mut reader {
            reader
                .read(&mut samples, samples_per_ms)
                .map_err(|error| format!("Could not read recording: {error}"))?
        } else {
            if matches!(source, Source::Reference) {
                for (offset, sample) in samples.iter_mut().enumerate() {
                    *sample = reference_sample(run.samples + offset, settings, &mut noise);
                }
            }
            samples_per_ms
        };
        if count == 0 {
            break;
        }
        let samples = &samples[..count];
        let (events, mut captured) = grid_capture.process(
            &mut runner,
            samples,
            run.samples as u64,
            samples_per_ms,
            &pending,
        );
        let mut tracking = [None; 33];
        let mut acquired = false;
        let mut new_pvt = false;
        for event in &events {
            match event {
                StreamingPvtEvent::AcquisitionScanCompleted(scan) => {
                    run.scans += 1;
                    for result in &scan.results {
                        let at_ms = acquisition_time_ms(result, samples_per_ms);
                        if pending.acquisition(result, at_ms) {
                            grid_capture.replace(result.prn, captured.remove(&result.prn));
                        }
                        if result.detected {
                            let reacquired = matches!(
                                previous[usize::from(result.prn)],
                                Channel::Lost | Channel::Reacquiring
                            );
                            pending.event(format!(
                                "{} G{:02} {:+.0} Hz {:.1}×",
                                if reacquired { "REACQ" } else { "ACQ" },
                                result.prn,
                                result.doppler_hz,
                                result.peak_to_mean
                            ));
                        }
                    }
                    if run.detection.is_none()
                        && let Some(result) = scan.results.iter().find(|result| result.detected)
                    {
                        acquired = true;
                        run.detection = Some(Detection {
                            epoch: run.epochs.len(),
                            doppler_hz: result.doppler_hz,
                            code_phase: result.code_phase_chips,
                            peak_ratio: result.peak_to_mean,
                        });
                    }
                }
                StreamingPvtEvent::TrackingBatch(batch) => {
                    for channel in batch {
                        tracking[channel.prn as usize] = Some(channel);
                    }
                }
                StreamingPvtEvent::BitSyncUpdated(update) => {
                    nav.bit_sync(update.prn, update.boundary_ms);
                    pending.event(format!(
                        "NAV G{:02} bit sync {} ms",
                        update.prn, update.boundary_ms
                    ));
                }
                StreamingPvtEvent::NavSymbolReady(symbol) => nav.symbol(symbol.prn, symbol.symbol),
                StreamingPvtEvent::NavSubframeDecoded(decode) => {
                    nav.subframe(decode.prn, decode.subframe_id);
                    pending.event(format!(
                        "NAV G{:02} SF{} TOW {}",
                        decode.prn,
                        decode.subframe_id,
                        u64::from(decode.tow_count) * 6
                    ));
                    if let Some(ephemeris) = &decode.ephemeris {
                        pending.event(format!(
                            "NAV G{:02} ephemeris IODE {}",
                            decode.prn, ephemeris.iode
                        ));
                    }
                    if decode
                        .ionosphere
                        .as_ref()
                        .is_some_and(|params| params.valid)
                    {
                        pending.event(format!("NAV G{:02} ionosphere", decode.prn));
                    }
                }
                StreamingPvtEvent::PvtOutput(output) => {
                    latest_pvt = Some(output.as_ref().clone());
                    last_pvt_ms = ms;
                    new_pvt = true;
                    let key = output
                        .quality
                        .converged
                        .then(|| (format!("{:?}", output.solution_kind), output.quality.n_sats));
                    match (&fix_state, &key) {
                        (previous, Some((kind, used))) if previous.as_ref() != key.as_ref() => {
                            pending.event(format!("FIX {kind} {used} sats"));
                        }
                        (Some(_), None) => pending.event("FIX lost".into()),
                        _ => {}
                    }
                    fix_state = key;
                }
                _ => {}
            }
        }
        for (prn, state) in runner.channels().states() {
            let now = Channel::from(state);
            let before = std::mem::replace(&mut previous[usize::from(prn)], now);
            if now != before
                && let Some(text) = transition(prn, before, now)
            {
                pending.event(text);
            }
        }
        let routine = ms.is_multiple_of(stride) || ms == last_epoch || acquired || new_pvt;
        let forced = !routine && !pending.events.is_empty() && event_epochs < MAX_EVENT_EPOCHS;
        // Consume and count the sub-ms tail without publishing an empty
        // tracking batch as a new epoch over all of the active channels.
        if ms <= last_epoch && (routine || forced) {
            event_epochs += usize::from(forced);
            let (rms_dbfs, spectrum_dbfs) = measure(samples);
            let pvt = latest_pvt
                .as_ref()
                .filter(|_| ms - last_pvt_ms < runner.config().pvt_output_rate_ms as usize);
            let acquisitions =
                pending.take_acquisitions(MAX_ACQ_RECORDS.saturating_sub(acquisition_records));
            acquisition_records += acquisitions.len();
            let acq_grids = grid_capture.take(&acquisitions);
            let extras = Extras {
                now_ms: ms as u64 + 1,
                pvt_age_ms: pvt.map(|_| (ms - last_pvt_ms).min(u32::MAX as usize) as u32),
                iq: IqStats::measure(samples, format),
                acquisitions,
                acq_grids,
                events: std::mem::take(&mut pending.events),
                nav: nav.snapshot(),
            };
            let mut telemetry = Telemetry::capture_with(&runner, &tracking, pvt, extras);
            if !delays.is_empty() && count == samples_per_ms {
                let count = profiles_left.min(telemetry.tracks.len());
                let (included, limited) = telemetry.tracks.split_at_mut(count);
                for track in limited {
                    track.profile_limited = true;
                }
                let prns: Vec<_> = included.iter().map(|v| v.prn).collect();
                let profiles =
                    runner.tracking_profiles(&prns, run.samples as u64, samples, &delays);
                for (track, result) in included.iter_mut().zip(profiles) {
                    if let Some(result) = result {
                        profiles_left -= 1;
                        track.profile = Some(std::sync::Arc::new(crate::telemetry::Profile {
                            grid: settings.profile_grid,
                            sides_i: result.sides_i.map(|v| v as f32),
                            iq: result
                                .taps
                                .into_iter()
                                .map(|c| [c.re as f32, c.im as f32])
                                .collect(),
                        }));
                    }
                }
            }
            run.epochs.push(Epoch {
                start_sample: run.samples,
                samples: count,
                rms_dbfs,
                spectrum_dbfs,
                telemetry,
            });
        }
        run.samples += count;
        progress(run.samples, &run);
    }
    if cancelled.load(Ordering::Relaxed) {
        return Ok(None);
    }
    if run.samples == 0 {
        return Err("No complete samples in this file".into());
    }
    Ok(Some(run))
}

fn acquisition_time_ms(result: &AcquisitionResult, samples_per_ms: usize) -> u32 {
    (result.sample_index / samples_per_ms as u64).min(u64::from(u32::MAX)) as u32
}

/// Use the same amplitude calibration and binning for recordings and generated input.
pub(crate) fn signal_measurements(
    full_scale: f64,
) -> impl Fn(&[Complex<f64>]) -> (f32, Option<Vec<f32>>) {
    let fft = FftPlanner::new().plan_fft_forward(FFT_LEN);
    let window: Vec<f64> = (0..FFT_LEN)
        .map(|i| 0.5 - 0.5 * (TAU * i as f64 / (FFT_LEN - 1) as f64).cos())
        .collect();
    let coherent_gain = window.iter().sum::<f64>().powi(2);
    move |samples| {
        if samples.is_empty() {
            return (-120., None);
        }
        let power = samples.iter().map(Complex::norm_sqr).sum::<f64>()
            / (samples.len() as f64 * full_scale * full_scale);
        (
            db(power),
            spectrum(
                samples,
                fft.as_ref(),
                &window,
                coherent_gain * full_scale * full_scale,
            ),
        )
    }
}
fn spectrum(
    samples: &[Complex<f64>],
    fft: &dyn rustfft::Fft<f64>,
    window: &[f64],
    scale: f64,
) -> Option<Vec<f32>> {
    let segments = samples.len() / FFT_LEN;
    if segments == 0 {
        return None;
    }
    let mut bins = vec![0.0; FFT_LEN];
    let mut buffer = vec![Complex::default(); FFT_LEN];
    for segment in samples.as_chunks::<FFT_LEN>().0 {
        for ((slot, sample), weight) in buffer.iter_mut().zip(segment).zip(window) {
            *slot = sample * weight;
        }
        fft.process(&mut buffer);
        for (bin, value) in bins.iter_mut().zip(&buffer) {
            *bin += value.norm_sqr();
        }
    }
    bins.rotate_left(FFT_LEN / 2);
    Some(
        bins.into_iter()
            .map(|power| db(power / (segments as f64 * scale)))
            .collect(),
    )
}

fn db(power: f64) -> f32 {
    (10.0 * power.log10()).max(-120.0) as f32
}

fn reference_sample(index: usize, settings: Settings, noise: &mut u32) -> Complex<f64> {
    let time = index as f64 / settings.sample_rate_hz as f64;
    let samples_per_ms = settings.samples_per_ms();
    let chip = (index % samples_per_ms) * CODE_LENGTH / samples_per_ms;
    let code = &PRN_CODES[usize::from(settings.prn.max(1) - 1)];
    let chip = f64::from(code[(chip + DEMO_CODE_PHASE) % CODE_LENGTH]);
    let envelope = 30.0 + 15.0 * (TAU * 42.0 * time).sin() + 5.0 * (TAU * 111.0 * time).cos();
    let signal = Complex::from_polar(
        chip * envelope,
        TAU * (DEMO_DOPPLER_HZ + settings.intermediate_frequency_hz) * time,
    );
    let interference = Complex::from_polar(6.0, TAU * 640_000.0 * time);
    let mut noise_sample = || {
        *noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(*noise >> 16) / 65_535.0 * 32.0 - 16.0
    };
    signal + interference + Complex::new(noise_sample(), noise_sample())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_limit_keeps_whole_profiles_and_marks_every_subsequent_gap() {
        use crate::config::ProfileGrid;
        let settings = Settings {
            profile_grid: ProfileGrid::Standard,
            ..Default::default()
        };
        let run = run_receiver(
            Source::Reference,
            settings,
            &AtomicBool::new(false),
            |_, _| {},
            2 * 22 * size_of::<[f32; 2]>() - 1,
        )
        .unwrap()
        .unwrap();
        let replay: Run = serde_json::from_slice(&serde_json::to_vec(&run).unwrap()).unwrap();
        let mut tracks = replay.epochs.iter().flat_map(|e| &e.telemetry.tracks);
        let first = tracks.next().unwrap();
        assert_eq!(first.measured().unwrap().iq.len(), 21);
        assert!(!first.profile_limited);
        let rest: Vec<_> = tracks.collect();
        assert!(!rest.is_empty());
        assert!(
            rest.iter()
                .all(|t| t.profile_limited && t.profile.is_none() && t.sqm()[1..] == [None, None])
        );
    }

    #[test]
    fn profile_sampling_preserves_every_epoch_and_old_snapshots() {
        use crate::config::ProfileGrid;
        let run = |profile_grid| {
            process(
                Source::Reference,
                Settings {
                    profile_grid,
                    ..Default::default()
                },
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap()
            .unwrap()
        };
        let legacy = serde_json::to_vec(&run(ProfileGrid::Off)).unwrap();
        let old: Run = serde_json::from_slice(&legacy).unwrap();
        assert!(
            old.epochs
                .iter()
                .flat_map(|e| &e.telemetry.tracks)
                .all(|v| v.profile.is_none())
        );
        for grid in [
            ProfileGrid::Standard,
            ProfileGrid::Wide,
            ProfileGrid::Fine,
            ProfileGrid::WideFine,
        ] {
            let mut current = run(grid);
            let encoded = serde_json::to_vec(&current).unwrap();
            let replay: Run = serde_json::from_slice(&encoded).unwrap();
            let tracks: Vec<_> = replay
                .epochs
                .iter()
                .flat_map(|e| &e.telemetry.tracks)
                .collect();
            assert!(!tracks.is_empty());
            for track in tracks {
                let p = track.measured().unwrap();
                assert_eq!(p.grid, grid);
                assert_eq!(p.iq[p.iq.len() / 2], track.prompt);
            }
            for track in current
                .epochs
                .iter_mut()
                .flat_map(|e| &mut e.telemetry.tracks)
            {
                track.profile = None;
            }
            assert_eq!(serde_json::to_vec(&current).unwrap(), legacy);
        }
    }

    #[test]
    #[ignore = "set GNSSCOPE_LABSAT4_IQ to the LabSat 4 L1 Int8 IQ recording"]
    fn profile_labsat_serial_parallel_and_off_match() {
        use crate::config::ProfileGrid;
        let path = PathBuf::from(std::env::var_os("GNSSCOPE_LABSAT4_IQ").unwrap());
        let run = |profile_grid, parallel| {
            let settings = Settings {
                profile_grid,
                parallel_acquisition: parallel,
                parallel_tracking: parallel,
                sample_rate_hz: 10_230_000,
                ..crate::Draft::default().settings().unwrap()
            };
            let start = std::time::Instant::now();
            let output = process(
                Source::File {
                    path: path.clone(),
                    format: IqFormat::Int8,
                },
                settings,
                &AtomicBool::new(false),
                |_| {},
            )
            .unwrap()
            .unwrap();
            let elapsed = start.elapsed();
            let bytes = serde_json::to_vec(&output).unwrap().len();
            let profiles = output
                .epochs
                .iter()
                .flat_map(|e| &e.telemetry.tracks)
                .filter(|v| v.measured().is_some())
                .count();
            let positions = output
                .epochs
                .iter()
                .filter(|e| e.telemetry.position.is_some());
            let with_position = positions.clone().count();
            let fixes = positions
                .filter(|e| e.telemetry.pvt_age_ms == Some(0))
                .count();
            println!(
                "{profile_grid:?} parallel={parallel} time={elapsed:?} bytes={bytes} profiles={profiles} epochs={} with_position={with_position} fixes={fixes}",
                output.epochs.len()
            );
            assert_eq!((with_position, fixes), (489, 63));
            assert_eq!(profiles > 0, !profile_grid.off());
            output
        };
        let baseline = run(ProfileGrid::Off, true);
        let mut monitored = run(ProfileGrid::Standard, true);
        let prns = [3, 10, 16, 25, 26, 28, 29, 31, 32];
        let first = monitored
            .epochs
            .iter()
            .position(|epoch| {
                prns.iter().all(|prn| {
                    epoch
                        .telemetry
                        .satellites
                        .iter()
                        .any(|s| s.prn == *prn && s.channel == Channel::Healthy)
                })
            })
            .expect("all nine channels must reach confirmed lock");
        assert_eq!(monitored.epochs[first].start_sample, 2_020 * 10_230);
        assert_eq!(monitored.epochs.len() - first, 1_318);
        for epoch in &monitored.epochs[first..] {
            for prn in prns {
                let sat = epoch
                    .telemetry
                    .satellites
                    .iter()
                    .find(|s| s.prn == prn)
                    .unwrap();
                assert!(matches!(sat.channel, Channel::Healthy | Channel::Suspect));
                assert!(
                    sat.cn0.is_some_and(|v| v.is_finite() && v > 0.),
                    "G{prn:02} at {}",
                    epoch.start_sample
                );
                assert!(
                    epoch
                        .telemetry
                        .tracks
                        .iter()
                        .any(|t| t.prn == prn && t.measured().is_some())
                );
            }
        }
        let last = monitored.epochs.last().unwrap();
        assert_eq!(last.samples, 10_230);
        assert_eq!(
            last.start_sample + last.samples,
            monitored.samples / 10_230 * 10_230
        );
        if std::env::var_os("GNSSCOPE_PROFILE_TIMINGS").is_some() {
            for grid in [
                ProfileGrid::Standard,
                ProfileGrid::Off,
                ProfileGrid::Off,
                ProfileGrid::Standard,
            ] {
                let reference = if grid.off() { &baseline } else { &monitored };
                assert!(
                    serde_json::to_vec(&run(grid, true)).unwrap()
                        == serde_json::to_vec(reference).unwrap()
                );
            }
        }
        let serial = run(ProfileGrid::Standard, false);
        assert!(serde_json::to_vec(&monitored).unwrap() == serde_json::to_vec(&serial).unwrap());
        for track in monitored
            .epochs
            .iter_mut()
            .flat_map(|e| &mut e.telemetry.tracks)
        {
            let p = track.profile.take().unwrap();
            assert_eq!(p.iq[10], track.prompt);
        }
        assert!(serde_json::to_vec(&monitored).unwrap() == serde_json::to_vec(&baseline).unwrap());
    }

    #[test]
    fn reference_yields_a_real_capture_and_measured_spectrum() {
        let result = process(
            Source::Reference,
            Settings::default(),
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap()
        .unwrap();
        assert_eq!(result.samples, 160_000);
        assert_eq!(result.epochs.len(), Settings::default().duration_ms);
        assert!(result.epochs[0].telemetry.satellites[0].doppler.is_none());
        let tracked = &result.epochs.last().unwrap().telemetry.satellites[0];
        assert!(tracked.doppler.is_some());
        assert!(tracked.cn0.is_some());
        assert!(tracked.pseudorange.is_none());
        let detection = result.detection.expect("PRN 1 acquired");
        assert!(
            (detection.doppler_hz - DEMO_DOPPLER_HZ).abs() <= 500.0,
            "{detection:?}"
        );
        assert!(
            (detection.code_phase - DEMO_CODE_PHASE as f64).abs() < 2.0,
            "{detection:?}"
        );
        assert!(
            result.epochs[8]
                .spectrum_dbfs
                .as_ref()
                .unwrap()
                .iter()
                .any(|&bin| bin > -45.0)
        );
    }

    #[test]
    fn input_shorter_than_one_integration_still_reports_iq() {
        let path = std::env::temp_dir().join(format!(
            "gnsscope-short-{}-{}.iq",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::File::create_new(&path)
            .unwrap()
            .set_len(34)
            .unwrap();
        let source = Source::File {
            path: path.clone(),
            format: IqFormat::Int8,
        };
        let settings = Settings {
            auto_discover_colocated_nav: false,
            ..Settings::default()
        };
        let result = process(source, settings, &AtomicBool::new(false), |_| {});
        std::fs::remove_file(path).unwrap();
        let run = result.unwrap().unwrap();
        assert_eq!(
            (run.samples, run.duration_ms(settings), run.epochs.len()),
            (17, 1, 1)
        );
        let epoch = &run.epochs[0];
        assert_eq!((epoch.start_sample, epoch.samples), (0, 17));
        assert!(epoch.telemetry.iq.is_some() && epoch.telemetry.tracks.is_empty());
    }

    #[test]
    fn iq_and_real_if_files_acquire_track_and_stop_at_eof() {
        for format in [
            IqFormat::Int8,
            IqFormat::Int16,
            IqFormat::RealInt8,
            IqFormat::RealInt16,
        ] {
            let settings = Settings {
                auto_discover_colocated_nav: false,
                intermediate_frequency_hz: if format.is_real() { 1_000_000.0 } else { 0.0 },
                ..Settings::default()
            };
            let tail = if format.is_int16() { 0 } else { 17 };
            let count = 34 * settings.samples_per_ms() + tail;
            let mut noise = 0x3a87_961b_u32;
            let mut bytes = Vec::new();
            for index in 0..count {
                let z = reference_sample(index, settings, &mut noise);
                for v in [z.re, z.im] {
                    if format.is_int16() {
                        bytes.extend_from_slice(&((v * 256.).round() as i16).to_le_bytes());
                    } else {
                        bytes.push(v.round() as i8 as u8);
                    }
                    if format.is_real() {
                        break;
                    }
                }
            }
            let path = std::env::temp_dir().join(format!(
                "gnsscope-test-{}-{:?}-{}.iq",
                std::process::id(),
                format,
                chrono::Utc::now().timestamp_micros()
            ));
            let mut file = std::fs::File::create_new(&path).unwrap();
            std::io::Write::write_all(&mut file, &bytes).unwrap();
            drop(file);
            let source = Source::File {
                path: path.clone(),
                format,
            };
            let mut last = 0;
            let result = process_live(source, settings, &AtomicBool::new(false), |n, _| last = n);
            std::fs::remove_file(path).unwrap();
            let run = result.unwrap().unwrap();
            assert_eq!((last, run.samples), (count, count));
            assert_eq!(
                run.duration_ms(settings),
                count.div_ceil(settings.samples_per_ms())
            );
            assert_eq!(run.epochs.len(), 34);
            let end = run.epochs.last().unwrap();
            assert_eq!(end.samples, settings.samples_per_ms());
            assert_eq!(end.start_sample + end.samples, count - tail);
            let hit = run.detection.expect("G01 acquired from file");
            assert!((hit.doppler_hz - DEMO_DOPPLER_HZ).abs() <= 500.);
            assert!((hit.code_phase - DEMO_CODE_PHASE as f64).abs() < 2.0);
            let front = run.epochs[0].telemetry.iq.as_ref().unwrap();
            assert_eq!(front.hist_q.is_empty(), format.is_real());
            assert!((0.1..0.4).contains(&front.rms_i));
            let last = &run.epochs.last().unwrap().telemetry;
            assert!(!last.simulated && last.position.is_none());
            let sv = last.satellites.iter().find(|sv| sv.prn == 1).unwrap();
            assert!(
                (sv.doppler.unwrap() - DEMO_DOPPLER_HZ).abs() < 100.,
                "{format:?} {sv:?}"
            );
            assert!(sv.cn0.is_some());
            assert!(last.tracks.iter().any(|track| track.prn == 1));
        }
    }

    #[test]
    fn zero_iq_is_processed_without_a_detection() {
        let result = process(
            Source::Zero,
            Settings::default(),
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap()
        .unwrap();
        assert_eq!(result.samples, 160_000);
        assert!(result.scans > 0);
        assert!(result.detection.is_none());
        assert!(result.epochs.iter().all(|epoch| epoch.rms_dbfs == -120.0));
    }

    #[test]
    fn spectrum_locates_a_calibrated_complex_tone() {
        let fft = FftPlanner::new().plan_fft_forward(FFT_LEN);
        let window = vec![1.0; FFT_LEN];
        let tone: Vec<_> = (0..FFT_LEN)
            .map(|index| Complex::from_polar(0.5, TAU * 16.0 * index as f64 / FFT_LEN as f64))
            .collect();
        let bins = spectrum(&tone, fft.as_ref(), &window, (FFT_LEN * FFT_LEN) as f64).unwrap();
        let (bin, value) = bins
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        assert_eq!(bin, FFT_LEN / 2 + 16);
        assert!((value - (-6.0206)).abs() < 0.001);
        assert!(spectrum(&tone[..FFT_LEN - 1], fft.as_ref(), &window, 1.0).is_none());
    }

    #[test]
    fn cancel_stops_before_processing() {
        assert!(
            process(
                Source::Zero,
                Settings::default(),
                &AtomicBool::new(true),
                |_| panic!("unexpected progress")
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn live_processing_lends_a_growing_run_and_matches_process() {
        let mut lengths = Vec::new();
        let mut last_samples = 0;
        let live = process_live(
            Source::Reference,
            Settings::default(),
            &AtomicBool::new(false),
            |samples, run| {
                assert_eq!(samples, run.samples);
                last_samples = samples;
                lengths.push(run.epochs.len());
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(lengths.len(), Settings::default().duration_ms);
        assert!(lengths.windows(2).all(|pair| pair[0] <= pair[1]));
        assert_eq!(last_samples, live.samples);
        let plain = process(
            Source::Reference,
            Settings::default(),
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            serde_json::to_string(&live).unwrap(),
            serde_json::to_string(&plain).unwrap()
        );
    }

    #[test]
    fn live_processing_honours_cancellation_and_demo() {
        let stop = AtomicBool::new(true);
        let cancelled = process_live(Source::Zero, Settings::default(), &stop, |_, _| {
            panic!("unexpected progress")
        });
        assert!(cancelled.unwrap().is_none());
        let mut calls = 0;
        let demo = process_live(
            Source::Demo,
            crate::demo::settings(),
            &AtomicBool::new(false),
            |samples, run| {
                calls += 1;
                assert!(samples > 0 && !run.epochs.is_empty());
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(calls, 1);
        assert!(demo.epochs[0].telemetry.simulated);
    }

    #[test]
    fn acquisition_and_front_end_diagnostics_are_measured() {
        let run = process(
            Source::Reference,
            Settings::default(),
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap()
        .unwrap();
        let hit = run.detection.expect("PRN 1 acquired");
        let at_hit = &run.epochs[hit.epoch].telemetry;
        assert!(
            at_hit
                .events
                .iter()
                .any(|event| event.starts_with("ACQ G01 ")),
            "{:?}",
            at_hit.events
        );
        let record = at_hit
            .acquisitions
            .iter()
            .find(|record| record.prn == 1)
            .expect("record for the detected PRN");
        assert!(record.detected && record.peak_ratio as f64 >= 3.0);
        let grid = at_hit
            .acq_grids
            .iter()
            .find(|grid| grid.matches(record))
            .unwrap();
        assert!(!grid.simulated);
        assert_eq!(grid.code_chips.len(), Settings::default().samples_per_ms());
        assert_eq!(
            grid.power.len(),
            grid.code_chips.len() * grid.doppler_hz.len()
        );
        let iq = at_hit.iq.as_ref().expect("IQ statistics");
        assert_eq!(iq.samples as usize, Settings::default().samples_per_ms());
        assert!(iq.rms_i > 0.0 && iq.rms_q > 0.0 && iq.clipped == 0.0);
        let last = &run.epochs.last().unwrap().telemetry;
        assert!(last.tracks.iter().any(|track| track.prn == 1));
        assert!(last.nav_global.is_some());
        assert!(last.position.is_none() && last.candidates.is_empty());
    }

    #[test]
    fn silence_records_no_events_and_a_flat_front_end() {
        let run = process(
            Source::Zero,
            Settings::default(),
            &AtomicBool::new(false),
            |_| {},
        )
        .unwrap()
        .unwrap();
        assert!(
            run.epochs
                .iter()
                .all(|epoch| epoch.telemetry.events.is_empty())
        );
        let iq = run.epochs[3].telemetry.iq.as_ref().unwrap();
        assert_eq!(
            (iq.rms_i, iq.rms_q, iq.peak, iq.correlation),
            (0.0, 0.0, 0.0, 0.0)
        );
        assert!(iq.gain_imbalance_db().is_none());
        assert!(
            run.epochs
                .iter()
                .all(|epoch| epoch.telemetry.tracks.is_empty())
        );
        let snapshot = serde_json::to_string(&run).unwrap();
        let replay: Run = serde_json::from_str(&snapshot).unwrap();
        let grids: Vec<_> = replay
            .epochs
            .iter()
            .flat_map(|epoch| {
                epoch
                    .telemetry
                    .acq_grids
                    .iter()
                    .map(|grid| (grid, &epoch.telemetry.acquisitions))
            })
            .collect();
        assert!(!grids.is_empty());
        for (grid, records) in grids {
            assert!(!grid.simulated);
            assert!(grid.power.iter().all(|&power| power == 0.0));
            assert!(
                records
                    .iter()
                    .any(|record| !record.detected && grid.matches(record))
            );
        }
        assert_eq!(serde_json::to_string(&replay).unwrap(), snapshot);
    }

    #[test]
    fn parallel_file_capture_keeps_g28_and_g31_at_labsat_sample_rate() {
        let settings = Settings {
            sample_rate_hz: 10_230_000,
            duration_ms: 5,
            prn: 0,
            prns_per_scan: 8,
            acquisition_window_ms: 1,
            doppler_step_hz: 250.0,
            parallel_acquisition: true,
            auto_discover_colocated_nav: false,
            ..Settings::default()
        };
        let signals = [(28, -1_750.0, 221), (31, 3_250.0, 579)];
        let mut bytes = Vec::new();
        for index in 0..settings.duration_ms * settings.samples_per_ms() {
            let time = index as f64 / settings.sample_rate_hz as f64;
            let sample: Complex<f64> = signals
                .iter()
                .map(|&(prn, hz, phase)| {
                    let chip = (index / 10 + phase) % CODE_LENGTH;
                    let amplitude = 4096.0 * f64::from(PRN_CODES[prn - 1][chip]);
                    Complex::from_polar(amplitude, TAU * hz * time)
                })
                .sum();
            for component in [sample.re, sample.im] {
                bytes.extend((component.round() as i16).to_le_bytes());
            }
        }
        let path = std::env::temp_dir().join(format!(
            "gnsscope-acq-grid-{}-{}.iq",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        let mut file = std::fs::File::create_new(&path).unwrap();
        std::io::Write::write_all(&mut file, &bytes).unwrap();
        drop(file);
        let result = process(
            Source::File {
                path: path.clone(),
                format: IqFormat::Int16,
            },
            settings,
            &AtomicBool::new(false),
            |_| {},
        );
        std::fs::remove_file(path).unwrap();
        let run = result.unwrap().unwrap();
        for (prn, hz, phase) in signals {
            let (record, grid) = run
                .epochs
                .iter()
                .find_map(|epoch| {
                    let record = epoch
                        .telemetry
                        .acquisitions
                        .iter()
                        .find(|record| record.prn as usize == prn && record.detected)?;
                    let grid = epoch
                        .telemetry
                        .acq_grids
                        .iter()
                        .find(|grid| grid.matches(record))?;
                    Some((record, grid))
                })
                .unwrap_or_else(|| panic!("missing measured grid for G{prn:02}"));
            assert_eq!(record.doppler_hz, hz as f32);
            assert!((record.code_phase - phase as f32).abs() <= 0.1);
            assert_eq!(grid.doppler_hz.len(), 81);
            assert!(!grid.simulated);
        }
    }

    #[test]
    fn channel_transitions_map_to_event_categories() {
        use Channel::*;
        assert_eq!(transition(3, Searching, Tracking).unwrap(), "TRK G03 start");
        assert_eq!(transition(3, Tracking, Healthy).unwrap(), "TRK G03 locked");
        assert_eq!(
            transition(3, Suspect, Healthy).unwrap(),
            "TRK G03 recovered"
        );
        assert_eq!(transition(16, Healthy, Lost).unwrap(), "LOSS G16");
        assert_eq!(
            transition(16, Lost, Reacquiring).unwrap(),
            "REACQ G16 searching"
        );
        assert!(transition(5, Searching, Acquiring).is_none());
    }

    #[test]
    fn acquisition_records_keep_the_best_scan_and_bound_misses() {
        let result = |prn, ratio, detected| AcquisitionResult {
            prn,
            sample_index: 0,
            doppler_hz: 500.0 * f64::from(prn),
            code_phase_chips: 10.0,
            peak_to_mean: ratio,
            detected,
        };
        let mut pending = Pending::default();
        pending.acquisition(&result(4, 2.0, false), 10);
        pending.acquisition(&result(4, 2.8, false), 20);
        pending.acquisition(&result(4, 2.1, false), 30);
        for prn in 5..12 {
            pending.acquisition(&result(prn, 1.0 + f64::from(prn) / 10.0, false), 5);
        }
        pending.acquisition(&result(20, 3.4, true), 40);
        let kept = pending.take_acquisitions(2);
        assert_eq!(kept[0].prn, 20);
        assert_eq!(kept.iter().filter(|record| !record.detected).count(), 2);
        let four = pending.acquisitions.get(&4);
        assert!(four.is_none(), "taking drains the pending set");
        let mut again = Pending::default();
        again.acquisition(&result(4, 2.0, false), 10);
        again.acquisition(&result(4, 2.8, false), 20);
        again.acquisition(&result(4, 2.1, false), 30);
        let record = again.take_acquisitions(10)[0];
        assert_eq!((record.at_ms, record.scans), (20, 3));
        assert_eq!(record.peak_ratio, 2.8);
    }
}

//! Receiver orchestration primitives.
//!
//! These types keep dynamic acquisition, reacquisition, channel admission, and
//! acquisition buffering deterministic. They are intentionally independent from
//! GUI workers and async runtimes.

use crate::acquisition::{AcquisitionPower, AcquisitionResult, PcpsAcquisition, PcpsConfig};
use crate::io::{IqFormat, IqReader};
use crate::nav::{
    load_optional_rinex_nav_capabilities, parse_iono, Ephemeris, EphemerisCatalog,
    EphemerisCollector, IonoParams, NavDecoder, RinexNavConfig,
};
use crate::pvt::{
    ContinuousPvtConfig, ContinuousPvtRunner, ObservablesInputBuilder, ObservablesInputSet,
    PseudorangeEpoch, PvtEpochOutput, TowSample, TrackingChannelSnapshot,
};
use crate::tracking::{BitSynchronizer, DllPllTracking, TrackingConfig, TrackingOutput};
use gnss_data::gps_l1ca::PRN_COUNT;
use num_complex::Complex;
use rayon::{prelude::*, ThreadPool, ThreadPoolBuilder};
use std::collections::{BTreeMap, VecDeque};
use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

mod cnav_quality;
pub use cnav_quality::CnavQuality;
mod cnav_config;
pub(crate) use cnav_config::PowerWindow;
pub use cnav_config::{CnavConfig, CnavLoops, CnavProfile};
pub mod b1i;
pub mod component;
pub mod l1c;
mod lnav_clock;
use lnav_clock::LnavClock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiverChannelState {
    Absent,
    Acquiring,
    TrackingProbation,
    Healthy,
    Suspect,
    Lost,
    Reacquiring,
}

impl ReceiverChannelState {
    pub fn pvt_eligible(self) -> bool {
        matches!(self, Self::Healthy)
    }

    pub fn needs_reacquisition(self) -> bool {
        matches!(self, Self::Lost | Self::Reacquiring)
    }
}

#[derive(Debug, Clone)]
pub struct ChannelAdmissionConfig {
    pub probation_good_epochs: usize,
    pub suspect_bad_epochs: usize,
    pub lost_bad_epochs: usize,
    pub min_reacquisition_peak_to_mean: f64,
    pub min_pll_lock_metric: f64,
    pub min_cn0_db_hz: f64,
    pub max_abs_dll_error_chips: f64,
    pub max_abs_pll_error_cycles: f64,
    pub max_doppler_jump_hz: f64,
    pub require_nav_time: bool,
    pub require_ephemeris: bool,
}

impl Default for ChannelAdmissionConfig {
    fn default() -> Self {
        Self {
            probation_good_epochs: 3,
            suspect_bad_epochs: 2,
            lost_bad_epochs: 50,
            min_reacquisition_peak_to_mean: 0.0,
            min_pll_lock_metric: 0.65,
            min_cn0_db_hz: 25.0,
            max_abs_dll_error_chips: 0.25,
            max_abs_pll_error_cycles: 0.25,
            max_doppler_jump_hz: 500.0,
            require_nav_time: false,
            require_ephemeris: false,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ChannelHealthObservation {
    pub pll_lock_metric: f64,
    pub cn0_db_hz: f64,
    pub dll_error_chips: f64,
    pub pll_error_cycles: f64,
    pub doppler_hz: f64,
    pub nav_time_available: bool,
    pub ephemeris_available: bool,
}

impl ChannelHealthObservation {
    pub fn from_tracking_output(
        output: &TrackingOutput,
        nav_time_available: bool,
        ephemeris_available: bool,
    ) -> Self {
        Self {
            pll_lock_metric: output.pll_lock_metric,
            cn0_db_hz: output.cn0_db_hz,
            dll_error_chips: output.dll_error,
            pll_error_cycles: 0.0,
            doppler_hz: output.carrier_doppler_hz,
            nav_time_available,
            ephemeris_available,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ReceiverChannel {
    pub prn: u8,
    pub state: ReceiverChannelState,
    pub last_acquisition: Option<AcquisitionResult>,
    pub last_doppler_hz: Option<f64>,
    pub last_update_ms: Option<u64>,
    good_epochs: usize,
    bad_epochs: usize,
    has_been_healthy: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReceiverChannelSnapshot {
    pub prn: u8,
    pub state: ReceiverChannelState,
    pub last_doppler_hz: Option<f64>,
    pub last_update_ms: Option<u64>,
    pub pvt_eligible: bool,
    pub tracking_active: bool,
}

impl ReceiverChannel {
    fn new(prn: u8) -> Self {
        Self {
            prn,
            state: ReceiverChannelState::Absent,
            last_acquisition: None,
            last_doppler_hz: None,
            last_update_ms: None,
            good_epochs: 0,
            bad_epochs: 0,
            has_been_healthy: false,
        }
    }

    fn reset_counters(&mut self) {
        self.good_epochs = 0;
        self.bad_epochs = 0;
    }
}

#[derive(Debug, Clone)]
pub struct ChannelManager {
    channels: BTreeMap<u8, ReceiverChannel>,
    admission: ChannelAdmissionConfig,
}

impl ChannelManager {
    pub fn new<I>(prns: I, admission: ChannelAdmissionConfig) -> Self
    where
        I: IntoIterator<Item = u8>,
    {
        let channels = prns
            .into_iter()
            .map(|prn| (prn, ReceiverChannel::new(prn)))
            .collect();
        Self {
            channels,
            admission,
        }
    }

    pub fn gps_l1_ca(admission: ChannelAdmissionConfig) -> Self {
        Self::new(1..=32, admission)
    }

    pub fn channel(&self, prn: u8) -> Option<&ReceiverChannel> {
        self.channels.get(&prn)
    }

    pub fn state(&self, prn: u8) -> ReceiverChannelState {
        self.channels
            .get(&prn)
            .map(|channel| channel.state)
            .unwrap_or(ReceiverChannelState::Absent)
    }

    pub fn set_acquiring(&mut self, prn: u8, now_ms: u64) {
        let channel = self.ensure_channel(prn);
        channel.state = if channel.state.needs_reacquisition() {
            ReceiverChannelState::Reacquiring
        } else {
            ReceiverChannelState::Acquiring
        };
        channel.last_update_ms = Some(now_ms);
        channel.reset_counters();
    }

    pub fn accept_acquisition(&mut self, result: AcquisitionResult, now_ms: u64) {
        let channel = self.ensure_channel(result.prn);
        channel.state = ReceiverChannelState::TrackingProbation;
        channel.last_doppler_hz = Some(result.doppler_hz);
        channel.last_acquisition = Some(result);
        channel.last_update_ms = Some(now_ms);
        channel.reset_counters();
    }

    pub fn reject_acquisition(&mut self, prn: u8, now_ms: u64) {
        let channel = self.ensure_channel(prn);
        channel.state = if channel.state == ReceiverChannelState::Reacquiring {
            ReceiverChannelState::Lost
        } else {
            ReceiverChannelState::Absent
        };
        channel.last_update_ms = Some(now_ms);
        channel.reset_counters();
    }

    pub fn observe_tracking(
        &mut self,
        prn: u8,
        observation: ChannelHealthObservation,
        now_ms: u64,
    ) -> ReceiverChannelState {
        let admission = self.admission.clone();
        let channel = self.ensure_channel(prn);
        let healthy = channel_observation_is_healthy(channel, observation, &admission);
        channel.last_update_ms = Some(now_ms);

        if healthy {
            channel.last_doppler_hz = Some(observation.doppler_hz);
            channel.good_epochs += 1;
            channel.bad_epochs = 0;
            if (channel.state == ReceiverChannelState::TrackingProbation
                && channel.good_epochs >= admission.probation_good_epochs)
                || channel.state == ReceiverChannelState::Suspect
            {
                channel.state = ReceiverChannelState::Healthy;
                channel.has_been_healthy = true;
            }
        } else {
            channel.bad_epochs += 1;
            channel.good_epochs = 0;
            if channel.bad_epochs >= admission.lost_bad_epochs {
                let strong_acquisition = channel.last_acquisition.as_ref().is_some_and(|result| {
                    result.peak_to_mean >= admission.min_reacquisition_peak_to_mean
                });
                channel.state = if channel.has_been_healthy || strong_acquisition {
                    ReceiverChannelState::Lost
                } else {
                    ReceiverChannelState::Absent
                };
            } else if channel.state == ReceiverChannelState::Healthy
                && channel.bad_epochs >= admission.suspect_bad_epochs
            {
                channel.state = ReceiverChannelState::Suspect;
            }
        }

        channel.state
    }

    /// Inspect every transition in PRN order without materializing a snapshot.
    pub fn states(&self) -> impl ExactSizeIterator<Item = (u8, ReceiverChannelState)> + '_ {
        self.channels
            .values()
            .map(|channel| (channel.prn, channel.state))
    }

    pub fn pvt_eligible_prns(&self) -> Vec<u8> {
        self.channels
            .iter()
            .filter_map(|(&prn, channel)| channel.state.pvt_eligible().then_some(prn))
            .collect()
    }

    pub fn snapshots(&self, active_tracking_prns: &[u8]) -> Vec<ReceiverChannelSnapshot> {
        self.snapshot_iter(|prn| active_tracking_prns.binary_search(&prn).is_ok())
            .collect()
    }

    fn snapshot_iter<'a>(
        &'a self,
        active: impl Fn(u8) -> bool + 'a,
    ) -> impl ExactSizeIterator<Item = ReceiverChannelSnapshot> + 'a {
        self.channels
            .values()
            .map(move |channel| ReceiverChannelSnapshot {
                prn: channel.prn,
                state: channel.state,
                last_doppler_hz: channel.last_doppler_hz,
                last_update_ms: channel.last_update_ms,
                pvt_eligible: channel.state.pvt_eligible(),
                tracking_active: active(channel.prn),
            })
    }

    pub fn reacquisition_prns(&self) -> Vec<u8> {
        self.channels
            .iter()
            .filter_map(|(&prn, channel)| {
                (channel.state == ReceiverChannelState::Lost).then_some(prn)
            })
            .collect()
    }

    pub fn absent_prns(&self) -> Vec<u8> {
        self.channels
            .iter()
            .filter_map(|(&prn, channel)| {
                matches!(channel.state, ReceiverChannelState::Absent).then_some(prn)
            })
            .collect()
    }

    fn ensure_channel(&mut self, prn: u8) -> &mut ReceiverChannel {
        self.channels
            .entry(prn)
            .or_insert_with(|| ReceiverChannel::new(prn))
    }
}

fn channel_observation_is_healthy(
    channel: &ReceiverChannel,
    observation: ChannelHealthObservation,
    admission: &ChannelAdmissionConfig,
) -> bool {
    if observation.pll_lock_metric < admission.min_pll_lock_metric
        || observation.cn0_db_hz < admission.min_cn0_db_hz
        || observation.dll_error_chips.abs() > admission.max_abs_dll_error_chips
        || observation.pll_error_cycles.abs() > admission.max_abs_pll_error_cycles
        || (admission.require_nav_time && !observation.nav_time_available)
        || (admission.require_ephemeris && !observation.ephemeris_available)
    {
        return false;
    }

    channel
        .last_doppler_hz
        .map(|last| (observation.doppler_hz - last).abs() <= admission.max_doppler_jump_hz)
        .unwrap_or(true)
}

#[derive(Debug, Clone)]
pub struct AcquisitionSchedulerConfig {
    pub cold_acq_interval_ms: u64,
    pub reacq_interval_ms: u64,
    pub reacq_doppler_max_offset_hz: f64,
    pub max_acq_prns_per_scan: usize,
    pub acq_window_ms: usize,
    pub doppler_max_hz: f64,
    pub doppler_step_hz: f64,
    pub threshold: f64,
    pub noncoherent_integrations: usize,
    pub fixed_prns: Option<Vec<u8>>,
}

impl Default for AcquisitionSchedulerConfig {
    fn default() -> Self {
        Self {
            cold_acq_interval_ms: 10_000,
            reacq_interval_ms: 1_000,
            reacq_doppler_max_offset_hz: 10_000.0,
            max_acq_prns_per_scan: 4,
            acq_window_ms: 10,
            doppler_max_hz: 10_000.0,
            doppler_step_hz: 250.0,
            threshold: 3.0,
            noncoherent_integrations: 10,
            fixed_prns: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcquisitionScanKind {
    Cold,
    Reacquisition,
}

/// Called with the original scan power before it is discarded. Observers can run
/// concurrently for different Doppler search groups.
pub type AcquisitionPowerObserver<'a> =
    dyn Fn(AcquisitionScanKind, &AcquisitionResult, AcquisitionPower<'_>) + Sync + 'a;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AcquisitionDopplerSearch {
    pub center_hz: f64,
    pub max_offset_hz: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AcquisitionScanPlan {
    pub kind: AcquisitionScanKind,
    pub prns: Vec<u8>,
    pub window_ms: usize,
    pub noncoherent_integrations: usize,
    doppler_searches: BTreeMap<u8, AcquisitionDopplerSearch>,
}

impl AcquisitionScanPlan {
    pub fn doppler_search(&self, prn: u8) -> Option<AcquisitionDopplerSearch> {
        self.doppler_searches.get(&prn).copied()
    }
}

#[derive(Debug, Clone)]
pub struct AcquisitionScheduler {
    config: AcquisitionSchedulerConfig,
    last_cold_scan_ms: Option<u64>,
    last_reacq_scan_ms: Option<u64>,
    cold_scan_cursor: u8,
    cold_scan_round_active: bool,
    reacq_scan_cursor: u8,
}

impl AcquisitionScheduler {
    pub fn new(config: AcquisitionSchedulerConfig) -> Self {
        Self {
            config,
            last_cold_scan_ms: None,
            last_reacq_scan_ms: None,
            cold_scan_cursor: 1,
            cold_scan_round_active: false,
            reacq_scan_cursor: 1,
        }
    }

    pub fn config(&self) -> &AcquisitionSchedulerConfig {
        &self.config
    }

    pub fn plan_scan(
        &mut self,
        now_ms: u64,
        manager: &ChannelManager,
    ) -> Option<AcquisitionScanPlan> {
        if self.interval_due(
            self.last_reacq_scan_ms,
            now_ms,
            self.config.reacq_interval_ms,
        ) {
            let prns = limited_rotating(
                manager.reacquisition_prns(),
                self.config.max_acq_prns_per_scan,
                self.reacq_scan_cursor,
            );
            if !prns.is_empty() {
                self.reacq_scan_cursor = next_prn_after(*prns.last().expect("non-empty batch"));
                self.last_reacq_scan_ms = Some(now_ms);
                return Some(self.plan(AcquisitionScanKind::Reacquisition, prns, manager));
            }
        }

        if self.cold_scan_round_active
            || self.interval_due(
                self.last_cold_scan_ms,
                now_ms,
                self.config.cold_acq_interval_ms,
            )
        {
            let candidates = sorted_unique(self.cold_candidates(manager));
            let prns = candidates
                .iter()
                .copied()
                .filter(|prn| *prn >= self.cold_scan_cursor)
                .take(self.config.max_acq_prns_per_scan)
                .collect::<Vec<_>>();
            if !prns.is_empty() {
                let last_prn = *prns.last().expect("non-empty batch");
                self.cold_scan_round_active = candidates.iter().any(|prn| *prn > last_prn);
                if self.cold_scan_round_active {
                    self.cold_scan_cursor = next_prn_after(last_prn);
                } else {
                    self.cold_scan_cursor = 1;
                    self.last_cold_scan_ms = Some(now_ms);
                }
                return Some(self.plan(AcquisitionScanKind::Cold, prns, manager));
            }
            self.cold_scan_cursor = 1;
            self.cold_scan_round_active = false;
            self.last_cold_scan_ms = Some(now_ms);
        }

        None
    }

    fn cold_candidates(&self, manager: &ChannelManager) -> Vec<u8> {
        if let Some(fixed_prns) = &self.config.fixed_prns {
            fixed_prns
                .iter()
                .copied()
                .filter(|prn| manager.state(*prn) == ReceiverChannelState::Absent)
                .collect()
        } else {
            manager.absent_prns()
        }
    }

    fn plan(
        &self,
        kind: AcquisitionScanKind,
        prns: Vec<u8>,
        manager: &ChannelManager,
    ) -> AcquisitionScanPlan {
        let doppler_searches = prns
            .iter()
            .copied()
            .map(|prn| {
                let search = match kind {
                    AcquisitionScanKind::Cold => AcquisitionDopplerSearch {
                        center_hz: 0.0,
                        max_offset_hz: self.config.doppler_max_hz,
                    },
                    AcquisitionScanKind::Reacquisition => AcquisitionDopplerSearch {
                        center_hz: if self.config.reacq_doppler_max_offset_hz
                            >= self.config.doppler_max_hz
                        {
                            0.0
                        } else {
                            manager
                                .channel(prn)
                                .and_then(|channel| channel.last_doppler_hz)
                                .unwrap_or(0.0)
                        },
                        max_offset_hz: self
                            .config
                            .reacq_doppler_max_offset_hz
                            .min(self.config.doppler_max_hz),
                    },
                };
                (prn, search)
            })
            .collect();
        AcquisitionScanPlan {
            kind,
            prns,
            window_ms: self.config.acq_window_ms,
            noncoherent_integrations: self.config.noncoherent_integrations,
            doppler_searches,
        }
    }

    fn interval_due(&self, last_ms: Option<u64>, now_ms: u64, interval_ms: u64) -> bool {
        last_ms
            .map(|last| now_ms.saturating_sub(last) >= interval_ms)
            .unwrap_or(true)
    }
}

fn sorted_unique(mut prns: Vec<u8>) -> Vec<u8> {
    prns.sort_unstable();
    prns.dedup();
    prns
}

fn prn_availability(prns: impl IntoIterator<Item = u8>) -> [bool; PRN_COUNT + 1] {
    let mut availability = [false; PRN_COUNT + 1];
    for prn in prns {
        if let Some(slot) = availability.get_mut(prn as usize).filter(|_| prn > 0) {
            *slot = true;
        }
    }
    availability
}

fn limited_rotating(prns: Vec<u8>, max_len: usize, cursor: u8) -> Vec<u8> {
    let prns = sorted_unique(prns);
    prns.iter()
        .copied()
        .filter(|prn| *prn >= cursor)
        .chain(prns.iter().copied().filter(|prn| *prn < cursor))
        .take(prns.len().min(max_len))
        .collect()
}

fn next_prn_after(prn: u8) -> u8 {
    if prn >= 32 {
        1
    } else {
        prn + 1
    }
}

fn acquire_prns_sequential(
    config: PcpsConfig,
    plan: &AcquisitionScanPlan,
    window: &[Complex<f64>],
    sample_index: u64,
    noncoherent_integrations: usize,
    observe: Option<&AcquisitionPowerObserver<'_>>,
) -> Vec<AcquisitionResult> {
    let mut results = plan
        .prns
        .iter()
        .map(|&prn| {
            let mut acquisition = PcpsAcquisition::new(pcps_config_for_prn(config, plan, prn));
            let mut observe = observe.map(|observe| {
                move |result: &AcquisitionResult, power: AcquisitionPower<'_>| {
                    observe(plan.kind, result, power);
                }
            });
            acquisition.acquire_observing_power(
                (prn - 1) as usize,
                window,
                sample_index,
                noncoherent_integrations,
                observe.as_mut().map(|observer| observer as &mut _),
            )
        })
        .collect::<Vec<_>>();
    // Match parallel event order even when a round-robin scan wraps at G32.
    results.sort_by_key(|result| result.prn);
    results
}

fn acquire_prns_parallel(
    parallel_pool: &ThreadPool,
    config: PcpsConfig,
    plan: &AcquisitionScanPlan,
    window: &[Complex<f64>],
    sample_index: u64,
    noncoherent_integrations: usize,
    observe: Option<&AcquisitionPowerObserver<'_>>,
) -> Vec<AcquisitionResult> {
    let groups = acquisition_groups(config, plan);
    let grouped_results = parallel_pool.install(|| {
        groups
            .par_iter()
            .map(|(group_config, prns)| {
                let mut acquisition = PcpsAcquisition::new(*group_config);
                let prn_indexes = prns
                    .iter()
                    .map(|prn| (prn - 1) as usize)
                    .collect::<Vec<_>>();
                let mut observe = observe.map(|observe| {
                    move |result: &AcquisitionResult, power: AcquisitionPower<'_>| {
                        observe(plan.kind, result, power);
                    }
                });
                acquisition.acquire_many_observing_power(
                    &prn_indexes,
                    window,
                    sample_index,
                    noncoherent_integrations,
                    observe.as_mut().map(|observer| observer as &mut _),
                )
            })
            .collect::<Vec<_>>()
    });
    let mut results = grouped_results.into_iter().flatten().collect::<Vec<_>>();
    results.sort_by_key(|result| result.prn);
    results
}

fn acquisition_groups(
    config: PcpsConfig,
    plan: &AcquisitionScanPlan,
) -> Vec<(PcpsConfig, Vec<u8>)> {
    let mut groups = BTreeMap::<(u64, u64), (PcpsConfig, Vec<u8>)>::new();
    for &prn in &plan.prns {
        let prn_config = pcps_config_for_prn(config, plan, prn);
        groups
            .entry((
                prn_config.doppler_center_hz.to_bits(),
                prn_config.doppler_max.to_bits(),
            ))
            .or_insert_with(|| (prn_config, Vec::new()))
            .1
            .push(prn);
    }
    groups.into_values().collect()
}

fn pcps_config_for_prn(mut config: PcpsConfig, plan: &AcquisitionScanPlan, prn: u8) -> PcpsConfig {
    if let Some(search) = plan.doppler_search(prn) {
        config.doppler_center_hz = search.center_hz;
        config.doppler_max = search.max_offset_hz;
    }
    config
}

#[derive(Debug, Clone)]
pub struct StreamingPvtConfig {
    pub iq_path: Option<PathBuf>,
    pub iq_format: IqFormat,
    pub sample_rate_hz: f64,
    pub intermediate_frequency_hz: f64,
    pub chunk_ms: usize,
    pub pvt_output_rate_ms: u64,
    pub average_doppler_over_pvt_epoch: bool,
    pub fixed_prns: Option<Vec<u8>>,
    pub rinex_nav: RinexNavConfig,
    pub acquisition: AcquisitionSchedulerConfig,
    pub parallel_acquisition: bool,
    pub parallel_tracking: bool,
    pub parallel_worker_threads: Option<usize>,
    pub channel_admission: ChannelAdmissionConfig,
    pub tracking: TrackingConfig,
    pub continuous_pvt: ContinuousPvtConfig,
    pub acquisition_ring_ms: usize,
    pub bit_sync_start_ms: u64,
    /// Optional front-end latency between a decoded navigation symbol and its tracking sample tag.
    pub nav_tow_tag_latency_ms: usize,
}

impl Default for StreamingPvtConfig {
    fn default() -> Self {
        let acquisition = AcquisitionSchedulerConfig::default();
        Self {
            iq_path: None,
            iq_format: IqFormat::Int16,
            sample_rate_hz: 4_000_000.0,
            intermediate_frequency_hz: 0.0,
            chunk_ms: 1,
            pvt_output_rate_ms: 1_000,
            average_doppler_over_pvt_epoch: true,
            fixed_prns: None,
            rinex_nav: RinexNavConfig::default(),
            acquisition_ring_ms: acquisition.acq_window_ms.max(20),
            acquisition,
            parallel_acquisition: true,
            parallel_tracking: true,
            parallel_worker_threads: None,
            channel_admission: ChannelAdmissionConfig::default(),
            tracking: TrackingConfig::default(),
            continuous_pvt: ContinuousPvtConfig::default(),
            bit_sync_start_ms: 2_000,
            nav_tow_tag_latency_ms: 0,
        }
    }
}

impl StreamingPvtConfig {
    pub const CTTC_SPAIN_GPS_L1_CA_PRNS: [u8; 5] = [1, 11, 17, 20, 32];
    pub const CTTC_SPAIN_APPROX_LLA_DEG_M: [f64; 3] = [41.2747, 1.9875, 60.0];

    pub fn cttc_fixed_prns(prns: Vec<u8>) -> Self {
        let acquisition = AcquisitionSchedulerConfig {
            fixed_prns: Some(prns.clone()),
            ..Default::default()
        };
        Self {
            fixed_prns: Some(prns),
            acquisition,
            ..Default::default()
        }
    }

    pub fn cttc_spain_real_data(iq_path: impl Into<PathBuf>) -> Self {
        let mut config = Self::cttc_fixed_prns(Self::CTTC_SPAIN_GPS_L1_CA_PRNS.to_vec());
        config.iq_path = Some(iq_path.into());
        config.iq_format = IqFormat::Int16;
        config.sample_rate_hz = 4_000_000.0;
        config.intermediate_frequency_hz = 0.0;
        config.chunk_ms = 20;
        config.pvt_output_rate_ms = 100;
        config.acquisition.acq_window_ms = 10;
        config.acquisition.noncoherent_integrations = 10;
        config.acquisition.cold_acq_interval_ms = 1;
        config.acquisition.max_acq_prns_per_scan = Self::CTTC_SPAIN_GPS_L1_CA_PRNS.len();
        config.acquisition.threshold = 3.0;
        config.acquisition_ring_ms = 10;
        config.continuous_pvt.integer_ms_ambiguity =
            Some(crate::pvt::IntegerMsAmbiguityConfig::default());
        let [latitude_deg, longitude_deg, altitude_m] = Self::CTTC_SPAIN_APPROX_LLA_DEG_M;
        config.continuous_pvt.initial_position_lla_rad = Some([
            latitude_deg.to_radians(),
            longitude_deg.to_radians(),
            altitude_m,
        ]);
        config.continuous_pvt.wls.raim_max_exclusions = 0;
        config
    }

    pub fn samples_per_ms(&self) -> usize {
        (self.sample_rate_hz / 1000.0).round() as usize
    }

    pub fn chunk_samples(&self) -> usize {
        self.chunk_ms.max(1) * self.samples_per_ms()
    }

    pub fn acquisition_ring_samples(&self) -> usize {
        self.acquisition_ring_ms.max(self.acquisition.acq_window_ms) * self.samples_per_ms()
    }

    pub fn acquisition_window_samples(&self) -> usize {
        self.acquisition.acq_window_ms * self.samples_per_ms()
    }

    pub fn doppler_epoch_window_samples(&self) -> u64 {
        self.pvt_output_rate_ms.max(1) * self.samples_per_ms().max(1) as u64
    }

    pub fn with_output_rate_ms(mut self, output_rate_ms: u64) -> Self {
        self.pvt_output_rate_ms = output_rate_ms.max(1);
        self
    }

    pub fn with_doppler_epoch_averaging(mut self, enabled: bool) -> Self {
        self.average_doppler_over_pvt_epoch = enabled;
        self
    }

    pub fn with_chunk_ms(mut self, chunk_ms: usize) -> Self {
        self.chunk_ms = chunk_ms.max(1);
        self
    }

    pub fn with_parallel_worker_threads(mut self, worker_threads: usize) -> Self {
        self.parallel_worker_threads = Some(worker_threads.max(1));
        self
    }
}

#[derive(Debug, Clone)]
pub struct StreamingPvtStateSnapshot {
    pub sample_index: u64,
    pub next_pvt_output_ms: u64,
    pub pvt_output_rate_ms: u64,
    pub average_doppler_over_pvt_epoch: bool,
    pub channels: Vec<ReceiverChannelSnapshot>,
}

#[derive(Debug, Clone)]
pub struct StreamingChannelNavState {
    pub prn: u8,
    pub tow_history: Vec<TowSample>,
    pub subframes_decoded: u32,
    pub last_subframe_ms: Option<u64>,
    pub last_subframe_sample: Option<u64>,
    pub last_tow_count: Option<u32>,
}

impl StreamingChannelNavState {
    fn new(prn: u8) -> Self {
        Self {
            prn,
            tow_history: Vec::new(),
            subframes_decoded: 0,
            last_subframe_ms: None,
            last_subframe_sample: None,
            last_tow_count: None,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StreamingNavState {
    pub ephemerides: BTreeMap<u8, Ephemeris>,
    pub ephemeris_catalog: EphemerisCatalog,
    pub ionosphere: IonoParams,
    pub ionosphere_source: Option<String>,
    pub rinex_nav_source: Option<String>,
    /// A verified copy of an LNAV issue used only to check or expand its week.
    pub rinex_week_source: Option<String>,
    pub channels: BTreeMap<u8, StreamingChannelNavState>,
}

impl StreamingNavState {
    pub fn channel(&self, prn: u8) -> Option<&StreamingChannelNavState> {
        self.channels.get(&prn)
    }

    pub fn tow_history(&self, prn: u8) -> Option<&[TowSample]> {
        self.channels
            .get(&prn)
            .map(|channel| channel.tow_history.as_slice())
    }

    fn channel_mut(&mut self, prn: u8) -> &mut StreamingChannelNavState {
        self.channels
            .entry(prn)
            .or_insert_with(|| StreamingChannelNavState::new(prn))
    }

    fn record_tow_sample(&mut self, prn: u8, sample: TowSample) {
        self.channel_mut(prn).tow_history.push(sample);
    }

    fn record_subframe(
        &mut self,
        prn: u8,
        now_ms: u64,
        rx_sample: u64,
        tow_count: u32,
        ephemeris: Option<Ephemeris>,
        ionosphere: Option<IonoParams>,
    ) {
        let channel = self.channel_mut(prn);
        channel.subframes_decoded += 1;
        channel.last_subframe_ms = Some(now_ms);
        channel.last_subframe_sample = Some(rx_sample);
        channel.last_tow_count = Some(tow_count);
        if let Some(ephemeris) = ephemeris {
            self.ephemerides.insert(prn, ephemeris);
        }
        if let Some(ionosphere) = ionosphere.filter(|params| params.valid) {
            self.ionosphere = ionosphere;
            self.ionosphere_source = Some("broadcast-page18".to_string());
        }
    }
}

#[derive(Debug, Clone)]
pub struct StreamingAcquisitionScan {
    pub plan: AcquisitionScanPlan,
    pub sample_index: u64,
    pub sample_count: usize,
}

#[derive(Debug, Clone)]
pub struct StreamingAcquisitionScanResult {
    pub scan: StreamingAcquisitionScan,
    pub results: Vec<AcquisitionResult>,
}

#[derive(Debug, Clone)]
pub struct StreamingTrackingUpdate {
    pub prn: u8,
    pub now_ms: u64,
    pub output: TrackingOutput,
    pub state: ReceiverChannelState,
}

#[derive(Debug, Clone)]
pub struct StreamingBitSyncUpdate {
    pub prn: u8,
    pub now_ms: u64,
    pub boundary_ms: usize,
}

#[derive(Debug, Clone)]
pub struct StreamingNavSymbol {
    pub prn: u8,
    pub now_ms: u64,
    pub symbol: f64,
    pub decoded_tow_sow: Option<f64>,
    pub rx_sample: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct StreamingNavDecode {
    pub prn: u8,
    pub now_ms: u64,
    pub rx_sample: u64,
    pub subframe_id: u8,
    pub tow_count: u32,
    pub ephemeris: Option<Box<Ephemeris>>,
    pub ionosphere: Option<IonoParams>,
}

#[derive(Debug, Clone)]
pub enum StreamingPvtEvent {
    AcquisitionScanPlanned(StreamingAcquisitionScan),
    AcquisitionScanCompleted(StreamingAcquisitionScanResult),
    TrackingBatch(Vec<StreamingTrackingUpdate>),
    BitSyncUpdated(StreamingBitSyncUpdate),
    NavSymbolReady(StreamingNavSymbol),
    NavSubframeDecoded(Box<StreamingNavDecode>),
    PvtOutput(Box<PvtEpochOutput>),
}

#[derive(Debug)]
pub enum StreamingPvtError {
    MissingIqPath,
    Io(io::Error),
}

impl From<io::Error> for StreamingPvtError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone)]
pub struct StreamingPvtReadStep {
    pub start_sample_index: u64,
    pub samples_read: usize,
    pub now_ms: u64,
    pub state: StreamingPvtStateSnapshot,
    pub events: Vec<StreamingPvtEvent>,
}

#[derive(Debug, Clone, Default)]
pub struct StreamingPvtRunSummary {
    pub samples_read: usize,
    pub steps: usize,
    pub events_emitted: usize,
    pub event_counts: StreamingPvtEventCounts,
    pub final_state: Option<StreamingPvtStateSnapshot>,
    pub latest_pvt_output: Option<PvtEpochOutput>,
}

impl StreamingPvtRunSummary {
    pub fn ms_read(&self, sample_rate_hz: f64) -> f64 {
        self.samples_read as f64 * 1000.0 / sample_rate_hz
    }

    fn observe_events(&mut self, events: &[StreamingPvtEvent]) {
        self.events_emitted += events.len();
        self.event_counts.observe_events(events);
        if let Some(output) = events.iter().rev().find_map(|event| match event {
            StreamingPvtEvent::PvtOutput(output) => Some((**output).clone()),
            _ => None,
        }) {
            self.latest_pvt_output = Some(output);
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StreamingPvtEventCounts {
    pub acquisition_scans_planned: usize,
    pub acquisition_scans_completed: usize,
    pub acquisition_detections: usize,
    pub tracking_updates: usize,
    pub bit_sync_updates: usize,
    pub nav_symbols: usize,
    pub nav_subframes: usize,
    pub pvt_outputs: usize,
}

impl StreamingPvtEventCounts {
    pub fn observe_events(&mut self, events: &[StreamingPvtEvent]) {
        for event in events {
            self.observe_event(event);
        }
    }

    pub fn observe_event(&mut self, event: &StreamingPvtEvent) {
        match event {
            StreamingPvtEvent::AcquisitionScanPlanned(_) => {
                self.acquisition_scans_planned += 1;
            }
            StreamingPvtEvent::AcquisitionScanCompleted(result) => {
                self.acquisition_scans_completed += 1;
                self.acquisition_detections += result
                    .results
                    .iter()
                    .filter(|result| result.detected)
                    .count();
            }
            StreamingPvtEvent::TrackingBatch(updates) => {
                self.tracking_updates += updates.len();
            }
            StreamingPvtEvent::BitSyncUpdated(_) => {
                self.bit_sync_updates += 1;
            }
            StreamingPvtEvent::NavSymbolReady(_) => {
                self.nav_symbols += 1;
            }
            StreamingPvtEvent::NavSubframeDecoded(_) => {
                self.nav_subframes += 1;
            }
            StreamingPvtEvent::PvtOutput(_) => {
                self.pvt_outputs += 1;
            }
        }
    }
}

struct ActiveTrackingChannel {
    tracker: DllPllTracking,
    started_ms: u64,
    bit_sync: BitSynchronizer,
    nav: NavDecoder,
    collector: EphemerisCollector,
    bit_boundary: Option<usize>,
    clock: LnavClock,
    prior_edge: Option<TowSample>,
    doppler_history: VecDeque<DopplerHistorySample>,
    previous_tracking_output: Option<TrackingOutput>,
    latest_tracking_output: Option<TrackingOutput>,
}

impl ActiveTrackingChannel {
    fn new(tracker: DllPllTracking, started_ms: u64) -> Self {
        Self {
            tracker,
            started_ms,
            bit_sync: BitSynchronizer::new(),
            nav: NavDecoder::new(),
            collector: EphemerisCollector::new(),
            bit_boundary: None,
            clock: LnavClock::default(),
            prior_edge: None,
            doppler_history: VecDeque::new(),
            previous_tracking_output: None,
            latest_tracking_output: None,
        }
    }

    fn pull_in_complete(&self, now_ms: u64, pull_in_ms: u64) -> bool {
        now_ms.saturating_sub(self.started_ms) >= pull_in_ms
    }

    fn set_bit_boundary(&mut self, boundary: usize, sync_start_ms: u64) {
        self.bit_boundary = Some(boundary % 20);
        let elapsed = self
            .bit_sync
            .locked()
            .then(|| (self.bit_sync.current_phase() + 19 - boundary % 20) % 20);
        self.clock.synchronize(elapsed);
        self.tracker
            .set_bit_boundary_from_sync(boundary, sync_start_ms as usize);
    }
}

#[derive(Default)]
struct ActiveTrackingChannels {
    entries: Vec<(u8, ActiveTrackingChannel)>,
}

impl ActiveTrackingChannels {
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn prns(&self) -> impl Iterator<Item = u8> + '_ {
        self.entries.iter().map(|(prn, _)| *prn)
    }

    fn get(&self, prn: &u8) -> Option<&ActiveTrackingChannel> {
        self.index_of(*prn).ok().map(|index| &self.entries[index].1)
    }

    fn get_mut(&mut self, prn: &u8) -> Option<&mut ActiveTrackingChannel> {
        self.index_of(*prn)
            .ok()
            .map(|index| &mut self.entries[index].1)
    }

    fn insert(&mut self, prn: u8, channel: ActiveTrackingChannel) -> Option<ActiveTrackingChannel> {
        match self.index_of(prn) {
            Ok(index) => Some(std::mem::replace(&mut self.entries[index].1, channel)),
            Err(index) => {
                self.entries.insert(index, (prn, channel));
                None
            }
        }
    }

    fn remove(&mut self, prn: &u8) -> Option<ActiveTrackingChannel> {
        self.index_of(*prn)
            .ok()
            .map(|index| self.entries.remove(index).1)
    }

    fn index_of(&self, prn: u8) -> Result<usize, usize> {
        self.entries
            .binary_search_by_key(&prn, |(entry_prn, _)| *entry_prn)
    }
}

struct StreamingTrackingStepResult {
    correlator_elapsed: Duration,
    nav_elapsed: Duration,
    prn: u8,
    output: TrackingOutput,
    admission_ready: bool,
    pre_update_events: Vec<StreamingPvtEvent>,
    nav_events: Vec<StreamingPvtEvent>,
}

#[derive(Debug, Clone, Copy)]
struct DopplerHistorySample {
    rx_sample: f64,
    doppler_hz: f64,
}

fn average_epoch_doppler(
    history: &VecDeque<DopplerHistorySample>,
    common_rx_sample: f64,
    window_samples: f64,
) -> Option<f64> {
    let epoch_start = common_rx_sample - window_samples.max(1.0);
    let mut sum = 0.0;
    let mut count = 0usize;
    for sample in history {
        if sample.rx_sample > epoch_start && sample.rx_sample <= common_rx_sample {
            sum += sample.doppler_hz;
            count += 1;
        }
    }
    (count > 0).then_some(sum / count as f64)
}

fn interpolate_tracking_doppler(
    previous: &TrackingOutput,
    current: &TrackingOutput,
    common_rx_sample: f64,
) -> Option<f64> {
    let previous_rx_sample = previous.sample_counter as f64;
    let current_rx_sample = current.sample_counter as f64;
    if current_rx_sample <= previous_rx_sample
        || !(previous_rx_sample..=current_rx_sample).contains(&common_rx_sample)
    {
        return None;
    }
    let factor = (common_rx_sample - previous_rx_sample) / (current_rx_sample - previous_rx_sample);
    Some(
        previous.carrier_doppler_hz
            + (current.carrier_doppler_hz - previous.carrier_doppler_hz) * factor,
    )
}

/// Opt-in elapsed times. Worker durations overlap the tracking batch wall clock.
#[derive(Debug, Default, Clone)]
pub struct StreamingTiming {
    pub pcps: Duration,
    /// Includes scheduling, bit sync, symbol decoding and serial state updates.
    pub tracking_batch: Duration,
    /// Tail of a parallel batch after the caller finishes its local work.
    pub tracking_join_wait: Duration,
    /// Sum of DLL/PLL process calls across workers, excluding navigation.
    pub correlator_workers: Duration,
    /// Sum across channel workers, including bit sync.
    pub nav_workers: Duration,
    pub nav_merge: Duration,
    pub pvt: Duration,
    pub raw_observations: usize,
    /// Count individual code-period corrections retained by the PVT solver.
    pub integer_ms_adjustments: usize,
    observation_digest: DefaultHasher,
    pub snapshot: Duration,
    /// Signal millisecond and elapsed time since enable_timing().
    pub first_fix: Option<(u64, Duration)>,
}

impl StreamingTiming {
    /// Ordered, same-build fingerprint before smoothing or ambiguity resolution.
    pub fn observation_hash(&self) -> u64 {
        self.observation_digest.finish()
    }

    fn observe_epoch(&mut self, sample: f64, epoch: &PseudorangeEpoch) {
        let hash = &mut self.observation_digest;
        hash.write_u64(sample.to_bits());
        hash.write_usize(epoch.pseudoranges.len());
        self.raw_observations += epoch.pseudoranges.len();
        for obs in &epoch.pseudoranges {
            hash.write_u8(obs.prn);
            for value in [
                obs.pseudorange_m,
                obs.transmit_time_sow,
                obs.receive_time_sow,
                obs.cn0_db_hz,
                obs.doppler_hz,
                obs.tracking_jitter_chips,
            ] {
                hash.write_u64(value.to_bits());
            }
        }
    }
}

/// Diagnostic correlations for one channel in the last L1 C/A window.
pub struct TrackingProfile {
    pub sides_i: [f64; 2],
    pub taps: Vec<Complex<f64>>,
}

pub struct StreamingPvtRunner {
    timing: Option<(Instant, StreamingTiming)>,
    config: StreamingPvtConfig,
    channels: ChannelManager,
    acquisition_scheduler: AcquisitionScheduler,
    acquisition_ring: AcquisitionRingBuffer,
    acquisition_window_scratch: Vec<Complex<f64>>,
    parallel_pool: ThreadPool,
    active_tracking: ActiveTrackingChannels,
    tracking_steps: Vec<Option<StreamingTrackingStepResult>>,
    nav_state: StreamingNavState,
    week_catalog: Option<crate::nav::RinexEphemerisFallback>,
    continuous_pvt: ContinuousPvtRunner,
    next_pvt_output_ms: u64,
    next_pvt_epoch_index: usize,
}

impl StreamingPvtRunner {
    pub fn enable_timing(&mut self) {
        self.timing = Some((Instant::now(), StreamingTiming::default()));
    }

    pub fn timing(&self) -> Option<&StreamingTiming> {
        self.timing.as_ref().map(|(_, timing)| timing)
    }

    pub fn new(config: StreamingPvtConfig) -> Self {
        let prns = config
            .fixed_prns
            .clone()
            .unwrap_or_else(|| (1..=32).collect());
        let channels = ChannelManager::new(prns, config.channel_admission.clone());
        let acquisition_scheduler = AcquisitionScheduler::new(config.acquisition.clone());
        let acquisition_ring = AcquisitionRingBuffer::new(config.acquisition_ring_samples(), 0);
        let acquisition_window_scratch = Vec::with_capacity(config.acquisition_window_samples());
        let available_threads = std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1);
        let parallel_worker_threads = config.parallel_worker_threads.unwrap_or_else(|| {
            available_threads.min(config.acquisition.max_acq_prns_per_scan.max(4))
        });
        let parallel_pool = ThreadPoolBuilder::new()
            .num_threads(parallel_worker_threads.max(1))
            .thread_name(|index| format!("gnsscope-dsp-{index}"))
            .build()
            .expect("GNSScope DSP worker pool should start");
        let continuous_pvt = ContinuousPvtRunner::new(config.continuous_pvt.clone());
        let next_pvt_output_ms = config.pvt_output_rate_ms.max(1);
        let mut runner = Self {
            timing: None,
            config,
            channels,
            acquisition_scheduler,
            acquisition_ring,
            acquisition_window_scratch,
            parallel_pool,
            active_tracking: ActiveTrackingChannels::default(),
            tracking_steps: Vec::new(),
            nav_state: StreamingNavState::default(),
            week_catalog: None,
            continuous_pvt,
            next_pvt_output_ms,
            next_pvt_epoch_index: 0,
        };
        if let Some(path) = runner.config.iq_path.clone() {
            runner.load_configured_rinex_nav_for_iq_path(&path);
        }
        runner
    }

    pub fn config(&self) -> &StreamingPvtConfig {
        &self.config
    }

    pub fn channels(&self) -> &ChannelManager {
        &self.channels
    }

    pub fn channels_mut(&mut self) -> &mut ChannelManager {
        &mut self.channels
    }

    pub fn state_snapshot(&self) -> StreamingPvtStateSnapshot {
        StreamingPvtStateSnapshot {
            sample_index: self.acquisition_ring.next_sample_index(),
            next_pvt_output_ms: self.next_pvt_output_ms,
            pvt_output_rate_ms: self.config.pvt_output_rate_ms,
            average_doppler_over_pvt_epoch: self.config.average_doppler_over_pvt_epoch,
            channels: self.channel_snapshots().collect(),
        }
    }

    pub fn channel_snapshots(&self) -> impl ExactSizeIterator<Item = ReceiverChannelSnapshot> + '_ {
        self.channels
            .snapshot_iter(|prn| self.active_tracking.get(&prn).is_some())
    }

    pub fn active_tracking_prns(&self) -> Vec<u8> {
        self.active_tracking.prns().collect()
    }

    /// Supply the last tracking window unchanged. Results stay in request order,
    /// including gaps for channels without a replica at this absolute sample.
    pub fn tracking_profiles(
        &self,
        prns: &[u8],
        start: u64,
        samples: &[Complex<f64>],
        delays: &[f64],
    ) -> Vec<Option<TrackingProfile>> {
        let channels = &self.active_tracking;
        let read = |prn: &u8| {
            let (sides_i, taps) = channels.get(prn)?.tracker.monitor(start, samples, delays)?;
            Some(TrackingProfile { sides_i, taps })
        };
        if self.config.parallel_tracking && prns.len() > 1 {
            self.parallel_pool
                .install(|| prns.par_iter().map(read).collect())
        } else {
            prns.iter().map(read).collect()
        }
    }

    pub fn nav_state(&self) -> &StreamingNavState {
        &self.nav_state
    }

    /// Opt in to checking the date against matching LNAV issues only. The
    /// existing RINEX fallback, when active, already checks its selected orbits.
    pub fn identify_week_from_adjacent_nav(&mut self) {
        if self.nav_state.ephemeris_catalog.is_empty() {
            self.week_catalog = self
                .config
                .iq_path
                .as_deref()
                .and_then(crate::nav::source::adjacent_week_catalog);
        }
    }

    pub fn load_configured_rinex_nav_for_iq_path(&mut self, iq_path: &Path) -> bool {
        let Some(capabilities) =
            load_optional_rinex_nav_capabilities(iq_path, &self.config.rinex_nav)
        else {
            return false;
        };

        if let Some(ionosphere) = capabilities.iono.filter(|params| params.valid) {
            self.nav_state.ionosphere = ionosphere;
            self.nav_state.ionosphere_source = Some(capabilities.candidate.source_label.clone());
        }
        self.nav_state.ephemeris_catalog = capabilities.ephemeris_catalog;
        self.nav_state.rinex_nav_source = Some(capabilities.candidate.path.display().to_string());
        true
    }

    pub fn tracking_channel_snapshots(&self) -> Vec<TrackingChannelSnapshot<'_>> {
        self.tracking_channel_snapshots_at(self.acquisition_ring.next_sample_index() as f64)
    }

    pub fn tracking_channel_snapshots_at(
        &self,
        common_rx_sample: f64,
    ) -> Vec<TrackingChannelSnapshot<'_>> {
        self.channels
            .pvt_eligible_prns()
            .into_iter()
            .filter_map(|prn| {
                let active = self.active_tracking.get(&prn)?;
                let output = active.latest_tracking_output.as_ref()?;
                let nav = self.nav_state.channel(prn)?;
                let doppler_hz = self
                    .config
                    .average_doppler_over_pvt_epoch
                    .then(|| {
                        average_epoch_doppler(
                            &active.doppler_history,
                            common_rx_sample,
                            self.config.doppler_epoch_window_samples() as f64,
                        )
                    })
                    .flatten()
                    .or_else(|| {
                        active
                            .previous_tracking_output
                            .as_ref()
                            .and_then(|previous| {
                                interpolate_tracking_doppler(previous, output, common_rx_sample)
                            })
                    })
                    .unwrap_or(output.carrier_doppler_hz);
                let (counter, rem, history) = match active.clock.tags.as_ref() {
                    Some(tags) => (output.sample_counter, 0.0, tags.as_slice()),
                    None if active.prior_edge.is_some() => return None,
                    None => (
                        output.tracking_sample_counter,
                        output.rem_code_phase_samples,
                        nav.tow_history.as_slice(),
                    ),
                };
                Some(TrackingChannelSnapshot {
                    prn,
                    tow_count: nav.last_tow_count?,
                    how_epoch_rx_sample: nav.last_subframe_sample? as f64,
                    code_phase_chips: output.code_phase_chips,
                    tracking_sample_counter: counter,
                    rem_code_phase_samples: rem,
                    tow_history: history,
                    cn0_db_hz: output.cn0_db_hz,
                    doppler_hz,
                    tracking_jitter_chips: output.dll_error.abs(),
                })
            })
            .collect()
    }

    pub fn observables_input(&self, common_rx_sample: f64) -> ObservablesInputSet<'_> {
        let snapshots = self.tracking_channel_snapshots_at(common_rx_sample);
        ObservablesInputBuilder::new(common_rx_sample, self.config.sample_rate_hz)
            .with_channel_snapshots(&snapshots)
            .build_with_measured_phase(|prn| {
                self.active_tracking
                    .get(&prn)
                    .is_some_and(|active| active.clock.tags.is_some())
            })
    }

    pub fn observables_input_at_latest_sample(&self) -> ObservablesInputSet<'_> {
        self.observables_input(self.acquisition_ring.next_sample_index() as f64)
    }

    pub fn pseudorange_epoch_at(&self, common_rx_sample: f64) -> Option<PseudorangeEpoch> {
        let inputs = self.observables_input(common_rx_sample);
        PseudorangeEpoch::from_observables_input(
            &inputs,
            common_rx_sample,
            self.config.sample_rate_hz,
            0.075,
        )
    }

    pub fn pseudorange_epoch_at_latest_sample(&self) -> Option<PseudorangeEpoch> {
        self.pseudorange_epoch_at(self.acquisition_ring.next_sample_index() as f64)
    }

    pub fn solve_pvt_epoch_at(&mut self, common_rx_sample: f64) -> Option<PvtEpochOutput> {
        let Some(epoch) = self.pseudorange_epoch_at(common_rx_sample) else {
            self.continuous_pvt.reset_after_outage();
            return None;
        };
        if let Some((_, timing)) = &mut self.timing {
            timing.observe_epoch(common_rx_sample, &epoch);
        }
        let sample = crate::pvt::continuous::SampleTime {
            elapsed_s: common_rx_sample / self.config.sample_rate_hz,
            doppler_average_s: self.config.average_doppler_over_pvt_epoch.then(|| {
                self.config.doppler_epoch_window_samples() as f64 / self.config.sample_rate_hz
            }),
        };
        let mut result = self.continuous_pvt.solve_streaming_epoch(
            &epoch,
            sample,
            &self.nav_state.ephemerides,
            &self.nav_state.ephemeris_catalog,
            &self.nav_state.ionosphere,
        )?;
        if let Some(file) = &self.week_catalog {
            let matched = result.match_rinex_week(
                &self.nav_state.ephemerides,
                &file.catalog,
                &self.config.continuous_pvt.ephemeris_selection,
            );
            self.nav_state.rinex_week_source =
                matched.then(|| file.candidate.path.display().to_string());
        }
        if let Some((_, timing)) = &mut self.timing {
            timing.integer_ms_adjustments += epoch
                .pseudoranges
                .iter()
                .zip(&result.raw_pseudoranges)
                .filter(|(a, b)| a.pseudorange_m.to_bits() != b.pseudorange_m.to_bits())
                .count();
        }
        let mut output = result.to_output();
        output.epoch_index = self.next_pvt_epoch_index;
        self.next_pvt_epoch_index += 1;
        Some(output)
    }

    pub fn solve_pvt_epoch_at_latest_sample(&mut self) -> Option<PvtEpochOutput> {
        self.solve_pvt_epoch_at(self.acquisition_ring.next_sample_index() as f64)
    }

    pub fn solve_and_maybe_emit_pvt(&mut self, now_ms: u64) -> Option<StreamingPvtEvent> {
        if now_ms < self.next_pvt_output_ms {
            return None;
        }
        let start = self.timing().map(|_| Instant::now());
        let output = self.solve_pvt_epoch_at_latest_sample();
        if let (Some((origin, timing)), Some(start)) = (&mut self.timing, start) {
            timing.pvt += start.elapsed();
            if timing.first_fix.is_none() && output.as_ref().is_some_and(|o| o.quality.converged) {
                timing.first_fix = Some((now_ms, origin.elapsed()));
            }
        }
        self.maybe_emit_pvt(now_ms, output)
    }

    pub fn set_tracking_bit_boundary(&mut self, prn: u8, boundary: usize) -> bool {
        if let Some(active) = self.active_tracking.get_mut(&prn) {
            active.set_bit_boundary(boundary, self.config.bit_sync_start_ms);
            true
        } else {
            false
        }
    }

    pub fn ingest_samples(
        &mut self,
        samples: &[Complex<f64>],
        now_ms: u64,
    ) -> Vec<StreamingPvtEvent> {
        self.ingest_samples_observing_power(samples, now_ms, None)
    }

    fn ingest_samples_observing_power(
        &mut self,
        samples: &[Complex<f64>],
        now_ms: u64,
        observe: Option<&AcquisitionPowerObserver<'_>>,
    ) -> Vec<StreamingPvtEvent> {
        self.acquisition_ring.push_samples(samples);
        let mut events = Vec::new();
        if let Some(scan) = self.plan_acquisition_scan(now_ms) {
            events.push(StreamingPvtEvent::AcquisitionScanPlanned(scan.clone()));
            if let Some(result) =
                self.execute_acquisition_scan_observing_power(&scan, now_ms, observe)
            {
                events.push(StreamingPvtEvent::AcquisitionScanCompleted(result));
            }
        }
        events
    }

    pub fn plan_acquisition_scan(&mut self, now_ms: u64) -> Option<StreamingAcquisitionScan> {
        let sample_count = self.config.acquisition_window_samples();
        if self.acquisition_ring.len() < sample_count {
            return None;
        }
        let plan = self
            .acquisition_scheduler
            .plan_scan(now_ms, &self.channels)?;
        let (sample_index, _) = self.acquisition_ring.latest_window(sample_count)?;
        for prn in &plan.prns {
            self.channels.set_acquiring(*prn, now_ms);
        }
        Some(StreamingAcquisitionScan {
            plan,
            sample_index,
            sample_count,
        })
    }

    pub fn acquisition_window_for_scan(
        &self,
        scan: &StreamingAcquisitionScan,
    ) -> Option<(u64, Vec<Complex<f64>>)> {
        let (sample_index, window) = self.acquisition_ring.latest_window(scan.sample_count)?;
        (sample_index == scan.sample_index).then_some((sample_index, window))
    }

    pub fn execute_acquisition_scan(
        &mut self,
        scan: &StreamingAcquisitionScan,
        now_ms: u64,
    ) -> Option<StreamingAcquisitionScanResult> {
        self.execute_acquisition_scan_observing_power(scan, now_ms, None)
    }

    fn execute_acquisition_scan_observing_power(
        &mut self,
        scan: &StreamingAcquisitionScan,
        now_ms: u64,
        observe: Option<&AcquisitionPowerObserver<'_>>,
    ) -> Option<StreamingAcquisitionScanResult> {
        let sample_index = self
            .acquisition_ring
            .copy_latest_window(scan.sample_count, &mut self.acquisition_window_scratch)?;
        if sample_index != scan.sample_index {
            return None;
        }
        let window = self.acquisition_window_scratch.as_slice();
        let start = self.timing().map(|_| Instant::now());
        let results = if self.config.parallel_acquisition && scan.plan.prns.len() > 1 {
            acquire_prns_parallel(
                &self.parallel_pool,
                self.pcps_config(),
                &scan.plan,
                window,
                sample_index,
                scan.plan.noncoherent_integrations,
                observe,
            )
        } else {
            acquire_prns_sequential(
                self.pcps_config(),
                &scan.plan,
                window,
                sample_index,
                scan.plan.noncoherent_integrations,
                observe,
            )
        };

        if let (Some((_, timing)), Some(start)) = (&mut self.timing, start) {
            timing.pcps += start.elapsed();
        }
        for result in &results {
            if result.detected {
                self.accept_acquisition(result.clone(), now_ms);
            } else {
                self.reject_acquisition(result.prn, now_ms);
            }
        }

        Some(StreamingAcquisitionScanResult {
            scan: scan.clone(),
            results,
        })
    }

    fn pcps_config(&self) -> PcpsConfig {
        PcpsConfig {
            fs: self.config.sample_rate_hz,
            if_freq: self.config.intermediate_frequency_hz,
            doppler_max: self.config.acquisition.doppler_max_hz,
            doppler_step: self.config.acquisition.doppler_step_hz,
            noncoherent_integrations: self.config.acquisition.noncoherent_integrations,
            threshold: self.config.acquisition.threshold,
            ..Default::default()
        }
    }

    fn tracking_config(&self) -> TrackingConfig {
        TrackingConfig {
            fs: self.config.sample_rate_hz,
            if_freq: self.config.intermediate_frequency_hz,
            ..self.config.tracking.clone()
        }
    }

    pub fn accept_acquisition(&mut self, result: AcquisitionResult, now_ms: u64) {
        if result.detected {
            // A scan names the start of its whole search window. Tracking
            // consumes only its final millisecond as the first integration.
            let first_sample = self
                .acquisition_ring
                .next_sample_index()
                .saturating_sub(self.config.samples_per_ms() as u64)
                .max(result.sample_index);
            let prior_edge = self
                .nav_state
                .tow_history(result.prn)
                .and_then(|h| h.last().copied());
            // The fresh PCPS detection still determines the ambiguity bin.
            // On a brief outage its centre can be half a step away from the
            // carrier. Reuse the recent lock only inside that same bin.
            let doppler = self
                .channels
                .channel(result.prn)
                .filter(|c| c.state.needs_reacquisition())
                .and_then(|c| c.last_doppler_hz)
                .filter(|hz| {
                    prior_edge.is_some_and(|edge| {
                        let age = first_sample as f64 - edge.rx_sample;
                        (0.0..=self.config.sample_rate_hz).contains(&age)
                            && (hz - result.doppler_hz).abs()
                                <= self.config.acquisition.doppler_step_hz * 0.5
                    })
                })
                .unwrap_or(result.doppler_hz);
            let tracker = DllPllTracking::new(
                (result.prn - 1) as usize,
                doppler,
                result.code_phase_chips,
                self.tracking_config(),
                first_sample,
            );
            let mut active = ActiveTrackingChannel::new(tracker, now_ms);
            active.prior_edge = prior_edge;
            // A bridged LNAV edge cannot restore the missing carrier samples.
            self.continuous_pvt.reset_carrier_arc(result.prn);
            self.active_tracking.insert(result.prn, active);
        }
        self.channels.accept_acquisition(result, now_ms);
    }

    pub fn reject_acquisition(&mut self, prn: u8, now_ms: u64) {
        self.active_tracking.remove(&prn);
        self.channels.reject_acquisition(prn, now_ms);
    }

    pub fn observe_tracking(
        &mut self,
        prn: u8,
        observation: ChannelHealthObservation,
        now_ms: u64,
    ) -> ReceiverChannelState {
        self.channels.observe_tracking(prn, observation, now_ms)
    }

    pub fn process_tracking_ms(
        &mut self,
        samples: &[Complex<f64>],
        now_ms: u64,
        nav_time_available: impl Fn(u8) -> bool,
        ephemeris_available: impl Fn(u8) -> bool,
    ) -> Vec<StreamingPvtEvent> {
        let bit_sync_start_ms = self.config.bit_sync_start_ms;
        let nav_tow_tag_latency_ms = self.config.nav_tow_tag_latency_ms;
        let samples_per_ms = self.config.samples_per_ms();
        let doppler_window_samples = self.config.doppler_epoch_window_samples() as f64;
        let start = self.timing().map(|_| Instant::now());
        let step_context = TrackingStepContext {
            measure: start.is_some(),
            now_ms,
            bit_sync_start_ms,
            nav_tow_tag_latency_ms,
            samples_per_ms,
            doppler_window_samples,
        };
        let count = self.active_tracking.len();
        let mut steps = std::mem::take(&mut self.tracking_steps);
        steps.resize_with(count, || None);
        // A pair is one SIMD job on NEON. Elsewhere give Rayon independent
        // scalar jobs. Keep tiny batches on the caller and never exceed the
        // configured concurrency, including the caller.
        let width = DllPllTracking::BATCH_WIDTH;
        let groups = count / width;
        let workers = self.parallel_pool.current_num_threads().min(groups);
        let run = |channels: &mut [(u8, ActiveTrackingChannel)],
                   slots: &mut [Option<StreamingTrackingStepResult>]| {
            track_partition(channels, slots, samples, step_context);
        };
        let channels = &mut self.active_tracking.entries;
        if self.config.parallel_tracking && workers > 1 && (count > 2 || samples.len() > 4000) {
            // Place an odd scalar tail on the caller, overlapping worker wakeup.
            let local = if !count.is_multiple_of(width) {
                width * (groups / workers) + count % width
            } else {
                width * groups.div_ceil(workers)
            };
            let (head, mut rest) = channels.split_at_mut(local);
            let (first, mut tail) = steps.split_at_mut(local);
            let join_start = self.parallel_pool.in_place_scope(|scope| {
                for remaining in (1..workers).rev() {
                    let chunk = width * (rest.len() / width).div_ceil(remaining);
                    let (group, next) = rest.split_at_mut(chunk);
                    let (slots, other) = tail.split_at_mut(chunk);
                    scope.spawn(move |_| run(group, slots));
                    rest = next;
                    tail = other;
                }
                run(head, first);
                step_context.measure.then(Instant::now)
            });
            if let (Some((_, timing)), Some(join)) = (&mut self.timing, join_start) {
                timing.tracking_join_wait += join.elapsed();
            }
        } else {
            run(channels, &mut steps);
        }
        let mut events = Vec::new();
        let mut tracking_updates = Vec::with_capacity(count);
        let mut nav_events = Vec::new();
        let mut stopped_prns = Vec::new();

        for slot in &mut steps {
            let step = slot.take().expect("one step per active channel");
            events.extend(step.pre_update_events);

            let state = if step.admission_ready {
                let observation = ChannelHealthObservation::from_tracking_output(
                    &step.output,
                    nav_time_available(step.prn),
                    ephemeris_available(step.prn),
                );
                self.channels
                    .observe_tracking(step.prn, observation, now_ms)
            } else {
                self.channels.state(step.prn)
            };
            if matches!(
                state,
                ReceiverChannelState::Lost | ReceiverChannelState::Absent
            ) {
                stopped_prns.push(step.prn);
            }
            tracking_updates.push(StreamingTrackingUpdate {
                prn: step.prn,
                now_ms,
                output: step.output,
                state,
            });
            let merge = (start.is_some() && !step.nav_events.is_empty()).then(Instant::now);
            for event in &step.nav_events {
                self.record_nav_event(event);
            }
            if let Some((_, timing)) = &mut self.timing {
                timing.correlator_workers += step.correlator_elapsed;
                timing.nav_workers += step.nav_elapsed;
                if let Some(merge) = merge {
                    timing.nav_merge += merge.elapsed();
                }
            }
            nav_events.extend(step.nav_events);
        }
        self.tracking_steps = steps;
        if !tracking_updates.is_empty() {
            events.push(StreamingPvtEvent::TrackingBatch(tracking_updates));
        }
        events.extend(nav_events);

        for prn in stopped_prns {
            self.active_tracking.remove(&prn);
        }

        if let (Some((_, timing)), Some(start)) = (&mut self.timing, start) {
            timing.tracking_batch += start.elapsed();
        }
        events
    }

    pub fn maybe_emit_pvt(
        &mut self,
        now_ms: u64,
        output: Option<PvtEpochOutput>,
    ) -> Option<StreamingPvtEvent> {
        if now_ms < self.next_pvt_output_ms {
            return None;
        }
        while now_ms >= self.next_pvt_output_ms {
            self.next_pvt_output_ms += self.config.pvt_output_rate_ms.max(1);
        }
        output.map(|output| StreamingPvtEvent::PvtOutput(Box::new(output)))
    }

    fn record_nav_event(&mut self, event: &StreamingPvtEvent) {
        match event {
            StreamingPvtEvent::NavSymbolReady(symbol) => {
                if let (Some(rx_sample), Some(tow_sow)) = (symbol.rx_sample, symbol.decoded_tow_sow)
                {
                    self.nav_state
                        .record_tow_sample(symbol.prn, TowSample { rx_sample, tow_sow });
                }
            }
            StreamingPvtEvent::NavSubframeDecoded(decoded) => {
                self.nav_state.record_subframe(
                    decoded.prn,
                    decoded.now_ms,
                    decoded.rx_sample,
                    decoded.tow_count,
                    decoded.ephemeris.as_ref().map(|eph| (**eph).clone()),
                    decoded.ionosphere.clone(),
                );
            }
            _ => {}
        }
    }

    pub fn stream_iq_file_until_ms<F>(
        &mut self,
        max_ms: usize,
        mut on_step: F,
    ) -> Result<StreamingPvtRunSummary, StreamingPvtError>
    where
        F: FnMut(StreamingPvtReadStep),
    {
        let path = self
            .config
            .iq_path
            .clone()
            .ok_or(StreamingPvtError::MissingIqPath)?;
        let mut reader = IqReader::open(path, self.config.iq_format)?;
        self.stream_iq_reader_until_ms(&mut reader, max_ms, &mut on_step)
    }

    pub fn stream_iq_reader_until_ms<F>(
        &mut self,
        reader: &mut IqReader,
        max_ms: usize,
        mut on_step: F,
    ) -> Result<StreamingPvtRunSummary, StreamingPvtError>
    where
        F: FnMut(StreamingPvtReadStep),
    {
        let max_samples = max_ms * self.config.samples_per_ms();
        let chunk_samples = self.config.chunk_samples().max(1);
        let mut summary = StreamingPvtRunSummary::default();
        let mut buffer = vec![Complex::new(0.0, 0.0); chunk_samples.min(max_samples.max(1))];

        while summary.samples_read < max_samples {
            let requested = chunk_samples.min(max_samples - summary.samples_read);
            if buffer.len() != requested {
                buffer.resize(requested, Complex::new(0.0, 0.0));
            }
            let start_sample_index = self.acquisition_ring.next_sample_index();
            let samples_read = reader.read(&mut buffer, requested)?;
            if samples_read == 0 {
                break;
            }

            let now_sample_index = start_sample_index + samples_read as u64;
            let now_ms = samples_to_ceil_ms(now_sample_index, self.config.samples_per_ms());
            let events = self.process_stream_samples(&buffer[..samples_read], start_sample_index);
            summary.samples_read += samples_read;
            summary.steps += 1;
            summary.observe_events(&events);
            let start = self.timing().map(|_| Instant::now());
            let state = self.state_snapshot();
            summary.final_state = Some(state.clone());
            if let (Some((_, timing)), Some(start)) = (&mut self.timing, start) {
                timing.snapshot += start.elapsed();
            }
            on_step(StreamingPvtReadStep {
                start_sample_index,
                samples_read,
                now_ms,
                state,
                events,
            });
        }

        Ok(summary)
    }

    pub fn process_stream_samples(
        &mut self,
        samples: &[Complex<f64>],
        start_sample_index: u64,
    ) -> Vec<StreamingPvtEvent> {
        self.process_stream_samples_observing_power(samples, start_sample_index, None)
    }

    pub fn process_stream_samples_observing_power(
        &mut self,
        samples: &[Complex<f64>],
        start_sample_index: u64,
        observe: Option<&AcquisitionPowerObserver<'_>>,
    ) -> Vec<StreamingPvtEvent> {
        let samples_per_ms = self.config.samples_per_ms().max(1);
        let mut events = Vec::new();

        for (offset, chunk) in samples.chunks(samples_per_ms).enumerate() {
            let chunk_start_sample = start_sample_index + (offset * samples_per_ms) as u64;
            let chunk_end_sample = chunk_start_sample + chunk.len() as u64;
            let now_ms = samples_to_ceil_ms(chunk_end_sample, samples_per_ms);

            events.extend(self.ingest_samples_observing_power(chunk, now_ms, observe));
            if chunk.len() == samples_per_ms {
                let nav_available = self.nav_availability();
                let ephemeris_available = self.ephemeris_availability();
                events.extend(self.process_tracking_ms(
                    chunk,
                    now_ms,
                    |prn| nav_available[prn as usize],
                    |prn| ephemeris_available[prn as usize],
                ));
                if let Some(event) = self.solve_and_maybe_emit_pvt(now_ms) {
                    events.push(event);
                }
            }
        }

        events
    }

    fn nav_availability(&self) -> [bool; PRN_COUNT + 1] {
        prn_availability(
            self.nav_state
                .channels
                .iter()
                .filter_map(|(&prn, channel)| {
                    let waiting = self.active_tracking.get(&prn).is_some_and(|active| {
                        active.prior_edge.is_some() && active.clock.tags.is_none()
                    });
                    (!waiting && !channel.tow_history.is_empty()).then_some(prn)
                }),
        )
    }

    fn ephemeris_availability(&self) -> [bool; PRN_COUNT + 1] {
        prn_availability(self.nav_state.ephemerides.keys().copied())
    }
}

fn samples_to_ceil_ms(samples: u64, samples_per_ms: usize) -> u64 {
    let samples_per_ms = samples_per_ms.max(1) as u64;
    samples.div_ceil(samples_per_ms)
}

#[derive(Clone, Copy)]
struct TrackingStepContext {
    measure: bool,
    now_ms: u64,
    bit_sync_start_ms: u64,
    nav_tow_tag_latency_ms: usize,
    samples_per_ms: usize,
    doppler_window_samples: f64,
}

fn track_partition(
    channels: &mut [(u8, ActiveTrackingChannel)],
    slots: &mut [Option<StreamingTrackingStepResult>],
    samples: &[Complex<f64>],
    context: TrackingStepContext,
) {
    let width = DllPllTracking::BATCH_WIDTH;
    for (group, slots) in channels.chunks_mut(width).zip(slots.chunks_mut(width)) {
        let start = context.measure.then(Instant::now);
        if let [(pa, a), (pb, b)] = group {
            let [oa, ob] = DllPllTracking::process_pair(&mut a.tracker, &mut b.tracker, samples);
            // Each pair shares one worker interval. Count it once on merge.
            let elapsed = start.map_or(Duration::ZERO, |t| t.elapsed());
            slots[0] = Some(finish_tracking_channel_step(*pa, a, oa, elapsed, context));
            slots[1] = Some(finish_tracking_channel_step(
                *pb,
                b,
                ob,
                Duration::ZERO,
                context,
            ));
        } else {
            let (prn, active) = &mut group[0];
            let output = active.tracker.process(samples);
            let elapsed = start.map_or(Duration::ZERO, |t| t.elapsed());
            slots[0] = Some(finish_tracking_channel_step(
                *prn, active, output, elapsed, context,
            ));
        }
    }
}

fn finish_tracking_channel_step(
    prn: u8,
    active: &mut ActiveTrackingChannel,
    output: TrackingOutput,
    correlator_elapsed: Duration,
    context: TrackingStepContext,
) -> StreamingTrackingStepResult {
    let pull_in_complete = active.pull_in_complete(context.now_ms, context.bit_sync_start_ms);
    let admission_ready = pull_in_complete && active.tracker.health_metrics_ready();
    let prompt_i = output.prompt.re;
    let mut pre_update_events = Vec::new();

    let start = context.measure.then(Instant::now);
    if active.bit_boundary.is_none() && pull_in_complete {
        if let Some(boundary) = active.bit_sync.update(prompt_i) {
            active.set_bit_boundary(boundary, context.bit_sync_start_ms);
            pre_update_events.push(StreamingPvtEvent::BitSyncUpdated(StreamingBitSyncUpdate {
                prn,
                now_ms: context.now_ms,
                boundary_ms: boundary,
            }));
        }
    }

    let nav_events = process_nav_symbol(
        prn,
        context.now_ms,
        active,
        prompt_i,
        &output,
        context.nav_tow_tag_latency_ms,
        context.samples_per_ms,
    );
    if active.nav.tow_set() {
        active.clock.measure(
            output.sample_counter,
            active.nav.tow_at_current_symbol_ms(),
            context.nav_tow_tag_latency_ms,
        );
    } else if let Some(edge) = active.prior_edge {
        active.clock.coast(
            edge,
            output.sample_counter,
            output.code_phase_chips,
            context.samples_per_ms,
        );
    }
    let nav_elapsed = start.map_or(Duration::ZERO, |start| start.elapsed());
    let output_rx_sample = output.sample_counter as f64;
    active.doppler_history.push_back(DopplerHistorySample {
        rx_sample: output_rx_sample,
        doppler_hz: output.carrier_doppler_hz,
    });
    let oldest_epoch_sample = output_rx_sample - context.doppler_window_samples;
    while active
        .doppler_history
        .front()
        .is_some_and(|sample| sample.rx_sample <= oldest_epoch_sample)
    {
        active.doppler_history.pop_front();
    }
    active.previous_tracking_output = active.latest_tracking_output.replace(output.clone());

    StreamingTrackingStepResult {
        correlator_elapsed,
        nav_elapsed,
        prn,
        output,
        admission_ready,
        pre_update_events,
        nav_events,
    }
}

fn process_nav_symbol(
    prn: u8,
    now_ms: u64,
    active: &mut ActiveTrackingChannel,
    prompt_i: f64,
    output: &TrackingOutput,
    nav_tow_tag_latency_ms: usize,
    samples_per_ms: usize,
) -> Vec<StreamingPvtEvent> {
    if active.bit_boundary.is_none() {
        return Vec::new();
    }

    let Some(symbol) = active.clock.push(prompt_i, output.code_phase_chips) else {
        return Vec::new();
    };
    let decoded = active.nav.feed_symbol(symbol);
    let decoded_tow_sow = active
        .nav
        .tow_set()
        .then(|| active.nav.tow_at_current_symbol_ms() as f64 * 1e-3);
    let edge = output.sample_counter as f64
        - (active.clock.offset_ms() + nav_tow_tag_latency_ms as f64) * samples_per_ms as f64;
    let rx_sample = decoded_tow_sow.map(|_| edge);
    let mut events = vec![StreamingPvtEvent::NavSymbolReady(StreamingNavSymbol {
        prn,
        now_ms,
        symbol,
        decoded_tow_sow,
        rx_sample,
    })];

    if decoded {
        active.prior_edge = None;
        let subframe_rx_sample = edge.round() as u64;
        let ephemeris = active.collector.feed(prn, &active.nav.words).map(Box::new);
        let ionosphere = parse_iono(&active.nav.words);
        events.push(StreamingPvtEvent::NavSubframeDecoded(Box::new(
            StreamingNavDecode {
                prn,
                now_ms,
                rx_sample: subframe_rx_sample,
                subframe_id: active.nav.subframe_id,
                tow_count: active.nav.tow,
                ephemeris,
                ionosphere,
            },
        )));
    }

    events
}

#[derive(Debug, Clone)]
pub struct AcquisitionRingBuffer {
    capacity_samples: usize,
    start_sample_index: u64,
    next_sample_index: u64,
    samples: VecDeque<Complex<f64>>,
}

impl AcquisitionRingBuffer {
    pub fn new(capacity_samples: usize, start_sample_index: u64) -> Self {
        Self {
            capacity_samples,
            start_sample_index,
            next_sample_index: start_sample_index,
            samples: VecDeque::with_capacity(capacity_samples),
        }
    }

    pub fn push_samples(&mut self, samples: &[Complex<f64>]) {
        self.next_sample_index += samples.len() as u64;
        if self.capacity_samples == 0 {
            self.samples.clear();
            self.start_sample_index = self.next_sample_index;
            return;
        }
        if samples.len() >= self.capacity_samples {
            self.samples.clear();
            self.samples.extend(
                samples[samples.len() - self.capacity_samples..]
                    .iter()
                    .copied(),
            );
            self.start_sample_index = self.next_sample_index - self.capacity_samples as u64;
            return;
        }
        let overflow = (self.samples.len() + samples.len()).saturating_sub(self.capacity_samples);
        if overflow > 0 {
            self.samples.drain(..overflow);
            self.start_sample_index += overflow as u64;
        }
        self.samples.extend(samples.iter().copied());
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn start_sample_index(&self) -> u64 {
        self.start_sample_index
    }

    pub fn next_sample_index(&self) -> u64 {
        self.next_sample_index
    }

    pub fn latest_window(&self, count: usize) -> Option<(u64, Vec<Complex<f64>>)> {
        let mut window = Vec::with_capacity(count);
        let sample_index = self.copy_latest_window(count, &mut window)?;
        Some((sample_index, window))
    }

    fn copy_latest_window(&self, count: usize, window: &mut Vec<Complex<f64>>) -> Option<u64> {
        if count > self.samples.len() {
            return None;
        }
        let start_offset = self.samples.len() - count;
        let sample_index = self.start_sample_index + start_offset as u64;
        window.clear();
        window.reserve(count);
        window.extend(self.samples.iter().skip(start_offset).copied());
        Some(sample_index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_tracking_channels_preserve_prn_order_across_mutations() {
        let mut channels = ActiveTrackingChannels::default();
        let active = |prn: u8| {
            let tracker =
                DllPllTracking::new((prn - 1) as usize, 0.0, 0.0, TrackingConfig::default(), 0);
            ActiveTrackingChannel::new(tracker, 0)
        };

        assert!(channels.insert(11, active(11)).is_none());
        assert!(channels.insert(1, active(1)).is_none());
        assert!(channels.insert(17, active(17)).is_none());
        assert_eq!(channels.prns().collect::<Vec<_>>(), vec![1, 11, 17]);

        assert!(channels.insert(11, active(11)).is_some());
        assert_eq!(channels.len(), 3);
        assert!(channels.get(&11).is_some());
        assert!(channels.remove(&1).is_some());
        assert_eq!(channels.prns().collect::<Vec<_>>(), vec![11, 17]);
    }

    #[test]
    fn prn_availability_uses_fixed_gps_l1_ca_slots() {
        let availability = prn_availability([32, 1, 0, 33]);

        assert!(availability[1]);
        assert!(availability[32]);
        assert!(!availability[2]);
        assert!(!availability[0]);
    }
    use gnss_data::gps_l1ca::{CODE_LENGTH, PRN_CODES};
    use std::f64::consts::TAU;
    use std::fs;

    fn acq(prn: u8, doppler_hz: f64) -> AcquisitionResult {
        AcquisitionResult {
            prn,
            sample_index: 123,
            doppler_hz,
            code_phase_chips: 10.0,
            peak_to_mean: 20.0,
            detected: true,
        }
    }

    fn tracking_updates(events: &[StreamingPvtEvent]) -> Vec<&StreamingTrackingUpdate> {
        events
            .iter()
            .flat_map(|event| match event {
                StreamingPvtEvent::TrackingBatch(updates) => updates.as_slice(),
                _ => &[],
            })
            .collect()
    }

    fn good_obs(doppler_hz: f64) -> ChannelHealthObservation {
        ChannelHealthObservation {
            pll_lock_metric: 0.9,
            cn0_db_hz: 42.0,
            dll_error_chips: 0.02,
            pll_error_cycles: 0.01,
            doppler_hz,
            nav_time_available: true,
            ephemeris_available: true,
        }
    }

    fn tracking_output(
        sample_counter: u64,
        tracking_sample_counter: u64,
        doppler_hz: f64,
    ) -> TrackingOutput {
        TrackingOutput {
            prompt: Complex::new(12.0, 1.0),
            early_mag: 11.0,
            late_mag: 10.0,
            code_phase_chips: 42.0,
            carrier_doppler_hz: doppler_hz,
            cn0_db_hz: 43.0,
            pll_lock_metric: 0.87,
            sample_counter,
            tracking_sample_counter,
            rem_code_phase_samples: 0.25,
            ms_within_bit: 3,
            dll_error: 0.03,
        }
    }

    fn samples(count: usize) -> Vec<Complex<f64>> {
        (0..count)
            .map(|i| Complex::new(i as f64, -(i as f64)))
            .collect()
    }

    fn synthetic_signal_ms(
        prn_idx: usize,
        doppler_hz: f64,
        code_phase_chips: f64,
        fs: f64,
        amp: f64,
        samples: usize,
    ) -> Vec<Complex<f64>> {
        let samples_per_chip = fs / 1.023e6;
        let code = &PRN_CODES[prn_idx];
        (0..samples)
            .map(|sample_index| {
                let phase = TAU * doppler_hz * sample_index as f64 / fs;
                let chip_idx = ((sample_index as f64 / samples_per_chip + code_phase_chips)
                    as usize)
                    % CODE_LENGTH;
                let chip = code[chip_idx] as f64;
                Complex::new(phase.cos(), phase.sin()) * Complex::new(amp * chip, 0.0)
            })
            .collect()
    }

    fn write_i16_iq_file(sample_count: usize) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "gnsscope_stream_test_{}_{}.dat",
            std::process::id(),
            sample_count
        ));
        let mut bytes = Vec::with_capacity(sample_count * 4);
        for i in 0..sample_count {
            let i_sample = i as i16;
            let q_sample = -(i as i16);
            bytes.extend_from_slice(&i_sample.to_le_bytes());
            bytes.extend_from_slice(&q_sample.to_le_bytes());
        }
        fs::write(&path, bytes).expect("write temp iq file");
        path
    }

    fn write_complex_i16_iq_file(samples: &[Complex<f64>]) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "gnsscope_stream_signal_test_{}_{}.dat",
            std::process::id(),
            samples.len()
        ));
        let mut bytes = Vec::with_capacity(samples.len() * 4);
        for sample in samples {
            let i_sample = sample.re.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            let q_sample = sample.im.round().clamp(i16::MIN as f64, i16::MAX as f64) as i16;
            bytes.extend_from_slice(&i_sample.to_le_bytes());
            bytes.extend_from_slice(&q_sample.to_le_bytes());
        }
        fs::write(&path, bytes).expect("write temp iq signal file");
        path
    }

    fn write_rinex_iono_file() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "gnsscope_stream_rinex_nav_{}_{}.13n",
            std::process::id(),
            fastrand::u64(..)
        ));
        let rinex = "\
     2.10           N: GPS NAV DATA                         RINEX VERSION / TYPE
 0.1212D-07  0.7451D-08 -0.5960D-07 -0.1192D-06          ION ALPHA
 0.9626D+05  0.0000D+00 -0.1966D+06 -0.6554D+05          ION BETA
                                                            END OF HEADER
";
        fs::write(&path, rinex).expect("write temporary RINEX nav");
        path
    }

    #[test]
    fn health_observation_maps_tracking_output_lock_fields() {
        let output = TrackingOutput {
            prompt: Complex::new(12.0, 1.0),
            early_mag: 11.0,
            late_mag: 10.0,
            code_phase_chips: 42.0,
            carrier_doppler_hz: 7_250.0,
            cn0_db_hz: 43.0,
            pll_lock_metric: 0.87,
            sample_counter: 4_000,
            tracking_sample_counter: 4_123,
            rem_code_phase_samples: 0.25,
            ms_within_bit: 3,
            dll_error: 0.03,
        };

        let observation = ChannelHealthObservation::from_tracking_output(&output, true, false);

        assert_eq!(observation.pll_lock_metric, 0.87);
        assert_eq!(observation.cn0_db_hz, 43.0);
        assert_eq!(observation.dll_error_chips, 0.03);
        assert_eq!(observation.doppler_hz, 7_250.0);
        assert!(observation.nav_time_available);
        assert!(!observation.ephemeris_available);
    }

    #[test]
    fn probation_promotes_to_pvt_eligible_healthy_channel() {
        let admission = ChannelAdmissionConfig {
            probation_good_epochs: 2,
            ..Default::default()
        };
        let mut manager = ChannelManager::new([11], admission);
        manager.accept_acquisition(acq(11, 5_500.0), 10);

        assert_eq!(manager.state(11), ReceiverChannelState::TrackingProbation);
        assert!(manager.pvt_eligible_prns().is_empty());

        manager.observe_tracking(11, good_obs(5_510.0), 20);
        assert_eq!(manager.state(11), ReceiverChannelState::TrackingProbation);

        manager.observe_tracking(11, good_obs(5_520.0), 30);
        assert_eq!(manager.state(11), ReceiverChannelState::Healthy);
        assert_eq!(manager.pvt_eligible_prns(), vec![11]);
    }

    #[test]
    fn repeated_bad_lock_moves_healthy_channel_to_lost() {
        let admission = ChannelAdmissionConfig {
            probation_good_epochs: 1,
            suspect_bad_epochs: 1,
            lost_bad_epochs: 3,
            ..Default::default()
        };
        let mut manager = ChannelManager::new([20], admission);
        manager.accept_acquisition(acq(20, 8_250.0), 0);
        manager.observe_tracking(20, good_obs(8_250.0), 1);
        assert_eq!(manager.state(20), ReceiverChannelState::Healthy);

        let mut bad = good_obs(8_250.0);
        bad.pll_lock_metric = 0.1;
        bad.doppler_hz = 0.0;

        assert_eq!(
            manager.observe_tracking(20, bad, 2),
            ReceiverChannelState::Suspect
        );
        assert_eq!(
            manager.observe_tracking(20, bad, 3),
            ReceiverChannelState::Suspect
        );
        assert_eq!(
            manager.observe_tracking(20, bad, 4),
            ReceiverChannelState::Lost
        );
        assert_eq!(manager.reacquisition_prns(), vec![20]);
        assert_eq!(
            manager
                .channel(20)
                .and_then(|channel| channel.last_doppler_hz),
            Some(8_250.0)
        );
    }

    #[test]
    fn failed_probation_returns_false_candidate_to_cold_acquisition() {
        let admission = ChannelAdmissionConfig {
            probation_good_epochs: 2,
            lost_bad_epochs: 2,
            min_reacquisition_peak_to_mean: 9.0,
            ..Default::default()
        };
        let mut manager = ChannelManager::new([22], admission);
        let mut weak_acquisition = acq(22, 2_000.0);
        weak_acquisition.peak_to_mean = 5.0;
        manager.accept_acquisition(weak_acquisition, 0);
        let mut bad = good_obs(2_000.0);
        bad.cn0_db_hz = 0.0;

        manager.observe_tracking(22, bad, 1);
        let state = manager.observe_tracking(22, bad, 2);

        assert_eq!(state, ReceiverChannelState::Absent);
        assert!(manager.reacquisition_prns().is_empty());
        assert_eq!(manager.absent_prns(), vec![22]);
    }

    #[test]
    fn failed_probation_keeps_strong_candidate_eligible_for_reacquisition() {
        let admission = ChannelAdmissionConfig {
            probation_good_epochs: 2,
            lost_bad_epochs: 2,
            min_reacquisition_peak_to_mean: 9.0,
            ..Default::default()
        };
        let mut manager = ChannelManager::new([22], admission);
        let mut strong_acquisition = acq(22, 2_000.0);
        strong_acquisition.peak_to_mean = 12.0;
        manager.accept_acquisition(strong_acquisition, 0);
        let mut bad = good_obs(2_000.0);
        bad.cn0_db_hz = 0.0;

        manager.observe_tracking(22, bad, 1);
        let state = manager.observe_tracking(22, bad, 2);

        assert_eq!(state, ReceiverChannelState::Lost);
        assert_eq!(manager.reacquisition_prns(), vec![22]);
    }

    #[test]
    fn scheduler_prioritizes_reacquisition_before_cold_scan() {
        let admission = ChannelAdmissionConfig {
            probation_good_epochs: 1,
            lost_bad_epochs: 1,
            ..Default::default()
        };
        let mut manager = ChannelManager::new([1, 11, 17], admission);
        manager.accept_acquisition(acq(11, 5_500.0), 0);
        assert_eq!(
            manager.observe_tracking(11, good_obs(5_500.0), 1),
            ReceiverChannelState::Healthy
        );
        let mut bad = good_obs(5_500.0);
        bad.cn0_db_hz = 5.0;
        manager.observe_tracking(11, bad, 2);

        let mut scheduler = AcquisitionScheduler::new(AcquisitionSchedulerConfig {
            cold_acq_interval_ms: 1,
            reacq_interval_ms: 1,
            reacq_doppler_max_offset_hz: 1_000.0,
            max_acq_prns_per_scan: 2,
            fixed_prns: Some(vec![1, 11, 17]),
            ..Default::default()
        });

        let plan = scheduler.plan_scan(1, &manager).expect("reacq plan");
        assert_eq!(plan.kind, AcquisitionScanKind::Reacquisition);
        assert_eq!(plan.prns, vec![11]);
        assert_eq!(
            plan.doppler_search(11),
            Some(AcquisitionDopplerSearch {
                center_hz: 5_500.0,
                max_offset_hz: 1_000.0,
            })
        );
        for prn in &plan.prns {
            manager.set_acquiring(*prn, 1);
        }

        let plan = scheduler.plan_scan(2, &manager).expect("cold plan");
        assert_eq!(plan.kind, AcquisitionScanKind::Cold);
        assert_eq!(plan.prns, vec![1, 17]);
        for prn in &plan.prns {
            assert_eq!(
                plan.doppler_search(*prn),
                Some(AcquisitionDopplerSearch {
                    center_hz: 0.0,
                    max_offset_hz: 10_000.0,
                })
            );
        }
    }

    #[test]
    fn scheduler_completes_cold_scan_round_before_waiting_for_interval() {
        let manager = ChannelManager::new(1..=12, ChannelAdmissionConfig::default());
        let mut scheduler = AcquisitionScheduler::new(AcquisitionSchedulerConfig {
            cold_acq_interval_ms: 10_000,
            max_acq_prns_per_scan: 4,
            ..Default::default()
        });

        assert_eq!(
            scheduler.plan_scan(0, &manager).expect("first batch").prns,
            vec![1, 2, 3, 4]
        );
        assert_eq!(
            scheduler.plan_scan(1, &manager).expect("second batch").prns,
            vec![5, 6, 7, 8]
        );
        assert_eq!(
            scheduler.plan_scan(2, &manager).expect("third batch").prns,
            vec![9, 10, 11, 12]
        );
        assert!(scheduler.plan_scan(3, &manager).is_none());
    }

    #[test]
    fn scheduler_rotates_reacquisition_batches() {
        let admission = ChannelAdmissionConfig {
            probation_good_epochs: 1,
            lost_bad_epochs: 1,
            ..Default::default()
        };
        let mut manager = ChannelManager::new(1..=8, admission);
        for prn in 1..=8 {
            manager.accept_acquisition(acq(prn, 1_000.0 + prn as f64), 0);
            let mut bad = good_obs(1_000.0 + prn as f64);
            bad.cn0_db_hz = 0.0;
            manager.observe_tracking(prn, bad, 1);
        }
        let mut scheduler = AcquisitionScheduler::new(AcquisitionSchedulerConfig {
            reacq_interval_ms: 1,
            max_acq_prns_per_scan: 4,
            ..Default::default()
        });

        assert_eq!(
            scheduler.plan_scan(1, &manager).expect("first batch").prns,
            vec![1, 2, 3, 4]
        );
        assert_eq!(
            scheduler.plan_scan(2, &manager).expect("second batch").prns,
            vec![5, 6, 7, 8]
        );
    }

    #[test]
    fn streaming_config_defaults_to_one_ms_chunks_and_configurable_output_rate() {
        let config = StreamingPvtConfig::default().with_output_rate_ms(100);

        assert_eq!(config.chunk_ms, 1);
        assert_eq!(config.samples_per_ms(), 4_000);
        assert_eq!(config.chunk_samples(), 4_000);
        assert_eq!(config.channel_admission.lost_bad_epochs, 50);
        assert_eq!(config.pvt_output_rate_ms, 100);
        assert!(config.average_doppler_over_pvt_epoch);
        assert_eq!(config.parallel_worker_threads, None);
        assert_eq!(config.doppler_epoch_window_samples(), 400_000);

        let config = config.with_doppler_epoch_averaging(false);
        assert!(!config.average_doppler_over_pvt_epoch);

        let config = config.with_chunk_ms(20);
        assert_eq!(config.chunk_samples(), 80_000);

        let config = config.with_parallel_worker_threads(4);
        assert_eq!(config.parallel_worker_threads, Some(4));
    }

    #[test]
    fn streaming_config_cttc_real_data_sets_known_dataset_defaults() {
        let config = StreamingPvtConfig::cttc_spain_real_data("cttc.dat");

        assert_eq!(config.iq_path, Some(PathBuf::from("cttc.dat")));
        assert_eq!(config.iq_format, IqFormat::Int16);
        assert_eq!(config.sample_rate_hz, 4_000_000.0);
        assert_eq!(
            config.fixed_prns,
            Some(StreamingPvtConfig::CTTC_SPAIN_GPS_L1_CA_PRNS.to_vec())
        );
        assert_eq!(config.acquisition.acq_window_ms, 10);
        assert_eq!(config.acquisition.noncoherent_integrations, 10);
        assert_eq!(config.acquisition.max_acq_prns_per_scan, 5);
        assert_eq!(config.acquisition_ring_ms, 10);
        assert_eq!(config.chunk_ms, 20);
        assert_eq!(config.pvt_output_rate_ms, 100);
        assert!(config.average_doppler_over_pvt_epoch);
        assert!(config.parallel_tracking);
        assert!(config.continuous_pvt.integer_ms_ambiguity.is_some());
        assert!(config.continuous_pvt.initial_position_lla_rad.is_some());
        assert_eq!(config.continuous_pvt.wls.raim_max_exclusions, 0);
    }

    #[test]
    fn streaming_runner_plans_fixed_prn_cold_acquisition_from_ring() {
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![1, 11, 17]);
        config.acquisition.cold_acq_interval_ms = 100;
        config.acquisition.max_acq_prns_per_scan = 2;
        config.acquisition.acq_window_ms = 10;
        config.acquisition.threshold = f64::INFINITY;
        config.acquisition_ring_ms = 10;
        let mut runner = StreamingPvtRunner::new(config);

        let events = runner.ingest_samples(&samples(40_000), 1);

        assert_eq!(events.len(), 2);
        let StreamingPvtEvent::AcquisitionScanPlanned(scan) = &events[0] else {
            panic!("expected acquisition scan");
        };
        assert_eq!(scan.plan.kind, AcquisitionScanKind::Cold);
        assert_eq!(scan.plan.prns, vec![1, 11]);
        assert_eq!(scan.sample_index, 0);
        assert_eq!(scan.sample_count, 40_000);
        let StreamingPvtEvent::AcquisitionScanCompleted(completed) = &events[1] else {
            panic!("expected completed acquisition scan");
        };
        assert_eq!(completed.results.len(), 2);
        assert!(completed.results.iter().all(|result| !result.detected));
        assert_eq!(runner.channels().state(1), ReceiverChannelState::Absent);
        assert_eq!(runner.channels().state(17), ReceiverChannelState::Absent);
    }

    #[test]
    fn streaming_runner_prioritizes_lost_channel_reacquisition() {
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![1, 11, 17]);
        config.acquisition.cold_acq_interval_ms = 100;
        config.acquisition.reacq_interval_ms = 1;
        config.channel_admission.probation_good_epochs = 1;
        config.channel_admission.lost_bad_epochs = 1;
        let mut runner = StreamingPvtRunner::new(config);
        runner.ingest_samples(&samples(40_000), 1);

        runner.accept_acquisition(acq(11, 5_500.0), 2);
        runner.observe_tracking(11, good_obs(5_500.0), 3);
        let mut bad = good_obs(5_500.0);
        bad.pll_lock_metric = 0.0;
        runner.observe_tracking(11, bad, 4);

        let scan = runner
            .plan_acquisition_scan(5)
            .expect("lost channel should be scanned first");

        assert_eq!(scan.plan.kind, AcquisitionScanKind::Reacquisition);
        assert_eq!(scan.plan.prns, vec![11]);
        assert_eq!(
            runner.channels().state(11),
            ReceiverChannelState::Reacquiring
        );
    }

    #[test]
    fn tracking_admission_waits_for_each_channels_pull_in_period() {
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![11]);
        config.bit_sync_start_ms = 2_000;
        config.channel_admission.lost_bad_epochs = 1;
        let mut runner = StreamingPvtRunner::new(config);

        runner.accept_acquisition(acq(11, 5_500.0), 100);
        for now_ms in 101..=120 {
            runner.process_tracking_ms(&[], now_ms, |_| false, |_| false);
        }

        let active = runner.active_tracking.get(&11).expect("active channel");
        assert_eq!(active.started_ms, 100);
        assert!(!active.pull_in_complete(2_099, 2_000));
        assert_eq!(
            runner.channels().state(11),
            ReceiverChannelState::TrackingProbation
        );

        runner.process_tracking_ms(&[], 2_100, |_| false, |_| false);
        assert_eq!(runner.channels().state(11), ReceiverChannelState::Lost);
        assert!(runner.active_tracking.get(&11).is_none());

        runner.accept_acquisition(acq(11, 5_500.0), 5_000);
        let reacquired = runner.active_tracking.get(&11).expect("reacquired channel");
        assert_eq!(reacquired.started_ms, 5_000);
        assert!(!reacquired.pull_in_complete(6_999, 2_000));
        assert!(reacquired.pull_in_complete(7_000, 2_000));
        assert_eq!(
            runner.channels().state(11),
            ReceiverChannelState::TrackingProbation
        );
    }

    #[test]
    fn streaming_runner_pvt_output_rate_is_deterministic() {
        let config = StreamingPvtConfig::default().with_output_rate_ms(100);
        let mut runner = StreamingPvtRunner::new(config);

        assert!(runner.maybe_emit_pvt(99, None).is_none());
        assert!(runner.maybe_emit_pvt(100, None).is_none());
        assert_eq!(runner.state_snapshot().next_pvt_output_ms, 200);
        assert!(runner.maybe_emit_pvt(350, None).is_none());
        assert_eq!(runner.state_snapshot().next_pvt_output_ms, 400);
    }

    #[test]
    fn streaming_runner_loads_optional_rinex_nav_at_startup() {
        let rinex_path = write_rinex_iono_file();
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![1]);
        config.iq_path = Some(PathBuf::from("signal.dat"));
        config.rinex_nav =
            RinexNavConfig::with_explicit_path(rinex_path.clone()).without_environment();

        let runner = StreamingPvtRunner::new(config);
        fs::remove_file(rinex_path).ok();

        assert!(runner.nav_state().ionosphere.valid);
        assert_eq!(
            runner.nav_state().ionosphere_source.as_deref(),
            Some("rinex-nav-explicit")
        );
        assert!(runner.nav_state().rinex_nav_source.is_some());
    }

    #[test]
    fn streaming_runner_keeps_iq_only_mode_when_optional_rinex_nav_is_absent() {
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![1]);
        config.iq_path = Some(PathBuf::from("signal.dat"));
        config.rinex_nav =
            RinexNavConfig::with_explicit_path("missing-brdc0940.13n").without_environment();

        let runner = StreamingPvtRunner::new(config);

        assert!(!runner.nav_state().ionosphere.valid);
        assert!(runner.nav_state().rinex_nav_source.is_none());
        assert!(runner.nav_state().ephemeris_catalog.is_empty());
    }

    #[test]
    fn streaming_runner_reads_iq_file_in_configured_chunks() {
        let path = write_i16_iq_file(20);
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![1, 11]);
        config.iq_path = Some(path.clone());
        config.sample_rate_hz = 1_000.0;
        config.chunk_ms = 5;
        config.acquisition.acq_window_ms = 10;
        config.acquisition.cold_acq_interval_ms = 100;
        config.acquisition.max_acq_prns_per_scan = 2;
        config.acquisition.threshold = f64::INFINITY;
        config.acquisition_ring_ms = 10;
        let mut runner = StreamingPvtRunner::new(config);
        let mut steps = Vec::new();

        let summary = runner
            .stream_iq_file_until_ms(20, |step| steps.push(step))
            .expect("stream temp iq file");
        fs::remove_file(path).ok();

        assert_eq!(summary.samples_read, 20);
        assert_eq!(summary.steps, 4);
        assert_eq!(summary.events_emitted, 2);
        assert_eq!(summary.event_counts.acquisition_scans_planned, 1);
        assert_eq!(summary.event_counts.acquisition_scans_completed, 1);
        assert_eq!(summary.event_counts.acquisition_detections, 0);
        assert_eq!(summary.event_counts.tracking_updates, 0);
        assert_eq!(summary.final_state.as_ref().unwrap().sample_index, 20);
        assert!(summary.latest_pvt_output.is_none());
        assert_eq!(
            steps
                .iter()
                .map(|step| step.start_sample_index)
                .collect::<Vec<_>>(),
            vec![0, 5, 10, 15]
        );
        assert_eq!(
            steps
                .iter()
                .map(|step| step.state.sample_index)
                .collect::<Vec<_>>(),
            vec![5, 10, 15, 20]
        );

        let scans: Vec<&StreamingAcquisitionScan> = steps
            .iter()
            .flat_map(|step| step.events.iter())
            .filter_map(|event| match event {
                StreamingPvtEvent::AcquisitionScanPlanned(scan) => Some(scan),
                StreamingPvtEvent::AcquisitionScanCompleted(_) => None,
                StreamingPvtEvent::TrackingBatch(_) => None,
                StreamingPvtEvent::BitSyncUpdated(_) => None,
                StreamingPvtEvent::NavSymbolReady(_) => None,
                StreamingPvtEvent::NavSubframeDecoded(_) => None,
                StreamingPvtEvent::PvtOutput(_) => None,
            })
            .collect();

        assert_eq!(scans.len(), 1);
        assert_eq!(scans[0].sample_index, 0);
        assert_eq!(scans[0].sample_count, 10);
        assert_eq!(scans[0].plan.prns, vec![1, 11]);
        let completions: Vec<&StreamingAcquisitionScanResult> = steps
            .iter()
            .flat_map(|step| step.events.iter())
            .filter_map(|event| match event {
                StreamingPvtEvent::AcquisitionScanCompleted(result) => Some(result),
                StreamingPvtEvent::AcquisitionScanPlanned(_)
                | StreamingPvtEvent::TrackingBatch(_)
                | StreamingPvtEvent::BitSyncUpdated(_)
                | StreamingPvtEvent::NavSymbolReady(_)
                | StreamingPvtEvent::NavSubframeDecoded(_)
                | StreamingPvtEvent::PvtOutput(_) => None,
            })
            .collect();
        assert_eq!(completions.len(), 1);
        assert_eq!(completions[0].results.len(), 2);
        assert_eq!(runner.state_snapshot().sample_index, 20);
    }

    #[test]
    fn streaming_runner_does_not_advance_pvt_for_incomplete_final_tracking_ms() {
        let path = write_i16_iq_file(10);
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![1]);
        config.iq_path = Some(path.clone());
        config.sample_rate_hz = 4_000.0;
        config.chunk_ms = 2;
        config.pvt_output_rate_ms = 1;
        config.acquisition.acq_window_ms = 10;
        config.acquisition.threshold = f64::INFINITY;
        config.acquisition_ring_ms = 10;
        let mut runner = StreamingPvtRunner::new(config);
        let mut steps = Vec::new();

        let summary = runner
            .stream_iq_file_until_ms(3, |step| steps.push(step))
            .expect("stream IQ file with an incomplete final tracking millisecond");
        fs::remove_file(path).ok();

        assert_eq!(summary.samples_read, 10);
        assert_eq!(summary.steps, 2);
        assert_eq!(summary.final_state.as_ref().unwrap().sample_index, 10);
        assert_eq!(summary.final_state.as_ref().unwrap().next_pvt_output_ms, 3);
        assert_eq!(steps[1].samples_read, 2);
        assert_eq!(steps[1].now_ms, 3);
        assert_eq!(steps[1].state.sample_index, 10);
        assert_eq!(steps[1].state.next_pvt_output_ms, 3);
        assert_eq!(summary.event_counts.tracking_updates, 0);
        assert_eq!(summary.event_counts.pvt_outputs, 0);
    }

    #[test]
    fn streaming_runner_reader_advances_tracking_after_acquisition() {
        let fs = 4_000_000.0;
        let prn_idx = 5;
        let prn = (prn_idx + 1) as u8;
        let doppler = 1_500.0;
        let code_phase = 512.0;
        let samples: Vec<Complex<f64>> = (0..3)
            .flat_map(|_| {
                synthetic_signal_ms(prn_idx, doppler, code_phase, fs, 10.0, fs as usize / 1000)
            })
            .collect();
        let path = write_complex_i16_iq_file(&samples);
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![prn]);
        config.iq_path = Some(path.clone());
        config.sample_rate_hz = fs;
        config.acquisition.acq_window_ms = 1;
        config.acquisition.noncoherent_integrations = 1;
        config.acquisition.cold_acq_interval_ms = 1;
        config.acquisition.doppler_max_hz = 2_000.0;
        config.acquisition.doppler_step_hz = 500.0;
        config.acquisition.threshold = 4.0;
        config.acquisition_ring_ms = 1;
        config.channel_admission.probation_good_epochs = 1;
        config.channel_admission.min_cn0_db_hz = 0.0;
        let mut runner = StreamingPvtRunner::new(config);
        let mut steps = Vec::new();

        let summary = runner
            .stream_iq_file_until_ms(3, |step| steps.push(step))
            .expect("stream synthetic signal file");
        fs::remove_file(path).ok();

        assert_eq!(summary.steps, 3);
        assert_eq!(summary.samples_read, 12_000);
        assert_eq!(summary.event_counts.acquisition_detections, 1);
        assert_eq!(summary.event_counts.tracking_updates, 3);
        assert_eq!(summary.event_counts.pvt_outputs, 0);
        let final_state = summary.final_state.as_ref().expect("final state");
        let final_channel = final_state
            .channels
            .iter()
            .find(|channel| channel.prn == prn)
            .expect("PRN channel state");
        assert!(final_channel.tracking_active);
        assert!(matches!(
            final_channel.state,
            ReceiverChannelState::TrackingProbation
                | ReceiverChannelState::Healthy
                | ReceiverChannelState::Suspect
        ));
        let mut saw_acquisition = false;
        let mut tracking_updates = 0usize;
        for event in steps.iter().flat_map(|step| step.events.iter()) {
            match event {
                StreamingPvtEvent::AcquisitionScanCompleted(result) => {
                    saw_acquisition |= result.results.iter().any(|result| result.detected);
                }
                StreamingPvtEvent::TrackingBatch(updates) => {
                    assert!(updates.iter().all(|update| update.prn == prn));
                    tracking_updates += updates.len();
                }
                StreamingPvtEvent::AcquisitionScanPlanned(_)
                | StreamingPvtEvent::BitSyncUpdated(_)
                | StreamingPvtEvent::NavSymbolReady(_)
                | StreamingPvtEvent::NavSubframeDecoded(_)
                | StreamingPvtEvent::PvtOutput(_) => {}
            }
        }
        assert!(saw_acquisition);
        assert!(tracking_updates >= 1);
        assert_eq!(runner.active_tracking_prns(), vec![prn]);
    }

    #[test]
    fn streaming_runner_executes_pcps_scan_and_accepts_detection() {
        let fs = 4_000_000.0;
        let prn_idx = 5;
        let prn = (prn_idx + 1) as u8;
        let doppler = 1_500.0;
        let code_phase = 512.0;
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![prn]);
        config.sample_rate_hz = fs;
        config.acquisition.acq_window_ms = 1;
        config.acquisition.noncoherent_integrations = 1;
        config.acquisition.cold_acq_interval_ms = 1;
        config.acquisition.doppler_max_hz = 2_000.0;
        config.acquisition.doppler_step_hz = 500.0;
        config.acquisition.threshold = 4.0;
        config.acquisition_ring_ms = 1;
        let mut runner = StreamingPvtRunner::new(config);

        let events = runner.ingest_samples(
            &synthetic_signal_ms(prn_idx, doppler, code_phase, fs, 10.0, fs as usize / 1000),
            1,
        );

        let completed = events
            .iter()
            .find_map(|event| match event {
                StreamingPvtEvent::AcquisitionScanCompleted(result) => Some(result),
                StreamingPvtEvent::AcquisitionScanPlanned(_)
                | StreamingPvtEvent::TrackingBatch(_)
                | StreamingPvtEvent::BitSyncUpdated(_)
                | StreamingPvtEvent::NavSymbolReady(_)
                | StreamingPvtEvent::NavSubframeDecoded(_)
                | StreamingPvtEvent::PvtOutput(_) => None,
            })
            .expect("completed acquisition scan");
        assert_eq!(completed.results.len(), 1);
        let result = &completed.results[0];
        assert!(result.detected, "peak/mean={:.2}", result.peak_to_mean);
        assert_eq!(result.prn, prn);
        assert!((result.doppler_hz - doppler).abs() <= 500.0);
        assert!((result.code_phase_chips - code_phase).abs() < 2.0);
        assert_eq!(
            runner.channels().state(prn),
            ReceiverChannelState::TrackingProbation
        );
        assert_eq!(runner.active_tracking_prns(), vec![prn]);
        let snapshot = runner.state_snapshot();
        let legacy = runner.channels().snapshots(&runner.active_tracking_prns());
        assert_eq!(legacy, snapshot.channels);
        assert!(runner
            .channels()
            .states()
            .eq(legacy.iter().map(|c| (c.prn, c.state))));
        let channel = snapshot
            .channels
            .iter()
            .find(|channel| channel.prn == prn)
            .expect("PRN snapshot");
        assert!(channel.tracking_active);
    }

    #[test]
    fn parallel_acquisition_matches_sequential_results_in_prn_order() {
        let fs = 4_000_000.0;
        let prn_idx = 5;
        let doppler = 1_500.0;
        let code_phase = 512.0;
        let window =
            synthetic_signal_ms(prn_idx, doppler, code_phase, fs, 10.0, fs as usize / 1000);
        let config = PcpsConfig {
            fs,
            doppler_max: 2_000.0,
            doppler_step: 500.0,
            noncoherent_integrations: 1,
            threshold: 4.0,
            ..Default::default()
        };
        // The scan cursor can wrap from higher PRNs back to G01 within one batch.
        let prns = [11, 1, 6];
        let doppler_searches = prns
            .iter()
            .copied()
            .map(|prn| {
                (
                    prn,
                    AcquisitionDopplerSearch {
                        center_hz: 0.0,
                        max_offset_hz: config.doppler_max,
                    },
                )
            })
            .collect();
        let plan = AcquisitionScanPlan {
            kind: AcquisitionScanKind::Cold,
            prns: prns.to_vec(),
            window_ms: 1,
            noncoherent_integrations: 1,
            doppler_searches,
        };

        let collect_power = |grids: &std::sync::Mutex<BTreeMap<_, _>>,
                             result: &AcquisitionResult,
                             grid: AcquisitionPower<'_>| {
            let grid = &grid;
            let power = (0..grid.doppler_hz.len())
                .flat_map(|row| (0..grid.cols).map(move |col| grid.power(row, col)))
                .collect::<Vec<_>>();
            grids.lock().unwrap().insert(
                result.prn,
                (
                    grid.doppler_hz.to_vec(),
                    grid.peak_row,
                    grid.peak_col,
                    power,
                ),
            );
        };
        let serial_grids = std::sync::Mutex::new(BTreeMap::new());
        let parallel_grids = std::sync::Mutex::new(BTreeMap::new());
        let sequential = acquire_prns_sequential(
            config,
            &plan,
            &window,
            0,
            1,
            Some(&|_, result, grid| collect_power(&serial_grids, result, grid)),
        );
        let parallel_pool = ThreadPoolBuilder::new()
            .num_threads(3)
            .build()
            .expect("test worker pool");
        let parallel = acquire_prns_parallel(
            &parallel_pool,
            config,
            &plan,
            &window,
            0,
            1,
            Some(&|_, result, grid| collect_power(&parallel_grids, result, grid)),
        );
        let serial_grids = serial_grids.into_inner().unwrap();
        assert_eq!(serial_grids.len(), prns.len());
        assert_eq!(serial_grids, parallel_grids.into_inner().unwrap());

        assert_eq!(
            sequential
                .iter()
                .map(|result| result.prn)
                .collect::<Vec<_>>(),
            vec![1, 6, 11]
        );
        assert_eq!(
            parallel.iter().map(|result| result.prn).collect::<Vec<_>>(),
            vec![1, 6, 11]
        );
        for (sequential, parallel) in sequential.iter().zip(parallel.iter()) {
            assert_eq!(sequential.detected, parallel.detected);
            assert_eq!(sequential.prn, parallel.prn);
            assert_eq!(sequential.sample_index, parallel.sample_index);
            assert!((sequential.doppler_hz - parallel.doppler_hz).abs() < f64::EPSILON);
            assert!((sequential.code_phase_chips - parallel.code_phase_chips).abs() < f64::EPSILON);
            assert!((sequential.peak_to_mean - parallel.peak_to_mean).abs() < f64::EPSILON);
        }
    }

    #[test]
    fn tracking_slots_follow_prn_order_when_channels_change() {
        let samples = synthetic_signal_ms(5, 1500., 512., 4e6, 10., 4000);
        let mut config = StreamingPvtConfig::default().with_parallel_worker_threads(4);
        config.parallel_tracking = false;
        let mut serial = StreamingPvtRunner::new(config.clone());
        config.parallel_tracking = true;
        let mut parallel = StreamingPvtRunner::new(config);
        for (i, count) in [1u8, 2, 5, 8, 9, 3, 0, 7, 6, 4].into_iter().enumerate() {
            let now = i as u64 + 1;
            for runner in [&mut serial, &mut parallel] {
                for prn in (1..=9).rev() {
                    if prn > count {
                        runner.reject_acquisition(prn, now);
                    } else if runner.active_tracking.get(&prn).is_none() {
                        runner.accept_acquisition(acq(prn, f64::from(prn) * 250.), now);
                    }
                }
            }
            let a = serial.process_tracking_ms(&samples, now, |_| true, |_| true);
            let b = parallel.process_tracking_ms(&samples, now, |_| true, |_| true);
            assert_eq!(tracking_updates(&b).len(), usize::from(count));
            for (index, (left, right)) in tracking_updates(&a)
                .iter()
                .zip(tracking_updates(&b))
                .enumerate()
            {
                assert_eq!(usize::from(right.prn), index + 1);
                assert_eq!(left.output, right.output);
                assert_eq!(left.state, right.state);
            }
        }
    }

    #[test]
    fn parallel_tracking_matches_serial_results_in_prn_order() {
        let fs = 4_000_000.0;
        let samples = synthetic_signal_ms(5, 1_500.0, 512.0, fs, 10.0, fs as usize / 1000);
        let mut serial_config = StreamingPvtConfig::cttc_fixed_prns(vec![1, 6]);
        serial_config.sample_rate_hz = fs;
        serial_config.parallel_tracking = false;
        serial_config.channel_admission.probation_good_epochs = 1;
        serial_config.channel_admission.min_cn0_db_hz = 0.0;
        serial_config.channel_admission.min_pll_lock_metric = 0.0;
        let mut parallel_config = serial_config.clone();
        parallel_config.parallel_tracking = true;
        let mut serial = StreamingPvtRunner::new(serial_config);
        let mut parallel = StreamingPvtRunner::new(parallel_config);
        for runner in [&mut serial, &mut parallel] {
            runner.accept_acquisition(acq(1, 1_000.0), 1);
            runner.accept_acquisition(acq(6, 1_500.0), 1);
        }

        let serial_events = serial.process_tracking_ms(&samples, 2, |_| true, |_| true);
        let parallel_events = parallel.process_tracking_ms(&samples, 2, |_| true, |_| true);
        let serial_updates = tracking_updates(&serial_events);
        let parallel_updates = tracking_updates(&parallel_events);

        assert_eq!(serial_updates.len(), 2);
        assert_eq!(
            serial_updates
                .iter()
                .map(|update| update.prn)
                .collect::<Vec<_>>(),
            vec![1, 6]
        );
        for (serial, parallel) in serial_updates.iter().zip(parallel_updates) {
            assert_eq!(serial.prn, parallel.prn);
            assert_eq!(serial.state, parallel.state);
            assert_eq!(serial.output, parallel.output);
        }
    }

    #[test]
    fn streaming_runner_processes_active_tracking_and_promotes_channel() {
        let fs = 4_000_000.0;
        let prn_idx = 5;
        let prn = (prn_idx + 1) as u8;
        let doppler = 1_500.0;
        let code_phase = 512.0;
        let samples =
            synthetic_signal_ms(prn_idx, doppler, code_phase, fs, 10.0, fs as usize / 1000);
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![prn]);
        config.sample_rate_hz = fs;
        config.acquisition.acq_window_ms = 1;
        config.acquisition.noncoherent_integrations = 1;
        config.acquisition.cold_acq_interval_ms = 1;
        config.acquisition.doppler_max_hz = 2_000.0;
        config.acquisition.doppler_step_hz = 500.0;
        config.acquisition.threshold = 4.0;
        config.acquisition_ring_ms = 1;
        config.channel_admission.probation_good_epochs = 1;
        config.channel_admission.min_cn0_db_hz = 0.0;
        config.channel_admission.min_pll_lock_metric = 0.0;
        config.channel_admission.max_abs_dll_error_chips = f64::INFINITY;
        config.channel_admission.max_doppler_jump_hz = f64::INFINITY;
        config.tracking.cn0_samples = 2;
        config.bit_sync_start_ms = 0;
        let mut runner = StreamingPvtRunner::new(config);
        runner.ingest_samples(&samples, 1);

        runner.process_tracking_ms(&samples, 2, |_| true, |_| true);
        let events = runner.process_tracking_ms(&samples, 3, |_| true, |_| true);

        assert_eq!(events.len(), 1);
        let StreamingPvtEvent::TrackingBatch(updates) = &events[0] else {
            panic!("expected tracking batch");
        };
        let update = updates.first().expect("one tracking update");
        assert_eq!(update.prn, prn);
        assert_eq!(update.now_ms, 3);
        assert!(update.output.pll_lock_metric > 0.0);
        assert_eq!(update.state, ReceiverChannelState::Healthy);
        assert_eq!(runner.channels().state(prn), ReceiverChannelState::Healthy);
        assert_eq!(runner.channels().pvt_eligible_prns(), vec![prn]);
    }

    #[test]
    fn streaming_runner_accumulates_twenty_ms_nav_symbol_after_bit_boundary() {
        let fs = 4_000_000.0;
        let prn_idx = 5;
        let prn = (prn_idx + 1) as u8;
        let doppler = 1_500.0;
        let code_phase = 512.0;
        let samples =
            synthetic_signal_ms(prn_idx, doppler, code_phase, fs, 10.0, fs as usize / 1000);
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![prn]);
        config.sample_rate_hz = fs;
        config.acquisition.acq_window_ms = 1;
        config.acquisition.noncoherent_integrations = 1;
        config.acquisition.cold_acq_interval_ms = 1;
        config.acquisition.doppler_max_hz = 2_000.0;
        config.acquisition.doppler_step_hz = 500.0;
        config.acquisition.threshold = 4.0;
        config.acquisition_ring_ms = 1;
        config.channel_admission.probation_good_epochs = 1;
        config.channel_admission.min_cn0_db_hz = 0.0;
        config.channel_admission.min_pll_lock_metric = 0.0;
        config.bit_sync_start_ms = 0;
        let mut runner = StreamingPvtRunner::new(config);
        runner.ingest_samples(&samples, 1);
        assert!(runner.set_tracking_bit_boundary(prn, 0));

        let mut nav_symbols = Vec::new();
        for now_ms in 2..22 {
            for event in runner.process_tracking_ms(&samples, now_ms, |_| true, |_| true) {
                if let StreamingPvtEvent::NavSymbolReady(symbol) = event {
                    nav_symbols.push(symbol);
                }
            }
        }

        assert_eq!(nav_symbols.len(), 1);
        assert_eq!(nav_symbols[0].prn, prn);
        assert_eq!(nav_symbols[0].now_ms, 21);
        assert!(nav_symbols[0].symbol.abs() > 0.0);
    }

    #[test]
    fn streaming_runner_emits_nav_symbol_after_tracking_update_for_same_step() {
        let fs = 4_000_000.0;
        let prn_idx = 5;
        let prn = (prn_idx + 1) as u8;
        let samples = synthetic_signal_ms(prn_idx, 1_500.0, 512.0, fs, 10.0, fs as usize / 1000);
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![prn]);
        config.sample_rate_hz = fs;
        config.acquisition.acq_window_ms = 1;
        config.acquisition.noncoherent_integrations = 1;
        config.acquisition.cold_acq_interval_ms = 1;
        config.acquisition.doppler_max_hz = 2_000.0;
        config.acquisition.doppler_step_hz = 500.0;
        config.acquisition.threshold = 4.0;
        config.acquisition_ring_ms = 1;
        config.channel_admission.probation_good_epochs = 1;
        config.channel_admission.min_cn0_db_hz = 0.0;
        config.channel_admission.min_pll_lock_metric = 0.0;
        config.bit_sync_start_ms = 0;
        let mut runner = StreamingPvtRunner::new(config);
        runner.ingest_samples(&samples, 1);
        assert!(runner.set_tracking_bit_boundary(prn, 0));

        let mut events = Vec::new();
        for now_ms in 2..=21 {
            events = runner.process_tracking_ms(&samples, now_ms, |_| true, |_| true);
            if events
                .iter()
                .any(|event| matches!(event, StreamingPvtEvent::NavSymbolReady(_)))
            {
                break;
            }
        }

        let tracking_idx = events
            .iter()
            .position(|event| matches!(event, StreamingPvtEvent::TrackingBatch(_)))
            .expect("tracking update");
        let nav_idx = events
            .iter()
            .position(|event| matches!(event, StreamingPvtEvent::NavSymbolReady(_)))
            .expect("nav symbol");
        assert!(tracking_idx < nav_idx);
    }

    #[test]
    fn streaming_runner_records_tow_history_from_nav_symbol_events() {
        let mut runner = StreamingPvtRunner::new(StreamingPvtConfig::cttc_fixed_prns(vec![11]));
        runner.record_nav_event(&StreamingPvtEvent::NavSymbolReady(StreamingNavSymbol {
            prn: 11,
            now_ms: 6_000,
            symbol: 123.0,
            decoded_tow_sow: Some(345_600.02),
            rx_sample: Some(24_000_000.0),
        }));

        let history = runner.nav_state().tow_history(11).expect("tow history");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].rx_sample, 24_000_000.0);
        assert_eq!(history[0].tow_sow, 345_600.02);
    }

    #[test]
    fn streaming_runner_builds_observables_input_from_healthy_tracking_channels() {
        let fs = 4_000_000.0;
        let prn_idx = 5;
        let prn = (prn_idx + 1) as u8;
        let samples = synthetic_signal_ms(prn_idx, 1_500.0, 512.0, fs, 10.0, fs as usize / 1000);
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![prn]);
        config.sample_rate_hz = fs;
        config.acquisition.acq_window_ms = 1;
        config.acquisition.noncoherent_integrations = 1;
        config.acquisition.cold_acq_interval_ms = 1;
        config.acquisition.doppler_max_hz = 2_000.0;
        config.acquisition.doppler_step_hz = 500.0;
        config.acquisition.threshold = 4.0;
        config.acquisition_ring_ms = 1;
        config.channel_admission.probation_good_epochs = 1;
        config.channel_admission.min_cn0_db_hz = 0.0;
        config.channel_admission.min_pll_lock_metric = 0.0;
        config.channel_admission.max_abs_dll_error_chips = f64::INFINITY;
        config.channel_admission.max_doppler_jump_hz = f64::INFINITY;
        config.tracking.cn0_samples = 2;
        config.bit_sync_start_ms = 0;
        let mut runner = StreamingPvtRunner::new(config);
        runner.ingest_samples(&samples, 1);
        runner.process_tracking_ms(&samples, 2, |_| true, |_| true);
        runner.process_tracking_ms(&samples, 3, |_| true, |_| true);
        runner.record_nav_event(&StreamingPvtEvent::NavSymbolReady(StreamingNavSymbol {
            prn,
            now_ms: 6_000,
            symbol: 1.0,
            decoded_tow_sow: Some(600.0),
            rx_sample: Some(40_000_000.0),
        }));
        runner.record_nav_event(&StreamingPvtEvent::NavSymbolReady(StreamingNavSymbol {
            prn,
            now_ms: 6_100,
            symbol: 1.0,
            decoded_tow_sow: Some(600.1),
            rx_sample: Some(40_400_000.0),
        }));
        runner.record_nav_event(&StreamingPvtEvent::NavSubframeDecoded(Box::new(
            StreamingNavDecode {
                prn,
                now_ms: 6_000,
                rx_sample: 40_000_000,
                subframe_id: 1,
                tow_count: 100,
                ephemeris: None,
                ionosphere: None,
            },
        )));
        let snapshots = runner.tracking_channel_snapshots();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(snapshots[0].prn, prn);
        assert_eq!(snapshots[0].tow_count, 100);
        assert_eq!(snapshots[0].how_epoch_rx_sample, 40_000_000.0);
        assert_eq!(snapshots[0].tow_history.len(), 2);

        let inputs = runner.observables_input(40_400_000.0);
        assert_eq!(inputs.nco_reference.len(), 1);
        assert_eq!(inputs.tracking_timestamp.len(), 1);
        assert_eq!(inputs.tracking_timestamp[0].prn, prn);
        assert!(inputs.tracking_timestamp[0].tracking_jitter_chips >= 0.0);

        let epoch = runner
            .pseudorange_epoch_at(40_400_000.0)
            .expect("pseudorange epoch");
        assert_eq!(epoch.pseudoranges.len(), 1);
        assert_eq!(epoch.pseudoranges[0].prn, prn);
    }

    #[test]
    fn streaming_runner_interpolates_doppler_to_common_receive_epoch() {
        let previous = tracking_output(4_000, 7_999, 1_000.0);
        let current = tracking_output(8_000, 8_001, 1_200.0);

        let doppler = interpolate_tracking_doppler(&previous, &current, 6_000.0)
            .expect("common epoch is bracketed");

        assert!((doppler - 1_100.0).abs() < 1e-12);
    }

    #[test]
    fn streaming_runner_averages_doppler_once_per_pvt_epoch() {
        let history = VecDeque::from([
            DopplerHistorySample {
                rx_sample: 1_000.0,
                doppler_hz: 900.0,
            },
            DopplerHistorySample {
                rx_sample: 2_000.0,
                doppler_hz: 1_000.0,
            },
            DopplerHistorySample {
                rx_sample: 3_000.0,
                doppler_hz: 1_200.0,
            },
        ]);

        let doppler =
            average_epoch_doppler(&history, 3_000.0, 2_000.0).expect("epoch contains two samples");

        assert!((doppler - 1_100.0).abs() < 1e-12);
    }

    #[test]
    fn streaming_runner_solves_and_emits_pvt_output_from_observables_epoch() {
        let mut config = StreamingPvtConfig::cttc_fixed_prns(vec![1, 2, 3, 4]);
        config.channel_admission.probation_good_epochs = 1;
        config.channel_admission.min_cn0_db_hz = 0.0;
        config.channel_admission.min_pll_lock_metric = 0.0;
        config.pvt_output_rate_ms = 100;
        let mut runner = StreamingPvtRunner::new(config);
        runner.acquisition_ring = AcquisitionRingBuffer::new(1, 40_400_000);

        for prn in 1..=4 {
            let doppler_hz = -1_000.0 - prn as f64 * 10.0;
            runner.accept_acquisition(acq(prn, doppler_hz), 1);
            runner.observe_tracking(prn, good_obs(doppler_hz), 2);
            runner
                .active_tracking
                .get_mut(&prn)
                .expect("active tracking")
                .latest_tracking_output = Some(tracking_output(
                40_400_000,
                40_400_000 + prn as u64,
                doppler_hz,
            ));
            runner.record_nav_event(&StreamingPvtEvent::NavSymbolReady(StreamingNavSymbol {
                prn,
                now_ms: 6_000,
                symbol: 1.0,
                decoded_tow_sow: Some(600.0 + prn as f64 * 0.001),
                rx_sample: Some(40_000_000.0),
            }));
            runner.record_nav_event(&StreamingPvtEvent::NavSymbolReady(StreamingNavSymbol {
                prn,
                now_ms: 6_100,
                symbol: 1.0,
                decoded_tow_sow: Some(600.1 + prn as f64 * 0.001),
                rx_sample: Some(40_400_000.0),
            }));
            runner.record_nav_event(&StreamingPvtEvent::NavSubframeDecoded(Box::new(
                StreamingNavDecode {
                    prn,
                    now_ms: 6_000,
                    rx_sample: 40_000_000,
                    subframe_id: 1,
                    tow_count: 100,
                    ephemeris: None,
                    ionosphere: None,
                },
            )));
        }

        let event = runner
            .solve_and_maybe_emit_pvt(100)
            .expect("PVT output event");
        let StreamingPvtEvent::PvtOutput(output) = event else {
            panic!("expected PVT output");
        };
        assert_eq!(output.epoch_index, 0);
        assert_eq!(output.quality.n_sats, 0);
        let receiver_time_sow = output.time.receiver_time_sow.expect("receiver SOW");
        assert!((600.0..601.0).contains(&receiver_time_sow));
        assert_eq!(runner.state_snapshot().next_pvt_output_ms, 200);

        let event = runner
            .solve_and_maybe_emit_pvt(200)
            .expect("second PVT output event");
        let StreamingPvtEvent::PvtOutput(output) = event else {
            panic!("expected second PVT output");
        };
        assert_eq!(output.epoch_index, 1);
    }

    #[test]
    fn ring_buffer_keeps_latest_samples_with_absolute_index() {
        let mut ring = AcquisitionRingBuffer::new(4, 100);
        ring.push_samples(&[
            Complex::new(1.0, 0.0),
            Complex::new(2.0, 0.0),
            Complex::new(3.0, 0.0),
        ]);
        assert_eq!(ring.latest_window(2).unwrap().0, 101);

        ring.push_samples(&[
            Complex::new(4.0, 0.0),
            Complex::new(5.0, 0.0),
            Complex::new(6.0, 0.0),
        ]);

        assert_eq!(ring.start_sample_index(), 102);
        assert_eq!(ring.next_sample_index(), 106);
        let (sample_index, window) = ring.latest_window(3).unwrap();
        assert_eq!(sample_index, 103);
        let re: Vec<f64> = window.iter().map(|sample| sample.re).collect();
        assert_eq!(re, vec![4.0, 5.0, 6.0]);
    }

    #[test]
    fn ring_buffer_copies_windows_across_the_storage_boundary() {
        let mut ring = AcquisitionRingBuffer::new(5, 200);
        ring.push_samples(&[
            Complex::new(1.0, 0.0),
            Complex::new(2.0, 0.0),
            Complex::new(3.0, 0.0),
            Complex::new(4.0, 0.0),
        ]);
        ring.push_samples(&[
            Complex::new(5.0, 0.0),
            Complex::new(6.0, 0.0),
            Complex::new(7.0, 0.0),
        ]);

        let (sample_index, window) = ring.latest_window(5).unwrap();
        assert_eq!(sample_index, 202);
        assert_eq!(
            window.iter().map(|sample| sample.re).collect::<Vec<_>>(),
            vec![3.0, 4.0, 5.0, 6.0, 7.0]
        );
    }

    #[test]
    fn ring_buffer_keeps_only_the_tail_of_oversized_input() {
        let mut ring = AcquisitionRingBuffer::new(3, 300);
        ring.push_samples(&[
            Complex::new(1.0, 0.0),
            Complex::new(2.0, 0.0),
            Complex::new(3.0, 0.0),
            Complex::new(4.0, 0.0),
            Complex::new(5.0, 0.0),
        ]);

        assert_eq!(ring.start_sample_index(), 302);
        assert_eq!(ring.next_sample_index(), 305);
        assert_eq!(
            ring.latest_window(3)
                .unwrap()
                .1
                .iter()
                .map(|sample| sample.re)
                .collect::<Vec<_>>(),
            vec![3.0, 4.0, 5.0]
        );
    }

    #[test]
    fn zero_capacity_ring_tracks_absolute_position_without_samples() {
        let mut ring = AcquisitionRingBuffer::new(0, 400);
        ring.push_samples(&[Complex::new(1.0, 0.0), Complex::new(2.0, 0.0)]);

        assert!(ring.is_empty());
        assert_eq!(ring.start_sample_index(), 402);
        assert_eq!(ring.next_sample_index(), 402);
        assert_eq!(ring.latest_window(0), Some((402, Vec::new())));
        assert_eq!(ring.latest_window(1), None);
    }
}

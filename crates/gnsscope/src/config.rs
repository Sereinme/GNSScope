use gnss_core::acquisition::{CnavSearch, L2C_SEARCH, L5_SEARCH, SearchProfile};
use gnss_core::io::IqFormat;
use gnss_core::receiver::{CnavConfig, CnavLoops, CnavQuality, StreamingPvtConfig};
use rune::TextEdit;
use serde::{Deserialize, Serialize};

/// Absent in pre-0.8.6 records. A new L1 draft explicitly selects Standard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileGrid {
    #[default]
    Off,
    Standard,
    Wide,
    Fine,
    WideFine,
}

impl ProfileGrid {
    pub fn cnav(self) -> gnss_core::receiver::CnavProfile {
        use gnss_core::receiver::CnavProfile as Grid;
        match self {
            Self::Off => Grid::Off,
            Self::Standard => Grid::Standard,
            Self::Wide => Grid::Wide,
            Self::Fine => Grid::Fine,
            Self::WideFine => Grid::WideFine,
        }
    }
    pub fn off(&self) -> bool {
        *self == Self::Off
    }
    pub fn step(self) -> f64 {
        if matches!(self, Self::Fine | Self::WideFine) {
            0.05
        } else {
            0.1
        }
    }
    pub fn radius(self) -> f64 {
        if matches!(self, Self::Wide | Self::WideFine) {
            1.5
        } else {
            1.
        }
    }
    pub fn delays(self) -> impl ExactSizeIterator<Item = f64> {
        let n = (self.radius() / self.step()).round() as i32;
        let count = if self.off() { 0 } else { (2 * n + 1) as usize };
        (0..count).map(move |i| (i as i32 - n) as f64 * self.step())
    }
}

/// Stable names shared by presets, archived epochs and CSV exports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum L5Policy {
    #[default]
    Strict,
    Research,
    L1Reference,
}

impl L5Policy {
    pub fn strict(&self) -> bool {
        *self == Self::Strict
    }

    pub fn receiver(self) -> gnss_core::l5::HealthPolicy {
        use gnss_core::l5::HealthPolicy;
        match self {
            Self::Strict => HealthPolicy::Strict,
            Self::Research => HealthPolicy::Research,
            Self::L1Reference => HealthPolicy::L1Reference,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Strict => "strict",
            Self::Research => "research",
            Self::L1Reference => "l1_reference",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Signal {
    #[default]
    #[serde(rename = "GPS-L1CA")]
    L1,
    #[serde(rename = "GPS-L2CM")]
    Cm,
    #[serde(rename = "GPS-L2C")]
    L2c,
    #[serde(rename = "GPS-L5")]
    L5,
    #[serde(rename = "GPS-L1C")]
    L1c,
    #[serde(rename = "BDS-B1I")]
    B1i,
}

impl Signal {
    fn native_rate(self) -> u64 {
        if self == Self::L5 {
            gnss_core::l5::FS
        } else {
            gnss_core::l2cm::SAMPLE_RATE
        }
    }
    pub fn search_profile(self) -> Option<SearchProfile> {
        match self {
            Self::L2c => Some(L2C_SEARCH),
            Self::L5 => Some(L5_SEARCH),
            Self::L1 | Self::Cm | Self::L1c | Self::B1i => None,
        }
    }

    fn legacy(&self) -> bool {
        *self == Self::L1
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::L1 => "GPS L1 C/A",
            Self::Cm => "GPS L2C CM",
            Self::L2c => "GPS-L2C",
            Self::L5 => "GPS-L5",
            Self::L1c => "GPS-L1C",
            Self::B1i => "BDS-B1I",
        }
    }
}

// Keep serialization in the desktop. Older records omit this entire object,
// including runs with L1-only min_cn0 fields. A partial object is invalid.
#[derive(Serialize, Deserialize)]
#[serde(remote = "CnavQuality", deny_unknown_fields)]
struct QualityFields {
    min_tracking_power: f64,
    min_range_cn0_dbhz: f64,
    min_fix_satellites: usize,
    max_velocity_residual_mps: f64,
}

fn default_quality(quality: &CnavQuality) -> bool {
    *quality == CnavQuality::default()
}

// Level gains and sample offsets are distinct from L1 bandwidths and chips.
// Presence also marks integration, retry and alpha as actual CNAV settings.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CnavTuning {
    dll_gain: f64,
    carrier_gain: f64,
    tap_radius_samples: usize,
}

impl From<CnavLoops> for CnavTuning {
    fn from(loops: CnavLoops) -> Self {
        Self {
            dll_gain: loops.dll_gain,
            carrier_gain: loops.carrier_gain,
            tap_radius_samples: loops.tap_radius_samples,
        }
    }
}

// Older records contain unrelated L1 values for the power window, scan
// budget and execution flags. Only this extension opts in to those fields.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CnavAdmission {
    min_coherence: f64,
    confirmation: usize,
    loss_periods: u8,
}

impl From<CnavConfig> for CnavAdmission {
    fn from(c: CnavConfig) -> Self {
        Self {
            min_coherence: c.min_coherence,
            confirmation: c.confirmation,
            loss_periods: c.loss_periods,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentTuning {
    pub code_gain: f64,
    pub carrier_gain: f64,
    pub min_power: f64,
    pub confirmation: u8,
    pub loss_periods: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(skip_serializing_if = "Signal::legacy")]
    pub signal: Signal,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_prns: Option<u64>,
    // 0.8.7 stored unused L1 defaults alongside component settings. Only
    // this marker makes the additional fields receiver inputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component_tuning: Option<ComponentTuning>,
    #[serde(skip_serializing_if = "L5Policy::strict")]
    pub l5_health_policy: L5Policy,
    // Earlier CNAV records serialized unused L1 defaults in the acquisition
    // fields. Only a marked record uses them for the L2C or L5 receiver.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub has_cnav_search: bool,
    #[serde(with = "QualityFields", skip_serializing_if = "default_quality")]
    pub cnav_quality: CnavQuality,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cnav_tuning: Option<CnavTuning>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cnav_admission: Option<CnavAdmission>,
    pub initial_position_lla_deg_m: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gps_week_rollover_reference: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recording_time: Option<RecordingTime>,
    pub enable_carrier_smoothing: bool,
    pub enable_kalman: bool,
    pub enable_integer_ms_ambiguity_resolution: bool,
    pub enable_raim: bool,
    pub average_doppler_over_pvt_epoch: bool,
    pub carrier_aiding: bool,
    pub parallel_acquisition: bool,
    pub parallel_tracking: bool,
    pub auto_discover_colocated_nav: bool,
    pub use_rinex_nav_environment: bool,
    pub cold_interval_ms: u64,
    pub reacquisition_interval_ms: u64,
    pub prns_per_scan: usize,
    pub spacing_chips: f64,
    #[serde(skip_serializing_if = "ProfileGrid::off")]
    pub profile_grid: ProfileGrid,
    pub cn0_samples: usize,
    pub cn0_alpha: f64,
    pub min_pll_lock: f64,
    pub min_cn0: f64,
    pub probation_epochs: usize,
    pub pvt_output_rate_ms: u64,
    pub sample_rate_hz: usize,
    pub intermediate_frequency_hz: f64,
    pub duration_ms: usize,
    pub prn: u8,
    pub acquisition_window_ms: usize,
    pub acquisition_threshold: f64,
    pub doppler_max_hz: f64,
    pub doppler_step_hz: f64,
    pub dll_bandwidth_hz: f64,
    pub pll_bandwidth_hz: f64,
}

impl Default for Settings {
    fn default() -> Self {
        let config = StreamingPvtConfig::default();
        Self {
            signal: Signal::L1,
            component_prns: None,
            component_tuning: None,
            l5_health_policy: L5Policy::Strict,
            has_cnav_search: false,
            cnav_quality: CnavQuality::default(),
            cnav_tuning: None,
            cnav_admission: None,
            sample_rate_hz: 4_000_000,
            initial_position_lla_deg_m: None,
            gps_week_rollover_reference: None,
            recording_time: None,
            enable_carrier_smoothing: false,
            enable_kalman: false,
            enable_integer_ms_ambiguity_resolution: false,
            enable_raim: true,
            average_doppler_over_pvt_epoch: true,
            carrier_aiding: true,
            parallel_acquisition: false,
            parallel_tracking: false,
            auto_discover_colocated_nav: true,
            use_rinex_nav_environment: false,
            cold_interval_ms: config.acquisition.cold_acq_interval_ms,
            reacquisition_interval_ms: config.acquisition.reacq_interval_ms,
            prns_per_scan: config.acquisition.max_acq_prns_per_scan,
            spacing_chips: config.tracking.early_late_spc,
            profile_grid: ProfileGrid::Off,
            cn0_samples: config.tracking.cn0_samples,
            cn0_alpha: config.tracking.cn0_smoother_alpha,
            min_pll_lock: config.channel_admission.min_pll_lock_metric,
            min_cn0: config.channel_admission.min_cn0_db_hz,
            probation_epochs: config.channel_admission.probation_good_epochs,
            pvt_output_rate_ms: config.pvt_output_rate_ms,
            intermediate_frequency_hz: 0.0,
            duration_ms: 40,
            prn: 1,
            acquisition_window_ms: config.acquisition.acq_window_ms,
            acquisition_threshold: config.acquisition.threshold,
            doppler_max_hz: config.acquisition.doppler_max_hz,
            doppler_step_hz: 500.0,
            dll_bandwidth_hz: config.tracking.dll_bw,
            pll_bandwidth_hz: config.tracking.pll_bw,
        }
    }
}

impl Settings {
    pub fn l5(self) -> bool {
        self.signal == Signal::L5
    }
    pub fn cnav(self) -> bool {
        self.signal.search_profile().is_some()
    }

    /// Resolve a copy for display or a new job. Never rewrite the source record.
    pub fn resolved(self) -> Self {
        if self.components() {
            return self.resolved_components();
        }
        let Some(profile) = self.signal.search_profile() else {
            return self;
        };
        let mut s = self;
        if !s.has_cnav_search {
            s.has_cnav_search = true;
            s.doppler_max_hz = f64::from(profile.defaults.doppler_max_hz);
            s.doppler_step_hz = f64::from(profile.doppler_step_hz);
            s.acquisition_threshold = profile.defaults.min_peak_ratio;
            s.cold_interval_ms = u64::from(profile.defaults.rescan_ms);
            s.pvt_output_rate_ms = 200;
        }
        if s.cnav_tuning.is_none() {
            let defaults = s.cnav_defaults();
            s.acquisition_window_ms = defaults.integration_ms as usize;
            s.reacquisition_interval_ms = defaults.retry_ms.into();
            s.cn0_alpha = defaults.loops.cn0_alpha;
        }
        if s.cnav_admission.is_none() {
            let c = s.cnav_defaults();
            s.cn0_samples = c.cn0_window;
            s.min_cn0 = c.min_tracking_cn0;
            s.prns_per_scan = c.prns_per_scan;
            s.parallel_acquisition = c.parallel_acquisition;
            s.parallel_tracking = c.parallel_tracking;
            s.enable_raim = c.raim;
            s.enable_carrier_smoothing = c.hatch;
            s.enable_kalman = c.kalman;
            s.profile_grid = ProfileGrid::Off;
            s.average_doppler_over_pvt_epoch = c.average_doppler;
            s.carrier_aiding = c.carrier_aiding;
        }
        s
    }

    fn cnav_defaults(self) -> CnavConfig {
        if self.l5() {
            CnavConfig::l5()
        } else {
            CnavConfig::l2c()
        }
    }

    fn tuning(self) -> CnavTuning {
        self.cnav_tuning
            .unwrap_or_else(|| self.cnav_defaults().loops.into())
    }

    fn admission(self) -> CnavAdmission {
        self.cnav_admission
            .unwrap_or_else(|| self.cnav_defaults().into())
    }

    pub fn cnav_config(self) -> Result<CnavConfig, String> {
        let profile = self
            .signal
            .search_profile()
            .ok_or("Expected a CNAV receiver.")?;
        let s = self.resolved();
        if (self.cnav_admission.is_none() && s.pvt_output_rate_ms != 200)
            || (self.cnav_admission.is_some()
                && (self.cnav_tuning.is_none() || !self.has_cnav_search))
            || (self.cnav_tuning.is_none()
                && (s.doppler_step_hz != f64::from(profile.doppler_step_hz)
                    || s.duration_ms != 0
                    || s.prn != 0))
        {
            return Err("Inconsistent CNAV receiver settings.".into());
        }
        let doppler_max_hz = s.doppler_max_hz as u32;
        let doppler_step_hz = s.doppler_step_hz as u32;
        if f64::from(doppler_max_hz) != s.doppler_max_hz
            || f64::from(doppler_step_hz) != s.doppler_step_hz
        {
            return Err("Select a Doppler range on the acquisition grid.".into());
        }
        let search = CnavSearch {
            doppler_max_hz,
            min_peak_ratio: s.acquisition_threshold,
            rescan_ms: s
                .cold_interval_ms
                .try_into()
                .map_err(|_| "Select a rescan interval aligned to the receiver clock.")?,
        };
        let tuning = s.tuning();
        let gates = s.admission();
        let config = CnavConfig {
            search,
            output_ms: s
                .pvt_output_rate_ms
                .try_into()
                .map_err(|_| "CNAV output must be 20–3000 ms in steps of 20 ms.")?,
            prns_per_scan: s.prns_per_scan,
            cn0_window: s.cn0_samples,
            min_tracking_cn0: s.min_cn0,
            min_coherence: gates.min_coherence,
            confirmation: gates.confirmation,
            loss_periods: gates.loss_periods,
            parallel_acquisition: s.parallel_acquisition,
            parallel_tracking: s.parallel_tracking,
            raim: s.enable_raim,
            hatch: s.enable_carrier_smoothing,
            kalman: s.enable_kalman,
            profile: s.profile_grid.cnav(),
            average_doppler: s.average_doppler_over_pvt_epoch,
            carrier_aiding: s.carrier_aiding,
            quality: s.cnav_quality,
            prn: s.prn,
            doppler_step_hz,
            duration_ms: s
                .duration_ms
                .try_into()
                .map_err(|_| "Analysis window exceeds the supported sample count.")?,
            integration_ms: s
                .acquisition_window_ms
                .try_into()
                .map_err(|_| "Invalid CNAV integration time.")?,
            retry_ms: s.reacquisition_interval_ms.try_into().map_err(
                |_| "Reacquisition must align with the receiver clock and be at most 60000 ms.",
            )?,
            loops: CnavLoops {
                dll_gain: tuning.dll_gain,
                carrier_gain: tuning.carrier_gain,
                tap_radius_samples: tuning.tap_radius_samples,
                cn0_alpha: s.cn0_alpha,
            },
        };
        let validation = if s.l5() {
            config.validate_l5()
        } else {
            config.validate_l2c()
        };
        // Keep the receiver's ASCII diagnostics and use the editor's notation here.
        validation.map_err(|message| message.replace("C/N0", "C/N₀"))?;
        Ok(config)
    }

    pub fn check_cnav(self, format: IqFormat) -> Result<(), String> {
        self.cnav_config()?;
        if !self.l5() && !self.l5_health_policy.strict() {
            return Err("L5 health policy requires GPS-L5.".into());
        }
        if self.cnav_admission.is_none() && !self.native_input(format) {
            return Err("Inconsistent CNAV receiver settings.".into());
        }
        self.cnav_input(format).validate(self.l5())?;
        if self.auto_discover_colocated_nav
            || self.use_rinex_nav_environment
            || self.initial_position_lla_deg_m.is_some()
        {
            return Err("CNAV requires autonomous navigation.".into());
        }
        Ok(())
    }
    pub fn cnav_input(self, format: IqFormat) -> gnss_core::io::cnav::CnavInput {
        gnss_core::io::cnav::CnavInput {
            rate_hz: self.sample_rate_hz as u64,
            if_hz: self.intermediate_frequency_hz,
            format,
        }
    }
    fn native_input(self, format: IqFormat) -> bool {
        format.is_iq8()
            && self.intermediate_frequency_hz == 0.
            && self.sample_rate_hz as u64 == self.signal.native_rate()
    }
    pub fn l2c(self) -> bool {
        self.signal == Signal::L2c
    }

    pub fn l1ca(self) -> bool {
        self.signal == Signal::L1
    }

    pub fn cm(self) -> bool {
        self.signal == Signal::Cm
    }

    pub fn check_cm(self, format: IqFormat) -> Result<(), String> {
        if !format.is_iq8()
            || self.sample_rate_hz != gnss_core::l2cm::SAMPLE_RATE as usize
            || self.intermediate_frequency_hz != 0.0
        {
            return Err("L2C CM requires signed Int8 IQ, 10.23 Msps and zero IF.".into());
        }
        if !(1..=32).contains(&self.prn) {
            return Err("Select one GPS PRN from 1 to 32.".into());
        }
        Ok(())
    }

    pub fn receiver(self) -> StreamingPvtConfig {
        let mut config = if self.prn == 0 {
            StreamingPvtConfig::default()
        } else {
            StreamingPvtConfig::cttc_fixed_prns(vec![self.prn])
        };
        config.sample_rate_hz = self.sample_rate_hz as f64;
        config.intermediate_frequency_hz = self.intermediate_frequency_hz;
        config.tracking.fs = config.sample_rate_hz;
        config.tracking.if_freq = config.intermediate_frequency_hz;
        config.acquisition_ring_ms = self.acquisition_window_ms;
        config.acquisition.cold_acq_interval_ms = self.cold_interval_ms;
        config.acquisition.reacq_interval_ms = self.reacquisition_interval_ms;
        config.acquisition.max_acq_prns_per_scan = self.prns_per_scan;
        config.tracking.early_late_spc = self.spacing_chips;
        config.tracking.cn0_samples = self.cn0_samples;
        config.tracking.cn0_smoother_alpha = self.cn0_alpha;
        config.channel_admission.min_pll_lock_metric = self.min_pll_lock;
        config.channel_admission.min_cn0_db_hz = self.min_cn0;
        config.channel_admission.probation_good_epochs = self.probation_epochs;
        config.pvt_output_rate_ms = self.pvt_output_rate_ms;
        config.parallel_acquisition = self.parallel_acquisition;
        config.parallel_tracking = self.parallel_tracking;
        config.tracking.carrier_aiding = self.carrier_aiding;
        config.average_doppler_over_pvt_epoch = self.average_doppler_over_pvt_epoch;
        config.rinex_nav.auto_discover_colocated = self.auto_discover_colocated_nav;
        config.rinex_nav.use_environment = self.use_rinex_nav_environment;
        let pvt = &mut config.continuous_pvt;
        pvt.gps_week_rollover_reference = self.reference_week();
        pvt.recording_time = self.recording_time.and_then(RecordingTime::check);
        pvt.hatch = self.enable_carrier_smoothing.then(Default::default);
        pvt.kalman = self.enable_kalman.then(Default::default);
        pvt.integer_ms_ambiguity = self
            .enable_integer_ms_ambiguity_resolution
            .then(Default::default);
        if !self.enable_raim {
            pvt.wls.raim_max_exclusions = 0;
        }
        pvt.initial_position_lla_rad = self
            .initial_position_lla_deg_m
            .map(|[lat, lon, h]| [lat.to_radians(), lon.to_radians(), h]);
        config.acquisition.acq_window_ms = self.acquisition_window_ms;
        config.acquisition.noncoherent_integrations = self.acquisition_window_ms;
        config.acquisition.threshold = self.acquisition_threshold;
        config.acquisition.doppler_max_hz = self.doppler_max_hz;
        config.acquisition.doppler_step_hz = self.doppler_step_hz;
        config.tracking.dll_bw = self.dll_bandwidth_hz;
        config.tracking.pll_bw = self.pll_bandwidth_hz;
        config
    }

    pub fn samples_per_ms(self) -> usize {
        (self.sample_rate_hz / 1000).max(1)
    }

    /// Sample count for progress, preview and processing, including a partial final ms.
    pub fn file_samples(self, available: u64) -> usize {
        let available = usize::try_from(available).unwrap_or(usize::MAX);
        if self.cm() || (self.cnav() || self.components()) && self.duration_ms == 0 {
            available
        } else {
            available.min(self.samples_per_ms().saturating_mul(self.duration_ms))
        }
    }

    pub fn value(self, field: Field) -> String {
        if let Some(t) = self.component_tuning {
            match field {
                Field::CodeGain => return t.code_gain.to_string(),
                Field::CarrierGain => return t.carrier_gain.to_string(),
                Field::TrackingPower => return t.min_power.to_string(),
                Field::Confirmation => return t.confirmation.to_string(),
                Field::LossPeriods => return t.loss_periods.to_string(),
                _ => {}
            }
        }
        match field {
            Field::Coherence => self.admission().min_coherence.to_string(),
            Field::Confirmation => self.admission().confirmation.to_string(),
            Field::LossPeriods => self.admission().loss_periods.to_string(),
            Field::CodeGain => self.tuning().dll_gain.to_string(),
            Field::CarrierGain => self.tuning().carrier_gain.to_string(),
            Field::TapRadius => self.tuning().tap_radius_samples.to_string(),
            Field::TrackingPower => self.cnav_quality.min_tracking_power.to_string(),
            Field::RangeCn0 => self.cnav_quality.min_range_cn0_dbhz.to_string(),
            Field::FixSatellites => self.cnav_quality.min_fix_satellites.to_string(),
            Field::VelocityResidual => self.cnav_quality.max_velocity_residual_mps.to_string(),
            Field::Cold => self.cold_interval_ms.to_string(),
            Field::Reacq => self.reacquisition_interval_ms.to_string(),
            Field::Batch => self.prns_per_scan.to_string(),
            Field::Spacing => self.spacing_chips.to_string(),
            Field::Cn0 => self.cn0_samples.to_string(),
            Field::Alpha => self.cn0_alpha.to_string(),
            Field::Lock => self.min_pll_lock.to_string(),
            Field::MinCn0 => self.min_cn0.to_string(),
            Field::Probation => self.probation_epochs.to_string(),
            Field::Pvt => self.pvt_output_rate_ms.to_string(),
            Field::Week => self
                .gps_week_rollover_reference
                .map(|w| w.to_string())
                .unwrap_or_default(),
            Field::Rate => (self.sample_rate_hz as f64 / 1000.0).to_string(),
            Field::If => self.intermediate_frequency_hz.to_string(),
            Field::Duration => self.duration_ms.to_string(),
            Field::Prn if self.components() && self.component_prns.is_some() => self.prn_list(),
            Field::Prn => self.prn.to_string(),
            Field::Integration => self.acquisition_window_ms.to_string(),
            Field::Threshold => self.acquisition_threshold.to_string(),
            Field::DopplerMax => self.doppler_max_hz.to_string(),
            Field::DopplerStep => self.doppler_step_hz.to_string(),
            Field::Dll => self.dll_bandwidth_hz.to_string(),
            Field::Pll => self.pll_bandwidth_hz.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Rate,
    If,
    Duration,
    Prn,
    Integration,
    Threshold,
    DopplerMax,
    DopplerStep,
    Dll,
    Pll,
    Cold,
    Reacq,
    Batch,
    Spacing,
    Cn0,
    Alpha,
    Lock,
    MinCn0,
    Probation,
    Pvt,
    TrackingPower,
    RangeCn0,
    FixSatellites,
    VelocityResidual,
    CodeGain,
    CarrierGain,
    TapRadius,
    Coherence,
    Confirmation,
    LossPeriods,
    Week,
}

impl Field {
    pub const COMPONENT: [Self; 22] = [
        Self::Rate,
        Self::If,
        Self::Duration,
        Self::Prn,
        Self::Integration,
        Self::Threshold,
        Self::DopplerMax,
        Self::DopplerStep,
        Self::Cold,
        Self::Reacq,
        Self::Batch,
        Self::CodeGain,
        Self::CarrierGain,
        Self::Spacing,
        Self::Cn0,
        Self::Alpha,
        Self::Lock,
        Self::MinCn0,
        Self::Confirmation,
        Self::LossPeriods,
        Self::TrackingPower,
        Self::Pvt,
    ];
    pub const QUALITY: [Self; 4] = [
        Self::TrackingPower,
        Self::RangeCn0,
        Self::FixSatellites,
        Self::VelocityResidual,
    ];
    pub const CNAV: [Self; 25] = [
        Self::Duration,
        Self::Rate,
        Self::If,
        Self::Prn,
        Self::Integration,
        Self::DopplerMax,
        Self::DopplerStep,
        Self::Threshold,
        Self::Cold,
        Self::Reacq,
        Self::Batch,
        Self::CodeGain,
        Self::CarrierGain,
        Self::TapRadius,
        Self::Alpha,
        Self::Cn0,
        Self::MinCn0,
        Self::Coherence,
        Self::Confirmation,
        Self::LossPeriods,
        Self::TrackingPower,
        Self::RangeCn0,
        Self::FixSatellites,
        Self::VelocityResidual,
        Self::Pvt,
    ];

    pub fn with_unit(self, settings: Settings) -> String {
        let mut value = settings.value(self);
        let unit = self.info().2;
        if !unit.is_empty() {
            value.push(' ');
            value.push_str(unit);
        }
        value
    }

    pub fn title(self, signal: Signal) -> &'static str {
        match (self, signal) {
            (Self::Coherence, Signal::L2c) => "CM coherence²",
            (Self::Coherence, Signal::L5) => "Q5 coherence",
            (Self::MinCn0, Signal::L2c | Signal::L5) => "Min track C/N₀",
            (Self::Cold, Signal::L2c | Signal::L5) => "Blind rescan",
            (Self::Threshold, Signal::L2c | Signal::L5 | Signal::B1i | Signal::L1c) => {
                "Min peak / mean"
            }
            (Self::Prn, Signal::Cm) => "PRN (1–32)",
            (Self::Prn, Signal::B1i) => "BDS PRN (0 = all)",
            _ => self.info().1,
        }
    }
    pub const GROUPS: [(&'static str, &'static [Field]); 4] = [
        ("Input", &[Self::Rate, Self::If, Self::Duration]),
        (
            "Acquisition",
            &[
                Self::Prn,
                Self::Integration,
                Self::Threshold,
                Self::DopplerMax,
                Self::DopplerStep,
                Self::Cold,
                Self::Reacq,
                Self::Batch,
            ],
        ),
        (
            "Tracking",
            &[
                Self::Dll,
                Self::Pll,
                Self::Spacing,
                Self::Cn0,
                Self::Alpha,
                Self::Lock,
                Self::MinCn0,
                Self::Probation,
            ],
        ),
        ("PVT", &[Self::Pvt]),
    ];

    pub fn section(signal: Signal, index: usize) -> &'static [Field] {
        use Field::*;
        match (signal, index) {
            (Signal::Cm, 0) => &[Rate, If],
            (Signal::Cm, 1) => &[Prn],
            (Signal::L1c | Signal::B1i, 2) => &[
                CodeGain,
                CarrierGain,
                Spacing,
                Cn0,
                Alpha,
                Lock,
                MinCn0,
                Confirmation,
                LossPeriods,
                TrackingPower,
            ],
            (Signal::L2c | Signal::L5, 2) => &[
                CodeGain,
                CarrierGain,
                TapRadius,
                Cn0,
                Alpha,
                Coherence,
                MinCn0,
                Confirmation,
                LossPeriods,
                TrackingPower,
            ],
            (Signal::L2c | Signal::L5, 3) => &[Pvt, RangeCn0, FixSatellites, VelocityResidual],
            (_, 0..=3) => Self::GROUPS[index].1,
            _ => &[],
        }
    }
    pub const ALL: [Field; 31] = [
        Self::Rate,
        Self::If,
        Self::Duration,
        Self::Prn,
        Self::Integration,
        Self::Threshold,
        Self::DopplerMax,
        Self::DopplerStep,
        Self::Dll,
        Self::Pll,
        Self::Cold,
        Self::Reacq,
        Self::Batch,
        Self::Spacing,
        Self::Cn0,
        Self::Alpha,
        Self::Lock,
        Self::MinCn0,
        Self::Probation,
        Self::Pvt,
        Self::TrackingPower,
        Self::RangeCn0,
        Self::FixSatellites,
        Self::VelocityResidual,
        Self::CodeGain,
        Self::CarrierGain,
        Self::TapRadius,
        Self::Coherence,
        Self::Confirmation,
        Self::LossPeriods,
        Self::Week,
    ];

    pub fn info(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Coherence => ("coherence", "Min coherence", ""),
            Self::Confirmation => ("confirmation", "Confirm periods", ""),
            Self::LossPeriods => ("loss-periods", "Loss periods", ""),
            Self::CodeGain => ("code-gain", "Code gain", ""),
            Self::CarrierGain => ("carrier-gain", "Carrier gain", ""),
            Self::TapRadius => ("tap-radius", "Tap radius", "samp"),
            Self::TrackingPower => ("tracking-power", "Min power ratio", "×"),
            Self::RangeCn0 => ("range-cn0", "Min range C/N₀", "dB-Hz"),
            Self::FixSatellites => ("fix-satellites", "Min satellites", ""),
            Self::VelocityResidual => ("velocity-residual", "Velocity residual", "m/s"),
            Self::Cold => ("cold-interval-ms", "Cold scan", "ms"),
            Self::Reacq => ("reacquisition-interval-ms", "Reacquisition", "ms"),
            Self::Batch => ("prns-per-scan", "PRNs per scan", ""),
            Self::Spacing => ("spacing-chips", "Early / late", "chip"),
            Self::Cn0 => ("cn0-samples", "C/N₀ samples", ""),
            Self::Alpha => ("cn0-alpha", "C/N₀ alpha", ""),
            Self::Lock => ("min-pll-lock", "Min PLL lock", ""),
            Self::MinCn0 => ("min-cn0", "Min C/N₀", "dB-Hz"),
            Self::Probation => ("probation-epochs", "Probation", "ms"),
            Self::Pvt => ("pvt-output-rate-ms", "PVT interval", "ms"),
            Self::Week => ("gps-week-reference", "GPS reference week", ""),
            Self::Rate => ("sample-rate", "Sample rate", "kSps"),
            Self::If => ("intermediate-frequency", "IF offset", "Hz"),
            Self::Duration => ("duration", "Analysis window", "ms"),
            Self::Prn => ("prn", "GPS PRN (0 = all)", ""),
            Self::Integration => ("integration", "Integration", "ms"),
            Self::Threshold => ("threshold", "Peak / mean", "×"),
            Self::DopplerMax => ("doppler-max", "Doppler range ±", "Hz"),
            Self::DopplerStep => ("doppler-step", "Doppler step", "Hz"),
            Self::Dll => ("dll-bandwidth", "DLL bandwidth", "Hz"),
            Self::Pll => ("pll-bandwidth", "PLL bandwidth", "Hz"),
        }
    }
}

mod components;
mod labsat;
mod week;
pub(crate) use labsat::RecordingInfo;
pub(crate) use week::{RecordingTime, WeekMode, date_week};
const SAMPLE_RATE_KSPS: std::ops::RangeInclusive<usize> = 1_023..=24_000;

#[derive(Default)]
pub(crate) struct PanelState {
    pub config_menu_open: bool,
    pub calendar: Option<chrono::NaiveDate>,
    pub history_closed: bool,
    pub search_open: bool,
    pub queue_closed: bool,
    pub landmarks_closed: bool,
    pub sections_closed: [bool; 6],
    pub inspector_closed: [Option<bool>; 6],
}

pub struct Draft {
    pub options: Settings,
    recording: Option<labsat::Metadata>,
    pub week_mode: WeekMode,
    pub recording_date: TextEdit,
    pub detected_time: Option<RecordingTime>,
    manual_format: bool,
    auto_input: Option<(String, String, IqFormat)>,
    pub format: IqFormat,
    pub inputs: [TextEdit; Field::ALL.len()],
    // Keep unfinished edits, including invalid text, local to each receiver.
    cnav_inputs: [[TextEdit; Field::CNAV.len()]; 2],
    pub cnav_switches: [Settings; 2],
    formats: [IqFormat; 6],
    component_inputs: [[TextEdit; Field::COMPONENT.len()]; 2],
    component_switches: [Settings; 2],
    cm_inputs: [TextEdit; 3],
}

impl Settings {
    fn recording_defaults() -> Self {
        Self {
            duration_ms: 120_000,
            profile_grid: ProfileGrid::Standard,
            prn: 0,
            doppler_step_hz: 250.0,
            enable_carrier_smoothing: true,
            enable_kalman: true,
            enable_integer_ms_ambiguity_resolution: true,
            enable_raim: false,
            parallel_acquisition: true,
            parallel_tracking: true,
            auto_discover_colocated_nav: false,
            ..Settings::default()
        }
    }
}

impl Default for Draft {
    fn default() -> Self {
        let settings = Settings::recording_defaults();
        let mut draft = Self::new(settings, IqFormat::Int16);
        draft.auto_input = Some((
            settings.value(Field::Rate),
            settings.value(Field::If),
            draft.format,
        ));
        draft
    }
}

impl Draft {
    /// A user can leave an invalid edit in an inactive signal before choosing a file.
    /// Compare the editor contents, not the parsed receiver settings or cursor positions.
    pub fn differs_from(&self, initial: &Self) -> bool {
        self.options != initial.options
            || self.format != initial.format
            || self.formats != initial.formats
            || self.week_mode != initial.week_mode
            || self.recording_date.text != initial.recording_date.text
            || self.manual_format != initial.manual_format
            || self.auto_input != initial.auto_input
            || self.component_switches != initial.component_switches
            || self.cnav_switches != initial.cnav_switches
            || !self.text_values().eq(initial.text_values())
    }

    fn text_values(&self) -> impl Iterator<Item = &str> {
        self.inputs
            .iter()
            .chain(self.component_inputs.iter().flatten())
            .chain(self.cnav_inputs.iter().flatten())
            .chain(&self.cm_inputs)
            .map(|editor| editor.text.as_str())
    }

    pub fn new(settings: Settings, format: IqFormat) -> Self {
        let defaults = Settings::default();
        // Edits are swapped through the L1 C/A controls. A copied run only
        // populates its own signal, including when we return to L1 C/A.
        let l1 = if settings.l1ca() {
            settings
        } else {
            Settings::recording_defaults()
        };
        let mut formats = [IqFormat::Int8; 6];
        formats[Signal::L1 as usize] = IqFormat::Int16;
        if format != IqFormat::Ls4Int8 {
            formats[settings.signal as usize] = format;
        }
        let component_switches = [Signal::L1c, Signal::B1i].map(|signal| {
            if signal == settings.signal {
                settings.resolved()
            } else {
                Settings::component_defaults(signal)
            }
        });
        let mut draft = Self {
            format,
            options: Settings {
                signal: settings.signal,
                sample_rate_hz: settings.sample_rate_hz,
                intermediate_frequency_hz: settings.intermediate_frequency_hz,
                l5_health_policy: settings.l5_health_policy,
                ..l1
            },
            recording: None,
            week_mode: l1.week_mode(),
            recording_date: TextEdit::new(match l1.recording_time {
                Some(RecordingTime::Date(date)) => date.to_string(),
                _ => String::new(),
            }),
            detected_time: l1
                .recording_time
                .filter(|_| l1.week_mode() == WeekMode::Auto),
            manual_format: false,
            auto_input: None,
            inputs: Field::ALL.map(|field| TextEdit::new(l1.value(field))),
            cm_inputs: if settings.cm() {
                [Field::Prn, Field::Rate, Field::If].map(|f| TextEdit::new(settings.value(f)))
            } else {
                ["28", "10230", "0"].map(TextEdit::new)
            },
            formats,
            cnav_switches: [Signal::L2c, Signal::L5].map(|signal| {
                if signal == settings.signal {
                    settings.resolved()
                } else {
                    Settings { signal, ..defaults }.resolved()
                }
            }),
            component_switches,
            component_inputs: component_switches
                .map(|cfg| Field::COMPONENT.map(|field| TextEdit::new(cfg.value(field)))),
            cnav_inputs: [Signal::L2c, Signal::L5].map(|signal| {
                let cfg = if settings.signal == signal {
                    settings
                } else {
                    Settings {
                        signal,
                        sample_rate_hz: signal.native_rate() as usize,
                        duration_ms: 0,
                        prn: 0,
                        ..defaults
                    }
                };
                Field::CNAV.map(|field| TextEdit::new(cfg.resolved().value(field)))
            }),
        };
        draft.swap_editors(settings.signal);
        draft
    }

    pub fn switches(&self) -> Settings {
        if self.options.components() {
            self.component_switches[usize::from(self.options.bds())]
        } else if self.options.cnav() {
            self.cnav_switches[usize::from(self.options.l5())]
        } else {
            self.options
        }
    }

    pub fn switches_mut(&mut self) -> &mut Settings {
        if self.options.components() {
            &mut self.component_switches[usize::from(self.options.bds())]
        } else if self.options.cnav() {
            &mut self.cnav_switches[usize::from(self.options.l5())]
        } else {
            &mut self.options
        }
    }

    fn swap_editors(&mut self, signal: Signal) {
        let inputs = match signal {
            Signal::L1c | Signal::B1i => {
                let index = usize::from(signal == Signal::B1i);
                for (field, other) in Field::COMPONENT
                    .into_iter()
                    .zip(&mut self.component_inputs[index])
                {
                    std::mem::swap(&mut self.inputs[field as usize], other);
                }
                return;
            }
            Signal::Cm => {
                for (field, other) in [Field::Prn, Field::Rate, Field::If]
                    .into_iter()
                    .zip(&mut self.cm_inputs)
                {
                    std::mem::swap(&mut self.inputs[field as usize], other);
                }
                return;
            }
            Signal::L2c => &mut self.cnav_inputs[0],
            Signal::L5 => &mut self.cnav_inputs[1],
            _ => return,
        };
        for (field, other) in Field::CNAV.into_iter().zip(inputs) {
            std::mem::swap(&mut self.inputs[field as usize], other);
        }
    }

    pub fn settings(&self) -> Result<Settings, String> {
        if let Some(error) = self.input_error() {
            return Err(error);
        }
        fn parse<T: std::str::FromStr>(draft: &Draft, field: Field) -> Result<T, String> {
            draft.inputs[field as usize]
                .text
                .trim()
                .parse()
                .map_err(|_| {
                    format!(
                        "Enter a valid {}.",
                        field.title(draft.options.signal).to_lowercase()
                    )
                })
        }
        let rate: usize = parse(self, Field::Rate)?;
        let offset: f64 = parse(self, Field::If)?;
        if self.options.components() {
            let mut settings = Settings {
                sample_rate_hz: rate.saturating_mul(1000),
                intermediate_frequency_hz: offset,
                duration_ms: parse(self, Field::Duration)?,
                acquisition_window_ms: parse(self, Field::Integration)?,
                doppler_max_hz: parse(self, Field::DopplerMax)?,
                doppler_step_hz: parse(self, Field::DopplerStep)?,
                acquisition_threshold: parse(self, Field::Threshold)?,
                cold_interval_ms: parse(self, Field::Cold)?,
                reacquisition_interval_ms: parse(self, Field::Reacq)?,
                prns_per_scan: parse(self, Field::Batch)?,
                spacing_chips: parse(self, Field::Spacing)?,
                cn0_samples: parse(self, Field::Cn0)?,
                cn0_alpha: parse(self, Field::Alpha)?,
                min_pll_lock: parse(self, Field::Lock)?,
                min_cn0: parse(self, Field::MinCn0)?,
                component_tuning: Some(ComponentTuning {
                    code_gain: parse(self, Field::CodeGain)?,
                    carrier_gain: parse(self, Field::CarrierGain)?,
                    min_power: parse(self, Field::TrackingPower)?,
                    confirmation: parse(self, Field::Confirmation)?,
                    loss_periods: parse(self, Field::LossPeriods)?,
                }),
                pvt_output_rate_ms: parse(self, Field::Pvt)?,
                ..self.switches()
            };
            settings.set_prns(&self.inputs[Field::Prn as usize].text)?;
            settings.component_config(self.format)?;
            return Ok(settings);
        }
        if self.options.cnav() {
            let flags = self.cnav_switches[usize::from(self.options.l5())];
            let mut settings = Settings {
                signal: self.options.signal,
                l5_health_policy: self.options.l5_health_policy,
                has_cnav_search: true,
                cnav_admission: Some(CnavAdmission {
                    min_coherence: parse(self, Field::Coherence)?,
                    confirmation: parse(self, Field::Confirmation)?,
                    loss_periods: parse(self, Field::LossPeriods)?,
                }),
                prns_per_scan: parse(self, Field::Batch)?,
                cn0_samples: parse(self, Field::Cn0)?,
                min_cn0: parse(self, Field::MinCn0)?,
                parallel_acquisition: flags.parallel_acquisition,
                parallel_tracking: flags.parallel_tracking,
                carrier_aiding: flags.carrier_aiding,
                enable_raim: flags.enable_raim,
                enable_carrier_smoothing: flags.enable_carrier_smoothing,
                enable_kalman: flags.enable_kalman,
                profile_grid: flags.profile_grid,
                average_doppler_over_pvt_epoch: flags.average_doppler_over_pvt_epoch,
                cnav_tuning: Some(CnavTuning {
                    dll_gain: parse(self, Field::CodeGain)?,
                    carrier_gain: parse(self, Field::CarrierGain)?,
                    tap_radius_samples: parse(self, Field::TapRadius)?,
                }),
                cn0_alpha: parse(self, Field::Alpha)?,
                acquisition_window_ms: parse(self, Field::Integration)?,
                reacquisition_interval_ms: parse(self, Field::Reacq)?,
                cnav_quality: CnavQuality {
                    min_tracking_power: parse(self, Field::TrackingPower)?,
                    min_range_cn0_dbhz: parse(self, Field::RangeCn0)?,
                    min_fix_satellites: parse(self, Field::FixSatellites)?,
                    max_velocity_residual_mps: parse(self, Field::VelocityResidual)?,
                },
                doppler_max_hz: parse(self, Field::DopplerMax)?,
                doppler_step_hz: parse(self, Field::DopplerStep)?,
                acquisition_threshold: parse(self, Field::Threshold)?,
                cold_interval_ms: parse(self, Field::Cold)?,
                pvt_output_rate_ms: parse(self, Field::Pvt)?,
                prn: parse(self, Field::Prn)?,
                duration_ms: parse(self, Field::Duration)?,
                sample_rate_hz: rate.saturating_mul(1000),
                intermediate_frequency_hz: offset,
                auto_discover_colocated_nav: false,
                use_rinex_nav_environment: false,
                ..Settings::default()
            };
            settings.check_cnav(self.format)?;
            // Preserve the older preset versions when older builds can replay all values.
            let cfg = settings.cnav_config()?;
            let legacy = Settings {
                cnav_admission: None,
                pvt_output_rate_ms: 200,
                ..settings
            };
            if settings.native_input(self.format)
                && legacy.cnav_config().is_ok_and(|old| old == cfg)
            {
                settings.cnav_admission = None;
            }
            if settings.cnav_admission.is_none()
                && cfg
                    == (CnavConfig {
                        search: cfg.search,
                        quality: cfg.quality,
                        ..settings.cnav_defaults()
                    })
            {
                settings.cnav_tuning = None;
            }
            return Ok(settings);
        }
        if self.options.cm() {
            let settings = Settings {
                signal: Signal::Cm,
                prn: parse(self, Field::Prn)?,
                sample_rate_hz: rate.saturating_mul(1000),
                intermediate_frequency_hz: offset,
                duration_ms: 0, // CM consumes the entire file.
                ..Settings::default()
            };
            settings.check_cm(self.format)?;
            return Ok(settings);
        }
        let duration = parse(self, Field::Duration)?;
        let prn = parse(self, Field::Prn)?;
        let integration = parse(self, Field::Integration)?;
        let threshold = parse(self, Field::Threshold)?;
        let max = parse(self, Field::DopplerMax)?;
        let step: f64 = parse(self, Field::DopplerStep)?;
        let dll = parse(self, Field::Dll)?;
        let pll = parse(self, Field::Pll)?;
        if !SAMPLE_RATE_KSPS.contains(&rate) {
            return Err("Sample rate must be 1023–24000 kSps.".into());
        }
        if !offset.is_finite() || offset.abs() > rate as f64 * 500.0 {
            return Err("Intermediate frequency is outside Nyquist.".into());
        }
        if duration == 0 {
            return Err("Analysis window must be at least 1 ms.".into());
        }
        if rate.checked_mul(duration).is_none() {
            return Err("Analysis window exceeds the supported sample count.".into());
        }
        if !(0..=32).contains(&prn) {
            return Err("GPS PRN must be 0–32 (0 searches all satellites).".into());
        }
        if !(1..=40).contains(&integration) {
            return Err("Integration window must be 1–40 ms.".into());
        }
        if !(1.0..=100.0).contains(&threshold) {
            return Err("Peak / mean threshold must be 1–100.".into());
        }
        if !(1.0..=100_000.0).contains(&max) {
            return Err("Doppler range must be 1–100000 Hz.".into());
        }
        if !(1.0..=max).contains(&step) || max / step > 100.0 {
            return Err("Doppler step must be positive and allow at most 201 search bins.".into());
        }
        if !(0.05..=100.0).contains(&dll) || !(0.05..=100.0).contains(&pll) {
            return Err("Loop bandwidths must be 0.05–100 Hz.".into());
        }
        let cold_interval_ms: u64 = parse(self, Field::Cold)?;
        if !(1..=600000).contains(&cold_interval_ms) {
            return Err("Cold scan must be 1–600000.".into());
        }
        let reacquisition_interval_ms: u64 = parse(self, Field::Reacq)?;
        if !(1..=600000).contains(&reacquisition_interval_ms) {
            return Err("Reacquisition must be 1–600000.".into());
        }
        let prns_per_scan: usize = parse(self, Field::Batch)?;
        if !(1..=32).contains(&prns_per_scan) {
            return Err("PRNs per scan must be 1–32.".into());
        }
        let spacing_chips: f64 = parse(self, Field::Spacing)?;
        if !(0.05..=1.0).contains(&spacing_chips) {
            return Err("Early / late must be 0.05–1.0.".into());
        }
        let cn0_samples: usize = parse(self, Field::Cn0)?;
        if !(2..=1000).contains(&cn0_samples) {
            return Err("C/N₀ samples must be 2–1000.".into());
        }
        let cn0_alpha: f64 = parse(self, Field::Alpha)?;
        if !(0.0..=1.0).contains(&cn0_alpha) {
            return Err("C/N₀ alpha must be 0.0–1.0.".into());
        }
        let min_pll_lock: f64 = parse(self, Field::Lock)?;
        if !(0.0..=1.0).contains(&min_pll_lock) {
            return Err("Min PLL lock must be 0.0–1.0.".into());
        }
        let min_cn0: f64 = parse(self, Field::MinCn0)?;
        if !(0.0..=80.0).contains(&min_cn0) {
            return Err("Min C/N₀ must be 0.0–80.0.".into());
        }
        let probation_epochs: usize = parse(self, Field::Probation)?;
        if !(1..=1000).contains(&probation_epochs) {
            return Err("Probation must be 1–1000.".into());
        }
        let pvt_output_rate_ms: u64 = parse(self, Field::Pvt)?;
        if !(1..=60000).contains(&pvt_output_rate_ms) {
            return Err("PVT interval must be 1–60000.".into());
        }
        let (recording_time, gps_week_rollover_reference) = match self.week_mode {
            WeekMode::Auto => (self.detected_time, None),
            WeekMode::Date => (
                Some(RecordingTime::Date(self.date().ok_or(
                    "Enter a valid recording date from 1980-01-06 (YYYY-MM-DD).",
                )?)),
                None,
            ),
            WeekMode::Manual => (None, Some(parse(self, Field::Week)?)),
        };
        Ok(Settings {
            gps_week_rollover_reference,
            recording_time,
            component_prns: None,
            component_tuning: None,
            has_cnav_search: false,
            cnav_quality: CnavQuality::default(),
            cnav_tuning: None,
            cnav_admission: None,
            cold_interval_ms,
            reacquisition_interval_ms,
            prns_per_scan,
            spacing_chips,
            cn0_samples,
            cn0_alpha,
            min_pll_lock,
            min_cn0,
            probation_epochs,
            pvt_output_rate_ms,
            sample_rate_hz: rate * 1000,
            intermediate_frequency_hz: offset,
            duration_ms: duration,
            prn,
            acquisition_window_ms: integration,
            acquisition_threshold: threshold,
            doppler_max_hz: max,
            doppler_step_hz: step,
            dll_bandwidth_hz: dll,
            pll_bandwidth_hz: pll,
            ..self.options
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_numeric_edits_name_the_field_in_chinese_for_every_signal() {
        use crate::{i18n::translated, preferences::Language::Chinese};
        for signal in [
            Signal::L1,
            Signal::L1c,
            Signal::B1i,
            Signal::L2c,
            Signal::L5,
        ] {
            let mut draft = Draft::default();
            draft.select_signal(signal);
            for field in (0..4).flat_map(|index| Field::section(signal, index)) {
                let i = *field as usize;
                let saved = std::mem::replace(&mut draft.inputs[i], TextEdit::new("-"));
                let error = draft.settings().unwrap_err();
                let message = translated(Chinese, &error);
                assert_ne!(message, error);
                assert!(
                    !message.contains(&field.title(signal).to_lowercase()),
                    "{message}"
                );
                draft.inputs[i] = saved;
            }
        }
    }

    #[test]
    fn switching_a_copied_run_restores_each_signals_own_editors_and_switches() {
        for signal in [
            Signal::Cm,
            Signal::L2c,
            Signal::L5,
            Signal::B1i,
            Signal::L1c,
        ] {
            let mut original = Draft::default();
            original.select_signal(signal);
            original.inputs[Field::Prn as usize] = TextEdit::new("8");
            if signal != Signal::Cm {
                original.switches_mut().parallel_tracking = false;
                original.switches_mut().profile_grid = ProfileGrid::Wide;
                original.inputs[Field::Pvt as usize] = TextEdit::new("140");
            }
            let saved = original.settings().unwrap();
            let mut copy = Draft::new(saved, original.format);
            for target in [
                Signal::L1,
                Signal::L1c,
                Signal::L2c,
                Signal::Cm,
                Signal::B1i,
                Signal::L5,
            ] {
                copy.select_signal(target);
                if target == signal {
                    assert_eq!(copy.settings().unwrap(), saved);
                } else {
                    let mut fresh = Draft::default();
                    fresh.select_signal(target);
                    assert_eq!(copy.format, fresh.format);
                    assert_eq!(copy.settings().unwrap(), fresh.settings().unwrap());
                }
            }
        }
    }

    #[test]
    fn component_drafts_validate_each_visible_field_and_keep_unfinished_edits_local() {
        let mut d = Draft::default();
        let l1 = d.settings().unwrap();
        for signal in [Signal::B1i, Signal::L1c] {
            d.select_signal(signal);
            let defaults = Settings::component_defaults(signal);
            assert_eq!(d.settings().unwrap(), defaults);
            let fields = (0..4)
                .flat_map(|i| Field::section(signal, i).iter().copied())
                .collect::<Vec<_>>();
            assert_eq!(fields, Field::COMPONENT);
            for field in fields {
                d.inputs[field as usize] = TextEdit::new("NaN");
                assert!(d.settings().is_err(), "{}", field.info().0);
                d.inputs[field as usize] = TextEdit::new(defaults.value(field));
            }
            for (field, bad) in [
                (Field::DopplerStep, "12"),
                (Field::DopplerMax, "501"),
                (Field::Integration, "11"),
                (Field::Cold, "2"),
                (Field::Reacq, "2"),
                (Field::Cn0, "0"),
                (Field::Alpha, "0"),
                (Field::Batch, if defaults.bds() { "64" } else { "33" }),
                (Field::Lock, "1.1"),
                (Field::MinCn0, "81"),
                (Field::Pvt, if defaults.bds() { "19" } else { "21" }),
                (Field::Spacing, "0.6"),
                (Field::CodeGain, "0"),
                (Field::CarrierGain, "1.1"),
                (Field::Confirmation, "3"),
                (Field::LossPeriods, "4"),
                (Field::TrackingPower, "5"),
            ] {
                d.inputs[field as usize] = TextEdit::new(bad);
                assert!(d.settings().is_err(), "{}", field.info().0);
                d.inputs[field as usize] = TextEdit::new(defaults.value(field));
            }
            d.set_format(IqFormat::RealInt16);
            assert!(d.settings().is_err());
            for (field, value) in [
                (Field::Rate, "12276"),
                (Field::If, "-3069000"),
                (Field::Duration, "421"),
                (Field::Prn, "1,3"),
                (Field::DopplerMax, "1000"),
                (Field::Threshold, "20"),
                (
                    Field::DopplerStep,
                    if defaults.bds() { "125" } else { "25" },
                ),
                (Field::Integration, if defaults.bds() { "4" } else { "30" }),
                (Field::Cold, "500"),
                (Field::Reacq, "100"),
                (Field::Batch, "1"),
                (Field::Cn0, "31"),
                (Field::Alpha, "0.33"),
                (Field::Lock, "0.8"),
                (Field::MinCn0, "10"),
                (Field::Pvt, "140"),
                (Field::Spacing, "0.15"),
                (Field::CodeGain, "0.2"),
                (Field::CarrierGain, "0.4"),
                (Field::Confirmation, "6"),
                (Field::LossPeriods, "2"),
                (Field::TrackingPower, "9"),
            ] {
                d.inputs[field as usize] = TextEdit::new(value);
            }
            let flags = d.switches_mut();
            flags.parallel_acquisition = false;
            flags.carrier_aiding = false;
            flags.enable_carrier_smoothing = false;
            flags.enable_kalman = true;
            flags.enable_raim = false;
            flags.average_doppler_over_pvt_epoch = false;
            flags.profile_grid = ProfileGrid::WideFine;
            let settings = d.settings().unwrap();
            let front = settings.component_config(d.format).unwrap();
            assert_eq!(settings.prns(), [1, 3]);
            assert_eq!(
                (
                    front.duration_ms,
                    front.output_ms,
                    front.cold_ms,
                    front.retry_ms,
                    front.prns_per_scan
                ),
                (421, 140, Some(500), 100, 1)
            );
            assert_eq!(front.parallel_acquisition, Some(false));
            assert!(
                settings.parallel_tracking
                    && front.kalman
                    && !front.raim
                    && !front.hatch
                    && !front.average_doppler
            );
            assert_eq!(front.profile, ProfileGrid::WideFine.cnav());
            let t = front.tracking;
            assert!(!t.carrier_aiding);
            assert_eq!(
                (
                    t.cn0_samples,
                    t.cn0_alpha,
                    t.min_cn0,
                    t.min_lock,
                    t.min_power
                ),
                (31, 0.33, 10., 0.8, 9.)
            );
            assert_eq!(
                (
                    t.code_gain,
                    t.carrier_gain,
                    t.spacing_chips,
                    t.confirmation,
                    t.loss_periods
                ),
                (0.2, 0.4, 0.15, 6, 2)
            );
            let mut copy = Draft::new(settings, d.format);
            assert_eq!(copy.settings().unwrap(), settings);
            copy.select_signal(Signal::L1);
            assert_eq!(copy.settings().unwrap(), l1);
            d.inputs[Field::Alpha as usize] = TextEdit::new("-");
            d.select_signal(Signal::L1);
            assert_eq!(d.settings().unwrap(), l1);
            d.select_signal(signal);
            assert_eq!(d.format, IqFormat::RealInt16);
            assert_eq!(d.inputs[Field::Alpha as usize].text, "-");
            d.inputs[Field::Alpha as usize] = TextEdit::new("0.33");
            assert_eq!(d.settings().unwrap(), settings);
        }
    }

    #[test]
    fn cnav_edits_are_local_to_each_receiver_and_validated_before_launch() {
        let mut draft = Draft::default();
        let l1 = draft.settings().unwrap();
        for (signal, profile) in [(Signal::L2c, L2C_SEARCH), (Signal::L5, L5_SEARCH)] {
            draft.select_signal(signal);
            let original = draft.settings().unwrap();
            assert_eq!(original.cnav_config().unwrap().search, profile.defaults);
            assert_eq!(original.cnav_quality, CnavQuality::default());
            for (field, invalid) in [
                (Field::Prn, "33"),
                (Field::Duration, "4294967296"),
                (Field::DopplerStep, "25.5"),
                (Field::DopplerStep, "0"),
                (Field::DopplerStep, "100"),
                (Field::Integration, "21"),
                (Field::Integration, "0"),
                (Field::Reacq, "1601"),
                (Field::Reacq, "61000"),
                (Field::CodeGain, "NaN"),
                (Field::CodeGain, "0.36"),
                (Field::CarrierGain, "0.0999"),
                (Field::TapRadius, if original.l5() { "3" } else { "5" }),
                (Field::TapRadius, "0"),
                (Field::Alpha, "0"),
                (Field::Alpha, "1.01"),
                (Field::DopplerMax, "5000.1"),
                (Field::DopplerMax, "4999"),
                (Field::Threshold, "NaN"),
                (Field::Threshold, "1"),
                (Field::Cold, "-1"),
                (Field::Cold, "4001"),
                (Field::Cold, "4294971296"),
                (Field::TrackingPower, "NaN"),
                (Field::TrackingPower, "5.99"),
                (Field::TrackingPower, "100.1"),
                (Field::RangeCn0, "24.9"),
                (Field::RangeCn0, "60.1"),
                (Field::FixSatellites, "3"),
                (Field::FixSatellites, "5.5"),
                (Field::FixSatellites, "33"),
                (Field::VelocityResidual, "inf"),
                (Field::VelocityResidual, "0.009"),
                (Field::VelocityResidual, "10.001"),
            ] {
                draft.inputs[field as usize] = TextEdit::new(invalid);
                assert!(draft.settings().is_err());
                draft.inputs[field as usize] = TextEdit::new(original.value(field));
            }
            draft.inputs[Field::Threshold as usize] = TextEdit::new("invalid");
            draft.inputs[Field::RangeCn0 as usize] = TextEdit::new("pending");
            draft.select_signal(Signal::Cm);
            assert!(draft.settings().unwrap().cm());
            draft.select_signal(signal);
            assert!(draft.settings().is_err());
            draft.inputs[Field::Threshold as usize] =
                TextEdit::new(if signal == Signal::L2c { "25" } else { "4.25" });
            assert_eq!(draft.inputs[Field::RangeCn0 as usize].text, "pending");
            let values = if signal == Signal::L2c {
                ["100", "60", "32", "0.01"]
            } else {
                ["12.5", "38.5", "6", "0.25"]
            };
            for (f, v) in Field::QUALITY.into_iter().zip(values) {
                draft.inputs[f as usize] = TextEdit::new(v);
            }
        }
        draft.select_signal(Signal::L1);
        assert_eq!(draft.settings().unwrap(), l1);
        for (signal, ratio) in [(Signal::L2c, 25.), (Signal::L5, 4.25)] {
            draft.select_signal(signal);
            let cfg = draft.settings().unwrap();
            assert_eq!(cfg.cnav_config().unwrap().search.min_peak_ratio, ratio);
            let quality = cfg.cnav_quality;
            assert_eq!(
                quality.min_tracking_power,
                if cfg.l5() { 12.5 } else { 100. }
            );
            assert_eq!(
                quality.min_range_cn0_dbhz,
                if cfg.l5() { 38.5 } else { 60. }
            );
            assert_eq!(quality.min_fix_satellites, if cfg.l5() { 6 } else { 32 });
            assert_eq!(
                quality.max_velocity_residual_mps,
                if cfg.l5() { 0.25 } else { 0.01 }
            );
            let mut copy = Draft::new(cfg, IqFormat::Int8);
            assert_eq!(copy.settings().unwrap(), cfg);
            copy.select_signal(Signal::L1);
            assert_eq!(copy.settings().unwrap(), l1);
        }
    }

    #[test]
    fn cnav_alpha_error_matches_the_editor_and_retains_the_receiver_limit() {
        for signal in [Signal::L2c, Signal::L5] {
            let mut draft = Draft::default();
            draft.select_signal(signal);
            draft.inputs[Field::Alpha as usize] = TextEdit::new("0");
            let error = draft.settings().unwrap_err();
            assert_eq!(error, "CNAV C/N₀ alpha must be 0.01–1.");
            assert_eq!(
                crate::i18n::translated(crate::preferences::Language::Chinese, &error),
                "CNAV 载噪比平滑系数应为 0.01–1。"
            );
            draft.inputs[Field::Alpha as usize] = TextEdit::new("0.01");
            let config = draft.settings().unwrap().cnav_config().unwrap();
            assert_eq!(config.loops.cn0_alpha, 0.01);
        }
    }

    #[test]
    fn cnav_tuning_and_single_prn_are_isolated_from_l1_and_cm() {
        let mut d = Draft::default();
        d.inputs[Field::Prn as usize] = TextEdit::new("11");
        let l1 = d.settings().unwrap();
        for (signal, mut expected, step, period, retry) in [
            (Signal::L2c, CnavConfig::l2c(), 10, 60, 640),
            (Signal::L5, CnavConfig::l5(), 125, 18, 3000),
        ] {
            d.select_signal(signal);
            assert_eq!(d.settings().unwrap().cnav_config().unwrap(), expected);
            expected.prn = 28;
            expected.duration_ms = 419;
            expected.doppler_step_hz = step;
            expected.search.doppler_max_hz = step * 7;
            expected.integration_ms = period;
            expected.retry_ms = retry;
            expected.loops = CnavLoops {
                dll_gain: 0.13,
                carrier_gain: 0.62,
                tap_radius_samples: 2,
                cn0_alpha: 0.4,
            };
            for (field, value) in [
                (Field::Prn, 28),
                (Field::Duration, 419),
                (Field::DopplerStep, step),
                (Field::DopplerMax, step * 7),
                (Field::Reacq, retry),
                (Field::Integration, period),
                (Field::TapRadius, 2),
            ] {
                d.inputs[field as usize] = TextEdit::new(value.to_string());
            }
            for (field, value) in [
                (Field::CodeGain, "0.13"),
                (Field::CarrierGain, "0.62"),
                (Field::Alpha, "0.4"),
            ] {
                d.inputs[field as usize] = TextEdit::new(value);
            }
            let cfg = d.settings().unwrap();
            assert_eq!(cfg.cnav_config().unwrap(), expected);
            assert_eq!(cfg.file_samples(u64::MAX), 419 * cfg.samples_per_ms());
            assert_eq!(cfg.file_samples(32767), 32767);
            d.select_signal(Signal::Cm);
            d.inputs[Field::Prn as usize] = TextEdit::new("13");
            assert_eq!(d.settings().unwrap().prn, 13);
            d.select_signal(signal);
            assert_eq!(d.settings().unwrap(), cfg);
        }
        d.select_signal(Signal::L1);
        assert_eq!(d.settings().unwrap(), l1);
    }

    #[test]
    fn legacy_and_per_band_cnav_switches_do_not_leak_across_drafts() {
        let mut d = Draft::default();
        d.select_signal(Signal::L2c);
        let mut old = d.settings().unwrap();
        old.parallel_tracking = false;
        old.enable_carrier_smoothing = true;
        old.enable_kalman = true;
        old.carrier_aiding = false;
        old.enable_raim = false;
        old.average_doppler_over_pvt_epoch = true;
        old.profile_grid = ProfileGrid::Fine;
        old.prns_per_scan = 0;
        old.cn0_samples = 0;
        assert_eq!(old.cnav_config().unwrap(), CnavConfig::l2c());
        assert!(old.check_cnav(IqFormat::Int16).is_err());
        d.set_format(IqFormat::RealInt16);
        d.inputs[Field::Rate as usize] = TextEdit::new("8000");
        d.inputs[Field::If as usize] = TextEdit::new("-2000000");
        d.cnav_switches[0].profile_grid = ProfileGrid::WideFine;
        d.cnav_switches[0].enable_kalman = true;
        let l2 = d.settings().unwrap();
        assert!(l2.cnav_admission.is_some());
        for other in [Signal::L5, Signal::L1c, Signal::Cm, Signal::L1] {
            d.select_signal(other);
            if other == Signal::L5 {
                assert_eq!(d.format, IqFormat::Int8);
                assert_eq!(
                    d.settings().unwrap().cnav_config().unwrap(),
                    CnavConfig::l5()
                );
            }
            d.select_signal(Signal::L2c);
            assert_eq!(d.format, IqFormat::RealInt16);
            assert_eq!(d.settings().unwrap(), l2);
        }
    }

    #[test]
    fn legacy_cnav_settings_use_historical_searches_without_rewriting_l1_fields() {
        for (signal, profile) in [(Signal::L2c, L2C_SEARCH), (Signal::L5, L5_SEARCH)] {
            let mut draft = Draft::default();
            draft.select_signal(signal);
            let current = draft.settings().unwrap();
            let old = Settings {
                signal,
                sample_rate_hz: current.sample_rate_hz,
                duration_ms: 0,
                prn: 0,
                auto_discover_colocated_nav: false,
                ..Settings::default()
            };
            let json = serde_json::to_string(&old).unwrap();
            assert!(!json.contains("has_cnav_search"));
            assert!(!json.contains("cnav_quality"));
            let mut legacy = serde_json::to_value(current).unwrap();
            assert!(legacy.get("cnav_quality").is_none());
            legacy["min_cn0"] = 55.into();
            legacy["cn0_alpha"] = 0.8.into();
            legacy["acquisition_window_ms"] = 1.into();
            legacy["reacquisition_interval_ms"] = 1.into();
            let restored_legacy: Settings = serde_json::from_value(legacy).unwrap();
            assert_eq!(restored_legacy.cnav_quality, CnavQuality::default());
            assert_eq!(
                Draft::new(restored_legacy, IqFormat::Int8)
                    .settings()
                    .unwrap(),
                current
            );
            let restored: Settings = serde_json::from_str(&json).unwrap();
            assert_eq!(restored.cnav_config().unwrap().search, profile.defaults);
            assert_eq!(restored.resolved(), current);
            assert_eq!(
                Draft::new(restored, IqFormat::Int8).settings().unwrap(),
                current
            );
            assert_eq!(serde_json::to_string(&restored).unwrap(), json);
            for bad in [
                Settings {
                    doppler_step_hz: 100.,
                    ..current
                },
                Settings {
                    pvt_output_rate_ms: 1000,
                    ..current
                },
            ] {
                assert!(bad.check_cnav(IqFormat::Int8).is_err());
            }
        }
    }

    #[test]
    fn legacy_snapshot_and_recording_presets_are_distinct() {
        let old: Settings = serde_json::from_str(r#"{"sample_rate_hz":4000000,"intermediate_frequency_hz":0.0,"duration_ms":40,"prn":1,"acquisition_window_ms":10,"acquisition_threshold":3.0,"doppler_max_hz":10000.0,"doppler_step_hz":500.0,"dll_bandwidth_hz":4.0,"pll_bandwidth_hz":50.0}"#).unwrap();
        assert_eq!(old, Settings::default());
        let draft = Draft::default();
        assert!(draft.format == IqFormat::Int16);
        let settings = draft.settings().unwrap();
        let rx = settings.receiver();
        assert_eq!(rx.fixed_prns, None);
        assert!(rx.parallel_tracking && rx.parallel_acquisition);
        assert!(rx.continuous_pvt.hatch.is_some() && rx.continuous_pvt.kalman.is_some());
        assert!(rx.continuous_pvt.integer_ms_ambiguity.is_some());
        assert_eq!(rx.continuous_pvt.wls.raim_max_exclusions, 0);
        assert!(!rx.rinex_nav.auto_discover_colocated && !rx.rinex_nav.use_environment);
        assert_eq!(
            Draft::new(settings, draft.format).settings().unwrap(),
            settings
        );
    }

    #[test]
    fn invalid_fields_are_rejected_before_launch() {
        for &field in Field::GROUPS.iter().flat_map(|(_, fields)| *fields) {
            let mut draft = Draft::default();
            draft.inputs[field as usize] = TextEdit::new("NaN");
            assert!(draft.settings().is_err(), "{}", field.info().0);
        }
        for (field, value) in [
            (Field::Duration, "0"),
            (Field::Duration, "-1"),
            (Field::Duration, "18446744073709551615"),
            (Field::Pvt, "0"),
            (Field::Batch, "33"),
            (Field::Prn, "255"),
            (Field::DopplerStep, "0"),
            (Field::Rate, "18446744073709551615"),
        ] {
            let mut draft = Draft::default();
            draft.inputs[field as usize] = TextEdit::new(value);
            assert!(draft.settings().is_err());
        }
    }

    #[test]
    fn file_windows_are_limited_by_available_samples() {
        let mut draft = Draft::default();
        for ms in [1, 180_000, 180_001, 1_800_000, 7_200_000] {
            draft.inputs[Field::Duration as usize] = TextEdit::new(ms.to_string());
            let cfg = draft.settings().unwrap();
            let count = ms * cfg.samples_per_ms();
            assert_eq!(cfg.file_samples((count - 1) as u64), count - 1);
            assert_eq!(cfg.file_samples((count + 1) as u64), count);
            assert_eq!(Draft::new(cfg, draft.format).settings().unwrap(), cfg);
        }
    }

    #[test]
    fn configured_values_reach_the_receiver() {
        let mut draft = Draft::default();
        draft.inputs[Field::Rate as usize] = TextEdit::new("10230");
        draft.inputs[Field::If as usize] = TextEdit::new("-125000");
        draft.inputs[Field::Integration as usize] = TextEdit::new("4");
        draft.inputs[Field::Prn as usize] = TextEdit::new("7");
        let settings = draft.settings().unwrap();
        let receiver = settings.receiver();
        assert_eq!(receiver.samples_per_ms(), 10230);
        assert_eq!(receiver.intermediate_frequency_hz, -125_000.0);
        assert_eq!(receiver.acquisition.noncoherent_integrations, 4);
        assert_eq!(receiver.fixed_prns, Some(vec![7]));
        draft.inputs[Field::If as usize] = TextEdit::new("NaN");
        assert!(draft.settings().is_err());
    }
}

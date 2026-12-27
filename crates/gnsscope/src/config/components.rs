use super::{ComponentTuning, IqFormat, Settings, Signal};
use gnss_core::{
    receiver::component::{Config, Loops},
    signal::{SignalId, SignalKey},
};

impl Settings {
    pub fn component_export_title(self, l: crate::preferences::Language) -> &'static str {
        if self.bds() {
            l.choose("Export BeiDou B1I epochs", "导出北斗 B1I 历元")
        } else {
            l.choose("Export GPS L1C epochs", "导出 GPS L1C 历元")
        }
    }
    pub fn components(self) -> bool {
        matches!(self.signal, Signal::L1c | Signal::B1i)
    }
    pub fn bds(self) -> bool {
        self.signal == Signal::B1i
    }
    pub fn time_scale(self) -> &'static str {
        if self.bds() { "BDT" } else { "GPS" }
    }
    pub fn satellite(self, prn: u8) -> String {
        format!("{}{prn:02}", if self.bds() { 'C' } else { 'G' })
    }
    pub fn component_defaults(signal: Signal) -> Self {
        let bds = signal == Signal::B1i;
        let loops = Loops::new(bds);
        Self {
            signal,
            sample_rate_hz: if bds { 6_250_000 } else { 10_230_000 },
            duration_ms: 0,
            prn: 0,
            acquisition_threshold: 16.,
            doppler_max_hz: if bds { 6000. } else { 5000. },
            doppler_step_hz: if bds { 500. } else { 50. },
            acquisition_window_ms: if bds { 2 } else { 20 },
            cold_interval_ms: 200,
            reacquisition_interval_ms: 200,
            prns_per_scan: if bds { 63 } else { 32 },
            spacing_chips: loops.spacing_chips,
            cn0_samples: loops.cn0_samples as usize,
            cn0_alpha: loops.cn0_alpha,
            min_pll_lock: loops.min_lock,
            min_cn0: loops.min_cn0,
            component_tuning: Some(ComponentTuning {
                code_gain: loops.code_gain,
                carrier_gain: loops.carrier_gain,
                min_power: loops.min_power,
                confirmation: loops.confirmation,
                loss_periods: loops.loss_periods,
            }),
            pvt_output_rate_ms: 200,
            parallel_acquisition: true,
            parallel_tracking: true,
            auto_discover_colocated_nav: false,
            enable_carrier_smoothing: true,
            ..Self::default()
        }
    }
    pub(super) fn resolved_components(self) -> Self {
        if self.component_tuning.is_some() {
            return self;
        }
        // In version 12 the single retry interval applied to every miss.
        Self {
            sample_rate_hz: self.sample_rate_hz,
            intermediate_frequency_hz: self.intermediate_frequency_hz,
            duration_ms: self.duration_ms,
            prn: self.prn,
            component_prns: self.component_prns,
            acquisition_threshold: self.acquisition_threshold,
            doppler_max_hz: self.doppler_max_hz,
            cold_interval_ms: self.reacquisition_interval_ms,
            reacquisition_interval_ms: self.reacquisition_interval_ms,
            parallel_acquisition: self.parallel_acquisition,
            parallel_tracking: self.parallel_tracking,
            ..Self::component_defaults(self.signal)
        }
    }
    fn max_prn(self) -> u8 {
        if self.bds() { 63 } else { 32 }
    }
    pub fn prns(self) -> Vec<u8> {
        (1..=self.max_prn())
            .filter(|p| {
                self.component_prns
                    .map_or(self.prn == 0 || self.prn == *p, |bits| {
                        bits & (1u64 << (p - 1)) != 0
                    })
            })
            .collect()
    }
    pub fn prn_list(self) -> String {
        self.prns()
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(",")
    }
    pub(super) fn set_prns(&mut self, value: &str) -> Result<(), String> {
        let bds = self.bds();
        let invalid = || {
            if bds {
                "Enter 0 or distinct BeiDou PRNs from 1 to 63."
            } else {
                "Enter 0 or distinct GPS PRNs from 1 to 32."
            }
        };
        self.prn = 0;
        self.component_prns = None;
        if value.trim() == "0" {
            return Ok(());
        }
        let mut bits = 0u64;
        for raw in value.split(',') {
            let p = raw
                .trim()
                .parse::<u8>()
                .ok()
                .filter(|p| (1..=self.max_prn()).contains(p))
                .ok_or_else(invalid)?;
            let bit = 1u64 << (p - 1);
            if bits & bit != 0 {
                return Err(invalid().into());
            }
            bits |= bit;
        }
        if bits.count_ones() == 1 {
            self.prn = bits.trailing_zeros() as u8 + 1;
        } else {
            self.component_prns = Some(bits);
        }
        Ok(())
    }
    pub fn component_config(self, format: IqFormat) -> Result<Config, String> {
        let invalid = "Invalid B1I or L1C receiver settings.";
        if !self.components()
            || self.prn > self.max_prn()
            || self.component_prns.is_some_and(|bits| {
                self.prn != 0 || bits.count_ones() < 2 || bits >> self.max_prn() != 0
            })
            || self.doppler_max_hz != f64::from(self.doppler_max_hz as u32)
            || self.doppler_step_hz != f64::from(self.doppler_step_hz as u32)
            || self.has_cnav_search
            || self.cnav_tuning.is_some()
            || self.cnav_admission.is_some()
            || self.cnav_quality != Default::default()
            || !self.l5_health_policy.strict()
            || self.initial_position_lla_deg_m.is_some()
            || self.auto_discover_colocated_nav
            || self.use_rinex_nav_environment
            || self.enable_integer_ms_ambiguity_resolution
        {
            return Err(invalid.into());
        }
        if self.component_tuning.is_none() {
            let old = Self::component_defaults(self.signal);
            if !format.is_iq8()
                || self.parallel_acquisition != self.parallel_tracking
                || self.pvt_output_rate_ms != 200
                || self.doppler_step_hz != old.doppler_step_hz
                || self.acquisition_window_ms != old.acquisition_window_ms
            {
                return Err(invalid.into());
            }
            return self.resolved_components().component_config(format);
        }
        let tuning = self.component_tuning.ok_or(invalid)?;
        let p = self.prns()[0];
        let key = if self.bds() {
            SignalKey::b1i(p)
        } else {
            SignalKey::new(SignalId::GpsL1Cd, p)
        }
        .ok_or(invalid)?;
        let cfg = Config {
            format,
            if_hz: self.intermediate_frequency_hz,
            duration_ms: self.duration_ms.try_into().map_err(|_| invalid)?,
            integration_ms: self.acquisition_window_ms.try_into().map_err(|_| invalid)?,
            cold_ms: Some(self.cold_interval_ms.try_into().map_err(|_| invalid)?),
            retry_ms: self
                .reacquisition_interval_ms
                .try_into()
                .map_err(|_| invalid)?,
            doppler_max_hz: self.doppler_max_hz as u32,
            doppler_step_hz: self.doppler_step_hz as u32,
            min_peak_ratio: self.acquisition_threshold,
            prns_per_scan: self.prns_per_scan,
            parallel_acquisition: Some(self.parallel_acquisition),
            tracking: Loops {
                code_gain: tuning.code_gain,
                carrier_gain: tuning.carrier_gain,
                min_power: tuning.min_power,
                confirmation: tuning.confirmation,
                loss_periods: tuning.loss_periods,
                carrier_aiding: self.carrier_aiding,
                spacing_chips: self.spacing_chips,
                cn0_samples: self.cn0_samples as u64,
                cn0_alpha: self.cn0_alpha,
                min_lock: self.min_pll_lock,
                min_cn0: self.min_cn0,
            },
            output_ms: self.pvt_output_rate_ms.try_into().map_err(|_| invalid)?,
            profile: self.profile_grid.cnav(),
            hatch: self.enable_carrier_smoothing,
            kalman: self.enable_kalman,
            raim: self.enable_raim,
            average_doppler: self.average_doppler_over_pvt_epoch,
            ..Config::new(key, self.sample_rate_hz.try_into().map_err(|_| invalid)?)
        };
        cfg.validate().map_err(|e| e.to_string())?;
        Ok(cfg)
    }
}

use super::{IqFormat, Settings, Signal};
use gnss_core::{
    receiver::component::Config,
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
        Self {
            signal,
            sample_rate_hz: if bds { 6_250_000 } else { 10_230_000 },
            duration_ms: 0,
            prn: 0,
            acquisition_threshold: 16.,
            doppler_max_hz: if bds { 6000. } else { 5000. },
            doppler_step_hz: if bds { 500. } else { 50. },
            acquisition_window_ms: if bds { 2 } else { 20 },
            reacquisition_interval_ms: 200,
            pvt_output_rate_ms: 200,
            parallel_acquisition: true,
            parallel_tracking: true,
            auto_discover_colocated_nav: false,
            enable_carrier_smoothing: true,
            ..Self::default()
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
            || !format.is_iq8()
            || self.prn > self.max_prn()
            || self.component_prns.is_some_and(|bits| {
                self.prn != 0 || bits.count_ones() < 2 || bits >> self.max_prn() != 0
            })
            || self.parallel_acquisition != self.parallel_tracking
            || self.pvt_output_rate_ms != 200
            || self.doppler_max_hz != f64::from(self.doppler_max_hz as u32)
            || self.has_cnav_search
            || self.cnav_tuning.is_some()
            || self.cnav_admission.is_some()
            || self.cnav_quality != Default::default()
            || !self.l5_health_policy.strict()
            || self.initial_position_lla_deg_m.is_some()
            || self.auto_discover_colocated_nav
            || self.use_rinex_nav_environment
        {
            return Err(invalid.into());
        }
        let p = self.prns()[0];
        let key = if self.bds() {
            SignalKey::b1i(p)
        } else {
            SignalKey::new(SignalId::GpsL1Cd, p)
        }
        .ok_or(invalid)?;
        let cfg = Config {
            if_hz: self.intermediate_frequency_hz,
            duration_ms: self.duration_ms.try_into().map_err(|_| invalid)?,
            retry_ms: self
                .reacquisition_interval_ms
                .try_into()
                .map_err(|_| invalid)?,
            doppler_max_hz: self.doppler_max_hz as u32,
            min_peak_ratio: self.acquisition_threshold,
            ..Config::new(key, self.sample_rate_hz.try_into().map_err(|_| invalid)?)
        };
        if self.doppler_step_hz != f64::from(cfg.step_hz())
            || self.acquisition_window_ms != 2 * key.signal().spec().period_ms as usize
        {
            return Err(invalid.into());
        }
        cfg.validate().map_err(|e| e.to_string())?;
        Ok(cfg)
    }
}

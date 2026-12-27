use super::*;

// Only fixed labels, numbers and validated component names appear in cells.
fn number(value: Option<Number>) -> String {
    value.map(String::from).unwrap_or_default()
}
fn text(v: Option<impl ToString>) -> String {
    v.map(|n| n.to_string()).unwrap_or_default()
}
fn time(v: Option<Time>) -> [String; 2] {
    [text(v.map(|t| t.0)), number(v.map(|t| t.1))]
}
fn triple(v: Option<[Number; 3]>) -> [String; 3] {
    std::array::from_fn(|i| number(v.map(|v| v[i])))
}
fn track(v: Option<&Track>) -> [String; 6] {
    let Some(v) = v else {
        return Default::default();
    };
    [
        v.component.clone(),
        v.segment.to_string(),
        v.state_name().into(),
        number(v.origin),
        number(v.cn0),
        number(v.doppler),
    ]
}

impl Track {
    pub fn state_name(&self) -> &'static str {
        match self.state {
            State::Miss => "searching",
            State::Candidate => "candidate",
            State::Confirming => "confirming",
            State::Rejected => "rejected",
            State::Locked => "locked",
            State::Weak => "weak",
            State::Lost => "lost",
        }
    }
}

impl Qualification {
    pub fn name(self) -> &'static str {
        use Qualification::*;
        match self {
            NoLock => "no_lock",
            AwaitingTime => "awaiting_time",
            AwaitingOrbit => "awaiting_orbit",
            AwaitingFrame => "awaiting_frame",
            Unhealthy => "unhealthy",
            NoAccuracy => "no_accuracy",
            MissingBias => "missing_bias",
            InvalidOrbit => "invalid_orbit",
            TimeMismatch => "time_mismatch",
            ComponentMismatch => "component_mismatch",
            Stale => "stale",
            Available => "available",
        }
    }
}

impl Snapshot {
    pub fn csv(&self, settings: Settings) -> String {
        let header = concat!(
            "signal,time_scale,sample_rate_hz,if_hz,epoch,sample,elapsed_s,receiver_week,receiver_sow,system_week,system_sow,",
            "x_m,y_m,z_m,lat_deg,lon_deg,height_m,clock_bias_s,gdop,rms_m,ve_mps,vn_mps,vu_mps,clock_drift_sps,available,used_satellites,satellite,",
            "data_component,data_segment,data_state,data_origin,data_cn0_dbhz,data_doppler_hz,pilot_component,pilot_segment,pilot_state,pilot_origin,pilot_cn0_dbhz,pilot_doppler_hz,l1co,",
            "frames,decision_sample_exclusive,frame_start_sample,frame_week,frame_sow,subframe,page,toi,corrected,unhealthy,ura_index,orbit,range_status,used,range_component,pseudorange_m,tx_week,tx_sow,sv_x_m,sv_y_m,sv_z_m,sv_clock_s,doppler_hz\n"
        );
        let grid = settings.resolved().profile_grid;
        let mut out = String::from(header.trim_end());
        if !grid.off() {
            out.push_str(",profile_step_chips,data_profile,pilot_profile");
        }
        out.push('\n');
        for (i, e) in self.epochs.iter().enumerate() {
            let p = e.position.as_ref();
            let v = e.velocity.as_ref();
            let mut row = vec![
                self.signal.title().into(),
                settings.time_scale().into(),
                self.rate.to_string(),
                self.if_hz.into(),
                (i + 1).to_string(),
                e.sample.to_string(),
                (e.sample as f64 / self.rate as f64).to_string(),
            ];
            row.extend(time(e.receiver));
            row.extend(time(e.system));
            row.extend(triple(p.map(|p| p.ecef)));
            row.extend(triple(p.map(|p| p.lla_deg_m)));
            row.extend([
                number(p.map(|p| p.clock_bias_s)),
                number(p.map(|p| p.gdop)),
                number(p.map(|p| p.residual_rms_m)),
            ]);
            row.extend(triple(v.map(|v| v.enu_mps)));
            row.extend([
                number(v.map(|v| v.clock_drift_sps)),
                e.sats
                    .iter()
                    .filter(|r| r.range.is_some())
                    .count()
                    .to_string(),
                e.sats.iter().filter(|r| r.used).count().to_string(),
            ]);
            let n = row.len();
            for sat in &e.sats {
                row.truncate(n);
                row.push(settings.satellite(sat.prn));
                row.extend(track(Some(&sat.data)));
                row.extend(track(sat.pilot.as_ref()));
                let f = sat.nav.as_ref();
                let r = sat.range.as_ref();
                row.extend([
                    text(sat.pilot.as_ref().and_then(|p| p.overlay)),
                    f.map_or(0, |f| f.count).to_string(),
                    text(f.map(|f| f.decision)),
                    number(f.map(|f| f.start)),
                    text(f.and_then(|f| f.week)),
                    number(f.map(|f| f.start_sow)),
                    text(f.and_then(|f| f.subframe)),
                    text(f.and_then(|f| f.page)),
                    text(f.and_then(|f| f.toi)),
                    text(f.map(|f| f.corrected)),
                    text(sat.unhealthy),
                    text(sat.ura_index),
                    sat.orbit.clone().unwrap_or_default(),
                    sat.status.name().into(),
                    sat.used.to_string(),
                    text(r.map(|m| &m.component)),
                    number(r.map(|m| m.metres)),
                ]);
                row.extend(time(r.map(|r| r.time)));
                row.extend(triple(r.map(|r| r.ecef)));
                row.extend([
                    number(r.map(|r| r.clock)),
                    number(sat.ranging_track().and_then(|c| c.doppler)),
                ]);
                debug_assert_eq!(row.len(), header.split(',').count());
                if !grid.off() {
                    let profile = |t: &Track| {
                        t.profile
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    row.extend([
                        grid.step().to_string(),
                        profile(&sat.data),
                        sat.pilot.as_ref().map_or_else(String::new, profile),
                    ]);
                }
                out.push_str(&row.join(","));
                out.push('\n');
            }
        }
        out
    }
}

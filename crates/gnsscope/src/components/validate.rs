use super::*;

fn valid_time((_, s): Time) -> bool {
    (0.0..604800.).contains(&s.0)
}

impl Snapshot {
    pub fn valid(&self, s: Settings, samples: usize) -> bool {
        if self.signal != s.signal
            || self.rate != s.sample_rate_hz
            || self.if_hz.0 != s.intermediate_frequency_hz
            || !s.components()
            || samples == 0
            || s.file_samples(samples as u64) != samples
        {
            return false;
        }
        let Some(step) = s
            .samples_per_ms()
            .checked_mul(s.pvt_output_rate_ms as usize)
            .filter(|&n| n > 0)
        else {
            return false;
        };
        let taps = s.resolved().profile_grid.delays().len();
        let prns = s.prns();
        !prns.is_empty()
            && self.epochs.len() == samples.div_ceil(step)
            && self.epochs.iter().enumerate().all(|(i, e)| {
                let used = e.sats.iter().filter(|r| r.used).count();
                e.sample == ((i + 1) * step).min(samples) as u64
                    && e.receiver.is_none_or(valid_time)
                    && e.system.is_none_or(valid_time)
                    && e.position.is_some() == e.system.is_some()
                    && e.position
                        .as_ref()
                        .map_or(used == 0 && e.velocity.is_none(), |p| {
                            used == p.n_sats
                                && used >= 4
                                && e.receiver.zip(e.system).is_some_and(|((w, r), (v, t))| {
                                    ((f64::from(w) - f64::from(v)) * 604800. + r.0
                                        - t.0
                                        - p.clock_bias_s.0)
                                        .abs()
                                        < 1e-8
                                })
                        })
                    && e.sats.len() == prns.len()
                    && e.sats.iter().zip(&prns).all(|(r, &p)| {
                        r.prn == p
                            && r.valid(s.bds(), e)
                            && r.data.valid_profile(taps)
                            && r.pilot.as_ref().is_none_or(|t| t.valid_profile(taps))
                    })
            })
    }
}

impl Track {
    fn valid_profile(&self, taps: usize) -> bool {
        self.profile.is_empty()
            || (self.origin.is_some()
                && self.profile.len() == taps
                && self.profile.contains(&1.)
                && self.profile.iter().all(|p| (0.0..=1.).contains(p)))
    }
    fn valid(&self, signal: SignalId, sample: u64) -> bool {
        let locked = self.state == State::Locked;
        self.component == signal.as_str()
            && self.origin.is_some() == self.cn0.is_some()
            && self.cn0.is_some() == self.doppler.is_some()
            && (!locked
                || !matches!(signal, SignalId::GpsL1Cd | SignalId::GpsL1Cp)
                || self.origin.is_some())
            && self
                .origin
                .is_none_or(|v| locked && (0.0..sample as f64).contains(&v.0))
            && self
                .overlay
                .is_none_or(|v| locked && signal == SignalId::GpsL1Cp && v < 1800)
    }
}

impl Satellite {
    fn valid(&self, bds: bool, e: &Epoch) -> bool {
        use Qualification as Q;
        let signal = if bds {
            SignalKey::b1i(self.prn).unwrap().signal()
        } else {
            SignalId::GpsL1Cd
        };
        if !self.data.valid(signal, e.sample)
            || self.pilot.is_some() == bds
            || self
                .pilot
                .as_ref()
                .is_some_and(|p| !p.valid(SignalId::GpsL1Cp, e.sample))
            || self
                .orbit
                .as_deref()
                .is_some_and(|v| !bds || !matches!(v, "GEO" | "IGSO" | "MEO"))
            || self.ura_index.is_some_and(|v| !bds || v > 15)
            || bds && self.unhealthy.is_some() != self.ura_index.is_some()
            || !bds && self.unhealthy.is_some() != self.nav.is_some()
            || self.nav.is_none() && (self.unhealthy.is_some() || self.orbit.is_some())
            || self.nav.is_some() && !matches!(self.data.state, State::Locked | State::Weak)
            || self.status != Q::NoLock && self.data.origin.is_none()
            || !bds && self.status == Q::AwaitingFrame && self.nav.is_some()
            || self.status == Q::ComponentMismatch
                && self.pilot.as_ref().and_then(|p| p.overlay).is_none()
            || bds && self.status == Q::NoAccuracy && self.ura_index != Some(15)
            || self
                .nav
                .as_ref()
                .is_some_and(|f| !f.valid(signal, self.data.segment, e.sample))
            || self.range.is_some() != (self.status == Q::Available)
            || self.used && self.range.is_none()
            || self.status == Q::Unhealthy && self.unhealthy != Some(true)
            || bds
                && matches!(
                    self.status,
                    Q::AwaitingFrame | Q::MissingBias | Q::ComponentMismatch | Q::InvalidOrbit
                )
            || !bds && matches!(self.status, Q::AwaitingOrbit | Q::AwaitingTime)
        {
            return false;
        }
        let Some(r) = &self.range else { return true };
        let Some((week, sow)) = e.receiver else {
            return false;
        };
        let delay =
            (f64::from(week) - f64::from(r.time.0)) * 604800. + (sow.0 - r.time.1.0) - r.clock.0;
        let flight_time = if bds { 0.035..0.165 } else { 0.045..0.105 };
        self.unhealthy == Some(false)
            && self.nav.is_some()
            && self.data.state == State::Locked
            && self.data.origin.is_some()
            && (!bds || self.ura_index.is_some_and(|v| v < 15) && self.orbit.is_some())
            && valid_time(r.time)
            && self.ranging_track().is_some_and(|c| {
                c.origin.is_some() && (c.component == self.data.component || c.overlay.is_some())
            })
            && flight_time.contains(&(r.metres.0 / 299_792_458.))
            && (delay * 299_792_458. - r.metres.0).abs() < 0.05
    }
}

impl Frame {
    fn valid(&self, signal: SignalId, segment: u64, sample: u64) -> bool {
        if self.segment != segment
            || self.count == 0
            || self.decision > sample
            || !(0.0..self.decision as f64).contains(&self.start.0)
            || !(0.0..604800.).contains(&self.start_sow.0)
            || self.week.is_some_and(|w| w >= 8192)
        {
            return false;
        }
        match signal {
            SignalId::GpsL1Cd => {
                self.toi.is_some_and(|t| {
                    t < 400 && self.start_sow.0 % 7200. == 18. * f64::from((t + 399) % 400)
                }) && self.week.is_some()
                    && self.subframe.is_none()
                    && self.corrected <= 1800
                    && self.page.is_some_and(|v| v < 64)
            }
            SignalId::BdsB1ID1 | SignalId::BdsB1ID2 => {
                let paged = signal == SignalId::BdsB1ID2 && self.subframe == Some(1);
                let has_week = self.subframe == Some(1) && (!paged || self.page == Some(1));
                self.toi.is_none()
                    && self.subframe.is_some_and(|n| (1..=5).contains(&n))
                    && self.week.is_some() == has_week
                    && self.corrected <= 4
                    && self.page.map_or(!paged, |p| paged && (1..=10).contains(&p))
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_requires_its_own_track_and_a_confirmed_message_from_the_current_data_arc() {
        let track = |key: SignalId, segment, overlay| Track {
            component: key.as_str().into(),
            state: State::Locked,
            segment,
            origin: Some(Number(119_950_000.)),
            cn0: Some(Number(43.)),
            doppler: Some(Number(-250.)),
            overlay,
            profile: vec![],
        };
        let data = track(SignalId::GpsL1Cd, 2, None);
        let pilot = track(SignalId::GpsL1Cp, 4, Some(15));
        let mut sat = Satellite {
            prn: 28,
            data,
            pilot: Some(pilot.clone()),
            nav: Some(Frame {
                segment: 2,
                count: 1,
                start: Number(1_000_000.),
                decision: 117_000_000,
                start_sow: Number(604764.),
                week: Some(2435),
                subframe: None,
                page: Some(1),
                toi: Some(399),
                corrected: 5,
            }),
            unhealthy: Some(false),
            orbit: None,
            ura_index: None,
            status: Qualification::Available,
            used: false,
            range: Some(Range {
                component: pilot.component.clone(),
                time: (2435, Number(604799.97)),
                clock: Number(0.0001),
                metres: Number(0.0699 * 299_792_458.),
                ecef: [Number(18_000_000.); 3],
            }),
        };
        let e = Epoch {
            sample: 120_000_000,
            receiver: Some((2436, Number(0.04))),
            system: None,
            position: None,
            velocity: None,
            sats: vec![],
        };
        assert!(sat.valid(false, &e));
        let valid = sat.clone();
        sat.pilot.as_mut().unwrap().overlay = None;
        assert!(!sat.valid(false, &e));
        sat.range
            .as_mut()
            .unwrap()
            .component
            .clone_from(&sat.data.component);
        sat.pilot = Some(Track {
            state: State::Lost,
            origin: None,
            cn0: None,
            doppler: None,
            overlay: None,
            ..pilot
        });
        assert!(sat.valid(false, &e));
        let invalid: [fn(&mut Satellite); 9] = [
            |s| s.range.as_mut().unwrap().metres.0 += 1.,
            |s| s.range.as_mut().unwrap().time.0 += 1,
            |s| s.pilot.as_mut().unwrap().overlay = Some(1800),
            |s| s.data.segment += 1,
            |s| s.nav.as_mut().unwrap().toi = Some(0),
            |s| s.nav.as_mut().unwrap().decision = 120_000_001,
            |s| s.nav = None,
            |s| s.unhealthy = Some(true),
            |s| s.status = Qualification::MissingBias,
        ];
        for change in invalid {
            let mut corrupt = valid.clone();
            change(&mut corrupt);
            assert!(!corrupt.valid(false, &e));
        }
    }

    #[test]
    fn b1i_week_is_only_broadcast_in_d1_sf1_or_d2_sf1_page_one() {
        let mut frame = Frame {
            segment: 1,
            count: 1,
            decision: 10,
            start: Number(1.),
            start_sow: Number(115200.),
            week: Some(608),
            subframe: Some(1),
            page: None,
            toi: None,
            corrected: 0,
        };
        let d1 = SignalId::BdsB1ID1;
        let d2 = SignalId::BdsB1ID2;
        assert!(frame.valid(d1, 1, 10));
        assert!(!frame.valid(d2, 1, 10));
        frame.page = Some(1);
        assert!(frame.valid(d2, 1, 10));
        assert!(!frame.valid(d1, 1, 10));
        frame.page = Some(2);
        assert!(!frame.valid(d2, 1, 10));
        frame.week = None;
        assert!(frame.valid(d2, 1, 10));
        frame.page = Some(11);
        assert!(!frame.valid(d2, 1, 10));
    }
}

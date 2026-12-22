use super::{
    Run, Settings,
    truth::{Gps, Point, gps},
};
use crate::telemetry::Telemetry;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Default, Clone, Copy)]
pub(super) struct Observation {
    pub prn: u8,
    pub locked: bool,
    pub cn: Option<f64>,
    pub used: bool,
    pub residual: Option<f64>,
}

#[derive(Default, Clone, Copy)]
pub(super) struct Moments {
    pub n: usize,
    sum: f64,
    squares: f64,
}
impl Moments {
    pub fn add(&mut self, x: f64) {
        if x.is_finite() {
            self.n += 1;
            self.sum += x;
            self.squares += x * x
        }
    }
    pub fn merge(&mut self, other: Self) {
        self.n += other.n;
        self.sum += other.sum;
        self.squares += other.squares
    }
    pub fn mean(self) -> Option<f64> {
        (self.n > 0).then(|| self.sum / self.n as f64)
    }
    pub fn rms(self) -> Option<f64> {
        (self.n > 0).then(|| (self.squares / self.n as f64).sqrt())
    }
}

#[derive(Default)]
pub(super) struct Sample {
    pub sample: u64,
    pub observations: Arc<[Observation]>,
    pub elapsed: f64,
    pub gps: Option<Gps>,
    pub locks: Option<f64>,
    pub cn: Moments,
    pub residual: Moments,
    pub peak: Option<f64>,
    pub pvt: bool,
    pub height: Option<f64>,
    pub speed: Option<f64>,
    pub pdop: Option<f64>,
    pub xyz: Option<Point>,
}
impl Sample {
    fn channel(&mut self, locked: bool, cn: Option<f64>) {
        let count = self.locks.get_or_insert(0.);
        if locked {
            *count += 1.;
            if let Some(x) = cn {
                self.cn.add(x)
            }
        }
    }
    fn l1(&mut self, t: &Telemetry, filter: Option<u8>) {
        let mut observations = Vec::new();
        for c in &t.satellites {
            if filter.is_none_or(|p| p == c.prn) {
                let locked = super::locked::is_locked(c);
                self.channel(locked, c.cn0);
                observations.push(Observation {
                    prn: c.prn,
                    locked,
                    cn: c.cn0.filter(|n| n.is_finite()),
                    ..Default::default()
                });
            }
        }
        // A retained PVT may be attached to several tracking snapshots. Unknown
        // age is not evidence that the solution belongs to this sample.
        let age = t.position.as_ref().and_then(|p| p.age_ms);
        self.pvt = t.pvt_age_ms.or(age) == Some(0) && age.unwrap_or(0) == 0;
        if self.pvt {
            for r in t
                .residuals
                .iter()
                .filter(|r| filter.is_none_or(|p| p == r.prn))
            {
                let idx = observations
                    .iter()
                    .position(|o| o.prn == r.prn)
                    .unwrap_or_else(|| {
                        observations.push(Observation {
                            prn: r.prn,
                            ..Default::default()
                        });
                        observations.len() - 1
                    });
                observations[idx].used = r.used && !r.excluded && t.position.is_some();
                observations[idx].residual =
                    r.residual_m.is_finite().then_some(f64::from(r.residual_m));
            }
        }
        self.observations = observations.into();
        if !self.pvt {
            return;
        }
        if let Some(p) = &t.position {
            self.gps = p.gps_week.zip(p.gps_time).and_then(|(w, s)| gps(w, s));
            self.xyz = p.ecef;
            self.height = Some(p.altitude_m);
            self.speed = p.speed_mps;
            self.pdop = p.pdop;
            for r in &t.residuals {
                if r.used && !r.excluded && filter.is_none_or(|p| p == r.prn) {
                    self.residual.add(f64::from(r.residual_m))
                }
            }
        }
    }
}

pub(super) struct Scan {
    pub at: f64,
    pub count: u16,
    pub detected: bool,
    pub peak: f64,
}
#[derive(Default)]
pub(super) struct Series {
    pub snapshot: crate::archive::SnapshotMetadata,
    pub index: Option<super::indexed::Window>,
    pub l2: bool,
    pub samples: Vec<Sample>,
    pub scans: Vec<Scan>,
    pub prns: BTreeSet<u8>,
    pub end: f64,
    pub gap: f64,
    pub fix_gap: f64,
    pub simulated: bool,
}
impl Series {
    pub fn reduce(run: &Run, settings: Settings, filter: Option<u8>) -> Self {
        Self::filtered(run, settings, filter, false)
    }
    pub fn filtered(run: &Run, settings: Settings, filter: Option<u8>, require_cl: bool) -> Self {
        if let Some(index) = super::indexed::Window::new(run) {
            return index.series();
        }
        let hz = settings.sample_rate_hz.max(1) as f64;
        let mut out = Self {
            end: run.samples as f64 / hz,
            ..Self::default()
        };
        if let Some(snapshot) = &run.l2c {
            out.l2 = true;
            // Indexed L5 runs return above. Only inline L2C snapshots reach here.
            snapshot
                .visit(|e| {
                    let r = Sample::cnav(e, hz, filter, require_cl, false, &mut out.prns);
                    out.samples.push(r);
                })
                .expect("inline L2C has no backing reader");
        } else {
            out.l1(run, filter, hz);
        }
        let mut steps: Vec<_> = out
            .samples
            .windows(2)
            .map(|p| p[1].elapsed - p[0].elapsed)
            .filter(|d| *d > 0.)
            .collect();
        let mid = steps.len() / 2;
        out.gap = if steps.is_empty() {
            0.
        } else {
            *steps.select_nth_unstable_by(mid, f64::total_cmp).1 * 1.6
        };
        out.fix_gap = if out.l2 {
            out.gap
        } else {
            settings.pvt_output_rate_ms as f64 * 0.0016
        };
        out
    }
}
impl Sample {
    pub fn cnav(
        e: &crate::l2c::Epoch,
        hz: f64,
        filter: Option<u8>,
        require_cl: bool,
        l5: bool,
        prns: &mut BTreeSet<u8>,
    ) -> Self {
        let mut r = Sample {
            sample: e.sample,
            elapsed: e.sample as f64 / hz,
            // Separate L5 files have no verified common receiver clock.
            gps: if l5 {
                None
            } else {
                e.gps_time.and_then(|(w, s)| gps(w, s.0))
            },
            pvt: !l5 || e.solution.is_some() || e.status == "rejected",
            ..Sample::default()
        };
        if let Some(p) = &e.solution {
            r.xyz = Some(p.ecef.map(|x| x.0));
            r.height = Some(p.lla_deg_m[2].0);
            r.pdop = Some(p.pdop.0);
            r.speed = e.velocity.as_ref().map(|v| {
                let [x, y, z] = v.enu_mps;
                x.0.hypot(y.0).hypot(z.0)
            });
        }
        let mut observations = Vec::new();
        for c in &e.channels {
            prns.insert(c.prn);
            if filter.is_some_and(|p| p != c.prn)
                || (!l5 && require_cl && !(c.cm_locked && c.cl_locked))
            {
                continue;
            }
            let locked = c.cm_locked || c.pilot.is_some();
            r.channel(locked, c.cn0_dbhz.map(|x| x.0));
            observations.push(Observation {
                prn: c.prn,
                locked,
                cn: c.cn0_dbhz.map(|v| v.0),
                used: c.used && r.xyz.is_some(),
                residual: c.residual_m.map(|v| v.0),
            });
            if let Some(x) = c.ratio {
                r.peak = Some(r.peak.map_or(x.0, |v| v.max(x.0)))
            }
            if c.used
                && r.xyz.is_some()
                && let Some(x) = c.residual_m
            {
                r.residual.add(x.0)
            }
        }
        r.observations = observations.into();
        r
    }
}
impl Series {
    fn l1(&mut self, run: &Run, filter: Option<u8>, hz: f64) {
        let out = self;
        for e in &run.epochs {
            let t = &e.telemetry;
            out.simulated |= t.simulated;
            out.prns.extend(t.satellites.iter().map(|c| c.prn));
            out.prns.extend(t.residuals.iter().map(|r| r.prn));
            for a in &t.acquisitions {
                out.prns.insert(a.prn);
                if filter.is_none_or(|p| p == a.prn) {
                    out.scans.push(Scan {
                        at: f64::from(a.at_ms) / 1000.,
                        count: a.scans,
                        detected: a.detected,
                        peak: f64::from(a.peak_ratio),
                    })
                }
            }
            let mut r = Sample {
                sample: e.start_sample as u64,
                elapsed: e.start_sample as f64 / hz,
                ..Sample::default()
            };
            r.l1(t, filter);
            if t.simulated {
                r.gps = None;
                r.xyz = None;
            }
            out.samples.push(r);
        }
    }
}

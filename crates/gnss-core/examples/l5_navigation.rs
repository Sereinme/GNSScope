//! Offline L5 acceptance fixture. Run in release mode with a new directory:
//! `cargo run --release -p gnss-core --example l5_navigation -- static DIR`
//! Replace static with dynamic for a moving receiver with health and CRC faults.
//! `sustained` generates five minutes of healthy moving synthetic IQ (18.414 GB).
//! Prefix any of these three modes with `check-` to replay `DIR` into `NEW_OUT`.
//! `recording PATH` checks the original unmodified LabSat recording.
//! Synthetic IQ is signed interleaved Int8 at 30.69 Msps, zero IF, without
//! additive noise. truth.csv uses GPS week/SOW, ECEF metres and metres/s.
//! ranges.csv gives the physical Q5 code delay before the file clock offset.
//! observables.csv contains only transmitter predictions and expected flag states.
use gnss_core::l5::{process, Event};
use nalgebra::Vector3;
use num_complex::Complex32 as Z;
use rayon::prelude::*;
use std::{
    f64::consts::{PI, TAU},
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
    sync::atomic::AtomicBool,
};
type V = Vector3<f64>;
const C: f64 = 299792458.;
const RF: f64 = 1176450000.;
const MS: usize = 30690;
const FS: f64 = 30690000.;
const W: i32 = 2450;
// Seconds relative to Sunday W. Keep time offsets small down to the sample.
// At elapsed 25 s the receiver is 40 ms into Sunday and all six
// transmitted codes still belong to Saturday (68-80 ms of flight).
const START: f64 = -24.96;
pub(crate) const FIRST: i32 = -36;
const EARTH: f64 = 7.2921151467e-5;
const MU: f64 = 3.986005e14;
const A: f64 = 26559710.;
const NH_I: &[u8] = b"0000110101";
const NH_Q: &[u8] = b"00000100110101001110";

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Scenario {
    Static,
    Dynamic,
    Sustained,
}

impl Scenario {
    fn seconds(self) -> usize {
        match self {
            Self::Static => 36,
            Self::Dynamic => 90,
            Self::Sustained => 300,
        }
    }

    fn moving(self) -> bool {
        self != Self::Static
    }

    fn faults(self) -> bool {
        self == Self::Dynamic
    }
}

// IS-GPS-705 Table 3-Ia G01..06 XB advances and an artificial sky at toe.
const SKY: [(usize, usize, i32, i32); 6] = [
    (266, 1701, -90, 90),
    (365, 323, 90, -90),
    (804, 5292, 60, 0),
    (1138, 2020, -60, 0),
    (1509, 5429, 0, 15),
    (1559, 7136, 150, -150),
];

fn primary(advance: usize) -> Vec<f32> {
    // Stage 13 in bit zero. Restart XA after its shortened period.
    fn shift(r: &mut u16, taps: u16) -> u16 {
        let out = *r & 1;
        *r = (*r >> 1) | ((((*r & taps).count_ones() & 1) as u16) << 12);
        out
    }
    let (mut a, mut b) = (8191, 8191);
    for _ in 0..advance {
        shift(&mut b, 0x16e3);
    }
    (0..10230)
        .map(|k| {
            if k == 8190 {
                a = 8191;
            }
            1. - 2. * f32::from(shift(&mut a, 0x1b) ^ shift(&mut b, 0x16e3))
        })
        .collect()
}

fn put(bits: &mut [u8], start: usize, width: usize, value: i64) {
    assert!(value >= -(1 << (width - 1)) && value < (1 << width));
    for k in 0..width {
        bits[start - 1 + k] = ((value >> (width - 1 - k)) & 1) as u8;
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Sv {
    id: usize,
    node: i64,
    mean: i64,
    ecc: i64,
    af0: i64,
    af1: i64,
    tgd: i64,
    isc: i64,
}
const INC: i64 = 55 * (1i64 << 32) / 180;
impl Sv {
    pub(crate) fn new(index: usize) -> Self {
        let (_, _, node, mean) = SKY[index];
        let k = index as i64;
        Self {
            id: index + 1,
            node: i64::from(node) * (1 << 32) / 180,
            mean: i64::from(mean) * (1 << 32) / 180,
            ecc: 70_000_000 + 8_000_000 * k,
            af0: (2 * k - 5) * 350_000,
            af1: (k - 3) * 900,
            tgd: 60 * k - 180,
            isc: 100 * k - 250,
        }
    }
    // Toe and toc at Sunday 00:00, prediction time 300 s before Sunday.
    fn page(self, t: i32, faults: bool) -> [u8; 300] {
        let mut b = [0; 300];
        let mt = [10, 11, 30, 33][(t.rem_euclid(24) / 6) as usize];
        let mut set = |p, n, x| put(&mut b, p, n, x);
        set(1, 8, 0x8b);
        set(9, 6, self.id as i64);
        set(15, 6, mt);
        set(21, 17, i64::from((t + 6).rem_euclid(604800) / 6));
        match mt {
            10 => {
                set(39, 13, i64::from(W - i32::from(t < 0)));
                set(54, 1, i64::from(faults && t == 0 && self.id <= 3));
                set(55, 11, 2015);
                set(173, 33, self.mean);
                set(206, 33, self.ecc);
            }
            11 => {
                set(50, 33, self.node);
                set(83, 33, INC);
            }
            _ => {
                set(39, 11, 2015);
                set(72, 26, self.af0);
                set(98, 20, self.af1);
                if mt == 30 {
                    set(128, 13, self.tgd);
                    set(167, 13, -self.isc);
                    set(180, 13, self.isc);
                    set(257, 8, i64::from((W - 1) % 256));
                }
            }
        }
        let mut crc = 0u32;
        for &bit in &b[..276] {
            let feedback = (crc >> 23) ^ u32::from(bit);
            crc = (crc << 1) & 0xffffff;
            if feedback != 0 {
                crc ^= 0x864cfb;
            }
        }
        put(&mut b, 277, 24, i64::from(crc));
        if faults && t == 30 {
            b[299] ^= 1;
        }
        b
    }
    pub(crate) fn symbols(self, scenario: Scenario) -> Vec<f32> {
        let mut state = 0u8;
        let mut out = Vec::new();
        // Include a full extra page beyond the last received symbol.
        let stop = scenario.seconds() as i32 + START.ceil() as i32 + 12;
        for t in (FIRST..stop).step_by(6) {
            for bit in self.page(t, scenario.faults()) {
                state = (state << 1) | bit;
                // Newest bit in LSB, reverse the 171 and 133 octal generators.
                for mask in [0o117, 0o155] {
                    out.push(1. - 2. * ((state & mask).count_ones() % 2) as f32);
                }
            }
        }
        out
    }
    // Independent two-body broadcast orbit. Quantized elements, secular
    // node drift, fixed-point eccentric anomaly and relativistic clock.
    fn state(self, t: f64) -> (V, f64) {
        let e = self.ecc as f64 * 2f64.powi(-34);
        let angle = PI * 2f64.powi(-32);
        let mean = self.mean as f64 * angle + t * (MU / A.powi(3)).sqrt();
        let mut anomaly = mean;
        for _ in 0..9 {
            anomaly = mean + e * anomaly.sin();
        }
        let x = A * (anomaly.cos() - e);
        let y = A * (1. - e * e).sqrt() * anomaly.sin();
        let (si, ci) = (INC as f64 * angle).sin_cos();
        let (sn, cn) = (self.node as f64 * angle - (EARTH + 2.6e-9 * PI) * t).sin_cos();
        let clock = self.af0 as f64 * 2f64.powi(-35) + t * self.af1 as f64 * 2f64.powi(-48)
            - 4.442807633e-10 * A.sqrt() * e * anomaly.sin();
        (
            V::new(cn * x - sn * ci * y, sn * x + cn * ci * y, si * y),
            clock,
        )
    }
    fn path(self, t: f64, moving: bool) -> PathDelay {
        let rx = receiver(t, moving).0;
        let mut flight = 0.08;
        let mut d = PathDelay::default();
        for _ in 0..5 {
            let (sat, clock) = self.state(t - flight);
            let (s, c) = (EARTH * flight).sin_cos();
            let line = V::new(c * sat.x + s * sat.y, c * sat.y - s * sat.x, sat.z) - rx;
            let rho = line.norm();
            let sin_el = line.dot(&rx) / (rho * rx.norm());
            let trop = 2.424 / sin_el;
            // Nighttime Klobuchar floor with zero alpha, opposite carrier sign.
            let ion = C
                * 5e-9
                * (1575.42f64 / 1176.45).powi(2)
                * (1. + 16. * (0.53 - sin_el.asin() / PI).powi(3));
            flight = (rho + trop + ion) / C;
            let group = flight - clock + self.tgd as f64 * 2f64.powi(-35);
            let isc = self.isc as f64 * 2f64.powi(-35);
            d = PathDelay {
                i: group + isc,
                q: group - isc,
                carrier: (rho + trop - ion) / C - clock,
                rho,
                clock,
                ion,
                trop,
            };
        }
        d
    }
}
#[derive(Default)]
struct PathDelay {
    i: f64,
    q: f64,
    carrier: f64,
    rho: f64,
    clock: f64,
    ion: f64,
    trop: f64,
}
fn receiver(t: f64, moving: bool) -> (V, V) {
    let v = if moving {
        V::new(0., 19., -7.)
    } else {
        V::zeros()
    };
    (V::new(6378137., 0., 0.) + v * (t - START), v)
}

struct Signal {
    sv: Sv,
    i: Vec<f32>,
    q: Vec<f32>,
    symbols: Vec<f32>,
}
impl Signal {
    fn new(k: usize, scenario: Scenario) -> Self {
        let sv = Sv::new(k);
        Self {
            sv,
            i: primary(SKY[k].0),
            q: primary(SKY[k].1),
            symbols: sv.symbols(scenario),
        }
    }
    // Integrate rectangular chips over one ADC aperture, interpolating the
    // two neighbouring sample values. Re-evaluate light time every ms.
    fn add(&self, ms: usize, moving: bool, buf: &mut [Z]) {
        let t = START + ms as f64 * 0.001;
        let a = self.sv.path(t, moving);
        let b = self.sv.path(t + 0.001, moving);
        let mix = |turns: f64| Z::from_polar(1., (TAU * turns.fract()) as f32);
        let mut carrier = mix(-RF * a.carrier + self.sv.id as f64 / 7.);
        let step = mix(RF * (a.carrier - b.carrier) / MS as f64);
        let mut data = [0f32; MS];
        for (pilot, delay, end, code) in [(false, a.i, b.i, &self.i), (true, a.q, b.q, &self.q)] {
            let u = (t - delay - f64::from(FIRST)) * FS;
            let du = 1. - (end - delay) * 1000.;
            let mut at = u.floor() as usize;
            let mut frac = u.fract();
            let value = |idx: usize| {
                let epoch = idx / MS;
                let nh = if pilot {
                    NH_Q[epoch % 20]
                } else {
                    NH_I[epoch % 10]
                };
                let sign = if nh == b'0' { 1. } else { -1. };
                code[idx % MS / 3] * sign * if pilot { 1. } else { self.symbols[epoch / 10] }
            };
            let mut left = value(at);
            let mut right = value(at + 1);
            for j in 0..MS {
                let level = left + (right - left) * frac as f32;
                if pilot {
                    buf[j] += Z::new(data[j], level) * carrier;
                    carrier *= step;
                } else {
                    data[j] = level;
                }
                frac += du;
                while frac >= 1. {
                    frac -= 1.;
                    at += 1;
                    left = right;
                    right = value(at + 1);
                }
            }
        }
    }
}
fn generate(dir: &Path, scenario: Scenario) -> io::Result<()> {
    std::fs::create_dir(dir)?;
    let mut iq = BufWriter::new(File::create_new(dir.join("File_L5.dat"))?);
    let signals: Vec<_> = (0..6).map(|k| Signal::new(k, scenario)).collect();
    let mut bytes = vec![0u8; 2 * MS * 100];
    for block in 0..scenario.seconds() * 10 {
        bytes
            .par_chunks_exact_mut(2 * MS)
            .enumerate()
            .for_each(|(k, out)| {
                let ms = block * 100 + k;
                let mut buf = vec![Z::default(); MS];
                for s in &signals {
                    s.add(ms, scenario.moving(), &mut buf);
                }
                for (x, p) in buf.iter().zip(out.as_chunks_mut::<2>().0) {
                    p[0] = (x.re * 12.).round() as i8 as u8;
                    p[1] = (x.im * 12.).round() as i8 as u8;
                }
            });
        iq.write_all(&bytes)?;
    }
    iq.flush()
}
fn relative(g: gnss_core::pvt::GpsTime) -> f64 {
    (i32::from(g.week) - W) as f64 * 604800. + g.sow
}

fn recording(path: &Path) -> io::Result<()> {
    let mut mt = std::collections::BTreeMap::new();
    let mut frames = 0;
    let mut epochs = 0;
    process(File::open(path)?, &AtomicBool::new(false), |e| {
        epochs += 1;
        assert!(e.solution.is_none() && e.velocity.is_none() && e.gps_time.is_none());
        assert!(e
            .channels
            .iter()
            .all(|r| !r.ephemeris && r.pseudorange_m.is_none()));
        for event in e.events {
            if let Event::Frame(f) = event {
                frames += 1;
                if f.message_type == 10 {
                    assert_eq!(&f.bits[51..54], &[0, 0, 1]);
                    *mt.entry(f.prn).or_insert(0) += 1;
                }
            }
        }
        Ok(())
    })?;
    println!(
        "recording epochs={epochs} frames={frames} MT10_001={mt:?} ranges=0 fixes=0 velocities=0"
    );
    assert_eq!((epochs, frames), (300, 54));
    assert_eq!(mt, [3, 10, 25, 26, 28, 32].map(|prn| (prn, 2)).into());
    Ok(())
}

fn report(label: &str, mut values: Vec<f64>) -> f64 {
    assert!(!values.is_empty() && values.iter().all(|x| x.is_finite()));
    values.sort_by(f64::total_cmp);
    let n = values.len();
    let rms = (values.iter().map(|x| x * x).sum::<f64>() / n as f64).sqrt();
    println!(
        "{label} n={n} rms={rms:.6} p95={:.6} max={:.6}",
        values[(95 * n).div_ceil(100) - 1],
        values[n - 1]
    );
    rms
}
fn verify(dir: &Path, scenario: Scenario, out: &Path) -> io::Result<()> {
    let moving = scenario.moving();
    let faults = scenario.faults();
    std::fs::create_dir(out)?;
    let file = |name: &str| File::create_new(out.join(name)).map(BufWriter::new);
    let mut epochs = file("truth.csv")?;
    let mut ranges = file("ranges.csv")?;
    let mut observables = file("observables.csv")?;
    writeln!(
        observables,
        "sample,prn,code_week,code_sow,pseudorange_m,doppler_hz,health,ephemeris,qualified,used"
    )?;
    writeln!(
        epochs,
        "sample,week,sow,x,y,z,vx,vy,vz,qualified,used,position_error_m,velocity_error_mps,time_error_ns,est_x,est_y,est_z,est_vx,est_vy,est_vz"
    )?;
    writeln!(
        ranges,
        "sample,prn,rho_m,clock_s,ion_m,trop_m,tgd_s,isc_q_s,q_delay_s,health,ephemeris,measured_m,clock_origin_m,range_error_m,code_week,code_sow"
    )?;
    let mut pos = vec![];
    let mut vel = vec![];
    let mut time = vec![];
    let mut errors = vec![];
    let mut doppler = vec![];
    let mut counts = std::collections::BTreeMap::new();
    let mut pages = std::collections::BTreeSet::new();
    let mut eligible = 0;
    let mut missed = 0;
    let mut false_fix = 0;
    let mut last = None;
    let mut split_week = false;
    let samples = process(
        File::open(dir.join("File_L5.dat"))?,
        &AtomicBool::new(false),
        |e| {
            let t = START + e.sample as f64 / FS;
            let (rx, v) = receiver(t, moving);
            let week = W - i32::from(t < 0.);
            let sow = t.rem_euclid(604800.);
            for ev in e.events {
                if let Event::Frame(f) = ev {
                    let start = (f.next_tow_s as i32 + 302400 - 6).rem_euclid(604800) - 302400;
                    assert_eq!(Sv::new(f.prn as usize - 1).page(start, faults), f.bits);
                    assert!(!faults || start != 30);
                    assert!(pages.insert((f.prn, start)));
                }
            }
            // The file clock has an arbitrary origin. Read its offset from
            // receiver_time, independently of the estimated WLS clock bias.
            let origin = e.receiver_time.map(|g| (relative(g) - t) * C);
            assert!(e.channels.iter().map(|r| r.prn).eq(1..=6));
            // Frame ends are integral seconds on the transmitter clock.
            // Publications at +40 ms precede the arriving frame edge, +240 ms
            // follow it even allowing for the last partial tracking block.
            // MT10 at 0 retires G01-03 until the next one finishes at 30.
            // Lost MT11 at 30 leaves the one ending at 12 valid only to 36.
            let tx = t - Sv::new(0).path(t, moving).i;
            let unhealthy = faults && (6.0..30.0).contains(&tx);
            let missing = faults && (36.0..60.0).contains(&tx);
            let ready = tx >= -6.0 && !missing;
            let expected = ready && !unhealthy;
            let mut n = 0;
            for r in &e.channels {
                let sv = Sv::new(r.prn as usize - 1);
                let d = sv.path(t, moving);
                let healthy = !(unhealthy && r.prn <= 3);
                let health = (tx >= -18.).then_some(healthy);
                let code = t - d.q;
                // The phase derivative uses the carrier path, including the opposite
                // ionospheric sign. Q5 group delay would bias the Doppler reference.
                let hz = RF
                    * (sv.path(t - 0.01, moving).carrier - sv.path(t + 0.01, moving).carrier)
                    / 0.02;
                doppler.push((r.doppler_hz - hz).abs());
                writeln!(
                    observables,
                    "{},{},{},{},{},{hz},{},{},{},{expected}",
                    e.sample,
                    r.prn,
                    W - i32::from(code < 0.),
                    code.rem_euclid(604800.),
                    d.q * C,
                    health.map(|h| h.to_string()).unwrap_or_default(),
                    ready && healthy,
                    ready && healthy
                )?;
                assert_eq!(r.health, health);
                assert_eq!(r.ephemeris, ready && healthy);
                assert_eq!(r.pseudorange_m.is_some(), ready && healthy);
                assert_eq!(r.code_time.is_some(), tx >= -18.);
                assert_eq!(
                    e.solution
                        .as_ref()
                        .is_some_and(|p| p.used_prns.contains(&r.prn)),
                    expected
                );
                assert_eq!(
                    e.velocity
                        .as_ref()
                        .is_some_and(|v| v.used_prns.contains(&r.prn)),
                    expected
                );
                if let Some(code) = r.code_time {
                    assert!(((relative(code) - t + d.q) * C).abs() < 2.0);
                }
                let err = r.pseudorange_m.map(|m| {
                    n += 1;
                    assert!(r.ephemeris && r.health == Some(true));
                    let x = m - origin.unwrap() - d.q * C;
                    errors.push(x.abs());
                    x
                });
                writeln!(
                    ranges,
                    "{},{},{},{},{},{},{},{},{},{:?},{},{},{},{},{},{}",
                    e.sample,
                    r.prn,
                    d.rho,
                    d.clock,
                    d.ion,
                    d.trop,
                    sv.tgd as f64 * 2f64.powi(-35),
                    sv.isc as f64 * 2f64.powi(-35),
                    d.q,
                    r.health,
                    r.ephemeris,
                    r.pseudorange_m.unwrap_or(f64::NAN),
                    origin.unwrap_or(f64::NAN),
                    err.unwrap_or(f64::NAN),
                    r.code_time.map_or(f64::NAN, |g| f64::from(g.week)),
                    r.code_time.map_or(f64::NAN, |g| g.sow)
                )?;
            }
            let used = e.solution.as_ref().map_or(0, |p| p.n_sats);
            if t >= 0. && tx < 0. {
                assert!(e
                    .channels
                    .iter()
                    .all(|r| i32::from(r.code_time.unwrap().week) == W - 1));
                assert_eq!(i32::from(e.gps_time.unwrap().week), W);
                split_week = true;
            }
            let state = (n, used, e.velocity.is_some());
            *counts.entry(state).or_insert(0) += 1;
            if last != Some(state) {
                println!("elapsed={:.3} qualified/used/velocity={state:?}", t - START);
                last = Some(state);
            }
            assert_eq!(used, if expected { 6 } else { 0 });
            assert_eq!(e.velocity.is_some(), expected);
            assert_eq!(e.gps_time.is_some(), expected);
            eligible += usize::from(expected);
            missed += usize::from(expected && used == 0);
            false_fix += usize::from(!expected && used > 0);
            let mut pe = f64::NAN;
            let mut ve = f64::NAN;
            let mut te = f64::NAN;
            let mut xyz = [f64::NAN; 3];
            let mut speed = [f64::NAN; 3];
            if let Some(p) = e.solution {
                xyz = p.ecef;
                pe = (V::from(p.ecef) - rx).norm();
                pos.push(pe);
                let g = e.gps_time.unwrap();
                assert_eq!(i32::from(g.week), week);
                te = (relative(g) - t) * 1e9;
                time.push(te.abs());
            }
            if let Some(p) = e.velocity {
                speed = p.ecef_velocity_mps;
                ve = (V::from(p.ecef_velocity_mps) - v).norm();
                vel.push(ve);
            }
            writeln!(
                epochs,
                "{},{week},{sow},{},{},{},{},{},{},{n},{used},{pe},{ve},{te},{},{},{},{},{},{}",
                e.sample,
                rx.x,
                rx.y,
                rx.z,
                v.x,
                v.y,
                v.z,
                xyz[0],
                xyz[1],
                xyz[2],
                speed[0],
                speed[1],
                speed[2]
            )?;
            Ok(())
        },
    )?;
    epochs.flush()?;
    ranges.flush()?;
    observables.flush()?;
    println!(
        "samples={samples} frames={} counts={counts:?} eligible={eligible} missed={missed} false_fix={false_fix}",
        pages.len()
    );
    // The initial partial page and the faulted MT11 cannot be decoded.
    assert_eq!(
        pages.len(),
        6 * (scenario.seconds() / 6 - 1 - usize::from(faults))
    );
    assert!(split_week);
    let r = report("range_m", errors);
    let hz = report("doppler_hz", doppler);
    let p = report("position_m", pos);
    let nv = vel.len();
    let v = report("velocity_mps", vel);
    let dt = report("time_ns", time);
    assert_eq!(samples, scenario.seconds() as u64 * 30690000);
    // Ideal strong-signal regression limits, not field accuracy claims.
    assert!(r < 1. && p < 1. && v < 0.2 && dt < 5. && hz < 0.2);
    assert_eq!((missed, false_fix, nv), (0, 0, eligible));
    Ok(())
}
fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().unwrap();
    let dst = args.next().unwrap();
    let dir = Path::new(&dst);
    let mode = mode.to_str().unwrap();
    if mode == "recording" {
        return recording(dir);
    }
    let scenario = match mode.strip_prefix("check-").unwrap_or(mode) {
        "static" => Scenario::Static,
        "dynamic" => Scenario::Dynamic,
        "sustained" => Scenario::Sustained,
        _ => panic!("unknown mode"),
    };
    let out = if mode.starts_with("check-") {
        args.next().expect("new results directory").into()
    } else {
        generate(dir, scenario)?;
        dir.join("validation")
    };
    verify(dir, scenario, &out)
}

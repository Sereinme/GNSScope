use super::{Bdt, Subframe, WEEK};
use crate::{
    nav::{Ephemeris, IonoParams},
    pvt::{satpos::b1i_position, SatPos},
    signal::SignalKey,
};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orbit {
    Meo,
    Igso,
    Geo,
}

impl Orbit {
    pub(super) fn from_b1i(d2: bool, sqrt_a: f64) -> Option<Self> {
        match (d2, sqrt_a) {
            (true, 6200.0..=6700.0) => Some(Self::Geo),
            (false, 6200.0..=6700.0) => Some(Self::Igso),
            (false, 4900.0..=5500.0) => Some(Self::Meo),
            _ => None,
        }
    }
}

/// A complete B1I broadcast. The internal Kepler elements are in BDT. Do not
/// expose them to GPS-only callers or silently reinterpret a Cxx as a Gxx.
#[derive(Clone, Debug)]
pub struct Broadcast {
    key: SignalKey,
    orbit: Orbit,
    sent: Bdt,
    reference: Bdt,
    elements: Ephemeris,
    tgd2: f64,
    iono: IonoParams,
}

fn signed(value: u64, width: usize, exponent: i32) -> f64 {
    let shift = 64 - width;
    ((value << shift) as i64 >> shift) as f64 * 2f64.powi(exponent)
}

impl Subframe {
    fn s(&self, first: usize, width: usize, exp: i32) -> f64 {
        signed(self.u(first, width), width, exp)
    }
}

fn d1(p: &[Subframe]) -> Ephemeris {
    let (a, b, c) = (&p[0], &p[1], &p[2]);
    Ephemeris {
        sv_health: a.u(42, 1) as u8,
        iodc: a.u(43, 5) as u16,
        sv_accuracy: a.u(48, 4) as u8,
        week_number: a.u(60, 13) as u16,
        toc: a.u(73, 17) as f64 * 8.,
        tgd: a.s(98, 10, 0) * 1e-10,
        af2: a.s(214, 11, -66),
        af0: a.s(225, 24, -33),
        af1: a.s(257, 22, -50),
        iode: a.u(287, 5) as u8,
        delta_n: b.s(42, 16, -43) * PI,
        cuc: b.s(66, 18, -31),
        m0: b.s(92, 32, -31) * PI,
        eccentricity: b.u(132, 32) as f64 * 2f64.powi(-33),
        cus: b.s(180, 18, -31),
        crc: b.s(198, 18, -6),
        crs: b.s(224, 18, -6),
        sqrt_a: b.u(250, 32) as f64 * 2f64.powi(-19),
        toe: ((b.u(290, 2) << 15) | c.u(42, 15)) as f64 * 8.,
        i0: c.s(65, 32, -31) * PI,
        cic: c.s(105, 18, -31),
        omega_dot: c.s(131, 24, -43) * PI,
        cis: c.s(163, 18, -31),
        i_dot: c.s(189, 14, -43) * PI,
        omega0: c.s(211, 32, -31) * PI,
        omega: c.s(251, 32, -31) * PI,
        ..Default::default()
    }
}

fn d2(p: &[Subframe]) -> Ephemeris {
    // D2 pages 3–10 carry several signed fields across page boundaries.
    // Join raw fragments before sign extension. Eccentricity is unsigned.
    let join = |page: usize, pos: usize, hi: usize, lo: usize| {
        (p[page - 1].u(pos, hi) << lo) | p[page].u(46, lo)
    };
    let a = &p[0];
    Ephemeris {
        sv_health: a.u(46, 1) as u8,
        iodc: a.u(47, 5) as u16,
        sv_accuracy: a.u(60, 4) as u8,
        week_number: a.u(64, 13) as u16,
        toc: a.u(77, 17) as f64 * 8.,
        tgd: a.s(102, 10, 0) * 1e-10,
        af0: p[2].s(100, 24, -33),
        af1: signed(join(3, 132, 4, 18), 22, -50),
        af2: p[3].s(72, 11, -66),
        iode: p[3].u(91, 5) as u8,
        delta_n: p[3].s(96, 16, -43) * PI,
        cuc: signed(join(4, 120, 14, 4), 18, -31),
        m0: p[4].s(50, 32, -31) * PI,
        cus: p[4].s(98, 18, -31),
        eccentricity: join(5, 124, 10, 22) as f64 * 2f64.powi(-33),
        sqrt_a: p[5].u(76, 32) as f64 * 2f64.powi(-19),
        cic: signed(join(6, 124, 10, 8), 18, -31),
        cis: p[6].s(62, 18, -31),
        toe: p[6].u(80, 17) as f64 * 8.,
        i0: signed(join(7, 105, 21, 11), 32, -31) * PI,
        crc: p[7].s(65, 18, -6),
        crs: p[7].s(91, 18, -6),
        omega_dot: signed(join(8, 109, 19, 5), 24, -43) * PI,
        omega0: p[8].s(51, 32, -31) * PI,
        omega: signed(join(9, 99, 27, 5), 32, -31) * PI,
        i_dot: p[9].s(51, 14, -43) * PI,
        ..Default::default()
    }
}

impl Broadcast {
    /// D1 subframes 1–3 or D2 subframe 1 pages 1–10, in order. Retain
    /// unhealthy sets for diagnostics. Only `position` admits ranging data.
    pub fn from_frames(frames: &[Subframe]) -> Option<Self> {
        let a = frames.first()?;
        let geo = a.d2();
        if frames.len() != if geo { 10 } else { 3 } {
            return None;
        }
        for (i, frame) in frames.iter().enumerate() {
            let step = if geo { 3 } else { 6 };
            let number = if geo { frame.page()? } else { frame.id() };
            if a.key != frame.key
                || i + 1 != usize::from(number)
                || frame.sow() != (a.sow() + step * i as u32) % WEEK
            {
                return None;
            }
        }
        let e = if geo { d2(frames) } else { d1(frames) };
        if e.toc != e.toe || e.toe >= f64::from(WEEK) || e.eccentricity >= 0.1 {
            return None;
        }
        let orbit = Orbit::from_b1i(geo, e.sqrt_a)?;
        let sent = Bdt {
            week: e.week_number,
            sow: f64::from(a.sow()),
        };
        let week = f64::from(WEEK);
        let age = (sent.sow - e.toe + week / 2.).rem_euclid(week) - week / 2.;
        if age.abs() > 7200. {
            return None;
        }
        let reference = sent.offset(-age)?;
        let tgd2 = a.s(if geo { 120 } else { 108 }, 10, 0) * 1e-10;
        // The eight coefficients occupy consecutive data bits in D1 SF1
        // and D2 SF1 page 2. Parity is skipped by Subframe::u.
        let raw = if geo {
            frames[1].u(46, 64)
        } else {
            a.u(126, 64)
        };
        let coefficient = |i: usize, exp| signed((raw >> (56 - 8 * i)) & 255, 8, exp);
        let iono = IonoParams {
            alpha: [
                coefficient(0, -30),
                coefficient(1, -27),
                coefficient(2, -24),
                coefficient(3, -24),
            ],
            beta: [
                coefficient(4, 11),
                coefficient(5, 14),
                coefficient(6, 16),
                coefficient(7, 16),
            ],
            valid: raw != 0,
        };
        Some(Self {
            key: a.key,
            orbit,
            sent,
            reference,
            elements: e,
            tgd2,
            iono,
        })
    }

    pub fn key(&self) -> SignalKey {
        self.key
    }
    pub fn orbit(&self) -> Orbit {
        self.orbit
    }
    pub fn sent(&self) -> Bdt {
        self.sent
    }
    pub fn reference(&self) -> Bdt {
        self.reference
    }
    pub fn sat_h1(&self) -> bool {
        self.elements.sv_health != 0
    }
    pub fn ura_index(&self) -> u8 {
        self.elements.sv_accuracy
    }
    pub fn aodc(&self) -> u8 {
        self.elements.iodc as u8
    }
    pub fn aode(&self) -> u8 {
        self.elements.iode
    }
    pub fn group_delays_s(&self) -> [f64; 2] {
        [self.elements.tgd, self.tgd2]
    }
    pub fn ionosphere(&self) -> &IonoParams {
        &self.iono
    }

    /// ECEF metres and B1I clock seconds, including relativity and -TGD1.
    /// Compare full epochs to prevent silently reusing an adjacent week's data.
    pub fn position(&self, t: Bdt) -> Option<SatPos> {
        if self.sat_h1()
            || self.ura_index() == 15
            || !t.valid()
            || t.difference(self.reference).abs() > 7200.
        {
            return None;
        }
        Some(b1i_position(
            &self.elements,
            t.sow,
            self.orbit == Orbit::Geo,
        ))
    }
}

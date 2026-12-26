use super::{Broadcast, Ephemeris, GpsTime, IonoParams, SignalKey};
use std::f64::consts::PI;

// Offsets within each decoded subframe, zero-based, MSB first.
struct Bits<'a>(&'a [u8]);

impl Bits<'_> {
    fn u(&self, start: usize, len: usize) -> u64 {
        self.0[start..start + len]
            .iter()
            .fold(0, |v, &x| (v << 1) | u64::from(x))
    }
    fn s(&self, start: usize, len: usize, exp: i32) -> f64 {
        let shift = 64 - len;
        ((self.u(start, len) << shift) as i64 >> shift) as f64 * 2f64.powi(exp)
    }
    fn bias(&self, start: usize) -> Option<f64> {
        (self.u(start, 13) != 4096).then(|| self.s(start, 13, -35))
    }
}

pub(super) fn decode(
    key: SignalKey,
    toi: u16,
    sf2: &[u8; 600],
    sf3: &[u8; 274],
) -> Option<Broadcast> {
    let a = Bits(sf2);
    let b = Bits(sf3);
    let itow = a.u(13, 8) as u8;
    if itow >= 84 || toi >= 400 || b.u(0, 8) != u64::from(key.prn()) {
        return None;
    }
    // ITOW locates this two-hour interval. TOI names the *next* frame,
    // including TOI zero on the final 18 seconds of an interval.
    let start = GpsTime {
        week: a.u(0, 13) as u16,
        sow: f64::from(itow) * 7200. + f64::from((toi + 399) % 400) * 18.,
    };
    let toe = a.u(38, 11) as f64 * 300.;
    let tgd_s = a.bias(526);
    let elements = Ephemeris {
        prn: key.prn(),
        week_number: start.week,
        tow: start.sow as u32 / 6,
        toe,
        toc: toe,
        sv_health: sf2[32],
        sv_accuracy: a.u(33, 5) as u8,
        sqrt_a: (26_559_710. + a.s(49, 26, -9)).sqrt(),
        delta_n: PI * a.s(100, 17, -44),
        m0: PI * a.s(140, 33, -32),
        eccentricity: a.u(173, 33) as f64 * 2f64.powi(-34),
        omega: PI * a.s(206, 33, -32),
        omega0: PI * a.s(239, 33, -32),
        i0: PI * a.s(272, 33, -32),
        omega_dot: PI * (-2.6e-9 + a.s(305, 17, -44)),
        i_dot: PI * a.s(322, 15, -44),
        cis: a.s(337, 16, -30),
        cic: a.s(353, 16, -30),
        crs: a.s(369, 24, -8),
        crc: a.s(393, 24, -8),
        cus: a.s(417, 21, -30),
        cuc: a.s(438, 21, -30),
        af0: a.s(470, 26, -35),
        af1: a.s(496, 20, -48),
        af2: a.s(516, 10, -60),
        tgd: tgd_s.unwrap_or_default(),
        ..Default::default()
    };
    let page = b.u(8, 6) as u8;
    let iono = (page == 1 && b.u(112, 64) != 0).then(|| IonoParams {
        alpha: [
            b.s(112, 8, -30),
            b.s(120, 8, -27),
            b.s(128, 8, -24),
            b.s(136, 8, -24),
        ],
        beta: [
            b.s(144, 8, 11),
            b.s(152, 8, 14),
            b.s(160, 8, 16),
            b.s(168, 8, 16),
        ],
        valid: true,
    });
    Some(Broadcast {
        key,
        start,
        toi,
        itow,
        page,
        unhealthy: sf2[32] != 0,
        ura_ed: a.s(33, 5, 0) as i8,
        ura_ned0: a.s(459, 5, 0) as i8,
        integrity: sf2[565] != 0,
        top_s: a.u(21, 11) as u32 * 300,
        wn_op: a.u(566, 8) as u8,
        tgd_s,
        isc_l1cp_s: a.bias(539),
        isc_l1cd_s: a.bias(552),
        iono,
        elements,
        a_dot: a.s(75, 25, -21),
        delta_n_dot: PI * a.s(117, 23, -57),
    })
}

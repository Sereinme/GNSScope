use super::{CnavEphemeris, Ephemeris, Frame, IonoParams, L5HealthPolicy, Link, WEEK};
use std::f64::consts::PI;

/// One-based, inclusive MSB positions as printed in Figures 30-1 to 30-3.
pub(super) struct Fields<'a>(pub(super) &'a [u8; 300]);

impl Fields<'_> {
    pub(super) fn u(&self, first: usize, width: usize) -> u64 {
        self.0[first - 1..first - 1 + width]
            .iter()
            .fold(0, |v, &b| (v << 1) | u64::from(b))
    }

    fn signed(&self, first: usize, width: usize, exponent: i32) -> f64 {
        let shift = 64 - width;
        let raw = (self.u(first, width) << shift) as i64 >> shift;
        raw as f64 * 2f64.powi(exponent)
    }

    fn time(&self, first: usize) -> u32 {
        self.u(first, 11) as u32 * 300
    }
}

#[derive(Clone, Debug)]
struct Page {
    frame: Frame,
    received: u64,
}

impl Page {
    fn fields(&self) -> Fields<'_> {
        Fields(&self.frame.bits)
    }
    fn fresh(&self, now: u64, messages: u64) -> bool {
        now - self.received <= messages * super::SYMBOLS
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Pages {
    orbit1: Option<Page>,
    orbit2: Option<Page>,
    clock: Option<Page>,
    corrections: Option<Page>,
    toe: Option<u32>,
    top: Option<u32>,
    // Independent of CEI cutovers. Time at the beginning of a known MT10.
    week_anchor: Option<(u64, u16, u32)>,
}

fn start(frame: &Frame, link: Link) -> u32 {
    (frame.next_tow_s + WEEK - link.seconds()) % WEEK
}

fn time_difference(t: u32, reference: u32) -> i32 {
    ((t + WEEK + WEEK / 2 - reference) % WEEK) as i32 - (WEEK / 2) as i32
}

impl Pages {
    pub(super) fn invalidate(&mut self) {
        *self = Self {
            week_anchor: self.week_anchor,
            ..Self::default()
        };
    }

    pub(super) fn accept(
        &mut self,
        frame: &Frame,
        now: u64,
        link: Link,
        l5_policy: L5HealthPolicy,
    ) -> bool {
        let r = Fields(&frame.bits);
        let (toe, top) = match frame.message_type {
            10 => {
                let admitted = match link {
                    Link::L2Cm => r.u(53, 1) == 0,
                    Link::L5I => frame
                        .mt10_health()
                        .is_some_and(|(l5, l1)| l5_policy.admits(Some(l5), Some(l1))),
                };
                if !admitted || r.u(66, 5) == 16 || r.u(206, 33) as f64 * 2f64.powi(-34) > 0.03 {
                    return false;
                }
                (r.time(71), Some(r.time(55)))
            }
            11 => (r.time(39), None),
            30..=37 => {
                if r.u(50, 5) == 16 {
                    return false;
                }
                (r.time(61), Some(r.time(39)))
            }
            _ => return true,
        };
        let t = start(frame, link);
        // Check the three-hour fit around the nominal midpoint. A negative
        // offset of toe at upload can move the actual midpoint later (§30.3.4.5).
        if toe >= WEEK
            || top.is_some_and(|x| x >= WEEK)
            || !(-5400..5400).contains(&time_difference(t, toe))
        {
            return false;
        }
        if frame.message_type == 10 {
            let week = r.u(39, 13) as u16;
            if let Some((at, wn, tow)) = self.week_anchor {
                let rollovers = (u64::from(tow) + (now - at) / link.rate()) / u64::from(WEEK);
                if (u64::from(wn) + rollovers) % 8192 != u64::from(week) {
                    return false;
                }
            }
            self.week_anchor = Some((now, week, t));
        }
        // A change in any common issue field retires the previous set, even
        // if its components would otherwise still pass the age limits.
        if self.toe.is_some_and(|old| old != toe) || self.top.zip(top).is_some_and(|(a, b)| a != b)
        {
            self.invalidate();
        }
        self.toe = Some(toe);
        self.top = top.or(self.top);
        let page = Page {
            frame: frame.clone(),
            received: now,
        };
        match frame.message_type {
            10 => self.orbit1 = Some(page),
            11 => self.orbit2 = Some(page),
            30 => {
                self.corrections = Some(page.clone());
                self.clock = Some(page);
            }
            _ => self.clock = Some(page),
        }
        true
    }

    pub(super) fn solution(&self, now: u64, link: Link) -> Option<CnavEphemeris> {
        let first = self.orbit1.as_ref()?;
        let second = self.orbit2.as_ref()?;
        let clock = self.clock.as_ref()?;
        let corrections = self.corrections.as_ref()?;
        // Conservative reception-age limits from Table 30-XII. Count even
        // erased symbols so repeated CRC failures cannot keep old data alive.
        // Both links use four message periods and 24 periods respectively
        // (705J Table 20-XII: 24 s and 144 s).
        if ![first, second, clock].iter().all(|p| p.fresh(now, 4)) || !corrections.fresh(now, 24) {
            return None;
        }
        let a = first.fields();
        let b = second.fields();
        let c = clock.fields();
        let d = corrections.fields();
        let toe = self.toe?;
        let t = (first.frame.next_tow_s + ((now - first.received) / link.rate()) as u32) % WEEK;
        let start = |frame: &Frame| start(frame, link);
        let isc = |bit| (d.u(bit, 13) != 4096).then(|| d.signed(bit, 13, -35));
        if link == Link::L5I && (d.u(128, 13) == 4096 || isc(180).is_none()) {
            return None;
        }
        if time_difference(t, toe) >= 5400 {
            return None;
        }
        // Resolve the 8-bit WNop nearest to MT10's 13-bit week. Compare
        // against MT30 transmission, including a possible Sunday between pages.
        let week = a.u(39, 13) as u16;
        let op_weeks = (week as u8).wrapping_sub(d.u(257, 8) as u8) as i8;
        let op_age = i64::from(op_weeks) * i64::from(WEEK) + i64::from(start(&first.frame))
            - i64::from(self.top?)
            + i64::from(time_difference(
                start(&corrections.frame),
                start(&first.frame),
            ));
        if op_age < 0 {
            return None;
        }
        let eph = Ephemeris {
            prn: first.frame.prn,
            week_number: week,
            toe: f64::from(toe),
            toc: f64::from(toe),
            tow: start(&first.frame) / 6,
            sqrt_a: (26_559_710.0 + a.signed(82, 26, -9)).sqrt(),
            delta_n: PI * a.signed(133, 17, -44),
            m0: PI * a.signed(173, 33, -32),
            eccentricity: a.u(206, 33) as f64 * 2f64.powi(-34),
            omega: PI * a.signed(239, 33, -32),
            omega0: PI * b.signed(50, 33, -32),
            i0: PI * b.signed(83, 33, -32),
            omega_dot: PI * (-2.6e-9 + b.signed(116, 17, -44)),
            i_dot: PI * b.signed(133, 15, -44),
            cis: b.signed(148, 16, -30),
            cic: b.signed(164, 16, -30),
            crs: b.signed(180, 24, -8),
            crc: b.signed(204, 24, -8),
            cus: b.signed(228, 21, -30),
            cuc: b.signed(249, 21, -30),
            af0: c.signed(72, 26, -35),
            af1: c.signed(98, 20, -48),
            af2: c.signed(118, 10, -60),
            tgd: d.signed(128, 13, -35),
            sv_accuracy: a.u(66, 5) as u8,
            ..Ephemeris::default()
        };
        Some(CnavEphemeris {
            eph,
            a_dot: a.signed(108, 25, -21),
            delta_n_dot: PI * a.signed(150, 23, -57),
            isc_l2c: d.signed(154, 13, -35),
            isc_l5i: isc(167),
            isc_l5q: isc(180),
            iono: IonoParams {
                alpha: [
                    d.signed(193, 8, -30),
                    d.signed(201, 8, -27),
                    d.signed(209, 8, -24),
                    d.signed(217, 8, -24),
                ],
                beta: [
                    d.signed(225, 8, 11),
                    d.signed(233, 8, 14),
                    d.signed(241, 8, 16),
                    d.signed(249, 8, 16),
                ],
                valid: true,
            },
        })
    }
}

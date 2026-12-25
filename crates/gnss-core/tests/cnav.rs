//! G28 messages from scripts/s1_cnav.py, packed MSB first including CRC.
use gnss_core::nav::cnav::{Decoder, Frame};
use std::path::Path;

const G28: [&str; 4] = [
    "8b70a25cd13064c06cca0074002002ac12e2bfff7f86310c29e00214f763eb6a7c0a042fb58",
    "8b70b25ce0ca38fc228389ce0aa9a08ff0cbbff600039ffb83601523002e3effc0f805d1474",
    "8b71e25cf0c075732991abd2805e2801ec0ffa0337fcdfe90b03fffe2e06fef883000736215",
    "8b72125d00c075732991abd2805e2800006800700249c009833c4b89000000000000099cb57",
];

fn bits(index: usize) -> [u8; 300] {
    std::array::from_fn(|i| {
        let digit = G28[index].as_bytes()[i / 4] as char;
        (digit.to_digit(16).unwrap() as u8 >> (3 - i % 4)) & 1
    })
}

fn set(msg: &mut [u8; 300], first: usize, width: usize, x: u32) {
    for i in 0..width {
        msg[first - 1 + i] = ((u64::from(x) >> (width - 1 - i)) & 1) as u8;
    }
}

fn modified(index: usize, edits: &[(usize, usize, u32)]) -> [u8; 300] {
    let mut msg = bits(index);
    for &(first, width, x) in edits {
        set(&mut msg, first, width, x);
    }
    let mut crc = 0u32;
    for &bit in &msg[..276] {
        let feedback = (crc >> 23) ^ u32::from(bit);
        crc = (crc << 1) & 0xffffff;
        if feedback != 0 {
            crc ^= 0x864cfb;
        }
    }
    set(&mut msg, 277, 24, crc);
    msg
}

// Independent transmit shift register, newest bit at LSB. No tail or reset.
struct Stream {
    period: f64,
    decoder: Decoder,
    reg: u8,
    sample: f64,
}
impl Stream {
    fn new() -> Self {
        Self {
            decoder: Decoder::new(28),
            reg: 37,
            period: 204600.,
            sample: 11.25,
        }
    }
    fn send(&mut self, msg: [u8; 300], sign: f64, weak: bool) -> Option<Frame> {
        let start = self.sample;
        let mut result = None;
        for (i, bit) in msg.into_iter().enumerate() {
            self.reg = (self.reg << 1) | bit;
            for mask in [0o117, 0o155] {
                let symbol = (self.reg & mask).count_ones() & 1;
                let soft = if weak && (90..94).contains(&i) {
                    -0.001
                } else {
                    1.0
                };
                if let Some(frame) = self
                    .decoder
                    .push(self.sample, sign * soft * (2.0 * f64::from(symbol) - 1.0))
                {
                    assert_eq!(frame.start_sample, start);
                    assert_eq!(frame.bits, msg);
                    assert!(result.replace(frame).is_none());
                }
                self.sample += self.period;
            }
        }
        result
    }
    fn clean(&mut self, msg: [u8; 300]) -> Option<Frame> {
        self.send(msg, 1.0, false)
    }
}

#[test]
fn g28_soft_symbols_and_si_fields() {
    for sign in [-1.0, 1.0] {
        for skip in [false, true] {
            let mut s = Stream::new();
            if skip {
                s.decoder.push(0.0, 0.3);
            }
            for (i, mt) in [10, 11, 30, 33].into_iter().enumerate() {
                let f = s.send(bits(i), sign, true).unwrap();
                assert_eq!(
                    (f.prn, f.message_type, f.next_tow_s),
                    (28, mt, 116124 + 12 * i as u32)
                );
                assert_eq!(s.decoder.ephemeris().is_some(), i >= 2);
            }
            let p = s.decoder.ephemeris().unwrap();
            let e = p.eph;
            assert_eq!(
                (e.prn, e.week_number, e.toe, e.toc),
                (28, 2435, 121200.0, 121200.0)
            );
            assert!(!e.week_number_is_truncated && p.iono.valid);
            // Independent round4/reference/ephemeris.json, G28.
            for (actual, expected) in [
                (e.sqrt_a.powi(2), 26560174.001953125),
                (p.a_dot, 0.005218982696533203),
                (e.delta_n, 4.221425839330623e-9),
                (p.delta_n_dot, -4.481911019941102e-14),
                (e.m0, 2.431432434303292),
                (e.eccentricity, 0.000508276280015707),
                (e.omega, -0.12630211712728628),
                (e.omega0, 2.7972398179348517),
                (e.i0, 0.9625889172692905),
                (e.i_dot, 2.90904974502711e-10),
                (e.omega_dot, -7.75687376840669e-9),
                (e.cis, -7.450580596923828e-8),
                (e.cic, 2.60770320892334e-8),
                (e.crs, -35.89453125),
                (e.crc, 169.09375),
                (e.cus, 1.1024996638298035e-5),
                (e.cuc, -1.8784776329994202e-6),
                (e.af0, -0.00042087104520760477),
                (e.af1, 1.070432631422591e-11),
                (e.tgd, -9.313225746154785e-9),
                (p.isc_l2c, 5.966285243630409e-9),
            ] {
                assert!(
                    (actual - expected).abs() <= expected.abs() * 1e-14,
                    "{actual} vs {expected}"
                );
            }
            assert_eq!(
                p.iono.alpha,
                [
                    1.0244548320770264e-8,
                    2.2351741790771484e-8,
                    -5.960464477539063e-8,
                    -1.1920928955078125e-7
                ]
            );
            assert_eq!(p.iono.beta, [94208., 98304., -131072., -524288.]);
        }
    }
}

#[test]
fn rejects_invalid_headers_health_or_fit_even_with_valid_crc() {
    for edit in [
        (1, 8, 0),
        (9, 6, 27),
        (38, 1, 1),
        (53, 1, 1),
        (21, 17, 100800),
        (21, 17, 19353),
        (55, 11, 2016),
        (71, 11, 10),
        (206, 33, u32::MAX),
    ] {
        assert!(
            Stream::new().clean(modified(0, &[edit])).is_none(),
            "{edit:?}"
        );
    }
    let mut s = Stream::new();
    s.clean(bits(0)).unwrap();
    let mut bad = bits(1);
    bad[210] ^= 1;
    assert!(s.clean(bad).is_none());
    s.clean(bits(2)).unwrap();
    assert!(s.decoder.ephemeris().is_none());
    assert!(s.clean(bits(2)).is_none()); // duplicate TOW
}

#[test]
fn issue_mismatch_future_propagation_and_alert_retire_solution() {
    for edit in [(61, 11, 403), (39, 11, 383), (257, 8, 132)] {
        let mut s = Stream::new();
        s.clean(bits(0)).unwrap();
        s.clean(bits(1)).unwrap();
        s.clean(modified(2, &[edit]));
        assert!(s.decoder.ephemeris().is_none());
    }
    for edit in [
        (9, 6, 29),
        (38, 1, 1),
        (21, 17, 19362),
        (53, 1, 1),
        (39, 13, 2434),
    ] {
        let mut s = Stream::new();
        for i in 0..3 {
            s.clean(bits(i)).unwrap();
        }
        assert!(s.decoder.ephemeris().is_some());
        assert!(s.clean(modified(0, &[(21, 17, 19360), edit])).is_none());
        assert!(s.decoder.ephemeris().is_none());
    }
}

#[test]
fn common_clock_refresh_preserves_mt30_then_expires_without_frames() {
    for mt in 30..=37 {
        let mut s = Stream::new();
        for i in 0..3 {
            s.clean(bits(i)).unwrap();
        }
        s.clean(modified(
            if mt == 30 { 2 } else { 3 },
            &[(15, 6, mt), (21, 17, 19360), (118, 10, 1023)],
        ))
        .unwrap();
        let p = s.decoder.ephemeris().unwrap();
        assert_eq!(p.eph.af2, -2f64.powi(-60));
        assert_eq!(p.isc_l2c, 5.966285243630409e-9);
        for i in 0..601 {
            s.decoder.push(s.sample + i as f64, 0.0);
        }
        assert!(s.decoder.ephemeris().is_none());
    }
}

#[test]
fn clock_refresh_cannot_extend_old_iono_or_hide_an_orbit_cutover() {
    let mut s = Stream::new();
    for i in 0..3 {
        s.clean(bits(i)).unwrap();
    }
    for n in 3..=26 {
        let index = [0, 1, 3][n % 3];
        s.clean(modified(index, &[(21, 17, 19354 + 2 * n as u32)]))
            .unwrap();
        assert!(s.decoder.ephemeris().is_some());
    }
    s.clean(modified(0, &[(21, 17, 19408)])).unwrap();
    assert!(s.decoder.ephemeris().is_none());
    s.clean(modified(2, &[(21, 17, 19410)])).unwrap();
    assert!(s.decoder.ephemeris().is_some());
    s.clean(modified(1, &[(21, 17, 19412), (39, 11, 403)]))
        .unwrap();
    assert!(s.decoder.ephemeris().is_none());
}

#[test]
fn sunday_and_13_bit_rollover() {
    let mut s = Stream::new();
    s.clean(modified(
        0,
        &[(21, 17, 0), (39, 13, 8191), (71, 11, 0), (55, 11, 2010)],
    ))
    .unwrap();
    s.clean(modified(1, &[(21, 17, 2), (39, 11, 0)])).unwrap();
    s.clean(modified(
        2,
        &[(21, 17, 4), (61, 11, 0), (39, 11, 2010), (257, 8, 255)],
    ))
    .unwrap();
    assert!(s.decoder.ephemeris().is_some());
    s.clean(modified(
        0,
        &[(21, 17, 6), (39, 13, 0), (71, 11, 0), (55, 11, 2010)],
    ))
    .unwrap();
    assert_eq!(s.decoder.ephemeris().unwrap().eph.week_number, 0);
}

#[test]
fn l5_week_health_polarity_and_expiry() {
    use gnss_core::nav::cnav::Link;
    for sign in [-1., 1.] {
        let mut s = Stream::new();
        s.decoder = Decoder::for_link(28, Link::L5I);
        s.period = 306900.;
        let mt10 = |tow, week, health| {
            modified(
                0,
                &[
                    (21, 17, tow),
                    (39, 13, week),
                    (52, 3, health),
                    (71, 11, 0),
                    (55, 11, 2010),
                ],
            )
        };
        for msg in [
            mt10(0, 8191, 2),
            modified(1, &[(21, 17, 1), (39, 11, 0)]),
            modified(
                2,
                &[
                    (21, 17, 2),
                    (61, 11, 0),
                    (39, 11, 2010),
                    (257, 8, 255),
                    (167, 13, 3),
                    (180, 13, 8190),
                ],
            ),
        ] {
            s.send(msg, sign, true).unwrap();
        }
        let e = s.decoder.ephemeris().unwrap();
        assert_eq!(e.eph.tow, 100799);
        assert_eq!(e.isc_l5i, Some(3. * 2f64.powi(-35)));
        assert_eq!(e.isc_l5q, Some(-2. * 2f64.powi(-35)));
        s.send(mt10(3, 0, 2), sign, false).unwrap();
        assert_eq!(s.decoder.ephemeris().unwrap().eph.week_number, 0);
        s.send(mt10(4, 0, 1), sign, false).unwrap();
        assert!(s.decoder.ephemeris().is_none());
        s.decoder.push(f64::NAN, 0.);
        for (i, msg) in [
            mt10(0, 8191, 0),
            modified(1, &[(21, 17, 1), (39, 11, 0)]),
            modified(
                2,
                &[(21, 17, 2), (61, 11, 0), (39, 11, 2010), (257, 8, 255)],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            s.send(msg, sign, false).unwrap();
            assert_eq!(s.decoder.ephemeris().is_some(), i == 2);
        }
        for _ in 0..1200 {
            s.decoder.push(s.sample, 0.);
            s.sample += 306900.;
        }
        assert!(s.decoder.ephemeris().is_some());
        s.decoder.push(s.sample, 0.);
        assert!(s.decoder.ephemeris().is_none());
    }
}

#[test]
fn l5_policy_uses_only_the_selected_mt10_flag_and_preserves_broadcasts() {
    use gnss_core::l5::HealthPolicy::{L1Reference, Research, Strict};
    for policy in [Strict, Research, L1Reference] {
        assert!(!policy.admits(None, Some(true)));
        for mask in 0..8 {
            let mut s = Stream {
                decoder: Decoder::for_l5(28, policy),
                period: 306900.,
                ..Stream::new()
            };
            let mt10 = |tow, flag| modified(0, &[(21, 17, tow), (52, 3, flag)]);
            let page = s.clean(mt10(19354, mask)).unwrap();
            assert_eq!(page.mt10_health(), Some((mask & 1 == 0, mask & 4 == 0)));
            for i in [1, 2] {
                let page = s.clean(modified(i, &[(21, 17, 19354 + i as u32)])).unwrap();
                assert!(page.mt10_health().is_none());
            }
            let pass = match policy {
                Strict => mask & 1 == 0,
                L1Reference => mask & 4 == 0,
                Research => true,
            };
            assert_eq!(
                s.decoder.ephemeris().is_some(),
                pass,
                "{policy:?} {mask:03b}"
            );
            s.clean(mt10(19357, 7)).unwrap();
            assert_eq!(s.decoder.ephemeris().is_some(), policy == Research);
            // A rejected page retires the whole set. Later health alone cannot restore it.
            s.clean(mt10(19358, 0)).unwrap();
            assert_eq!(s.decoder.ephemeris().is_some(), policy == Research);
        }
    }
}

#[test]
fn research_policies_require_current_valid_navigation_after_reset() {
    use gnss_core::l5::HealthPolicy::{L1Reference, Research};
    for policy in [Research, L1Reference] {
        let mut s = Stream {
            decoder: Decoder::for_l5(28, policy),
            period: 306900.,
            ..Stream::new()
        };
        for bad in [
            None,
            Some((0, 66, 5, 16)),
            Some((0, 38, 1, 1)),
            Some((1, 39, 11, 403)),
            Some((2, 128, 13, 4096)),
            Some((2, 180, 13, 4096)),
            Some((2, 50, 5, 16)),
            Some((1, 21, 17, 19357)),
            Some((0, 9, 6, 27)),
            Some((0, 277, 1, 1)),
        ] {
            s.decoder.push(f64::NAN, 0.);
            assert!(s.decoder.ephemeris().is_none());
            for i in 0..3 {
                let mut edits = vec![(21, 17, 19354 + i as u32)];
                if i == 0 {
                    edits.push((52, 3, 1));
                }
                if let Some((_, bit, width, value)) = bad.filter(|&(idx, ..)| idx == i) {
                    edits.push((bit, width, value));
                }
                let mut msg = modified(i, &edits);
                // modified() recomputes the CRC, so corrupt a CRC bit afterwards.
                if bad == Some((0, 277, 1, 1)) && i == 0 {
                    msg[276] ^= 1;
                }
                s.clean(msg);
            }
            assert_eq!(
                s.decoder.ephemeris().is_some(),
                bad.is_none(),
                "{policy:?} {bad:?}"
            );
            for _ in 0..1201 {
                s.decoder.push(s.sample, 0.);
                s.sample += s.period;
            }
            assert!(s.decoder.ephemeris().is_none());
        }
    }
}

#[test]
fn l5_corrections_expire_and_invalid_isc_blocks_ranging() {
    use gnss_core::nav::cnav::Link;
    let mut s = Stream {
        decoder: Decoder::for_link(28, Link::L5I),
        period: 306900.,
        ..Stream::new()
    };
    for n in 0..=29 {
        let idx = match n {
            2 | 28 | 29 => 2,
            _ => [0, 1, 3][n % 3],
        };
        let mut edits = vec![(21, 17, 19354 + n as u32)];
        if idx == 0 {
            edits.push((54, 1, 0));
        }
        if idx == 2 {
            edits.push((180, 13, if n == 28 { 4096 } else { 2 }));
        }
        s.clean(modified(idx, &edits)).unwrap();
        assert_eq!(
            s.decoder.ephemeris().is_some(),
            (2..=26).contains(&n) || n == 29,
            "frame {n}"
        );
    }
    s.decoder.push(s.sample, f64::INFINITY);
    assert!(s.decoder.ephemeris().is_none());
}

fn replay(prn: u8, track: &Path, reference: &Path, change: usize) {
    let input = std::fs::read_to_string(track).unwrap();
    let expected = std::fs::read_to_string(reference).unwrap();
    for polarity in [-1., 1.] {
        let mut decoder = Decoder::new(prn);
        let mut sign = polarity;
        let mut rows = expected.lines().skip(1);
        let mut count = 0;
        for line in input.lines().skip(1) {
            let cols: Vec<_> = line.split(',').collect();
            if cols[change] == "1" {
                sign = -sign;
            }
            if let Some(f) = decoder.push(cols[1].parse().unwrap(), sign) {
                let row: Vec<_> = rows.next().unwrap().split(',').collect();
                assert_eq!(f.start_sample, row[1].parse::<f64>().unwrap());
                assert_eq!(f.prn, row[5].parse::<u8>().unwrap());
                assert_eq!(f.message_type, row[6].parse::<u8>().unwrap());
                assert_eq!(f.next_tow_s, row[7].parse::<u32>().unwrap());
                assert_eq!(f.bits.map(|b| b + b'0'), row[10].as_bytes());
                count += 1;
            }
        }
        assert!(rows.next().is_none());
        assert_eq!(count, 8);
        assert_eq!(decoder.ephemeris().unwrap().eph.prn, prn);
    }
}

/// Set CNAV_SIGNALS to the absolute target/rc070/signals directory.
#[test]
#[ignore = "requires CM_28.csv and CM_cnav.csv"]
fn replay_g28() {
    let dir = std::path::PathBuf::from(std::env::var_os("CNAV_SIGNALS").unwrap());
    replay(28, &dir.join("CM_28.csv"), &dir.join("CM_cnav.csv"), 10);
}

/// Set CNAV_REFERENCE to the absolute target/rc070/round4/reference directory.
#[test]
#[ignore = "requires round4 tracking and frame CSVs"]
fn replay_constellation() {
    let dir = std::path::PathBuf::from(std::env::var_os("CNAV_REFERENCE").unwrap());
    for prn in [3, 10, 25, 26, 28, 29, 31, 32] {
        replay(
            prn,
            &dir.join(format!("G{prn:02}_track.csv")),
            &dir.join(format!("G{prn:02}_frames.csv")),
            6,
        );
    }
}

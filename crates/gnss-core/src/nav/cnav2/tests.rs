use super::*;
use crate::receiver::component::Tracking;

// SGL-UT/gnsstk 55ea3344, CNav2TestDataDef.hpp sf123p1CNAV2GPS, and
// PNBGPSCNav2DataFactory_T.cpp. The fixture supplies decoded subframes and
// an external timestamp. Encode the corresponding on-air next-frame TOI here.
const EPH: &str = concat!(
    "4009842ff64901c98940061f72d8b7feb8b4f0530c30018bbc5af86b78e9f71f",
    "2d6a2721415081c7ff46800a0011000f9080290d81008800ccfc5c4ed8830057",
    "6003da5fe5ffa0043e44c8"
);
const PAGE: &str = "040403800440049ec010027897120b02fffe2b02fdfdff67c77cd7e6b000000fba514";

fn bits<const N: usize>(hex: &str) -> [u8; N] {
    std::array::from_fn(|i| {
        let digit = (hex.as_bytes()[i / 4] as char).to_digit(16).unwrap();
        ((digit >> (3 - i % 4)) & 1) as u8
    })
}

fn data() -> SignalKey {
    SignalKey::new(SignalId::GpsL1Cd, 4).unwrap()
}

#[test]
fn corrects_independent_pocketsdr_codewords_and_rejects_bad_crc() {
    // PocketSDR 696404b6 test/python/sdr_ldpc_test.py, tests 01 and 02.
    // See licenses/PocketSDR-BSD-2-Clause.txt. Their input polarity is reversed.
    let first = bits::<1200>(concat!(
        "B837CF639FB181CFF7BFF6AD1D729800DFF35B4257A6CC3BA3",
        "510127BD93346DCC27E2FA8E80E74086F1FF32006A805DE07F",
        "D6B4FFE804034AA2FC009CB600041FFFFB000200381BD4DC40",
        "2C7DDDAA8037AD9BA778E9CFA211D9C223C21311A84C0286F6",
        "1BE4603E6EA954EE60F98564FC54690FAF92E09F7D4BF3E4EF",
        "4C5B5ECBF02FE678EEDFF38C7BB0C89B3B0726B874F9287092"
    ))
    .map(|b| b ^ 1);
    let second = bits::<548>(concat!(
        "3DEEE0D7E71FF77FBFF86A28B9CBC1691F97FFFFFFFFFFFFFF",
        "FFFFFFFFFFFFF5D2977C0718B9DEC318F680AF7205923021BA",
        "37F5D6DBB0F80BBC1FFE32F1378EAE0938718"
    ))
    .map(|b| b ^ 1);
    let mut word: [f32; 1748] = std::array::from_fn(|i| {
        let b = if i < 1200 { first[i] } else { second[i - 1200] };
        1. - 2. * f32::from(b)
    });
    assert_eq!(ldpc::decode(&word).unwrap().2, [0, 0]);
    for range in [0..1200, 1200..1748] {
        let mut erased = word;
        erased[range.clone()].fill(0.);
        assert!(ldpc::decode(&erased).is_none());
        erased[range].fill(1.);
        assert!(ldpc::decode(&erased).is_none());
    }
    for i in [0, 8, 75, 337, 600, 891, 1199, 1201, 1238, 1311, 1530, 1747] {
        word[i] *= -1.;
    }
    let (mut a, mut b, count) = ldpc::decode(&word).unwrap();
    assert_eq!(count, [7, 5]);
    assert_eq!(a, first[..600]);
    assert_eq!(b, second[..274]);
    for sf in [2, 3] {
        a[100] ^= 1;
        if sf == 3 {
            b[110] ^= 1;
        }
        for (v, c) in word
            .iter_mut()
            .zip(ldpc::encode(&a).into_iter().chain(ldpc::encode(&b)))
        {
            *v = 1. - 2. * f32::from(c);
        }
        assert!(ldpc::decode(&word).is_none());
    }
}

#[test]
fn gnsstk_clock_orbit_health_bias_and_week_checks() {
    let a = bits(EPH);
    let b = bits(PAGE);
    let mut m = fields::decode(data(), 1, &a, &b).unwrap();
    assert_eq!(
        m.start,
        GpsTime {
            week: 2049,
            sow: 345600.
        }
    );
    assert_eq!(
        (m.top_s, m.toe_s(), m.ura_ed, m.ura_ned0),
        (321300, 351000., -3, -4)
    );
    assert_eq!((m.unhealthy, m.integrity, m.page), (true, false, 1));
    let e = &m.elements;
    for (actual, expected) in [
        (e.m0, 1.9394493464900482),
        (e.i0, 0.9603923077373986),
        (e.omega0, -0.10895206889670717),
        (e.omega, -1.6173077678173935),
        (e.eccentricity, 3.774029901251197e-4),
        (m.a_dot, 1.1958599090576172e-2),
        (e.af0, 1.5038633137010038e-4),
        (e.crs, 31.12890625),
        (e.crc, 82.10546875),
    ] {
        assert!((actual - expected).abs() < 1e-13, "{actual} {expected}");
    }
    assert!((e.sqrt_a.powi(2) - 26561540.14453125).abs() < 1e-7);
    assert_eq!(m.tgd_s, Some(-302. * 2f64.powi(-35)));
    assert_eq!(m.isc_l1cp_s, Some(-27. * 2f64.powi(-35)));
    assert_eq!(m.isc_l1cd_s, Some(-12. * 2f64.powi(-35)));
    assert_eq!(m.iono.as_ref().unwrap().alpha[0], 11. * 2f64.powi(-30));
    let d = SignalId::GpsL1Cd;
    let p = SignalId::GpsL1Cp;
    let t = m.start;
    assert_eq!(m.position(d, t).unwrap_err(), Gate::Unhealthy);
    m.unhealthy = false;
    let cd = m.position(d, t).unwrap();
    let cp = m.position(p, t).unwrap();
    assert_eq!(cd.ecef, cp.ecef);
    assert!((cd.clock_correction_s - cp.clock_correction_s - 15. * 2f64.powi(-35)).abs() < 1e-18);
    assert_eq!(
        m.position(d, GpsTime { week: 2050, ..t }).unwrap_err(),
        Gate::Stale
    );
    m.isc_l1cp_s = None;
    assert_eq!(m.position(p, t).unwrap_err(), Gate::MissingBias);
    assert!(m.position(d, t).is_ok());
    m.ura_ned0 = -16;
    assert_eq!(m.position(d, t).unwrap_err(), Gate::NoAccuracy);
    m.ura_ned0 = 0;
    m.wn_op = 0;
    assert_eq!(m.position(d, t).unwrap_err(), Gate::TimeMismatch);
    assert!(fields::decode(SignalKey::new(d, 5).unwrap(), 1, &a, &b).is_none());
    let mut a = a;
    a[13..21].copy_from_slice(&bits::<8>("53"));
    let end = fields::decode(data(), 0, &a, &b).unwrap();
    assert_eq!(end.start.sow, 604782.);
    a[13..21].copy_from_slice(&bits::<8>("54"));
    assert!(fields::decode(data(), 0, &a, &b).is_none());
}

pub(crate) fn prompt(i: usize, bit: u8) -> Update {
    Update {
        key: data(),
        segment: 1,
        state: State::Locked,
        sample: 62500. * i as f64 + 0.25,
        decision_sample_exclusive: 62500 * (i as u64 + 1),
        doppler_hz: 0.,
        peak_ratio: 30.,
        tracking: Some(Tracking {
            power: 100.,
            soft: 10. - 20. * f64::from(bit),
            pilot_aided_symbol: false,
            carrier_cycles: 0.,
            phase_error_rad: 0.,
            code_error_samples: 0.,
            peak_shift_samples: 0,
            secondary_index: None,
            pilot_polarity: None,
            profile: None,
        }),
    }
}

fn frame(toi: u16) -> Vec<u8> {
    coded_frame(toi, &bits(EPH))
}

fn coded_frame(toi: u16, eph: &[u8; 600]) -> Vec<u8> {
    let coded: Vec<_> = ldpc::encode(eph)
        .into_iter()
        .chain(ldpc::encode(&bits::<274>(PAGE)))
        .collect();
    let word = |t| (0..52).rev().map(move |k| ((header(t) >> k) & 1u64) as u8);
    word(toi)
        .chain((0..1748).map(|i| coded[(i % 38) * 46 + i / 38]))
        .chain(word((toi + 1) % 400))
        .collect()
}

fn set_crc(moved: &mut [u8; 600]) {
    moved[576..].fill(0);
    let mut crc = 0u32;
    for &bit in moved.iter() {
        crc = crc << 1 | u32::from(bit);
        if crc >> 24 != 0 {
            crc ^= 0x1864cfb;
        }
    }
    for (i, v) in moved[576..].iter_mut().enumerate() {
        *v = ((crc >> (23 - i)) & 1) as u8;
    }
}

// G04, three consecutive frames spanning GPS weeks 2049 and 2050.
pub(crate) fn week_boundary() -> Vec<u8> {
    let mut a = bits::<600>(EPH);
    a[13..21].copy_from_slice(&bits::<8>("53"));
    a[21..32].copy_from_slice(&bits::<11>("fbe")); // 2015 * 300 s
    a[32] = 0;
    a[38..49].fill(0);
    set_crc(&mut a);
    let mut stream = coded_frame(0, &a);
    a[..13].copy_from_slice(&bits::<13>("4010"));
    a[13..21].fill(0);
    for toi in [1, 2] {
        a[32] = u8::from(toi == 1);
        set_crc(&mut a);
        stream.extend_from_slice(&coded_frame(toi, &a)[HEADER..]);
    }
    stream
}

#[test]
fn known_erasures_only_extend_one_header_at_the_next_verified_boundary() {
    // The middle header ends the second candidate and starts the third.
    // Its erased symbols include zeroes and ones under both polarities.
    let stream = week_boundary();
    for inverted in [0, 1] {
        for (erased, wrong, accepted) in [
            (4, 0, true),
            (2, 1, true),
            (5, 0, false),
            (3, 1, false),
            (0, 3, false),
        ] {
            for cold in [false, true] {
                let mut rx = Decoder::new(data(), 6250000).unwrap();
                let mut received = Vec::new();
                for (i, &bit) in stream.iter().enumerate().skip(if cold { FRAME } else { 0 }) {
                    let j = i.wrapping_sub(2 * FRAME);
                    let flip = (erased..erased + wrong).contains(&j);
                    let mut row = prompt(i, bit ^ inverted ^ u8::from(flip));
                    if j < erased {
                        row.state = State::Weak;
                    }
                    if let Some(m) = rx.push(&row) {
                        assert!(m.continuous_time);
                        received.push((m.broadcast.toi, m.corrected[0]));
                    }
                }
                let expected = if cold {
                    vec![]
                } else if accepted {
                    vec![(0, 0), (1, 0), (2, (erased + wrong) as u16)]
                } else {
                    vec![(0, 0)]
                };
                assert_eq!(received, expected, "{inverted} {erased} {wrong} {cold}");
            }
        }
    }
}

#[test]
fn consecutive_headers_do_not_hide_a_jump_in_the_full_time_tag() {
    let mut rx = Decoder::new(data(), 6250000).unwrap();
    let mut moved = bits::<600>(EPH);
    moved[20] ^= 1; // Change ITOW by two hours. Recompute both CRC and parity.
    set_crc(&mut moved);
    let mut stream = frame(1);
    for toi in [2, 3] {
        stream.extend_from_slice(&coded_frame(toi, &moved)[HEADER..]);
    }
    let tags: Vec<_> = stream
        .into_iter()
        .enumerate()
        .filter_map(|(i, b)| rx.push(&prompt(i, b)))
        .map(|m| (m.broadcast.toi, m.continuous_time))
        .collect();
    assert_eq!(tags, [(1, true), (2, false), (3, true)]);
}

#[test]
fn adjacent_toi_resolves_polarity_and_never_bridges_loss() {
    assert_eq!(header(1), 0xf3a905b4be3);
    assert_eq!(header(399), 0xb81b635080516);
    assert!(Decoder::new(SignalKey::new(SignalId::GpsL1Cp, 4).unwrap(), 6250000).is_none());
    for (toi, rev) in [(0, false), (1, true), (257, false), (399, true)] {
        let mut rx = Decoder::new(data(), 6250000).unwrap();
        let mut bits = frame(toi);
        for i in [2, 19, 100, 256, 400, 1805] {
            bits[i] ^= 1;
        }
        for (i, bit) in bits.iter().enumerate() {
            let mut row = prompt(i, *bit ^ u8::from(rev));
            if i == 190 {
                row.state = State::Weak;
            }
            let got = rx.push(&row);
            if i + 1 < SYMBOLS {
                assert!(got.is_none());
                continue;
            }
            let m = got.unwrap();
            assert_eq!(
                (m.broadcast.toi, m.inverted, m.sample, m.corrected[0]),
                (toi, rev, 0.25, 2)
            );
        }
    }
    for variant in 0..5 {
        let mut rx = Decoder::new(data(), 6250000).unwrap();
        for (i, b) in frame(1).into_iter().enumerate() {
            let mut r = prompt(i, b);
            if i >= 800 {
                match variant {
                    0 => r.segment += 1,
                    1 => r.sample += 62500.,
                    2 if i == 800 => r.state = State::Lost,
                    3 if i >= 1800 => r.tracking.as_mut().unwrap().soft *= -1.,
                    _ => (),
                }
            }
            if variant == 4 {
                r = prompt(i, 0);
            }
            assert!(rx.push(&r).is_none());
        }
    }
}

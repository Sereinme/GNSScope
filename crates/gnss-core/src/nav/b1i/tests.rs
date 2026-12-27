use super::*;
use crate::receiver::component::{State, Tracking, Update};

// Received navigation words, regrouped as hexadecimal including parity.
// GNSSTk 55ea33448ed76b3ec0dae3f28aea70e3574c26ca, core/tests/NewNav/
// D1NavTestDataDef.hpp (ephD1NAVSF1–3), D2NavTestDataDef.hpp (navD2SF1p001–010).
const D1: [&str; 3] = [
    "e240550580000201952a11b0052f4eb41c109fec1cdc2c2fe0215c0028c1fd1f80e1a8ae13d",
    "e240950d818347397da3277fc826506c705e9470e01072c17b891ad7f7d40cf2b933b50a9bc",
    "e240d531831468201340a03c6d0016155ffe7d90dffb2db8993f363dcf4dead4e8d145ab4d0",
];
// Independently packed from GeoRinex 8d1210a0 VILL00ESP, C11 2018-06-18
// 23:00:00 BDT. This is a generated transmission, not received parity.
const MEO: [&str; 3] = [
    "e2404a753c0d0ec145148b678270f5400003400000000000000003fcdbab99acfd3f7402ecb",
    "e2408a7d3d8a2b2540e0e66e1d8ba6db6011b0de70e9a06afc41cdd50135fc2946f1359d4ef",
    "e240ca413f2944af141360d4977f01fedff5e6607ff0ff106e394c26efd550743d931451a5e",
];
const D2: [&str; 10] = [
    "e24055058004027019529f2303c840e6c057a9555554b5555552d555554b5555552d555554b",
    "e240550580c8114c13ec329cdc2f71e01d56d9555554b5555552d555554b5555552d555554b",
    "e2405505818c0790000000000dc13cf22054e9555554b5555552d555554b5555552d555554b",
    "e24055058250aeb393003a41f8d7d5dcf15791555554b5555552d555554b5555552d555554b",
    "e24055058317e86c7a7c3e447bd7c7f0055549555554b5555552d555554b5555552d555554b",
    "e240550583d90bdd729cb4eeb5040afff957e5555554b5555552d555554b5555552d555554b",
    "e2405505849cea7c00ad50d4600143c13d5719555554b5555552d555554b5555552d555554b",
    "e240550585621fdc07abc4bc0cb86300945731555554b5555552d555554b5555552d555554b",
    "e240550586261530145cf48146e1148e2d54bd555554b5555552d555554b5555552d555554b",
    "e240550586e8e6b22a2a966aaaaab4aaaaaad2aaaaab4aaaaaad2aaaaab4aaaaaad2aaaaab4",
];

fn transmitted(hex: &str) -> [u8; 300] {
    assert_eq!(hex.len(), 75);
    let mut bits = std::array::from_fn(|i| {
        (hex.as_bytes()[i / 4] as char).to_digit(16).unwrap() as u8 >> (3 - i % 4) & 1
    });
    for w in bits[30..].as_chunks_mut::<30>().0 {
        let b = *w;
        for j in 0..15 {
            for lane in 0..2 {
                w[2 * j + lane] = if j < 11 {
                    b[11 * lane + j]
                } else {
                    b[22 + lane * 4 + j - 11]
                };
            }
        }
    }
    bits
}

fn frames(prn: u8) -> Vec<Subframe> {
    let key = SignalKey::b1i(prn).unwrap();
    let words = match prn {
        6 => &D1[..],
        11 => &MEO[..],
        _ => &D2[..],
    };
    words
        .iter()
        .map(|w| Subframe::decode(key, transmitted(w)).unwrap())
        .collect()
}

#[test]
fn vill_meo_matches_independent_rinex_at_reference_time() {
    let pages = frames(11);
    assert!(pages.iter().all(|p| p.corrected == 0));
    let b = Broadcast::from_frames(&pages).unwrap();
    assert_eq!(b.orbit(), Orbit::Meo);
    assert_eq!(
        b.sent(),
        Bdt {
            week: 650,
            sow: 169200.
        }
    );
    assert_eq!((b.aode(), b.aodc()), (14, 13));
    let sat = b.position(b.sent()).unwrap();
    let xyz = [24681400.62380376, -12758339.916339066, -2108827.329013081];
    for (a, e) in sat.ecef.into_iter().zip(xyz) {
        assert!((a - e).abs() < 0.001, "{a} {e}");
    }
    assert!((sat.clock_correction_s + 0.0005554161574218624).abs() < 1e-14);
    assert!(b.position(b.sent().offset(7201.).unwrap()).is_none());
    let mut mixed = pages;
    mixed[1].key = SignalKey::b1i(12).unwrap();
    assert!(Broadcast::from_frames(&mixed).is_none());
}

#[test]
fn bch_corrects_every_protected_single_bit_in_both_polarities() {
    for (prn, hex) in [(6, D1[1]), (1, D2[6])] {
        let key = SignalKey::b1i(prn).unwrap();
        let raw = transmitted(hex);
        let decoded = Subframe::decode(key, raw).unwrap();
        assert_eq!(decoded.corrected, 0);
        for index in 15..300 {
            let mut data = raw.map(|b| b ^ (index as u8 & 1));
            data[index] ^= 1;
            let restored = Subframe::decode(key, data).unwrap();
            assert_eq!(restored.corrected, 1);
            assert_eq!(restored.bits, decoded.bits);
        }
        let mut bad = raw;
        bad[2] ^= 1;
        assert!(Subframe::decode(key, bad).is_none());
        let mut bad = raw;
        for i in 1..=5 {
            bad[i * 30] ^= 1;
        }
        assert!(Subframe::decode(key, bad).is_none());
    }
}

#[test]
fn d2_rejects_a_valid_bch_word_with_an_out_of_sequence_page() {
    let key = SignalKey::b1i(1).unwrap();
    // The first word and the high 12 data bits of word two specify BDT.
    // Repack page 2 with page 1's SOW, including the word-two check bits.
    let mut raw = transmitted(D2[1]);
    let first = transmitted(D2[0]);
    raw[..30].copy_from_slice(&first[..30]);
    for i in (30..52).step_by(2).chain([31]) {
        raw[i] = first[i];
    }
    for j in [30, 31] {
        let mut lane = std::array::from_fn(|i| raw[j + 2 * i]);
        lane[11..].fill(0);
        let rem = syndrome(&lane);
        for i in 0..4 {
            raw[j + 2 * (11 + i)] = (rem >> (3 - i)) & 1;
        }
        assert_eq!(syndrome(&std::array::from_fn(|i| raw[j + 2 * i])), 0);
    }
    assert!(Subframe::decode(key, raw).is_none());
}

#[test]
fn gnsstk_pages_and_independent_rtklib_positions() {
    // RTKLIB 71db0ffa, decode_bds_d1/d2 + eph2pos at toe + 1800 s, -TGD1.
    for (prn, orbit, tgd, xyz, clock) in [
        (
            6,
            Orbit::Igso,
            [8.2e-9, -1.9e-9],
            [-6204276.075246742, 29664032.56374959, -28635829.50733684],
            0.0006255160770320042,
        ),
        (
            1,
            Orbit::Geo,
            [-5.6e-9, -1.01e-8],
            [-34330389.59361944, 24489576.34092364, 194985.4053628895],
            -0.0002736560882543279,
        ),
    ] {
        let pages = frames(prn);
        assert!(pages.iter().all(|p| p.corrected == 0));
        let b = Broadcast::from_frames(&pages).unwrap();
        assert_eq!(b.orbit(), orbit);
        assert_eq!(
            b.reference(),
            Bdt {
                week: 810,
                sow: 345600.
            }
        );
        assert_eq!(b.reference(), b.sent());
        assert_eq!(
            b.ionosphere().alpha,
            [
                7. * 2f64.powi(-30),
                4. * 2f64.powi(-27),
                -5. * 2f64.powi(-24),
                7. * 2f64.powi(-24)
            ]
        );
        assert_eq!(b.ionosphere().beta, [112640., 180224., -524288., 458752.]);
        assert_eq!(
            (b.aode(), b.aodc(), b.ura_index(), b.sat_h1()),
            (1, 0, 0, false)
        );
        for (a, e) in b.group_delays_s().into_iter().zip(tgd) {
            assert!((a - e).abs() < 1e-20);
        }
        let sat = b.position(b.reference().offset(1800.).unwrap()).unwrap();
        for (a, e) in sat.ecef.into_iter().zip(xyz) {
            assert!((a - e).abs() < 1e-5, "{a} {e}");
        }
        assert!((sat.clock_correction_s - clock).abs() < 1e-15);
        assert!(b
            .position(Bdt {
                week: 811,
                sow: 345600.
            })
            .is_none());
        assert!(b
            .position(Bdt {
                week: 810,
                sow: f64::NAN
            })
            .is_none());
        let mut unhealthy = pages.clone();
        unhealthy[0].bits[if prn == 6 { 42 } else { 46 }] = 1;
        let b = Broadcast::from_frames(&unhealthy).unwrap();
        assert!(b.sat_h1() && b.position(b.reference()).is_none());
        let mut wrong = pages.clone();
        wrong.swap(1, 2);
        assert!(Broadcast::from_frames(&wrong).is_none());
        assert!(Broadcast::from_frames(&pages[1..]).is_none());
        let mut gap = pages.clone();
        gap[1].bits[41] ^= 1;
        assert!(Broadcast::from_frames(&gap).is_none());
    }
}

#[test]
fn bdt_and_gpst_roll_over_at_different_instants() {
    let b = Bdt {
        week: 810,
        sow: 604789.75,
    };
    assert_eq!(
        b.gps(),
        Some(GpsTime {
            week: 2167,
            sow: 3.75
        })
    );
    let next = b.offset(11.).unwrap();
    assert_eq!(
        next,
        Bdt {
            week: 811,
            sow: 0.75
        }
    );
    assert_eq!(next.difference(b), 11.);
    assert_eq!(next.offset(-11.), Some(b));
    assert_eq!(Bdt { week: 0, sow: 0. }.offset(-1.), None);
}

fn stream(prn: u8, prefix: usize, fault: Option<(usize, usize, State)>) -> Vec<Message> {
    let key = SignalKey::b1i(prn).unwrap();
    let mut decoder = Decoder::new(key, 8_184_000).unwrap();
    let nh = key.secondary_code();
    let span = if nh.is_some() { 20 } else { 2 };
    let mut output = vec![];
    let mut original = transmitted(if prn == 6 { D1[0] } else { D2[0] }).to_vec();
    original.extend_from_slice(
        &transmitted(if prn == 6 {
            D1[1]
        } else {
            "e240950d8002723efc81c9000000000007f82100000d000000000000000000001c25c20060a"
        })[..11],
    );
    for i in 0..prefix + 311 * span {
        let ix = (i + span - prefix) % span;
        let bit = if i < prefix {
            1
        } else {
            original[(i - prefix) / span]
        };
        let mut soft =
            f64::from(nh.map_or(1, |c| c[ix])) * (2. * f64::from(bit) - 1.) * (2. + (i % 3) as f64);
        let state = if let Some((_, _, state)) =
            fault.filter(|&(start, len, _)| (start..start + len).contains(&i))
        {
            soft *= -100.;
            state
        } else {
            State::Locked
        };
        let row = Update {
            key,
            segment: 0,
            sample: (8184 * i) as f64,
            decision_sample_exclusive: 8184 * (i + 1) as u64,
            state,
            peak_ratio: 37.,
            doppler_hz: 0.,
            tracking: Some(Tracking {
                soft,
                pilot_aided_symbol: false,
                power: soft * soft,
                carrier_cycles: 0.,
                phase_error_rad: 0.,
                code_error_samples: 0.,
                peak_shift_samples: 0,
                secondary_index: nh.map(|_| ix as u16),
                pilot_polarity: None,
                profile: None,
            }),
        };
        if let Some(msg) = decoder.push(&row) {
            output.push(msg);
        }
    }
    output
}

#[test]
fn locked_prompts_resolve_nh_and_both_d2_lanes_but_never_cross_a_gap() {
    for (prn, offset) in [(1, 0), (1, 1), (6, 7)] {
        let msgs = stream(prn, offset, None);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].sample, (8184 * offset) as f64);
        assert_eq!(msgs[0].frame.start_ms(), 345600000);
        assert!(msgs[0].inverted);
        assert_eq!(stream(prn, offset, Some((349, 1, State::Weak))).len(), 1);
        assert!(stream(prn, offset, Some((349, 1, State::Lost))).is_empty());
        assert!(stream(prn, offset, Some((349, 10, State::Weak))).is_empty());
    }
}

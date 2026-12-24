//! Fast checks for the transmitter used by the raw IQ acceptance example.
//! The heavy run exercises acquisition, tracking and PVT via l5::process.
#[allow(dead_code)]
#[path = "../examples/l5_navigation.rs"]
mod fixture;

use fixture::{Scenario, Sv, FIRST};
use gnss_core::nav::cnav::{Decoder, Link};

#[test]
fn sunday_keeps_orbit_and_distinct_q5_bias() {
    let mut decoder = Decoder::for_link(1, Link::L5I);
    let symbols = Sv::new(0).symbols(Scenario::Static);
    let mut frames = vec![];
    for (k, &symbol) in symbols.iter().take(7 * 600).enumerate() {
        if let Some(f) = decoder.push(k as f64 * 306_900., -f64::from(symbol)) {
            frames.push((f.message_type, f.next_tow_s));
            if f.next_tow_s == 0 || f.next_tow_s == 6 {
                let nav = decoder.ephemeris().unwrap();
                assert_eq!(
                    nav.eph.week_number,
                    if f.next_tow_s == 0 { 2449 } else { 2450 }
                );
                assert_eq!(nav.eph.toe, 0.0);
                assert_eq!(nav.eph.tgd, -180. * 2f64.powi(-35));
                assert_eq!(nav.isc_l5i, Some(250. * 2f64.powi(-35)));
                assert_eq!(nav.isc_l5q, Some(-250. * 2f64.powi(-35)));
            }
        }
    }
    assert!(frames.ends_with(&[(10, 604782), (11, 604788), (30, 604794), (33, 0), (10, 6)]));
}

#[test]
fn health_retires_pages_and_bad_crc_cannot_refresh_mt11() {
    for prn in [1, 4] {
        let mut d = Decoder::for_link(prn, Link::L5I);
        let symbols = Sv::new(usize::from(prn) - 1).symbols(Scenario::Dynamic);
        let mut last = None;
        for (k, &symbol) in symbols.iter().enumerate() {
            let f = d.push(k as f64 * 306_900., f64::from(symbol));
            if (k + 1) % 600 != 0 {
                continue;
            }
            let end = FIRST + ((k + 1) / 600) as i32 * 6;
            assert_eq!(f.is_some(), end != 36);
            if end == 6 {
                assert_eq!(f.unwrap().bits[53], u8::from(prn == 1));
                assert_eq!(d.ephemeris().is_some(), prn == 4);
            }
            if end == 30 || end == 36 || end == 60 {
                assert!(d.ephemeris().is_some());
            }
            if end == 42 || end == 48 || end == 54 {
                assert!(d.ephemeris().is_none());
            }
            last = Some(end);
        }
        assert_eq!(last, Some(78));
    }
}

#[test]
fn sustained_run_keeps_healthy_pages_across_the_week_and_fault_windows() {
    for prn in 1..=6 {
        let mut decoder = Decoder::for_link(prn, Link::L5I);
        let symbols = Sv::new(usize::from(prn) - 1).symbols(Scenario::Sustained);
        let mut last = None;
        for (k, &symbol) in symbols.iter().enumerate() {
            let page = decoder.push(k as f64 * 306_900., f64::from(symbol));
            if (k + 1) % 600 == 0 {
                let end = FIRST + ((k + 1) / 600) as i32 * 6;
                let page = page.unwrap();
                assert_eq!(page.next_tow_s, end.rem_euclid(604800) as u32);
                if page.message_type == 10 {
                    assert_eq!(page.bits[53], 0);
                }
                if end >= -6 {
                    assert!(decoder.ephemeris().is_some());
                }
                last = Some(end);
            }
        }
        assert!(last.unwrap() > 275);
    }
}

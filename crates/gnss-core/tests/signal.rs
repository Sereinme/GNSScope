use gnss_core::io::{IqFormat, IqReader};
use gnss_core::pvt::{from_common_receive_epoch, TrackingObservation};
use gnss_core::receiver::{
    StreamingNavSymbol, StreamingPvtConfig, StreamingPvtEvent, StreamingPvtRunner,
};
use gnss_core::signal::{
    l1_ca_event_keys, ClockError, Component, Constellation, L1CaIdentity, SignalClock,
    SignalFamily,
    SignalId::{BdsB1ID1, BdsB1ID2, GpsL1Ca, GpsL1Cd, GpsL1Cp, GpsL2Cm},
    SignalKey,
};
use std::collections::{BTreeSet, HashSet};

const L1: SignalKey = SignalKey::new(GpsL1Ca, 28).unwrap();
const CM: SignalKey = SignalKey::new(GpsL2Cm, 28).unwrap();

#[test]
fn component_and_satellite_identities_do_not_alias() {
    for prn in 0..=u8::MAX {
        let d1 = (6..=58).contains(&prn);
        let d2 = (1..=5).contains(&prn) || (59..=63).contains(&prn);
        assert_eq!(SignalKey::new(BdsB1ID1, prn).is_some(), d1);
        assert_eq!(SignalKey::new(BdsB1ID2, prn).is_some(), d2);
        assert_eq!(SignalKey::b1i(prn).is_some(), d1 || d2);
        for id in [GpsL1Cd, GpsL1Cp] {
            assert_eq!(SignalKey::new(id, prn).is_some(), (1..=32).contains(&prn));
        }
    }
    let gps = [GpsL1Ca, GpsL1Cd, GpsL1Cp].map(|id| SignalKey::new(id, 1).unwrap());
    let bds = SignalKey::b1i(1).unwrap();
    assert_eq!(HashSet::from(gps).len(), 3);
    let mut sats = HashSet::from(gps.map(|k| k.satellite()));
    assert_eq!(sats.len(), 1);
    assert!(sats.insert(bds.satellite()));
    assert_eq!(bds.satellite().constellation, Constellation::BeiDou);
    assert_eq!(bds.signal().spec().carrier_hz, 1_561_098_000);
    assert_eq!(gps[1].signal().spec().carrier_hz, 1_575_420_000);
    assert_eq!(gps[2].secondary_code().unwrap().len(), 1800);
    assert_ne!(
        gps[2].secondary_code(),
        SignalKey::new(GpsL1Cp, 2).unwrap().secondary_code()
    );
    assert!(gps[1].secondary_code().is_none() && bds.secondary_code().is_none());
    assert_eq!(
        SignalKey::b1i(6).unwrap().secondary_code().unwrap().len(),
        20
    );
}

#[test]
fn complete_primary_and_overlay_endpoints() {
    use gnss_core::signal::Replica;
    let pack = |x: &[i8]| x.iter().fold(0u32, |n, c| (n << 1) | u32::from(*c < 0));
    let check = |chips: &[i8], head, tail| {
        assert_eq!(
            (pack(&chips[..32]), pack(&chips[chips.len() - 32..])),
            (head, tail)
        );
    };
    for (id, prn, parts, head, tail) in [
        (GpsL1Cd, 1, 2, 0xfc0315a3, 0x43a933a6),
        (GpsL1Cp, 1, 12, 0x17d43780, 0x2b40f7e2),
        (BdsB1ID2, 1, 1, 0x65b6cdd4, 0xa3147435),
        (BdsB1ID1, 6, 1, 0x6a4409c5, 0xe0850fc7),
        (BdsB1ID2, 63, 1, 0xf1ed21b1, 0x0e9bcf82),
    ] {
        let key = SignalKey::new(id, prn).unwrap();
        let r = Replica::new(key).unwrap();
        check(&r.primary, head, tail);
        assert_eq!(r.primary.len(), id.spec().code_length as usize);
        assert_eq!(r.waveform.len(), parts * r.primary.len());
        for (i, (&chip, sub)) in r
            .primary
            .iter()
            .zip(r.waveform.chunks_exact(parts))
            .enumerate()
        {
            let edges = sub.windows(2).filter(|p| p[0] != p[1]).count();
            assert_eq!(chip, sub[0]);
            assert_eq!(
                edges,
                match parts {
                    1 => 0,
                    12 if matches!(i % 33, 0 | 4 | 6 | 29) => 11,
                    _ => 1,
                }
            );
        }
    }
    check(
        SignalKey::new(GpsL1Cp, 1)
            .unwrap()
            .secondary_code()
            .unwrap(),
        0xd6d0ec50,
        0x43dd4908,
    );
    assert!(Replica::new(L1).is_none());
}

#[test]
fn two_channels_one_satellite() {
    assert_eq!(L1.satellite(), CM.satellite());
    assert_eq!(CM.satellite().constellation, Constellation::Gps);
    assert_eq!(HashSet::from([L1, CM]).len(), 2);
    assert_eq!(BTreeSet::from([CM, L1]).len(), 2);
    assert_eq!(L1.signal().as_str(), "GPS-L1CA");
    assert_eq!(CM.signal().as_str(), "GPS-L2CM");
    for id in [GpsL1Ca, GpsL2Cm] {
        for prn in 0..=u8::MAX {
            assert_eq!(SignalKey::new(id, prn).is_some(), (1..=32).contains(&prn));
        }
        let spec = id.spec();
        assert_eq!(spec.code_rate_hz * spec.period_ms, spec.code_length * 1000);
        assert_eq!(spec.symbol_ms, 20);
        assert!(spec.secondary_code.is_none());
    }
    let a = GpsL1Ca.spec();
    let b = GpsL2Cm.spec();
    assert_eq!(
        (a.family, a.component, a.carrier_hz),
        (SignalFamily::L1Ca, Component::Ca, 1_575_420_000)
    );
    assert_eq!(
        (b.family, b.component, b.carrier_hz),
        (SignalFamily::L2C, Component::Cm, 1_227_600_000)
    );
}

#[test]
fn fractional_windows_do_not_drift_or_complete_early() {
    for (key, windows, symbols) in [
        (L1, 1000, 50),
        (CM, 50, 50),
        (SignalKey::b1i(6).unwrap(), 1000, 50),
        (SignalKey::b1i(59).unwrap(), 1000, 500),
        (SignalKey::new(GpsL1Cd, 1).unwrap(), 100, 100),
        (SignalKey::new(GpsL1Cp, 32).unwrap(), 100, 100),
    ] {
        let mut c = SignalClock::new(key, 4_000_003, 0, -125_000).unwrap();
        for n in 1..=windows {
            let len = c.integration().samples_to_boundary();
            c.advance(c.sample_index(), len - 1).unwrap();
            assert_eq!(c.integration().completed, n - 1);
            c.advance(c.sample_index(), 1).unwrap();
            assert_eq!(c.integration().completed, n);
            assert_eq!(c.code_period(), c.integration());
            assert_eq!(c.sample_index() as u128, (4_000_003 * n).div_ceil(windows));
        }
        assert_eq!(c.symbol().completed, symbols);
        assert_eq!(c.symbol().remainder, 0);
        assert_eq!(c.code_phase_chips(), 0.0);
        assert_eq!(c.carrier_phase_cycles(), 0.875);
    }
}

#[test]
fn exact_cm_boundary_and_phase_continuous_retune() {
    let mut c = SignalClock::new(CM, 10_230_000, 204_599, -50_000_000).unwrap();
    assert_eq!(c.code_period().completed, 0);
    assert_eq!(c.code_phase_chips(), 10_229.95);
    assert_eq!(c.integration().samples_to_boundary(), 1);
    c.set_phase(-50_000, -250_000);
    c.retune(511_500_000_000, 2_557_500_000_000).unwrap();
    assert_eq!(c.code_phase_chips(), 10_229.95);
    assert_eq!(c.carrier_phase_cycles(), 0.75);
    c.advance(204_599, 1).unwrap();
    assert_eq!(c.code_phase_chips(), 0.0);
    assert_eq!(c.carrier_phase_cycles(), 0.0);
    assert_eq!(c.symbol().completed, 1);
}

#[test]
fn arbitrary_chunks_and_large_absolute_offsets_are_exact() {
    for key in [
        L1,
        CM,
        SignalKey::b1i(6).unwrap(),
        SignalKey::b1i(1).unwrap(),
        SignalKey::new(GpsL1Cd, 32).unwrap(),
        SignalKey::new(GpsL1Cp, 32).unwrap(),
    ] {
        let start = (1 << 55) + 17;
        let mut split = SignalClock::new(key, 10_230_017, start, -1_234_567_891).unwrap();
        let mut whole = SignalClock::new(key, 10_230_017, 0, -1_234_567_891).unwrap();
        whole.advance(0, start).unwrap();
        assert_eq!(whole, split);
        for c in [&mut split, &mut whole] {
            c.retune(
                i64::from(key.signal().spec().code_rate_hz) * 1_000_000 + 173,
                -7_000_123,
            )
            .unwrap();
        }
        for len in [1, 0, 31, 10_229, 204_600, 9_876_543, 3] {
            split.advance(split.sample_index(), len).unwrap();
        }
        whole.advance(start, split.sample_index() - start).unwrap();
        assert_eq!(whole, split);
        assert_ne!(whole.symbol().remainder, 0);
    }
}

#[test]
fn invalid_input_is_atomic_even_near_u64_limit() {
    assert_eq!(
        SignalClock::new(L1, 0, 0, 0),
        Err(ClockError::ZeroSampleRate)
    );
    let mut c = SignalClock::new(CM, u32::MAX, 0, i64::MIN).unwrap();
    c.retune(i64::MAX, i64::MIN).unwrap();
    c.advance(0, u64::MAX - 1).unwrap();
    let saved = c;
    for start in [u64::MAX - 2, u64::MAX] {
        assert!(matches!(
            c.advance(start, 1),
            Err(ClockError::Discontinuous { .. })
        ));
    }
    assert_eq!(
        c.advance(c.sample_index(), 2),
        Err(ClockError::SampleOverflow)
    );
    assert_eq!(c.retune(-1, 1), Err(ClockError::InvalidCodeRate));
    assert_eq!(c.retune(0, 1), Err(ClockError::InvalidCodeRate));
    assert_eq!(c, saved);
    c.advance(c.sample_index(), 1).unwrap();
    assert_eq!(c.sample_index(), u64::MAX);
}

#[test]
fn l1_observations_retain_identity_through_pseudorange_formation() {
    let obs = TrackingObservation {
        prn: L1.prn(),
        how_epoch_rx_sample: 4000.,
        tow_count: 42,
        code_phase_chips: 0.,
        rx_sample_offset_samples: 0.,
        cn0_db_hz: 44.,
        doppler_hz: -312.,
        tracking_jitter_chips: 0.1,
    };
    let ranges = from_common_receive_epoch(&[obs], 8000., 4_000_000., 0.07);
    assert_eq!(obs.signal_key(), Some(L1));
    assert_eq!(ranges[0].signal_key(), Some(L1));
    assert_eq!(ranges[0].doppler_hz, obs.doppler_hz);
    let bad = StreamingPvtEvent::NavSymbolReady(StreamingNavSymbol {
        prn: 0,
        now_ms: 20,
        symbol: 1.,
        decoded_tow_sow: None,
        rx_sample: None,
    });
    assert_eq!(l1_ca_event_keys(&bad), None);
}

#[test]
#[ignore = "release, set GNSSCOPE_LABSAT4_IQ to the LabSat 4 L1 recording"]
fn labsat_l1_streaming_event_identities() {
    let path = std::path::PathBuf::from(std::env::var_os("GNSSCOPE_LABSAT4_IQ").unwrap());
    let mut reader = IqReader::open(&path, IqFormat::Int8).unwrap();
    let mut config = StreamingPvtConfig {
        iq_path: Some(path),
        iq_format: IqFormat::Int8,
        sample_rate_hz: 10_230_000.,
        ..Default::default()
    };
    config.tracking.fs = config.sample_rate_hz;
    config.tracking.carrier_aiding = true;
    config.acquisition_ring_ms = config.acquisition.acq_window_ms;
    let mut runner = StreamingPvtRunner::new(config);
    let summary = runner
        .stream_iq_reader_until_ms(&mut reader, 60_000, |step| {
            use StreamingPvtEvent::*;
            for event in &step.events {
                let keys = l1_ca_event_keys(event).unwrap();
                assert!(keys.iter().all(|k| k.signal() == GpsL1Ca));
                let prns: Vec<_> = keys.into_iter().map(SignalKey::prn).collect();
                let expected: Vec<_> = match event {
                    AcquisitionScanPlanned(scan) => scan.plan.prns.clone(),
                    AcquisitionScanCompleted(scan) => scan.results.iter().map(|r| r.prn).collect(),
                    TrackingBatch(rows) => rows.iter().map(|r| r.prn).collect(),
                    BitSyncUpdated(r) => vec![r.prn],
                    NavSymbolReady(r) => vec![r.prn],
                    NavSubframeDecoded(r) => vec![r.prn],
                    PvtOutput(p) => p.satellites.iter().map(|r| r.prn).collect(),
                };
                assert_eq!(prns, expected);
            }
        })
        .unwrap();
    let counts = summary.event_counts;
    assert!(counts.acquisition_detections > 0 && counts.tracking_updates > 0);
    assert!(counts.nav_symbols > 0 && counts.nav_subframes > 0);
    assert!(counts.pvt_outputs > 0);
}

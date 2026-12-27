use super::*;
use crate::nav::cnav2::tests::{prompt, week_boundary};

fn channel() -> Channel {
    let d = prompt(0, 0).key;
    Channel::new(
        d,
        SignalKey::new(SignalId::GpsL1Cp, 4).unwrap(),
        Config::new(d, 6_250_000),
    )
}

#[test]
fn shortest_epoch_averages_two_complete_periods_and_resets_on_a_peak_jump() {
    let mut cfg = Config::new(prompt(0, 0).key, 6_250_000);
    cfg.output_ms = 20;
    let mut averaged = Track::new(cfg.key);
    let mut instantaneous = Track::new(cfg.key);
    for i in 0..4 {
        let mut row = prompt(i, 0);
        row.sample -= i as f64 * 0.1;
        row.doppler_hz = 15.;
        let tracking = row.tracking.as_mut().unwrap();
        tracking.carrier_cycles = i as f64 * 0.25;
        if i == 3 {
            tracking.peak_shift_samples = 3;
        }
        averaged.update(&row, cfg);
        instantaneous.update(
            &row,
            Config {
                average_doppler: false,
                ..cfg
            },
        );
        assert_eq!(instantaneous.view.doppler_hz, Some(15.));
        if i == 2 {
            assert!((averaged.view.doppler_hz.unwrap() - 25.).abs() < 0.001);
        } else {
            assert_eq!(averaged.view.doppler_hz, Some(15.));
        }
    }
}

#[test]
fn weak_symbols_can_complete_a_message_without_supplying_a_range() {
    for aided in [false, true] {
        let mut ch = channel();
        for (i, &bit) in week_boundary()[..1852].iter().enumerate() {
            let mut row = prompt(i, bit);
            if matches!(i, 0 | 3 | 11 | 1851) {
                row.state = State::Weak;
                row.tracking.as_mut().unwrap().pilot_aided_symbol = aided;
            }
            ch.update(&row);
        }
        assert_eq!(ch.broadcast().is_some(), aided);
        let (obs, code) = ch.snapshot(1852 * 62500);
        assert_eq!(obs.status, RangeStatus::NoLock);
        assert!(code.is_none() && obs.data.origin.is_none());
    }
}

#[test]
fn data_week_and_health_are_authoritative_across_pilot_changes() {
    let mut ch = channel();
    let mut count = 0;
    for (i, bit) in week_boundary().into_iter().enumerate() {
        let row = prompt(i, bit);
        let Some(m) = ch.update(&row) else { continue };
        assert!(m.continuous_time);
        assert_eq!(m.broadcast.toi, count);
        count += 1;
        let at = row.decision_sample_exclusive;
        let mut pilot = row;
        pilot.key = ch.pilot.view.key;
        pilot.segment = 7;
        pilot.tracking.as_mut().unwrap().secondary_index = Some(51);
        if m.broadcast.unhealthy {
            assert_eq!(
                ch.snapshot(at).0.status,
                RangeStatus::Rejected(Gate::Unhealthy)
            );
            assert!(!ch.iono.valid);
            continue;
        }
        let cd = ch.code(at).unwrap();
        assert_eq!(cd.time.week, 2050);
        assert!((cd.time.sow - (0.52 + f64::from(m.broadcast.toi) * 18.)).abs() < 1e-7);
        assert_eq!(cd.key, row.key);
        assert!(ch.iono.valid);
        assert!(ch.update(&pilot).is_none());
        let cp = ch.code(at).unwrap();
        assert_eq!(cp.key, pilot.key);
        assert_eq!(cd.time, cp.time);
        pilot.tracking.as_mut().unwrap().secondary_index = Some(52);
        pilot.segment += 1;
        ch.update(&pilot);
        assert_eq!(ch.snapshot(at).0.status, RangeStatus::ComponentMismatch);
        // Even with the correct overlay, a displaced pilot path cannot
        // supply a range or override an inconsistent data observation.
        pilot.tracking.as_mut().unwrap().secondary_index = Some(51);
        pilot.sample -= 12.;
        pilot.segment += 1;
        ch.update(&pilot);
        assert_eq!(ch.snapshot(at).0.status, RangeStatus::ComponentMismatch);
        pilot.state = State::Lost;
        ch.update(&pilot);
        assert_eq!(ch.code(at).unwrap().key, row.key);
    }
    assert_eq!(count, 3);
}

#[test]
fn loss_missing_data_and_reacquisition_invalidate_time_before_next_epoch() {
    let stream = week_boundary();
    for variant in 0..3 {
        let mut ch = channel();
        for (i, &b) in stream[..1852].iter().enumerate() {
            ch.update(&prompt(i, b));
        }
        assert!(ch.broadcast().is_some());
        let mut row = prompt(1852, 0);
        match variant {
            0 => row.state = State::Lost,
            1 => row.segment += 1,
            _ => row = prompt(1853, 0),
        }
        ch.update(&row);
        assert!(ch.broadcast().is_none());
        assert!(!ch.iono.valid);
        assert!(ch.snapshot(row.decision_sample_exclusive).1.is_none());
        for (i, &b) in stream[..1852].iter().enumerate() {
            let mut fresh = prompt(1900 + i, b);
            fresh.segment = 3;
            ch.update(&fresh);
            assert_eq!(ch.code(fresh.decision_sample_exclusive).is_ok(), i == 1851);
        }
    }
}

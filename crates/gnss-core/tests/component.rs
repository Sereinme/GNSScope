use gnss_core::{
    receiver::component::{process, process_bank, Config, State},
    signal::{Replica, SignalId, SignalKey},
};
use std::{
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

const FS: u32 = 8_184_000;
const N: usize = 8184;

#[test]
fn l1c_counts_satellites_once_validates_before_iq_and_honours_cancel_at_the_tail() {
    use gnss_core::receiver::l1c;
    let mut cfg = Config::new(SignalKey::new(SignalId::GpsL1Cd, 28).unwrap(), 4_092_000);
    cfg.duration_ms = 213;
    let stop = AtomicBool::new(false);
    for prns in [&[][..], &[0], &[33], &[1, 1]] {
        let err = l1c::process(
            io::empty(),
            cfg,
            prns,
            false,
            &stop,
            |_, _| unreachable!(),
            |_| unreachable!(),
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    }
    for cancel in [false, true] {
        let mut epochs = vec![];
        let s = l1c::process(
            io::repeat(0),
            cfg,
            &[28, 1],
            true,
            &stop,
            |_, _| unreachable!(),
            |e| {
                assert_eq!(
                    e.observations
                        .iter()
                        .map(|r| r.data.key.prn())
                        .collect::<Vec<_>>(),
                    [1, 28]
                );
                assert!(e
                    .observations
                    .iter()
                    .all(|r| r.data.key.satellite() == r.pilot.key.satellite()
                        && !r.used
                        && r.range.is_none()));
                assert!(e.receiver_time.is_none() && e.position.is_none());
                epochs.push(e.sample);
                if cancel && epochs.len() == 2 {
                    stop.store(true, Ordering::Release);
                }
                Ok(())
            },
        );
        assert_eq!(epochs, [4092 * 200, 4092 * 213]);
        if cancel {
            assert_eq!(s.unwrap_err().kind(), io::ErrorKind::Interrupted);
        } else {
            assert_eq!(s.unwrap().len(), 4);
        }
    }
}

fn config() -> Config {
    Config {
        doppler_max_hz: 1000,
        retry_ms: 8,
        ..Config::new(SignalKey::b1i(6).unwrap(), FS)
    }
}

#[test]
fn bank_orders_decisions_across_chunk_sizes_and_worker_modes() {
    let input = samples();
    let cancel = AtomicBool::new(false);
    // An ideal, noiseless C06 has unusually strong cross-correlations on
    // C01 and C12 at the same Doppler. Neither may establish a lock.
    let keys = [
        config().key,
        SignalKey::b1i(1).unwrap(),
        SignalKey::b1i(12).unwrap(),
    ];
    let mut baseline = vec![];
    for parallel in [false, true] {
        let cfg = Config {
            chunk_samples: if parallel { 12281 } else { 524288 },
            ..config()
        };
        let mut all = vec![];
        let result = process_bank(&input[..], cfg, &keys, parallel, &cancel, |rows, at| {
            assert!(rows.iter().all(|e| e.decision_sample_exclusive <= at));
            all.extend_from_slice(rows);
            Ok(())
        })
        .unwrap();
        assert_eq!(
            (result[0].locks, result[1].locks, result[2].locks),
            (2, 0, 0)
        );
        let key =
            |e: &gnss_core::receiver::component::Update| (e.decision_sample_exclusive, e.key.prn());
        assert!(all.windows(2).all(|w| key(&w[0]) < key(&w[1])));
        if parallel {
            assert_eq!(all, baseline);
        } else {
            baseline = all;
        }
    }
    for bad in [
        vec![],
        vec![keys[0], keys[0]],
        vec![keys[0], SignalKey::new(SignalId::GpsL1Cp, 6).unwrap()],
    ] {
        assert_eq!(
            process_bank(
                io::empty(),
                config(),
                &bad,
                true,
                &cancel,
                |_, _| unreachable!()
            )
            .unwrap_err()
            .kind(),
            io::ErrorKind::InvalidInput
        );
    }
    let mut odd = Vec::new();
    process_bank(Split(&input), config(), &keys, false, &cancel, |rows, _| {
        odd.extend_from_slice(rows);
        Ok(())
    })
    .unwrap();
    assert_eq!(odd, baseline);
    let err = process_bank(&input[..], config(), &keys, true, &cancel, |rows, _| {
        if rows.iter().any(|r| r.state == State::Locked) {
            cancel.store(true, Ordering::Release);
        }
        Ok(())
    })
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
}

// Force odd short reads independently of the requested chunk size.
struct Split<'a>(&'a [u8]);
impl Read for Split<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let size = buf.len().min(319);
        self.0.read(&mut buf[..size])
    }
}

fn samples() -> Vec<u8> {
    let key = config().key;
    let code = Replica::new(key).unwrap().primary;
    let nh = key.secondary_code().unwrap();
    (0..N * 60 + 117)
        .flat_map(|i| {
            let k = i + N - 37;
            let x = if (15 * N..28 * N).contains(&i) {
                0
            } else {
                40 * code[(k % N) / 4] * nh[k / N % 20]
            };
            [x as u8, 0]
        })
        .collect()
}

#[test]
fn odd_reads_and_arbitrary_chunks_keep_the_same_acquisition_and_reentry() {
    let input = samples();
    let cancel = AtomicBool::new(false);
    let mut baseline = vec![];
    let expected = process(&input[..], config(), &cancel, |e| {
        baseline.push(e);
        Ok(())
    })
    .unwrap();
    assert_eq!(expected.samples, input.len() as u64 / 2);
    assert_eq!((expected.locks, expected.losses), (2, 1));
    assert_eq!(baseline[0].state, State::Candidate);
    assert_eq!(baseline[0].sample, 37.);
    assert_eq!(baseline[0].decision_sample_exclusive, 3 * N as u64);
    assert_eq!(baseline[4].state, State::Locked);
    assert!(baseline.iter().any(|e| e.state == State::Miss));
    assert!(baseline
        .windows(2)
        .all(|w| w[0].decision_sample_exclusive < w[1].decision_sample_exclusive));
    for chunk_samples in [17, 9991, 1_048_576] {
        let mut rows = vec![];
        let got = process(
            Split(&input),
            Config {
                chunk_samples,
                ..config()
            },
            &cancel,
            |e| {
                rows.push(e);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(expected, got);
        assert_eq!(baseline, rows);
    }
}

#[test]
fn no_lock_from_search_alone_and_no_fabricated_tail() {
    let mut input = samples();
    input[6 * N..].fill(0);
    let cancel = AtomicBool::new(false);
    let mut rows = vec![];
    let summary = process(
        &input[..],
        Config {
            duration_ms: 11,
            ..config()
        },
        &cancel,
        |e| {
            rows.push(e);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        (summary.samples, summary.locks, summary.losses),
        (11 * N as u64, 0, 0)
    );
    assert_eq!(rows[0].state, State::Candidate);
    assert_eq!(rows[1].state, State::Rejected);
    assert!(rows
        .iter()
        .all(|e| e.decision_sample_exclusive <= summary.samples));
    for bad in [&input[..0], &input[..input.len() - 1]] {
        assert_eq!(
            process(bad, config(), &cancel, |_| Ok(()))
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
    }
}

#[test]
fn rejects_invalid_inputs_before_reading_and_cancels_during_replay() {
    let cancel = AtomicBool::new(false);
    let cfg = config();
    for bad in [
        Config {
            key: SignalKey::new(SignalId::GpsL1Ca, 1).unwrap(),
            ..cfg
        },
        Config {
            sample_rate_hz: FS + 1,
            ..cfg
        },
        Config {
            chunk_samples: 0,
            ..cfg
        },
        Config {
            if_hz: f64::NAN,
            ..cfg
        },
        Config {
            if_hz: -4_091_000.,
            ..cfg
        },
        Config { retry_ms: 0, ..cfg },
        Config {
            doppler_max_hz: 999,
            ..cfg
        },
        Config {
            min_peak_ratio: f64::NAN,
            ..cfg
        },
    ] {
        assert_eq!(
            process(io::empty(), bad, &cancel, |_| unreachable!())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
    }
    let input = samples();
    let error = process(&input[..], cfg, &cancel, |e| {
        if e.state == State::Locked {
            cancel.store(true, Ordering::Release);
        }
        Ok(())
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Interrupted);
    assert_eq!(
        process(io::empty(), cfg, &cancel, |_| unreachable!())
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

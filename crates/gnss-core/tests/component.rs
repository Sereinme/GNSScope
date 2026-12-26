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
fn pilot_only_never_confirms_data_even_on_large_cross_correlation_peaks() {
    // A pure, unmodulated-by-data G18 pilot has a strong wrong-code peak
    // thousands of chips from its own origin. Repeat after pilot lock.
    for prn in [4, 18, 26, 28] {
        let d = SignalKey::new(SignalId::GpsL1Cd, prn).unwrap();
        let p = SignalKey::new(SignalId::GpsL1Cp, prn).unwrap();
        let pilot = Replica::new(p).unwrap().waveform;
        let overlay = p.secondary_code().unwrap();
        let cfg = Config {
            doppler_max_hz: 50,
            retry_ms: 80,
            ..Config::new(d, 4_092_000)
        };
        let iq: Vec<_> = overlay[..27]
            .iter()
            .flat_map(|&sign| {
                pilot
                    .iter()
                    .step_by(3)
                    .flat_map(move |&x| [(sign * x * 64) as u8, 0])
            })
            .collect();
        let summaries = process_bank(
            &iq[..],
            cfg,
            &[d, p],
            false,
            &AtomicBool::new(false),
            |rows, _| {
                assert!(rows.iter().all(|r| r.key != d || r.state != State::Locked));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            (summaries[0].locks, summaries[1].locks),
            (0, 1),
            "G{prn:02}"
        );
        assert!(summaries[0].searches >= 3);
    }
}

#[test]
fn displaced_pilot_cannot_permanently_mask_an_independent_data_peak() {
    const N: usize = 40920;
    let d = SignalKey::new(SignalId::GpsL1Cd, 18).unwrap();
    let p = SignalKey::new(SignalId::GpsL1Cp, 18).unwrap();
    let data = Replica::new(d).unwrap().waveform;
    let pilot = Replica::new(p).unwrap().waveform;
    let overlay = p.secondary_code().unwrap();
    let cfg = Config {
        doppler_max_hz: 50,
        retry_ms: 40,
        ..Config::new(d, 4_092_000)
    };
    // Introduce the data after pilot lock, two chips later than the pilot.
    // A guided search never includes this path. A blind scan sees both.
    let iq: Vec<_> = (0..N * 82)
        .flat_map(|i| {
            let mut x = 44 * pilot[(i % N) * 3] * overlay[i / N];
            if i >= N * 8 + 8 {
                x += 24 * data[((i - 8) % N) / 2];
            }
            [x as u8, 0]
        })
        .collect();
    let mut first = None;
    let sums = process_bank(
        &iq[..],
        cfg,
        &[p, d],
        true,
        &AtomicBool::new(false),
        |rows, _| {
            for r in rows
                .iter()
                .filter(|r| r.key == d && r.state == State::Locked)
            {
                first.get_or_insert(r.decision_sample_exclusive);
                assert!((r.sample.rem_euclid(N as f64) - 8.).abs() < 1.);
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!((sums[0].locks, sums[1].locks), (1, 1));
    assert!(first.unwrap() > 60 * N as u64);
}

#[test]
fn paired_retries_use_only_past_same_satellite_pilots_and_still_confirm_data() {
    use std::f64::consts::TAU;
    const PERIOD: usize = 40920;
    let d = SignalKey::new(SignalId::GpsL1Cd, 18).unwrap();
    let p = SignalKey::new(SignalId::GpsL1Cp, 18).unwrap();
    let data = Replica::new(d).unwrap().waveform;
    let pilot = Replica::new(p).unwrap().waveform;
    let overlay = p.secondary_code().unwrap();
    let cfg = Config {
        doppler_max_hz: 50,
        retry_ms: 100,
        if_hz: -127.5,
        ..Config::new(d, 4_092_000)
    };
    // Start on pilot only, add alternating data, remove just the data,
    // then lose both components. The non-integer IF matters across windows.
    let iq: Vec<_> = (0..PERIOD * 68)
        .flat_map(|i| {
            let (k, j) = (i / PERIOD, i % PERIOD);
            let mut x = 44 * pilot[j * 3] * overlay[k];
            if (10..23).contains(&k) || k >= 34 {
                x += if k % 2 == 0 { 24 } else { -24 } * data[j / 2];
            }
            if (45..49).contains(&k) {
                x = 0;
            }
            let (s, c) =
                (TAU * (cfg.if_hz + 12.) * i as f64 / f64::from(cfg.sample_rate_hz)).sin_cos();
            [c, s].map(|v| (v * f64::from(x)).round() as i8 as u8)
        })
        .collect();
    let mut baseline = None;
    for (parallel, chunk_samples) in [(false, 1_048_576), (true, 65537), (false, 1703)] {
        let mut keys = [d, p, SignalKey::new(SignalId::GpsL1Cd, 19).unwrap()];
        if parallel {
            keys.reverse();
        }
        let mut all = vec![];
        let mut summaries = process_bank(
            &iq[..],
            Config {
                chunk_samples,
                ..cfg
            },
            &keys,
            parallel,
            &AtomicBool::new(false),
            |rows, _| {
                all.extend_from_slice(rows);
                Ok(())
            },
        )
        .unwrap();
        if parallel {
            summaries.reverse();
        }
        assert_eq!(
            summaries
                .iter()
                .map(|s| (s.locks, s.losses))
                .collect::<Vec<_>>(),
            [(3, 2), (2, 1), (0, 0)]
        );
        let rows: Vec<_> = all.iter().filter(|r| r.key == d).collect();
        let first = rows
            .iter()
            .position(|r| r.state == State::Candidate)
            .unwrap();
        assert!((rows[first].doppler_hz - 12.).abs() < 2.);
        assert_eq!(rows[first + 4].state, State::Locked);
        assert!(rows[first + 1..first + 4]
            .iter()
            .all(|r| r.state == State::Confirming));
        assert!(rows.iter().filter(|r| r.state == State::Locked).all(|r| {
            let k = (r.sample / PERIOD as f64).round() as usize;
            (16..23).contains(&k) || (34..45).contains(&k) || k >= 55
        }));
        let result = (summaries, all);
        if let Some(expected) = &baseline {
            assert_eq!(&result, expected);
        } else {
            baseline = Some(result);
        }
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

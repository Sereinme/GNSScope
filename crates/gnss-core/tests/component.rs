use gnss_core::{
    receiver::component::{process, Config, State},
    signal::{Replica, SignalId, SignalKey},
};
use std::{
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

const FS: u32 = 8_184_000;
const N: usize = 8184;

fn config() -> Config {
    Config {
        doppler_max_hz: 1000,
        retry_ms: 8,
        ..Config::new(SignalKey::b1i(6).unwrap(), FS)
    }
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

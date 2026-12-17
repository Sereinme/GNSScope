//! Opt-in release checks for the local S1 recording. S1 is only an oracle here.
use gnss_core::l2cm::{preview, Config, Epoch, EventKind, State, Update, SAMPLE_RATE};
use std::cell::Cell;
use std::path::PathBuf;

fn root() -> PathBuf {
    std::env::var_os("GNSSCOPE_S1_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

fn recording() -> PathBuf {
    root().join("data/labsat4/File_L2C.dat")
}

#[test]
#[ignore = "requires LabSat4 L2C and the S1 G28 epoch CSV"]
fn g28_full_and_blind_recovery() {
    let csv = std::fs::read_to_string(root().join("target/rc070/signals/CM_28.csv")).unwrap();
    let reference: Vec<(u64, f64)> = csv
        .lines()
        .skip(1)
        .map(|line| {
            let mut fields = line.split(',');
            (
                fields.nth(1).unwrap().parse().unwrap(),
                fields.nth(3).unwrap().parse().unwrap(),
            )
        })
        .collect();
    assert_eq!(reference.len(), 5482);
    let mut clean = Vec::<Epoch>::new();
    for (chunk_samples, start, end) in [
        (65536, 0, 0),
        (
            137113,
            31 * SAMPLE_RATE,
            31 * SAMPLE_RATE + 240 * SAMPLE_RATE / 1000,
        ),
        (102371, 794462777, 797462993),
    ] {
        let interrupted = end > start;
        let cfg = Config {
            chunk_samples,
            interruption: interrupted.then_some(start..end),
            ..Config::default()
        };
        println!("{cfg:?}");
        let mut events = vec![];
        let mut last = 0;
        let mut max_error = 0_f64;
        let mut count = 0;
        let summary = preview(
            recording(),
            &cfg,
            || false,
            |update| match update {
                Update::Event(e) => {
                    println!("{e:?}");
                    events.push(e);
                }
                Update::Progress {
                    processed_samples,
                    total_samples,
                } => {
                    assert!(processed_samples > last && processed_samples <= total_samples);
                    last = processed_samples;
                }
                Update::Epoch(e) => {
                    let block = (e.sample / 204600) as usize;
                    assert_eq!(e.delay_samples, (e.sample % 204600) as u32);
                    if e.state == State::Locked {
                        let (sample, hz) = reference[block];
                        assert!(sample.abs_diff(e.sample) <= 1);
                        max_error = max_error.max((hz - e.doppler_hz).abs());
                        assert!(e.ratio >= 12. && e.coherence >= 0.8);
                        if interrupted {
                            assert!(!(start..end).contains(&e.sample));
                        }
                    }
                    if !interrupted {
                        assert_eq!(block, count);
                        clean.push(e);
                    } else if e.sample + 204603 < start {
                        assert_eq!(clean[count], e, "chunk boundary changed tracking");
                    }
                    count += 1;
                }
            },
        )
        .unwrap();
        println!("{summary:?} max S1 frequency error {max_error} Hz");
        assert_eq!(summary.total_samples, 1121845248);
        assert_eq!(last, summary.total_samples);
        assert_eq!(summary.processed_samples, last);
        assert!(!summary.cancelled && summary.state == State::Locked);
        assert!(max_error < 2.5);
        let scan = summary.last_search.unwrap();
        assert!(scan.power_bytes <= 2 * 204600 * 4);
        assert!(scan.full.lag.abs_diff(scan.segmented.lag) <= 1);
        assert_eq!(summary.trial_failures, 0);
        assert_eq!(summary.losses, u32::from(interrupted));
        assert_eq!(summary.reacquisition_candidates, u32::from(interrupted));
        assert_eq!(summary.reacquisitions, u32::from(interrupted));
        assert_eq!(events[0].decision_sample_exclusive, 409200);
        assert!(events
            .windows(2)
            .all(|w| w[1].decision_sample_exclusive > w[0].decision_sample_exclusive));
        for e in &events {
            assert!(e.sample < e.decision_sample_exclusive && e.decision_sample_exclusive <= last);
            if matches!(e.kind, EventKind::Locked | EventKind::Lost) {
                assert!((204600..=204606).contains(&(e.decision_sample_exclusive - e.sample)));
            }
        }
        let sequence: Vec<_> = events.iter().map(|e| e.kind).collect();
        use EventKind::*;
        if interrupted {
            assert_eq!(sequence, [Acquired, Locked, Lost, Reacquired, Locked]);
            assert!((start..end).contains(&events[2].sample));
            assert!(scan.window_start >= end);
            assert_eq!(
                events[3].decision_sample_exclusive,
                scan.window_start + 409200
            );
            let (_, hz) = reference[(events[3].sample / 204600) as usize];
            assert!((events[3].doppler_hz - hz).abs() <= 12.5);
            if scan.full.doppler_hz != scan.segmented.doppler_hz {
                assert_eq!(events[3].doppler_hz, scan.segmented.doppler_hz);
                assert_eq!(events[3].ratio, scan.segmented.ratio);
            }
            assert!(events[4].decision_sample_exclusive - end < SAMPLE_RATE / 8);
            assert!((end..end + SAMPLE_RATE / 10).contains(&events[3].sample));
            assert!(
                events[4].sample > events[3].sample && events[4].sample < end + SAMPLE_RATE / 5
            );
            assert!(summary.locked_epochs >= 5460);
        } else {
            assert_eq!(sequence, [Acquired, Locked]);
            assert_eq!(summary.epochs, reference.len() as u64);
            assert_eq!(summary.locked_epochs, summary.epochs - 2);
            assert!(events[0].sample.abs_diff(reference[0].0) <= 1);
            assert!((events[0].doppler_hz - reference[0].1).abs() <= 12.5);
        }
    }
}

#[test]
#[ignore = "requires LabSat4 L2C"]
fn failed_initial_trial_is_not_a_loss() {
    let cfg = Config {
        interruption: Some(204600..SAMPLE_RATE),
        ..Config::default()
    };
    let stop = Cell::new(false);
    let mut kinds = vec![];
    let result = preview(
        recording(),
        &cfg,
        || stop.get(),
        |update| {
            if let Update::Event(e) = update {
                println!("{e:?}");
                kinds.push(e.kind);
                if e.kind == EventKind::TrialFailed {
                    stop.set(true);
                }
            }
        },
    )
    .unwrap();
    assert_eq!(kinds, [EventKind::Acquired, EventKind::TrialFailed]);
    assert_eq!(result.trial_failures, 1);
    assert_eq!(
        (result.losses, result.reacquisitions, result.locked_epochs),
        (0, 0, 0)
    );
    assert_eq!(result.state, State::Searching);
}

#[test]
#[ignore = "requires LabSat4 L2C"]
fn g32_and_cancellation() {
    let cfg = Config {
        prn: 32,
        chunk_samples: 409200,
        ..Config::default()
    };
    let mut calls = 0;
    let partial = preview(
        recording(),
        &cfg,
        || {
            calls += 1;
            calls > 16
        },
        |u| {
            assert!(matches!(u, Update::Progress { .. }));
        },
    )
    .unwrap();
    assert!(
        partial.cancelled && partial.processed_samples == 409200 && partial.last_search.is_none()
    );
    let stop = Cell::new(false);
    let partial = preview(
        recording(),
        &cfg,
        || stop.get(),
        |u| {
            if let Update::Epoch(e) = u {
                if e.state == State::Locked {
                    // S1 CM_pcps.csv, G32. S1 used five-sample delay bins.
                    assert!(e.delay_samples.abs_diff(39585) <= 5);
                    assert!((e.doppler_hz + 1225.).abs() < 15.);
                    stop.set(true);
                }
                assert!(e.sample < SAMPLE_RATE);
            }
        },
    )
    .unwrap();
    println!("{partial:?}");
    assert!(partial.cancelled && partial.locked_epochs == 1 && partial.key.prn() == 32);
}

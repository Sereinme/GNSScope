//! Full search controls. Run with --release --test l2c_tracking -- --include-ignored.
use gnss_core::l2cm::multi::{track, Symbol};
use std::{
    fs,
    io::{self, Read, Write},
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

const N: usize = 204600;

fn root() -> PathBuf {
    std::env::var_os("GNSSCOPE_S1_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

struct Input(PathBuf);
impl Input {
    fn new(data: &[u8]) -> Self {
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("l2c-{}.iq", fastrand::u64(..)));
        fs::File::create_new(&path)
            .unwrap()
            .write_all(data)
            .unwrap();
        Self(path)
    }
}
impl Drop for Input {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn collect(path: &std::path::Path) -> Vec<Symbol> {
    let mut symbols = Vec::new();
    let mut last = 0;
    let mut previous = [-1.; 33];
    track(path, &AtomicBool::new(false), |n, batch| {
        assert!(n > last);
        last = n;
        for s in batch {
            let prev = &mut previous[s.prn as usize];
            assert!(s.sample > *prev && s.sample < n as f64 && s.locked && s.cn0_dbhz.is_finite());
            assert_eq!(s.cl_locked, s.cl_phase.is_some());
            *prev = s.sample;
        }
        symbols.extend_from_slice(batch);
    })
    .unwrap();
    assert_eq!(last, fs::metadata(path).unwrap().len() / 2);
    assert!(symbols.windows(2).all(|w| w[0].sample <= w[1].sample));
    symbols
}

#[test]
fn truncated_pair_and_cancel() {
    let odd = Input::new(&[1, 2, 3]);
    let fail = |flag| {
        track(&odd.0, &AtomicBool::new(flag), |_, _| panic!())
            .unwrap_err()
            .kind()
    };
    assert_eq!(fail(false), io::ErrorKind::InvalidData);
    assert_eq!(fail(true), io::ErrorKind::Interrupted);
}

#[test]
#[ignore = "release full search over deterministic noise"]
fn noise_progress_and_cancellation() {
    let mut bytes = vec![0; 32 * N];
    fastrand::Rng::with_seed(90210).fill(&mut bytes);
    let input = Input::new(&bytes);
    assert!(collect(&input.0).is_empty());
    let flag = AtomicBool::new(false);
    let mut callbacks = 0;
    let result = track(&input.0, &flag, |n, batch| {
        assert!(batch.is_empty() && n > 0 && n < 16 * N as u64);
        callbacks += 1;
        flag.store(true, Ordering::Relaxed);
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(callbacks, 1);
}

#[test]
#[ignore = "release synthetic CM with interrupted and unsynchronized CL"]
fn independent_pilot_gate() {
    // G07 starts at CL segment 72, wraps, then loses the pilot alone.
    // Repeating the same strong CL segment cannot establish progression.
    let generate = |mut r: u32, len: usize| -> Vec<i8> {
        (0..len)
            .map(|_| {
                let bit = r & 1;
                r = (r >> 1) ^ (bit * 0o445112474);
                1 - 2 * bit as i8
            })
            .collect()
    };
    let cm = generate(0o124510070, 10230);
    let cl = generate(0o652521276, 767250);
    let mut rng = fastrand::Rng::with_seed(874);
    let delay = 1234;
    let mut iq = vec![0u8; 2 * (32 * N + delay + 2)];
    let mut previous = 0;
    for (k, pair) in iq[2 * delay..]
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .take(32 * N)
        .enumerate()
    {
        let epoch = k / N;
        let chip = k % N / 20;
        let phase = if (12..20).contains(&epoch) {
            10
        } else {
            (72 + epoch) % 75
        };
        let value = if k % 20 < 10 {
            cm[chip] * if epoch.is_multiple_of(3) { -1 } else { 1 }
        } else if (8..12).contains(&epoch) {
            0
        } else {
            cl[phase * 10230 + chip]
        };
        // Integrate a rectangular waveform delayed by one third of a sample.
        pair[0] = (rng.i8(-48..=48) + 2 * value + previous) as u8;
        previous = value;
        pair[1] = rng.i8(-48..=48) as u8;
    }
    let input = Input::new(&iq);
    let all = collect(&input.0);
    assert_eq!(all.len(), 32);
    let mean_delay = all
        .iter()
        .enumerate()
        .map(|(i, s)| s.sample - (i * N + delay) as f64)
        .sum::<f64>()
        / 32.;
    assert!(
        (mean_delay - 1. / 3.).abs() < 0.2,
        "fractional delay {mean_delay}"
    );
    for (epoch, s) in all.iter().enumerate() {
        assert_eq!((s.prn, s.segment), (7, 0));
        assert!((s.sample - (delay + epoch * N) as f64).abs() < 1.);
        assert_eq!(
            s.soft.is_sign_positive() == all[0].soft.is_sign_positive(),
            epoch.is_multiple_of(3)
        );
        if (2..8).contains(&epoch) || epoch >= 26 {
            assert_eq!(s.cl_phase, Some(((72 + epoch) % 75) as u8));
        }
        if epoch < 2 || (8..20).contains(&epoch) {
            assert_eq!(s.cl_phase, None);
        }
    }
}

#[test]
#[ignore = "requires local S1 LabSat4 and G28 reference"]
fn s1_complete_and_interrupted() {
    let path = root().join("data/labsat4/File_L2C.dat");
    let all = collect(&path);
    let reference = fs::read_to_string(root().join("target/rc070/signals/CM_28.csv")).unwrap();
    let frames = fs::read_to_string(root().join("target/rc070/signals/CM_cnav.csv")).unwrap();
    let epoch: usize = frames
        .lines()
        .nth(1)
        .unwrap()
        .split(',')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    let expected = reference.lines().count() - 1;
    let sats = [3, 10, 25, 26, 28, 29, 31, 32];
    assert_eq!(all.len(), sats.len() * expected);
    for prn in sats {
        let arc: Vec<_> = all.iter().filter(|s| s.prn == prn).collect();
        assert_eq!(arc.len(), expected);
        let mut decoder = gnss_core::nav::cnav::Decoder::new(prn);
        let decoded = arc
            .iter()
            .filter_map(|s| decoder.push(s.sample, s.soft))
            .collect::<Vec<_>>();
        assert_eq!(decoded.len(), 8);
        assert!(decoded
            .windows(2)
            .all(|w| w[1].next_tow_s == w[0].next_tow_s + 12));
        assert!(decoded.iter().all(|f| arc
            .iter()
            .any(|s| s.sample == f.start_sample && s.cl_phase == Some(0))));
        for (i, s) in arc.iter().enumerate() {
            assert_eq!(s.segment, 0);
            assert_eq!(
                s.cl_phase,
                (i >= 2).then_some(((i + 75 - epoch % 75) % 75) as u8)
            );
        }
        if prn == 28 {
            for (i, line) in reference.lines().skip(1).enumerate() {
                let cols: Vec<_> = line.split(',').collect();
                assert!((arc[i].sample - cols[1].parse::<f64>().unwrap()).abs() < 1.);
                if i > 0 {
                    assert_eq!(arc[i - 1].soft * arc[i].soft < 0., cols[10] == "1");
                }
            }
        }
    }
    let mut data = vec![0; 2 * 64 * N];
    fs::File::open(path).unwrap().read_exact(&mut data).unwrap();
    // End the prefix exactly at a symbol boundary. No early/late tap may
    // change when additional IQ becomes available in the longer recording.
    let cut = all
        .iter()
        .find(|s| s.sample > (42 * N) as f64)
        .unwrap()
        .sample
        .round() as usize
        + N;
    let prefix = collect(&Input::new(&data[..2 * cut]).0);
    assert!(prefix.len() > 40 * sats.len());
    for (a, b) in prefix.iter().zip(&all) {
        assert_eq!(
            (
                a.prn,
                a.sample,
                a.soft,
                a.cn0_dbhz,
                a.doppler_hz,
                a.cl_phase
            ),
            (
                b.prn,
                b.sample,
                b.soft,
                b.cn0_dbhz,
                b.doppler_hz,
                b.cl_phase
            )
        );
    }
    data[2 * 13 * N..2 * 27 * N].fill(0);
    let clip = Input::new(&data);
    let changed = collect(&clip.0);
    for prn in sats {
        let arc: Vec<_> = changed.iter().filter(|s| s.prn == prn).collect();
        assert!(arc
            .iter()
            .all(|s| s.sample < (13 * N) as f64 || s.sample >= (27 * N) as f64));
        let second = arc.iter().position(|s| s.segment == 1).unwrap();
        assert!(second > 0 && !arc[second].cl_locked && !arc[second + 1].cl_locked);
        assert_eq!(arc.last().unwrap().segment, 1);
        assert!(arc.last().unwrap().cl_locked);
        eprintln!("G{prn:02} resumed at {}", arc[second].sample);
    }
}

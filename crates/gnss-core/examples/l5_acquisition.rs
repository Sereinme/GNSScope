//! Release regression and timing driver. Set L5_REPLICAS to the independent
//! PocketSDR replicas.bin (NH10, NH20, then interleaved I5/Q5 by PRN).
//! Run with `matrix`, `holdout`, `bench INPUT.dat`, or `scan INPUT.dat`. `report` runs
//! the same matrix without failing on baseline false locks or misses.
use gnss_core::l5::{self, Event, FS};
use num_complex::Complex32 as Z;
use std::{
    fs::File,
    io::{self, Read},
    sync::atomic::AtomicBool,
    time::Instant,
};

const MS: usize = 30690;
#[derive(Clone, Copy)]
struct Source {
    prn: u8,
    amplitude: f64,
    delay: usize,
    hz: f64,
    nh: usize,
    data: bool,
}

// Sample each MS from the continuous transmit clock. Separate NH phases,
// sign sequences and RF rotations, independent of receiver code generators.
fn add(x: &mut [i16], codes: &[i8], s: Source, from: usize, to: usize) {
    let i0 = 30 + (s.prn as usize - 1) * 20460;
    let rate = 1. + s.hz / 1_176_450_000.;
    let phase = std::f64::consts::TAU * s.hz / FS as f64;
    for m in from..to {
        let mut rotor = num_complex::Complex64::from_polar(s.amplitude, phase * (m * MS) as f64);
        let step = num_complex::Complex64::from_polar(1., phase);
        for (k, pair) in x[2 * m * MS..2 * (m + 1) * MS]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .enumerate()
        {
            let t = (((m * MS + k) as f64 - s.delay as f64) * rate).round() as i64;
            let chip = t.rem_euclid(MS as i64) as usize / 3;
            let j = t.div_euclid(MS as i64) + s.nh as i64 + 40;
            let q = codes[i0 + 10230 + chip] * codes[10 + j as usize % 20];
            let i = if s.data {
                codes[i0 + chip] * codes[j as usize % 10] * if (j / 10) % 3 == 0 { -1 } else { 1 }
            } else {
                0
            };
            let z = rotor * num_complex::Complex64::new(i as f64, q as f64);
            pair[0] += z.re.round() as i16;
            pair[1] += z.im.round() as i16;
            rotor *= step;
        }
    }
}

fn matrix(strict: bool, holdout: bool) -> io::Result<()> {
    let codes: Vec<i8> = std::fs::read(std::env::var_os("L5_REPLICAS").expect("L5_REPLICAS"))?
        .into_iter()
        .map(|b| b as i8)
        .collect();
    assert_eq!(codes.len(), 30 + 32 * 20460);
    let a = Source {
        prn: 7,
        amplitude: 48.,
        delay: 301,
        hz: 0.,
        nh: 2,
        data: true,
    };
    let b = Source {
        prn: 19,
        amplitude: 3.,
        delay: 17361,
        hz: 0.,
        nh: 13,
        data: true,
    };
    let c = Source {
        prn: 31,
        amplitude: 15.,
        delay: 9417,
        hz: -1250.,
        nh: 17,
        data: true,
    };
    let mut total = [0; 5];
    let mut run = |name: &str,
                   ms: usize,
                   noise: i16,
                   signals: &[(Source, usize, usize)]|
     -> io::Result<()> {
        let mut x = vec![0i16; ms * MS * 2];
        for &(s, from, to) in signals {
            add(&mut x, &codes, s, from, to);
        }
        let mut rng = fastrand::Rng::with_seed(if holdout { 0x5a17_063d } else { 705_2026 });
        let iq: Vec<u8> = x
            .into_iter()
            .map(|v| (v + rng.i16(-noise..=noise)).clamp(-128, 127) as i8 as u8)
            .collect();
        // A previously unseen PRN that starts after the first sweep is an
        // interferer only. Its first scheduled blind search is at 5 s.
        let scheduled = |s: Source| {
            signals
                .iter()
                .any(|(p, start, _)| p.prn == s.prn && *start == 0)
        };
        let mut expected: Vec<_> = signals
            .iter()
            .copied()
            .filter(|(s, _, _)| scheduled(*s))
            .collect();
        let mut false_locks = 0;
        let mut bad_state = 0;
        let mut late_losses = 0;
        let mut segments = [0; 33];
        let mut losses = vec![];
        let mut locks = vec![];
        let mut searches = vec![];
        let mut retained = vec![];
        let start = Instant::now();
        l5::process(&iq[..], &AtomicBool::new(false), |e| {
            let end = e.sample as usize / MS;
            for ch in &e.channels {
                let active = signals
                    .iter()
                    .find(|(s, from, to)| s.prn == ch.prn && *from < end && end <= *to);
                if let Some((s, _, _)) = active {
                    let block = ((ch.sample - s.delay as f64) * (1. + s.hz / 1_176_450_000.)
                        / MS as f64)
                        .round() as i64;
                    if (ch.doppler_hz - s.hz).abs() > 20.
                        || (block + s.nh as i64).rem_euclid(20) != ch.nh20 as i64
                    {
                        bad_state += 1;
                    }
                } else if signals
                    .iter()
                    .any(|(s, _, to)| s.prn == ch.prn && *to < end)
                {
                    late_losses += 1;
                }
            }
            for ev in e.events {
                match ev {
                    Event::Lock {
                        prn,
                        sample,
                        segment,
                    } => {
                        assert_eq!(segment, segments[prn as usize]);
                        segments[prn as usize] += 1;
                        let ms = sample as usize / MS;
                        let lag = sample as usize % MS;
                        let ok = expected.iter().position(|(s, from, to)| {
                            let predicted = (s.delay as f64
                                - ms as f64 * MS as f64 * s.hz / 1_176_450_000.)
                                .round() as i64;
                            let d = (lag as i64 - predicted).rem_euclid(MS as i64);
                            s.prn == prn && (*from..*to).contains(&ms) && d.min(MS as i64 - d) <= 2
                        });
                        if let Some(k) = ok {
                            expected.remove(k);
                        } else {
                            false_locks += 1;
                        }
                        locks.push((prn, ms, lag, segment));
                    }
                    Event::Loss { prn, sample } => losses.push((prn, sample as usize / MS)),
                    Event::Search { sample, peak } if sample != 0 => {
                        searches.push((sample / FS, peak.prn))
                    }
                    _ => (),
                }
            }
            retained = e.channels.iter().map(|s| s.prn).collect();
            Ok(())
        })?;
        let missing = expected.len();
        let mut want: Vec<_> = signals
            .iter()
            .filter(|(s, _, end)| *end == ms && scheduled(*s))
            .map(|(s, _, _)| s.prn)
            .collect();
        want.sort();
        let wrong = usize::from(want != retained);
        println!("{name} false={false_locks} missed={missing} wrong_final={wrong} bad_state={bad_state} absent_epochs={late_losses} locks={locks:?} losses={losses:?} retained={retained:?} retries={searches:?} seconds={:.4}",start.elapsed().as_secs_f64());
        total[0] += false_locks;
        total[1] += missing;
        total[2] += wrong;
        total[3] += bad_state;
        total[4] += late_losses;
        Ok(())
    };
    let n = 200;
    if holdout {
        // Separate PRNs, noise stream, code delays, NH alignments and Dopplers.
        let x = Source {
            prn: 4,
            amplitude: 39.,
            delay: 14352,
            hz: 500.,
            nh: 7,
            data: true,
        };
        let y = Source {
            prn: 23,
            amplitude: 3.,
            delay: 5841,
            hz: -1000.,
            nh: 16,
            data: true,
        };
        let z = Source {
            prn: 15,
            amplitude: 11.,
            delay: 25007,
            hz: 1500.,
            nh: 0,
            data: true,
        };
        run("hold-noise", n, 41, &[])?;
        run("hold-strong", n, 9, &[(Source { hz: -2630., ..x }, 0, n)])?;
        run("hold-near", n, 13, &[(x, 0, n), (y, 0, n)])?;
        run(
            "hold-shared",
            n,
            11,
            &[(x, 0, n), (Source { hz: x.hz, ..y }, 0, n)],
        )?;
        run(
            "hold-three",
            n,
            17,
            &[(x, 0, n), (z, 0, n), (Source { amplitude: 8., ..y }, 0, n)],
        )?;
        run("hold-drop", 1200, 11, &[(x, 0, 1200), (z, 0, 400)])?;
        run(
            "hold-back",
            1200,
            11,
            &[
                (x, 0, 1200),
                (z, 0, 400),
                (Source { amplitude: 3., ..z }, 1000, 1200),
            ],
        )?;
        run(
            "hold-rise",
            1200,
            10,
            &[
                (z, 0, 1200),
                (Source { amplitude: 8., ..y }, 0, 400),
                (x, 800, 1200),
            ],
        )?;
        println!("holdout [false, missed, wrong_final, bad_state, absent_epochs]={total:?}");
        assert_eq!(total, [0; 5]);
        return Ok(());
    }
    run("blank", n, 0, &[])?;
    run("noise", n, 70, &[])?;
    run("single", n, 0, &[(a, 0, n)])?;
    run(
        "pilot-only",
        n,
        0,
        &[(
            Source {
                prn: 21,
                delay: 0,
                data: false,
                ..a
            },
            0,
            n,
        )],
    )?;
    run(
        "off-bin",
        n,
        6,
        &[(
            Source {
                prn: 12,
                delay: 21600,
                hz: 1750.,
                ..a
            },
            0,
            n,
        )],
    )?;
    run("weak-only", n, 24, &[(b, 0, n)])?;
    run(
        "three",
        n,
        18,
        &[
            (
                Source {
                    amplitude: 17.,
                    ..a
                },
                0,
                n,
            ),
            (
                Source {
                    amplitude: 11.,
                    ..b
                },
                0,
                n,
            ),
            (c, 0, n),
        ],
    )?;
    run("same-hz", n, 16, &[(a, 0, n), (b, 0, n)])?;
    run(
        "same-delay",
        n,
        16,
        &[
            (a, 0, n),
            (
                Source {
                    delay: a.delay,
                    ..b
                },
                0,
                n,
            ),
        ],
    )?;
    run(
        "other-hz",
        n,
        16,
        &[
            (a, 0, n),
            (
                Source {
                    hz: 2000.,
                    delay: 30012,
                    ..b
                },
                0,
                n,
            ),
        ],
    )?;
    run(
        "off-grid-pair",
        n,
        18,
        &[
            (
                Source {
                    hz: -1730.,
                    delay: 20210,
                    ..a
                },
                0,
                n,
            ),
            (
                Source {
                    hz: 1230.,
                    delay: 24,
                    ..b
                },
                0,
                n,
            ),
        ],
    )?;
    run(
        "near-limit",
        n,
        12,
        &[(a, 0, n), (Source { amplitude: 5., ..b }, 0, n)],
    )?;
    run(
        "weak-pilot",
        n,
        18,
        &[
            (Source { data: false, ..a }, 0, n),
            (
                Source {
                    prn: 29,
                    data: false,
                    amplitude: 2.,
                    delay: 26991,
                    nh: 5,
                    ..b
                },
                0,
                n,
            ),
        ],
    )?;
    run(
        "strong-zero-noise",
        n,
        0,
        &[(
            Source {
                prn: 14,
                hz: 2170.,
                delay: 10197,
                ..a
            },
            0,
            n,
        )],
    )?;
    run(
        "two-strong",
        n,
        14,
        &[
            (
                Source {
                    prn: 21,
                    amplitude: 31.,
                    delay: 15772,
                    hz: 1000.,
                    ..a
                },
                0,
                n,
            ),
            (
                Source {
                    prn: 13,
                    amplitude: 27.,
                    hz: -1500.,
                    ..b
                },
                0,
                n,
            ),
        ],
    )?;
    run(
        "partial-retry",
        1200,
        10,
        &[
            (a, 0, 1200),
            (
                Source {
                    amplitude: 12.,
                    ..b
                },
                0,
                400,
            ),
        ],
    )?;
    run(
        "return",
        1200,
        10,
        &[
            (a, 0, 1200),
            (
                Source {
                    amplitude: 12.,
                    ..b
                },
                0,
                400,
            ),
            (b, 1000, 1200),
        ],
    )?;
    run(
        "new-interferer",
        1200,
        8,
        &[
            (Source { amplitude: 9., ..c }, 0, 1200),
            (
                Source {
                    amplitude: 12.,
                    ..b
                },
                0,
                400,
            ),
            (a, 800, 1200),
        ],
    )?;
    run(
        "hidden-pilot",
        1200,
        12,
        &[
            (Source { amplitude: 2., ..c }, 0, 1200),
            (Source { amplitude: 6., ..b }, 0, 400),
            (Source { data: false, ..a }, 800, 1200),
        ],
    )?;
    run(
        "hidden-data",
        1200,
        15,
        &[
            (Source { amplitude: 2., ..c }, 0, 1200),
            (Source { amplitude: 6., ..b }, 0, 400),
            (a, 800, 1200),
        ],
    )?;
    assert_eq!(
        l5::process(io::empty(), &AtomicBool::new(false), |_| panic!())
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    println!(
        "total false={} missed={} wrong_final={} bad_state={} absent_epochs={}",
        total[0], total[1], total[2], total[3], total[4]
    );
    if strict {
        assert_eq!(total, [0; 5]);
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next().expect("matrix, scan or bench");
    if mode == "matrix" || mode == "report" || mode == "holdout" {
        return matrix(mode != "report", mode == "holdout");
    }
    let mut file = File::open(args.next().expect("IQ path"))?;
    let start = Instant::now();
    if mode == "scan" {
        let mut buf = vec![0; MS * 24];
        let mut sum = 0.;
        let prns: Vec<_> = (1..=32).collect();
        for _ in 0..8 {
            file.read_exact(&mut buf)?;
            let iq: Vec<_> = buf
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| Z::new(p[0] as i8 as f32, p[1] as i8 as f32))
                .collect();
            for peak in l5::search(&iq, &prns) {
                sum += peak.ratio;
            }
        }
        println!(
            "scan seconds={:.6} checksum={sum:.12}",
            start.elapsed().as_secs_f64()
        );
        return Ok(());
    }
    assert_eq!(mode, "bench");
    let mut last = start;
    let mut sweep = 0.;
    let mut count = [0u64; 6];
    let n = l5::process(file, &AtomicBool::new(false), |epoch| {
        let now = Instant::now();
        if epoch
            .events
            .iter()
            .any(|e| matches!(e, Event::Search { .. }))
        {
            sweep += (now - last).as_secs_f64();
        }
        for e in epoch.events {
            count[match e {
                Event::Search { .. } => 0,
                Event::Lock { .. } => 1,
                Event::Loss { .. } => 2,
                Event::Prompt(_) => 3,
                Event::Symbol { .. } => 4,
                Event::Frame(_) => 5,
            }] += 1;
        }
        last = now;
        Ok(())
    })?;
    let elapsed = start.elapsed().as_secs_f64();
    println!("bench seconds={elapsed:.6} sweep_epochs={sweep:.6} other_epochs={:.6} Msps={:.3} counts={count:?}",elapsed-sweep,n as f64/elapsed/1e6);
    Ok(())
}

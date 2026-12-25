use gnss_core::{
    acquisition::L5_SEARCH,
    l5::{self, Event},
    signal::{SignalId, SignalKey},
};
use std::{
    fs::{read_to_string, File},
    io::{self, Read, Seek, SeekFrom},
    sync::atomic::AtomicBool,
};

#[test]
#[ignore = "requires complete LabSat 4 File_L5.dat in release mode"]
fn labsat_health_policies() {
    use l5::HealthPolicy::{L1Reference, Research, Strict};
    let run = |policy| {
        let mut fixes = vec![];
        let mut qualified = 0;
        let mut n = 0;
        let mut mt10 = 0;
        let file = File::open("../../data/labsat4/File_L5.dat").unwrap();
        l5::process_with_policy(
            file,
            L5_SEARCH.defaults,
            policy,
            &AtomicBool::new(false),
            |e| {
                n += 1;
                for event in &e.events {
                    if let Event::Frame(frame) = event {
                        if frame.mt10_health().is_some() {
                            assert_eq!(&frame.bits[51..54], &[0, 0, 1]);
                            mt10 += 1;
                        }
                    }
                }
                assert_eq!(e.channels.len(), 6);
                for c in &e.channels {
                    assert_eq!(c.health, (n >= 134).then_some(false));
                    assert_eq!(c.l1_health, (n >= 134).then_some(true));
                    assert_eq!(c.pseudorange_m.is_some(), n >= 134 && policy != Strict);
                    if c.pseudorange_m.is_some() {
                        assert!(c.ephemeris && c.l1_health == Some(true) && policy != Strict);
                        qualified += 1;
                    }
                }
                if let Some(p) = e.solution {
                    let v = e.velocity.unwrap();
                    assert_eq!(p.used_prns, [3, 25, 26, 28, 32]);
                    assert_eq!(v.used_prns, p.used_prns);
                    // G10 is below the elevation mask, not a RAIM exclusion.
                    assert!(p.excluded_prns.is_empty());
                    fixes.push((
                        e.sample,
                        p.ecef,
                        v.ecef_velocity_mps,
                        e.gps_time.unwrap().sow,
                    ));
                }
                Ok(())
            },
        )
        .unwrap();
        assert_eq!((n, mt10), (300, 12));
        eprintln!("{policy:?} qualified={qualified} fixes={}", fixes.len());
        (qualified, fixes)
    };
    assert_eq!(run(Strict), (0, vec![]));
    let research = run(Research);
    assert_eq!(run(L1Reference), research);
    assert_eq!((research.0, research.1.len()), (1002, 167));
    assert_eq!(research.1[0].0, 134 * l5::FS / 5);
    assert_eq!(research.1.last().unwrap().0, 1_840_250_880);
}

#[test]
#[ignore = "requires LabSat 4 File_L5.dat, with a gap injected after the first fix"]
fn l5_reacquisition_waits_for_new_mt10() {
    let mut file = File::open("../../data/labsat4/File_L5.dat").unwrap();
    let bytes_per_second = 2 * l5::FS;
    let before = file.by_ref().take(28 * bytes_per_second);
    let mut tail = File::open("../../data/labsat4/File_L5.dat").unwrap();
    tail.seek(SeekFrom::Start(29 * bytes_per_second)).unwrap();
    let input = before
        .chain(io::repeat(0).take(bytes_per_second))
        .chain(tail);
    let mut previous_fix = false;
    let mut waiting = false;
    let mut recovered = false;
    l5::process_with_policy(
        input,
        L5_SEARCH.defaults,
        l5::HealthPolicy::L1Reference,
        &AtomicBool::new(false),
        |e| {
            if e.sample <= 28 * l5::FS {
                previous_fix |= e.solution.is_some();
            } else if e.sample < 254 * l5::FS / 5 {
                assert!(e.solution.is_none());
                for c in &e.channels {
                    assert!(c.segment > 0 && c.health.is_none() && c.l1_health.is_none());
                    assert!(c.pseudorange_m.is_none() && !c.ephemeris && c.code_time.is_none());
                    waiting |= c.frames > 0;
                }
            } else {
                recovered |= e.solution.is_some();
            }
            Ok(())
        },
    )
    .unwrap();
    assert!(previous_fix && waiting && recovered);
}

#[test]
#[ignore = "requires independent PocketSDR NH and G01–G32 I5/Q5 replicas in L5_REPLICAS"]
fn independent_primary_and_secondary_codes() {
    let reference = std::fs::read(std::env::var_os("L5_REPLICAS").unwrap()).unwrap();
    let mut chips = reference.into_iter().map(|x| x as i8);
    for expected in l5::NH10.into_iter().chain(l5::NH20) {
        assert_eq!(chips.next(), Some(expected));
    }
    for prn in 1..=32 {
        for id in [SignalId::GpsL5I, SignalId::GpsL5Q] {
            let code = l5::code(id, prn).unwrap();
            assert_eq!(code.len(), 10230);
            assert!(chips.by_ref().take(10230).eq(code), "{prn} {id:?}");
        }
    }
    assert!(chips.next().is_none());
}

#[test]
fn indexed_windows_and_incomplete_segments() {
    use l5::archive::{Reader, Writer};
    let root = std::env::temp_dir().join(format!(
        "l5-test-{}-{}",
        std::process::id(),
        fastrand::u64(..)
    ));
    let step = l5::FS / 5;
    for i in 0..3 {
        let dir = root.with_extension(i.to_string());
        let mut w = Writer::create(&dir, step * 3 + 7).unwrap();
        let mut expected = vec![];
        for t in [
            step,
            step * 2,
            step * 3,
            step * 4,
            step * 5,
            step * 6,
            step * 6 + 31,
        ] {
            let b = format!("{t},event");
            w.push(t, b.as_bytes()).unwrap();
            expected.push((t, b.into_bytes()));
        }
        assert!(Reader::open(&dir).is_err());
        if i == 0 {
            drop(w);
            assert!(Reader::open(&dir).is_err());
            continue;
        }
        if i == 1 {
            assert!(w.finish(step * 7).is_err());
            assert!(Reader::open(&dir).is_err());
            continue;
        }
        w.finish(step * 6 + 31).unwrap();
        let mut r = Reader::open(&dir).unwrap();
        let mut got = vec![];
        for (a, b) in [
            (0, step * 3),
            (step * 3, step * 5 + 1),
            (step * 5 + 1, r.samples()),
        ] {
            r.visit(a, b, |t, p| {
                got.push((t, p.to_vec()));
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(expected, got);
        // Model an interrupted copy without modifying the completed archive.
        let partial = dir.join("partial-copy");
        std::fs::create_dir(&partial).unwrap();
        for file in ["complete", "offsets"] {
            std::fs::copy(dir.join(file), partial.join(file)).unwrap();
        }
        let bytes = std::fs::read(dir.join("records")).unwrap();
        std::fs::write(partial.join("records"), &bytes[..bytes.len() - 1]).unwrap();
        assert!(Reader::open(&partial).is_err());
    }
}

#[test]
#[ignore = "requires first 1.4 seconds of LabSat L5"]
fn fragmented_reads_and_reacquisition() {
    let mut bytes = vec![0; (l5::FS * 14 / 5) as usize + 12];
    File::open("../../data/labsat4/File_L5.dat")
        .unwrap()
        .read_exact(&mut bytes)
        .unwrap();
    bytes[l5::FS as usize..(l5::FS * 8 / 5) as usize].fill(0);
    struct Small<'a>(&'a [u8]);
    impl Read for Small<'_> {
        fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
            let n = b.len().min(17003);
            self.0.read(&mut b[..n])
        }
    }
    let run = |input: &mut dyn Read| {
        let mut events = vec![];
        l5::process(input, &AtomicBool::new(false), |e| {
            events.push(format!("{e:?}"));
            Ok(())
        })
        .unwrap();
        events
    };
    let a = run(&mut &bytes[..]);
    assert_eq!(a, run(&mut Small(&bytes)));
    assert!(a.iter().any(|s| s.contains("Loss {")));
    assert!(a.iter().any(|s| s.contains("prn: 28, segment: 1")));
}
#[test]
#[ignore = "release noise-only full acquisition and mid-run cancellation"]
fn noise_only_and_cancel_after_publication() {
    use std::sync::atomic::Ordering;
    let mut rng = fastrand::Rng::with_seed(70510);
    let mut noise = vec![0; 2 * l5::FS as usize / 5];
    rng.fill(&mut noise);
    let stop = AtomicBool::new(false);
    let mut epochs = 0;
    let err = l5::process(&noise[..], &stop, |e| {
        epochs += 1;
        assert!(e.channels.is_empty() && e.solution.is_none());
        assert_eq!(e.events.len(), 32);
        assert!(e.events.iter().all(|v| matches!(v, Event::Search { .. })));
        stop.store(true, Ordering::Release);
        Ok(())
    })
    .unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert_eq!(epochs, 1);
}

#[test]
fn component_identity_and_noise() {
    for prn in 1..=32 {
        let [i, q] =
            [SignalId::GpsL5I, SignalId::GpsL5Q].map(|id| SignalKey::new(id, prn).unwrap());
        assert_ne!(i, q);
        assert_eq!(i.satellite(), q.satellite());
        assert_ne!(l5::code(i.signal(), prn), l5::code(q.signal(), prn));
    }
    let mut rng = fastrand::Rng::with_seed(705);
    let noise: Vec<_> = (0..30690 * 12)
        .map(|_| num_complex::Complex32::new(rng.f32() - 0.5, rng.f32() - 0.5))
        .collect();
    assert!(l5::search(&noise, &[1, 7, 28])
        .iter()
        .all(|p| p.ratio < 4.5));
    let mut last = 0;
    l5::process(
        io::repeat(0).take(12_276_002),
        &AtomicBool::new(false),
        |e| {
            assert!(e.channels.is_empty());
            last = e.sample;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(last, 6_138_001);
    assert!(l5::process(&[0u8; 3][..], &AtomicBool::new(false), |_| Ok(())).is_err());
    assert_eq!(
        l5::process(io::empty(), &AtomicBool::new(true), |_| Ok(()))
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
#[ignore = "requires LabSat L5 and independent S1 CSVs"]
fn standalone_full_recording() {
    let reference =
        |name: &str| read_to_string(format!("../../target/rc070/signals/{name}.csv")).unwrap();
    let mut file = File::open("../../data/labsat4/File_L5.dat").unwrap();
    let mut windows = vec![];
    for row in reference("Q5_pcps").lines().skip(1) {
        let a = row.split(',').collect::<Vec<_>>();
        if a[2] != "28" {
            continue;
        }
        windows.push(a[0].parse::<u64>().unwrap());
        file.seek(SeekFrom::Start(2 * l5::FS * a[0].parse::<u64>().unwrap()))
            .unwrap();
        let mut data = vec![0; 30690 * 12 * 2];
        file.read_exact(&mut data).unwrap();
        let z: Vec<_> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| num_complex::Complex32::new(b[0] as i8 as f32, b[1] as i8 as f32))
            .collect();
        let p = l5::search(&z, &[28])[0];
        for (v, k) in [(p.ratio, 3), (p.delay as f64, 4), (p.hz, 5)] {
            assert!((v - a[k].parse::<f64>().unwrap()).abs() < 0.001);
        }
    }
    assert_eq!(windows, [0, 25, 55]);
    file.rewind().unwrap();
    let (mut frames, mut prompts) = (vec![], vec![]);
    let mut last = vec![];
    let root = std::env::temp_dir().join(format!("l5-boundaries-{}", fastrand::u64(..)));
    let mut archives = [l5::archive::DEFAULT_SPAN, l5::FS * 7 + 57].map(|span| {
        l5::archive::Writer::create(&root.with_extension(span.to_string()), span).unwrap()
    });
    let n = l5::process(file, &AtomicBool::new(false), |e| {
        for writer in &mut archives {
            writer.epoch(&e)?;
        }
        for event in e.events {
            match event {
                Event::Frame(f) if f.prn == 28 => frames.push(f),
                Event::Prompt(p) if p.prn == 28 => prompts.push(p),
                _ => (),
            }
        }
        assert!(e.solution.is_none() && e.channels.iter().all(|c| c.pseudorange_m.is_none()));
        last = e.channels;
        Ok(())
    })
    .unwrap();
    assert_eq!(n, 1840250880);
    for writer in archives {
        writer.finish(n).unwrap();
    }
    let [a, b] = [l5::archive::DEFAULT_SPAN, l5::FS * 7 + 57].map(|span| {
        let mut reader = l5::archive::Reader::open(&root.with_extension(span.to_string())).unwrap();
        let mut bytes = Vec::new();
        for (lo, hi) in [(0, l5::FS * 9), (l5::FS * 9, n)] {
            reader
                .visit(lo, hi, |_, payload| {
                    bytes.extend_from_slice(payload);
                    Ok(())
                })
                .unwrap();
        }
        bytes
    });
    assert!(a == b);
    let text = std::str::from_utf8(&a).unwrap();
    assert_eq!(text.matches(",frame,").count(), 54);
    assert_eq!(
        text.matches(",symbol,").count(),
        last.iter().map(|c| c.symbols as usize).sum::<usize>()
    );
    assert_eq!(
        last.iter().map(|c| c.prn).collect::<Vec<_>>(),
        [3, 10, 25, 26, 28, 32]
    );
    assert!(last
        .iter()
        .all(|c| c.frames == 9 && c.health == Some(false) && c.segment == 0));
    assert_eq!(prompts.len(), 2998);
    assert_eq!(frames.len(), 9);
    assert_eq!(reference("Q5_28").lines().count(), prompts.len() + 1);
    assert_eq!(reference("I5_cnav").lines().count(), frames.len() + 1);
    for (p, r) in prompts.iter().zip(reference("Q5_28").lines().skip(1)) {
        let a = r.split(',').collect::<Vec<_>>();
        assert!((p.sample - a[1].parse::<f64>().unwrap()).abs() < 1.1);
        assert_eq!(p.nh20.to_string(), a[8]);
    }
    for (f, r) in frames.iter().zip(reference("I5_cnav").lines().skip(1)) {
        let a = r.split(',').collect::<Vec<_>>();
        assert_eq!(f.message_type.to_string(), a[6]);
        assert_eq!(f.next_tow_s.to_string(), a[7]);
        assert_eq!(
            f.bits
                .iter()
                .map(|b| char::from(b'0' + b))
                .collect::<String>(),
            a[10]
        );
        let mut crc = 0u32;
        for &b in &f.bits {
            crc = crc * 2 + b as u32;
            if crc >= 1 << 24 {
                crc ^= 0x1864cfb;
            }
        }
        assert_eq!(crc, 0);
    }
}

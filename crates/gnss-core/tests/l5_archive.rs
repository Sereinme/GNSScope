use gnss_core::l5::{
    archive::{Reader, Writer, DEFAULT_SPAN},
    FS,
};
use std::{
    fs,
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

const STEP: u64 = FS / 5;
const SPAN: u64 = 3 * STEP;
const LAST: u64 = 15 * STEP + 17;
const ENTRY: usize = 48;
const RECORD: usize = 24;

fn path() -> PathBuf {
    std::env::temp_dir().join(format!(
        "archive-{}-{}",
        std::process::id(),
        fastrand::u64(..)
    ))
}
fn put(b: &mut [u8], at: usize, x: u64) {
    b[at..at + 8].copy_from_slice(&x.to_le_bytes());
}
fn word(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

#[test]
fn file_rate_is_sealed_even_when_step_matches_the_native_clock() {
    let rate = 2 * FS;
    let p = path();
    let mut writer = Writer::with_clock(&p, rate * 3, STEP, rate).unwrap();
    for t in [STEP, 2 * STEP, 2 * STEP + 1] {
        writer.push(t, &[1]).unwrap();
    }
    writer.finish(2 * STEP + 1).unwrap();
    let mut reader = Reader::open(&p).unwrap();
    assert_eq!((reader.step(), reader.rate()), (STEP, rate));
    reader.verify().unwrap();
    let seal = p.join("complete");
    let original = fs::read(&seal).unwrap();
    assert_eq!(word(&original, 48), rate);
    for (step, hz) in [(STEP, FS), (STEP, rate - 1), (0, rate), (STEP - 1, rate)] {
        let mut bytes = original.clone();
        put(&mut bytes, 40, step);
        put(&mut bytes, 48, hz);
        let checksum = crc(&bytes[..56]);
        put(&mut bytes, 56, checksum);
        fs::write(&seal, bytes).unwrap();
        assert!(Reader::open(&p).is_err());
    }
    // A valid, freshly sealed interval is still inconsistent with these records.
    let mut bytes = original;
    put(&mut bytes, 40, 2 * STEP);
    let checksum = crc(&bytes[..56]);
    put(&mut bytes, 56, checksum);
    fs::write(&seal, bytes).unwrap();
    assert!(Reader::open(&p).unwrap().verify().is_err());
    fs::remove_dir_all(p).unwrap();
}

#[test]
fn variable_clock_binds_the_step_and_checks_non_aligned_segments() {
    for ms in [20, 140, 460, 2980, 3000] {
        let step = FS / 1000 * ms;
        let p = path();
        let mut w = Writer::with_step(&p, DEFAULT_SPAN, step).unwrap();
        let end = (DEFAULT_SPAN * 4 / step + 1) * step + 1;
        let times: Vec<_> = (1..=end.div_ceil(step))
            .map(|n| (n * step).min(end))
            .collect();
        for &t in &times {
            w.push(t, &t.to_le_bytes()).unwrap();
        }
        w.finish(end).unwrap();
        let marker = fs::read(p.join("complete")).unwrap();
        assert_eq!(&marker[..8], b"GNSL5V03");
        assert_eq!(marker.len(), 64);
        assert_eq!(word(&marker, 40), step);
        assert_eq!(word(&marker, 48), FS);
        assert_eq!(word(&marker, 56), crc(&marker[..56]));
        let mut r = Reader::open(&p).unwrap();
        assert_eq!(r.step(), step);
        r.verify().unwrap();
        for (from, through) in [
            (0, end),
            (end - 1, end),
            (DEFAULT_SPAN - 1, DEFAULT_SPAN + 1),
            (DEFAULT_SPAN, DEFAULT_SPAN * 3 + 1),
        ] {
            let mut seen = vec![];
            r.visit(from, through, |t, b| {
                assert_eq!(t, word(b, 0));
                seen.push(t);
                Ok(())
            })
            .unwrap();
            assert_eq!(
                seen,
                times
                    .iter()
                    .copied()
                    .filter(|&t| t > from && t <= through)
                    .collect::<Vec<_>>()
            );
        }
        mutate(&p, "complete", |b| b[40] ^= 1);
        assert!(Reader::open(&p).is_err());
        fs::remove_dir_all(p).unwrap();
    }
    let p = path();
    for step in [0, FS / 50 - 1, DEFAULT_SPAN + FS / 50] {
        assert!(Writer::with_step(&p, DEFAULT_SPAN, step).is_err());
    }
    let mut w = Writer::with_step(&p, DEFAULT_SPAN, FS / 50).unwrap();
    w.push(1, &[1]).unwrap();
    assert!(w.push(2, &[1]).is_err());
    assert!(w.finish(2).is_err());
    fs::remove_dir_all(p).unwrap();
}
// Independent bit-at-a-time ECMA recurrence, including the standard check vector.
fn crc(bytes: &[u8]) -> u64 {
    let mut r = 0;
    for &v in bytes {
        r ^= u64::from(v) << 56;
        for _ in 0..8 {
            let top = r >> 63;
            r <<= 1;
            if top != 0 {
                r ^= 0x42f0e1eba9ea3693;
            }
        }
    }
    r
}
fn times() -> Vec<u64> {
    (1..=16).map(|i| (i * STEP).min(LAST)).collect()
}
fn fixture(legacy: bool) -> PathBuf {
    let p = path();
    if legacy {
        fs::create_dir(&p).unwrap();
        let mut data = vec![];
        let mut idx = vec![];
        for t in times() {
            for n in [t, 8, t] {
                data.extend(n.to_le_bytes());
            }
            if t % SPAN == 0 || t == LAST {
                idx.extend((data.len() as u64).to_le_bytes());
            }
        }
        let mut marker = b"GNSL5V01".to_vec();
        for x in [SPAN, LAST, data.len() as u64] {
            marker.extend(x.to_le_bytes());
        }
        for (name, bytes) in [("complete", marker), ("records", data), ("offsets", idx)] {
            fs::write(p.join(name), bytes).unwrap();
        }
    } else {
        let mut w = Writer::create(&p, SPAN).unwrap();
        for t in times() {
            w.push(t, &t.to_le_bytes()).unwrap();
        }
        w.finish(LAST).unwrap();
    }
    p
}
fn mutate(p: &Path, file: &str, f: impl FnOnce(&mut Vec<u8>)) {
    let file = p.join(file);
    let mut b = fs::read(&file).unwrap();
    f(&mut b);
    fs::write(file, b).unwrap();
}
fn rejects(p: &Path, a: u64, b: u64) {
    let result = Reader::open(p)
        .and_then(|mut r| r.visit(a, b, |_, _| panic!("published an unverified window")));
    assert!(result.is_err(), "accepted corrupt window {a}..{b}");
}

#[test]
fn layout_and_crc() {
    assert_eq!(crc(b"123456789"), 0x6c40df5f0b497347);
    let p = fixture(false);
    let m = fs::read(p.join("complete")).unwrap();
    assert_eq!(&m[..8], b"GNSL5V02");
    assert_eq!(crc(&m[..40]), word(&m, 40));
    let idx = fs::read(p.join("offsets")).unwrap();
    let data = fs::read(p.join("records")).unwrap();
    assert_eq!(idx.len(), 6 * ENTRY);
    for (i, entry) in idx.as_chunks::<ENTRY>().0.iter().enumerate() {
        let (a, b) = (word(entry, 0) as usize, word(entry, 8) as usize);
        assert_eq!(crc(&data[a..b]), word(entry, 32));
        let mut bytes = m[32..40].to_vec();
        bytes.extend(SPAN.to_le_bytes());
        bytes.extend((i as u64).to_le_bytes());
        bytes.extend(&entry[..40]);
        assert_eq!(crc(&bytes), word(entry, 40));
    }
}

#[test]
fn boundaries_empty_views_short_tail_and_repeated_seeks() {
    for legacy in [true, false] {
        let p = fixture(legacy);
        let mut r = Reader::open(&p).unwrap();
        r.verify().unwrap();
        let points = [
            0,
            1,
            STEP - 1,
            STEP,
            STEP + 1,
            SPAN - 1,
            SPAN,
            SPAN + 1,
            2 * SPAN,
            4 * SPAN,
            5 * SPAN,
            LAST - 1,
            LAST,
        ];
        for &a in points.iter().rev() {
            for &b in &points {
                let mut got = vec![];
                let result = r.visit(a, b, |t, v| {
                    assert_eq!(v, t.to_le_bytes());
                    got.push(t);
                    Ok(())
                });
                if a >= b {
                    assert!(result.is_err());
                    continue;
                }
                result.unwrap();
                assert_eq!(
                    got,
                    times()
                        .into_iter()
                        .filter(|&t| a < t && t <= b)
                        .collect::<Vec<_>>()
                );
            }
        }
        assert!(r.visit(0, u64::MAX, |_, _| Ok(())).is_err());
        let err = r
            .visit(0, LAST, |_, _| Err(io::ErrorKind::Interrupted.into()))
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        r.verify().unwrap();
    }
    for span in [STEP, STEP + 1, SPAN + 7, u64::MAX] {
        let p = path();
        let mut w = Writer::create(&p, span).unwrap();
        for t in [1, STEP, STEP + 1, 2 * STEP, 2 * STEP + 1] {
            w.push(t, b"opaque").unwrap();
        }
        w.finish(2 * STEP + 1).unwrap();
        let mut r = Reader::open(&p).unwrap();
        let mut n = 0;
        r.visit(STEP, 2 * STEP, |_, _| {
            n += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(n, 2);
    }
}

#[test]
fn every_internal_and_adjacent_offset_including_valid_record_targets() {
    for legacy in [true, false] {
        for slot in 0..5 {
            for delta in [-24i64, -1, 1, 24] {
                let p = fixture(legacy);
                let at = if legacy { 8 * slot } else { ENTRY * slot + 8 };
                mutate(&p, "offsets", |b| {
                    let end = word(b, at);
                    put(b, at, end.wrapping_add_signed(delta));
                });
                rejects(&p, 0, LAST);
                let boundary = (slot + 1) as u64 * SPAN;
                rejects(&p, boundary - 1, boundary);
                rejects(&p, boundary, boundary + 1);
            }
        }
    }
    for field in [0, 8, 16, 24, 32, 40] {
        let p = fixture(false);
        mutate(&p, "offsets", |b| b[2 * ENTRY + field] ^= 1);
        rejects(&p, STEP, 4 * SPAN);
    }
    let p = fixture(false);
    mutate(&p, "offsets", |b| {
        b.copy_within(ENTRY..2 * ENTRY, 2 * ENTRY)
    });
    rejects(&p, 2 * SPAN, 3 * SPAN);
}

#[test]
fn coverage_checks_survive_recomputed_index_tags() {
    let p = fixture(false);
    let marker = fs::read(p.join("complete")).unwrap();
    let raw = fs::read(p.join("records")).unwrap();
    // Move a whole valid epoch into the next segment, making both offsets
    // monotone and both segment CRCs valid. The sample membership must fail.
    mutate(&p, "offsets", |idx| {
        for i in 1..=2 {
            let entry = &mut idx[i * ENTRY..(i + 1) * ENTRY];
            put(entry, if i == 1 { 8 } else { 0 }, 5 * RECORD as u64);
            let data = &raw[word(entry, 0) as usize..word(entry, 8) as usize];
            put(entry, 32, crc(data));
            let mut tag = marker[32..40].to_vec();
            tag.extend(SPAN.to_le_bytes());
            tag.extend((i as u64).to_le_bytes());
            tag.extend(&entry[..40]);
            put(entry, 40, crc(&tag));
        }
    });
    rejects(&p, SPAN, 2 * SPAN);
    rejects(&p, 2 * SPAN, 3 * SPAN);
}

#[test]
fn payload_damage_holes_and_distant_corruption() {
    let p = fixture(false);
    let mut r = Reader::open(&p).unwrap();
    r.verify().unwrap();
    mutate(&p, "records", |b| b[11 * RECORD + 16] ^= 1);
    r.visit(0, STEP, |_, _| Ok(())).unwrap();
    assert!(r.verify().is_err());
    rejects(&p, 3 * SPAN, 3 * SPAN + 1);
    rejects(&p, 0, LAST);
    for legacy in [true, false] {
        for (field, x) in [
            (0, 0),
            (0, STEP * 4),
            (0, STEP * 6),
            (0, u64::MAX),
            (8, 0),
            (8, 4 * 1024 * 1024 + 1),
            (8, u64::MAX),
        ] {
            let p = fixture(legacy);
            mutate(&p, "records", |b| put(b, 4 * RECORD + field, x));
            rejects(&p, SPAN, 2 * SPAN);
        }
        let p = fixture(legacy);
        mutate(&p, "records", |b| b[RECORD * 4..RECORD * 5].fill(0));
        rejects(&p, 0, LAST);
        let p = fixture(legacy);
        mutate(&p, "records", |b| put(b, 15 * RECORD, LAST - 1));
        rejects(&p, 5 * SPAN, LAST);
    }
    // V01 cannot detect same-length edits to arbitrary opaque payloads.
    let p = fixture(true);
    mutate(&p, "records", |b| b[16] ^= 1);
    Reader::open(&p).unwrap().verify().unwrap();
}

#[test]
fn truncation_overflow_and_failed_publication() {
    for legacy in [true, false] {
        for file in ["records", "offsets", "complete"] {
            for grow in [false, true] {
                let p = fixture(legacy);
                mutate(&p, file, |b| {
                    if grow {
                        b.push(0)
                    } else {
                        b.pop();
                    }
                });
                rejects(&p, 0, STEP);
            }
        }
    }
    for i in [0, 8, 16, 24, 32, 40] {
        let p = fixture(false);
        mutate(&p, "complete", |b| put(b, i, u64::MAX));
        rejects(&p, 0, STEP);
    }
    let p = fixture(true);
    mutate(&p, "complete", |b| put(b, 16, u64::MAX));
    rejects(&p, 0, STEP);
    for t in [0, STEP, STEP * 2 + 1] {
        let p = path();
        let mut w = Writer::create(&p, SPAN).unwrap();
        w.push(STEP, b"x").unwrap();
        assert!(w.push(t, b"x").is_err());
        assert!(w.finish(STEP).is_err());
        assert!(Reader::open(&p).is_err());
    }
    let p = path();
    let mut w = Writer::create(&p, SPAN).unwrap();
    w.push(STEP, b"x").unwrap();
    drop(w);
    assert!(Reader::open(&p).is_err());
    let p = path();
    let mut w = Writer::create(&p, SPAN).unwrap();
    w.push(STEP, b"x").unwrap();
    assert!(w.finish(2 * STEP).is_err());
    assert!(Reader::open(&p).is_err());
    let p = path();
    let mut w = Writer::create(&p, SPAN).unwrap();
    w.push(STEP, &vec![1; 1024 * 1024]).unwrap();
    let mut file = fs::OpenOptions::new()
        .write(true)
        .open(p.join("records"))
        .unwrap();
    file.seek(SeekFrom::Start(27)).unwrap();
    file.write_all(&[2]).unwrap();
    assert!(w.finish(STEP).is_err());
    assert!(Reader::open(&p).is_err());
    let p = path();
    let mut w = Writer::create(&p, SPAN).unwrap();
    w.push(STEP, b"x").unwrap();
    fs::write(p.join("complete"), b"occupied").unwrap();
    assert!(w.finish(STEP).is_err());
    assert_eq!(fs::read(p.join("complete")).unwrap(), b"occupied");
    let p = fixture(false);
    assert!(Writer::create(&p, SPAN).is_err());
    Reader::open(&p).unwrap().verify().unwrap();
}

#[test]
fn abrupt_process_exit_and_unpublished_seal() {
    const KEY: &str = "L5_ARCHIVE_TEST_CHILD_PATH";
    if let Some(dir) = std::env::var_os(KEY) {
        let mut w = Writer::create(Path::new(&dir), SPAN).unwrap();
        for t in times() {
            w.push(t, &[7; 16384]).unwrap();
        }
        // No destructor and no finish, even though the last epoch was sent.
        std::process::exit(91);
    }
    let dir = path();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "abrupt_process_exit_and_unpublished_seal"])
        .env(KEY, &dir)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(91));
    assert!(dir.join("records").metadata().unwrap().len() > 0);
    assert!(Reader::open(&dir).is_err());
    let complete = fixture(false);
    let staged = path();
    fs::create_dir(&staged).unwrap();
    for part in ["offsets", "records"] {
        fs::copy(complete.join(part), staged.join(part)).unwrap();
    }
    fs::copy(complete.join("complete"), staged.join("seal")).unwrap();
    assert!(Reader::open(&staged).is_err());
    assert!(Writer::create(&staged, SPAN).is_err());
    let marker = fs::read(staged.join("seal")).unwrap();
    let mut file = fs::File::create_new(staged.join("complete")).unwrap();
    for &byte in &marker {
        assert!(Reader::open(&staged).is_err());
        file.write_all(&[byte]).unwrap();
    }
    file.sync_all().unwrap();
    Reader::open(&staged).unwrap().verify().unwrap();
}

#[test]
fn exclusive_marker_race() {
    use std::sync::{Arc, Barrier};
    for _ in 0..16 {
        let dir = path();
        let mut writer = Writer::create(&dir, SPAN).unwrap();
        writer.push(STEP, b"payload").unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let start = barrier.clone();
        let handle = std::thread::spawn(move || {
            start.wait();
            writer.finish(STEP)
        });
        barrier.wait();
        let marker = dir.join("complete");
        let competitor = fs::File::create_new(&marker);
        let result = handle.join().unwrap();
        match competitor {
            Ok(mut file) => {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
                assert_eq!(file.metadata().unwrap().len(), 0);
                file.write_all(b"GNSL5V02").unwrap();
                assert!(Reader::open(&dir).is_err());
            }
            Err(e) => {
                assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
                result.unwrap();
                Reader::open(&dir).unwrap().verify().unwrap();
            }
        }
    }
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires macOS sandbox-exec"]
fn deny_hard_links() {
    let status = std::process::Command::new("/usr/bin/sandbox-exec")
        .args(["-p", "(version 1)(allow default)(deny file-link)"])
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", "portable_publication", "--nocapture"])
        .env("L5_TEST_DENY_LINK", "1")
        .status()
        .unwrap();
    assert!(status.success());
}

#[test]
fn portable_publication() {
    if std::env::var_os("L5_TEST_DENY_LINK").is_some() {
        let src = path();
        fs::write(&src, b"probe").unwrap();
        let err = fs::hard_link(src, path()).unwrap_err();
        eprintln!("hard link probe: {err}");
        assert!(matches!(
            err.kind(),
            io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported
        ));
    }
    let dir = fixture(false);
    assert!(!dir.join("seal").exists());
    Reader::open(&dir).unwrap().verify().unwrap();
}

#[test]
fn same_size_index_substitution_and_payload_limit() {
    let a = fixture(false);
    let b = fixture(false);
    let foreign = fs::read(a.join("offsets")).unwrap();
    mutate(&b, "offsets", |index| {
        index[ENTRY..2 * ENTRY].copy_from_slice(&foreign[ENTRY..2 * ENTRY])
    });
    rejects(&b, SPAN, 2 * SPAN);
    let payload = vec![42; 4 * 1024 * 1024 + 1];
    let p = path();
    let mut w = Writer::create(&p, STEP).unwrap();
    w.push(1, &payload[1..]).unwrap();
    w.finish(1).unwrap();
    Reader::open(&p)
        .unwrap()
        .visit(0, 1, |_, v| {
            assert_eq!(v, &payload[1..]);
            Ok(())
        })
        .unwrap();
    for v in [&payload[..], &payload[..0]] {
        let dir = path();
        let mut writer = Writer::create(&dir, STEP).unwrap();
        assert!(writer.push(1, v).is_err());
        assert!(writer.finish(1).is_err());
        assert!(Reader::open(&dir).is_err());
    }
}

#[test]
fn sparse_record_and_missing_final_epoch() {
    let dir = path();
    let mut w = Writer::create(&dir, SPAN).unwrap();
    w.push(STEP, &[3; 65536]).unwrap();
    w.finish(STEP).unwrap();
    let partial = path();
    fs::create_dir(&partial).unwrap();
    for part in ["offsets", "complete"] {
        fs::copy(dir.join(part), partial.join(part)).unwrap();
    }
    let mut file = fs::File::create_new(partial.join("records")).unwrap();
    file.write_all(&STEP.to_le_bytes()).unwrap();
    file.write_all(&65536u64.to_le_bytes()).unwrap();
    file.seek(SeekFrom::Start(65536 + 15)).unwrap();
    file.write_all(&[3]).unwrap();
    rejects(&partial, 0, STEP);
    // The last epoch was removed, but the old format's declared byte
    // sizes were adjusted to match. Exact final sample coverage is mandatory.
    let old = fixture(true);
    mutate(&old, "records", |b| b.truncate(14 * RECORD));
    mutate(&old, "complete", |b| {
        put(b, 16, 5 * SPAN);
        put(b, 24, 14 * RECORD as u64);
    });
    mutate(&old, "offsets", |b| {
        b.truncate(5 * 8);
        put(b, 4 * 8, 14 * RECORD as u64);
    });
    rejects(&old, 4 * SPAN, 5 * SPAN);
}

#[test]
#[ignore = "requires V01 event and JSON epoch fixtures via L5_ARCHIVE_V01"]
fn desktop_nested_json_and_raw_v01_migration() {
    let root = PathBuf::from(std::env::var_os("L5_ARCHIVE_V01").unwrap());
    let new = path();
    for (a, b) in [(&root, &new), (&root.join("epochs"), &new.join("epochs"))] {
        let mut old = Reader::open(a).unwrap();
        assert_eq!(old.samples(), 1_840_250_880);
        let mut w = Writer::create(b, DEFAULT_SPAN).unwrap();
        let mut count = 0;
        old.visit(0, old.samples(), |t, v| {
            count += 1;
            w.push(t, v)
        })
        .unwrap();
        assert_eq!(count, 300);
        w.finish(old.samples()).unwrap();
        assert_eq!(
            fs::read(a.join("records")).unwrap(),
            fs::read(b.join("records")).unwrap()
        );
        Reader::open(b).unwrap().verify().unwrap();
        let mut r = Reader::open(b).unwrap();
        for t in [STEP, DEFAULT_SPAN, DEFAULT_SPAN + STEP, old.samples()] {
            let mut before = vec![];
            let mut after = vec![];
            old.visit(t - 1, t, |_, v| {
                before.extend_from_slice(v);
                Ok(())
            })
            .unwrap();
            r.visit(t - 1, t, |_, v| {
                after.extend_from_slice(v);
                Ok(())
            })
            .unwrap();
            assert!(!before.is_empty());
            assert_eq!(before, after);
        }
    }
    // Alter one byte in the opaque desktop JSON, preserving its length.
    let nested = new.join("epochs");
    mutate(&nested, "records", |b| b[30] ^= 1);
    rejects(&nested, 0, STEP);
    Reader::open(&new).unwrap().verify().unwrap();
}

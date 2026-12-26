//! One-segment V01 copies. No current writer, original IQ or global library is needed.
use super::*;
use crate::{
    Archive, Draft, Replay, Selection, Source, State, archive,
    config::Signal,
    l2c::{Channel, Pilot, write_l5_csv},
    preferences::Language,
    receiver::Run,
};
use rusqlite::{Connection, params};
use std::fs;

const END: u64 = 3 * STEP;

fn stream(dir: &Path, records: &[u8]) -> io::Result<()> {
    fs::create_dir(dir)?;
    let size = (records.len() as u64).to_le_bytes();
    fs::write(dir.join("records"), records)?;
    fs::write(dir.join("offsets"), size)?;
    let seal = [
        *b"GNSL5V01",
        DEFAULT_SPAN.to_le_bytes(),
        END.to_le_bytes(),
        size,
    ]
    .concat();
    fs::write(dir.join("complete"), seal)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Change {
    None,
    Shared,
    Uncorroborated,
    Tail,
}

fn make_copy(change: Change) -> archive::Result<(Archive, Connection, std::path::PathBuf)> {
    let path = archive::test_directory(&format!("v01-{change:?}")).join("runs.sqlite3");
    let library = Archive::at(path.clone())?;
    let dir = sidecar(&path, 42);
    let mut events = Vec::new();
    let mut rows = Vec::new();
    let mut tail = None;
    let mut differences = 0;
    for t in [STEP, 2 * STEP, END] {
        let epoch = Epoch {
            l5_health_policy: None,
            candidates: None,
            profile_grid: None,
            sample: t,
            processed_samples: t,
            status: "tracking".into(),
            receiver_time: None,
            gps_time: None,
            solution: None,
            velocity: None,
            channels: vec![Channel {
                prn: 28,
                segment: 1,
                symbol_sample: Some(Number(t as f64)),
                cn0_dbhz: Some(Number(42.)),
                doppler_hz: Some(Number(0.)),
                pilot: Some(Pilot {
                    nh20: 1,
                    symbols: 20,
                    healthy: None,
                    l1_healthy: None,
                    coherence: Number(0.95),
                }),
                ..Default::default()
            }],
        };
        let event = format!("{t},epoch,1,false\n{t},channel,28,1,{t},1,42,0,20,0,,false,,,\n");
        // Leave the archived event and SQLite tail untouched. Each altered
        // copy differs from the original by exactly one ASCII digit.
        let original = serde_json::to_string(&epoch)?;
        let payload = match (change, t) {
            (Change::Shared, t) if t == 2 * STEP => original.replace("\"42\"", "\"43\""),
            (Change::Uncorroborated, t) if t == 2 * STEP => original.replace("0.95", "0.85"),
            (Change::Tail, END) => original.replace("0.95", "0.85"),
            _ => original.clone(),
        };
        assert_eq!(original.len(), payload.len());
        differences += original
            .bytes()
            .zip(payload.bytes())
            .filter(|(a, b)| a != b)
            .count();
        for (stream, data) in [(&mut events, event), (&mut rows, payload)] {
            stream.extend_from_slice(&t.to_le_bytes());
            stream.extend_from_slice(&(data.len() as u64).to_le_bytes());
            stream.extend_from_slice(data.as_bytes());
        }
        tail = Some(epoch);
    }
    assert_eq!(differences, usize::from(change != Change::None));
    stream(&dir, &events)?;
    stream(&dir.join("epochs"), &rows)?;
    let run = Run {
        samples: END as usize,
        l2c: Some(Box::new(Snapshot {
            l5: true,
            archive_id: Some(42),
            epochs: vec![tail.unwrap()],
            ..Default::default()
        })),
        ..Default::default()
    };
    let source = Source::File {
        path: "absent.dat".into(),
        format: gnss_core::io::IqFormat::Int8,
    };
    let mut draft = Draft::default();
    draft.select_signal(Signal::L5);
    let db = Connection::open(&path)?;
    db.execute(
        "INSERT INTO analysis_runs(id, source, outcome, started_at, samples, scans, detected, snapshot, settings)
         VALUES(1, ?1, 'Complete', 0, ?2, 0, 1, ?3, ?4)",
        params![
            serde_json::to_string(&source)?,
            i64::try_from(END)?,
            serde_json::to_string(&run)?,
            serde_json::to_string(&draft.settings()?)?,
        ],
    )?;
    Ok((library, db, dir))
}

#[test]
fn legacy_l5_cannot_be_relabelled_as_research() -> archive::Result<()> {
    let (archive, db, _) = make_copy(Change::None)?;
    let settings = archive.records()?.remove(0).settings;
    assert!(settings.l5_health_policy.strict());
    db.execute("UPDATE analysis_runs SET settings=json_set(settings, '$.l5_health_policy', 'research') WHERE id=1", [])?;
    assert!(archive.load(1).is_err());
    assert!(archive.read_experiment(1, &AtomicBool::new(false)).is_err());
    Ok(())
}

#[test]
fn delete_record_checks_legacy_ownership_and_preserves_user_files() -> archive::Result<()> {
    let (archive, db, dir) = make_copy(Change::None)?;
    let record = archive.records()?.remove(0);
    db.execute_batch("INSERT INTO analysis_runs SELECT 2,source,outcome,started_at,samples,scans,detected,message,snapshot,settings FROM analysis_runs WHERE id=1")?;
    assert!(archive.delete_record(&record).is_err());
    assert!(dir.join("epochs/records").is_file());
    db.execute("DELETE FROM analysis_runs WHERE id=2", [])?;
    db.execute_batch("CREATE TRIGGER blocked BEFORE DELETE ON analysis_runs BEGIN SELECT RAISE(ABORT, 'busy'); END;")?;
    assert!(archive.delete_record(&record).is_err());
    assert!(archive.load(record.id)?.is_some());
    db.execute_batch("DROP TRIGGER blocked")?;
    fs::write(dir.join("epochs/export.csv"), "preserved")?;
    #[cfg(unix)]
    {
        let epochs = dir.join("epochs");
        let other = dir.with_extension("other");
        fs::rename(&epochs, &other)?;
        std::os::unix::fs::symlink(fs::canonicalize(&other)?, &epochs)?;
        assert!(archive.delete_record(&record).is_err());
        assert!(other.join("records").is_file());
        fs::remove_file(&epochs)?;
        fs::rename(&other, &epochs)?;
    }
    assert!(archive.delete_record(&record)?.is_none());
    assert!(archive.records()?.is_empty());
    assert!(!dir.join("epochs/records").exists() && !dir.join("complete").exists());
    assert_eq!(
        fs::read_to_string(dir.join("epochs/export.csv"))?,
        "preserved"
    );
    Ok(())
}

fn check_notice(entry: crate::Record, run: Run, language: Language) {
    let mut state = State {
        width: 540.,
        selection: Selection::History(Box::new(Replay {
            entry,
            data: Some(run),
            cursor: 1,
        })),
        ..Default::default()
    };
    state.ui.language = language;
    let mut rt = rune::Runtime::new(
        state,
        crate::workbench::view,
        (540., 520.),
        rune::Env::default(),
    );
    rt.frame(0.2);
    let note = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("l5-v01-notice"))
        .unwrap();
    let text = note.text.unwrap();
    assert!(
        !note.text_cut
            && text.contains("V01")
            && text.contains(language.choose("Read-only", "只读"))
    );
    assert!(rt.find("l2c-export").is_some());
}

#[test]
fn v01_replay_and_csv_only_detect_changes_with_independent_evidence() -> archive::Result<()> {
    for change in [
        Change::None,
        Change::Shared,
        Change::Uncorroborated,
        Change::Tail,
    ] {
        let (library, db, dir) = make_copy(change)?;
        let contents = || -> archive::Result<_> {
            let saved = db.query_row(
                "SELECT snapshot, settings FROM analysis_runs WHERE id=1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            )?;
            let mut files = Vec::new();
            for folder in [&dir, &dir.join("epochs")] {
                for name in ["complete", "offsets", "records"] {
                    files.push(fs::read(folder.join(name))?);
                }
            }
            Ok((saved, files))
        };
        let before = contents()?;
        Reader::open(&dir)?.verify()?;
        Reader::open(&dir.join("epochs"))?.verify()?;
        let replay = library.load(1);
        let mut csv = Vec::new();
        let export = (|| -> archive::Result<()> {
            let run = library
                .read_experiment(1, &AtomicBool::new(false))?
                .unwrap();
            let mut reader = run.l2c.unwrap().reader()?;
            Ok(write_l5_csv(&mut reader, &mut csv)?)
        })();
        if matches!(change, Change::Shared | Change::Tail) {
            assert!(replay.is_err() && export.is_err(), "{change:?}");
            assert!(csv.is_empty());
        } else {
            export?;
            let run = replay?.unwrap();
            let snapshot = run.l2c.as_ref().unwrap();
            assert!(snapshot.is_l5_v01());
            let expected = if change == Change::None { 0.95 } else { 0.85 };
            let middle = snapshot.at(1).unwrap();
            assert!(middle.policy().strict() && middle.l5_health_policy.is_none());
            assert_eq!(
                middle.channels[0].pilot.as_ref().unwrap().coherence.0,
                expected
            );
            let csv = String::from_utf8(csv)?;
            assert!(
                csv.lines()
                    .next()
                    .unwrap()
                    .ends_with(",archive_segment,range_status")
            );
            let col = csv
                .lines()
                .next()
                .unwrap()
                .split(',')
                .position(|h| h == "q5_coherence")
                .unwrap();
            assert_eq!(
                csv.lines().nth(2).unwrap().split(',').nth(col).unwrap(),
                expected.to_string()
            );
            let language = if change == Change::None {
                Language::Chinese
            } else {
                Language::English
            };
            check_notice(library.records()?.remove(0), run, language);
        }
        assert_eq!(contents()?, before);
        assert_eq!(
            db.query_row("SELECT count(*) FROM l5_run_archives", [], |r| r
                .get::<_, i64>(0))?,
            0
        );
    }
    Ok(())
}

//! Only the selected run owns its metadata. Recordings and projects outlive it.
use super::*;
use std::fs;

impl Archive {
    /// Err leaves the record intact. A warning after commit means only external
    /// archive cleanup needs attention. Never consult the current IQ file.
    pub(crate) fn delete_record(&self, record: &Record) -> Result<Option<String>> {
        let mut db = self.connect()?;
        db.busy_timeout(Duration::ZERO)?;
        db.execute_batch("PRAGMA foreign_keys = ON;")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id = record.id;
        let (source, settings): (String, Option<String>) = tx.query_row(
            "SELECT source, settings FROM analysis_runs WHERE id=?1 AND started_at=?2
             AND outcome=?3 AND samples=?4",
            params![
                id,
                record.started_at,
                record.outcome.label(),
                i64::try_from(record.samples)?
            ],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        // A just-finished job holds the original floats. On restart a legacy
        // settings cell may have omitted fields or rounded on JSON decode.
        let same_settings = match settings {
            Some(raw) => {
                raw == serde_json::to_string(&record.settings)?
                    || serde_json::from_str::<Settings>(&raw)? == record.settings
            }
            None => record.settings == Settings::default(),
        };
        if serde_json::from_str::<Source>(&source)? != record.source || !same_settings {
            return Err("The saved run has changed".into());
        }
        let sidecar = if record.outcome == Outcome::Complete && record.settings.l5() {
            // Reuse replay's independent binding, seal and tail checks while the
            // writer lock keeps ownership stable. V01 lacks a binding table row.
            let archive_id = self
                .read_experiment(id, &AtomicBool::new(false))?
                .and_then(|r| r.l2c)
                .and_then(|s| s.archive_id)
                .ok_or("Missing GPS-L5 archive identity")?;
            if Self::legacy_owner(&tx, archive_id)? != id || tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM l5_run_archives WHERE archive_id=?1 AND run_id<>?2)",
                params![archive_id.to_string(), id], |r| r.get::<_, bool>(0),
            )? {
                return Err("Ambiguous GPS-L5 archive ownership".into());
            }
            let path = crate::l2c::sidecar(&self.0, archive_id);
            check_streams(&path)?;
            Some(path)
        } else {
            None
        };
        tx.execute("DELETE FROM run_annotations WHERE run_id=?1", [id])?;
        tx.execute("DELETE FROM run_details WHERE run_id=?1", [id])?;
        tx.execute("DELETE FROM run_project_overrides WHERE run_id=?1", [id])?;
        // An unexpected L5 binding on an inline run must block the deletion
        // through the foreign key rather than silently lose the binding.
        if sidecar.is_some() {
            tx.execute("DELETE FROM l5_run_archives WHERE run_id=?1", [id])?;
        }
        tx.execute(
            "INSERT INTO run_id_floor VALUES(1,?1) ON CONFLICT(singleton)
                    DO UPDATE SET last_deleted=max(last_deleted,excluded.last_deleted)",
            [id],
        )?;
        if tx.execute("DELETE FROM analysis_runs WHERE id=?1", [id])? != 1 {
            return Err("Run was not deleted".into());
        }
        tx.commit()?;
        drop(db);
        if let Ok(mut sizes) = self.1.lock() {
            sizes.snapshots.remove(&id);
            sizes.files = library_file_bytes(&self.0).ok();
        }
        // A failed SQLite commit must never strand an otherwise replayable run.
        Ok(sidecar.and_then(|path| {
            remove_streams(&path)
                .err()
                .map(|e| format!("{} ({e})", path.display()))
        }))
    }
}

const FILES: [&str; 3] = ["records", "offsets", "complete"];

fn check_streams(path: &Path) -> Result<()> {
    for dir in [path, &path.join("epochs")] {
        if !fs::symlink_metadata(dir)?.is_dir() {
            return Err("Expected a local GPS-L5 archive directory".into());
        }
        for file in FILES {
            if !fs::symlink_metadata(dir.join(file))?.is_file() {
                return Err("Expected a regular GPS-L5 archive file".into());
            }
        }
    }
    Ok(())
}

fn remove_streams(path: &Path) -> Result<()> {
    check_streams(path)?;
    // Never recursively delete a directory. Exports or notes placed beside a
    // stream belong to the user, including files in the epochs subdirectory.
    for dir in [&path.join("epochs"), path] {
        for file in FILES {
            fs::remove_file(dir.join(file))?;
        }
        if let Err(e) = fs::remove_dir(dir)
            && e.kind() != ErrorKind::DirectoryNotEmpty
        {
            return Err(e.into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::projects::{Details, Recording};
    use crate::{Draft, config::Signal, demo, l2c};
    use gnss_core::io::IqFormat;

    #[test]
    fn delete_record_is_atomic_and_never_reuses_an_id() -> Result<()> {
        let dir = test_directory("delete-run");
        let path = dir.join("runs.sqlite3");
        let archive = Archive::at(path.clone())?;
        let iq = dir.join("same.iq");
        fs::write(&iq, b"original")?;
        let run = demo::run();
        let mut a = Record {
            id: 0,
            source: Source::File {
                path: iq.clone(),
                format: IqFormat::Int8,
            },
            outcome: Outcome::Complete,
            settings: demo::settings(),
            started_at: 42,
            samples: run.samples,
            scans: run.scans,
            detected: false,
            message: None,
        };
        let project = archive.write_project(None, "Shared")?;
        archive.move_recording(&a.source, Some(project), &[])?;
        let db = archive.connect()?;
        let mut b = a.clone();
        for r in [&mut a, &mut b] {
            archive.save(r, Some(&run))?;
            archive.write_run_details(
                r.id,
                &Details {
                    name: format!("Run {}", r.id),
                    note: "Keep".into(),
                    favorite: true,
                },
                Some(Some(project)),
            )?;
            db.execute(
                "INSERT INTO run_annotations(run_id,epoch,sample,text) VALUES(?1,0,0,'Note')",
                [r.id],
            )?;
        }
        let snapshot = || {
            db.query_row(
                "SELECT settings,snapshot FROM analysis_runs WHERE id=?1",
                [a.id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
        };
        let saved = snapshot()?;
        let bytes = archive.snapshot_size(b.id);
        db.execute_batch("CREATE TRIGGER refuse_delete BEFORE DELETE ON analysis_runs BEGIN SELECT RAISE(ABORT,'full disk'); END;")?;
        assert!(archive.delete_record(&b).is_err());
        assert_eq!(archive.snapshot_size(b.id), bytes);
        assert_eq!(archive.annotations(b.id)?.0.len(), 1);
        assert!(archive.project_catalog()?.details[&b.id].favorite);
        db.execute_batch("DROP TRIGGER refuse_delete; BEGIN IMMEDIATE;")?;
        assert!(archive.delete_record(&b).is_err());
        db.execute_batch("ROLLBACK;")?;
        let mut stale = b.clone();
        stale.source = Source::Zero;
        assert!(archive.delete_record(&stale).is_err());
        assert!(archive.delete_record(&b)?.is_none());
        assert!(archive.delete_record(&b).is_err());
        assert_eq!(archive.snapshot_size(b.id), SnapshotSize::Unknown);
        assert!(archive.annotations(b.id)?.0.is_empty());
        assert!(archive.load(b.id)?.is_none());
        assert_eq!(archive.annotations(a.id)?.0.len(), 1);
        assert_eq!(snapshot()?, saved);
        let catalog = archive.project_catalog()?;
        assert_eq!(catalog.names[&project], "Shared");
        assert_eq!(catalog.recordings[&Recording::of(&a.source)], project);
        assert_eq!(catalog.overrides.len(), 1);
        assert_eq!(catalog.details.len(), 1);
        assert!(catalog.details[&a.id].favorite);
        assert_eq!(fs::read(&iq)?, b"original");
        fs::rename(&iq, dir.join("moved.iq"))?;
        archive.delete_record(&a)?;
        let reopened = Archive::at(path)?;
        assert!(reopened.records()?.is_empty());
        for outcome in [Outcome::Cancelled, Outcome::Failed] {
            a.outcome = outcome;
            reopened.save(&mut a, None)?;
            assert!(a.id > b.id);
            reopened.delete_record(&a)?;
            b.id = a.id;
        }
        Ok(())
    }

    #[test]
    fn delete_record_preserves_other_l2c_snapshots_when_iq_is_missing() -> Result<()> {
        let dir = test_directory("delete-l2c");
        let db = Archive::at(dir.join("runs.sqlite3"))?;
        let mut draft = Draft::default();
        draft.select_signal(Signal::L2c);
        let run = l2c::tests::fixture();
        let mut record = Record {
            id: 0,
            source: Source::File {
                path: dir.join("absent.iq"),
                format: IqFormat::Int8,
            },
            outcome: Outcome::Complete,
            settings: draft.settings()?,
            started_at: 1,
            samples: run.samples,
            scans: 0,
            detected: true,
            message: None,
        };
        db.save(&mut record, Some(&run))?;
        let first = record.clone();
        db.save(&mut record, Some(&run))?;
        db.delete_record(&first)?;
        assert_eq!(
            db.load(record.id)?.unwrap().l2c.unwrap().csv(),
            run.l2c.unwrap().csv()
        );
        Ok(())
    }
}

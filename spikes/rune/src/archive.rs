use crate::config::Settings;
use crate::receiver::{Run, Source};
use chrono::{Local, TimeZone};
use directories::ProjectDirs;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use std::path::PathBuf;
use std::time::Duration;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete,
    Cancelled,
    Failed,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Complete => "Complete",
            Self::Cancelled => "Cancelled",
            Self::Failed => "Failed",
        }
    }
}

#[derive(Clone)]
pub struct Record {
    pub id: i64,
    pub source: Source,
    pub settings: Settings,
    pub outcome: Outcome,
    pub started_at: i64,
    pub samples: usize,
    pub scans: usize,
    pub detected: bool,
    pub message: Option<String>,
}

impl Record {
    pub fn date(&self) -> String {
        Local
            .timestamp_millis_opt(self.started_at)
            .single()
            .map_or_else(
                || "Unknown date".into(),
                |date| date.format("%Y-%m-%d · %H:%M:%S").to_string(),
            )
    }

    pub fn matches(&self, query: &str) -> bool {
        self.source.name().to_lowercase().contains(query)
            || self.source.format().to_lowercase().contains(query)
            || self.outcome.label().to_lowercase().contains(query)
            || self.date().contains(query)
    }
}

#[derive(Clone)]
pub struct Archive(PathBuf);

impl Archive {
    pub fn open() -> Result<Self> {
        if let Some(path) = std::env::var_os("GNSSCOPE_RUNE_LIBRARY") {
            return Self::at(path.into());
        }
        let project = ProjectDirs::from("org", "GNSScope", "GNSScope")
            .ok_or("Application data directory is unavailable")?;
        Self::at(project.data_local_dir().join("rune-runs.sqlite3"))
    }

    fn at(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let archive = Self(path);
        let mut db = archive.connect()?;
        db.execute_batch("PRAGMA journal_mode = WAL;")?;
        let schema = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        schema.execute_batch(
            "CREATE TABLE IF NOT EXISTS workbench_preferences (name TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS analysis_runs (
                 id INTEGER PRIMARY KEY,
                 source TEXT NOT NULL,
                 outcome TEXT NOT NULL CHECK(outcome IN ('Complete','Cancelled','Failed')),
                 started_at INTEGER NOT NULL,
                 samples INTEGER NOT NULL,
                 scans INTEGER NOT NULL CHECK(scans >= 0),
                 detected INTEGER NOT NULL,
                 message TEXT,
                 snapshot TEXT,
                 settings TEXT,
                 CHECK ((outcome = 'Complete') = (snapshot IS NOT NULL))
             );",
        )?;
        let has_settings: bool = schema.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('analysis_runs') WHERE name = 'settings')",
            [], |row| row.get(0),
        )?;
        if !has_settings {
            schema.execute("ALTER TABLE analysis_runs ADD COLUMN settings TEXT", [])?;
        }
        schema.commit()?;
        Ok(archive)
    }

    fn connect(&self) -> Result<Connection> {
        let db = Connection::open(&self.0)?;
        db.busy_timeout(Duration::from_secs(2))?;
        Ok(db)
    }

    pub fn preference(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .connect()?
            .query_row(
                "SELECT value FROM workbench_preferences WHERE name=?1",
                [name],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn remember(&self, name: &str, value: &str) -> Result<()> {
        self.connect()?.execute("INSERT INTO workbench_preferences(name,value) VALUES (?1,?2) ON CONFLICT(name) DO UPDATE SET value=excluded.value", params![name,value])?;
        Ok(())
    }

    pub fn save(&self, record: &mut Record, run: Option<&Run>) -> Result<()> {
        let db = self.connect()?;
        let source = serde_json::to_string(&record.source)?;
        let snapshot = run.map(serde_json::to_string).transpose()?;
        let settings = serde_json::to_string(&record.settings)?;
        db.execute(
            "INSERT INTO analysis_runs (source, outcome, started_at, samples, scans, detected, message, snapshot, settings)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![source, record.outcome.label(), record.started_at, i64::try_from(record.samples)?, i64::try_from(record.scans)?, record.detected, record.message, snapshot, settings],
        )?;
        record.id = db.last_insert_rowid();
        Ok(())
    }

    pub fn records(&self) -> Result<Vec<Record>> {
        let db = self.connect()?;
        let mut query = db.prepare(
            "SELECT id, source, outcome, started_at, samples, scans, detected, message, settings FROM analysis_runs ORDER BY id DESC",
        )?;
        let mut rows = query.query([])?;
        let mut records = Vec::new();
        while let Some(row) = rows.next()? {
            records.push(Record {
                id: row.get(0)?,
                source: serde_json::from_str(&row.get::<_, String>(1)?)?,
                outcome: match row.get::<_, String>(2)?.as_str() {
                    "Complete" => Outcome::Complete,
                    "Cancelled" => Outcome::Cancelled,
                    "Failed" => Outcome::Failed,
                    _ => return Err("Unknown run outcome".into()),
                },
                started_at: row.get(3)?,
                samples: usize::try_from(row.get::<_, i64>(4)?)?,
                scans: usize::try_from(row.get::<_, i64>(5)?)?,
                detected: row.get(6)?,
                message: row.get(7)?,
                settings: row
                    .get::<_, Option<String>>(8)?
                    .as_deref()
                    .map(serde_json::from_str)
                    .transpose()?
                    .unwrap_or_default(),
            });
        }
        Ok(records)
    }

    pub fn load(&self, id: i64) -> Result<Option<Run>> {
        let snapshot = self
            .connect()?
            .query_row(
                "SELECT snapshot FROM analysis_runs WHERE id = ?1 AND snapshot IS NOT NULL",
                [id],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        Ok(snapshot
            .map(|json| serde_json::from_str(&json))
            .transpose()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receiver::Epoch;
    use crate::telemetry::Telemetry;
    use gnss_core::io::IqFormat;
    use std::path::Path;

    #[test]
    fn archives_restore_a_snapshot_after_reopen() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "gnsscope-rune-test-{}-{}.sqlite3",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let outcome = round_trip(&path);
        let cleanup = std::fs::remove_file(path);
        outcome?;
        cleanup?;
        Ok(())
    }

    fn round_trip(path: &Path) -> Result<()> {
        let legacy = Connection::open(path)?;
        legacy.execute_batch(
            "CREATE TABLE analysis_runs (id INTEGER PRIMARY KEY, source TEXT NOT NULL,
              outcome TEXT NOT NULL, started_at INTEGER NOT NULL, samples INTEGER NOT NULL,
              scans INTEGER NOT NULL, detected INTEGER NOT NULL, message TEXT, snapshot TEXT);",
        )?;
        legacy.execute(
            "INSERT INTO analysis_runs VALUES (1, ?1, 'Complete', 42, 160000, 1, 0, NULL, ?2)",
            params![
                serde_json::to_string(&Source::Zero)?,
                serde_json::to_string(&Run {
                    samples: 160_000,
                    scans: 1,
                    ..Run::default()
                })?
            ],
        )?;
        drop(legacy);
        let archive = Archive::at(path.into())?;
        let original = archive.records()?;
        assert_eq!(original[0].settings, Settings::default());
        assert_eq!(archive.load(1)?.unwrap().samples, 160_000);
        let mut record = Record {
            id: 0,
            settings: Settings {
                duration_ms: 25,
                ..Settings::default()
            },
            source: Source::File {
                path: "removed.iq".into(),
                format: IqFormat::Int16,
            },
            outcome: Outcome::Complete,
            started_at: 100,
            samples: 256,
            scans: 0,
            detected: false,
            message: None,
        };
        let run = Run {
            samples: 256,
            epochs: vec![Epoch {
                start_sample: 0,
                samples: 256,
                rms_dbfs: -12.0,
                spectrum_dbfs: Some(vec![-15.0; 256]),
                telemetry: Telemetry::default(),
            }],
            ..Run::default()
        };
        archive.save(&mut record, Some(&run))?;
        let first_id = record.id;
        record.source = Source::Zero;
        record.outcome = Outcome::Cancelled;
        record.samples = 0;
        archive.save(&mut record, None)?;
        let reopened = Archive::at(path.into())?;
        let entries = reopened.records()?;
        assert_eq!(
            entries.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [record.id, first_id, 1]
        );
        assert_eq!(entries[1].source.format(), "Int16 LE IQ");
        assert!(entries[1].matches("removed.iq"));
        assert_eq!(entries[1].settings.duration_ms, 25);
        assert!(reopened.load(record.id)?.is_none());
        let snapshot = reopened.load(first_id)?.expect("saved snapshot");
        assert_eq!(
            snapshot.epochs[0].spectrum_dbfs,
            run.epochs[0].spectrum_dbfs
        );
        Ok(())
    }
}

use crate::DesktopTimer;
use crate::config::Settings;
use crate::receiver::{Run, Source};
use crate::telemetry::{AcqGrid, AcqRecord, MAX_RUN_GRIDS};
use chrono::{Local, TimeZone};
use directories::ProjectDirs;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

mod deletion;
mod projects;
mod research;

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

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
            || self.settings.signal.title().to_lowercase().contains(query)
            || self.source.format().to_lowercase().contains(query)
            || self.outcome.label().to_lowercase().contains(query)
            || self.date().contains(query)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SnapshotSize {
    Bytes(u64),
    Absent,
    #[default]
    Unknown,
}

impl From<Option<u64>> for SnapshotSize {
    fn from(bytes: Option<u64>) -> Self {
        bytes.map_or(Self::Absent, Self::Bytes)
    }
}

#[derive(Default)]
struct StorageSizes {
    snapshots: BTreeMap<i64, SnapshotSize>,
    files: Option<u64>,
}

#[derive(Clone)]
pub struct Archive(PathBuf, Arc<Mutex<StorageSizes>>, OpenFlags);

#[derive(Clone, Default)]
pub(super) struct SnapshotMetadata {
    pub sha256: [u8; 32],
    pub defaulted_settings: Vec<String>,
}

impl Archive {
    pub(crate) fn location() -> Result<PathBuf> {
        if let Some(path) = std::env::var_os("GNSSCOPE_RUNE_LIBRARY") {
            return Ok(path.into());
        }
        let project = ProjectDirs::from("org", "GNSScope", "GNSScope")
            .ok_or("Application data directory is unavailable")?;
        Ok(project.data_local_dir().join("rune-runs.sqlite3"))
    }
    pub fn open() -> Result<Self> {
        Self::at(Self::location()?)
    }

    // Headless comparisons must never initialize or migrate a library.
    pub(crate) fn existing() -> Result<Self> {
        Ok(Self::read_only(Self::location()?))
    }

    fn read_only(path: PathBuf) -> Self {
        Self(path, Arc::default(), OpenFlags::SQLITE_OPEN_READ_ONLY)
    }

    pub(super) fn at(path: PathBuf) -> Result<Self> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let archive = Self(path, Arc::default(), OpenFlags::default());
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
             );
             CREATE TABLE IF NOT EXISTS run_id_floor (
                 singleton INTEGER PRIMARY KEY CHECK(singleton = 1), last_deleted INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS l5_run_archives (
                 run_id INTEGER PRIMARY KEY REFERENCES analysis_runs(id),
                 archive_id TEXT NOT NULL UNIQUE, seals TEXT NOT NULL,
                 source TEXT NOT NULL, settings TEXT NOT NULL, started_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS run_annotations (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, run_id INTEGER NOT NULL REFERENCES analysis_runs(id),
                 epoch INTEGER NOT NULL CHECK(epoch >= 0), sample INTEGER NOT NULL CHECK(sample >= 0),
                 prn INTEGER CHECK(prn BETWEEN 1 AND 32), text TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS run_annotations_run ON run_annotations(run_id, epoch, id);
             CREATE TABLE IF NOT EXISTS workspace_presets (
                 id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE, layout TEXT NOT NULL
             );",
        )?;
        let has_settings: bool = schema.query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('analysis_runs') WHERE name = 'settings')",
            [], |row| row.get(0),
        )?;
        if !has_settings {
            schema.execute("ALTER TABLE analysis_runs ADD COLUMN settings TEXT", [])?;
        }
        projects::create_tables(&schema)?;
        schema.commit()?;
        Ok(archive)
    }

    fn connect(&self) -> Result<Connection> {
        let db = Connection::open_with_flags(&self.0, self.2)?;
        db.busy_timeout(Duration::from_secs(2))?;
        if self.2.contains(OpenFlags::SQLITE_OPEN_READ_ONLY) {
            // A copy made before desktop migration may lack the optional
            // settings column or the V02 binding table. These connection-local
            // views give the same defaults without changing the on-disk schema.
            let (settings, bindings): (bool, bool) = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('analysis_runs') WHERE name='settings'),
                        EXISTS(SELECT 1 FROM sqlite_schema WHERE name='l5_run_archives')",
                [], |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if !settings {
                db.execute_batch("CREATE TEMP VIEW analysis_runs AS SELECT *, NULL AS settings FROM main.analysis_runs")?;
            }
            if !bindings {
                db.execute_batch("CREATE TEMP VIEW l5_run_archives(run_id, archive_id, seals, source, settings, started_at)
                    AS SELECT NULL, NULL, NULL, NULL, NULL, NULL WHERE FALSE")?;
            }
        }
        Ok(db)
    }

    pub fn snapshot_size(&self, id: i64) -> SnapshotSize {
        self.1
            .lock()
            .ok()
            .and_then(|sizes| sizes.snapshots.get(&id).copied())
            .unwrap_or_default()
    }

    /// Last measured file footprint, including the WAL and shared-memory sidecars.
    pub fn file_bytes(&self) -> Option<u64> {
        self.1.lock().ok()?.files
    }

    fn remember_sizes(&self, snapshots: impl IntoIterator<Item = (i64, SnapshotSize)>) {
        if let Ok(mut sizes) = self.1.lock() {
            sizes.snapshots.extend(snapshots);
            sizes.files = library_file_bytes(&self.0).ok();
        }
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
        self.write_preference(name, value, false).map(|_| ())
    }

    // A snapshot commit can own the WAL writer for several frames. Only view
    // checkpoints can defer a busy write and retry after the receiver finishes.
    pub(super) fn write_preference(
        &self,
        name: &str,
        value: &str,
        defer_busy: bool,
    ) -> Result<bool> {
        let db = self.connect()?;
        if defer_busy {
            db.busy_timeout(Duration::ZERO)?;
        }
        match db.execute("INSERT INTO workbench_preferences(name,value) VALUES (?1,?2) ON CONFLICT(name) DO UPDATE SET value=excluded.value", params![name,value]) {
            Ok(_) => Ok(true),
            Err(e) if defer_busy && e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, record: &mut Record, run: Option<&Run>) -> Result<()> {
        if let Some(run) = run {
            validate_signal(run, record.settings, &record.source, record.samples)?;
        }
        let indexed = run.and_then(|r| r.l2c.as_deref()).filter(|d| d.l5);
        if let Some(data) = indexed {
            if data.seals.is_none() {
                return Err("Cannot write an unsealed GPS-L5 snapshot".into());
            }
            data.check_archive(&self.0, None)?;
        }
        if run.is_some_and(|run| {
            run.epochs
                .iter()
                .map(|epoch| epoch.telemetry.acq_grids.len())
                .sum::<usize>()
                > MAX_RUN_GRIDS
        }) {
            return Err("Too many acquisition grids in processing run".into());
        }
        let db = self.connect()?;
        let source = serde_json::to_string(&record.source)?;
        let pack = DesktopTimer::start();
        let snapshot = run.map(serde_json::to_string).transpose()?;
        let packed = pack.elapsed();
        let snapshot_size = snapshot.as_ref().map(|json| json.len() as u64).into();
        let settings = serde_json::to_string(&record.settings)?;
        // Commit a new L5 row and its independent sidecar identity together.
        let commit = DesktopTimer::start();
        let transaction = indexed.map(|_| db.unchecked_transaction()).transpose()?;
        // Older libraries use INTEGER PRIMARY KEY without AUTOINCREMENT. Never
        // recycle a deleted ID referenced by an old view, report or comparison.
        db.execute(
            "INSERT INTO analysis_runs (id, source, outcome, started_at, samples, scans, detected, message, snapshot, settings)
             VALUES (1 + max(coalesce((SELECT max(id) FROM analysis_runs),0),
                             coalesce((SELECT last_deleted FROM run_id_floor),0)),
                     ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![source, record.outcome.label(), record.started_at, i64::try_from(record.samples)?, i64::try_from(record.scans)?, record.detected, record.message, snapshot, settings],
        )?;
        let run_id = db.last_insert_rowid();
        if let (Some(tx), Some(data)) = (transaction, indexed) {
            tx.execute("INSERT INTO l5_run_archives(run_id,archive_id,seals,source,settings,started_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![run_id, data.archive_id.unwrap().to_string(), serde_json::to_string(&data.seals)?,source,settings,record.started_at])?;
            tx.commit()?;
        }
        let committed = commit.elapsed();
        record.id = run_id;
        drop(db);
        self.remember_sizes([(record.id, snapshot_size)]);
        if run.is_some() {
            DesktopTimer::log(packed, "snapshot_pack", record.id, "ok");
        }
        DesktopTimer::log(
            committed,
            "sqlite_commit",
            record.id,
            record.outcome.label(),
        );
        Ok(())
    }

    #[cfg(test)]
    pub fn records(&self) -> Result<Vec<Record>> {
        self.list_records().map(|(records, _)| records)
    }

    pub(super) fn list_records(&self) -> Result<(Vec<Record>, usize)> {
        let db = self.connect()?;
        // octet_length reads the byte count from SQLite's record metadata,
        // including when the TEXT value spans overflow pages.
        let mut query = db.prepare(
            "SELECT id, source, outcome, started_at, samples, scans, detected, message, settings,
                    octet_length(snapshot) FROM analysis_runs ORDER BY id DESC",
        )?;
        let mut rows = query.query([])?;
        let mut records = Vec::new();
        let mut damaged = 0;
        let mut sizes = Vec::new();
        while let Some(row) = rows.next()? {
            let id = row.get(0)?;
            let bytes = row
                .get::<_, Option<i64>>(9)?
                .map(u64::try_from)
                .transpose()?;
            sizes.push((id, bytes.into()));
            // A corrupt source or settings cell must not hide unrelated runs.
            let record = (|| -> Result<Record> {
                Ok(Record {
                    id,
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
                })
            })();
            match record {
                Ok(record) => records.push(record),
                Err(_) => damaged += 1,
            }
        }
        drop(rows);
        drop(query);
        drop(db);
        self.remember_sizes(sizes);
        Ok((records, damaged))
    }

    // Serialization already checked each matrix payload. If replay would
    // discard any grid, use the normal loader without changing the live run.
    pub(super) fn can_reuse(run: &Run) -> bool {
        // A cached L5 run only holds the last epoch. Revalidate on the replay worker.
        if run.l2c.as_ref().is_some_and(|s| s.l5) {
            return false;
        }
        let mut remaining = MAX_RUN_GRIDS;
        run.epochs.iter().all(|epoch| {
            let t = &epoch.telemetry;
            t.acq_grids.iter().all(replay_grid_filter(
                &t.acquisitions,
                t.simulated,
                &mut remaining,
            ))
        })
    }

    #[cfg(test)]
    pub fn load(&self, id: i64) -> Result<Option<Run>> {
        self.read_replay(id, &AtomicBool::new(false))
    }

    pub(super) fn read_replay(&self, id: i64, cancel: &AtomicBool) -> Result<Option<Run>> {
        self.read_snapshot(id, cancel, true, |text, _| {
            crate::replay::decode(text, cancel)
        })
    }

    pub(super) fn read_experiment(&self, id: i64, cancel: &AtomicBool) -> Result<Option<Run>> {
        self.read_snapshot(id, cancel, false, |text, _| {
            crate::replay::decode_experiment(text, cancel)
        })
    }

    // Identify exactly the bytes decoded for this comparison. L5 sidecars
    // are bound to the snapshot and independently checked on interval reads.
    pub(super) fn comparison_snapshot(
        &self,
        id: i64,
        cancel: &AtomicBool,
    ) -> Result<Option<(Run, SnapshotMetadata)>> {
        use sha2::{Digest, Sha256};
        let mut metadata = SnapshotMetadata::default();
        let run = self.read_snapshot(id, cancel, false, |text, raw_settings| {
            metadata.sha256 = Sha256::digest(text.as_bytes()).into();
            // Legacy rows may have no settings or only a subset. A current
            // L1 C/A row intentionally omits `signal` when serialized.
            let saved: serde_json::Value = serde_json::from_str(raw_settings.unwrap_or("{}"))?;
            if let serde_json::Value::Object(fields) = serde_json::to_value(Settings::default())? {
                metadata.defaulted_settings = fields
                    .keys()
                    .filter(|key| saved.get(key).is_none())
                    .cloned()
                    .collect();
            }
            crate::replay::decode_experiment(text, cancel)
        })?;
        Ok(run.map(|r| (r, metadata)))
    }

    // File dialogs and comparison windows keep only a locator. Resolve it again
    // against the owning row, never against an arbitrary directory of equal size.
    pub(crate) fn l5_snapshot(archive: u64) -> Result<Box<crate::l2c::Snapshot>> {
        let library = Self::existing()?;
        let db = library.connect()?;
        let owner = db
            .query_row(
                "SELECT run_id FROM l5_run_archives WHERE archive_id=?1",
                [archive.to_string()],
                |row| row.get::<_, i64>(0),
            )
            .optional()?;
        let id = match owner {
            Some(id) => id,
            None => Self::legacy_owner(&db, archive)?,
        };
        let data = library
            .read_experiment(id, &AtomicBool::new(false))?
            .and_then(|r| r.l2c)
            .filter(|d| d.l5 && d.archive_id == Some(archive))
            .ok_or("GPS-L5 archive no longer belongs to this run")?;
        Ok(data)
    }

    fn legacy_owner(db: &Connection, archive: u64) -> Result<i64> {
        // V01 has no reverse index. Avoid parsing unrelated L1/L2 snapshots.
        let mut query = db.prepare("SELECT id FROM analysis_runs WHERE outcome='Complete'
                AND CASE WHEN json_valid(settings) THEN json_extract(settings,'$.signal') END='GPS-L5'
                AND CASE WHEN json_valid(snapshot) THEN json_extract(snapshot,'$.l2c.archive_id') END=?1 LIMIT 2")?;
        let mut rows = query.query([i64::try_from(archive)?])?;
        let id = rows.next()?.ok_or("Unknown GPS-L5 archive")?.get(0)?;
        if rows.next()?.is_some() {
            return Err("Ambiguous GPS-L5 archive".into());
        }
        Ok(id)
    }

    fn read_snapshot(
        &self,
        id: i64,
        cancel: &AtomicBool,
        replay: bool,
        parse: impl FnOnce(&str, Option<&str>) -> serde_json::Result<Run>,
    ) -> Result<Option<Run>> {
        let check = || -> Result<()> {
            if cancel.load(Ordering::Acquire) {
                return Err("Replay cancelled".into());
            }
            Ok(())
        };
        check()?;
        let query = DesktopTimer::start();
        let snapshot = self.connect().and_then(|db| {
            let row = db
                .query_row(
                    "SELECT r.snapshot, r.settings, r.source, r.samples, a.archive_id, a.seals,
                        a.source=r.source AND a.settings=r.settings AND a.started_at=r.started_at
                     FROM analysis_runs r LEFT JOIN l5_run_archives a ON a.run_id=r.id
                     WHERE r.id = ?1 AND r.outcome = 'Complete' AND r.snapshot IS NOT NULL",
                    [id],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, Option<String>>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, i64>(3)?,
                            row.get::<_, Option<String>>(4)?,
                            row.get::<_, Option<String>>(5)?,
                            row.get::<_, Option<bool>>(6)?,
                        ))
                    },
                )
                .optional()?;
            Ok(row)
        });
        query.finish(
            "replay_query",
            id,
            match &snapshot {
                Ok(Some(_)) => "ok",
                Ok(None) => "missing",
                Err(_) => "error",
            },
        );
        check()?;
        let Some((snapshot, settings, source, samples, archive_id, seals, matches_record)) =
            snapshot?
        else {
            return Ok(None);
        };
        let decode = DesktopTimer::start();
        let parsed = (|| -> Result<_> {
            let raw_settings = settings.as_deref();
            let settings = raw_settings
                .map(serde_json::from_str)
                .transpose()?
                .unwrap_or_default();
            let source = serde_json::from_str(&source)?;
            let run = parse(&snapshot, raw_settings)?;
            Ok((run, settings, source))
        })();
        drop(snapshot);
        decode.finish(
            "replay_decode",
            id,
            if cancel.load(Ordering::Acquire) {
                "cancelled"
            } else if parsed.is_ok() {
                "ok"
            } else {
                "error"
            },
        );
        let (mut run, settings, source) = parsed?;
        check()?;
        let validate = DesktopTimer::start();
        let checked = (|| -> Result<()> {
            validate_signal(&run, settings, &source, usize::try_from(samples)?)?;
            let indexed = run.l2c.as_deref_mut().filter(|data| data.l5);
            if let Some(saved) = archive_id {
                let data = indexed.as_deref().ok_or("Missing GPS-L5 snapshot")?;
                if matches_record != Some(true)
                    || Some(saved) != data.archive_id.map(|id| id.to_string())
                    || data.seals.is_none()
                    || seals != Some(serde_json::to_string(&data.seals)?)
                {
                    return Err("GPS-L5 history identity mismatch".into());
                }
            } else if let Some(data) = indexed.as_deref()
                && (data.seals.is_some()
                    || Self::legacy_owner(&self.connect()?, data.archive_id.unwrap())? != id)
            {
                return Err("Missing GPS-L5 history binding".into());
            }
            if let Some(data) = indexed {
                data.library = Some(self.0.clone());
                data.check_archive(&self.0, replay.then_some(cancel))?;
            }
            let mut remaining = MAX_RUN_GRIDS;
            for epoch in &mut run.epochs {
                check()?;
                let telemetry = &mut epoch.telemetry;
                telemetry.acq_grids.retain(replay_grid_filter(
                    &telemetry.acquisitions,
                    telemetry.simulated,
                    &mut remaining,
                ));
            }
            Ok(())
        })();
        validate.finish(
            "replay_validate",
            id,
            if cancel.load(Ordering::Acquire) {
                "cancelled"
            } else if checked.is_ok() {
                "ok"
            } else {
                "error"
            },
        );
        checked?;
        Ok(Some(run))
    }
}

fn validate_signal(run: &Run, settings: Settings, source: &Source, samples: usize) -> Result<()> {
    if settings.cnav_admission.is_some() && !settings.cnav() {
        return Err("CNAV options require L2C or L5".into());
    }
    if settings.components()
        || run.components.is_some()
        || settings.component_prns.is_some()
        || settings.component_tuning.is_some()
    {
        if !matches!(source, Source::File { .. })
            || settings.component_config(source.encoding()).is_err()
            || samples != run.samples
            || run.scans != 0
            || run.cm.is_some()
            || run.l2c.is_some()
            || !run.epochs.is_empty()
            || run.detection.is_some()
            || !run
                .components
                .as_ref()
                .is_some_and(|d| d.valid(settings, samples))
        {
            return Err("Invalid B1I or L1C snapshot or mismatched settings".into());
        }
        return Ok(());
    }
    if !settings.l5() && !settings.l5_health_policy.strict() {
        return Err("L5 health policy requires GPS-L5.".into());
    }
    if settings.cnav() || run.l2c.is_some() {
        if !matches!(source, Source::File { .. })
            || settings.check_cnav(source.encoding()).is_err()
            || run.cm.is_some()
            || !run.epochs.is_empty()
            || run.detection.is_some()
            || run.scans != 0
            || samples != run.samples
            || settings.file_samples(samples as u64) != samples
            || !run.l2c.as_ref().is_some_and(|data| {
                data.l5 == settings.l5()
                    && data.rate() == settings.sample_rate_hz as u64
                    && u64::from(data.interval_ms()) == settings.resolved().pvt_output_rate_ms
                    && data.valid(samples as u64)
                    && data.epochs.iter().all(|e| {
                        let cfg = settings.resolved();
                        e.profile_grid == cfg.profile_grid.cnav().grid(data.l5)
                            && e.candidates.is_some()
                                == (cfg.enable_carrier_smoothing || cfg.enable_kalman)
                            && e.candidates.as_ref().is_none_or(|c| {
                                (!c.kalman_selected || cfg.enable_kalman)
                                    && (c.smoothed.is_none() || cfg.enable_carrier_smoothing)
                            })
                    })
                    && (settings.prn == 0
                        || data.epochs.iter().all(|epoch| {
                            epoch.solution.is_none()
                                && epoch.channels.iter().all(|c| c.prn == settings.prn)
                        }))
                    && data
                        .epochs
                        .last()
                        .is_some_and(|e| e.policy() == settings.l5_health_policy)
            })
        {
            return Err(format!(
                "Invalid {} snapshot or mismatched settings",
                settings.signal.title()
            )
            .into());
        }
        return Ok(());
    }
    if let Some(cm) = &run.cm {
        if !matches!(source, Source::File { .. })
            || settings.check_cm(source.encoding()).is_err()
            || !run.epochs.is_empty()
            || run.detection.is_some()
            || samples != run.samples
            || !cm.valid(settings, samples as u64)
        {
            return Err("Invalid GPS-L2CM snapshot or mismatched settings".into());
        }
    } else if settings.cm() {
        return Err("Missing GPS-L2CM snapshot".into());
    }
    Ok(())
}

fn replay_grid_filter<'a>(
    acquisitions: &'a [AcqRecord],
    simulated: bool,
    remaining: &'a mut usize,
) -> impl FnMut(&Arc<AcqGrid>) -> bool + 'a {
    let mut seen = BTreeSet::new();
    move |grid| {
        let mut records = acquisitions
            .iter()
            .filter(|record| (record.prn, record.at_ms) == (grid.prn, grid.at_ms));
        if *remaining == 0
            || grid.simulated != simulated
            || !records.next().is_some_and(|record| grid.matches(record))
            || records.next().is_some()
            || !seen.insert((grid.prn, grid.at_ms))
        {
            return false;
        }
        *remaining -= 1;
        true
    }
}

fn library_file_bytes(path: &Path) -> std::io::Result<u64> {
    let mut total = std::fs::metadata(path)?.len();
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = path.as_os_str().to_os_string();
        sidecar.push(suffix);
        match std::fs::metadata(sidecar) {
            Ok(metadata) => {
                total = total
                    .checked_add(metadata.len())
                    .ok_or_else(|| std::io::Error::other("Library file size exceeds u64"))?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(total)
}

#[cfg(test)]
pub(super) fn test_directory(name: &str) -> PathBuf {
    // Parallel fixtures can observe the same clock tick in one test process.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::var_os("GNSSCOPE_RUNE_LIBRARY")
        .map(PathBuf::from)
        .and_then(|path| path.parent().map(std::path::Path::to_owned))
        .unwrap_or_else(std::env::temp_dir);
    root.join(format!(
        "{name}-{}-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receiver::Epoch;
    use crate::telemetry::{AcqGrid, AcqRecord, Telemetry};
    use gnss_core::io::IqFormat;
    use std::path::Path;
    use std::sync::Arc;

    // Literal schema and payload shape from v0.5.0. Keep this independent of
    // current serialization so the fixture exercises an actual upgrade path.
    const V05_SCHEMA: &str =
        "CREATE TABLE workbench_preferences (name TEXT PRIMARY KEY, value TEXT NOT NULL);
        CREATE TABLE analysis_runs (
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
        );";
    const V05_SNAPSHOT: &str = r#"{"samples":4000,"scans":1,"detection":{"epoch":0,"doppler_hz":2500.0,"code_phase":132.0,"peak_ratio":4.5},"epochs":[{"start_sample":0,"samples":4000,"rms_dbfs":-12.0,"spectrum_dbfs":null,"telemetry":{"satellites":[],"position":null,"events":["ACQ G01 +2500 Hz 4.5×"],"simulated":false,"iq":null,"tracks":[],"acquisitions":[{"prn":1,"at_ms":0,"doppler_hz":2500.0,"code_phase":132.0,"peak_ratio":4.5,"detected":true,"scans":1}],"nav":[],"nav_global":null,"residuals":[],"candidates":[],"pvt_age_ms":null}}]}"#;

    #[test]
    fn headless_comparison_reads_legacy_snapshots_without_initializing_or_migrating() -> Result<()>
    {
        use sha2::{Digest, Sha256};
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("library.sqlite3");
        let reader = Archive::read_only(path.clone());
        assert!(reader.list_records().is_err());
        assert!(!path.exists());
        let db = Connection::open(&path)?;
        db.execute_batch(&V05_SCHEMA.replace("settings TEXT,", ""))?;
        db.execute(
            "INSERT INTO analysis_runs VALUES (1, ?1, 'Complete', 42, 4000, 1, 1, NULL, ?2)",
            params![r#""Reference""#, V05_SNAPSHOT],
        )?;
        drop(db);
        let before = std::fs::read(&path)?;
        assert_eq!(reader.records()?[0].settings, Settings::default());
        let (run, metadata) = reader
            .comparison_snapshot(1, &AtomicBool::new(false))?
            .unwrap();
        assert_eq!(run.len(), 1);
        assert_eq!(
            metadata.sha256,
            <[u8; 32]>::from(Sha256::digest(V05_SNAPSHOT))
        );
        let fields = serde_json::to_value(Settings::default())?;
        assert_eq!(
            metadata.defaulted_settings.len(),
            fields.as_object().unwrap().len()
        );
        assert!(
            metadata
                .defaulted_settings
                .iter()
                .any(|k| k == "sample_rate_hz")
        );
        assert!(reader.remember("layout", "{}").is_err());
        assert_eq!(std::fs::read(path)?, before);
        Ok(())
    }

    #[test]
    fn v05_library_reports_sizes_and_replays_without_rewriting_snapshot() -> Result<()> {
        let dir = test_directory("archive-v05");
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("rune-runs.sqlite3");
        let legacy = Connection::open(&path)?;
        legacy.execute_batch("PRAGMA journal_mode = WAL;")?;
        legacy.execute_batch(V05_SCHEMA)?;
        let schema_sql = |db: &Connection| -> rusqlite::Result<String> {
            db.query_row(
                "SELECT sql FROM sqlite_schema WHERE name = 'analysis_runs'",
                [],
                |row| row.get(0),
            )
        };
        let original_schema = schema_sql(&legacy)?;
        legacy.execute(
            "INSERT INTO workbench_preferences VALUES ('layout', '{\"runs_open\":true}')",
            [],
        )?;
        let source = r#"{"File":{"path":"removed.iq","format":"Int8"}}"#;
        let settings = r#"{"sample_rate_hz":4000000,"duration_ms":25,"prn":1}"#;
        let large_snapshot = format!("{V05_SNAPSHOT}{}", " ".repeat(65_536));
        legacy.execute(
            "INSERT INTO analysis_runs VALUES (1, ?1, 'Complete', 42, 4000, 1, 1, NULL, ?2, ?3),
                (2, ?1, 'Cancelled', 43, 0, 0, 0, NULL, NULL, ?3),
                (3, ?1, 'Failed', 44, 0, 0, 0, 'Read error', NULL, ?3),
                (4, ?1, 'Complete', 45, 0, 0, 0, NULL, '', ?3),
                (5, ?1, 'Complete', 46, 4000, 1, 1, NULL, ?4, ?3)",
            params![source, V05_SNAPSHOT, settings, large_snapshot],
        )?;

        let archive = Archive::at(path.clone())?;
        assert_eq!(archive.snapshot_size(1), SnapshotSize::Unknown);
        assert_eq!(archive.file_bytes(), None);
        let records = archive.records()?;
        assert_eq!(
            records.iter().map(|record| record.id).collect::<Vec<_>>(),
            [5, 4, 3, 2, 1]
        );
        assert_ne!(V05_SNAPSHOT.len(), V05_SNAPSHOT.chars().count());
        assert_eq!(
            archive.snapshot_size(1),
            SnapshotSize::Bytes(V05_SNAPSHOT.len() as u64)
        );
        assert_eq!(archive.snapshot_size(2), SnapshotSize::Absent);
        assert_eq!(archive.snapshot_size(3), SnapshotSize::Absent);
        assert_eq!(archive.snapshot_size(4), SnapshotSize::Bytes(0));
        assert_eq!(
            archive.snapshot_size(5),
            SnapshotSize::Bytes(large_snapshot.len() as u64)
        );
        let file_len = |name: &str| std::fs::metadata(dir.join(name)).map(|file| file.len());
        let expected = file_len("rune-runs.sqlite3")?
            + file_len("rune-runs.sqlite3-wal")?
            + file_len("rune-runs.sqlite3-shm")?;
        assert_eq!(archive.file_bytes(), Some(expected));
        assert_eq!(records[4].settings.duration_ms, 25);
        let run = archive.load(1)?.expect("replay from the stored snapshot");
        assert_eq!(run.detection.unwrap().doppler_hz, 2500.0);
        assert_eq!(run.epochs[0].telemetry.acquisitions.len(), 1);
        assert!(run.epochs[0].telemetry.acq_grids.is_empty());
        assert!(archive.load(2)?.is_none());
        assert!(archive.load(3)?.is_none());
        assert!(archive.load(4).is_err());
        assert_eq!(
            archive.preference("layout")?.as_deref(),
            Some(r#"{"runs_open":true}"#)
        );
        let saved: (String, String, String) = legacy.query_row(
            "SELECT source, snapshot, settings FROM analysis_runs WHERE id = 1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        assert_eq!(saved, (source.into(), V05_SNAPSHOT.into(), settings.into()));
        assert_eq!(schema_sql(&legacy)?, original_schema);
        Ok(())
    }

    #[test]
    fn empty_library_reports_file_size_and_no_snapshot_measurements() -> Result<()> {
        let dir = test_directory("archive-empty");
        let path = dir.join("rune-runs.sqlite3");
        let archive = Archive::at(path.clone())?;
        assert!(archive.records()?.is_empty());
        assert_eq!(archive.snapshot_size(1), SnapshotSize::Unknown);
        assert_eq!(archive.file_bytes(), Some(std::fs::metadata(path)?.len()));
        Ok(())
    }

    #[test]
    fn archives_restore_a_snapshot_after_reopen() -> Result<()> {
        let dir = test_directory("archive");
        std::fs::create_dir_all(&dir)?;
        round_trip(&dir.join("rune-runs.sqlite3"))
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
                telemetry: Telemetry {
                    acquisitions: vec![AcqRecord {
                        prn: 31,
                        at_ms: 0,
                        doppler_hz: 250.0,
                        code_phase: 0.25575,
                        peak_ratio: 4.0,
                        detected: true,
                        scans: 1,
                    }],
                    acq_grids: vec![Arc::new(AcqGrid {
                        prn: 31,
                        at_ms: 0,
                        doppler_hz: vec![-70.0, 0.0, 250.0],
                        code_chips: vec![0.0, 0.25575, 1022.0],
                        power: vec![0.0, 1.0, 0.3, 0.0, 0.1, 0.5, 0.0, 4.0, 0.2],
                        peak_row: 2,
                        peak_col: 1,
                        simulated: false,
                    })],
                    ..Telemetry::default()
                },
            }],
            ..Run::default()
        };
        archive.save(&mut record, Some(&run))?;
        let first_id = record.id;
        let payload_bytes = serde_json::to_string(&run)?.len() as u64;
        assert_eq!(
            archive.clone().snapshot_size(first_id),
            SnapshotSize::Bytes(payload_bytes)
        );
        record.source = Source::Zero;
        record.outcome = Outcome::Cancelled;
        record.samples = 0;
        archive.save(&mut record, None)?;
        assert_eq!(archive.snapshot_size(record.id), SnapshotSize::Absent);
        let reopened = Archive::at(path.into())?;
        let entries = reopened.records()?;
        assert_eq!(
            reopened.snapshot_size(first_id),
            SnapshotSize::Bytes(payload_bytes)
        );
        assert_eq!(reopened.snapshot_size(record.id), SnapshotSize::Absent);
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
        assert_eq!(
            snapshot.epochs[0].telemetry.acq_grids,
            run.epochs[0].telemetry.acq_grids
        );
        assert_eq!(
            snapshot.epochs[0].telemetry.acquisitions,
            run.epochs[0].telemetry.acquisitions
        );
        assert!(reopened.load(1)?.unwrap().epochs.is_empty());

        // Simulate a damaged payload alongside valid, duplicate, and unmatched grids.
        let mut damaged = serde_json::to_value(&run)?;
        let grids = damaged["epochs"][0]["telemetry"]["acq_grids"]
            .as_array_mut()
            .unwrap();
        grids.push(grids[0].clone());
        grids.push(serde_json::json!("%%%"));
        grids.push(serde_json::json!({"power": [0]}));
        let mut unmatched = (*run.epochs[0].telemetry.acq_grids[0]).clone();
        unmatched.at_ms += 1;
        let extra_grid = serde_json::to_value(Telemetry {
            acq_grids: vec![Arc::new(unmatched)],
            ..Telemetry::default()
        })?;
        grids.push(extra_grid["acq_grids"][0].clone());
        reopened.connect()?.execute(
            "INSERT INTO analysis_runs SELECT ?1, source, outcome, started_at, samples, scans, detected,
             message, ?2, settings FROM analysis_runs WHERE id = ?3",
            params![record.id + 1, damaged.to_string(), first_id],
        )?;
        let restored = reopened.load(record.id + 1)?.unwrap();
        assert_eq!(
            restored.epochs[0].telemetry.acq_grids,
            snapshot.epochs[0].telemetry.acq_grids
        );
        assert_eq!(
            reopened.load(first_id)?.unwrap().epochs[0]
                .telemetry
                .acq_grids,
            run.epochs[0].telemetry.acq_grids
        );
        Ok(())
    }
}

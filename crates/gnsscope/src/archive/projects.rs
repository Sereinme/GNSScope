use super::{Archive, Connection, Result, Source, TransactionBehavior, params};
use crate::projects::{Catalog, Details, Recording, valid_name};

pub(super) fn create_tables(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS library_projects (
            id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE COLLATE NOCASE
        );
        CREATE TABLE IF NOT EXISTS project_recordings (
            source TEXT PRIMARY KEY NOT NULL, project_id INTEGER NOT NULL REFERENCES library_projects(id)
        );
        CREATE TABLE IF NOT EXISTS run_project_overrides (
            run_id INTEGER PRIMARY KEY REFERENCES analysis_runs(id), project_id INTEGER REFERENCES library_projects(id)
        );
        CREATE TABLE IF NOT EXISTS run_details (
            run_id INTEGER PRIMARY KEY REFERENCES analysis_runs(id), name TEXT NOT NULL,
            note TEXT NOT NULL, favorite INTEGER NOT NULL CHECK(favorite IN (0,1))
        );",
    )?;
    Ok(())
}

impl Archive {
    fn project_connection(&self) -> Result<Connection> {
        let db = self.connect()?;
        db.execute_batch("PRAGMA foreign_keys = ON;")?;
        Ok(db)
    }

    pub(crate) fn project_catalog(&self) -> Result<Catalog> {
        let mut db = self.project_connection()?;
        let tx = db.transaction()?;
        let mut catalog = Catalog::default();
        {
            let mut query = tx.prepare("SELECT id, name FROM library_projects ORDER BY id")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                match (row.get::<_, i64>(0), row.get::<_, String>(1)) {
                    (Ok(id), Ok(name)) if id > 0 && !name.is_empty() && valid_name(&name) => {
                        catalog.names.insert(id, name);
                    }
                    _ => catalog.skipped += 1,
                }
            }
        }
        {
            let mut query = tx.prepare("SELECT source, project_id FROM project_recordings")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let source = row
                    .get::<_, String>(0)
                    .ok()
                    .and_then(|text| serde_json::from_str::<Source>(&text).ok());
                match (source, row.get::<_, i64>(1)) {
                    (Some(source), Ok(id)) if catalog.names.contains_key(&id) => {
                        catalog.recordings.insert(Recording::of(&source), id);
                    }
                    _ => catalog.skipped += 1,
                }
            }
        }
        {
            let mut query = tx.prepare("SELECT run_id, project_id FROM run_project_overrides")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let id = row.get(0)?;
                match row.get::<_, Option<i64>>(1) {
                    Ok(project) if project.is_none_or(|id| catalog.names.contains_key(&id)) => {
                        catalog.overrides.insert(id, project);
                    }
                    _ => catalog.skipped += 1,
                }
            }
        }
        {
            let mut query = tx.prepare("SELECT run_id, name, note, favorite FROM run_details")?;
            let mut rows = query.query([])?;
            while let Some(row) = rows.next()? {
                let id = row.get(0)?;
                if let (Ok(name), Ok(note), Ok(favorite @ 0..=1)) =
                    (row.get(1), row.get(2), row.get::<_, i64>(3))
                {
                    let details = Details {
                        name,
                        note,
                        favorite: favorite == 1,
                    };
                    if details.valid() {
                        catalog.details.insert(id, details);
                        continue;
                    }
                }
                catalog.damaged.insert(id);
                catalog.skipped += 1;
            }
        }
        tx.commit()?;
        Ok(catalog)
    }

    pub(crate) fn write_project(&self, id: Option<i64>, name: &str) -> Result<i64> {
        if name.is_empty() || !valid_name(name) {
            return Err("Invalid project name".into());
        }
        let db = self.project_connection()?;
        if let Some(id) = id {
            if db.execute(
                "UPDATE library_projects SET name=?1 WHERE id=?2",
                params![name, id],
            )? != 1
            {
                return Err("Unknown project".into());
            }
            Ok(id)
        } else {
            db.execute("INSERT INTO library_projects(name) VALUES (?1)", [name])?;
            Ok(db.last_insert_rowid())
        }
    }

    // No assignment change when editing only the title, note or favorite.
    pub(crate) fn write_run_details(
        &self,
        id: i64,
        details: &Details,
        assignment: Option<Option<i64>>,
    ) -> Result<()> {
        if !details.valid() {
            return Err("Invalid run details".into());
        }
        let mut db = self.project_connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute("INSERT INTO run_details(run_id,name,note,favorite) VALUES (?1,?2,?3,?4)
            ON CONFLICT(run_id) DO UPDATE SET name=excluded.name, note=excluded.note, favorite=excluded.favorite",
            params![id, details.name, details.note, details.favorite])?;
        if let Some(project) = assignment {
            tx.execute(
                "INSERT INTO run_project_overrides(run_id,project_id) VALUES (?1,?2)
                ON CONFLICT(run_id) DO UPDATE SET project_id=excluded.project_id",
                params![id, project],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn move_recording(
        &self,
        source: &Source,
        project: Option<i64>,
        overrides: &[i64],
    ) -> Result<()> {
        let source = serde_json::to_string(source)?;
        let mut db = self.project_connection()?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(id) = project {
            tx.execute(
                "INSERT INTO project_recordings(source,project_id) VALUES (?1,?2)
                ON CONFLICT(source) DO UPDATE SET project_id=excluded.project_id",
                params![source, id],
            )?;
        } else {
            tx.execute("DELETE FROM project_recordings WHERE source=?1", [source])?;
        }
        {
            let mut clear = tx.prepare("DELETE FROM run_project_overrides WHERE run_id=?1")?;
            for id in overrides {
                clear.execute([id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

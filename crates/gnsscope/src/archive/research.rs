use super::*;
use crate::research::{Annotation, SavedPreset};
use crate::workspace::Preset;

impl Archive {
    pub(crate) fn annotations(&self, run: i64) -> Result<(Vec<Annotation>, bool)> {
        let db = self.connect()?;
        let mut query = db.prepare("SELECT id, epoch, sample, prn, text FROM run_annotations WHERE run_id=?1 ORDER BY epoch, id")?;
        let rows = query.query_map([run], |r| {
            let index = |column| {
                let value: i64 = r.get(column)?;
                usize::try_from(value)
                    .map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
            };
            Ok(Annotation {
                id: r.get(0)?,
                epoch: index(1)?,
                sample: index(2)?,
                prn: r.get(3)?,
                text: r.get(4)?,
            })
        })?;
        let mut damaged = false;
        let items = rows
            .filter_map(|r| match r {
                Ok(note) if note.valid() => Some(note),
                _ => {
                    damaged = true;
                    None
                }
            })
            .collect();
        Ok((items, damaged))
    }

    pub(crate) fn write_annotation(&self, run: i64, note: &Annotation) -> Result<()> {
        let db = self.connect()?;
        let count = if note.id == 0 {
            db.execute(
                "INSERT INTO run_annotations(run_id,epoch,sample,prn,text)
                SELECT id,?2,?3,?4,?5 FROM analysis_runs WHERE id=?1 AND outcome='Complete'",
                params![
                    run,
                    i64::try_from(note.epoch)?,
                    i64::try_from(note.sample)?,
                    note.prn,
                    note.text
                ],
            )?
        } else {
            db.execute(
                "UPDATE run_annotations SET prn=?3,text=?4 WHERE run_id=?1 AND id=?2",
                params![run, note.id, note.prn, note.text],
            )?
        };
        changed(count)
    }

    pub(crate) fn remove_annotation(&self, run: i64, id: i64) -> Result<()> {
        changed(self.connect()?.execute(
            "DELETE FROM run_annotations WHERE run_id=?1 AND id=?2",
            params![run, id],
        )?)
    }

    pub(crate) fn presets(&self) -> Result<(Vec<SavedPreset>, bool)> {
        let db = self.connect()?;
        let mut query =
            db.prepare("SELECT id,name,layout FROM workspace_presets ORDER BY name,id")?;
        let rows = query.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut damaged = false;
        let items = rows
            .filter_map(|r| {
                let entry = r
                    .ok()
                    .filter(|(_, name, _)| crate::research::valid_text(name, 80))
                    .and_then(|(id, name, raw)| {
                        Some(SavedPreset {
                            id,
                            name,
                            layout: Preset::decode(&raw)?,
                        })
                    });
                damaged |= entry.is_none();
                entry
            })
            .collect();
        Ok((items, damaged))
    }

    pub(crate) fn insert_preset(&self, name: &str, layout: Preset) -> Result<()> {
        self.connect()?.execute(
            "INSERT INTO workspace_presets(name,layout) VALUES (?1,?2)",
            params![name, serde_json::to_string(&layout)?],
        )?;
        Ok(())
    }

    pub(crate) fn rename_preset(&self, id: i64, name: &str) -> Result<()> {
        changed(self.connect()?.execute(
            "UPDATE workspace_presets SET name=?2 WHERE id=?1",
            params![id, name],
        )?)
    }

    pub(crate) fn update_preset(&self, id: i64, layout: Preset) -> Result<()> {
        changed(self.connect()?.execute(
            "UPDATE workspace_presets SET layout=?2 WHERE id=?1",
            params![id, serde_json::to_string(&layout)?],
        )?)
    }

    pub(crate) fn remove_preset(&self, id: i64) -> Result<()> {
        changed(
            self.connect()?
                .execute("DELETE FROM workspace_presets WHERE id=?1", [id])?,
        )
    }
}

fn changed(count: usize) -> Result<()> {
    if count == 1 {
        Ok(())
    } else {
        Err("Record is no longer available".into())
    }
}

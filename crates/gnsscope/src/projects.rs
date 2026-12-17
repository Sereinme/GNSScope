//! Library organization is independent of the displayed run, draft and receiver queue.
use crate::archive::{Archive, Record};
use crate::{ARCHIVE_PAGE_SIZE, Source, State};
use rune::TextEdit;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Recording {
    File {
        path: OsString,
        format: &'static str,
    },
    Demo,
    Reference,
    Zero,
}

impl Recording {
    pub(crate) fn of(source: &Source) -> Self {
        match source {
            Source::File { path, .. } => Self::File {
                path: path.as_os_str().to_owned(),
                format: source.format(),
            },
            Source::Demo => Self::Demo,
            Source::Reference => Self::Reference,
            Source::Zero => Self::Zero,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Details {
    pub name: String,
    pub note: String,
    pub favorite: bool,
}

pub(crate) fn valid_name(name: &str) -> bool {
    name == name.trim() && !name.chars().any(char::is_control) && name.chars().count() <= 120
}

impl Details {
    pub(crate) fn valid(&self) -> bool {
        valid_name(&self.name) && self.note.chars().count() <= 4096 && !self.note.contains('\0')
    }
}

#[derive(Default)]
pub(crate) struct Catalog {
    pub names: BTreeMap<i64, String>,
    pub recordings: BTreeMap<Recording, i64>,
    // A present entry with no project explicitly removes one run from its recording's project.
    pub overrides: BTreeMap<i64, Option<i64>>,
    pub details: BTreeMap<i64, Details>,
    pub damaged: BTreeSet<i64>,
    pub skipped: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    All,
    Unassigned,
    Project(i64),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Editor {
    Project(Option<i64>),
    Recording(i64),
    Run(i64),
}

#[derive(Default)]
pub(crate) struct Projects {
    pub catalog: Catalog,
    pub scope: Scope,
    pub adding_to: Option<i64>,
    pub favorites: bool,
    pub chronological: bool,
    pub picker: bool,
    pub editor: Option<Editor>,
    pub name: TextEdit,
    pub note: TextEdit,
    pub destination: Option<i64>,
    pub choosing: bool,
    pub failure: Option<String>,
    pub saved: Option<Editor>,
    pub unavailable: bool,
    pub collapsed: BTreeSet<(Option<i64>, Recording)>,
}

impl Projects {
    pub(crate) fn run_name(&self, id: i64) -> Option<&str> {
        let name = self.catalog.details.get(&id)?.name.as_str();
        (!name.is_empty()).then_some(name)
    }

    pub(crate) fn favorite(&self, id: i64) -> bool {
        self.catalog.details.get(&id).is_some_and(|d| d.favorite)
    }

    pub(crate) fn project(&self, record: &Record) -> Option<i64> {
        if let Some(&assignment) = self.catalog.overrides.get(&record.id) {
            return assignment;
        }
        if self.catalog.recordings.is_empty() {
            return None;
        }
        self.catalog
            .recordings
            .get(&Recording::of(&record.source))
            .copied()
    }

    pub(crate) fn matches(&self, record: &Record, query: &str) -> bool {
        if self.favorites && !self.favorite(record.id) {
            return false;
        }
        if self.scope == Scope::All && query.is_empty() {
            return true;
        }
        let project = self.project(record);
        match self.scope {
            Scope::Project(id) if project != Some(id) => return false,
            Scope::Unassigned if project.is_some() => return false,
            _ => {}
        }
        query.is_empty()
            || record.matches(query)
            || format!("#{}", record.id) == query
            || crate::i18n::tr(record.outcome.label())
                .to_lowercase()
                .contains(query)
            || crate::i18n::tr(&record.source.name())
                .to_lowercase()
                .contains(query)
            || matches!(&record.source, Source::File { path, .. } if path.to_string_lossy().to_lowercase().contains(query))
            || project
                .and_then(|id| self.catalog.names.get(&id))
                .is_some_and(|name| name.to_lowercase().contains(query))
            || self.catalog.details.get(&record.id).is_some_and(|d| {
                d.name.to_lowercase().contains(query) || d.note.to_lowercase().contains(query)
            })
    }

    pub(crate) fn close(&mut self) {
        self.editor = None;
        self.choosing = false;
        self.failure = None;
        self.saved = None;
    }
}

impl State {
    pub(crate) fn load_projects(&mut self) {
        match self.archive.as_ref().map(Archive::project_catalog) {
            Some(Ok(catalog)) => {
                self.projects.catalog = catalog;
                self.projects.unavailable = false;
            }
            error => {
                if let Some(Err(error)) = error {
                    eprintln!("Could not load projects: {error}");
                }
                self.projects.unavailable = true;
            }
        }
    }

    pub(crate) fn project_scope(&mut self, scope: Scope) {
        self.projects.scope = scope;
        self.projects.adding_to = None;
        self.projects.saved = None;
        self.projects.picker = false;
        self.projects.collapsed.clear();
        self.archive_limit = ARCHIVE_PAGE_SIZE;
    }

    pub(crate) fn edit_project_item(&mut self, editor: Editor) {
        let p = &mut self.projects;
        let mut note = String::new();
        let name = match editor {
            Editor::Project(id) => id
                .and_then(|id| p.catalog.names.get(&id))
                .cloned()
                .unwrap_or_default(),
            Editor::Run(id) | Editor::Recording(id) => {
                let Some(record) = self.records.iter().find(|r| r.id == id) else {
                    return;
                };
                p.destination = if matches!(editor, Editor::Recording(_)) {
                    p.adding_to.or_else(|| {
                        p.catalog
                            .recordings
                            .get(&Recording::of(&record.source))
                            .copied()
                    })
                } else {
                    p.adding_to.or_else(|| p.project(record))
                };
                let details = p.catalog.details.get(&id).cloned().unwrap_or_default();
                note = details.note;
                details.name
            }
        };
        p.picker = false;
        p.saved = None;
        p.failure = None;
        p.editor = Some(editor);
        p.choosing = matches!(editor, Editor::Recording(_)) && p.adding_to.is_none();
        p.name = TextEdit::new(name);
        p.note = TextEdit::new(note);
    }

    pub(crate) fn toggle_run_favorite(&mut self, id: i64) {
        let p = &mut self.projects;
        if p.catalog.damaged.contains(&id) || p.unavailable {
            return;
        }
        p.saved = None;
        let mut details = p.catalog.details.get(&id).cloned().unwrap_or_default();
        details.favorite = !details.favorite;
        let result = self
            .archive
            .as_ref()
            .ok_or_else(|| "Missing library".into())
            .and_then(|db| db.write_run_details(id, &details, None));
        match result {
            Ok(()) => {
                p.catalog.details.insert(id, details);
                p.failure = None;
            }
            Err(error) => {
                eprintln!("Could not update favorite: {error}");
                p.failure = Some(
                    self.ui
                        .language
                        .choose(
                            "Could not save favorite. Try again.",
                            "收藏保存失败，请重试。",
                        )
                        .into(),
                );
            }
        }
    }

    pub(crate) fn save_project_item(&mut self) {
        let lang = self.ui.language;
        let Some(editor) = self.projects.editor else {
            return;
        };
        let name = self.projects.name.text.trim().to_owned();
        let error = if matches!(editor, Editor::Project(_)) && name.is_empty() {
            Some(lang.choose("Enter a project name.", "请输入项目名称。"))
        } else if !valid_name(&name) {
            Some(lang.choose(
                "Use a single line of up to 120 characters.",
                "名称限一行，最多 120 个字符。",
            ))
        } else if let Editor::Project(current) = editor
            && self
                .projects
                .catalog
                .names
                .iter()
                .any(|(&id, n)| Some(id) != current && n.to_lowercase() == name.to_lowercase())
        {
            Some(lang.choose("Project name already in use.", "项目名称已存在。"))
        } else if matches!(editor, Editor::Run(_))
            && (self.projects.note.text.chars().count() > 4096
                || self.projects.note.text.contains('\0'))
        {
            Some(lang.choose(
                "Use up to 4096 characters for notes.",
                "备注最多 4096 个字符。",
            ))
        } else {
            None
        };
        if let Some(error) = error {
            self.projects.failure = Some(error.into());
            return;
        }
        if let Err(error) = self.commit_project_item(editor, name) {
            eprintln!("Could not save project metadata: {error}");
            self.projects.failure = Some(
                lang.choose(
                    "Save failed. Your edits are still here. Try again.",
                    "保存失败，已保留编辑内容，请重试。",
                )
                .into(),
            );
            return;
        }
        self.projects.close();
        if !matches!(editor, Editor::Project(_)) && self.projects.adding_to.is_some() {
            self.project_scope(
                self.projects
                    .destination
                    .map_or(Scope::Unassigned, Scope::Project),
            );
        }
        self.projects.saved = Some(editor);
    }

    fn commit_project_item(&mut self, editor: Editor, name: String) -> crate::archive::Result<()> {
        let db = self.archive.as_ref().ok_or("Missing library")?;
        let p = &mut self.projects;
        let destination = p.destination;
        match editor {
            Editor::Project(id) => {
                let saved = db.write_project(id, &name)?;
                p.catalog.names.insert(saved, name);
                // Keep all recordings accessible for assignment after creating an empty project.
                if id.is_none() {
                    self.project_scope(Scope::All);
                    self.projects.picker = true;
                }
            }
            Editor::Run(id) => {
                if p.catalog.damaged.contains(&id) {
                    return Err("Unreadable run details".into());
                }
                let record = self
                    .records
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or("Missing run")?;
                let details = Details {
                    name,
                    note: p.note.text.clone(),
                    favorite: p.favorite(id),
                };
                let change = (destination != p.project(record)).then_some(destination);
                db.write_run_details(id, &details, change)?;
                p.catalog.details.insert(id, details);
                if let Some(project) = change {
                    p.catalog.overrides.insert(id, project);
                }
            }
            Editor::Recording(id) => {
                let record = self
                    .records
                    .iter()
                    .find(|r| r.id == id)
                    .ok_or("Missing recording")?;
                let key = Recording::of(&record.source);
                let overrides: Vec<_> = self
                    .records
                    .iter()
                    .filter(|r| {
                        p.catalog.overrides.contains_key(&r.id) && Recording::of(&r.source) == key
                    })
                    .map(|r| r.id)
                    .collect();
                db.move_recording(&record.source, destination, &overrides)?;
                for id in overrides {
                    p.catalog.overrides.remove(&id);
                }
                p.collapsed.retain(|(_, recording)| recording != &key);
                if let Some(project) = destination {
                    p.catalog.recordings.insert(key, project);
                } else {
                    p.catalog.recordings.remove(&key);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

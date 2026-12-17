//! Editable research records live alongside immutable run snapshots.
use crate::workspace::Preset;
use crate::{Archive, Dock, State, archive};
use rune::{TextEdit, Tx};

const NOTE_LIMIT: usize = 2000;
const NAME_LIMIT: usize = 80;
pub(crate) const INPUT: &str = "research-input";

#[derive(Clone)]
pub(crate) struct Annotation {
    pub id: i64,
    pub epoch: usize,
    pub sample: usize,
    pub prn: Option<u8>,
    pub text: String,
}

impl Annotation {
    pub fn valid(&self) -> bool {
        self.prn.is_none_or(|prn| (1..=32).contains(&prn)) && valid_text(&self.text, NOTE_LIMIT)
    }
}

pub(crate) fn valid_text(text: &str, max: usize) -> bool {
    !text.trim().is_empty() && text.chars().count() <= max && !text.contains('\0')
}

pub(crate) struct SavedPreset {
    pub id: i64,
    pub name: String,
    pub layout: Preset,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Panel {
    Notes,
    Presets,
}

#[derive(Clone, Copy)]
pub(crate) enum Form {
    Note {
        run: i64,
        id: i64,
        epoch: usize,
        sample: usize,
        prn: Option<u8>,
        scoped: bool,
    },
    Preset(Option<i64>),
}

#[derive(Default)]
pub(crate) struct Research {
    pub panel: Option<Panel>,
    run: Option<i64>,
    notes: Vec<Annotation>,
    pub presets: Vec<SavedPreset>,
    pub form: Option<Form>,
    pub confirm: Option<i64>,
    pub text: TextEdit,
    pub error: Option<&'static str>,
    notes_problem: Option<&'static str>,
}

impl State {
    pub fn annotations(&self) -> &[Annotation] {
        if self.research.run == self.completed_run_id() {
            &self.research.notes
        } else {
            &[]
        }
    }

    pub fn reset_research(&mut self) {
        self.research = Research::default();
    }

    pub fn refresh_annotations(&mut self) {
        let run = self.completed_run_id();
        self.research.run = run;
        self.research.notes.clear();
        self.research.notes_problem = None;
        if let Some(id) = run {
            match self.research_db().and_then(|db| db.annotations(id)) {
                Ok((mut notes, damaged)) => {
                    let n = notes.len();
                    if let Some(run) = self.display_run() {
                        notes.retain(|note| {
                            run.epochs
                                .get(note.epoch)
                                .is_some_and(|epoch| epoch.start_sample == note.sample)
                        });
                    } else {
                        notes.clear();
                    }
                    if damaged || n != notes.len() {
                        self.research.notes_problem =
                            Some("Some saved annotations could not be read");
                    }
                    self.research.notes = notes;
                }
                Err(_) => self.research.notes_problem = Some("Could not read annotations"),
            }
        }
    }

    fn refresh_presets(&mut self) {
        match self.research_db().and_then(Archive::presets) {
            Ok((presets, damaged)) => {
                self.research.presets = presets;
                self.research.error = damaged.then_some("Some workspace presets could not be read");
            }
            Err(_) => {
                self.research.presets.clear();
                self.research.error = Some("Could not read workspace presets");
            }
        }
    }

    fn research_db(&self) -> archive::Result<&Archive> {
        self.archive
            .as_ref()
            .ok_or_else(|| "Library unavailable".into())
    }

    pub fn show_research(&mut self, panel: Panel) {
        self.close_research();
        self.shortcuts = false;
        self.dock = Dock::Analysis;
        self.research.panel = Some(panel);
        match panel {
            Panel::Notes => {
                self.refresh_annotations();
                self.research.error = self.research.notes_problem;
            }
            Panel::Presets => self.refresh_presets(),
        }
    }

    pub fn close_research(&mut self) -> bool {
        self.research.form = None;
        self.research.confirm = None;
        self.research.error = None;
        self.research.panel.take().is_some()
    }

    pub fn edit_annotation(&mut self, id: Option<i64>, tx: &mut Tx) {
        let Some(run) = self.completed_run_id() else {
            return;
        };
        let (id, epoch, sample, prn, text) = if let Some(id) = id {
            let Some(note) = self.annotations().iter().find(|note| note.id == id) else {
                return;
            };
            (id, note.epoch, note.sample, note.prn, note.text.clone())
        } else {
            let epoch = self.cursor();
            let Some(snapshot) = self.display_run().and_then(|run| run.epochs.get(epoch)) else {
                return;
            };
            (
                0,
                epoch,
                snapshot.start_sample,
                self.focus_prn,
                String::new(),
            )
        };
        self.research.form = Some(Form::Note {
            run,
            id,
            epoch,
            sample,
            prn,
            scoped: prn.is_some(),
        });
        self.begin_research_edit(text, tx);
    }

    pub fn edit_preset(&mut self, id: Option<i64>, tx: &mut Tx) {
        let text = if let Some(id) = id {
            let Some(preset) = self.research.presets.iter().find(|preset| preset.id == id) else {
                return;
            };
            preset.name.clone()
        } else {
            String::new()
        };
        self.research.form = Some(Form::Preset(id));
        self.begin_research_edit(text, tx);
    }

    fn begin_research_edit(&mut self, text: String, tx: &mut Tx) {
        self.research.confirm = None;
        self.research.text = TextEdit::new(text);
        tx.focus_when_shown(INPUT, tx.by_keys());
    }

    pub fn save_research(&mut self) {
        let Some(form) = self.research.form else {
            return;
        };
        let text = self.research.text.text.trim().to_owned();
        let note = matches!(form, Form::Note { .. });
        if !valid_text(&text, if note { NOTE_LIMIT } else { NAME_LIMIT }) {
            self.research.error = Some(if note {
                "Enter 1–2000 characters for the annotation"
            } else {
                "Enter 1–80 characters for the preset name"
            });
            return;
        }
        if let Form::Preset(editing) = form
            && self
                .research
                .presets
                .iter()
                .any(|preset| Some(preset.id) != editing && preset.name == text)
        {
            self.research.error = Some("A workspace preset already has this name");
            return;
        }
        let result = self.research_db().and_then(|db| match form {
            Form::Note {
                run,
                id,
                epoch,
                sample,
                prn,
                scoped,
            } if self.completed_run_id() == Some(run) => db.write_annotation(
                run,
                &Annotation {
                    id,
                    epoch,
                    sample,
                    prn: prn.filter(|_| scoped),
                    text,
                },
            ),
            Form::Preset(Some(id)) => db.rename_preset(id, &text),
            Form::Preset(None) if self.display_run().is_some() => {
                db.insert_preset(&text, self.capture_preset())
            }
            _ => Err("Research target is no longer available".into()),
        });
        if result.is_ok() {
            self.research.form = None;
        }
        self.finish_research_write(result);
    }

    pub fn update_workspace_preset(&mut self, id: i64) {
        if self.display_run().is_none() {
            return;
        }
        let result = self
            .research_db()
            .and_then(|db| db.update_preset(id, self.capture_preset()));
        self.finish_research_write(result);
    }

    pub fn apply_workspace_preset(&mut self, id: i64) {
        if let Some(preset) = self.research.presets.iter().find(|preset| preset.id == id) {
            self.apply_preset(preset.layout);
            self.close_research();
        }
    }

    pub fn jump_to_annotation(&mut self, id: i64) {
        let Some(note) = self.annotations().iter().find(|note| note.id == id) else {
            return;
        };
        self.locate_event(note.epoch, note.prn);
        self.close_research();
    }

    pub fn delete_research(&mut self, id: i64) {
        if self.research.confirm != Some(id) {
            return;
        }
        let result = self.research_db().and_then(|db| match self.research.panel {
            Some(Panel::Notes) => db.remove_annotation(
                self.completed_run_id().ok_or("Run is no longer selected")?,
                id,
            ),
            Some(Panel::Presets) => db.remove_preset(id),
            None => Err("Research panel is closed".into()),
        });
        if result.is_ok() {
            self.research.confirm = None;
            self.research.form = None;
        }
        self.finish_research_write(result);
    }

    fn finish_research_write(&mut self, result: archive::Result<()>) {
        if let Err(error) = result {
            eprintln!("GNSScope research write: {error}");
            self.research.error = Some("Could not save research changes");
            return;
        }
        match self.research.panel {
            Some(Panel::Notes) => {
                self.refresh_annotations();
                self.research.error = self.research.notes_problem;
            }
            Some(Panel::Presets) => self.refresh_presets(),
            None => {}
        }
    }
}

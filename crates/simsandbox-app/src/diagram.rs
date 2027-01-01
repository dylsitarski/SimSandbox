//! The Diagram tab (ADR 0042): the open model's node canvas. Moving
//! blocks only changes the layout; other edits rebuild the model and
//! restart the run as soon as it loads. Until then the edited model, the
//! document (ADR 0125), is kept apart from the running one, shown with what
//! is wrong, and the run goes on with the last version that worked: no edit
//! is refused because the model does not work after it. Subsystems open to their inside (ADR 0043), where
//! edits change every use.
//!
//! The data layer (ADR 0050) shows the model's filters and views; editing
//! them applies to the running model without a restart. Undo and redo
//! (Ctrl+Z, Ctrl+Shift+Z) step through the canvas's edits, keeping
//! parameter values changed since.

use crate::canvas::{type_menu, Canvas, Request, Selection};
use crate::live::Model;
use eframe::egui;
use simsandbox_core::reading::{Needed, Unavailable};
use simsandbox_core::registry::Registry;
use simsandbox_file::{FilterEntry, ModelFile, ProbeEntry, ViewEntry};
use simsandbox_session::diagram::{apply_in, Diagram, Edit, NodeKind, Port, Scope};
use simsandbox_session::diagram_paint::Detail;
use simsandbox_session::edit_use::{self, Edited, How, Target};
use simsandbox_session::offers::Offer;
use simsandbox_session::problems::{At, Problem};
use simsandbox_session::renames::Renames;
use simsandbox_session::undo::{
    canvas_state, change, copy_layout, follow, same_measure, value_in, values_changed, write_value,
    Change,
};
use simsandbox_session::Session;
use simsandbox_views::ViewRegistry;

use crate::checking::{Check, Verdict};
use std::time::Duration;

/// How long an edit waits for its check, so that what is quick to check is
/// in the run in the same frame.
#[cfg(not(test))]
const CHECK_WAIT: Duration = Duration::from_millis(8);

/// How many canvas edits can be undone.
const UNDO_DEPTH: usize = 100;

/// What the app should do after a frame of the canvas.
pub enum Outcome {
    /// The ports a node shows changed (ADR 0115): saved, no restart.
    Shown(Scope, String, Vec<String>),
    /// A block dropped on another: offer the connections that fit.
    Wire(String, String),
    /// This version works: it takes the place of the one running, made of
    /// `seen` with `renames`, and goes on from where that is (ADR 0125
    /// point 4); the notes are logged.
    Apply {
        session: Box<Session>,
        seen: Box<ModelFile>,
        renames: Renames,
        notes: Vec<String>,
    },
    /// Save block positions in the running model's file, at a level.
    Moved(Scope, Vec<(String, [f64; 2])>),
    /// Save where data-layer nodes sit: filters and probes by name, views
    /// by place.
    Placed {
        filters: Vec<(String, [f64; 2])>,
        views: Vec<(usize, [f64; 2])>,
        probes: Vec<(String, [f64; 2])>,
        recorder: Option<[f64; 2]>,
    },
    /// Apply these filters, views and probes to the running model, then
    /// log the notes.
    Data {
        filters: Vec<FilterEntry>,
        views: Vec<ViewEntry>,
        probes: Vec<ProbeEntry>,
        recorder: Option<simsandbox_file::RecorderEntry>,
        notes: Vec<String>,
    },
    /// Put every node where this file has it (undoing a move).
    Layout(Box<ModelFile>),
    /// Show a view's tile.
    ShowView(usize),
    /// Which nodes show their values, to save (ADR 0055).
    Opened(Vec<String>),
    /// Which uses are expanded in place, to save (ADR 0066 step 4d).
    Expanded(Vec<String>),
    /// Set a parameter typed on a node (ADR 0053).
    SetValue {
        key: String,
        value: f64,
    },
    /// Go to this problem of the document.
    Problem(Problem),
    /// Take this offer for a problem of the model used there.
    Offer(Vec<String>, Offer),
    /// Open a block's definition, by its path (`car1/car` inside a use).
    Open(String),
    Error(String),
}

/// The model file before an edit, and the level it was made at.
#[derive(Clone)]
struct Snapshot {
    file: ModelFile,
    scope: Scope,
    /// Used model files edited from here and not saved (ADR 0066 4c).
    edited: Edited,
    /// The changes it has that the run does not; `None` once the run has
    /// taken others.
    changes: Option<Vec<String>>,
}

/// The document (ADR 0125) while it differs from the model running.
#[derive(Clone)]
pub struct Document {
    /// The model as edited.
    pub file: ModelFile,
    /// Why it does not run: every problem. None while it is checked, or
    /// works and is held.
    pub problems: Vec<Problem>,
    /// What is offered for each of them (ADR 0125 point 7).
    pub offers: Vec<Vec<Offer>>,
    /// The first of them, as it is said.
    problem: Option<String>,
    /// Plugins whose programs cannot run here: the model works but for
    /// them, and the run keeps the version before until they can (ADR
    /// 0126).
    pub missing: Unavailable,
    /// What its blocks and states were called in the running one.
    renames: Renames,
    /// It was opened so (ADR 0125 point 6): nothing runs yet, only an empty
    /// model stands in for it.
    pub opened: bool,
    /// The running model when they were last brought together: what
    /// changed on it since is brought into `file`.
    run: ModelFile,
}

impl Document {
    /// The document with what changed on the running model, `now`.
    fn followed(&self, now: &ModelFile) -> ModelFile {
        let mut file = follow(&self.file, &self.run, now);
        // Values of what is called otherwise here.
        for (key, was, is) in values_changed(&self.run, now) {
            let here = self.renames.key_now(&file, &key).filter(|k| *k != key);
            if let Some(k) = here.filter(|k| value_in(&file, k) == Some(was)) {
                if same_measure(&self.run, &key, &file, &k) {
                    write_value(&mut file, &k, is);
                }
            }
        }
        if self.opened {
            // The window as arranged for an empty model is not its.
            file.controls.layout.clone_from(&self.file.controls.layout);
        }
        file
    }

    /// The document's text, `run` being the running model's.
    pub fn text(&self, run: &str) -> Result<String, String> {
        let (now, _) = ModelFile::from_json(run).map_err(|e| e.to_string())?;
        Ok(self.followed(&now).to_json())
    }
}

#[derive(Default)]
pub struct DiagramTab {
    pub canvas: Canvas,
    /// What the run says of each activated use now (ADR 0088), set
    /// before each frame.
    pub activations: Vec<(String, bool, u64)>,
    /// Views that draw nothing and why, by place among the tiles (a scene
    /// that does not check, saved or a draft, ADR 0093), set before each
    /// frame: their nodes are marked.
    pub view_problems: Vec<(usize, String)>,
    /// The running model itself waits for programs (ADR 0126), so one that
    /// does too may take over; set as the others.
    pub run_waits: bool,
    /// The level shown: the model, or a subsystem's inside.
    pub scope: Scope,
    /// The subsystem's name as typed for renaming.
    rename: String,
    /// The model as edited, while it is not the one running.
    document: Option<Document>,
    /// What each block had for ports when it could last be built, by the
    /// uses leading to it and its name.
    last_ports: BTreeMap<(Vec<String>, String), [Vec<Port>; 2]>,
    /// The document that was opened without running now works: it starts.
    pub starts: bool,
    /// Hold changes (ADR 0125 point 2): edits wait for Apply, even those
    /// that work.
    pub hold: bool,
    /// Apply was pressed: the document is taken once it is found to work.
    release: bool,
    /// The changes the document has that the run does not, to count them.
    changes: Vec<String>,
    /// What the edits being checked did, for the log.
    notes: Vec<String>,
    /// The version being checked, and which is the newest to check.
    check: Option<Check>,
    revision: u64,
    /// Tests of what happens while a check goes on.
    #[cfg(test)]
    pub impatient: bool,
    /// The running model as an edit last read it, and the used files as it
    /// was opened with them.
    run: Option<ModelFile>,
    run_edited: Edited,
    /// Counts the document's changes, for what is worked out from it.
    pub version: u64,
    cache: Option<Diagram>,
    /// Show the data layer (filters and views); off by default (the
    /// Structure lens, ADR 0108 point 4).
    pub show_data: bool,
    /// The filters and views the cached diagram shows, to redraw when
    /// they change elsewhere (the Data window, the Views tab).
    data_key: String,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// The saved model's folder, where blocks read the files they name
    /// (ADR 0063); set by the app.
    pub folder: Option<std::path::PathBuf>,
    /// A used model opened to see inside (ADR 0066 step 4b), by the path
    /// of uses leading to it; empty at the model's own levels.
    pub inside: Vec<String>,
    /// Its diagram, for that path.
    inside_cache: Option<(Vec<String>, Diagram)>,
    /// Model files edited from inside uses and not saved yet, read in
    /// place of the disk (ADR 0066 step 4c); Save writes them.
    pub edited: Edited,
    /// The answer to the edit question for each use opened, by path,
    /// until the model is closed or an edit is undone.
    pub(crate) choices: BTreeMap<Vec<String>, Target>,
    /// Edits inside a use waiting for that answer, with the name offered
    /// for a new copy.
    pub(crate) asking: Option<Asking>,
    /// Uses shown expanded in place, by path (ADR 0066 step 4d); saved in
    /// `controls.expand`.
    pub expanded: Vec<String>,
}

use std::collections::BTreeMap;

/// Edits inside a use waiting for the edit question's answer.
pub(crate) struct Asking {
    /// The use the edits are in.
    pub(crate) path: Vec<String>,
    edits: Vec<Edit>,
    /// The name offered for a new copy.
    name: String,
    /// The definition of this file it uses, and how many uses it has,
    /// when it is one (ADR 0068).
    definition: Option<(String, usize)>,
}

/// The model file at the end of `path`, a chain of uses of model files
/// from `top` (saved in `folder`), read from disk.
pub(crate) fn used_file(
    top: &ModelFile,
    folder: Option<&std::path::Path>,
    path: &[String],
) -> Result<ModelFile, String> {
    let mut file = top.clone();
    let mut folder = folder
        .map(std::path::Path::to_path_buf)
        .or_else(|| top.folder.clone());
    for name in path {
        let entry = file
            .blocks
            .iter()
            .find(|b| &b.name == name && b.names_model())
            .ok_or_else(|| format!("no model used as '{name}'"))?;
        let (used, _, inner) = simsandbox_file::compose::used_model(entry, folder.as_deref())?;
        folder = inner;
        file = used;
    }
    Ok(file)
}

impl DiagramTab {
    /// Inside a used model: its file's diagram as written, with what the
    /// run gives its values; navigation only, since editing a used model
    /// asks first (ADR 0066 step 4c).
    fn show_inside(
        &mut self,
        ui: &mut egui::Ui,
        model: &Model,
        registry: &Registry,
        views: &ViewRegistry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        let mut back = None;
        let mut renamed = None;
        ui.horizontal(|ui| {
            if ui
                .link("Model")
                .on_hover_text("Back to the whole model")
                .clicked()
            {
                back = Some(0);
            }
            for (k, name) in self.inside.iter().enumerate() {
                ui.label("›");
                if k + 1 < self.inside.len() {
                    if ui.link(name).clicked() {
                        back = Some(k + 1);
                    }
                } else {
                    ui.strong(name);
                }
            }
            let go = self.edits_go(&self.inside);
            let go = go.as_deref();
            ui.weak(format!(
                "· {}",
                go.unwrap_or("a used model: the first edit asks where it goes")
            ));
            // A model defined in this file is renamed here; its uses
            // follow (ADR 0068).
            let defined = match self.inside.as_slice() {
                [name] => model
                    .file
                    .blocks
                    .iter()
                    .find(|b| &b.name == name)
                    .and_then(|b| b.definition_name().map(str::to_string)),
                _ => None,
            };
            if let Some(def) = defined {
                if self.rename.is_empty() {
                    self.rename = def.clone();
                }
                ui.label("model");
                let field =
                    ui.add(egui::TextEdit::singleline(&mut self.rename).desired_width(100.0));
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.small_button("Rename").clicked() || enter) && self.rename.trim() != def {
                    renamed = Some(Edit::RenameModel {
                        from: def,
                        to: self.rename.trim().to_string(),
                    });
                }
            }
        });
        if let Some(e) = renamed {
            self.rename.clear();
            self.inside_cache = None;
            return self.handle(vec![e], registry, current);
        }
        if let Some(k) = back {
            self.inside.truncate(k);
            self.inside_cache = None;
            self.canvas.refit();
            return out;
        }
        if self
            .inside_cache
            .as_ref()
            .is_none_or(|(p, _)| *p != self.inside)
        {
            let top = self.document.as_ref().map_or(&model.file, |d| &d.file);
            match used_file(top, self.folder.as_deref(), &self.inside) {
                Ok(file) => {
                    let mut d = Diagram::new(&file, registry);
                    if self.document.is_some() {
                        let run = || {
                            let folder = self.folder.as_deref();
                            used_file(&model.file, folder, &self.inside)
                                .map(|f| Diagram::new(&f, registry))
                                .ok()
                        };
                        keep_ports(&mut self.last_ports, &self.inside, &mut d, &run);
                    }
                    d.keep_broken();
                    if let Some(doc) = &self.document {
                        d.mark_problems(&self.inside, &doc.problems);
                    }
                    d.observe(
                        &file,
                        &simsandbox_session::plugins::view_types(views, &file),
                    );
                    d.inside = true;
                    if let Some(l) = model.labels.as_ref().filter(|_| self.document.is_none()) {
                        let held = simsandbox_session::labels::held_inside(&l.held, &self.inside);
                        d.mark_held(&file, self.folder.as_deref(), &held);
                    }
                    self.inside_cache = Some((self.inside.clone(), d));
                }
                Err(e) => {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                    if ui.button("Back").clicked() {
                        self.inside.clear();
                    }
                    return out;
                }
            }
        }
        // The run's values, by their names inside it.
        let prefix = format!("{}/", self.inside.join("/"));
        let rows: Vec<simsandbox_session::session::ParamRow> = model
            .params
            .iter()
            .filter_map(|r| {
                let key = r.key.strip_prefix(&prefix)?.to_string();
                Some(simsandbox_session::session::ParamRow { key, ..r.clone() })
            })
            .collect();
        let (_, d) = self.inside_cache.as_mut().expect("built above");
        d.live_values(&rows);
        let (mut edits, requests) = self.canvas.show(ui, d, registry);
        let mut opened = None;
        // Nothing of it runs (the inside of a study, ADR 0070): its values
        // are the model's, changed in the file.
        let running = !rows.is_empty();
        for r in requests {
            if let Request::SetValue { key, value } = &r {
                match key.split_once('.') {
                    Some((block, param)) if !running => edits.push(Edit::SetParam {
                        block: block.into(),
                        param: param.into(),
                        value: *value,
                    }),
                    _ => out.push(Outcome::SetValue {
                        key: format!("{prefix}{key}"),
                        value: *value,
                    }),
                }
                continue;
            }
            if let Request::Open(name) = r {
                match d.node(&name).map(|k| d.nodes[k].kind) {
                    Some(NodeKind::Use) => opened = Some(name),
                    // A block's definition; a study's enters its model
                    // (ADR 0118).
                    Some(NodeKind::Block) => {
                        out.push(Outcome::Open(format!("{}/{name}", self.inside.join("/"))))
                    }
                    _ => {}
                }
            }
        }
        if !edits.is_empty() {
            out.extend(self.begin_edit(edits, registry, current));
        }
        if let Some(name) = opened {
            self.inside.push(name);
            self.inside_cache = None;
            self.canvas.selected = None;
            self.canvas.refit();
        }
        out
    }

    /// The values of node `name` inside the model open at `path`, as its
    /// file writes them (what Definitions shows for a block inside a
    /// study, whose model does not run).
    pub(crate) fn inside_values(
        &self,
        path: &[String],
        name: &str,
    ) -> Option<Vec<simsandbox_session::diagram::NodeValue>> {
        let (p, d) = self.inside_cache.as_ref()?;
        if p != path {
            return None;
        }
        d.node(name).map(|k| d.nodes[k].values.clone())
    }

    /// Edits made inside the used model open: where its answer says, or
    /// the edit question first (ADR 0066 step 4c, ADR 0068).
    pub(crate) fn begin_edit(
        &mut self,
        edits: Vec<Edit>,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        // A person's change to a block's content is a review of what an
        // agent made there (ADR 0107).
        let mut edits = edits;
        let reviews: Vec<Edit> = edits
            .iter()
            .filter_map(|e| e.edited_block())
            .map(|b| Edit::Review {
                block: b.to_string(),
            })
            .collect();
        edits.extend(reviews);
        let mut out = Vec::new();
        match self.choices.get(&self.inside).cloned() {
            Some(target) => out.extend(self.edit_inside(None, &target, edits, registry, current)),
            None => {
                let top = self.base(current).ok().map(|mut top| {
                    top.folder.clone_from(&self.folder);
                    top
                });
                let original = top.clone().and_then(|mut top| {
                    edit_use::prepare(
                        &mut top,
                        self.folder.as_deref(),
                        &mut self.edited.clone(),
                        &self.inside,
                        How::Original,
                    )
                    .ok()
                });
                // A definition of this file (ADR 0068): used once, as a
                // local copy is, its edits go to it without asking.
                let definition = match (&original, &top) {
                    (Some(t), Some(top)) if t.file.is_none() && !t.def.is_empty() => Some((
                        t.def.last().cloned().unwrap_or_default(),
                        edit_use::uses_of(top, t),
                    )),
                    _ => None,
                };
                if let (Some((_, 1)), Some(t)) = (&definition, &original) {
                    self.choices.insert(self.inside.clone(), t.clone());
                    let t = t.clone();
                    out.extend(self.edit_inside(None, &t, edits, registry, current));
                } else {
                    let file = match (&original, &definition) {
                        (_, Some((def, _))) => std::path::PathBuf::from(format!("{def}.ssbx.json")),
                        (Some(t), None) => t.file.clone().unwrap_or_default(),
                        (None, None) => std::path::PathBuf::from("model.ssbx.json"),
                    };
                    let name = edit_use::copy_name(&file, self.folder.as_deref(), &self.edited);
                    let name = name
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.asking = Some(Asking {
                        path: self.inside.clone(),
                        edits,
                        name,
                        definition,
                    });
                }
            }
        }
        out
    }

    /// The model's own diagram, as last drawn.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> Option<&Diagram> {
        self.cache.as_ref()
    }

    /// Where edits of the model used at `path` go, once answered.
    pub(crate) fn edits_go(&self, path: &[String]) -> Option<String> {
        self.choices.get(path).map(|t| match &t.file {
            Some(f) => format!("editing {}", f.display()),
            None => "editing a model defined in this file".to_string(),
        })
    }

    /// The edit question (ADR 0066 step 4c), while edits inside a used
    /// model wait for it: its answer once given, `None` in it to cancel.
    pub(crate) fn question(&mut self, ctx: &egui::Context) -> Option<Option<How>> {
        let Some(Asking {
            name,
            definition,
            path,
            ..
        }) = &mut self.asking
        else {
            return None;
        };
        let definition = definition.clone();
        let asked_path = path.clone();
        let mut how = None;
        let mut cancel = false;
        let shown = asked_path.join(" › ");
        let folder = self.folder.clone();
        egui::Modal::new(egui::Id::new("edit-used-model")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading(format!("Edit {shown}"));
            let (says, original, hover) = match &definition {
                Some((def, n)) => (
                    format!("This is the model '{def}' defined in this file, used {n} times here. Where should the edit go?"),
                    format!("Edit the definition ({n} uses)"),
                    "Every use of it changes".to_string(),
                ),
                None => (
                    "This model is used from a file. Where should the edit go?".to_string(),
                    "Edit the original".to_string(),
                    "The used file changes, for every model using it; Save writes it".to_string(),
                ),
            };
            ui.label(says);
            ui.add_space(6.0);
            if ui.button(original).on_hover_text(hover).clicked() {
                how = Some(How::Original);
            }
            ui.horizontal(|ui| {
                let copy = ui
                    .add_enabled(folder.is_some() && !name.trim().is_empty(), egui::Button::new("Edit as a new copy"))
                    .on_hover_text("A new file next to this model, used here only; others keep the original");
                ui.add(egui::TextEdit::singleline(name).desired_width(180.0));
                if copy.clicked() {
                    if let Some(f) = &folder {
                        how = Some(How::NewCopy(f.join(name.trim())));
                    }
                }
            });
            if folder.is_none() {
                ui.weak("Save this model first to make a copy next to it.");
            }
            if ui
                .button("Make a local copy")
                .on_hover_text("A model defined in this file for this use only, with the same clock and names")
                .clicked()
            {
                how = Some(How::LocalCopy);
            }
            ui.add_space(6.0);
            if ui.button("Cancel").clicked() {
                cancel = true;
            }
        });
        if cancel {
            return Some(None);
        }
        how.map(Some)
    }

    /// Drop the edits waiting for the edit question.
    pub(crate) fn drop_asked(&mut self) {
        self.asking = None;
        self.inside_cache = None;
    }

    /// Carry out the answer `how` for the edits waiting for it.
    pub(crate) fn answer_asked(
        &mut self,
        how: How,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let Some(Asking { edits, path, .. }) = self.asking.take() else {
            return Vec::new();
        };
        // Asked inside a used model, or from an outline on the model's
        // level (ADR 0066 step 4d): answered for that use.
        let here = std::mem::replace(&mut self.inside, path);
        let out = self.answer(edits, how, registry, current);
        self.inside = here;
        out
    }

    /// Carry out the answer `how` to the edit question for the use open,
    /// then apply `edits` inside it.
    pub(crate) fn answer(
        &mut self,
        edits: Vec<Edit>,
        how: How,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut top = match self.base(current) {
            Ok(f) => f,
            Err(e) => return vec![Outcome::Error(e)],
        };
        top.folder.clone_from(&self.folder);
        self.remember(top.clone());
        let mut edited = self.edited.clone();
        let version = self.version;
        match edit_use::prepare(
            &mut top,
            self.folder.as_deref(),
            &mut edited,
            &self.inside,
            how,
        ) {
            Ok(target) => {
                self.edited = edited;
                self.choices.insert(self.inside.clone(), target.clone());
                let out = self.edit_inside(Some(top), &target, edits, registry, current);
                // Nothing changed: nor is there an answer, whose copy was
                // not made.
                if out.iter().all(|o| matches!(o, Outcome::Error(_))) && self.version == version {
                    self.choices.remove(&self.inside);
                }
                out
            }
            Err(e) => {
                self.restore();
                vec![Outcome::Error(e)]
            }
        }
    }

    /// Move the model the use `name` reads out to the file `to` (a model
    /// defined here), or into this file (`None`, a model file), ADR 0068.
    pub(crate) fn move_use(
        &mut self,
        name: &str,
        to: Option<std::path::PathBuf>,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut top = match self.base(current) {
            Ok(f) => f,
            Err(e) => return vec![Outcome::Error(e)],
        };
        top.folder.clone_from(&self.folder);
        self.remember(top.clone());
        let done = match &to {
            Some(path) => {
                let def = top
                    .blocks
                    .iter()
                    .find(|b| b.name == name)
                    .and_then(|b| b.definition_name().map(str::to_string))
                    .unwrap_or_default();
                edit_use::definition_to_file(
                    &mut top,
                    self.folder.as_deref(),
                    &mut self.edited,
                    &def,
                    path,
                )
                .map(|()| format!("Moved the model {def} to {}", path.display()))
            }
            None => edit_use::file_to_definition(&mut top, self.folder.as_deref(), name)
                .map(|key| format!("Put the file {name} uses in this model as the model {key}")),
        };
        let note = match done {
            Ok(n) => n,
            Err(e) => {
                self.restore();
                return vec![Outcome::Error(e)];
            }
        };
        self.cache = None;
        self.choices.clear();
        let mut out = Vec::new();
        self.settle(top, vec![note.clone()], vec![note], registry, &mut out);
        out
    }

    /// Undo what was remembered last, without a redo step: an edit that
    /// could not be made.
    fn restore(&mut self) {
        if let Some(snap) = self.undo.pop() {
            self.edited = snap.edited;
            simsandbox_file::compose::set_edited(self.edited.clone());
        }
    }

    /// Apply `edits` made inside the used model open to `target`; `top`
    /// is the model as prepared for it (already remembered for undo), or
    /// the current one.
    pub(crate) fn edit_inside(
        &mut self,
        top: Option<ModelFile>,
        target: &Target,
        edits: Vec<Edit>,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        let mut top = match top {
            Some(t) => t,
            None => match self.base(current) {
                Ok(mut t) => {
                    t.folder.clone_from(&self.folder);
                    self.remember(t.clone());
                    t
                }
                Err(e) => return vec![Outcome::Error(e)],
            },
        };
        self.inside_cache = None;
        let mut model = match edit_use::read(&top, &self.edited, target) {
            Ok(m) => m,
            Err(e) => {
                self.restore();
                return vec![Outcome::Error(e)];
            }
        };
        let mut notes = Vec::new();
        // The files its blocks name are found from its own folder.
        let folder = model.folder.clone().or_else(|| self.folder.clone());
        simsandbox_core::reading::in_folder(folder.as_deref(), || {
            for e in &edits {
                match apply_in(&mut model, &Scope::Model, registry, e) {
                    Ok(note) => notes.push(note),
                    Err(err) => out.push(Outcome::Error(err)),
                }
            }
        });
        if notes.is_empty() {
            self.restore();
            return out;
        }
        if let Err(e) = edit_use::write(&mut top, &mut self.edited, target, &model) {
            self.restore();
            out.push(Outcome::Error(e));
            return out;
        }
        self.settle(top, notes.clone(), notes, registry, &mut out);
        out
    }

    /// The diagram as drawn, for tests that edit it without a frame.
    #[cfg(test)]
    pub(crate) fn set_drawn(&mut self, d: Diagram) {
        self.cache = Some(d);
    }

    /// The run took the document, or another model was opened: draw it
    /// afresh.
    pub fn reset(&mut self) {
        self.drop_document();
        self.run = None;
        self.run_edited.clone_from(&self.edited);
        for s in self.undo.iter_mut().chain(&mut self.redo) {
            s.changes = None;
        }
        self.changed();
    }

    /// The document is the model running again.
    fn drop_document(&mut self) {
        self.document = None;
        self.check = None;
        self.release = false;
        self.changes.clear();
        self.notes.clear();
    }

    /// Whether edits are held now: not in a model nothing runs of yet.
    pub fn holds(&self) -> bool {
        self.hold && !self.document.as_ref().is_some_and(|d| d.opened)
    }

    /// Whether edits are kept out of the run: they do not work, or are
    /// held (and not merely being checked).
    pub fn waits(&self) -> bool {
        self.document.is_some() && (self.problem().is_some() || self.holds())
    }

    /// How many changes the run does not have.
    pub fn held_changes(&self) -> usize {
        match self.document {
            Some(_) => self.changes.len().max(1),
            None => 0,
        }
    }

    /// Whether a check is under way.
    pub fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// Give the run the changes held, once they are found to work.
    pub fn apply_held(
        &mut self,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        if self.document.is_some() {
            if let Err(e) = self.base(current) {
                return vec![Outcome::Error(e)];
            }
            self.release = true;
            self.check_newest(registry);
            self.await_check(registry, &mut out);
        }
        out
    }

    /// Set values while changes are held: in the document alone. Returns
    /// the keys it has no place for.
    pub fn hold_values(
        &mut self,
        values: &[(String, f64)],
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
        out: &mut Vec<Outcome>,
    ) -> Vec<String> {
        if self.document.is_none() {
            let file = match self.base(current) {
                Ok(f) => f,
                Err(e) => {
                    out.push(Outcome::Error(e));
                    return Vec::new();
                }
            };
            self.document = Some(Document {
                run: self.run.take().unwrap_or_default(),
                file,
                problems: Vec::new(),
                offers: Vec::new(),
                problem: None,
                missing: Unavailable::new(),
                renames: Renames::default(),
                opened: false,
            });
        }
        let mut refused = Vec::new();
        for (key, value) in values {
            let d = self.document.as_mut().expect("made above");
            if !write_value(&mut d.file, key, *value) {
                refused.push(key.clone());
                continue;
            }
            self.count(value_change(key));
        }
        self.changed();
        // A value may be what was wrong.
        if self.problem().is_some() {
            self.check_newest(registry);
            self.await_check(registry, out);
        }
        refused
    }

    /// The value held for `key`, if it is another than the run's.
    pub fn held_value(&self, key: &str) -> Option<f64> {
        let d = self.document.as_ref().filter(|_| self.holds())?;
        value_in(&d.file, key)
    }

    fn count(&mut self, change: String) {
        if !change.is_empty() && !self.changes.contains(&change) {
            self.changes.push(change);
        }
    }

    /// The document changed: what was worked out from it is not its any
    /// more.
    fn changed(&mut self) {
        self.version += 1;
        self.cache = None;
        self.inside_cache = None;
    }

    /// Check the document again, what it may read having changed.
    pub fn check_again(
        &mut self,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        if self.document.is_some() {
            match self.base(current) {
                Ok(file) => self.settle(file, Vec::new(), Vec::new(), registry, &mut out),
                Err(e) => out.push(Outcome::Error(e)),
            }
        }
        out
    }

    /// Change the document by `edit`, a change the diagram has no edit for
    /// (the update order, fusion, a schedule); it can be undone like one.
    pub fn change_file(
        &mut self,
        edit: impl FnOnce(&mut ModelFile),
        note: &str,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut file = match self.base(current) {
            Ok(f) => f,
            Err(e) => return vec![Outcome::Error(e)],
        };
        self.remember(file.clone());
        edit(&mut file);
        let mut out = Vec::new();
        let note = vec![note.to_string()];
        self.settle(file, note.clone(), note, registry, &mut out);
        out
    }

    /// Back to the running version, dropping the edits it does not have;
    /// Undo brings them back.
    pub fn back_to_run(
        &mut self,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Result<(), String> {
        if self.document.is_some() {
            let file = self.base(current)?;
            self.remember(file);
            self.drop_document();
            if self.edited != self.run_edited {
                self.edited.clone_from(&self.run_edited);
                simsandbox_file::compose::set_edited(self.edited.clone());
                self.choices.clear();
            }
            self.changed();
        }
        Ok(())
    }

    /// The document, while it is not the model running.
    pub fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }

    /// Why the document does not run, if it does not.
    pub fn problem(&self) -> Option<&str> {
        self.document.as_ref()?.problem.as_deref()
    }

    /// A value set on the running model goes into the document too, where
    /// that has the same parameter (ADR 0125 point 5).
    pub fn value_set(&mut self, key: &str, value: f64) {
        let Some(d) = &mut self.document else {
            return;
        };
        let Some(here) = d.renames.key_now(&d.file, key) else {
            return;
        };
        let differs = value_in(&d.file, &here).is_some_and(|v| v != value);
        if differs && same_measure(&d.run, key, &d.file, &here) {
            write_value(&mut d.file, &here, value);
            self.changed();
        }
    }

    /// The used files edited here as they are on disk, before Save writes
    /// them (for [`Self::saved`]).
    pub fn on_disk(&self) -> (Edited, Edited) {
        let disk = self
            .edited
            .keys()
            .filter_map(|p| Some((p.clone(), std::fs::read_to_string(p).ok()?)))
            .collect();
        (self.edited.clone(), disk)
    }

    /// Save wrote the used files `written`, which were `disk` before:
    /// earlier versions of the model, and the one running if it is not
    /// what was saved, keep reading them as they were.
    pub fn saved(&mut self, (written, disk): (Edited, Edited)) {
        let keep = |e: &mut Edited| {
            for (p, text) in &written {
                match (e.get(p), disk.get(p)) {
                    (Some(t), _) if t == text => {
                        e.remove(p);
                    }
                    (None, Some(old)) if old != text => {
                        e.insert(p.clone(), old.clone());
                    }
                    _ => {}
                }
            }
        };
        for s in self.undo.iter_mut().chain(&mut self.redo) {
            keep(&mut s.edited);
        }
        keep(&mut self.run_edited);
    }

    /// Forget the edit history (a different model was opened).
    pub fn forget_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.hold = false;
        self.inside.clear();
        self.inside_cache = None;
        self.asking = None;
    }

    /// A different model is opened: drop the used files edited for this
    /// one and the answers given (the app asked about unsaved changes).
    pub fn forget_files(&mut self) {
        self.edited.clear();
        self.choices.clear();
        self.last_ports.clear();
        simsandbox_file::compose::set_edited(Edited::new());
    }

    /// Draw the tab. `views` are the open tiles as saved; `current` gives
    /// the running model as a file with its current parameter values and
    /// views, read only when an edit needs it.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        model: &Model,
        registry: &Registry,
        views: (&[ViewEntry], &ViewRegistry),
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        let mut edits = Vec::new();
        if let Some(d) = self.document.as_ref().filter(|_| self.waits()) {
            let (mut revert, mut picked) = (false, None);
            let held = self.held_changes();
            egui::Frame::new()
                .fill(ui.visuals().warn_fg_color.gamma_multiply(0.15))
                .inner_margin(6.0)
                .show(ui, |ui| {
                    match d.problems.is_empty() {
                        true => {
                            ui.label(format!(
                                "{} held · the run has the version before",
                                changes_text(held)
                            ));
                        }
                        false => picked = problem_list(ui, d, !self.checking()),
                    }
                    revert = !d.opened
                        && ui
                            .button("Back to the running version")
                            .on_hover_text("Drop the edits since then; Undo brings them back")
                            .clicked();
                });
            match picked {
                Some(Picked::Place(p)) => out.push(Outcome::Problem(p)),
                Some(Picked::Offer(inside, offer)) => out.push(Outcome::Offer(inside, offer)),
                None => {}
            }
            if revert {
                if let Err(e) = self.back_to_run(current) {
                    out.push(Outcome::Error(e));
                }
            }
        }
        if !self.inside.is_empty() {
            out.extend(self.show_inside(ui, model, registry, views.1, current));
            return out;
        }
        let source = match &self.document {
            Some(d) => &d.file,
            None => &model.file,
        };
        if self.cache.as_ref().is_some_and(|d| d.scope != self.scope) {
            self.cache = None;
        }
        // Filters and views change outside the canvas too.
        let key = match !self.show_data {
            true => String::new(),
            false => serde_json::to_string(&(
                views.0,
                &model.filters,
                &model.probes,
                &model.recorder,
                &self.view_problems,
            ))
            .unwrap_or_default(),
        };
        if key != self.data_key {
            self.data_key = key;
            self.cache = None;
        }
        let scope = self.scope.clone();
        let hide_data = !self.show_data;
        let waits = self.document.is_some();
        let expanded = self.expanded.clone();
        let folder = self.folder.clone();
        let problems = self.view_problems.clone();
        let document = self.document.as_ref();
        let last_ports = &mut self.last_ports;
        let built = self.cache.get_or_insert_with(|| {
            let mut d = Diagram::of(source, &scope, registry);
            let run = || waits.then(|| Diagram::of(&model.file, &scope, registry));
            keep_ports(last_ports, &[], &mut d, &run);
            d.keep_broken();
            let mut f = source.clone();
            if !waits {
                // The running model's filters and the open tiles.
                f.controls.filters = model.filters.clone();
                f.controls.views = views.0.to_vec();
                f.controls.probes = model.probes.clone();
                f.controls.recorder = model.recorder.clone();
            }
            // Hidden, the data layer keeps the probes feeding blocks: they
            // are part of the model (ADR 0063).
            if hide_data {
                f = simsandbox_session::observers::model_part(&f);
            }
            d.observe(&f, views.1);
            if !waits && !hide_data {
                d.mark_views(&problems);
            }
            // Uses expanded in place (ADR 0066 step 4d).
            if !expanded.is_empty() {
                let mut top = source.clone();
                if top.folder.is_none() {
                    top.folder.clone_from(&folder);
                }
                d.expand(&top, registry, &expanded);
            }
            if let Some(doc) = document {
                d.mark_problems(&[], &doc.problems);
            }
            // Wires held over each step (ADR 0002), of the running model.
            if let Some(l) = model.labels.as_ref().filter(|_| !waits) {
                d.mark_held(source, folder.as_deref(), &l.held);
            }
            d
        });
        // The running values on the nodes (ADR 0053).
        if !waits {
            built.live_values(&model.params);
            built.live_activations(&self.activations);
        }
        // What the toolbar needs, so it can borrow the tab.
        let (subsystems, bounds) = (built.subsystems.clone(), built.bounds());
        let plugin_offers = built.plugin_offers.clone();
        let mut step = None;
        let mut arrange = false;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(!self.undo.is_empty(), egui::Button::new("Undo"))
                .on_hover_text("Undo the last edit of the model (Ctrl+Z, from any pane)")
                .clicked()
            {
                step = Some(true);
            }
            if ui
                .add_enabled(!self.redo.is_empty(), egui::Button::new("Redo"))
                .on_hover_text("Redo (Ctrl+Shift+Z)")
                .clicked()
            {
                step = Some(false);
            }
            ui.menu_button("Add block", |ui| {
                if let Some(type_name) = type_menu(ui, registry, &subsystems, &plugin_offers) {
                    // To the right of what is there.
                    let at = bounds.map_or([0.0, 0.0], |b| [b[2] + 60.0, b[1]]);
                    edits.push(Edit::Add { type_name, at });
                    ui.close();
                }
            });
            if ui.button("Fit").on_hover_text("Show every block").clicked() {
                self.canvas.refit();
            }
            arrange = ui
                .button("Arrange")
                .on_hover_text(
                    "Place the blocks by role: interaction on the left, the plant in the middle \
                     by its signal flow, controllers below it so their loop shows, what only \
                     reads it on the right, the data layer last. One edit: Undo puts them back.",
                )
                .clicked();
            if ui
                .checkbox(&mut self.show_data, "Data")
                .on_hover_text(
                    "Show filters, views and probes: they read recorded data and never feed the \
                     model (dashed)",
                )
                .changed()
            {
                // Redrawn from the next frame on.
                self.data_key = "\u{0}".into();
            }
            // How much of each node is drawn (the Structure lens, ADR 0108).
            let now = (self.canvas.detail, self.canvas.all_ports);
            let choices = [
                (
                    (None, false),
                    "By zoom",
                    "Components when zoomed out, wired ports nearer (all of a selected block's), every port when zoomed in to edit",
                ),
                (
                    (Some(Detail::Components), false),
                    "Components",
                    "Each block as its role, name and type; the wires between two blocks as one bundle, named by their group",
                ),
                (
                    (Some(Detail::Ports), false),
                    "Wired ports",
                    "Each block's wired ports; all of a selected block's, and every port while a wire is drawn",
                ),
                ((Some(Detail::Ports), true), "All ports", "Every port, wire and value"),
            ];
            let shown = choices
                .iter()
                .find(|(c, _, _)| *c == now)
                .map_or("By zoom", |(_, name, _)| name);
            egui::ComboBox::from_id_salt("diagram detail")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    for (c, name, tip) in choices {
                        if ui.selectable_label(now == c, name).on_hover_text(tip).clicked() {
                            (self.canvas.detail, self.canvas.all_ports) = c;
                        }
                    }
                })
                .response
                .on_hover_text("How much of each block the diagram draws");
            let hint = "Drag from an output to an input to connect · drag a wire off an \
                        input to remove it · Delete removes the selection · right-click for \
                        more · model edits restart the run, data edits do not";
            ui.add(egui::Label::new(egui::RichText::new(hint).weak()).truncate())
                .on_hover_text(hint);
        });
        // Ctrl+Z and Ctrl+Shift+Z are the app's, whatever pane is shown
        // (`SimApp::shortcuts`, ADR 0118).
        // "Arrange by role" (the Structure lens, ADR 0108 point 3): every
        // node moved at once, one edit.
        if arrange {
            let roles = simsandbox_session::diagram::roles(source, registry);
            let d = self.cache.as_mut().expect("built above");
            let moves = simsandbox_session::diagram::arrange(d, &roles);
            simsandbox_session::diagram::place_arranged(d, &roles);
            edits.extend(moves);
            self.canvas.refit();
        }
        let d = self.cache.as_mut().expect("built above");
        let (made, requests) = self.canvas.show(ui, d, registry);
        edits.extend(made);
        let d = self.cache.as_ref().expect("built above");
        // Moving a model to a file or back, after the requests (ADR 0068).
        let mut moves: Vec<(String, Option<std::path::PathBuf>)> = Vec::new();
        let mut expand_changed = false;
        for r in requests {
            let name = match r {
                Request::Open(name) => name,
                Request::Wire(from, to) => {
                    out.push(Outcome::Wire(from, to));
                    continue;
                }
                Request::ShowView(k) => {
                    out.push(Outcome::ShowView(k));
                    continue;
                }
                // While the document is not the one running, values go into
                // it, and into the run where that has them. Inside a
                // subsystem a value is every use's default, in the file.
                Request::SetValue { key, value } => {
                    let in_file = self.document.is_some() || self.scope != Scope::Model;
                    match (in_file, key.split_once('.')) {
                        (true, Some((block, param))) => edits.push(Edit::SetParam {
                            block: block.into(),
                            param: param.into(),
                            value,
                        }),
                        _ => out.push(Outcome::SetValue { key, value }),
                    }
                    continue;
                }
                Request::SetFormula { key, formula } => {
                    if let Some((block, param)) = key.split_once('.') {
                        edits.push(Edit::SetFormula {
                            block: block.into(),
                            param: param.into(),
                            formula,
                        });
                    }
                    continue;
                }
                Request::Opened(open) => {
                    out.push(Outcome::Opened(open));
                    continue;
                }
                Request::SetSetting { block, key, text } => {
                    edits.push(Edit::SetSetting { block, key, text });
                    continue;
                }
                Request::MoveToFile(name) => {
                    let def = model
                        .file
                        .blocks
                        .iter()
                        .find(|b| b.name == name)
                        .and_then(|b| b.definition_name().map(str::to_string))
                        .unwrap_or_default();
                    let mut dialog = rfd::FileDialog::new()
                        .set_title("Move the model to its own file")
                        .add_filter("SimSandbox model", &["json"])
                        .set_file_name(format!("{def}.ssbx.json"));
                    if let Some(dir) = &self.folder {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(path) = dialog.save_file() {
                        moves.push((name, Some(path)));
                    }
                    continue;
                }
                Request::Expand(path) => {
                    if !self.expanded.contains(&path) {
                        self.expanded.push(path);
                    }
                    expand_changed = true;
                    continue;
                }
                Request::Collapse(path) => {
                    // Its expanded uses inside go with it.
                    let inner = format!("{path}/");
                    self.expanded
                        .retain(|p| *p != path && !p.starts_with(&inner));
                    expand_changed = true;
                    continue;
                }
                Request::PutInFile(name) => {
                    moves.push((name, None));
                    continue;
                }
                Request::AddPlugin => {
                    let mut dialog = rfd::FileDialog::new().set_title("A plugin's folder");
                    if let Some(dir) = &self.folder {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(folder) = dialog.pick_folder() {
                        edits.push(Edit::AddPlugin {
                            folder: folder.to_string_lossy().into_owned(),
                        });
                    }
                    continue;
                }
                Request::AddModel(at) => {
                    let mut dialog = rfd::FileDialog::new()
                        .set_title("Use a model file")
                        .add_filter("SimSandbox model", &["json"]);
                    if let Some(dir) = &self.folder {
                        dialog = dialog.set_directory(dir);
                    }
                    if let Some(path) = dialog.pick_file() {
                        edits.push(Edit::AddUse {
                            file: path.to_string_lossy().into_owned(),
                            at,
                        });
                    }
                    continue;
                }
            };
            let node = d.node(&name).map(|k| d.nodes[k].clone());
            match node {
                // A used model opens to its file, as written (ADR 0066). A
                // study opens its design in Definitions (ADR 0118), which
                // enters the model it studies (ADR 0070).
                Some(n) if n.kind == NodeKind::Use && self.scope == Scope::Model => {
                    // Also a use inside an expanded one (`p/one`).
                    self.enter(name.split('/').map(str::to_string).collect());
                    return out;
                }
                // A filter, a probe or the recorder: its settings in
                // Definitions (ADR 0118 point 6).
                Some(n)
                    if matches!(
                        n.kind,
                        NodeKind::Filter | NodeKind::Probe | NodeKind::Recorder
                    ) && self.scope == Scope::Model =>
                {
                    out.push(Outcome::Open(name))
                }
                // A block, also inside an expanded use (`use/block`).
                Some(n) if n.kind == NodeKind::Block => out.push(Outcome::Open(name)),
                _ => {}
            }
        }
        if expand_changed {
            self.cache = None;
            out.push(Outcome::Expanded(self.expanded.clone()));
        }
        if let Some((name, to)) = moves.pop() {
            out.extend(self.move_use(&name, to, registry, current));
            return out;
        }
        if let Some(back) = step {
            out.extend(self.step(back, registry, current));
        } else {
            out.extend(self.handle(edits, registry, current));
        }
        out
    }

    /// The document, which edits change: the running model as it is now,
    /// or, while they differ, the model as edited with what changed on the
    /// running one since.
    fn base(&mut self, current: &dyn Fn() -> Result<String, String>) -> Result<ModelFile, String> {
        let (now, _) = ModelFile::from_json(&current()?).map_err(|e| e.to_string())?;
        let file = match &mut self.document {
            Some(d) => {
                d.file = d.followed(&now);
                d.run.clone_from(&now);
                d.file.clone()
            }
            None => now.clone(),
        };
        self.run = Some(now);
        Ok(file)
    }

    /// Keep `file` as it was before an edit, for undo.
    fn remember(&mut self, file: ModelFile) {
        self.undo.push(Snapshot {
            file,
            scope: self.scope.clone(),
            edited: self.edited.clone(),
            changes: Some(self.changes.clone()),
        });
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Open the model used or studied at `path` to see inside it.
    pub fn enter(&mut self, path: Vec<String>) {
        self.inside = path;
        self.inside_cache = None;
        self.canvas.selected = None;
        self.canvas.refit();
    }

    /// Undo (`back`) or redo one canvas edit.
    pub fn step(
        &mut self,
        back: bool,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        let popped = if back {
            self.undo.pop()
        } else {
            self.redo.pop()
        };
        let Some(snap) = popped else {
            return out;
        };
        let now = match self.base(current) {
            Ok(f) => f,
            Err(e) => {
                out.push(Outcome::Error(e));
                return out;
            }
        };
        let here = Snapshot {
            file: now.clone(),
            scope: self.scope.clone(),
            edited: self.edited.clone(),
            changes: Some(self.changes.clone()),
        };
        // Used files edited from inside uses go back too; the question is
        // asked again, since a copy may be gone.
        let files_changed = snap.edited != self.edited;
        if files_changed {
            self.edited = snap.edited.clone();
            simsandbox_file::compose::set_edited(self.edited.clone());
            self.choices.clear();
            self.inside_cache = None;
        }
        if back {
            self.redo.push(here);
        } else {
            self.undo.push(here);
        }
        let next = canvas_state(&now, &snap.file);
        // Nor does a copy made in this file outlive its undoing.
        self.choices.retain(|_, t| {
            t.file.is_some() || t.def.first().is_none_or(|d| next.models.contains_key(d))
        });
        self.scope = snap.scope;
        self.cache = None;
        // Inside a used model the names are its own.
        if self.inside.is_empty() {
            self.keep_selection(&next);
        }
        let word = if back { "Undone" } else { "Redone" };
        let kind = if self.document.is_some() || files_changed {
            Change::Model
        } else {
            change(&now, &next)
        };
        match kind {
            Change::Layout => out.push(Outcome::Layout(Box::new(next))),
            Change::Data => {
                out.push(Outcome::Layout(Box::new(next.clone())));
                out.push(Outcome::Data {
                    filters: next.controls.filters,
                    views: next.controls.views,
                    probes: next.controls.probes,
                    recorder: next.controls.recorder,
                    notes: vec![word.into()],
                });
            }
            Change::Model => {
                // The changes that version had, or, the run having taken
                // others since, this one more.
                let counted = match snap.changes {
                    Some(c) => {
                        self.changes = c;
                        Vec::new()
                    }
                    None => vec![format!("{word} {}", self.changes.len())],
                };
                self.settle(next, vec![word.into()], counted, registry, &mut out);
            }
        }
        out
    }

    /// Turn the canvas's edits into outcomes: moves are saved as they are;
    /// filter and view edits apply to the running model; other edits apply
    /// if the result loads, else they stay in the document. Each batch can
    /// be undone.
    pub fn handle(
        &mut self,
        edits: Vec<Edit>,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        if edits.is_empty() {
            return out;
        }
        // Edits inside an expanded use go to the model it uses, as when it
        // is opened; places pushed aside on screen are taken off
        // (ADR 0066 step 4d).
        let edits = match self
            .cache
            .as_ref()
            .filter(|d| !d.outlines.is_empty() || !d.shifted.is_empty())
        {
            None => edits,
            Some(d) => {
                let mut top = Vec::new();
                let mut inner: Option<(Vec<String>, Vec<Edit>)> = None;
                for e in edits {
                    match simsandbox_session::expand::route(d, &e) {
                        Ok((None, e)) => top.push(e),
                        Ok((Some(path), e)) => match &mut inner {
                            Some((p, v)) if *p == path => v.push(e),
                            Some(_) => {
                                out.push(Outcome::Error(
                                    "one edit at a time in different expanded models".into(),
                                ));
                                return out;
                            }
                            None => inner = Some((path, vec![e])),
                        },
                        Err(m) => {
                            out.push(Outcome::Error(m));
                            return out;
                        }
                    }
                }
                if let Some((path, v)) = inner {
                    if !top.is_empty() {
                        out.push(Outcome::Error(
                            "edit an expanded model and the model around it one at a time".into(),
                        ));
                        return out;
                    }
                    let here = std::mem::replace(&mut self.inside, path);
                    out.extend(self.begin_edit(v, registry, current));
                    self.inside = here;
                    self.cache = None;
                    return out;
                }
                top
            }
        };
        out.extend(self.edit_top(edits, registry, current));
        out
    }

    /// Take an offer for a problem of the model used at `inside` (ADR 0125
    /// point 7): one edit, asked about as any edit there is.
    pub fn take_offer(
        &mut self,
        inside: &[String],
        offer: Offer,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let out = match inside {
            [] => self.edit_top(offer.edits, registry, current),
            _ => {
                let here = std::mem::replace(&mut self.inside, inside.to_vec());
                let out = self.begin_edit(offer.edits, registry, current);
                self.inside = here;
                self.cache = None;
                out
            }
        };
        if let Some(block) = offer.select {
            if self.inside == inside && self.asking.is_none() {
                self.canvas.selected = Some(Selection::Block(block));
            }
        }
        out
    }

    /// [`DiagramTab::handle`] for edits of the model itself.
    fn edit_top(
        &mut self,
        edits: Vec<Edit>,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        // A person's change to a block's content is a review of what an
        // agent made there (ADR 0107).
        let mut edits = edits;
        let reviews: Vec<Edit> = edits
            .iter()
            .filter_map(|e| e.edited_block())
            .map(|b| Edit::Review {
                block: b.to_string(),
            })
            .collect();
        edits.extend(reviews);
        let base = match self.base(current) {
            Ok(f) => f,
            Err(e) => {
                out.push(Outcome::Error(e));
                return out;
            }
        };
        self.remember(base.clone());
        let scope = self.scope.clone();
        let (moves, rest): (Vec<Edit>, Vec<Edit>) = edits
            .into_iter()
            .partition(|e| matches!(e, Edit::Move { .. } | Edit::ShowPorts { .. }));
        if self.document.is_some() || rest.iter().any(Edit::changes_model) {
            self.rebuild(
                base,
                moves.into_iter().chain(rest).collect(),
                registry,
                &mut out,
            );
            return out;
        }
        let mut placed = (Vec::new(), Vec::new(), Vec::new());
        let mut recorder_at = None;
        let mut model_moves = Vec::new();
        for e in moves {
            // What a node shows: the file, no restart (ADR 0115).
            if let Edit::ShowPorts { block, ports } = e {
                out.push(Outcome::Shown(scope.clone(), block, ports));
                continue;
            }
            let Edit::Move { block, at } = e else {
                continue;
            };
            if let Some(f) = block.strip_prefix("filter:") {
                placed.0.push((f.to_string(), at));
            } else if let Some(p) = block.strip_prefix("probe:") {
                placed.2.push((p.to_string(), at));
            } else if block == simsandbox_session::observers::RECORDER {
                recorder_at = Some(at);
            } else if let Some(k) = block.strip_prefix("view:").and_then(|k| k.parse().ok()) {
                placed.1.push((k, at));
            } else {
                model_moves.push((block, at));
            }
        }
        if !model_moves.is_empty() {
            out.push(Outcome::Moved(scope.clone(), model_moves));
        }
        if !placed.0.is_empty()
            || !placed.1.is_empty()
            || !placed.2.is_empty()
            || recorder_at.is_some()
        {
            out.push(Outcome::Placed {
                filters: placed.0,
                views: placed.1,
                probes: placed.2,
                recorder: recorder_at,
            });
        }
        if !rest.is_empty() {
            // A data edit that reaches the model (a probe feeding a block,
            // ADR 0063) rebuilds it like any model edit.
            let mut trial = base.clone();
            for e in &rest {
                let _ = apply_in(&mut trial, &scope, registry, e);
            }
            if change(&base, &trial) == Change::Model {
                self.rebuild(base, rest, registry, &mut out);
                return out;
            }
            let mut file = base;
            let mut notes = Vec::new();
            for e in &rest {
                match apply_in(&mut file, &scope, registry, e) {
                    Ok(note) => notes.push(note),
                    Err(err) => out.push(Outcome::Error(err)),
                }
            }
            self.cache = None;
            out.push(Outcome::Data {
                filters: file.controls.filters,
                views: file.controls.views,
                probes: file.controls.probes,
                recorder: file.controls.recorder,
                notes,
            });
        }
        out
    }

    /// Apply edits that change the model to `file`, the document.
    fn rebuild(
        &mut self,
        mut file: ModelFile,
        changes: Vec<Edit>,
        registry: &Registry,
        out: &mut Vec<Outcome>,
    ) {
        let scope = self.scope.clone();
        let before = file.clone();
        // Fix where every node of this level is, so the layout does not
        // jump.
        for n in Diagram::of(&file, &scope, registry).nodes {
            if !n.placed {
                let m = Edit::Move {
                    block: n.name.clone(),
                    at: n.at,
                };
                let _ = apply_in(&mut file, &scope, registry, &m);
            }
        }
        let mut notes = Vec::new();
        let mut counted = Vec::new();
        for e in &changes {
            match apply_in(&mut file, &scope, registry, e) {
                Ok(note) => {
                    match e {
                        Edit::Move { .. } | Edit::ShowPorts { .. } | Edit::Review { .. } => {}
                        Edit::SetParam { block, param, .. } => {
                            counted.push(value_change(&format!("{block}.{param}")));
                        }
                        _ => counted.push(note.clone()),
                    }
                    notes.push(note);
                }
                Err(err) => out.push(Outcome::Error(err)),
            }
        }
        // Nothing applied: no restart, no undo step.
        if notes.is_empty() {
            self.undo.pop();
            return;
        }
        // Values are no undo step, as those of the running model are not.
        let moved = changes.iter().any(|e| matches!(e, Edit::Move { .. }));
        if !moved && change(&file, &canvas_state(&file, &before)) == Change::Layout {
            self.undo.pop();
        }
        // They go into the run too, where it has the same parameter, unless
        // they are held.
        let into_run = self.document.as_ref().filter(|_| !self.holds());
        if let (Some(d), Scope::Model) = (into_run, &scope) {
            for e in &changes {
                if let Edit::SetParam {
                    block,
                    param,
                    value,
                } = e
                {
                    let key = format!("{block}.{param}");
                    if value_in(&d.run, &key).is_some() && same_measure(&d.run, &key, &file, &key) {
                        out.push(Outcome::SetValue { key, value: *value });
                    }
                }
            }
        }
        self.keep_selection(&file);
        self.settle(file, notes, counted, registry, out);
    }

    /// The selection stays while every block in it is still there (a value,
    /// a setting, a study's sample or an offered output changed).
    fn keep_selection(&mut self, file: &ModelFile) {
        let kept = self.canvas.selected.as_ref().is_none_or(|sel| {
            sel.blocks()
                .iter()
                .all(|n| file.blocks.iter().any(|b| &b.name == n))
        });
        if !kept
            && matches!(
                self.canvas.selected,
                Some(Selection::Block(_) | Selection::Many(_))
            )
        {
            self.canvas.selected = None;
        }
    }

    /// Make `file` the document, `counted` more changes the run does not
    /// have. If it works the run takes it, unless changes are held; if it
    /// is what runs already (an edit undone), the run goes on; else it is
    /// kept apart, with why.
    fn settle(
        &mut self,
        mut file: ModelFile,
        notes: Vec<String>,
        counted: Vec<String>,
        registry: &Registry,
        out: &mut Vec<Outcome>,
    ) {
        let run = self.run.take().unwrap_or_default();
        file.folder.clone_from(&run.folder);
        self.changed();
        if self.document.is_some() && self.edited == self.run_edited && same_model(&run, &file) {
            self.drop_document();
            out.push(Outcome::Layout(Box::new(file.clone())));
            out.push(Outcome::Data {
                filters: file.controls.filters,
                views: file.controls.views,
                probes: file.controls.probes,
                recorder: file.controls.recorder,
                notes,
            });
            return;
        }
        // Said together with those of an edit still being checked.
        if !self.checking() {
            self.notes.clear();
        }
        self.notes.extend(notes);
        for c in counted {
            self.count(c);
        }
        let before = self.document.take();
        let mut renames = before
            .as_ref()
            .map_or_else(Renames::default, |d| d.renames.clone());
        renames.follow(before.as_ref().map_or(&run, |d| &d.file), &file);
        file.folder.clone_from(&self.folder);
        // What was wrong is shown until it is known what is now.
        let mut missing = Unavailable::new();
        let (opened, problems, offers, problem) =
            before.map_or((false, Vec::new(), Vec::new(), None), |d| {
                missing = d.missing;
                (d.opened, d.problems, d.offers, d.problem)
            });
        self.document = Some(Document {
            file,
            problems,
            offers,
            problem,
            missing,
            renames,
            run,
            opened,
        });
        self.check_newest(registry);
        self.await_check(registry, out);
    }

    /// Check the document as it is now: at once, or after the check under
    /// way, whose version is an earlier one.
    fn check_newest(&mut self, registry: &Registry) {
        self.revision += 1;
        if self.check.is_none() {
            self.start_check(registry);
        }
    }

    fn start_check(&mut self, registry: &Registry) {
        let Some(d) = &self.document else {
            return;
        };
        self.check = Some(Check::start(
            (d.file.clone(), d.run.clone()),
            self.revision,
            registry,
            (self.folder.clone(), self.edited.clone()),
            (!d.opened).then(|| (d.renames.clone(), self.run_edited.clone())),
        ));
    }

    /// Wait a little for the check of the edit just made.
    fn await_check(&mut self, registry: &Registry, out: &mut Vec<Outcome>) {
        #[cfg(not(test))]
        let wait = Some(CHECK_WAIT);
        #[cfg(test)]
        let wait = None;
        #[cfg(test)]
        if self.impatient {
            return;
        }
        if self
            .check
            .as_ref()
            .is_some_and(|c| c.revision == self.revision)
        {
            self.finish_check(wait, registry, None, out);
        }
    }

    /// Carry out what a check found, if it is done: once a frame.
    pub fn poll(
        &mut self,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let mut out = Vec::new();
        self.finish_check(Some(Duration::ZERO), registry, Some(current), &mut out);
        out
    }

    /// Carry out what the check under way finds within `wait` (`None`:
    /// whenever that is). `current` gives the running model, if it may have
    /// changed since the check began.
    fn finish_check(
        &mut self,
        wait: Option<Duration>,
        registry: &Registry,
        current: Option<&dyn Fn() -> Result<String, String>>,
        out: &mut Vec<Outcome>,
    ) {
        let Some(verdict) = self.check.as_ref().and_then(|c| c.verdict(wait)) else {
            return;
        };
        let check = self.check.take().expect("just asked");
        if check.revision != self.revision {
            // A newer version waits for its turn.
            self.start_check(registry);
            return;
        }
        if let Err(e) = self.checked(verdict, check, registry, current, out) {
            out.push(Outcome::Error(e));
        }
    }

    fn checked(
        &mut self,
        verdict: Verdict,
        check: Check,
        registry: &Registry,
        current: Option<&dyn Fn() -> Result<String, String>>,
        out: &mut Vec<Outcome>,
    ) -> Result<(), String> {
        let holds = self.holds() && !self.release;
        let Some(d) = &mut self.document else {
            return Ok(());
        };
        self.version += 1;
        self.cache = None;
        self.inside_cache = None;
        d.missing.clear();
        let mut session = match verdict {
            // A run goes on rather than wait for a program.
            Ok(s) if !(s.unavailable().is_empty() || self.run_waits || d.opened) => {
                d.missing.clone_from(s.unavailable());
                d.problems = d
                    .missing
                    .iter()
                    .map(|((_, why), n)| needs_program(why, n))
                    .collect();
                d.offers = vec![Vec::new(); d.problems.len()];
                d.problem = d.problems.first().map(Problem::to_string);
                self.release = false;
                return Ok(());
            }
            Ok(session) => session,
            Err(found) => {
                (d.problems, d.offers) = found.into_iter().unzip();
                d.problem = d.problems.first().map(Problem::to_string);
                self.release = false;
                return Ok(());
            }
        };
        d.problems.clear();
        d.offers.clear();
        d.problem = None;
        if holds {
            return Ok(());
        }
        let opened = d.opened;
        if let Some(current) = current {
            // The run went on meanwhile: what was set on it since is set
            // on this version as it takes over; anything else changed there
            // is part of the model to check.
            let now = self.base(current)?;
            if !followed_since(&check.file, &now) {
                self.check_newest(registry);
                return Ok(());
            }
            copy_layout(&now, &mut session.file);
            let (c, n) = (&mut session.file.controls, now.controls);
            c.open = n.open;
            c.expand = n.expand;
            c.params = n.params;
            c.layout = n.layout;
            c.speed = n.speed;
        }
        self.starts = opened;
        if std::mem::take(&mut self.release) {
            self.notes = vec![format!("Applied {}", changes_text(self.held_changes()))];
        }
        out.push(Outcome::Apply {
            session,
            seen: Box::new(check.run),
            renames: self
                .document
                .as_ref()
                .map_or_else(Renames::default, |d| d.renames.clone()),
            notes: std::mem::take(&mut self.notes),
        });
        Ok(())
    }

    /// Open `file`, a model that does not run (ADR 0125 point 6), as the
    /// document, the empty model just opened standing in for the run.
    pub fn open_unworking(
        &mut self,
        file: ModelFile,
        registry: &Registry,
        current: &dyn Fn() -> Result<String, String>,
    ) -> Vec<Outcome> {
        let run = match self.base(current) {
            Ok(run) => run,
            Err(e) => return vec![Outcome::Error(e)],
        };
        self.document = Some(Document {
            file: file.clone(),
            problems: Vec::new(),
            offers: Vec::new(),
            problem: None,
            missing: Unavailable::new(),
            renames: Renames::default(),
            run,
            opened: true,
        });
        let mut out = Vec::new();
        self.settle(file, Vec::new(), Vec::new(), registry, &mut out);
        // What is wrong is said as it opens.
        while self.checking() {
            self.finish_check(None, registry, None, &mut out);
        }
        out
    }

    /// Show where a problem is: the model it is in, with its block or wire
    /// selected.
    pub fn go_to(&mut self, p: &Problem) {
        if self.inside != p.inside {
            self.enter(p.inside.clone());
        }
        self.canvas.selected = match &p.at {
            At::Model => None,
            At::Block { name, .. } => Some(Selection::Block(name.clone())),
            At::Wire { to, .. } => Some(Selection::Wire(to.clone())),
        };
    }
}

/// A program a block needs and that cannot run here, as a problem of the
/// model.
fn needs_program(why: &str, n: &Needed) -> Problem {
    Problem {
        message: why.into(),
        at: match n.blocks.first() {
            Some(b) => At::Block {
                name: b.clone(),
                item: None,
            },
            None => At::Model,
        },
        ..Default::default()
    }
}

/// How a value set is counted among the changes held: once, however often.
fn value_change(key: &str) -> String {
    format!("value {key}")
}

/// `checked` with what the running model brought into the document since
/// that no check is needed for (values of its own, places, what is open),
/// if that is all that differs.
fn followed_since(checked: &ModelFile, now: &ModelFile) -> bool {
    let mut f = checked.clone();
    for (key, _, value) in values_changed(checked, now) {
        write_value(&mut f, &key, value);
    }
    let (c, n) = (&mut f.controls, &now.controls);
    c.open.clone_from(&n.open);
    c.expand.clone_from(&n.expand);
    c.params.clone_from(&n.params);
    c.layout.clone_from(&n.layout);
    c.speed = n.speed;
    change(&f, now) == Change::Layout
}

/// Whether two files are the same model, apart from places and the data
/// layer, and from what only says how it is shown (open nodes, pins, the
/// arrangement).
fn same_model(run: &ModelFile, file: &ModelFile) -> bool {
    let mut f = file.clone();
    let (c, r) = (&mut f.controls, &run.controls);
    c.open.clone_from(&r.open);
    c.expand.clone_from(&r.expand);
    c.params.clone_from(&r.params);
    c.layout.clone_from(&r.layout);
    c.speed = r.speed;
    change(run, &f) != Change::Model
}

/// "3 changes".
pub fn changes_text(n: usize) -> String {
    match n {
        1 => "1 change".into(),
        n => format!("{n} changes"),
    }
}

/// What was clicked in the list of problems.
pub enum Picked {
    /// The place of one.
    Place(Problem),
    /// An offer for one, and the uses leading to the model it is in.
    Offer(Vec<String>, Offer),
}

/// What is wrong with the document, each a link to its place with what is
/// offered for it, unless a newer version is being checked (not `ready`).
pub fn problem_list(ui: &mut egui::Ui, d: &Document, ready: bool) -> Option<Picked> {
    const SHOWN: usize = 4;
    let mut clicked = None;
    let mut line = |ui: &mut egui::Ui, k: usize| {
        let p = &d.problems[k];
        ui.horizontal_wrapped(|ui| {
            let place = p.place();
            if place.is_empty() {
                ui.label(p.to_string());
            } else {
                if ui.link(place).on_hover_text("Go to it").clicked() {
                    clicked = Some(Picked::Place(p.clone()));
                }
                ui.label(&p.message);
            }
            for o in d.offers.get(k).into_iter().flatten() {
                let button = ui.add_enabled(ready, egui::Button::new(&o.label));
                if button.on_hover_text(&o.hint).clicked() {
                    clicked = Some(Picked::Offer(p.inside.clone(), o.clone()));
                }
            }
        });
    };
    let count = match d.problems.len() {
        1 => "1 problem".to_string(),
        n => format!("{n} problems"),
    };
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(ui.visuals().warn_fg_color, count);
        ui.weak(match d.opened {
            true => "· nothing runs until the model works",
            false => "· the run uses the version before these edits",
        });
    });
    let n = d.problems.len();
    for k in 0..n.min(SHOWN) {
        line(ui, k);
    }
    if n > SHOWN {
        egui::CollapsingHeader::new(format!("{} more", n - SHOWN))
            .id_salt("more problems")
            .show(ui, |ui| (SHOWN..n).for_each(|k| line(ui, k)));
    }
    clicked
}

/// Give the blocks of `d`, inside `path`, that cannot be built the ports
/// they last had, here or in the model running, and note those of the
/// others.
fn keep_ports(
    last: &mut BTreeMap<(Vec<String>, String), [Vec<Port>; 2]>,
    path: &[String],
    d: &mut Diagram,
    run: &dyn Fn() -> Option<Diagram>,
) {
    let key = |name: &str| (path.to_vec(), name.to_string());
    for n in d.nodes.iter().filter(|n| n.error.is_none()) {
        last.insert(key(&n.name), [n.inputs.clone(), n.outputs.clone()]);
    }
    if d.nodes.iter().all(|n| n.error.is_none()) {
        return;
    }
    let running = run();
    d.keep_ports(&|name| {
        last.get(&key(name)).cloned().or_else(|| {
            let r = running.as_ref()?;
            let n = &r.nodes[r.node(name)?];
            Some([n.inputs.clone(), n.outputs.clone()])
        })
    });
}

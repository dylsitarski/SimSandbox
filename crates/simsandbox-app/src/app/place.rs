//! Blocks by their path (ADR 0118): a block of the model itself by its
//! name, one inside a used or studied model by the uses leading to it
//! (`car1/car`), as the run names it. Where such a block is written, what
//! is selected as a path, and edits of it: they go to the used model, by
//! the edit question (ADR 0066 step 4c, ADR 0068).

use super::*;
use simsandbox_file::{BlockEntry, ModelFile};
use simsandbox_session::edit_use::How;

/// `a/b/car` as the uses leading to it and its name there.
pub(super) fn split(block: &str) -> (Vec<String>, &str) {
    match block.rsplit_once('/') {
        Some((path, name)) => (path.split('/').map(str::to_string).collect(), name),
        None => (Vec::new(), block),
    }
}

/// `edit` of a block named by its path, as the model at `path` names it.
fn in_its_model(mut edit: Edit, path: &[String]) -> Edit {
    let prefix = format!("{}/", path.join("/"));
    match &mut edit {
        Edit::SetParam { block: name, .. }
        | Edit::SetFormula { block: name, .. }
        | Edit::SetEquations { block: name, .. }
        | Edit::SetMechanism { block: name, .. }
        | Edit::MassFromShape { block: name, .. }
        | Edit::SketchDrag { block: name, .. }
        | Edit::SketchDraw { block: name, .. }
        | Edit::RemoveBody { block: name, .. }
        | Edit::RepeatBody { block: name, .. }
        | Edit::SetSetting { block: name, .. }
        | Edit::SetSample { block: name, .. }
        | Edit::SetActivate { block: name, .. }
        | Edit::ShowPorts { block: name, .. }
        | Edit::Review { block: name }
        | Edit::MakeInput { key: name }
        | Edit::MakeParameter { key: name } => {
            if let Some(n) = name.strip_prefix(&prefix) {
                *name = n.to_string();
            }
        }
        _ => {}
    }
    edit
}

impl SimApp {
    /// The one block selected on the diagram, by its path, whatever level
    /// the diagram shows; not a node of the data layer inside a use.
    pub(super) fn defined_block(&self) -> Option<String> {
        let Some(crate::canvas::Selection::Block(b)) = &self.diagram.canvas.selected else {
            return None;
        };
        if self.diagram.inside.is_empty() {
            return Some(b.clone());
        }
        (!b.contains(':')).then(|| format!("{}/{b}", self.diagram.inside.join("/")))
    }

    /// The model as edited (ADR 0125), which is the one running unless it
    /// does not work.
    pub(super) fn edited_file(&self) -> Option<Arc<ModelFile>> {
        match self.diagram.document() {
            Some(d) => Some(Arc::new(d.file.clone())),
            None => Some(self.session.as_ref()?.model().file.clone().into()),
        }
    }

    /// Forget what was worked out from an earlier version of the document.
    pub(super) fn follow_document(&mut self) {
        if self.document_seen != self.diagram.version {
            self.document_seen = self.diagram.version;
            self.level = None;
            self.definition = None;
        }
    }

    /// `block`'s definition as edited, when that is not the running one:
    /// the document's entry, with the run's values where it has them.
    pub(super) fn edited_definition(&mut self, block: &str) -> Option<serde_json::Value> {
        self.follow_document();
        let top = self.diagram.document()?.file.clone();
        let entry = self.entry_of(block)?;
        let (path, _) = split(block);
        let mut folder = self.diagram.folder.clone();
        let mut written = None;
        if !path.is_empty() {
            let (file, target) =
                simsandbox_session::edit_use::level_at(&top, folder.as_deref(), &path).ok()?;
            folder = file.folder;
            written = Some(simsandbox_session::definition::written_in(
                &top,
                &path.join("/"),
                &target,
            ));
        }
        let name = block.to_string();
        let mut d = self
            .session
            .as_ref()?
            .call(move |s, _| {
                simsandbox_session::definition::edited(s, &name, &entry, folder.as_deref())
            })
            .ok()?;
        if let Some(w) = written {
            d["written"] = w;
        }
        Some(d)
    }

    /// The model used or studied at `path`, as written, with the folder
    /// its files are found from; read again when the model changes.
    pub(super) fn level(&mut self, path: &[String]) -> Option<Arc<ModelFile>> {
        self.follow_document();
        if let Some((_, file)) = self.level.as_ref().filter(|(p, _)| p == path) {
            return Some(file.clone());
        }
        let top = self.edited_file()?;
        let (file, _) =
            simsandbox_session::edit_use::level_at(&top, self.diagram.folder.as_deref(), path)
                .ok()?;
        let file = Arc::new(file);
        self.level = Some((path.to_vec(), file.clone()));
        Some(file)
    }

    /// The entry of `block`, named by its path.
    pub(super) fn entry_of(&mut self, block: &str) -> Option<BlockEntry> {
        let (path, name) = split(block);
        if path.is_empty() {
            let file = self.edited_file()?;
            return file.blocks.iter().find(|b| b.name == name).cloned();
        }
        let mut b = self
            .level(&path)?
            .blocks
            .iter()
            .find(|b| b.name == name)?
            .clone();
        b.name = block.to_string();
        Some(b)
    }

    /// The diagram of the model holding `block`, which names it by the
    /// last part of its path.
    pub(super) fn diagram_of(&mut self, block: &str) -> Option<Diagram> {
        let (path, _) = split(block);
        if path.is_empty() {
            return Some(Diagram::new(&*self.edited_file()?, &self.registry));
        }
        let file = self.level(&path)?;
        Some(simsandbox_core::reading::in_folder(
            file.folder.as_deref(),
            || Diagram::new(&file, &self.registry),
        ))
    }

    /// Select `block`, named by its path, showing its level on the diagram.
    pub fn select_block(&mut self, block: &str) {
        let (path, name) = split(block);
        let on_top = path.is_empty()
            || (self.diagram.inside.is_empty() && self.diagram.expanded.contains(&path.join("/")));
        let (level, node) = if on_top {
            (Vec::new(), block)
        } else {
            (path.clone(), name)
        };
        if self.diagram.inside != level {
            self.diagram.enter(level);
        }
        self.select(node);
        let scope = (!path.is_empty()).then(|| path.join("/"));
        self.picked = vec![(scope, name.to_string())];
        self.inspected_view = None;
    }

    /// Edit `block`, named by its path, where it is written: the model
    /// itself, or the model a use reads.
    pub(super) fn edit_block(&mut self, block: &str, edit: Edit) {
        let (path, _) = split(block);
        if path.is_empty() {
            self.edit_at(Scope::Model, edit);
        } else {
            let edit = in_its_model(edit, &path);
            self.edit_in(&path, vec![edit]);
        }
    }

    /// Apply edits to the model used or studied at `path`: the edit
    /// question first, where the answer is not known.
    pub(super) fn edit_in(&mut self, path: &[String], edits: Vec<Edit>) {
        self.through_diagram(|d, registry, current| {
            let here = std::mem::replace(&mut d.inside, path.to_vec());
            let out = d.begin_edit(edits, registry, current);
            d.inside = here;
            out
        });
    }

    /// The edit question, over whatever is shown, while edits inside a
    /// used model wait for its answer.
    pub(super) fn edit_question(&mut self, ctx: &egui::Context) {
        if let Some(answer) = self.diagram.question(ctx) {
            self.edit_answered(answer);
        }
    }

    /// Carry out the edit question's answer, or drop the edits waiting for
    /// it (`None`). Equations then stay in their text.
    pub(super) fn edit_answered(&mut self, answer: Option<How>) {
        let waiting = self.editor.as_ref().is_some_and(|e| e.waiting);
        let Some(how) = answer else {
            self.diagram.drop_asked();
            if let Some(e) = self.editor.as_mut() {
                e.waiting = false;
            }
            return;
        };
        self.through_diagram(|d, registry, current| d.answer_asked(how, registry, current));
        if waiting {
            self.equations_settled();
        }
    }

    /// Where edits of the model used at `path` go, in a line.
    pub(super) fn where_edits_go(&self, path: &[String], written: &serde_json::Value) -> String {
        if let Some(s) = self.diagram.edits_go(path) {
            return s;
        }
        let model = written["model"].as_str().unwrap_or("");
        match written["uses"].as_u64() {
            Some(1) => format!("editing the model {model}, used only here"),
            Some(n) => {
                format!("the model {model}, used {n} times: the first edit asks where it goes")
            }
            None => {
                let file = Path::new(written["file"].as_str().unwrap_or("a file"));
                let name = file.file_name().unwrap_or(file.as_os_str());
                format!(
                    "from {}: the first edit asks where it goes",
                    name.to_string_lossy()
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::painted;
    use super::*;
    use simsandbox_session::sketch_paint::Part;

    fn open(name: &str) -> SimApp {
        let mut app = SimApp::new(None, None, None);
        let k = EXAMPLES.iter().position(|e| e.name.starts_with(name));
        app.open_example(k.unwrap());
        assert!(app.error.is_none(), "{:?}", app.error);
        app
    }

    fn value(app: &SimApp, key: &str) -> Option<f64> {
        let live = app.session.as_ref().unwrap();
        live.sync();
        let m = live.model();
        m.params.iter().find(|r| r.key == key).map(|r| r.value)
    }

    fn definitions(app: &mut SimApp) -> String {
        painted(app, |app, ui| app.definitions_tab(ui))
    }

    #[test]
    fn a_block_inside_a_used_model_shows_its_whole_definition() {
        // ADR 0118: what it does, its equations with this use's values, its
        // parameters; and where an edit goes.
        let mut app = open("Platoon");
        app.show_definition("car2/car").unwrap();
        assert_eq!(app.diagram.inside, ["car2"]);
        assert_eq!(app.defined_block().as_deref(), Some("car2/car"));
        assert_eq!(app.focus, Some(Focus::Pane(Pane::Definitions)));
        let shown = definitions(&mut app);
        for said in [
            "in car2 · the model follower, used 3 times: the first edit asks where it goes",
            "On the node…",
            "Edit text",
            "dv/dt = (F - c*v)/m",
            "Parameters and inputs",
        ] {
            assert!(shown.contains(said), "{said} not in:\n{shown}");
        }
        // Marked in the Overview at its level, and where a plot draws it.
        app.overview_part = "car2".into();
        let level = painted(&mut app, |app, ui| app.overview_tab(ui));
        assert!(level.contains("(selected)"), "{level}");
        app.overview_part = "car1".into();
        let level = painted(&mut app, |app, ui| app.overview_tab(ui));
        assert!(!level.contains("(selected)"), "{level}");
        let from = simsandbox_views::comes_from;
        assert!(from("car2/car.v", "car2/car") && from("car2/car.v", "car2"));
        assert!(!from("car2/v", "car2/car") && !from("car20/car.v", "car2"));
        // This use's mass, set by the model's parameter: 1500 kg.
        assert_eq!(value(&app, "car2/car.m"), Some(1500.0));
        assert!(shown.contains("1500 kg"), "{shown}");
        // On the model's own level again: that block, not one inside.
        app.show_definition("leader").unwrap();
        assert!(app.diagram.inside.is_empty());
        assert_eq!(app.defined_block().as_deref(), Some("leader"));
        // In a use expanded in place, the diagram stays where it is.
        app.diagram.expanded = vec!["car1".into()];
        app.show_definition("car1/car").unwrap();
        assert!(app.diagram.inside.is_empty());
        assert_eq!(app.defined_block().as_deref(), Some("car1/car"));
        assert!(definitions(&mut app).contains("dv/dt = (F - c*v)/m"));
        assert_eq!(app.show_definition("car1/nothing"), None);
    }

    #[test]
    fn equations_inside_a_used_model_wait_for_the_answer_in_their_text() {
        let mut app = open("Platoon");
        app.show_definition("car1/car").unwrap();
        let text = app.entry_of("car1/car").unwrap().equations.join("\n");
        let write = |app: &mut SimApp, text: &str| {
            app.editor = Some(Editor {
                text: text.into(),
                ..Editor::new("car1/car", &[])
            });
            app.apply_equations();
        };
        // A mistake is kept as typed, and shown at its line.
        write(&mut app, &text.replace("- c*v)", "- c*v"));
        app.edit_answered(Some(How::LocalCopy));
        let e = app.editor.as_ref().unwrap().error.clone().unwrap();
        assert!(super::super::editors::error_at(&e).is_some(), "{e}");
        assert!(app.diagram.problem().is_some() && app.error.is_none());
        app.undo_step(true);
        assert!(app.diagram.problem().is_none());
        // Cancelled: the text is still there, the model as it was.
        let better = text.replace("(F - c*v)/m", "(F - c*v - d*v)/m") + "\nparam d [N*s/m] = 7";
        write(&mut app, &better);
        assert!(app.diagram.asking.is_some());
        assert!(app.editor.as_ref().unwrap().waiting);
        // Asked whatever pane is shown.
        let asked = painted(&mut app, |app, ui| app.edit_question(ui.ctx()));
        assert!(asked.contains("Where should the edit go?"), "{asked}");
        assert!(app.diagram.asking.is_some());
        app.edit_answered(None);
        assert_eq!(app.editor.as_ref().unwrap().text, better);
        assert_eq!(value(&app, "car1/car.d"), None);
        // Equations the rest of the model does not take are kept in the
        // copy, which others here do not use; undone, it is gone, and the
        // question is asked again.
        write(
            &mut app,
            &text
                .replace("input F [N]", "input G [N]")
                .replace("(F", "(G"),
        );
        app.edit_answered(Some(How::LocalCopy));
        assert!(app.diagram.problem().is_some() && app.editor.is_none());
        let shown = definitions(&mut app);
        assert!(
            shown.contains("input G [N]") && shown.contains("the run uses the version before"),
            "{shown}"
        );
        app.undo_step(true);
        assert!(app.diagram.problem().is_none() && app.diagram.choices.is_empty());
        assert!(app.error.is_none(), "{:?}", app.error);
        // A local copy: this use only.
        write(&mut app, &better);
        app.edit_answered(Some(How::LocalCopy));
        assert!(app.editor.is_none() && app.error.is_none());
        assert_eq!(value(&app, "car1/car.d"), Some(7.0));
        assert_eq!(value(&app, "car2/car.d"), None);
        // Still shown, with the equations as they are now.
        let shown = definitions(&mut app);
        assert!(shown.contains("(F - c*v - d*v)/m"), "{shown}");
        assert!(shown.contains("editing a model defined in this file"));
        // The next goes there without asking; Undo takes it back.
        write(&mut app, &better.replace("= 7", "= 8"));
        assert!(app.editor.is_none());
        assert_eq!(value(&app, "car1/car.d"), Some(8.0));
        app.undo_step(true);
        assert_eq!(value(&app, "car1/car.d"), Some(7.0));
        app.show_definition("car1/car").unwrap();
        assert!(definitions(&mut app).contains("= 7"));
    }

    #[test]
    fn values_a_mechanism_and_a_study_inside_used_models_are_edited() {
        // A value typed for one use edits the model: every use follows.
        let mut app = open("Platoon");
        app.show_definition("car1/car").unwrap();
        let row = {
            let m = app.session.as_ref().unwrap().model();
            let r = m.params.iter().find(|r| r.key == "car1/car.c");
            r.unwrap().clone()
        };
        app.apply_block_edits("car1/car", vec![(row, 80.0)], Vec::new());
        app.edit_answered(Some(How::Original));
        assert!(app.error.is_none(), "{:?}", app.error);
        for car in ["car1", "car2", "car3"] {
            assert_eq!(value(&app, &format!("{car}/car.c")), Some(80.0));
        }
        // An input made of it, by its name in the model.
        let make = Edit::MakeInput {
            key: "car1/car.c".into(),
        };
        app.edit_block("car1/car", make);
        assert!(app.error.is_none(), "{:?}", app.error);
        let m = app.session.as_ref().unwrap().model();
        let c = m.params.iter().find(|r| r.key == "car2/car.c").unwrap();
        assert!(c.input);

        // A mechanism in a separate file: its sketch, and a body of it.
        let mut app = open("Two balancing poles");
        app.show_definition("left/cartpole").unwrap();
        app.mech_open = Some(("left/cartpole".into(), Part::Body(1)));
        let shown = definitions(&mut app);
        for said in ["cartpole.ssbx.json", "Rod", "Body", "Loads on pole"] {
            assert!(shown.contains(said), "{said} not in:\n{shown}");
        }
        let entry = app.entry_of("left/cartpole").unwrap();
        let before = value(&app, "right/cartpole.pole_mass").unwrap();
        let set = super::super::mechanism::RowsEdit::Set {
            row: 1,
            key: "mass".into(),
            value: (before + 1.0).into(),
        };
        let edit = super::super::mechanism::mechanism_edit(&entry, &set).unwrap();
        app.edit_block("left/cartpole", edit);
        app.edit_answered(Some(How::Original));
        assert!(app.error.is_none(), "{:?}", app.error);
        let rows = app.entry_of("right/cartpole").unwrap().bodies;
        assert_eq!(rows[1]["mass"], before + 1.0);
        // The file edited here, not saved, is what the pane reads.
        assert_eq!(app.diagram.edited.len(), 1);
        let d = app.definition_of("right/cartpole").unwrap();
        assert_eq!(d["bodies"][1]["mass"], before + 1.0);

        // Inside a study, which does not run here: as written.
        let mut app = open("Tuning");
        app.show_definition("tuning/car").unwrap();
        let shown = definitions(&mut app);
        assert!(shown.contains("As written"), "{shown}");
        assert!(shown.contains("Edit text"), "{shown}");
    }
}

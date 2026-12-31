//! Values shown and set: the Controls (ADR 0053); in Definitions, a
//! block's intent and parameters, the model's own definition,
//! and a selection of several blocks or of a block inside a used model or
//! a study (ADR 0118); what a study can vary (ADR 0070); and applying what
//! they change to the running model. (Before ADR 0118 point 6, the
//! Inspector.)

use super::*;

/// What value rows and forms collect in a frame, carried out
/// once it is drawn.
#[derive(Default)]
struct Collected {
    changes: Vec<(ParamRow, f64)>,
    controls: Vec<(String, simsandbox_file::ParamControl)>,
    /// Edits that go through the diagram (a conversion's units, a new
    /// block's values), at the level they apply to.
    canvas: Vec<(Scope, Edit)>,
    /// Edits of the model open on the canvas inside a study.
    inside: Vec<Edit>,
    /// A new update order for an agents block (ADR 0034).
    update: Option<(String, simsandbox_agents::Update)>,
}

/// The `Edits` a row adds to: what it changes goes into `$c`, typed text
/// and errors stay with the app.
macro_rules! edits {
    ($app:expr, $c:expr) => {
        Edits {
            changes: &mut $c.changes,
            controls: &mut $c.controls,
            text: &mut $app.param_edits,
            pending: &mut $app.pending,
            error: &mut $app.error,
            file: &mut $c.canvas,
        }
    };
}

/// A block's rows by intent (ADR 0108).
mod intent;

impl SimApp {
    /// Apply typed or dragged parameter values to the running model, and to
    /// the document where it differs (ADR 0125).
    pub(super) fn apply_changes(&mut self, changes: Vec<(ParamRow, f64)>) {
        if self.diagram.holds() {
            self.hold_values(changes);
            return;
        }
        for (row, v) in &changes {
            self.diagram.value_set(&row.key, *v);
        }
        let Some(live) = self.session.as_ref() else {
            return;
        };
        for (row, v) in changes {
            let key = row.key.clone();
            live.send(Some(&format!("param:{key}")), move |s, c| {
                match s.set_param_key(&row.key, v) {
                    Ok(()) => {
                        // A typed value outside the slider range widens it (ADR 0011).
                        if let Some(ctl) = s.file.controls.params.get_mut(&row.key) {
                            if ctl.slider {
                                let [lo, hi] = ctl.range.unwrap_or(row.suggested);
                                if v < lo || v > hi {
                                    ctl.range = Some([lo.min(v), hi.max(v)]);
                                }
                            }
                        }
                        if row.initial_condition && s.time() > 0.0 {
                            c.info(format!("{} changed: press Restart to apply it", row.key));
                        }
                    }
                    Err(e) => c.error(format!("{}: {e}", row.key)),
                }
            });
        }
    }

    /// Values set while changes are held (ADR 0125 point 2).
    fn hold_values(&mut self, changes: Vec<(ParamRow, f64)>) {
        if changes.is_empty() {
            return;
        }
        let values: Vec<(String, f64)> = changes.iter().map(|(r, v)| (r.key.clone(), *v)).collect();
        let mut refused = Vec::new();
        self.through_diagram(|d, registry, current| {
            let mut out = Vec::new();
            refused = d.hold_values(&values, registry, current, &mut out);
            out
        });
        if let Some(key) = refused.first() {
            self.error = Some(format!(
                "{key}: the model as edited has no such value to set"
            ));
        }
    }

    /// The running model as its values are shown: those held in place of
    /// the run's.
    pub(super) fn shown_model(&self) -> Option<Arc<Model>> {
        let m = self.session.as_ref()?.model();
        if !self.diagram.holds() || self.diagram.document().is_none() {
            return Some(m);
        }
        let mut m = (*m).clone();
        for r in m.params.iter_mut().filter(|r| r.formula.is_none()) {
            if let Some(v) = self.diagram.held_value(&r.key) {
                r.value = v;
            }
        }
        Some(Arc::new(m))
    }

    /// New values, and pin and slider choices (saved in `controls`, ADR
    /// 0012).
    pub(super) fn apply_edits(
        &mut self,
        changes: Vec<(ParamRow, f64)>,
        controls: Vec<(String, simsandbox_file::ParamControl)>,
    ) {
        if let Some(live) = self.session.as_ref() {
            for (key, control) in controls {
                live.send(None, move |s, _| {
                    s.file.controls.params.insert(key, control);
                });
            }
        }
        self.apply_changes(changes);
    }

    /// The Controls pane (ADR 0053): the pinned parameters, each with an
    /// optional slider (ADR 0011).
    pub(super) fn controls_panel(&mut self, ui: &mut egui::Ui) {
        let Some(m) = self.shown_model() else {
            return;
        };
        let mut changes: Vec<(ParamRow, f64)> = Vec::new();
        let mut controls: Vec<(String, simsandbox_file::ParamControl)> = Vec::new();
        let mut file_edits: Vec<(Scope, Edit)> = Vec::new();
        let pinned: Vec<&ParamRow> = m
            .params
            .iter()
            .filter(|r| {
                m.file
                    .controls
                    .params
                    .get(&r.key)
                    .is_some_and(|c| c.pinned())
            })
            .collect();
        if pinned.is_empty() {
            ui.weak(
                "Nothing pinned. Pin a value with 📌 in Definitions or the Overview to keep it here, \
                 with a slider if you like.",
            );
        }
        ui.spacing_mut().slider_width = 90.0;
        egui::Grid::new("controls")
            .num_columns(4)
            .spacing([6.0, 4.0])
            .show(ui, |ui| {
                for row in pinned {
                    let mut r = row.clone();
                    r.name = r.key.clone();
                    let edits = Edits {
                        changes: &mut changes,
                        controls: &mut controls,
                        text: &mut self.param_edits,
                        pending: &mut self.pending,
                        error: &mut self.error,
                        file: &mut file_edits,
                    };
                    param_row(ui, &m, &r, Place::Controls, None, edits);
                }
            });
        self.apply_edits(changes, controls);
        for (scope, e) in file_edits {
            self.edit_at(scope, e);
        }
    }

    /// What the study `name` of `file` can vary (its model's parameters).
    pub(super) fn study_keys(
        &mut self,
        file: &simsandbox_file::ModelFile,
        name: &str,
    ) -> Vec<StudyKey> {
        self.studied(file, name)
            .map(|s| s.keys.clone())
            .unwrap_or_default()
    }

    /// The model the study `name` (by its path) of `file` studies: what it can vary,
    /// worked out again only when it changed.
    pub(super) fn studied(
        &mut self,
        file: &simsandbox_file::ModelFile,
        name: &str,
    ) -> Option<std::sync::Arc<Studied>> {
        let steps: Vec<String> = name.split('/').map(str::to_string).collect();
        if let [name] = steps.as_slice() {
            let b = file
                .blocks
                .iter()
                .find(|b| b.name == *name && b.type_name == simsandbox_file::STUDY)?;
            if b.model.is_none() && b.file.is_none() {
                return None;
            }
        }
        let folder = self.path.as_deref().and_then(Path::parent);
        let (model, _) = simsandbox_session::edit_use::level_at(file, folder, &steps).ok()?;
        let text = model.to_json();
        if let Some((t, s)) = self.study_keys.get(name) {
            if *t == text {
                return Some(s.clone());
            }
        }
        let at = model.folder.as_deref().or(folder);
        let keys = simsandbox_session::diagram::study_parameters(&model, &self.registry, at);
        let s = std::sync::Arc::new(Studied { keys });
        self.study_keys.insert(name.to_string(), (text, s.clone()));
        Some(s)
    }

    /// The blocks picked on the diagram, when its selection changed since
    /// last looked at.
    pub(super) fn follow_canvas(&mut self) {
        let canvas = self.diagram.canvas.selected.clone();
        // A view picked alone on the canvas (`view:K`): its tile, for a
        // scene's editor; anything else picked leaves it. A canvas edit
        // of the view makes it a new tile, which is followed.
        let view = match canvas.as_ref().map(|s| s.blocks()).as_deref() {
            Some([one]) => one
                .strip_prefix("view:")
                .and_then(|k| k.parse::<usize>().ok())
                .and_then(|k| self.views.tiles.get(k))
                .map(|t| t.id),
            _ => None,
        };
        let gone = self
            .inspected_view
            .is_some_and(|id| !self.views.tiles.iter().any(|t| t.id == id));
        if gone {
            self.inspected_view = view;
        }
        if canvas != self.last_canvas {
            self.last_canvas = canvas.clone();
            self.inspected_view = view;
            // Inside a used model, picks are named inside it: its path
            // (`car1`, `vehicle/plant`) says where.
            let scope: Option<String> =
                (!self.diagram.inside.is_empty()).then(|| self.diagram.inside.join("/"));
            // A block in a model expanded in place is named by its path
            // (`shaken/mass`): inside that use, as when it is opened.
            self.picked = canvas
                .map(|s| s.blocks())
                .unwrap_or_default()
                .into_iter()
                .filter(|n| !n.contains(':'))
                .map(|n| match n.rsplit_once('/') {
                    Some((path, name)) => {
                        let full = match &scope {
                            Some(s) => format!("{s}/{path}"),
                            None => path.to_string(),
                        };
                        (Some(full), name.to_string())
                    }
                    None => (scope.clone(), n),
                })
                .collect();
        }
    }

    /// What Definitions shows for a selection that is not one block of the
    /// model (ADR 0118 point 6): several blocks, each with its values; a
    /// block inside a used model, its values in every use; inside a
    /// study, the studied model's values. `false` when no block is picked
    /// (a wire, say).
    pub(super) fn selection_definition(&mut self, ui: &mut egui::Ui) -> bool {
        self.follow_canvas();
        let picked = self.picked.clone();
        if picked.is_empty() {
            return false;
        }
        let Some(m) = self.shown_model() else {
            return false;
        };
        let folder = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let keys = match picked.as_slice() {
            [(None, name)] => self.study_keys(&m.file, name),
            _ => Vec::new(),
        };
        let mut c = Collected::default();
        ui.checkbox(&mut self.show_computed, "computed")
            .on_hover_text("Also list the values formulas set (shown, not edited)");
        self.selected_section(ui, &m, &picked, &keys, folder.as_deref(), &mut c);
        drop(m);
        self.apply_collected(c);
        true
    }

    /// The blocks picked: their values and forms, from the running model,
    /// the model as edited or the used model they are inside.
    fn selected_section(
        &mut self,
        ui: &mut egui::Ui,
        m: &Model,
        picked: &[(Option<String>, String)],
        keys: &[StudyKey],
        folder: Option<&Path>,
        c: &mut Collected,
    ) {
        let title = match picked {
            [(Some(s), name)] => format!("Selected: {name} in {s}"),
            [(None, name)] => format!("Selected: {name}"),
            many => format!("Selected: {} blocks", many.len()),
        };
        let edited = self.diagram.document().map(|d| d.file.clone());
        egui::CollapsingHeader::new(egui::RichText::new(title).strong())
            .id_salt("selected")
            .default_open(true)
            .show(ui, |ui| {
                for (scope, name) in picked {
                    let at = Scope::Model;
                    if picked.len() > 1 {
                        ui.strong(name);
                    }
                    let waits = scope.is_none() && self.waits(name);
                    let running = block_entry(&m.file, scope.as_deref(), name).filter(|_| !waits);
                    let drafted = edited
                        .as_ref()
                        .and_then(|f| block_entry(f, scope.as_deref(), name));
                    let mut shown = false;
                    // What an agent made, until a person reviews it (ADR 0107).
                    if let (None, Some(b)) = (scope, running.filter(|b| b.agent)) {
                        if let Some(e) = agent_mark(ui, "this block", &b.name) {
                            c.canvas.push((at.clone(), e));
                        }
                    }
                    // A block of the model itself, by intent (ADR 0108):
                    // what it does first.
                    let plain = running.filter(|b| {
                        scope.is_none() && !b.is_use() && b.type_name != simsandbox_file::STUDY
                    });
                    if let Some(b) = plain {
                        self.what_it_does(ui, &b.name);
                    }
                    // Then its parameters by intent.
                    if plain.is_some() {
                        let rows: Vec<(String, ParamRow)> = m
                            .params
                            .iter()
                            .filter(|r| {
                                r.owner == *name && (self.show_computed || r.formula.is_none())
                            })
                            .map(|r| (r.name.clone(), r.clone()))
                            .collect();
                        self.intent_rows(ui, m, &format!("selected {name}"), &rows, None, c);
                        shown = !rows.is_empty();
                    }
                    if let Some(b) = running {
                        if let Some(t) =
                            crate::params::selected(&m.params, &m.file, scope.as_deref(), name)
                                .filter(|_| plain.is_none())
                        {
                            uses_table(ui, &t, &m.file.controls.params, edits!(self, c));
                            shown = true;
                        }
                        for e in unit_fields(ui, b, &mut self.param_edits) {
                            c.canvas.push((at.clone(), e));
                            shown = true;
                        }
                        for e in file_fields(ui, b, &mut self.param_edits, folder) {
                            c.canvas.push((at.clone(), e));
                        }
                        for e in study_fields(ui, b, &mut self.param_edits, keys) {
                            c.canvas.push((at.clone(), e));
                        }
                        shown |= b.type_name == simsandbox_eq::convert::CONVERT
                            || b.type_name == simsandbox_eq::file_input::FILE
                            || b.type_name == simsandbox_file::STUDY;
                    } else if let (Some(b), Some(f)) = (drafted, &edited) {
                        let once = match self.diagram.problem() {
                            Some(_) => "the model works",
                            None => "the changes are applied",
                        };
                        ui.weak(format!("As edited: the run has it once {once}"))
                            .on_hover_text(self.diagram.problem().unwrap_or_default());
                        let d = Diagram::of(f, &at, &self.registry);
                        if let Some(n) = d.nodes.iter().find(|n| n.name == *name) {
                            for e in edited_rows(
                                ui,
                                b,
                                &n.values,
                                &mut self.param_edits,
                                &mut self.error,
                            ) {
                                c.canvas.push((at.clone(), e));
                            }
                        }
                        for e in unit_fields(ui, b, &mut self.param_edits) {
                            c.canvas.push((at.clone(), e));
                        }
                        for e in file_fields(ui, b, &mut self.param_edits, folder) {
                            c.canvas.push((at.clone(), e));
                        }
                        for e in study_fields(ui, b, &mut self.param_edits, keys) {
                            c.canvas.push((at.clone(), e));
                        }
                        shown = true;
                    }
                    // A block inside a used model: its values by path.
                    if running.is_none() && drafted.is_none() {
                        if let Some(t) =
                            crate::params::selected(&m.params, &m.file, scope.as_deref(), name)
                        {
                            uses_table(ui, &t, &m.file.controls.params, edits!(self, c));
                            shown = true;
                        } else if let Some(values) = scope.as_deref().and_then(|s| {
                            let path: Vec<String> = s.split('/').map(str::to_string).collect();
                            self.diagram.inside_values(&path, name)
                        }) {
                            // Inside a study: the model's values, as
                            // written; a change edits the model.
                            ui.weak("Values of the studied model: a change edits the model");
                            for e in studied_rows(ui, name, &values, &mut self.param_edits) {
                                c.inside.push(e);
                            }
                            shown = !values.is_empty();
                        }
                    }
                    if !shown {
                        ui.weak("Nothing to set");
                    }
                }
            });
        ui.add_space(6.0);
    }

    /// The model's own: an agent's mark until reviewed, its parameters, a
    /// form to declare one, and the outputs it offers (ADR 0073).
    fn model_rows(
        &mut self,
        ui: &mut egui::Ui,
        m: &Model,
        o: &crate::params::Organised,
        c: &mut Collected,
    ) {
        if m.file.agent {
            if let Some(e) = agent_mark(ui, "the model's settings, views or declarations", "") {
                c.canvas.push((Scope::Model, e));
            }
        }
        // Declared or removed by edits the run does not have (ADR 0125).
        let edited = self.diagram.document().map(|d| d.file.params.clone());
        let there = |r: &ParamRow| {
            !m.file.params.contains_key(&r.key)
                || edited.as_ref().is_none_or(|p| p.contains_key(&r.key))
        };
        for (name, p) in edited.iter().flatten() {
            if m.file.params.contains_key(name) {
                continue;
            }
            ui.horizontal(|ui| {
                ui.label(format!("{name} = {} {}", format_value(p.value), p.unit));
                ui.weak("not in the run yet");
                if ui
                    .small_button("×")
                    .on_hover_text("Remove this parameter")
                    .clicked()
                {
                    c.canvas
                        .push((Scope::Model, Edit::RemoveParam { name: name.clone() }));
                }
            });
        }
        egui::Grid::new("model")
            .num_columns(4)
            .spacing([6.0, 4.0])
            .show(ui, |ui| {
                for row in o.model.iter().filter(|r| there(r)) {
                    let used = o.used_by.get(&row.key);
                    param_row(ui, m, row, Place::Tree, used, edits!(self, c));
                }
            });
        if let Some(e) = declare_form(ui, &mut self.new_param, &mut self.error) {
            c.canvas.push((Scope::Model, e));
        }
        // What models using this one see of it (ADR 0073).
        for e in offered_outputs(ui, m) {
            c.canvas.push((Scope::Model, e));
        }
    }

    /// The uses tables: a model used more than once, a column per use.
    fn uses_tables(
        &mut self,
        ui: &mut egui::Ui,
        m: &Model,
        o: &crate::params::Organised,
        c: &mut Collected,
    ) {
        let small = m.params.len() <= 16;
        for t in &o.tables {
            let title = format!("{} × {}", t.subsystem, t.uses.len());
            egui::CollapsingHeader::new(egui::RichText::new(title).strong())
                .id_salt(("uses", &t.subsystem))
                .default_open(small || t.rows.len() <= 6)
                .show(ui, |ui| {
                    uses_table(ui, t, &m.file.controls.params, edits!(self, c));
                })
                .header_response
                .on_hover_text(format!(
                    "The subsystem {} is used {} times: a column per use",
                    t.subsystem,
                    t.uses.len()
                ));
        }
    }

    /// Definitions with nothing selected (ADR 0118 point 4): the model
    /// itself, its own parameters, the outputs it offers and its uses.
    pub(super) fn model_definition(&mut self, ui: &mut egui::Ui) {
        let Some(m) = self.shown_model() else {
            return;
        };
        let o = crate::params::organise(&m.params, &m.file, self.show_computed);
        let mut c = Collected::default();
        ui.horizontal(|ui| {
            ui.heading(&m.title);
            ui.weak("the model");
        });
        ui.weak(
            "Nothing is selected: the model's own settings. Select a block or a view to edit it.",
        );
        ui.separator();
        ui.strong("Its parameters");
        self.model_rows(ui, &m, &o, &mut c);
        if !o.tables.is_empty() {
            ui.add_space(6.0);
            ui.strong("Models it uses more than once");
            self.uses_tables(ui, &m, &o, &mut c);
        }
        drop(m);
        self.apply_collected(c);
    }

    /// Whether `block`, by its path, is other than the run has it: added,
    /// or its equations, bodies, settings or formulas changed, by edits the
    /// run does not have (ADR 0125). Inside a used model, whenever there
    /// are such edits.
    pub(super) fn waits(&mut self, block: &str) -> bool {
        if self.diagram.document().is_none() {
            return false;
        }
        if block.contains('/') {
            return true;
        }
        let form = |b: &simsandbox_file::BlockEntry| {
            let mut b = b.clone();
            b.canvas = None;
            b.agent = false;
            b.show.clear();
            b.params.retain(|_, v| v.number().is_none());
            b
        };
        let run = self
            .session
            .as_ref()
            .and_then(|l| block_entry(&l.model().file, None, block).map(form));
        let edited = self.entry_of(block).map(|b| form(&b));
        run != edited
    }

    /// A block in Definitions, by its path, first (ADR 0118 point 2): an
    /// agent's mark until reviewed, then what it does with Plot, Draw,
    /// Wire into it and its interface; a study or use, its interface.
    pub(super) fn block_intent(&mut self, ui: &mut egui::Ui, name: &str) {
        let Some(b) = self.entry_of(name) else {
            return;
        };
        let mut review = None;
        if b.agent {
            review = agent_mark(ui, "this block", &b.name);
        }
        if b.is_use() {
            // A use's interface is its own level's (ADR 0110).
        } else if b.type_name == simsandbox_file::STUDY {
            ui.horizontal(|ui| self.interface_menus(ui, name));
        } else {
            self.what_it_does(ui, name);
        }
        if let Some(e) = review {
            self.edit_block(name, e);
        }
    }

    /// A block in Definitions, by its path, after its editor (ADR 0118
    /// point 2): its parameters and inputs by intent (`intent_rows`), then
    /// its units and file. A study's design and a use's values are their
    /// own sections. Inside a used model its values are this use's, and a
    /// change edits the model (ADR 0110 point 6).
    pub(super) fn block_parameters(&mut self, ui: &mut egui::Ui, name: &str) {
        let Some(m) = self.shown_model() else {
            return;
        };
        let Some(b) = self.entry_of(name) else {
            return;
        };
        let waits = self.waits(name);
        if b.type_name == simsandbox_file::STUDY || b.is_use() && !waits {
            return;
        }
        let folder = self
            .path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf);
        let rows: Vec<(String, ParamRow)> = m
            .params
            .iter()
            .filter(|r| !waits && r.owner == *name)
            .filter(|r| self.show_computed || r.formula.is_none())
            .map(|r| (r.name.clone(), r.clone()))
            .collect();
        let (path, node) = super::place::split(name);
        let mut rows = rows;
        // Typed into the model holding it, by its name there.
        for (_, r) in &mut rows {
            r.owner = node.to_string();
        }
        let folder = if path.is_empty() {
            folder
        } else {
            self.level(&path).and_then(|f| f.folder.clone())
        };
        // Inside a study nothing runs, nor does what waits: the values as
        // written.
        let written = if waits || rows.is_empty() && !path.is_empty() {
            self.diagram_of(name)
                .and_then(|d| d.node(node).map(|k| d.nodes[k].values.clone()))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let mut c = Collected::default();
        egui::CollapsingHeader::new(egui::RichText::new("Parameters and inputs").strong())
            .id_salt(("definition parameters", name))
            .default_open(true)
            .show(ui, |ui| {
                ui.checkbox(&mut self.show_computed, "computed")
                    .on_hover_text("Also list the values formulas set (shown, not edited)");
                let mut shown = !rows.is_empty() || !written.is_empty() || waits;
                self.intent_rows(ui, &m, &format!("definition {name}"), &rows, None, &mut c);
                if waits {
                    ui.weak("As edited: the run has them once the model works");
                    let mut entry = b.clone();
                    entry.name = node.to_string();
                    let (text, error) = (&mut self.param_edits, &mut self.error);
                    for e in edited_rows(ui, &entry, &written, text, error) {
                        c.canvas.push((Scope::Model, e));
                    }
                } else if !written.is_empty() {
                    ui.weak("As written: this model does not run here");
                    for e in studied_rows(ui, name, &written, &mut self.param_edits) {
                        c.canvas.push((Scope::Model, e));
                    }
                }
                for e in unit_fields(ui, &b, &mut self.param_edits) {
                    c.canvas.push((Scope::Model, e));
                    shown = true;
                }
                for e in file_fields(ui, &b, &mut self.param_edits, folder.as_deref()) {
                    c.canvas.push((Scope::Model, e));
                }
                shown |= b.type_name == simsandbox_eq::convert::CONVERT
                    || b.type_name == simsandbox_eq::file_input::FILE;
                if !shown {
                    ui.weak("Nothing to set");
                }
            });
        drop(m);
        self.apply_block_edits(name, c.changes, c.controls);
        for (scope, e) in c.canvas {
            match e {
                // Of the model using it: its uses then each set their own.
                Edit::ExposeInside { .. } => self.edit_at(scope, e),
                e => self.edit_block(name, e),
            }
        }
    }

    /// Values typed for `block`, by its path, and pins: a value of the
    /// model itself applies to the run at once; one inside a used model
    /// edits that model.
    pub(super) fn apply_block_edits(
        &mut self,
        block: &str,
        changes: Vec<(ParamRow, f64)>,
        pins: Vec<(String, simsandbox_file::ParamControl)>,
    ) {
        if !block.contains('/') {
            self.apply_edits(changes, pins);
            return;
        }
        self.apply_edits(Vec::new(), pins);
        for (row, value) in changes {
            let edit = Edit::SetParam {
                block: block.to_string(),
                param: row.name,
                value,
            };
            self.edit_block(block, edit);
        }
    }

    /// Carry out what the rows and forms collected this frame.
    fn apply_collected(&mut self, c: Collected) {
        self.apply_edits(c.changes, c.controls);
        for (scope, e) in c.canvas {
            self.edit_at(scope, e);
        }
        if !c.inside.is_empty() {
            let path = self.diagram.inside.clone();
            self.edit_in(&path, c.inside);
        }
        if let Some((block, u)) = c.update {
            self.rebuild(
                |file| {
                    if let Some(b) = file.blocks.iter_mut().find(|b| b.name == block) {
                        b.update = Some(u.name().into());
                    }
                },
                &format!("Update order is now {}", u.name()),
            );
        }
    }
}

/// The block named `name` in a file, on the model level or inside a
/// subsystem.
pub(super) fn block_entry<'a>(
    file: &'a simsandbox_file::ModelFile,
    scope: Option<&str>,
    name: &str,
) -> Option<&'a simsandbox_file::BlockEntry> {
    // Inside a used model it is not one of the file's own blocks.
    scope
        .is_none()
        .then(|| file.blocks.iter().find(|b| b.name == name))
        .flatten()
}

/// The outputs the model offers to models using it (ADR 0073): each by
/// name with the signal it shows, removable, and a picker to offer another
/// block output.
pub(super) fn offered_outputs(ui: &mut egui::Ui, m: &crate::live::Model) -> Vec<Edit> {
    let mut out = Vec::new();
    let offered = &m.file.outputs;
    ui.add_space(4.0);
    ui.label("Offered to models using this one").on_hover_text(
        "Ports of this model where another model uses it, by name: they stay valid when \
             its insides change. A model nothing uses needs none.",
    );
    for o in offered {
        ui.horizontal(|ui| {
            ui.monospace(&o.name);
            ui.weak(format!("shows {}", o.from));
            if ui
                .small_button("×")
                .on_hover_text("Stop offering it")
                .clicked()
            {
                out.push(Edit::RemoveOutput {
                    name: o.name.clone(),
                });
            }
        });
    }
    // Whole outputs of the model's own blocks, not yet offered.
    let blocks: Vec<&str> = m
        .file
        .blocks
        .iter()
        .filter(|b| !b.is_use())
        .map(|b| b.name.as_str())
        .collect();
    let candidates: Vec<&String> = m
        .scalars
        .iter()
        .chain(m.grids())
        .filter(|s| !s.contains('[') && !s.contains('/'))
        .filter(|s| s.split_once('.').is_some_and(|(b, _)| blocks.contains(&b)))
        .filter(|s| !offered.iter().any(|o| &o.from == *s))
        .collect();
    if candidates.is_empty() {
        return out;
    }
    egui::ComboBox::from_id_salt("offer-output")
        .selected_text("+ offer an output")
        .show_ui(ui, |ui| {
            for c in candidates {
                if ui.selectable_label(false, c.as_str()).clicked() {
                    let port = c.split_once('.').map_or(c.as_str(), |(_, p)| p);
                    let taken = |x: &str| offered.iter().any(|o| o.name == x);
                    let name = if taken(port) {
                        simsandbox_session::diagram::free_name(&c.replace('.', "_"), taken)
                    } else {
                        port.to_string()
                    };
                    out.push(Edit::DeclareOutput {
                        name,
                        from: c.clone(),
                    });
                }
            }
        });
    out
}

/// The values of block `block` of a studied model, as written: a field
/// each, a changed value an edit of the model; values formulas set are
/// shown, not edited.
pub(super) fn studied_rows(
    ui: &mut egui::Ui,
    block: &str,
    values: &[simsandbox_session::diagram::NodeValue],
    edits: &mut HashMap<String, String>,
) -> Vec<Edit> {
    let mut out = Vec::new();
    egui::Grid::new(("studied-rows", block))
        .num_columns(3)
        .spacing([6.0, 4.0])
        .show(ui, |ui| {
            for v in values {
                ui.label(&v.name);
                match (&v.driven, &v.formula) {
                    (Some(from), _) => {
                        ui.weak(format!("from {from}"));
                    }
                    (None, Some(f)) => {
                        ui.weak(format!("= {f}"));
                    }
                    (None, None) => {
                        let id = format!("studied:{block}.{}", v.name);
                        let now = simsandbox_views::values::number(v.value);
                        let mut text = edits.get(&id).cloned().unwrap_or_else(|| now.clone());
                        let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(70.0));
                        if r.has_focus() {
                            edits.insert(id.clone(), text.clone());
                        }
                        if r.lost_focus() {
                            edits.remove(&id);
                            match text.trim().parse::<f64>() {
                                Ok(x) if x.is_finite() && text.trim() != now => {
                                    out.push(Edit::SetParam {
                                        block: block.to_string(),
                                        param: v.name.clone(),
                                        value: x,
                                    })
                                }
                                _ => {}
                            }
                        }
                    }
                }
                ui.label(if v.initial {
                    format!("{} ↻", v.unit)
                } else {
                    v.unit.clone()
                });
                ui.end_row();
            }
        });
    out
}

/// The model a study studies: what it can vary.
pub(super) struct Studied {
    pub(super) keys: Vec<StudyKey>,
}

/// A parameter a study can vary: its key, a range for it and whether it
/// is an initial condition.
pub(super) type StudyKey = (String, [f64; 2], bool);

/// A note that an agent made or last changed `what`, with a button to
/// mark it reviewed (ADR 0107): the edit to apply, if pressed. `block`
/// is empty for the model's own mark.
pub(super) fn agent_mark(ui: &mut egui::Ui, what: &str, block: &str) -> Option<Edit> {
    let mut review = None;
    ui.horizontal(|ui| {
        ui.colored_label(ui.visuals().warn_fg_color, "Made by an AI agent")
            .on_hover_text(format!(
                "An agent made or last changed {what}; its notes are on the model's card. \
                 Editing it, or marking it reviewed, clears this."
            ));
        if ui
            .small_button("Mark as reviewed")
            .on_hover_text("You have read it and take it as yours")
            .clicked()
        {
            review = Some(Edit::Review {
                block: block.to_string(),
            });
        }
    });
    review
}

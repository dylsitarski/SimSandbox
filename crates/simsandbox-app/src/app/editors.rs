//! The equation editor (ADR 0017) and the Data window (ADR 0030): what
//! edits the model's equations and its filters, and what they apply. A
//! block's equations are edited in place in Definitions (ADR 0118 step 3);
//! the window is for a block inside a used model.

use super::*;

impl SimApp {
    /// The equation editor window (ADR 0017): a block's equations inside a
    /// used model (`use::block`). A block of the model itself is edited in
    /// Definitions (`equation_text`).
    pub(super) fn equation_editor(&mut self, ctx: &egui::Context) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        if !editor.block.contains("::") {
            return;
        }
        let title = format!("Equations of '{}'", editor.block);
        let mut open = true;
        let mut apply = false;
        let mut cancel = false;
        egui::Window::new(title)
            .open(&mut open)
            .default_width(520.0)
            .show(ctx, |ui| {
                egui::CollapsingHeader::new("How to write equations").show(ui, |ui| {
                    ui.label(SYNTAX_HELP);
                });
                ui.add(
                    egui::TextEdit::multiline(&mut editor.text)
                        .code_editor()
                        .desired_rows(12)
                        .desired_width(f32::INFINITY),
                );
                if let Some(e) = &editor.error {
                    ui.colored_label(ui.visuals().error_fg_color, e);
                }
                ui.horizontal(|ui| {
                    apply = ui.button("Apply").clicked();
                    cancel = ui.button("Cancel").clicked();
                });
            });
        if cancel || !open {
            self.editor = None;
        } else if apply {
            self.apply_equations();
        }
    }

    /// A block's equations as text, in place in Definitions (ADR 0118
    /// step 3): the syntax help, the text, a mistake shown at its line,
    /// Apply and Cancel.
    pub(super) fn equation_text(&mut self, ui: &mut egui::Ui) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        ui.horizontal(|ui| {
            ui.strong("Equations");
            apply = ui
                .button("Apply")
                .on_hover_text("Rebuild the model with these equations (Ctrl+Enter)")
                .clicked();
            cancel = ui.button("Cancel").clicked();
        });
        egui::CollapsingHeader::new("How to write equations")
            .id_salt("equation help")
            .show(ui, |ui| {
                ui.label(SYNTAX_HELP);
            });
        // Ctrl+Enter applies: taken before the field sees it as a newline.
        let id = egui::Id::new(EQUATION_TEXT);
        if ui.memory(|m| m.has_focus(id)) {
            let run = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter);
            apply |= ui.input_mut(|i| i.consume_shortcut(&run));
        }
        ui.add(
            egui::TextEdit::multiline(&mut editor.text)
                .id(id)
                .code_editor()
                .desired_rows(12)
                .desired_width(f32::INFINITY),
        );
        if let Some(e) = &editor.error {
            let red = ui.visuals().error_fg_color;
            ui.colored_label(red, e);
            // The line it is on, with a mark under its column.
            if let Some((line, column)) = error_at(e) {
                if let Some(text) = editor.text.lines().nth(line.saturating_sub(1)) {
                    let mark = format!("{}^", " ".repeat(column.saturating_sub(1)));
                    ui.label(egui::RichText::new(format!("{line:>3} | {text}")).monospace());
                    ui.label(
                        egui::RichText::new(format!("    | {mark}"))
                            .monospace()
                            .color(red),
                    );
                }
            }
        }
        if cancel {
            self.editor = None;
        } else if apply {
            self.apply_equations();
        }
    }

    /// Run the editor's equations as the new equations of its block,
    /// keeping the values of parameters that still exist.
    pub(super) fn apply_equations(&mut self) {
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let lines: Vec<String> = editor.text.lines().map(str::to_string).collect();
        let block = editor.block.clone();
        // Inside a used model: an edit there, which may ask where it goes
        // (ADR 0068).
        if let Some((path, inner)) = block.split_once("::") {
            let Some(live) = &self.session else {
                return;
            };
            let m = live.model();
            let (speed, views, layout) = (self.speed, self.views.entries(), self.layout());
            let current = || {
                let (views, layout) = (views.clone(), layout.clone());
                live.call(move |s, _| s.save_json_with(speed, Some(views), Some(layout)))?
            };
            self.diagram.inside = path.split('/').map(str::to_string).collect();
            let edit = Edit::SetEquations {
                block: inner.to_string(),
                equations: lines,
            };
            let outcomes = self
                .diagram
                .begin_edit(vec![edit], &self.registry, &current);
            let previous_error = self.error.take();
            self.diagram_outcomes(&m, outcomes);
            match self.error.take() {
                Some(e) => {
                    self.error = previous_error;
                    if let Some(ed) = self.editor.as_mut() {
                        ed.error = Some(e);
                    }
                }
                None => {
                    self.editor = None;
                    self.log.info("Equations applied");
                }
            }
            return;
        }
        let result = self.edited_model(&block, lines);
        let (title, text) = match result {
            Ok(v) => v,
            Err(e) => {
                if let Some(ed) = self.editor.as_mut() {
                    ed.error = Some(e);
                }
                return;
            }
        };
        let previous_error = self.error.take();
        self.open_text(&title, &text);
        match self.error.take() {
            Some(e) => {
                self.error = previous_error;
                if let Some(ed) = self.editor.as_mut() {
                    ed.error = Some(e);
                }
            }
            None => {
                self.editor = None;
                self.log.info("Equations applied");
            }
        }
    }

    /// The open model as a file, with the equations of `block` replaced and
    /// parameters that no longer exist dropped.
    pub(super) fn edited_model(
        &mut self,
        block: &str,
        lines: Vec<String>,
    ) -> Result<(String, String), String> {
        let title = match &self.session {
            Some(live) => live.model().title.clone(),
            None => return Err("no model is open".into()),
        };
        let inner = block;
        let set = simsandbox_eq::EquationSet::parse(inner, &lines).map_err(|e| e.to_string())?;
        let keep: Vec<String> = simsandbox_eq::OdeSystem::spec(&set)
            .params
            .iter()
            .map(|p| p.name.clone())
            .collect();
        let text = self.saved_text()?;
        let (mut file, _) =
            simsandbox_file::ModelFile::from_json(&text).map_err(|e| e.to_string())?;
        let entry = file
            .blocks
            .iter_mut()
            .find(|b| b.name == inner)
            .ok_or_else(|| format!("no block '{block}'"))?;
        entry.equations = lines;
        entry.params.retain(|name, _| keep.contains(name));
        // Switching between continuous equations, a map and formulas changes the method.
        let method = entry.method.name.as_str();
        let compatible = match set.kind() {
            simsandbox_eq::Kind::Continuous => !matches!(method, "iterate" | "evaluate"),
            simsandbox_eq::Kind::Map => method == "iterate",
            simsandbox_eq::Kind::Formulas => method == "evaluate",
        };
        if !compatible {
            entry.method = set.kind().default_method().into();
        }
        Ok((title, file.to_json()))
    }
}

/// One cut filter being edited.
pub(super) struct CutEdit {
    pub(super) name: String,
    pub(super) input: String,
    pub(super) settings: simsandbox_views::cut::CutSettings,
}

impl CutEdit {
    pub(super) fn entry(&self) -> simsandbox_file::FilterEntry {
        let settings = match serde_json::to_value(&self.settings) {
            Ok(serde_json::Value::Object(m)) => m.into_iter().collect(),
            _ => Default::default(),
        };
        simsandbox_file::FilterEntry {
            name: self.name.trim().into(),
            type_name: "cut".into(),
            inputs: vec![self.input.clone()],
            canvas: None,
            probe: None,
            from: Default::default(),
            when: None,
            settings,
        }
    }
}

/// The equation editor: for a new model (`block` is `None`) or for a block
/// of the open model.
pub(super) struct Editor {
    /// The block whose equations these are: `use/path::block` inside a
    /// used model (the window), else a block of the model (Definitions).
    pub(super) block: String,
    pub(super) text: String,
    pub(super) error: Option<String>,
}

/// The id of the equation text in Definitions: one at a time.
pub(super) const EQUATION_TEXT: &str = "equation text";

/// Where a mistake in equations is, from its message: `line 3, column 12`
/// gives (3, 12); a message with a line and no column gives column 1.
pub(super) fn error_at(message: &str) -> Option<(usize, usize)> {
    let number = |s: &str| -> Option<usize> {
        let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    let after = message.split("line ").nth(1)?;
    let line = number(after)?;
    let column = after
        .split_once("column ")
        .and_then(|(_, c)| number(c))
        .unwrap_or(1);
    Some((line, column))
}

pub(super) const SYNTAX_HELP: &str = "\
One equation per line:
  dx/dt = ...    (or x' = ...)   x is a state that changes over time
  E = ...                         a quantity computed from the states
  input u, F                      u and F are inputs, set by connected blocks
  param k = 2                     a parameter with its default value
  state x = 0                     x is a state starting at 0 (optional)
Every other name is a parameter (default 1) you can change in the side panel.
Each state x also gets an initial value x0 (default 1).
Units go in brackets where a name appears: input F [N], param m [kg] = 2,
state x [m] = 0; at the end of a line they are the unit of its left side:
E = m*v^2/2 [J], dv/dt = F/m [m/s^2]. Units take SI prefixes (kN, MPa, µs, mL) and include
min, h, L, bar, deg, %, ft, in, mi, lb, lbf, psi, mph and more; temperatures
use K. Then every line is checked to balance; names without a unit
are dimensionless. Connections need the same unit on both ends: put a
units.convert block between different ones (e.g. mm to m).
t is time. Operators: + - * / ^ and parentheses; write 2*x, not 2x.
Functions: sin cos tan asin acos atan atan2 sinh cosh tanh exp ln log10
sqrt abs sign floor ceil min max pow. pi is 3.14159…
Lines starting with # are comments.";

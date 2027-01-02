//! Equations as text (ADR 0017), edited in place in Definitions (ADR 0118
//! step 3), and a cut filter's settings (ADR 0030): what edits them and
//! what they apply.

use super::*;

impl SimApp {
    /// A block's equations as text, in place in Definitions (ADR 0118
    /// step 3): the syntax help, the text and a mistake shown at its line.
    /// They enter the model when the field is left or with Ctrl+Enter, with
    /// a mistake too (ADR 0125); Undo takes them back.
    pub(super) fn equation_text(&mut self, ui: &mut egui::Ui) {
        let Some(block) = self.editor.as_ref().map(|e| e.block.clone()) else {
            return;
        };
        // Changed elsewhere, undone say, while none were being typed.
        let now = self.entry_of(&block).map(|b| b.equations);
        let old = |e: &Editor| !e.typed() && now.as_ref().is_some_and(|n| n.join("\n") != e.base);
        if self.editor.as_ref().is_some_and(old) {
            self.open_equations(&block);
        }
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let (mut enter, mut sheet) = (false, false);
        ui.horizontal(|ui| {
            ui.strong("Equations");
            sheet = ui
                .button("Show as a sheet")
                .on_hover_text("Take them as typed and show each with its value")
                .clicked();
            if editor.typed() {
                ui.weak("Ctrl+Enter, or leaving the text, puts them in the model");
            }
        });
        egui::CollapsingHeader::new("How to write equations")
            .id_salt("equation help")
            .show(ui, |ui| {
                ui.label(SYNTAX_HELP);
            });
        // Ctrl+Enter: taken before the field sees it as a newline.
        let id = egui::Id::new(EQUATION_TEXT);
        if ui.memory(|m| m.has_focus(id)) {
            let run = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Enter);
            enter |= ui.input_mut(|i| i.consume_shortcut(&run));
        }
        let field = ui.add(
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
        let left = field.lost_focus();
        if enter {
            self.apply_equations();
        } else if left || sheet {
            self.leave_equations();
        }
        if sheet && self.editor.as_ref().is_some_and(|e| !e.typed()) {
            self.editor = None;
        }
    }

    /// Open the equations of `block`, by its path, as text.
    pub(super) fn open_equations(&mut self, block: &str) {
        let Some(b) = self.entry_of(block) else {
            return;
        };
        let error = self.mistake_in(block);
        self.editor = Some(Editor {
            error,
            ..Editor::new(block, &b.equations)
        });
    }

    /// The mistake in the equations of `block` as the model has them, if
    /// there is one; files they name are found from its model's folder.
    fn mistake_in(&mut self, block: &str) -> Option<String> {
        let (path, name) = super::place::split(block);
        let folder = match path.is_empty() {
            true => self.diagram.folder.clone(),
            false => self.level(&path).and_then(|f| f.folder.clone()),
        };
        let lines = self.entry_of(block)?.equations;
        simsandbox_core::reading::in_folder(folder.as_deref(), || {
            simsandbox_eq::EquationSet::parse(name, &lines)
        })
        .err()
        .map(|e| e.to_string())
    }

    /// The equations' text is left: what was typed enters the model, unless
    /// the person was asked where it goes and said nowhere.
    pub(super) fn leave_equations(&mut self) {
        let take = |e: &Editor| e.typed() && !e.waiting && e.asked.as_ref() != Some(&e.text);
        if self.editor.as_ref().is_some_and(take) {
            self.apply_equations();
        }
    }

    /// Put the editor's equations in the model as those of its block, as
    /// any edit (ADR 0125): parameters that still exist keep their values,
    /// and a mistake is kept as typed. Inside a used model it may ask where
    /// they go (ADR 0068).
    pub(super) fn apply_equations(&mut self) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        editor.asked = Some(editor.text.clone());
        let block = editor.block.clone();
        let edit = Edit::SetEquations {
            block: block.clone(),
            equations: editor.text.lines().map(str::to_string).collect(),
        };
        self.edit_block(&block, edit);
        self.equations_settled();
    }

    /// After the editor's equations entered the model: a mistake in them is
    /// shown under the text, which stays; without one the sheet is back;
    /// waiting for the edit question, the text stays.
    pub(super) fn equations_settled(&mut self) {
        let waiting = self.diagram.asking.is_some();
        let Some(block) = self.editor.as_ref().map(|e| e.block.clone()) else {
            return;
        };
        if waiting {
            if let Some(e) = self.editor.as_mut() {
                e.waiting = true;
            }
            return;
        }
        let mistake = self.mistake_in(&block);
        let Some(lines) = self.entry_of(&block).map(|b| b.equations) else {
            return;
        };
        let Some(e) = self.editor.as_mut() else {
            return;
        };
        e.waiting = false;
        let typed: Vec<String> = e.text.lines().map(str::to_string).collect();
        if typed != lines {
            return; // It could not be written: the error says why.
        }
        e.base.clone_from(&e.text);
        e.error = mistake;
        if e.error.is_none() {
            self.editor = None;
        }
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

/// A block's equations being edited as text.
pub(super) struct Editor {
    /// The block whose equations these are, by its path (`car1/car` inside
    /// a used model).
    pub(super) block: String,
    pub(super) text: String,
    /// The text as the model has it.
    pub(super) base: String,
    /// The text last put in the model, or tried.
    pub(super) asked: Option<String>,
    /// The mistake in the text the model has.
    pub(super) error: Option<String>,
    /// Waiting for the edit question's answer.
    pub(super) waiting: bool,
}

impl Editor {
    /// The equations of `block`, not changed yet.
    pub(super) fn new(block: &str, equations: &[String]) -> Self {
        let text = equations.join("\n");
        Editor {
            block: block.to_string(),
            error: None,
            base: text.clone(),
            text,
            asked: None,
            waiting: false,
        }
    }

    /// Whether text was typed that the model does not have.
    pub(super) fn typed(&self) -> bool {
        self.text != self.base
    }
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
sqrt abs sign floor ceil min max pow mod. pi is 3.14159…
In a map (x[n+1] = …): dt is the step; uniform() and normal() are random.
Lines starting with # are comments.";

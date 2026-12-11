//! The Definitions pane (ADR 0108 point 1): the selected block where it is
//! defined, edited there. Typed equations as an equation sheet, each line
//! with what it declares, its unit and its value now, the text one click
//! away; a mechanism as its sketch at the start pose, its tree and table;
//! a study's design; a used model's own level on the Overview; any other
//! block's parameters. The JSON is `simsandbox_session::definition`, as
//! `explain --definition` prints it.

use super::*;
use serde_json::Value;
use simsandbox_session::sketch_paint::drawing::{self, Draw, Join};
use simsandbox_session::sketch_paint::{Fit, Handle, Sketch};
use std::collections::HashMap;

impl SimApp {
    /// The block the pane shows: the one selected at the model's level.
    fn defined_block(&self) -> Option<String> {
        match (
            &self.diagram.canvas.selected,
            self.diagram.inside.is_empty(),
        ) {
            (Some(crate::canvas::Selection::Block(b)), true) => Some(b.clone()),
            _ => None,
        }
    }

    /// The definition of `block`, read again when the file changes.
    fn definition_of(&mut self, block: &str) -> Option<Value> {
        let live = self.session.as_ref()?;
        let m = live.model();
        if let Some((file, b, d)) = &self.definition {
            if *file == m.file && b == block {
                return Some(d.clone());
            }
        }
        let name = block.to_string();
        let d = live
            .call(move |s, _| simsandbox_session::definition::definition(s, &name))
            .ok()?
            .ok()?;
        self.definition = Some((m.file.clone(), block.to_string(), d.clone()));
        Some(d)
    }

    pub(super) fn definitions_tab(&mut self, ui: &mut egui::Ui) {
        let Some(block) = self.defined_block() else {
            ui.weak(
                "Select a block (on the diagram, the Overview, or by pressing on a picture) to see \
                 where it is defined",
            );
            return;
        };
        let Some(d) = self.definition_of(&block) else {
            ui.weak(format!("{block} is not in the running model"));
            return;
        };
        // Its interface in this model (ADR 0115), above its definition.
        if d["kind"] != "model" {
            ui.horizontal(|ui| self.interface_menus(ui, &block));
        }
        egui::ScrollArea::vertical()
            .id_salt("definitions")
            .show(ui, |ui| match d["kind"].as_str() {
                Some("equations") => self.equation_sheet(ui, &block, &d),
                Some("bodies") => self.bodies_definition(ui, &block, &d),
                Some("study") => self.study_definition(ui, &block),
                Some("model") => {
                    ui.heading(&block);
                    ui.label(format!(
                        "A use of {}: its parts are one level down, on the Overview.",
                        d["model"].as_str().unwrap_or("a model")
                    ));
                    if ui.button("Open on the Overview").clicked() {
                        self.overview_part = block.clone();
                        self.focus = Some(Focus::Pane(Pane::Overview));
                    }
                }
                _ => self.parameters_definition(ui, &block, &d),
            });
    }

    /// A value now, as the sheet shows it: a parameter's, else the signal's
    /// newest sample, else what the definition was read with.
    fn value_now(&self, block: &str, line: &Value) -> Option<f64> {
        let name = line["name"].as_str()?;
        let key = format!("{block}.{name}");
        let live = self.session.as_ref()?;
        let m = live.model();
        if let Some(r) = m.params.iter().find(|r| r.key == key) {
            return Some(r.value);
        }
        // An input: what feeds it.
        let signal = m
            .file
            .connections
            .iter()
            .find(|c| c.to == key)
            .map_or(key.clone(), |c| c.from.clone());
        let h = live.history();
        let recorded = simsandbox_views::Recorded::single(&h);
        let newest = recorded
            .resolve(&signal)
            .and_then(|(h, s)| h.values(s).last().copied());
        newest.or_else(|| line["value"].as_f64())
    }

    /// Typed equations as an equation sheet.
    fn equation_sheet(&mut self, ui: &mut egui::Ui, block: &str, d: &Value) {
        ui.horizontal(|ui| {
            ui.heading(block);
            ui.weak("typed equations");
            if ui
                .button("Edit text")
                .on_hover_text("Change the equations as text, in the equation editor")
                .clicked()
            {
                if let Some(live) = &self.session {
                    let m = live.model();
                    if let Some(b) = m.file.blocks.iter().find(|b| b.name == block) {
                        self.editor = Some(super::editors::Editor {
                            block: Some(block.to_string()),
                            text: b.equations.join("\n"),
                            error: None,
                        });
                    }
                }
            }
        });
        let lines: Vec<Value> = d["lines"].as_array().cloned().unwrap_or_default();
        egui::Grid::new(("equation sheet", block))
            .striped(true)
            .num_columns(3)
            .show(ui, |ui| {
                for l in &lines {
                    let text = l["text"].as_str().unwrap_or("");
                    let code = text.split('#').next().unwrap_or("").trim_end();
                    if l["what"] == "note" {
                        ui.label(
                            egui::RichText::new(text.trim_start_matches('#').trim()).italics(),
                        );
                        ui.label("");
                        ui.label("");
                        ui.end_row();
                        continue;
                    }
                    let shown = ui.monospace(code);
                    if let Some(note) = l["note"].as_str() {
                        shown.on_hover_text(note);
                    }
                    let unit = l["unit"].as_str().unwrap_or("");
                    match self.value_now(block, l) {
                        Some(v) => {
                            let v = simsandbox_session::diagram_paint::format_number(v);
                            ui.label(if unit.is_empty() {
                                v
                            } else {
                                format!("{v} {unit}")
                            });
                        }
                        None => {
                            ui.label("");
                        }
                    }
                    ui.weak(l["note"].as_str().unwrap_or(""));
                    ui.end_row();
                }
            });
    }

    /// A mechanism: its bodies as their table, beside the picture it offers.
    fn bodies_definition(&mut self, ui: &mut egui::Ui, block: &str, d: &Value) {
        ui.heading(block);
        let open = self
            .mech_open
            .as_ref()
            .filter(|(b, _)| b == block)
            .map(|(_, k)| *k);
        // Its sketch at the start pose (ADR 0116 point 3): a body pressed
        // opens its row of the table below. Without one (it does not
        // build), the picture it offers, and why.
        match serde_json::from_value::<Sketch>(d["sketch"].clone()) {
            Ok(sk) => {
                self.definition_picture = None;
                // A drag shown as it goes: the rows with it, drawn with the
                // values now but those the drag writes.
                let rows: Vec<serde_json::Map<String, Value>> =
                    serde_json::from_value(d["bodies"].clone()).unwrap_or_default();
                let values: HashMap<String, f64> = self
                    .session
                    .as_ref()
                    .map(|l| {
                        l.model()
                            .params
                            .iter()
                            .filter(|r| r.owner == block)
                            .map(|r| (r.name.clone(), r.value))
                            .collect()
                    })
                    .unwrap_or_default();
                let preview = |p: Pending| {
                    let mut r = rows.clone();
                    let written = match p {
                        Pending::Drag(h, to) => sk.drag(&mut r, h, to).ok()?.params,
                        Pending::Draw(d) => {
                            sk.draw(&mut r, &d).ok()?;
                            Vec::new()
                        }
                    };
                    simsandbox_session::definition::sketch(block, &r, |n| {
                        if written.iter().any(|p| p == n) {
                            None
                        } else {
                            values.get(n).copied()
                        }
                    })
                    .ok()
                };
                let mut drag = self
                    .sketch_drag
                    .take()
                    .filter(|(b, _)| b == block)
                    .map(|(_, d)| d);
                if self.sketcher.block != block {
                    self.sketcher = Sketcher {
                        block: block.to_string(),
                        ..Default::default()
                    };
                }
                // Its node's ports (ADR 0116 point 6): those shown are
                // tagged in the sketch, the selected body's listed below.
                let states = self
                    .session
                    .as_ref()
                    .map(|l| {
                        let m = l.model();
                        let d = simsandbox_session::diagram::Diagram::new(&m.file, &self.registry);
                        super::interface::port_states(&d, block)
                    })
                    .unwrap_or_default();
                let ports: Vec<Vec<drawing::BodyPort>> =
                    serde_json::from_value(d["ports"].clone()).unwrap_or_default();
                let tags = port_tags(&sk, &ports, &states);
                let method = self
                    .session
                    .as_ref()
                    .and_then(|l| {
                        let m = l.model();
                        let e = m.file.blocks.iter().find(|b| b.name == block)?;
                        Some(e.method.name.clone())
                    })
                    .unwrap_or_default();
                let tried = |rows: &[serde_json::Map<String, Value>]| {
                    simsandbox_session::definition::trial(block, rows, &method, |n| {
                        values.get(n).copied()
                    })
                };
                let removing = sketch_tools(ui, &mut self.sketcher, &sk, &rows, open);
                let act = sketch(ui, &sk, open, &mut drag, &mut self.sketcher, &tags, preview);
                self.sketch_drag = drag.map(|d| (block.to_string(), d));
                let act = match removing.or(act) {
                    Some(SketchAct::Delete(row)) => remove_or_ask(&mut self.sketcher, &rows, row),
                    a => a,
                };
                match act {
                    Some(SketchAct::Open(row)) => {
                        self.mech_open = Some((block.to_string(), row));
                    }
                    Some(SketchAct::Drew(draw)) => {
                        // The new body selected, at the row it goes to.
                        let mut r = rows.clone();
                        let row = sk.draw(&mut r, &draw).ok().map(|d| d.row);
                        self.sketcher.track = None;
                        self.edit_at(
                            Scope::Model,
                            Edit::SketchDraw {
                                block: block.to_string(),
                                draw,
                            },
                        );
                        self.mech_open = row.map(|k| (block.to_string(), k));
                    }
                    Some(SketchAct::Remove(row, children)) => {
                        self.sketcher.removing = None;
                        if let Some(body) = sk.bodies.get(row).map(|b| b.name.clone()) {
                            self.edit_at(
                                Scope::Model,
                                Edit::RemoveBody {
                                    block: block.to_string(),
                                    body,
                                    children,
                                },
                            );
                            self.mech_open = None;
                        }
                    }
                    Some(SketchAct::Drop(handle, to)) => {
                        self.edit_at(
                            Scope::Model,
                            Edit::SketchDrag {
                                block: block.to_string(),
                                handle,
                                to,
                            },
                        );
                    }
                    Some(SketchAct::Try) => match tried(&rows) {
                        Ok(t) => {
                            self.sketcher.note = t.stopped.map(|e| format!("Try stopped: {e}"));
                            self.sketcher.trial = Some(Playing {
                                start: ui.input(|i| i.time),
                                every: t.every,
                                frames: t.frames,
                            });
                        }
                        Err(e) => self.sketcher.note = Some(format!("Try: {e}")),
                    },
                    Some(SketchAct::Repeat(row, n)) => {
                        if let Some(body) = sk.bodies.get(row).map(|b| b.name.clone()) {
                            self.edit_at(
                                Scope::Model,
                                Edit::RepeatBody {
                                    block: block.to_string(),
                                    body,
                                    n,
                                },
                            );
                        }
                    }
                    Some(SketchAct::Delete(_)) | None => {}
                }
                // The selected body's ports and its joint's, each with
                // "On the node".
                if let Some(row) = open.filter(|r| *r < sk.bodies.len()) {
                    if let Some(e) = body_ports(ui, block, &sk, row, ports.get(row), &states) {
                        self.edit_at(Scope::Model, e);
                    }
                }
            }
            Err(_) => {
                if let Some(e) = d["sketch_error"].as_str() {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                }
                let picture = d["pictures"]
                    .as_array()
                    .and_then(|p| p.first())
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Some(p) = &picture {
                    self.definition_picture(ui, p);
                }
            }
        }
        // Its bodies and joints as a tree (ADR 0115 step 5), one selection
        // with the sketch and the table.
        if let Some(row) = bodies_graph(ui, &d["graph"], open) {
            self.mech_open = Some((block.to_string(), row));
        }
        let entry = self.session.as_ref().and_then(|l| {
            l.model()
                .file
                .blocks
                .iter()
                .find(|b| b.name == block)
                .cloned()
        });
        if let Some(b) = entry {
            for e in self.mechanism_section(ui, &b) {
                self.edit_at(Scope::Model, e);
            }
        }
    }

    /// The picture a block offers, drawn in a scene of its own.
    fn definition_picture(&mut self, ui: &mut egui::Ui, template: &str) {
        let Some(live) = &self.session else {
            return;
        };
        let history = live.history();
        let m = live.model();
        let available = m.available(&history);
        if self
            .definition_picture
            .as_ref()
            .is_none_or(|(t, _, _)| t != template)
        {
            let mut scene = simsandbox_file::SceneSettings {
                unit: Some(self.views.template_unit(template)),
                ..Default::default()
            };
            scene
                .layers
                .push(crate::scene_edit::picture_layer(&scene, template));
            let entry = simsandbox_file::ViewEntry {
                type_name: simsandbox_views::scene::SCENE.to_string(),
                scene,
                ..Default::default()
            };
            let drawn = simsandbox_file::templates::expand(&entry, &self.views.templates);
            match drawn.and_then(|drawn| Ok((self.views.state_for(&entry, &available)?, drawn))) {
                Ok((state, drawn)) => {
                    self.definition_picture = Some((template.to_string(), drawn, state));
                }
                Err(e) => {
                    ui.weak(format!("{template} cannot be drawn: {e}"));
                    return;
                }
            }
        }
        let Some(t) = self.views.registry.get(simsandbox_views::scene::SCENE) else {
            return;
        };
        let Some((_, _, state)) = self.definition_picture.as_mut() else {
            return;
        };
        let recorded = simsandbox_views::Recorded::single(&history);
        ui.allocate_ui(egui::vec2(ui.available_width(), 240.0), |ui| {
            ui.set_min_height(240.0);
            state.show(ui, t, recorded);
        });
    }

    /// A study: its design, as the Inspector edits it.
    fn study_definition(&mut self, ui: &mut egui::Ui, block: &str) {
        ui.horizontal(|ui| {
            ui.heading(block);
            if ui
                .button("Enter its model")
                .on_hover_text("Open the model it studies on the diagram (ADR 0070)")
                .clicked()
            {
                self.diagram.enter(vec![block.to_string()]);
                self.focus = Some(Focus::Pane(Pane::Diagram));
            }
        });
        let Some(live) = &self.session else {
            return;
        };
        let m = live.model();
        let Some(b) = m.file.blocks.iter().find(|b| b.name == block).cloned() else {
            return;
        };
        let keys = self.study_keys(&m.file, block);
        drop(m);
        for e in study_fields(ui, &b, &mut self.param_edits, &keys) {
            self.edit_at(Scope::Model, e);
        }
    }

    /// Any other block: its parameters, which the Inspector changes.
    fn parameters_definition(&mut self, ui: &mut egui::Ui, block: &str, d: &Value) {
        ui.heading(block);
        ui.weak(format!(
            "A {} block: defined by its parameters, changed in the Inspector",
            d["type"].as_str().unwrap_or("")
        ));
        egui::Grid::new(("definition params", block))
            .striped(true)
            .show(ui, |ui| {
                for p in d["params"].as_array().into_iter().flatten() {
                    ui.label(p["name"].as_str().unwrap_or(""));
                    let v = p["value"]
                        .as_f64()
                        .map(simsandbox_session::diagram_paint::format_number);
                    ui.label(format!(
                        "{} {}",
                        v.unwrap_or_default(),
                        p["unit"].as_str().unwrap_or("")
                    ));
                    ui.weak(p["role"].as_str().unwrap_or(""));
                    ui.end_row();
                }
            });
    }
}

/// The height of a mechanism's sketch, in points.
const SKETCH_HEIGHT: f32 = 300.0;

/// A tool of the sketcher (ADR 0116 point 5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(super) enum Tool {
    /// Press to select, drag handles and bodies.
    #[default]
    Select,
    /// Draw a body of this shape.
    Shape(drawing::Tool),
    /// Draw a track, then a body on it.
    Track,
}

/// The tools, their names and what they do.
const TOOLS: [(Tool, &str, &str); 5] = [
    (Tool::Select, "Select", "Press a body to select it; drag its handles, or the body to move its start"),
    (
        Tool::Shape(drawing::Tool::Rod),
        "Rod",
        "Drag from a body or the ground to its far end: it turns where the drag starts (Shift slides, Alt welds)",
    ),
    (
        Tool::Shape(drawing::Tool::Box),
        "Box",
        "Drag from its centre, on a body or the ground, to a corner: it turns there (Shift slides, Alt welds)",
    ),
    (
        Tool::Shape(drawing::Tool::Disc),
        "Disc",
        "Drag from its centre, on a body or the ground, to its rim: it turns there (Shift slides, Alt welds)",
    ),
    (
        Tool::Track,
        "Track",
        "Draw a track on a body or the ground, then a body on it: it slides along the track, stopping at its ends",
    ),
];

/// The sketcher's state between frames, for one block.
#[derive(Clone, Debug, Default)]
pub(super) struct Sketcher {
    pub block: String,
    pub tool: Tool,
    /// The shape last drawn, the tool a drawn track hands on to.
    pub last: Option<drawing::Tool>,
    /// A track drawn, waiting for the body drawn on it.
    pub track: Option<[[f64; 2]; 2]>,
    /// A drawing under way: from, to (world).
    pub drawing: Option<([f64; 2], [f64; 2])>,
    /// A body with children asked to be removed: its row.
    pub removing: Option<usize>,
    /// Try playing (ADR 0116 point 7).
    pub trial: Option<Playing>,
    /// How many copies Repeat makes.
    pub repeat: usize,
    /// What the last Try or Repeat said, when it went wrong.
    pub note: Option<String>,
}

/// A Try being played: when it started (the ui's clock, s), the time
/// between frames and the bodies' poses in each.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Playing {
    pub start: f64,
    pub every: f64,
    pub frames: Vec<Vec<[f64; 3]>>,
}

/// What a sketch shows while a gesture goes on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pending {
    Drag(Handle, [f64; 2]),
    Draw(Draw),
}

/// The tools above a mechanism's sketch, a line saying what to do, and
/// removing the selected body (asking first when bodies hang from it).
fn sketch_tools(
    ui: &mut egui::Ui,
    st: &mut Sketcher,
    sk: &Sketch,
    rows: &[serde_json::Map<String, Value>],
    open: Option<usize>,
) -> Option<SketchAct> {
    let mut act = None;
    ui.horizontal(|ui| {
        for (tool, name, tip) in TOOLS {
            if ui
                .selectable_label(st.tool == tool, name)
                .on_hover_text(tip)
                .clicked()
            {
                st.tool = tool;
                st.track = None;
            }
        }
        if let Some(row) = open.filter(|r| *r < sk.bodies.len()) {
            ui.separator();
            if ui
                .button("Remove")
                .on_hover_text(format!("Remove {} (Delete)", sk.bodies[row].name))
                .clicked()
            {
                act = remove_or_ask(st, rows, row);
            }
            ui.add(
                egui::DragValue::new(&mut st.repeat)
                    .range(1..=drawing::MOST_REPEATS)
                    .prefix("×"),
            );
            st.repeat = st.repeat.max(1);
            if ui
                .button("Repeat")
                .on_hover_text(format!(
                    "Copy {} {} times, each hanging from the one before: rods make a chain",
                    sk.bodies[row].name, st.repeat
                ))
                .clicked()
            {
                act = Some(SketchAct::Repeat(row, st.repeat));
            }
        }
        ui.separator();
        if st.trial.is_some() {
            if ui.button("Stop").clicked() {
                st.trial = None;
            }
        } else if !sk.bodies.is_empty()
            && ui
                .button("Try")
                .on_hover_text(format!(
                    "Run it alone for {} s under gravity, its inputs at their defaults, then back to the start: the model's run is not touched",
                    simsandbox_session::definition::TRY_SECONDS
                ))
                .clicked()
        {
            act = Some(SketchAct::Try);
        }
    });
    if let Some(n) = &st.note {
        ui.colored_label(ui.visuals().warn_fg_color, n);
    }
    let hint = match (st.tool, st.track) {
        (_, Some(_)) => "Now draw a body on the track (Esc to drop it)",
        (Tool::Track, None) => "Drag along where the track goes, on a body or the ground",
        (Tool::Shape(_), None) => {
            "Drag from a body or the ground; Shift: it slides, Alt: welded; Ctrl snaps"
        }
        (Tool::Select, None) if sk.bodies.is_empty() => {
            "No bodies yet: pick Rod, Box, Disc or Track and draw one"
        }
        (Tool::Select, None) => "",
    };
    if !hint.is_empty() {
        ui.weak(hint);
    }
    if let Some(row) = st.removing.filter(|r| *r < sk.bodies.len()) {
        ui.horizontal(|ui| {
            ui.label(format!("Bodies hang from {}:", sk.bodies[row].name));
            if ui.button("Remove them too").clicked() {
                act = Some(SketchAct::Remove(row, true));
            }
            if ui
                .button("Keep them")
                .on_hover_text("They hang from its parent instead")
                .clicked()
            {
                act = Some(SketchAct::Remove(row, false));
            }
            if ui.button("Cancel").clicked() {
                st.removing = None;
            }
        });
    }
    act
}

/// Remove the body in `row`, or ask first when bodies hang from it.
fn remove_or_ask(
    st: &mut Sketcher,
    rows: &[serde_json::Map<String, Value>],
    row: usize,
) -> Option<SketchAct> {
    if drawing::has_children(rows, row) {
        st.removing = Some(row);
        None
    } else {
        Some(SketchAct::Remove(row, false))
    }
}

/// A handle of a mechanism's sketch being dragged, and where to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SketchDrag {
    pub handle: Handle,
    pub to: [f64; 2],
}

/// What a person did in a sketch.
#[derive(Clone, Copy, Debug, PartialEq)]
enum SketchAct {
    /// Pressed a body, or started dragging one: open its row.
    Open(usize),
    /// Let go of a handle dragged to a point in the world.
    Drop(Handle, [f64; 2]),
    /// Drew a body (ADR 0116 point 5).
    Drew(Draw),
    /// Remove the body in a row, with its children or not.
    Remove(usize, bool),
    /// Delete pressed on the selected body: remove it, or ask.
    Delete(usize),
    /// Try the mechanism alone (ADR 0116 point 7).
    Try,
    /// Repeat the body in a row n times.
    Repeat(usize, usize),
}

/// How near a handle a press must be, in points.
const GRAB: f64 = 7.0;

/// A mechanism's sketch (ADR 0116 points 3 and 4), the body whose row is
/// `open` marked with its handles. A press opens a body's row; a drag
/// moves the selected body's handle, or a body itself, shown as
/// `preview` draws it, and Ctrl snaps it to points and the grid.
fn sketch(
    ui: &mut egui::Ui,
    sk: &Sketch,
    open: Option<usize>,
    drag: &mut Option<SketchDrag>,
    st: &mut Sketcher,
    tags: &[([f64; 2], String)],
    preview: impl Fn(Pending) -> Option<Sketch>,
) -> Option<SketchAct> {
    let size = egui::vec2(ui.available_width(), SKETCH_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let fit = Fit::new(sk, rect);
    // Try playing (ADR 0116 point 7): the bodies where the trial has them,
    // nothing to press, then back to the start.
    if let Some(t) = &st.trial {
        let elapsed = ui.input(|i| i.time) - t.start;
        let k = (elapsed / t.every).max(0.0) as usize;
        if let Some(poses) = t.frames.get(k) {
            let painter = ui.painter_at(rect);
            let moved = sk.moved(poses);
            simsandbox_session::sketch_paint::paint(
                &painter,
                ui.visuals(),
                rect,
                &moved,
                &fit,
                None,
            );
            painter.text(
                rect.left_top() + egui::vec2(8.0, 8.0),
                egui::Align2::LEFT_TOP,
                format!("Try: t = {:.2} s", k as f64 * t.every),
                egui::FontId::proportional(13.0),
                ui.visuals().text_color(),
            );
            ui.ctx().request_repaint();
            return None;
        }
        st.trial = None;
    }
    let tolerance = GRAB / fit.scale as f64;
    let world = |p: egui::Pos2| fit.to_world(p);
    let mods = ui.input(|i| i.modifiers);
    let snap = |q: [f64; 2]| {
        if mods.command || mods.ctrl {
            sk.snap(
                q,
                Handle::Pin { row: usize::MAX },
                fit.grid_step(),
                tolerance,
            )
        } else {
            q
        }
    };
    let mut act = None;
    if response.hovered() {
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            st.track = None;
            st.drawing = None;
            st.tool = Tool::Select;
        }
        if let Some(row) = open.filter(|_| ui.input(|i| i.key_pressed(egui::Key::Delete))) {
            act = Some(SketchAct::Delete(row));
        }
    }
    // Drawing (ADR 0116 point 5): a drag with a shape or the track tool.
    if st.tool != Tool::Select {
        if response.drag_started() {
            let press = ui
                .input(|i| i.pointer.press_origin())
                .or(response.interact_pointer_pos())
                .map(|p| snap(world(p)));
            st.drawing = press.map(|q| (q, q));
        }
        if let (Some((_, to)), Some(p)) = (st.drawing.as_mut(), response.interact_pointer_pos()) {
            *to = snap(world(p));
        }
    }
    let join = match st.track {
        Some(t) => Join::Slide { track: Some(t) },
        None if mods.shift => Join::Slide { track: None },
        None if mods.alt => Join::Weld,
        None => Join::Pin,
    };
    let drawn = match (st.tool, st.drawing) {
        (Tool::Shape(tool), Some((from, to))) => Some(Draw {
            tool,
            from,
            to,
            join,
            tolerance,
        }),
        _ => None,
    };
    if st.tool != Tool::Select && response.drag_stopped() {
        if let Some((from, to)) = st.drawing.take() {
            match (st.tool, drawn) {
                (Tool::Track, _) if from != to => {
                    st.track = Some([from, to]);
                    st.tool = Tool::Shape(st.last.unwrap_or(drawing::Tool::Box));
                }
                (Tool::Shape(tool), Some(d)) => {
                    st.last = Some(tool);
                    act = Some(SketchAct::Drew(d));
                }
                _ => {}
            }
        }
    }
    if st.tool == Tool::Select && response.drag_started() {
        // Where the press began: a drag starts once the pointer has moved.
        let press = ui
            .input(|i| i.pointer.press_origin())
            .or(response.interact_pointer_pos())
            .map(world);
        *drag = press.and_then(|q| {
            let handle = sk.grab(q, tolerance, open)?;
            Some(SketchDrag { handle, to: q })
        });
        if let Some(d) = drag.filter(|d| Some(d.handle.row()) != open) {
            act = Some(SketchAct::Open(d.handle.row()));
        }
    }
    if let Some(d) = drag.as_mut() {
        if let Some(p) = response.interact_pointer_pos() {
            let mut to = world(p);
            if ui.input(|i| i.modifiers.command || i.modifiers.ctrl) {
                to = sk.snap(to, d.handle, fit.grid_step(), tolerance);
            }
            d.to = to;
        }
    }
    if response.drag_stopped() {
        if let Some(d) = drag.take() {
            act = Some(SketchAct::Drop(d.handle, d.to));
        }
    }
    // What a hover would grab.
    let hovered = response
        .hover_pos()
        .filter(|_| drag.is_none() && st.tool == Tool::Select)
        .and_then(|p| sk.grab(world(p), tolerance, open));
    match (drag.as_ref(), hovered) {
        (Some(_), _) => {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        (None, Some(Handle::Body { row, .. })) => {
            response
                .clone()
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(format!(
                    "{}: press to open, drag to move its start",
                    sk.bodies[row].name
                ));
        }
        (None, Some(h)) => {
            response
                .clone()
                .on_hover_cursor(egui::CursorIcon::Grab)
                .on_hover_text(handle_tip(sk, h));
        }
        (None, None) => {}
    }
    let shown = match (drag.as_ref(), drawn.filter(|_| st.drawing.is_some())) {
        (Some(d), _) => preview(Pending::Drag(d.handle, d.to)),
        (None, Some(d)) => preview(Pending::Draw(d)),
        _ => None,
    };
    let shown = shown.as_ref().unwrap_or(sk);
    let selected = drag.map(|d| d.handle.row()).or(open);
    let painter = ui.painter_at(rect);
    simsandbox_session::sketch_paint::paint(&painter, ui.visuals(), rect, shown, &fit, selected);
    // A track waiting for its body, a track or a refused body being
    // drawn: a line where it goes.
    let accent = ui.visuals().selection.stroke.color;
    let line = |[a, b]: [[f64; 2]; 2]| {
        painter.add(egui::Shape::dashed_line(
            &[fit.to_screen(a), fit.to_screen(b)],
            egui::Stroke::new(2.0, accent),
            6.0,
            4.0,
        ));
    };
    if let Some(t) = st.track {
        line(t);
    }
    if let Some((from, to)) = st.drawing {
        let refused = drawn.is_some_and(|d| preview(Pending::Draw(d)).is_none());
        if st.tool == Tool::Track || refused {
            line([from, to]);
        }
    }
    if let Some(row) = selected.filter(|_| st.drawing.is_none()) {
        let hot = drag.map(|d| d.handle).or(hovered);
        simsandbox_session::sketch_paint::paint_handles(
            &painter,
            ui.visuals(),
            shown,
            &fit,
            row,
            hot,
        );
    }
    // The ports shown on the node, tagged where they belong (ADR 0116
    // point 6).
    if drag.is_none() && st.drawing.is_none() {
        // Tags at one place stack downwards rather than overlap.
        let mut placed: Vec<egui::Rect> = Vec::new();
        for (at, text) in tags {
            let galley = painter.layout_no_wrap(
                text.clone(),
                egui::FontId::proportional(11.0),
                ui.visuals().strong_text_color(),
            );
            let mut p = fit.to_screen(*at) + egui::vec2(10.0, 8.0);
            let mut r = egui::Rect::from_min_size(p, galley.size()).expand(2.0);
            while placed.iter().any(|q| q.intersects(r)) {
                let dy = r.height() + 2.0;
                p.y += dy;
                r = r.translate(egui::vec2(0.0, dy));
            }
            placed.push(r);
            painter.rect_filled(r, 3.0, ui.visuals().extreme_bg_color);
            painter.rect_stroke(
                r,
                3.0,
                egui::Stroke::new(1.0, ui.visuals().weak_text_color()),
                egui::StrokeKind::Middle,
            );
            painter.galley(p, galley, ui.visuals().strong_text_color());
        }
    }
    if response.clicked() && st.tool == Tool::Select {
        let row = response
            .interact_pointer_pos()
            .and_then(|p| sk.body_at(world(p), tolerance));
        if let Some(row) = row {
            act = Some(SketchAct::Open(row));
        }
    }
    act
}

/// What dragging a handle changes, for its tip.
fn handle_tip(sk: &Sketch, h: Handle) -> String {
    let body = &sk.bodies[h.row()].name;
    let joint = &sk.joints[h.row()].name;
    match h {
        Handle::Pin { .. } => format!("{joint}: drag to move where it joins its parent (at)"),
        Handle::Track { .. } => format!("{joint}: drag to turn its track (turn)"),
        Handle::End { .. } => format!("{body}: drag to move its end (end)"),
        Handle::Corner { .. } => format!("{body}: drag to resize it (size)"),
        Handle::Rim { .. } => format!("{body}: drag to resize it (radius)"),
        Handle::Lower { .. } => format!("{joint}: drag to move its lower stop (limits)"),
        Handle::Upper { .. } => format!("{joint}: drag to move its upper stop (limits)"),
        Handle::Body { .. } => format!("{body}: drag to move its start"),
    }
}

/// A mechanism's bodies and joints drawn as a tree from the ground, from
/// `definition`'s `graph`: each body a box (the one whose row is open
/// outlined), each joint a line from parent to body labelled with its name
/// and kind. The row of a body pressed, if one was.
fn bodies_graph(ui: &mut egui::Ui, graph: &Value, open: Option<usize>) -> Option<usize> {
    let nodes = graph["nodes"].as_array()?;
    let (w, h, gx, gy) = (118.0_f32, 34.0_f32, 74.0_f32, 12.0_f32);
    let depth = |n: &Value| n["depth"].as_u64().unwrap_or(0) as f32;
    let slot = |n: &Value| n["slot"].as_u64().unwrap_or(0) as f32;
    let rows = nodes
        .iter()
        .map(|n| slot(n) as usize + 1)
        .max()
        .unwrap_or(1) as f32;
    let (rect, response) = ui.allocate_exact_size(
        // Room above the first row for the joints' labels.
        egui::vec2(ui.available_width(), rows * (h + gy) + gy + 14.0),
        egui::Sense::click(),
    );
    let painter = ui.painter_at(rect);
    let at = |n: &Value| {
        egui::Rect::from_min_size(
            rect.min
                + egui::vec2(
                    6.0 + depth(n) * (w + gx),
                    14.0 + gy / 2.0 + slot(n) * (h + gy),
                ),
            egui::vec2(w, h),
        )
    };
    let find = |name: &str| nodes.iter().find(|n| n["name"] == name);
    let visuals = ui.visuals().clone();
    let line = egui::Stroke::new(1.5, visuals.widgets.inactive.fg_stroke.color);
    for e in graph["edges"].as_array().into_iter().flatten() {
        let (Some(a), Some(b)) = (
            e["from"].as_str().and_then(find),
            e["to"].as_str().and_then(find),
        ) else {
            continue;
        };
        let (p, q) = (at(a).right_center(), at(b).left_center());
        painter.line_segment([p, q], line);
        painter.text(
            p.lerp(q, 0.5) - egui::vec2(0.0, 7.0),
            egui::Align2::CENTER_BOTTOM,
            format!(
                "{} · {}",
                e["joint"].as_str().unwrap_or(""),
                e["kind"].as_str().unwrap_or("")
            ),
            egui::FontId::proportional(10.5),
            visuals.weak_text_color(),
        );
    }
    let mut pressed = None;
    for n in nodes {
        let r = at(n);
        let row = n["row"].as_u64().map(|k| k as usize);
        let fill = if row.is_none() {
            visuals.extreme_bg_color
        } else {
            visuals.widgets.inactive.bg_fill
        };
        painter.rect_filled(r, egui::CornerRadius::same(5), fill);
        let stroke = if row.is_some() && row == open {
            egui::Stroke::new(2.0, visuals.selection.stroke.color)
        } else {
            visuals.window_stroke
        };
        painter.rect_stroke(
            r,
            egui::CornerRadius::same(5),
            stroke,
            egui::StrokeKind::Inside,
        );
        let name = n["name"].as_str().unwrap_or("");
        let label = match n["mass"].as_f64() {
            Some(m) => format!(
                "{name}  {} kg",
                simsandbox_session::diagram_paint::format_number(m)
            ),
            None => name.to_string(),
        };
        painter.text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(12.0),
            visuals.text_color(),
        );
        if let (Some(p), Some(row)) = (response.interact_pointer_pos(), row) {
            if response.clicked() && r.contains(p) {
                pressed = Some(row);
            }
        }
    }
    response.on_hover_text(
        "The bodies, each hanging from its parent by its joint: press one to open its row",
    );
    pressed
}

/// The tags of the ports a node shows, at what they belong to: a joint's
/// at its pin, a body's at its centre of mass, each named (`hinge: angle`),
/// as a slider and the joint on its body often share a point. The pose rows
/// are every body's: not tagged.
fn port_tags(
    sk: &Sketch,
    ports: &[Vec<drawing::BodyPort>],
    states: &[super::interface::PortState],
) -> Vec<([f64; 2], String)> {
    let on = |name: &str| states.iter().any(|s| s.name == name && s.on);
    let mut out = Vec::new();
    for (k, list) in ports.iter().enumerate() {
        let (Some(b), Some(j)) = (sk.bodies.get(k), sk.joints.get(k)) else {
            continue;
        };
        for joint in [true, false] {
            let prefix = if joint { &j.name } else { &b.name };
            let words: Vec<&str> = list
                .iter()
                .filter(|p| p.joint == joint && p.names.len() == 1 && on(&p.names[0]))
                .map(|p| {
                    let n = p.names[0].as_str();
                    n.strip_prefix(prefix.as_str())
                        .and_then(|r| r.strip_prefix('_'))
                        .unwrap_or(n)
                })
                .collect();
            if !words.is_empty() {
                let at = if joint { j.at } else { b.centre };
                out.push((at, format!("{prefix}: {}", words.join(" · "))));
            }
        }
    }
    out
}

/// The ports of the body in `row` and its joint, each with "On the node"
/// (ADR 0116 point 6): the edit a change makes.
fn body_ports(
    ui: &mut egui::Ui,
    block: &str,
    sk: &Sketch,
    row: usize,
    ports: Option<&Vec<drawing::BodyPort>>,
    states: &[super::interface::PortState],
) -> Option<Edit> {
    let ports = ports?;
    let mut edit = None;
    let (b, j) = (&sk.bodies[row].name, &sk.joints[row].name);
    egui::CollapsingHeader::new(format!("Ports of {b} and {j}"))
        .id_salt(("body ports", block, row))
        .default_open(true)
        .show(ui, |ui| {
            egui::Grid::new(("body ports grid", block, row))
                .num_columns(3)
                .show(ui, |ui| {
                    for p in ports {
                        let mine: Vec<&super::interface::PortState> = states
                            .iter()
                            .filter(|s| p.names.contains(&s.name))
                            .collect();
                        let wired = mine.iter().any(|s| s.wired);
                        let mut now = !mine.is_empty() && mine.iter().all(|s| s.on);
                        let name = if p.names.len() == 1 {
                            p.names[0].clone()
                        } else {
                            format!("{} (rows)", p.names[..3].join(", ") + ", …")
                        };
                        ui.label(format!("{} {name}", if p.input { "in" } else { "out" }));
                        ui.weak(&p.what);
                        let r = ui
                            .add_enabled(!wired, egui::Checkbox::new(&mut now, "On the node"))
                            .on_disabled_hover_text("Wired: shown while the wire is there");
                        if r.changed() {
                            let changes: Vec<(&str, bool)> =
                                p.names.iter().map(|n| (n.as_str(), now)).collect();
                            edit = Some(super::interface::show_edit(block, states, &changes));
                        }
                        ui.end_row();
                    }
                });
        });
    edit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressing_a_body_in_the_tree_gives_its_row() {
        let rows: Vec<serde_json::Map<String, Value>> = serde_json::from_value(serde_json::json!([
            {"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1},
            {"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute", "mass": 0.1}
        ]))
        .unwrap();
        let graph = simsandbox_session::definition::bodies_graph(&rows);
        let ctx = egui::Context::default();
        let mut origin = egui::Pos2::ZERO;
        let frame = |events: Vec<egui::Event>, origin: &mut egui::Pos2| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 400.0),
                )),
                events,
                ..Default::default()
            };
            let mut pressed = None;
            let mut out = ctx.run_ui(input, |ui| {
                *origin = ui.next_widget_position();
                pressed = bodies_graph(ui, &graph, None);
            });
            out.textures_delta.clear();
            pressed
        };
        frame(vec![], &mut origin);
        // The pole: depth 2, the first of its depth.
        let at = origin + egui::vec2(6.0 + 2.0 * (118.0 + 74.0) + 59.0, 14.0 + 6.0 + 17.0);
        let press = |down: bool| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: down,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(at)], &mut origin);
        frame(vec![press(true)], &mut origin);
        assert_eq!(frame(vec![press(false)], &mut origin), Some(1));
    }

    /// The cart-pole's sketch in a window, driven by pointer events: each
    /// frame's act, with the open row and the drag kept between frames.
    struct Harness {
        sk: Sketch,
        ctx: egui::Context,
        rect: egui::Rect,
        open: Option<usize>,
        drag: Option<SketchDrag>,
        st: Sketcher,
    }

    impl Harness {
        fn new() -> Self {
            let rows: Vec<serde_json::Map<String, Value>> =
                serde_json::from_value(serde_json::json!([
                    {"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic",
                     "mass": 1, "shape": "box", "size": [0.4, 0.2]},
                    {"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute",
                     "mass": 0.1, "centre": [0, 0.5], "inertia": 0.01, "shape": "rod"}
                ]))
                .unwrap();
            let sk = simsandbox_session::definition::sketch("cp", &rows, |_| None).unwrap();
            let mut h = Harness {
                sk,
                ctx: egui::Context::default(),
                rect: egui::Rect::NOTHING,
                open: None,
                drag: None,
                st: Sketcher::default(),
            };
            h.frame(vec![], Default::default());
            h
        }

        fn frame(
            &mut self,
            mut events: Vec<egui::Event>,
            modifiers: egui::Modifiers,
        ) -> Option<SketchAct> {
            events.insert(0, egui::Event::ModifiersChanged(modifiers));
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 400.0),
                )),
                events,
                ..Default::default()
            };
            let mut act = None;
            let (sk, open, drag, rect, st) = (
                &self.sk,
                self.open,
                &mut self.drag,
                &mut self.rect,
                &mut self.st,
            );
            let mut out = self.ctx.run_ui(input, |ui| {
                *rect = egui::Rect::from_min_size(
                    ui.next_widget_position(),
                    egui::vec2(ui.available_width(), SKETCH_HEIGHT),
                );
                act = sketch(ui, sk, open, drag, st, &[], |_| None);
            });
            out.textures_delta.clear();
            if let Some(SketchAct::Open(row)) = act {
                self.open = Some(row);
            }
            act
        }

        fn at(&self, world: [f64; 2]) -> egui::Pos2 {
            Fit::new(&self.sk, self.rect).to_screen(world)
        }

        fn button(at: egui::Pos2, down: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: Default::default(),
            }
        }

        fn press(&mut self, world: [f64; 2]) -> Option<SketchAct> {
            let at = self.at(world);
            let none = Default::default();
            self.frame(vec![egui::Event::PointerMoved(at)], none);
            self.frame(vec![Self::button(at, true)], none);
            self.frame(vec![Self::button(at, false)], none)
        }

        /// A drag from one world point to another; every act on the way.
        fn drag(
            &mut self,
            from: [f64; 2],
            to: [f64; 2],
            modifiers: egui::Modifiers,
        ) -> Vec<SketchAct> {
            let (a, b) = (self.at(from), self.at(to));
            let mut acts = Vec::new();
            let mut step = |h: &mut Self, e: Vec<egui::Event>| acts.extend(h.frame(e, modifiers));
            step(self, vec![egui::Event::PointerMoved(a)]);
            step(self, vec![Self::button(a, true)]);
            for k in 1..=10 {
                let p = a + (b - a) * (k as f32 / 10.0);
                step(self, vec![egui::Event::PointerMoved(p)]);
            }
            step(self, vec![Self::button(b, false)]);
            step(self, vec![]);
            acts
        }
    }

    #[test]
    fn drawing_a_rod_from_the_cart_draws_it_turning_there() {
        // ADR 0116 point 5: the rod tool, a drag from the cart's corner.
        let mut h = Harness::new();
        h.st.tool = Tool::Shape(drawing::Tool::Rod);
        let acts = h.drag([0.15, 0.05], [0.5, -0.3], Default::default());
        let Some(SketchAct::Drew(d)) = acts.last().copied() else {
            panic!("{acts:?}");
        };
        assert_eq!((d.tool, d.join), (drawing::Tool::Rod, Join::Pin));
        for (a, b) in [(d.from, [0.15, 0.05]), (d.to, [0.5, -0.3])] {
            assert!(
                (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01,
                "{a:?}"
            );
        }
        // No row was opened on the way.
        assert!(!acts.iter().any(|a| matches!(a, SketchAct::Open(_))));
        // Shift slides, Alt welds.
        let acts = h.drag([0.15, 0.05], [0.5, -0.3], egui::Modifiers::SHIFT);
        assert!(matches!(
            acts.last(),
            Some(SketchAct::Drew(Draw {
                join: Join::Slide { track: None },
                ..
            }))
        ));
        let acts = h.drag([0.15, 0.05], [0.5, -0.3], egui::Modifiers::ALT);
        assert!(matches!(
            acts.last(),
            Some(SketchAct::Drew(Draw {
                join: Join::Weld,
                ..
            }))
        ));
    }

    #[test]
    fn a_track_then_a_body_draws_a_slider_on_the_track() {
        let mut h = Harness::new();
        h.st.tool = Tool::Track;
        let acts = h.drag([-1.0, 0.8], [1.0, 0.8], Default::default());
        assert!(acts.is_empty(), "{acts:?}");
        // The track waits; the tool turns to a shape (a box, none drawn
        // yet).
        let [a, b] = h.st.track.unwrap();
        assert!((a[0] + 1.0).abs() < 0.01 && (b[1] - 0.8).abs() < 0.01);
        assert_eq!(h.st.tool, Tool::Shape(drawing::Tool::Box));
        let acts = h.drag([0.3, 0.8], [0.4, 0.85], Default::default());
        let Some(SketchAct::Drew(d)) = acts.last().copied() else {
            panic!("{acts:?}");
        };
        assert_eq!(
            d.join,
            Join::Slide {
                track: Some([a, b])
            }
        );
        // Escape over the sketch drops a waiting track and the tool.
        h.st.track = Some([a, b]);
        let at = h.at([0.0, 0.0]);
        h.frame(vec![egui::Event::PointerMoved(at)], Default::default());
        h.frame(
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            Default::default(),
        );
        assert_eq!((h.st.track, h.st.tool), (None, Tool::Select));
    }

    #[test]
    fn delete_on_the_sketch_removes_the_selected_body_or_asks() {
        let mut h = Harness::new();
        h.open = Some(0);
        let at = h.at([0.0, -0.05]);
        h.frame(vec![egui::Event::PointerMoved(at)], Default::default());
        let act = h.frame(
            vec![egui::Event::Key {
                key: egui::Key::Delete,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            Default::default(),
        );
        assert_eq!(act, Some(SketchAct::Delete(0)));
        // The cart has the pole hanging from it: asked; the pole is not.
        let rows: Vec<serde_json::Map<String, Value>> = serde_json::from_value(serde_json::json!([
            {"name": "cart", "parent": "ground"}, {"name": "pole", "parent": "cart"}
        ]))
        .unwrap();
        let mut st = Sketcher::default();
        assert_eq!(remove_or_ask(&mut st, &rows, 0), None);
        assert_eq!(st.removing, Some(0));
        assert_eq!(
            remove_or_ask(&mut st, &rows, 1),
            Some(SketchAct::Remove(1, false))
        );
    }

    #[test]
    fn try_plays_then_returns_to_the_start() {
        // ADR 0116 point 7: while playing nothing is pressed; once its
        // frames are done it ends.
        let mut h = Harness::new();
        let poses = vec![[1.0, 0.0, 0.0], [1.0, 0.0, 0.5]];
        h.st.trial = Some(Playing {
            start: 0.0,
            every: 1e9,
            frames: vec![poses.clone()],
        });
        assert_eq!(h.press([0.15, -0.05]), None);
        assert!(h.st.trial.is_some());
        h.st.trial = Some(Playing {
            start: -1e9,
            every: 1.0,
            frames: vec![poses],
        });
        h.frame(vec![], Default::default());
        assert!(h.st.trial.is_none());
        assert_eq!(h.press([0.15, -0.05]), Some(SketchAct::Open(0)));
    }

    #[test]
    fn shown_ports_are_tagged_where_they_belong() {
        use super::super::interface::PortState;
        let h = Harness::new();
        let port = |name: &str, joint: bool| drawing::BodyPort {
            names: vec![name.into()],
            input: false,
            joint,
            what: String::new(),
        };
        let ports = vec![
            vec![
                port("slider_position", true),
                port("slider_speed", true),
                port("cart_fx", false),
            ],
            vec![port("hinge_angle", true)],
        ];
        let state = |name: &str, on: bool| PortState {
            name: name.into(),
            input: false,
            on,
            wired: false,
        };
        let states = [
            state("slider_position", true),
            state("slider_speed", true),
            state("cart_fx", true),
            state("hinge_angle", false),
        ];
        let tags = port_tags(&h.sk, &ports, &states);
        assert_eq!(
            tags,
            [
                (h.sk.joints[0].at, "slider: position · speed".to_string()),
                (h.sk.bodies[0].centre, "cart: fx".to_string()),
            ]
        );
        // Showing hinge_angle: what was shown stays, wired ports are not
        // listed.
        let e = super::super::interface::show_edit("cp", &states, &[("hinge_angle", true)]);
        let Edit::ShowPorts { ports, .. } = e else {
            panic!("{e:?}");
        };
        assert_eq!(
            ports,
            ["slider_position", "slider_speed", "cart_fx", "hinge_angle"]
        );
    }

    #[test]
    fn pressing_a_body_in_the_sketch_gives_its_row() {
        // ADR 0116 point 3: one selection with the table and the tree.
        let mut h = Harness::new();
        let pole = h.sk.bodies[1].centre;
        assert_eq!(h.press(pole), Some(SketchAct::Open(1)));
        assert_eq!(h.press([0.15, -0.05]), Some(SketchAct::Open(0)));
        assert_eq!(h.press([0.6, 0.9]), None);
    }

    #[test]
    fn dragging_a_handle_of_the_selected_body_drops_it_where_let_go() {
        // ADR 0116 point 4: the pole selected, its end dragged up.
        let mut h = Harness::new();
        h.open = Some(1);
        let end =
            h.sk.handles
                .iter()
                .find(|x| x.handle == Handle::End { row: 1 })
                .unwrap()
                .at;
        let to = [end[0], end[1] + 0.2];
        let acts = h.drag(end, to, Default::default());
        let Some(SketchAct::Drop(Handle::End { row: 1 }, at)) = acts.last().copied() else {
            panic!("{acts:?}");
        };
        assert!(
            (at[0] - to[0]).abs() < 0.01 && (at[1] - to[1]).abs() < 0.01,
            "{at:?}"
        );
        assert!(h.drag.is_none());
        // With Ctrl, onto the grid.
        let acts = h.drag(end, [0.031, 1.212], egui::Modifiers::CTRL);
        let Some(SketchAct::Drop(_, at)) = acts.last().copied() else {
            panic!("{acts:?}");
        };
        let step = Fit::new(&h.sk, h.rect).grid_step();
        for v in at {
            assert!(
                ((v / step).round() * step - v).abs() < 1e-9,
                "{at:?} on {step}"
            );
        }
    }

    #[test]
    fn dragging_a_body_selects_it_and_moves_its_start() {
        let mut h = Harness::new();
        let acts = h.drag([0.15, -0.05], [0.45, -0.05], Default::default());
        assert_eq!(acts.first(), Some(&SketchAct::Open(0)));
        let Some(SketchAct::Drop(Handle::Body { row: 0, from }, to)) = acts.last().copied() else {
            panic!("{acts:?}");
        };
        assert!((to[0] - from[0] - 0.3).abs() < 0.01, "{from:?} {to:?}");
        assert_eq!(h.open, Some(0));
    }
}

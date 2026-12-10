//! The Definitions pane (ADR 0108 point 1): the selected block where it is
//! defined, edited there. Typed equations as an equation sheet, each line
//! with what it declares, its unit and its value now, the text one click
//! away; a mechanism as its sketch at the start pose, its tree and table;
//! a study's design; a used model's own level on the Overview; any other
//! block's parameters. The JSON is `simsandbox_session::definition`, as
//! `explain --definition` prints it.

use super::*;
use serde_json::Value;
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
                let preview = |h: Handle, to: [f64; 2]| {
                    let mut r = rows.clone();
                    let dragged = sk.drag(&mut r, h, to).ok()?;
                    simsandbox_session::definition::sketch(block, &r, |n| {
                        if dragged.params.iter().any(|p| p == n) {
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
                let act = sketch(ui, &sk, open, &mut drag, preview);
                self.sketch_drag = drag.map(|d| (block.to_string(), d));
                match act {
                    Some(SketchAct::Open(row)) => {
                        self.mech_open = Some((block.to_string(), row));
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
                    None => {}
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
        ui.heading(block);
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
    preview: impl Fn(Handle, [f64; 2]) -> Option<Sketch>,
) -> Option<SketchAct> {
    let size = egui::vec2(ui.available_width(), SKETCH_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
    let fit = Fit::new(sk, rect);
    let tolerance = GRAB / fit.scale as f64;
    let world = |p: egui::Pos2| fit.to_world(p);
    let mut act = None;
    if response.drag_started() {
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
        .filter(|_| drag.is_none())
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
    let shown = drag.and_then(|d| preview(d.handle, d.to));
    let shown = shown.as_ref().unwrap_or(sk);
    let selected = drag.map(|d| d.handle.row()).or(open);
    let painter = ui.painter_at(rect);
    simsandbox_session::sketch_paint::paint(&painter, ui.visuals(), rect, shown, &fit, selected);
    if let Some(row) = selected {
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
    if response.clicked() {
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
            let (sk, open, drag, rect) = (&self.sk, self.open, &mut self.drag, &mut self.rect);
            let mut out = self.ctx.run_ui(input, |ui| {
                *rect = egui::Rect::from_min_size(
                    ui.next_widget_position(),
                    egui::vec2(ui.available_width(), SKETCH_HEIGHT),
                );
                act = sketch(ui, sk, open, drag, |_, _| None);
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

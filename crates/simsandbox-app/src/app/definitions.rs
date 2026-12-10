//! The Definitions pane (ADR 0108 point 1): the selected block where it is
//! defined, edited there. Typed equations as an equation sheet, each line
//! with what it declares, its unit and its value now, the text one click
//! away; a mechanism as its sketch at the start pose, its tree and table;
//! a study's design; a used model's own level on the Overview; any other
//! block's parameters. The JSON is `simsandbox_session::definition`, as
//! `explain --definition` prints it.

use super::*;
use serde_json::Value;
use simsandbox_session::sketch_paint::{Fit, Sketch};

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
                if let Some(row) = sketch(ui, &sk, open) {
                    self.mech_open = Some((block.to_string(), row));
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

/// A mechanism's sketch (ADR 0116 point 3), the body whose row is `open`
/// marked; the row of a body pressed, if one was.
fn sketch(ui: &mut egui::Ui, sk: &Sketch, open: Option<usize>) -> Option<usize> {
    let size = egui::vec2(ui.available_width(), SKETCH_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let fit = Fit::new(sk, rect);
    // A press finds the body within a few points of it.
    let under = |p: egui::Pos2| sk.body_at(fit.to_world(p), 5.0 / fit.scale as f64);
    let hovered = response.hover_pos().and_then(under);
    if let Some(row) = hovered {
        response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(&sk.bodies[row].name);
    }
    simsandbox_session::sketch_paint::paint(
        &ui.painter_at(rect),
        ui.visuals(),
        rect,
        sk,
        &fit,
        open,
    );
    response
        .clicked()
        .then(|| response.interact_pointer_pos().and_then(under))
        .flatten()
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

    #[test]
    fn pressing_a_body_in_the_sketch_gives_its_row() {
        // ADR 0116 point 3: one selection with the table and the tree.
        let rows: Vec<serde_json::Map<String, Value>> = serde_json::from_value(serde_json::json!([
            {"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic",
             "mass": 1, "shape": "box", "size": [0.4, 0.2]},
            {"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute",
             "mass": 0.1, "centre": [0, 0.5], "inertia": 0.01, "shape": "rod"}
        ]))
        .unwrap();
        let sk = simsandbox_session::definition::sketch("cp", &rows, |_| None).unwrap();
        let ctx = egui::Context::default();
        let rect = std::cell::Cell::new(egui::Rect::NOTHING);
        let frame = |events: Vec<egui::Event>| {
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
                rect.set(egui::Rect::from_min_size(
                    ui.next_widget_position(),
                    egui::vec2(ui.available_width(), SKETCH_HEIGHT),
                ));
                pressed = sketch(ui, &sk, None);
            });
            out.textures_delta.clear();
            pressed
        };
        frame(vec![]);
        let fit = Fit::new(&sk, rect.get());
        let press_at = |world: [f64; 2]| {
            let at = fit.to_screen(world);
            let press = |down: bool| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: Default::default(),
            };
            frame(vec![egui::Event::PointerMoved(at)]);
            frame(vec![press(true)]);
            frame(vec![press(false)])
        };
        assert_eq!(press_at(sk.bodies[1].centre), Some(1));
        assert_eq!(press_at([0.15, -0.05]), Some(0));
        assert_eq!(press_at([0.6, 0.9]), None);
    }
}

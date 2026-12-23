//! A mechanism's bodies and joints edited (ADR 0105, ADR 0119): the table
//! of every body and its joint (name, joint, kind, parent; `…` selects the
//! body, `+ body` adds one), and the settings of the part selected in the
//! sketch, a body or a joint apart (`part_details`). Each change is one [`Edit::SetMechanism`], so a
//! rename carries the wires, sliders and views along, and a change that
//! does not load waits as a draft with its error, as other edits do.

use super::*;
use serde_json::{Map, Value};
use simsandbox_session::sketch_paint::Part;

/// One change the table makes.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum RowsEdit {
    /// A column of a row: a number, a pair, a kind or a parent.
    Set {
        row: usize,
        key: String,
        value: Value,
    },
    /// A body's (`name`) or joint's (`joint`) new name.
    Rename { row: usize, key: String, to: String },
    /// A new body hanging from the last one.
    Add,
    /// Move a row up (or down) one place.
    Move { row: usize, up: bool },
    /// Give a row a shape (`point`, `rod`, `box`, `disc`, ADR 0116): the
    /// columns of its other shapes go, the ones it needs get a size.
    Shape { row: usize, shape: String },
    /// A uniform body's mass properties from its shape (ADR 0116).
    MassFromShape { row: usize, density: Option<f64> },
}

/// The shapes a body may have, and the columns of each with their labels
/// and whether each is a pair (ADR 0116 point 2).
type Columns = &'static [(&'static str, &'static str, bool)];
const SHAPES: [(&str, Columns); 4] = [
    ("point", &[]),
    (
        "rod",
        &[
            ("end", "far end (x, y), m", true),
            ("width", "width, m", false),
        ],
    ),
    ("box", &[("size", "sides (x, y), m", true)]),
    ("disc", &[("radius", "radius, m", false)]),
];

/// A joint's numbers (ADR 0119): each column with its label and whether it
/// is a pair. The last four only for a joint that moves.
const JOINT_NUMBERS: [(&str, &str, bool); 6] = [
    ("at", "at (x, y) in its parent, m", true),
    ("turn", "turned, rad", false),
    ("start", "start (coordinate, rate)", true),
    ("damping", "damping", false),
    ("stiffness", "stiffness", false),
    ("rest", "spring's rest", false),
];

/// A body's numbers besides its shape's.
const BODY_NUMBERS: [(&str, &str, bool); 3] = [
    ("mass", "mass, kg", false),
    ("centre", "centre of mass (x, y), m", true),
    ("inertia", "inertia, kg·m²", false),
];

const KINDS: [&str; 3] = ["revolute", "prismatic", "fixed"];

fn text(row: &Map<String, Value>, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A name not yet used by a body or joint: `base1`, `base2`, ….
fn free(rows: &[Map<String, Value>], base: &str) -> String {
    let used = |n: &str| {
        rows.iter()
            .any(|r| text(r, "name") == n || text(r, "joint") == n)
    };
    (1..)
        .map(|k| format!("{base}{k}"))
        .find(|n| !used(n))
        .expect("names are endless")
}

/// The [`Edit::SetMechanism`] a table change makes of `entry`.
pub(super) fn mechanism_edit(entry: &simsandbox_file::BlockEntry, e: &RowsEdit) -> Option<Edit> {
    let mut rows = entry.bodies.clone();
    let settings = entry.settings.clone();
    let mut renames = Vec::new();
    match e {
        RowsEdit::Set { row, key, value } => {
            let r = rows.get_mut(*row)?;
            if value.is_null() {
                r.remove(key);
                // No stops: nothing for a restitution to act at.
                if key == "limits" {
                    r.remove("restitution");
                }
            } else {
                r.insert(key.clone(), value.clone());
            }
        }
        RowsEdit::Rename { row, key, to } => {
            let to = to.trim();
            let from = text(rows.get(*row)?, key);
            if to.is_empty() || to == from {
                return None;
            }
            rows[*row].insert(key.clone(), to.into());
            if key == "name" {
                for r in &mut rows {
                    if text(r, "parent") == from {
                        r.insert("parent".into(), to.into());
                    }
                }
            }
            renames.push((from, to.to_string()));
        }
        RowsEdit::Add => {
            let parent = rows
                .last()
                .map_or("ground".to_string(), |r| text(r, "name"));
            let (name, joint) = (free(&rows, "body"), free(&rows, "joint"));
            let at = if parent == "ground" {
                [0.0, 0.0]
            } else {
                [0.0, -1.0]
            };
            rows.push(
                serde_json::json!({
                    "name": name, "parent": parent, "joint": joint, "kind": "revolute",
                    "at": at, "mass": 1.0, "centre": [0.0, -0.5], "inertia": 0.08
                })
                .as_object()
                .expect("an object")
                .clone(),
            );
        }
        RowsEdit::Shape { row, shape } => {
            let r = rows.get_mut(*row)?;
            for key in ["shape", "end", "width", "size", "radius"] {
                r.remove(key);
            }
            // A size to start from, about the centre of mass's distance.
            let c = r.get("centre").and_then(Value::as_array).map_or(0.0, |c| {
                let v: Vec<f64> = c.iter().filter_map(Value::as_f64).collect();
                v.first().unwrap_or(&0.0).hypot(*v.get(1).unwrap_or(&0.0))
            });
            let s = if c > 0.0 { c } else { 0.1 };
            match shape.as_str() {
                "rod" if c == 0.0 => {
                    r.insert("end".into(), serde_json::json!([0.0, -2.0 * s]));
                }
                "box" => {
                    r.insert("size".into(), serde_json::json!([2.0 * s, s]));
                }
                "disc" => {
                    r.insert("radius".into(), s.into());
                }
                _ => {}
            }
            if shape != "point" {
                r.insert("shape".into(), shape.clone().into());
            }
        }
        RowsEdit::MassFromShape { row, density } => {
            return Some(Edit::MassFromShape {
                block: entry.name.clone(),
                body: text(rows.get(*row)?, "name"),
                density: *density,
            });
        }
        RowsEdit::Move { row, up } => {
            let other = if *up { row.checked_sub(1)? } else { row + 1 };
            if other >= rows.len() {
                return None;
            }
            rows.swap(*row, other);
        }
    }
    Some(Edit::SetMechanism {
        block: entry.name.clone(),
        bodies: rows,
        settings,
        renames,
    })
}

impl SimApp {
    /// The table of `entry`'s bodies; the edits it makes.
    pub(super) fn mechanism_section(
        &mut self,
        ui: &mut egui::Ui,
        entry: &simsandbox_file::BlockEntry,
    ) -> Vec<Edit> {
        let mut out: Vec<RowsEdit> = Vec::new();
        let block = entry.name.clone();
        let rows = &entry.bodies;
        let names: Vec<String> = rows.iter().map(|r| text(r, "name")).collect();
        egui::CollapsingHeader::new("All bodies")
            .id_salt(("bodies", &block))
            .show(ui, |ui| {
                // A change waiting as a draft: why it does not load.
                if let Some(p) = self.diagram.draft_problem().filter(|_| {
                    self.diagram
                        .draft_file()
                        .is_some_and(|f| f.blocks.iter().any(|b| b.name == block))
                }) {
                    ui.colored_label(ui.visuals().error_fg_color, p);
                }
                egui::ScrollArea::horizontal()
                    .id_salt(("bodies scroll", &block))
                    .show(ui, |ui| {
                        egui::Grid::new(("bodies grid", &block))
                            .num_columns(5)
                            .striped(true)
                            .show(ui, |ui| {
                                self.bodies_grid(ui, &block, rows, &names, &mut out)
                            });
                    });
                if ui
                    .small_button("+ body")
                    .on_hover_text("A body on a turning joint, hanging from the last one")
                    .clicked()
                {
                    out.push(RowsEdit::Add);
                }
            });
        out.iter()
            .filter_map(|e| mechanism_edit(entry, e))
            .collect()
    }

    /// The table's rows: name, joint, kind, parent, and `…` to open one.
    fn bodies_grid(
        &mut self,
        ui: &mut egui::Ui,
        block: &str,
        rows: &[Map<String, Value>],
        names: &[String],
        out: &mut Vec<RowsEdit>,
    ) {
        for h in ["body", "joint", "kind", "on", ""] {
            ui.label(egui::RichText::new(h).small().weak());
        }
        ui.end_row();
        for (k, r) in rows.iter().enumerate() {
            for key in ["name", "joint"] {
                let now = text(r, key);
                let id = format!("mech:{block}:{k}:{key}");
                if let Some(to) = self.mech_text(ui, &id, &now, 52.0) {
                    out.push(RowsEdit::Rename {
                        row: k,
                        key: key.into(),
                        to,
                    });
                }
            }
            let kind = text(r, "kind");
            egui::ComboBox::from_id_salt(("kind", block, k))
                .selected_text(&kind)
                .width(72.0)
                .show_ui(ui, |ui| {
                    for c in KINDS {
                        if ui.selectable_label(c == kind, c).clicked() && c != kind {
                            out.push(RowsEdit::Set {
                                row: k,
                                key: "kind".into(),
                                value: c.into(),
                            });
                        }
                    }
                });
            let parent = text(r, "parent");
            egui::ComboBox::from_id_salt(("parent", block, k))
                .selected_text(&parent)
                .width(56.0)
                .show_ui(ui, |ui| {
                    let earlier = names[..k].iter().map(String::as_str);
                    for p in std::iter::once("ground").chain(earlier) {
                        if ui.selectable_label(p == parent, p).clicked() && p != parent {
                            out.push(RowsEdit::Set {
                                row: k,
                                key: "parent".into(),
                                value: p.into(),
                            });
                        }
                    }
                });
            let open = self
                .mech_open
                .as_ref()
                .is_some_and(|(b, p)| b == block && *p == Part::Body(k));
            if ui
                .selectable_label(open, "…")
                .on_hover_text("Select this body: its settings show under the sketch")
                .clicked()
            {
                self.mech_open = (!open).then(|| (block.to_string(), Part::Body(k)));
            }
            ui.end_row();
        }
    }

    /// The settings of the part selected in the sketch (ADR 0119): a
    /// joint's kind, parent, place, start, spring and stops; a body's name,
    /// mass, centre, inertia and shape. The edits they make.
    pub(super) fn part_details(
        &mut self,
        ui: &mut egui::Ui,
        entry: &simsandbox_file::BlockEntry,
        part: Part,
    ) -> Vec<RowsEdit> {
        let mut out = Vec::new();
        let k = part.row();
        let Some(r) = entry.bodies.get(k) else {
            return out;
        };
        let block = &entry.name;
        let names: Vec<String> = entry.bodies.iter().map(|r| text(r, "name")).collect();
        let (name, joint, kind) = (text(r, "name"), text(r, "joint"), text(r, "kind"));
        let moving = kind != "fixed";
        match part {
            Part::Joint(_) => {
                ui.horizontal(|ui| {
                    ui.strong("Joint");
                    let id = format!("mech:{block}:{k}:joint");
                    if let Some(to) = self.mech_text(ui, &id, &joint, 80.0) {
                        out.push(RowsEdit::Rename {
                            row: k,
                            key: "joint".into(),
                            to,
                        });
                    }
                    ui.weak(format!("carries {name}"));
                });
                egui::Grid::new(("joint details", block, k))
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("kind");
                        egui::ComboBox::from_id_salt(("joint kind", block, k))
                            .selected_text(&kind)
                            .show_ui(ui, |ui| {
                                for c in KINDS {
                                    if ui.selectable_label(c == kind, c).clicked() && c != kind {
                                        out.push(RowsEdit::Set {
                                            row: k,
                                            key: "kind".into(),
                                            value: c.into(),
                                        });
                                    }
                                }
                            });
                        ui.end_row();
                        let parent = text(r, "parent");
                        ui.label("joins it to");
                        egui::ComboBox::from_id_salt(("joint parent", block, k))
                            .selected_text(&parent)
                            .show_ui(ui, |ui| {
                                let earlier = names[..k].iter().map(String::as_str);
                                for p in std::iter::once("ground").chain(earlier) {
                                    if ui.selectable_label(p == parent, p).clicked() && p != parent
                                    {
                                        out.push(RowsEdit::Set {
                                            row: k,
                                            key: "parent".into(),
                                            value: p.into(),
                                        });
                                    }
                                }
                            });
                        ui.end_row();
                        let shown = if moving {
                            &JOINT_NUMBERS[..]
                        } else {
                            &JOINT_NUMBERS[..2]
                        };
                        self.number_rows(ui, block, k, r, shown, &mut out);
                        if moving {
                            self.stop_rows(ui, block, k, r, &mut out);
                        }
                    });
            }
            Part::Body(_) => {
                ui.horizontal(|ui| {
                    ui.strong("Body");
                    let id = format!("mech:{block}:{k}:name");
                    if let Some(to) = self.mech_text(ui, &id, &name, 80.0) {
                        out.push(RowsEdit::Rename {
                            row: k,
                            key: "name".into(),
                            to,
                        });
                    }
                    ui.weak(format!("on {joint}"));
                    if ui
                        .small_button("↑")
                        .on_hover_text("Move up the list")
                        .clicked()
                    {
                        out.push(RowsEdit::Move { row: k, up: true });
                    }
                    if ui
                        .small_button("↓")
                        .on_hover_text("Move down the list")
                        .clicked()
                    {
                        out.push(RowsEdit::Move { row: k, up: false });
                    }
                });
                egui::Grid::new(("body details", block, k))
                    .num_columns(2)
                    .show(ui, |ui| {
                        self.number_rows(ui, block, k, r, &BODY_NUMBERS, &mut out);
                        self.shape_rows(ui, block, k, r, &mut out);
                    });
            }
        }
        out
    }

    /// Rows of numbers of row `k`, each a label and its field or two.
    fn number_rows(
        &mut self,
        ui: &mut egui::Ui,
        block: &str,
        k: usize,
        r: &Map<String, Value>,
        columns: &[(&str, &str, bool)],
        out: &mut Vec<RowsEdit>,
    ) {
        for &(key, label, pair) in columns {
            ui.label(label);
            ui.horizontal(|ui| {
                let at = |i: usize| match r.get(key) {
                    Some(Value::Array(a)) => a.get(i).and_then(Value::as_f64).unwrap_or(0.0),
                    Some(v) if !pair => v.as_f64().unwrap_or(0.0),
                    _ => 0.0,
                };
                for i in 0..if pair { 2 } else { 1 } {
                    let id = format!("mech:{block}:{k}:{key}:{i}");
                    if let Some(v) = self.mech_number(ui, &id, at(i)) {
                        let value = if pair {
                            let mut both = [at(0), at(1)];
                            both[i] = v;
                            serde_json::json!(both)
                        } else {
                            v.into()
                        };
                        out.push(RowsEdit::Set {
                            row: k,
                            key: key.into(),
                            value,
                        });
                    }
                }
            });
            ui.end_row();
        }
    }

    /// A joint's stops (ADR 0117): either may be left empty for none; the
    /// restitution empty for a dead stop.
    fn stop_rows(
        &mut self,
        ui: &mut egui::Ui,
        block: &str,
        k: usize,
        r: &Map<String, Value>,
        out: &mut Vec<RowsEdit>,
    ) {
        let unit = if text(r, "kind") == "prismatic" {
            "m"
        } else {
            "rad"
        };
        let limit = |i: usize| match r.get("limits") {
            Some(Value::Array(a)) => a.get(i).and_then(Value::as_f64),
            _ => None,
        };
        ui.label(format!("stops (lower, upper), {unit}"))
            .on_hover_text("Hard stops the joint cannot pass; leave one empty for none");
        ui.horizontal(|ui| {
            for i in 0..2 {
                let id = format!("mech:{block}:{k}:limits:{i}");
                let now = limit(i).map(|v| v.to_string()).unwrap_or_default();
                let Some(t) = self.mech_text(ui, &id, &now, 52.0) else {
                    continue;
                };
                let v = t.trim().parse::<f64>().ok().filter(|v| v.is_finite());
                if v.is_none() && !t.trim().is_empty() {
                    continue;
                }
                let mut both = [limit(0), limit(1)];
                both[i] = v;
                let value = if both == [None, None] {
                    Value::Null
                } else {
                    serde_json::json!(both)
                };
                out.push(RowsEdit::Set {
                    row: k,
                    key: "limits".into(),
                    value,
                });
            }
        });
        ui.end_row();
        if r.contains_key("limits") {
            ui.label("restitution").on_hover_text(
                "The speed a stop gives back, from 0 to 1; empty for none (it stops dead)",
            );
            let id = format!("mech:{block}:{k}:restitution");
            let now = r
                .get("restitution")
                .and_then(Value::as_f64)
                .map(|v| v.to_string())
                .unwrap_or_default();
            if let Some(t) = self.mech_text(ui, &id, &now, 52.0) {
                let v = t.trim().parse::<f64>().ok().filter(|v| v.is_finite());
                if v.is_some() || t.trim().is_empty() {
                    out.push(RowsEdit::Set {
                        row: k,
                        key: "restitution".into(),
                        value: v.map_or(Value::Null, Value::from),
                    });
                }
            }
            ui.end_row();
        }
    }

    /// A body's shape (ADR 0116 point 2), drawn, never simulated: its
    /// kind, sizes, Mass from shape and the density that uses.
    fn shape_rows(
        &mut self,
        ui: &mut egui::Ui,
        block: &str,
        k: usize,
        r: &Map<String, Value>,
        out: &mut Vec<RowsEdit>,
    ) {
        let shape = r
            .get("shape")
            .and_then(Value::as_str)
            .unwrap_or("point")
            .to_string();
        ui.label("shape");
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt(("body shape", block, k))
                .selected_text(&shape)
                .show_ui(ui, |ui| {
                    for (s, _) in SHAPES {
                        if ui.selectable_label(s == shape, s).clicked() && s != shape {
                            out.push(RowsEdit::Shape {
                                row: k,
                                shape: s.into(),
                            });
                        }
                    }
                });
            if shape != "point"
                && ui
                    .small_button("Mass from shape")
                    .on_hover_text(
                        "Set the centre of mass and the inertia of a uniform body of this \
                         shape and mass, once; with a density (kg/m², below), the mass too",
                    )
                    .clicked()
            {
                let id = format!("mech:{block}:{k}:density");
                let density = self
                    .param_edits
                    .get(&id)
                    .and_then(|t| t.trim().parse::<f64>().ok())
                    .filter(|d| d.is_finite() && *d > 0.0);
                out.push(RowsEdit::MassFromShape { row: k, density });
            }
        });
        ui.end_row();
        let columns = SHAPES
            .iter()
            .find(|(s, _)| *s == shape)
            .map_or(&[][..], |(_, c)| c);
        self.number_rows(ui, block, k, r, columns, out);
        if shape != "point" {
            ui.label("density, kg/m²")
                .on_hover_text("Optional: Mass from shape then sets the mass as density × area");
            let id = format!("mech:{block}:{k}:density");
            let mut t = self.param_edits.get(&id).cloned().unwrap_or_default();
            if ui
                .add(egui::TextEdit::singleline(&mut t).desired_width(52.0))
                .changed()
            {
                self.param_edits.insert(id, t);
            }
            ui.end_row();
        }
    }

    /// A text field that gives its text when it loses focus changed.
    fn mech_text(&mut self, ui: &mut egui::Ui, id: &str, now: &str, width: f32) -> Option<String> {
        let mut t = self
            .param_edits
            .get(id)
            .cloned()
            .unwrap_or_else(|| now.to_string());
        let r = ui.add(egui::TextEdit::singleline(&mut t).desired_width(width));
        if r.has_focus() {
            self.param_edits.insert(id.to_string(), t.clone());
        }
        if r.lost_focus() {
            self.param_edits.remove(id);
            if t.trim() != now {
                return Some(t);
            }
        }
        None
    }

    /// A number field that gives its number when it loses focus changed
    /// (text that is not a finite number is dropped).
    pub(super) fn mech_number(&mut self, ui: &mut egui::Ui, id: &str, now: f64) -> Option<f64> {
        let shown = format!("{now}");
        let t = self.mech_text(ui, id, &shown, 52.0)?;
        t.trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v != now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cartpole() -> SimApp {
        let mut app = SimApp::new(None, None, None, None);
        let k = EXAMPLES
            .iter()
            .position(|e| e.name.starts_with("Cart-pole"))
            .unwrap();
        app.open_example(k);
        assert!(app.error.is_none(), "{:?}", app.error);
        app
    }

    fn entry(app: &SimApp) -> simsandbox_file::BlockEntry {
        let m = app.session.as_ref().unwrap().model();
        m.file
            .blocks
            .iter()
            .find(|b| b.name == "cartpole")
            .unwrap()
            .clone()
    }

    fn edit(app: &mut SimApp, e: RowsEdit) {
        let edit = mechanism_edit(&entry(app), &e).unwrap();
        app.edit_at(Scope::Model, edit);
    }

    fn params(app: &SimApp) -> Vec<String> {
        let m = app.session.as_ref().unwrap().model();
        m.params.iter().map(|r| r.key.clone()).collect()
    }

    #[test]
    fn the_bodies_table_gives_a_body_a_shape_and_its_mass_from_it() {
        // ADR 0116 point 2: the cart-pole's pole is a rod; as a disc its
        // rod columns go and it gets a radius.
        let mut app = cartpole();
        assert!(params(&app).contains(&"cartpole.pole_width".to_string()));
        edit(
            &mut app,
            RowsEdit::Shape {
                row: 1,
                shape: "disc".into(),
            },
        );
        assert!(app.error.is_none(), "{:?}", app.error);
        let pole = &entry(&app).bodies[1];
        assert_eq!(pole["shape"], "disc");
        assert!(!pole.contains_key("width"));
        assert_eq!(pole["radius"], 0.5);
        assert!(params(&app).contains(&"cartpole.pole_radius".to_string()));
        assert!(!params(&app).contains(&"cartpole.pole_width".to_string()));
        // Mass from shape, at 2 kg/m²: π · 0.25 · 2 kg, I = m r² / 2.
        edit(
            &mut app,
            RowsEdit::MassFromShape {
                row: 1,
                density: Some(2.0),
            },
        );
        assert!(app.error.is_none(), "{:?}", app.error);
        let pole = &entry(&app).bodies[1];
        let m = std::f64::consts::PI * 0.25 * 2.0;
        assert!((pole["mass"].as_f64().unwrap() - m).abs() < 1e-12);
        assert!((pole["inertia"].as_f64().unwrap() - m * 0.25 / 2.0).abs() < 1e-12);
        // Back to a point: no shape columns.
        edit(
            &mut app,
            RowsEdit::Shape {
                row: 1,
                shape: "point".into(),
            },
        );
        let pole = &entry(&app).bodies[1];
        assert!(!pole.contains_key("shape") && !pole.contains_key("radius"));
    }

    #[test]
    fn the_bodies_table_sets_and_clears_a_joint_s_stops() {
        // ADR 0117: stops on the slider give it parameters; clearing both
        // takes its restitution with them.
        let mut app = cartpole();
        let set = |key: &str, value: Value| RowsEdit::Set {
            row: 0,
            key: key.into(),
            value,
        };
        edit(&mut app, set("limits", serde_json::json!([-1.0, null])));
        edit(&mut app, set("restitution", serde_json::json!(0.5)));
        assert!(app.error.is_none(), "{:?}", app.error);
        let ps = params(&app);
        for n in ["cartpole.slider_lower", "cartpole.slider_restitution"] {
            assert!(ps.contains(&n.to_string()), "{n}");
        }
        assert!(!ps.contains(&"cartpole.slider_upper".to_string()));
        edit(&mut app, set("limits", Value::Null));
        assert!(app.error.is_none(), "{:?}", app.error);
        let cart = &entry(&app).bodies[0];
        assert!(!cart.contains_key("limits") && !cart.contains_key("restitution"));
    }

    #[test]
    fn the_bodies_table_renames_sets_adds_and_removes() {
        let mut app = cartpole();
        // A joint renamed: its ports, parameters and wires follow.
        edit(
            &mut app,
            RowsEdit::Rename {
                row: 0,
                key: "joint".into(),
                to: "rail".into(),
            },
        );
        assert!(
            app.diagram.draft_problem().is_none(),
            "{:?}",
            app.diagram.draft_problem()
        );
        assert!(params(&app).contains(&"cartpole.rail_damping".to_string()));
        let m = app.session.as_ref().unwrap().model();
        assert!(m
            .file
            .connections
            .iter()
            .any(|c| c.to == "cartpole.rail_force"));
        // A body renamed: its children follow it.
        edit(
            &mut app,
            RowsEdit::Rename {
                row: 0,
                key: "name".into(),
                to: "trolley".into(),
            },
        );
        assert_eq!(text(&entry(&app).bodies[1], "parent"), "trolley");
        // A number.
        edit(
            &mut app,
            RowsEdit::Set {
                row: 1,
                key: "mass".into(),
                value: 0.2.into(),
            },
        );
        assert_eq!(entry(&app).bodies[1]["mass"], 0.2);
        // A body added, hanging from the last; then removed.
        edit(&mut app, RowsEdit::Add);
        let e = entry(&app);
        assert_eq!(e.bodies.len(), 3);
        assert_eq!(text(&e.bodies[2], "parent"), "pole");
        assert!(params(&app).contains(&"cartpole.joint1_angle0".to_string()));
        // Removed as the sketch's Remove does.
        super::super::tests::canvas_edits(
            &mut app,
            vec![Edit::RemoveBody {
                block: "cartpole".into(),
                body: text(&e.bodies[2], "name"),
                children: false,
            }],
        );
        assert_eq!(entry(&app).bodies.len(), 2);
        assert!(
            app.diagram.draft_problem().is_none(),
            "{:?}",
            app.diagram.draft_problem()
        );
    }

    #[test]
    fn a_change_that_does_not_check_waits_as_a_draft() {
        let mut app = cartpole();
        // The cart's joint welded while it still has damping: refused at
        // its row and column; the running model stays.
        edit(
            &mut app,
            RowsEdit::Set {
                row: 0,
                key: "kind".into(),
                value: "fixed".into(),
            },
        );
        let problem = app.diagram.draft_problem().unwrap();
        assert!(problem.contains("bodies[0].damping"), "{problem}");
        assert_eq!(text(&entry(&app).bodies[0], "kind"), "prismatic");
        // The pole's loads are parameters a wire drives (ADR 0106): the
        // grab's spring drives two; nothing feeds its torque.
        let app = cartpole();
        assert!(params(&app).contains(&"cartpole.pole_torque".to_string()));
        let m = app.session.as_ref().unwrap().model();
        assert!(m
            .file
            .connections
            .iter()
            .any(|c| c.to == "cartpole.pole_fx"));
        assert!(!m
            .file
            .connections
            .iter()
            .any(|c| c.to == "cartpole.pole_torque"));
        let mut app = cartpole();
        // Moving a body above its parent is refused at the row.
        edit(&mut app, RowsEdit::Move { row: 1, up: true });
        let problem = app.diagram.draft_problem().unwrap();
        assert!(problem.contains("bodies[0].parent"), "{problem}");
    }
}

#[cfg(test)]
mod agent_marks {
    use super::*;

    #[test]
    fn a_persons_edit_or_review_clears_an_agents_mark() {
        // ADR 0107: editing a block the agent made clears its mark;
        // reviewing the model clears the model's.
        let k = EXAMPLES
            .iter()
            .position(|e| e.name.starts_with("Cart-pole"))
            .unwrap();
        let mut file = simsandbox_file::ModelFile::from_json(EXAMPLES[k].text)
            .unwrap()
            .0;
        file.agent = true;
        for b in &mut file.blocks {
            b.agent = true;
        }
        let mut app = SimApp::new(None, None, None, None);
        app.open_text("agent-made", &file.to_json());
        assert!(app.error.is_none(), "{:?}", app.error);
        let marked = |app: &SimApp, name: &str| {
            let m = app.session.as_ref().unwrap().model();
            m.file.blocks.iter().find(|b| b.name == name).unwrap().agent
        };
        app.edit_at(
            Scope::Model,
            Edit::SetParam {
                block: "control".into(),
                param: "umax".into(),
                value: 25.0,
            },
        );
        assert!(app.error.is_none(), "{:?}", app.error);
        assert!(!marked(&app, "control") && marked(&app, "cartpole"));
        app.edit_at(
            Scope::Model,
            Edit::Review {
                block: String::new(),
            },
        );
        assert!(!app.session.as_ref().unwrap().model().file.agent);
    }
}

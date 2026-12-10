//! A mechanism's `bodies` rows as the model file writes them (ADR 0105
//! point 2): read, checked, and turned into a [`Tree`] and the names of
//! what each row adds.

use crate::tree::{Kind, Tree};
use serde::Deserialize;

/// The parent that is not a body.
pub const GROUND: &str = "ground";

/// One row of `bodies`: a body and the joint to its parent.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub name: String,
    pub parent: String,
    pub joint: String,
    pub kind: KindName,
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    #[serde(default)]
    pub turn: Option<f64>,
    pub mass: f64,
    #[serde(default)]
    pub centre: Option<[f64; 2]>,
    #[serde(default)]
    pub inertia: Option<f64>,
    #[serde(default)]
    pub damping: Option<f64>,
    #[serde(default)]
    pub stiffness: Option<f64>,
    #[serde(default)]
    pub rest: Option<f64>,
    #[serde(default)]
    pub start: Option<[f64; 2]>,
    /// What the body looks like (ADR 0116 point 2): drawn, never
    /// simulated.
    #[serde(default)]
    pub shape: Option<ShapeName>,
    /// A rod's far end in the body's frame (its near end is the joint).
    #[serde(default)]
    pub end: Option<[f64; 2]>,
    /// A rod's thickness.
    #[serde(default)]
    pub width: Option<f64>,
    /// A box's sides, centred at the centre of mass.
    #[serde(default)]
    pub size: Option<[f64; 2]>,
    /// A disc's radius, centred at the centre of mass.
    #[serde(default)]
    pub radius: Option<f64>,
    /// Hard stops on the joint's coordinate (ADR 0117): lower and upper,
    /// either `null` for none on that side.
    #[serde(default)]
    pub limits: Option<[Option<f64>; 2]>,
    /// The share of its speed a joint keeps, reversed, at a stop (0 to 1;
    /// 0 when not given).
    #[serde(default)]
    pub restitution: Option<f64>,
}

/// A body's shape as written (ADR 0116 point 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShapeName {
    Point,
    Rod,
    Box,
    Disc,
}

/// A body's shape with its sizes, defaults filled in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Drawn as its centre of mass and a line from its joint (as before).
    Point,
    /// From the joint to `end`, `width` thick.
    Rod { end: [f64; 2], width: f64 },
    /// `size` about the centre of mass.
    Box { size: [f64; 2] },
    /// `radius` about the centre of mass.
    Disc { radius: f64 },
}

impl Row {
    /// The body's shape with its defaults: a rod's end is twice its centre
    /// of mass (a uniform rod's centre is its middle), its width a
    /// twentieth of its length.
    pub fn shape(&self) -> Shape {
        let [cx, cy] = self.centre.unwrap_or_default();
        match self.shape.unwrap_or(ShapeName::Point) {
            ShapeName::Point => Shape::Point,
            ShapeName::Rod => {
                let end = self.end.unwrap_or([2.0 * cx, 2.0 * cy]);
                let width = self.width.unwrap_or(end[0].hypot(end[1]) / 20.0);
                Shape::Rod { end, width }
            }
            ShapeName::Box => Shape::Box {
                size: self.size.unwrap_or_default(),
            },
            ShapeName::Disc => Shape::Disc {
                radius: self.radius.unwrap_or_default(),
            },
        }
    }
}

/// A joint kind as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KindName {
    Revolute,
    Prismatic,
    Fixed,
}

impl From<KindName> for Kind {
    fn from(k: KindName) -> Self {
        match k {
            KindName::Revolute => Kind::Revolute,
            KindName::Prismatic => Kind::Prismatic,
            KindName::Fixed => Kind::Fixed,
        }
    }
}

/// What a joint kind calls its coordinate and rate, and its actuation
/// (ADR 0105 point 4).
pub fn words(kind: Kind) -> Option<(&'static str, &'static str, &'static str)> {
    match kind {
        Kind::Revolute => Some(("angle", "rate", "torque")),
        Kind::Prismatic => Some(("position", "speed", "force")),
        Kind::Fixed => None,
    }
}

/// Whether `s` is a name: a letter or `_`, then letters, digits or `_`.
fn is_name(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The rows, read from the block's definition lines (one JSON object
/// each, as the model file's `bodies` field gives them) and checked; an
/// error names the row and column (`bodies[1].parent`).
pub fn read(lines: &[String]) -> Result<Vec<Row>, String> {
    if lines.is_empty() {
        return Err("a mechanism lists its bodies ('bodies'), one row per body".into());
    }
    let rows = lines
        .iter()
        .enumerate()
        .map(|(k, l)| {
            serde_json::from_str::<Row>(l).map_err(|e| {
                if l.trim_start().starts_with('{') {
                    format!("bodies[{k}]: {e}")
                } else {
                    format!(
                        "bodies[{k}]: a mechanism is defined by its bodies, not by equations ({e})"
                    )
                }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    check(&rows)?;
    Ok(rows)
}

/// The checks of ADR 0105 point 6 that need no numbers evaluated.
fn check(rows: &[Row]) -> Result<(), String> {
    let mut names: Vec<&str> = Vec::new();
    for (k, r) in rows.iter().enumerate() {
        let at = |col: &str| format!("bodies[{k}].{col}");
        for (col, n) in [("name", &r.name), ("joint", &r.joint)] {
            if !is_name(n) {
                return Err(format!(
                    "{}: '{n}' is not a name (letters, digits, _)",
                    at(col)
                ));
            }
            if n == GROUND {
                return Err(format!(
                    "{}: '{GROUND}' is the parent of the first bodies, not a name",
                    at(col)
                ));
            }
            if names.contains(&n.as_str()) {
                return Err(format!(
                    "{}: '{n}' is used twice; bodies and joints need names of their own",
                    at(col)
                ));
            }
            names.push(n);
        }
        if r.parent != GROUND && !rows[..k].iter().any(|b| b.name == r.parent) {
            return Err(format!(
                "{}: '{}' is not '{GROUND}' or a body listed before this one",
                at("parent"),
                r.parent
            ));
        }
        let numbers = [
            ("mass", Some(r.mass)),
            ("inertia", r.inertia),
            ("damping", r.damping),
            ("stiffness", r.stiffness),
            ("turn", r.turn),
            ("rest", r.rest),
        ];
        let pairs = [("at", r.at), ("centre", r.centre), ("start", r.start)];
        for (col, v) in numbers {
            if v.is_some_and(|v| !v.is_finite()) {
                return Err(format!("{}: not a finite number", at(col)));
            }
        }
        for (col, v) in pairs {
            if v.is_some_and(|v| !v.iter().all(|x| x.is_finite())) {
                return Err(format!("{}: not two finite numbers", at(col)));
            }
        }
        for (col, v) in [
            ("mass", Some(r.mass)),
            ("inertia", r.inertia),
            ("damping", r.damping),
            ("stiffness", r.stiffness),
        ] {
            if v.is_some_and(|v| v < 0.0) {
                return Err(format!("{}: must be 0 or more", at(col)));
            }
        }
        check_shape(r, &at)?;
        if r.kind == KindName::Fixed {
            for (col, set) in [
                ("damping", r.damping.is_some()),
                ("stiffness", r.stiffness.is_some()),
                ("rest", r.rest.is_some()),
                ("start", r.start.is_some()),
            ] {
                if set {
                    return Err(format!("{}: a fixed joint does not move", at(col)));
                }
            }
        }
        check_limits(r, &at)?;
    }
    Ok(())
}

/// A joint's stops (ADR 0117): on a joint that moves, lower below upper,
/// the start between them, a restitution from 0 to 1 only with them.
fn check_limits(r: &Row, at: &dyn Fn(&str) -> String) -> Result<(), String> {
    if let Some(e) = r.restitution {
        if r.limits.is_none() {
            return Err(format!(
                "{}: a restitution needs limits to act at",
                at("restitution")
            ));
        }
        if !(0.0..=1.0).contains(&e) {
            return Err(format!("{}: must be from 0 to 1", at("restitution")));
        }
    }
    let Some([lower, upper]) = r.limits else {
        return Ok(());
    };
    if r.kind == KindName::Fixed {
        return Err(format!("{}: a fixed joint does not move", at("limits")));
    }
    if [lower, upper].iter().flatten().any(|v| !v.is_finite()) {
        return Err(format!(
            "{}: two finite numbers, or null for no stop on that side",
            at("limits")
        ));
    }
    if let (Some(lo), Some(hi)) = (lower, upper) {
        if lo >= hi {
            return Err(format!(
                "{}: the lower stop must be below the upper",
                at("limits")
            ));
        }
    }
    let q = r.start.unwrap_or_default()[0];
    if lower.is_some_and(|lo| q < lo) || upper.is_some_and(|hi| q > hi) {
        return Err(format!(
            "{}: the start ({q}) is outside the limits",
            at("start")
        ));
    }
    Ok(())
}

/// A shape's columns: each belongs to one shape, the ones a shape needs
/// are given, and sizes are positive (ADR 0116 point 2).
fn check_shape(r: &Row, at: &dyn Fn(&str) -> String) -> Result<(), String> {
    let shape = r.shape.unwrap_or(ShapeName::Point);
    for (col, given, of) in [
        ("end", r.end.is_some(), ShapeName::Rod),
        ("width", r.width.is_some(), ShapeName::Rod),
        ("size", r.size.is_some(), ShapeName::Box),
        ("radius", r.radius.is_some(), ShapeName::Disc),
    ] {
        if given && shape != of {
            let what = match of {
                ShapeName::Rod => "a rod ('shape': 'rod')",
                ShapeName::Box => "a box ('shape': 'box')",
                _ => "a disc ('shape': 'disc')",
            };
            return Err(format!("{}: only {what} has one", at(col)));
        }
    }
    let finite_pair = |v: Option<[f64; 2]>| v.is_none_or(|v| v.iter().all(|x| x.is_finite()));
    if !finite_pair(r.end) {
        return Err(format!("{}: not two finite numbers", at("end")));
    }
    if !finite_pair(r.size) {
        return Err(format!("{}: not two finite numbers", at("size")));
    }
    match (shape, r.shape()) {
        (ShapeName::Box, _) if r.size.is_none() => Err(format!(
            "{}: a box needs its sides (width, height), m",
            at("size")
        )),
        (ShapeName::Disc, _) if r.radius.is_none() => {
            Err(format!("{}: a disc needs its radius, m", at("radius")))
        }
        (_, Shape::Rod { end, width }) => {
            if end[0].hypot(end[1]) == 0.0 {
                return Err(format!(
                    "{}: a rod needs a far end away from its joint (or a centre of mass \
                     away from it, the middle of the rod)",
                    at("end")
                ));
            }
            if !(width.is_finite() && width > 0.0) {
                return Err(format!("{}: must be more than 0", at("width")));
            }
            Ok(())
        }
        (_, Shape::Box { size }) if !size.iter().all(|s| *s > 0.0) => {
            Err(format!("{}: both sides must be more than 0", at("size")))
        }
        (_, Shape::Disc { radius }) if !(radius.is_finite() && radius > 0.0) => {
            Err(format!("{}: must be more than 0", at("radius")))
        }
        _ => Ok(()),
    }
}

/// The tree the rows make.
pub fn tree(rows: &[Row]) -> Tree {
    let parents: Vec<_> = rows
        .iter()
        .map(|r| {
            let parent = rows.iter().position(|b| b.name == r.parent);
            (parent, Kind::from(r.kind))
        })
        .collect();
    Tree::new(&parents).expect("checked: parents come first")
}

/// A uniform body's mass properties from its shape (ADR 0116 point 2),
/// written into its row `row` once, not linked: the centre of mass where the
/// shape is centred (a rod's middle), the moment of inertia about it, and,
/// given a `density` per area of the plane (kg/m²), the mass. A rod is a
/// thin box: its inertia counts its width. Says what it set.
pub fn mass_from_shape(
    row: &mut serde_json::Map<String, serde_json::Value>,
    density: Option<f64>,
) -> Result<String, String> {
    let r: Row = serde_json::from_value(serde_json::Value::Object(row.clone()))
        .map_err(|e| format!("not a body row: {e}"))?;
    if let Some(d) = density {
        if !(d.is_finite() && d > 0.0) {
            return Err("the density must be more than 0 (kg/m²)".into());
        }
    }
    let (area, centre, per_mass) = match r.shape() {
        Shape::Point => {
            return Err(format!(
                "body '{}' has no shape: give it a rod, box or disc first",
                r.name
            ))
        }
        Shape::Rod { end, width } => {
            let l = end[0].hypot(end[1]);
            (
                l * width,
                Some([end[0] / 2.0, end[1] / 2.0]),
                (l * l + width * width) / 12.0,
            )
        }
        Shape::Box { size: [w, h] } => (w * h, None, (w * w + h * h) / 12.0),
        Shape::Disc { radius } => (
            std::f64::consts::PI * radius * radius,
            None,
            radius * radius / 2.0,
        ),
    };
    let mass = density.map_or(r.mass, |d| d * area);
    let mut said = Vec::new();
    if density.is_some() {
        row.insert("mass".into(), mass.into());
        said.push(format!("mass {mass} kg"));
    }
    if let Some(c) = centre {
        row.insert("centre".into(), serde_json::json!(c));
        said.push(format!("centre ({}, {}) m", c[0], c[1]));
    }
    let inertia = mass * per_mass;
    row.insert("inertia".into(), inertia.into());
    said.push(format!("inertia {inertia} kg·m²"));
    Ok(format!("{}: {}", r.name, said.join(", ")))
}

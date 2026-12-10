//! Building a mechanism by drawing (ADR 0116 point 5): what the body and
//! track tools add to the rows, a joint reattached by dropping its pin on
//! another body, and a body removed with or without its children. Pure
//! edits of the rows (the model file's `bodies`), made from a [`Sketch`]
//! of them at the start pose; the app draws the gestures, the session
//! applies them as one edit.

use crate::rows::GROUND;
use crate::sketch::{dist, local, wrap, Dragged, Sketch};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashSet;

/// A shape the body tool draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    /// From the press (its joint) to where the drag ends (its far end).
    Rod,
    /// Centred on the press, the drag's end at a corner.
    Box,
    /// Centred on the press, the drag's end on its rim.
    Disc,
}

/// How a drawn body joins what it was drawn on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Join {
    /// A turning joint at the press.
    Pin,
    /// Welded at the press.
    Weld,
    /// Sliding: along a track drawn first (its two ends in the world),
    /// its stops at the track's ends; without one, along x through the
    /// press, without stops.
    Slide { track: Option<[[f64; 2]; 2]> },
}

/// A body drawn: a drag from `from` to `to` in the world with a tool,
/// joined as `join` to the body under the press (or under a track's
/// start), else to the ground. `tolerance` is how near a body or a joint
/// counts as on it (m).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Draw {
    pub tool: Tool,
    pub from: [f64; 2],
    pub to: [f64; 2],
    pub join: Join,
    pub tolerance: f64,
}

/// What a drawing added: the new row's place and a note.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    pub row: usize,
    pub note: String,
}

/// The smallest size a drawn shape may have (m).
const SMALLEST: f64 = 1e-3;

fn round(v: f64) -> f64 {
    (v * 1e4).round() / 1e4
}

fn pair(v: [f64; 2]) -> Value {
    json!([round(v[0]), round(v[1])])
}

fn text<'a>(r: &'a Map<String, Value>, key: &str) -> &'a str {
    r.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// A name not yet used by a body or joint: `base1`, `base2`, ….
fn free(rows: &[Map<String, Value>], base: &str) -> String {
    let used: HashSet<&str> = rows
        .iter()
        .flat_map(|r| [text(r, "name"), text(r, "joint")])
        .collect();
    (1..)
        .map(|k| format!("{base}{k}"))
        .find(|n| !used.contains(n.as_str()))
        .expect("names are endless")
}

/// The rows of `row` and every body hanging from it, below it.
fn subtree(rows: &[Map<String, Value>], row: usize) -> Vec<usize> {
    let mut names: HashSet<&str> = HashSet::from([text(&rows[row], "name")]);
    let mut out = vec![row];
    for (k, r) in rows.iter().enumerate().skip(row + 1) {
        if names.contains(text(r, "parent")) {
            names.insert(text(r, "name"));
            out.push(k);
        }
    }
    out
}

/// The rows put in tree order, parents first, keeping their order
/// otherwise.
fn tree_order(rows: &mut [Map<String, Value>]) {
    let mut placed: HashSet<String> = HashSet::from([GROUND.to_string()]);
    let mut left: Vec<Map<String, Value>> = rows.to_vec();
    let mut out = Vec::with_capacity(rows.len());
    while !left.is_empty() {
        let before = left.len();
        let mut k = 0;
        while k < left.len() {
            if placed.contains(text(&left[k], "parent")) {
                let r = left.remove(k);
                placed.insert(text(&r, "name").to_string());
                out.push(r);
            } else {
                k += 1;
            }
        }
        if left.len() == before {
            // A parent missing: left as it was, for `check` to name.
            out.append(&mut left);
        }
    }
    rows.clone_from_slice(&out);
}

impl Sketch {
    /// Draw a body (ADR 0116 point 5): a new row for it, joined where the
    /// drag started, placed after its parent and the bodies below it. Its
    /// mass is 1 kg, its centre and inertia a uniform body's of its shape.
    /// A rod whose far end lands on a joint would join two bodies at once,
    /// closing a loop: refused.
    pub fn draw(&self, rows: &mut Vec<Map<String, Value>>, d: &Draw) -> Result<Drawn, String> {
        let anchor = match d.join {
            Join::Slide {
                track: Some([a, _]),
            } => a,
            _ => d.from,
        };
        let parent = self.body_at(anchor, d.tolerance);
        let (porigin, pangle, pname) = match parent {
            Some(k) => {
                let b = &self.bodies[k];
                (b.origin, b.angle, b.name.clone())
            }
            None => ([0.0, 0.0], 0.0, GROUND.to_string()),
        };
        // The body's frame at the start (its origin, its angle) and its
        // joint's point, start coordinate and stops.
        let (origin, angle, at, start, stop) = match d.join {
            Join::Slide {
                track: Some([a, b]),
            } => {
                let len = dist(a, b);
                if len < SMALLEST {
                    return Err("draw the track longer".into());
                }
                let u = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
                let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
                let s = round(u[0] * (d.from[0] - mid[0]) + u[1] * (d.from[1] - mid[1]))
                    .clamp(-len / 2.0, len / 2.0);
                let origin = [mid[0] + u[0] * s, mid[1] + u[1] * s];
                (origin, u[1].atan2(u[0]), mid, s, Some(round(len / 2.0)))
            }
            _ => (d.from, 0.0, d.from, 0.0, None),
        };
        let q = local(origin, angle, d.to);
        let mut r = Map::new();
        let (base, shape) = match d.tool {
            Tool::Rod => {
                if q[0].hypot(q[1]) < SMALLEST {
                    return Err("drag out the rod's far end".into());
                }
                let lands = self
                    .joints
                    .iter()
                    .any(|j| dist(j.at, d.to) <= d.tolerance && dist(j.at, origin) > d.tolerance);
                if lands {
                    return Err(
                        "a rod ending on a joint would join two bodies at once and close a loop: \
                         closed loops are not supported yet (ADR 0103 point 5)"
                            .into(),
                    );
                }
                r.insert("end".into(), pair(q));
                ("rod", "rod")
            }
            Tool::Box => {
                let size = [2.0 * q[0].abs(), 2.0 * q[1].abs()];
                if size[0] < SMALLEST || size[1] < SMALLEST {
                    return Err("drag out a corner of the box".into());
                }
                r.insert("size".into(), pair(size));
                ("box", "box")
            }
            Tool::Disc => {
                let radius = q[0].hypot(q[1]);
                if radius < SMALLEST {
                    return Err("drag out the disc's rim".into());
                }
                r.insert("radius".into(), json!(round(radius)));
                ("disc", "disc")
            }
        };
        let (kind, joint_base) = match d.join {
            Join::Pin => ("revolute", "pin"),
            Join::Weld => ("fixed", "weld"),
            Join::Slide { .. } => ("prismatic", "slide"),
        };
        let name = free(rows, base);
        let joint = free(rows, joint_base);
        r.insert("name".into(), json!(name));
        r.insert("parent".into(), json!(pname));
        r.insert("joint".into(), json!(joint));
        r.insert("kind".into(), json!(kind));
        r.insert("mass".into(), json!(1.0));
        r.insert("shape".into(), json!(shape));
        let at = local(porigin, pangle, at);
        if round(at[0]) != 0.0 || round(at[1]) != 0.0 {
            r.insert("at".into(), pair(at));
        }
        // The joint frame as drawn: level, or along the track.
        let turn = round(wrap(angle - pangle));
        if turn != 0.0 {
            r.insert("turn".into(), json!(turn));
        }
        if start != 0.0 {
            r.insert("start".into(), json!([start, 0.0]));
        }
        if let Some(h) = stop {
            r.insert("limits".into(), json!([-h, h]));
        }
        crate::rows::mass_from_shape(&mut r, None)?;
        let row = match parent {
            Some(k) => subtree(rows, k).last().copied().unwrap_or(k) + 1,
            None => rows.len(),
        };
        rows.insert(row, r);
        let how = match kind {
            "revolute" => "turning on",
            "fixed" => "welded at",
            _ => "sliding on",
        };
        Ok(Drawn {
            row,
            note: format!("drew {name} on {pname}, {how} {joint}"),
        })
    }

    /// A joint's pin dropped at `to` on another body (ADR 0116 point 5):
    /// the body hangs from it there, its pose at the start kept but for
    /// the joint's new point. `None` when `to` is not on another body or is
    /// on one hanging from this one (a body cannot hang from its own), so
    /// the drop only moves the pin.
    pub(crate) fn reattach(
        &self,
        rows: &mut [Map<String, Value>],
        row: usize,
        to: [f64; 2],
    ) -> Option<Dragged> {
        let t = self.body_at(to, 0.0)?;
        let j = self.joints.get(row)?;
        let current = self.bodies.iter().position(|b| b.name == j.parent);
        if Some(t) == current || self.hangs_from(t, row) {
            return None;
        }
        let tb = &self.bodies[t];
        let r = rows.get_mut(row)?;
        r.insert("parent".into(), json!(tb.name));
        r.insert("at".into(), pair(local(tb.origin, tb.angle, to)));
        let turn = round(wrap(j.parent_angle + j.turn - tb.angle));
        if turn == 0.0 {
            r.remove("turn");
        } else {
            r.insert("turn".into(), json!(turn));
        }
        tree_order(rows);
        let (body, joint) = (&self.bodies[row].name, &j.name);
        Some(Dragged {
            params: ["at_x", "at_y", "turn"]
                .map(|c| format!("{joint}_{c}"))
                .to_vec(),
            note: format!("hung {body} from {}", tb.name),
        })
    }

    /// Whether the body in row `t` is `row`'s body or hangs from it.
    fn hangs_from(&self, t: usize, row: usize) -> bool {
        let mut at = Some(t);
        while let Some(k) = at {
            if k == row {
                return true;
            }
            let parent = &self.joints[k].parent;
            at = self.bodies.iter().position(|b| &b.name == parent);
        }
        false
    }
}

/// Remove the body in `row` (ADR 0116 point 5): with the bodies hanging
/// from it (`children`), or with them hung from its parent instead. Says
/// what went.
pub fn remove(
    rows: &mut Vec<Map<String, Value>>,
    row: usize,
    children: bool,
) -> Result<String, String> {
    let gone = rows
        .get(row)
        .ok_or_else(|| format!("no body in row {row}"))?
        .clone();
    let (name, parent) = (
        text(&gone, "name").to_string(),
        text(&gone, "parent").to_string(),
    );
    if children {
        let tree = subtree(rows, row);
        let names: Vec<String> = tree
            .iter()
            .map(|&k| text(&rows[k], "name").to_string())
            .collect();
        for &k in tree.iter().rev() {
            rows.remove(k);
        }
        return Ok(format!("removed {}", names.join(", ")));
    }
    rows.remove(row);
    let mut moved = 0;
    for r in rows.iter_mut() {
        if text(r, "parent") == name {
            r.insert("parent".into(), json!(parent));
            moved += 1;
        }
    }
    Ok(if moved > 0 {
        format!("removed {name}; what hung from it hangs from {parent}")
    } else {
        format!("removed {name}")
    })
}

/// Whether any body hangs from the one in `row`.
pub fn has_children(rows: &[Map<String, Value>], row: usize) -> bool {
    rows.get(row)
        .is_some_and(|r| rows.iter().any(|q| text(q, "parent") == text(r, "name")))
}

/// The most copies one Repeat makes.
pub const MOST_REPEATS: usize = 1000;

/// Repeat ×n (ADR 0116 point 7): `n` copies of the body in `row`, each
/// hanging from the one before (the first from it) by a copy of its joint.
/// A rod's copy hangs at the far end of the one before, so rods make a
/// chain; any other shape's at the point where the body hangs from its
/// parent, in the frame of the one before. Names are numbered on from the
/// body's and joint's (`link1` → `link2`, `link3`, …). The copies follow
/// the body and those hanging from it. Says what it made.
pub fn repeat(rows: &mut Vec<Map<String, Value>>, row: usize, n: usize) -> Result<String, String> {
    if !(1..=MOST_REPEATS).contains(&n) {
        return Err(format!("repeat from 1 to {MOST_REPEATS} times"));
    }
    let body = rows
        .get(row)
        .ok_or_else(|| format!("no body in row {row}"))?
        .clone();
    let base = |s: &str| {
        let b = s.trim_end_matches(|c: char| c.is_ascii_digit());
        if b.is_empty() {
            s.to_string()
        } else {
            b.to_string()
        }
    };
    let (name_base, joint_base) = (base(text(&body, "name")), base(text(&body, "joint")));
    let at = if text(&body, "shape") == "rod" {
        // Its far end: as written, else twice its centre.
        body.get("end").cloned().or_else(|| {
            let c = body.get("centre")?.as_array()?;
            let v: Vec<f64> = c.iter().filter_map(Value::as_f64).collect();
            Some(json!([2.0 * v.first()?, 2.0 * v.get(1)?]))
        })
    } else {
        body.get("at").cloned()
    };
    let first = subtree(rows, row).last().copied().unwrap_or(row) + 1;
    let mut prev = text(&body, "name").to_string();
    let mut made = Vec::with_capacity(n);
    for place in first..first + n {
        let mut copy = body.clone();
        let name = free(rows, &name_base);
        let joint = free(rows, &joint_base);
        copy.insert("name".into(), json!(name));
        copy.insert("joint".into(), json!(joint));
        copy.insert("parent".into(), json!(prev));
        match &at {
            Some(a) => copy.insert("at".into(), a.clone()),
            None => copy.remove("at"),
        };
        rows.insert(place, copy);
        prev = name.clone();
        made.push(name);
    }
    Ok(match made.as_slice() {
        [one] => format!("repeated {}: {one}", text(&body, "name")),
        [first, .., last] => format!(
            "repeated {} {n} times: {first} to {last}",
            text(&body, "name")
        ),
        [] => unreachable!("n ≥ 1"),
    })
}

/// Ports a body and its joint make (ADR 0116 point 6), as its editor lists
/// them to show on the block's node: one entry per checkbox.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyPort {
    /// The block's ports it stands for: one, or the six rows of every
    /// body's pose.
    pub names: Vec<String>,
    pub input: bool,
    /// Whose: the joint's or the body's.
    pub joint: bool,
    pub what: String,
}

/// The ports of the body in `row` and its joint: the joint's coordinate,
/// rate and drive (none for a weld), the body's loads, and the pose rows
/// every body is in.
pub fn ports_of(row: &crate::rows::Row) -> Vec<BodyPort> {
    let (b, j) = (&row.name, &row.joint);
    let port = |name: String, input: bool, joint: bool, what: String| BodyPort {
        names: vec![name],
        input,
        joint,
        what,
    };
    let mut out = Vec::new();
    if let Some((q, rate, drive)) = crate::rows::words(crate::tree::Kind::from(row.kind)) {
        let (u, ur, ud) = if q == "angle" {
            ("rad", "rad/s", "N·m")
        } else {
            ("m", "m/s", "N")
        };
        out.push(port(
            format!("{j}_{q}"),
            false,
            true,
            format!("its {q}, {u}"),
        ));
        out.push(port(
            format!("{j}_{rate}"),
            false,
            true,
            format!("its {rate}, {ur}"),
        ));
        out.push(port(
            format!("{j}_{drive}"),
            true,
            true,
            format!("what drives it, {ud}"),
        ));
    }
    out.push(port(
        format!("{b}_fx"),
        true,
        false,
        "a force at its centre along x, N".into(),
    ));
    out.push(port(
        format!("{b}_fy"),
        true,
        false,
        "a force at its centre along y, N".into(),
    ));
    out.push(port(
        format!("{b}_torque"),
        true,
        false,
        "a torque on it, N·m".into(),
    ));
    out.push(BodyPort {
        names: ["x", "y", "angle", "vx", "vy", "omega"]
            .map(String::from)
            .to_vec(),
        input: false,
        joint: false,
        what: "every body's pose and velocity, as rows".into(),
    });
    out
}

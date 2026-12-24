//! A mechanism at its start pose, as its editor draws it (ADR 0116
//! point 3): each body's shape in the world, its centre of mass and its
//! joint; each joint's place, kind and, for a slider, its track. Pure
//! geometry, in metres with y up; the app's sketcher and `render
//! --definition` paint it, and `explain --definition` gives it as JSON.
//!
//! Its handles (ADR 0116 point 4): what can be dragged, where, and what a
//! drag writes into the rows ([`Sketch::drag`]).

use crate::block::Mechanism;
use crate::rows::{self, Row, Shape, GROUND};
use crate::tree::Pose;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Points on a disc's rim.
const RIM: usize = 48;

/// The mechanism at its start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sketch {
    pub bodies: Vec<Body>,
    pub joints: Vec<Joint>,
    /// Gravity's size, pulling down (m/s²).
    pub gravity: f64,
    /// What the sketch covers: `[x0, y0, x1, y1]`.
    pub bounds: [f64; 4],
    /// What can be dragged, and where (ADR 0116 point 4).
    pub handles: Vec<HandleAt>,
}

/// Something in the sketch that a drag changes (ADR 0116 point 4), by the
/// row of the body or joint it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "handle", rename_all = "lowercase")]
pub enum Handle {
    /// A joint's point in its parent: `at`.
    Pin {
        row: usize,
    },
    /// A slider's track by its arrow: its axis, `turn`.
    Track {
        row: usize,
    },
    /// A rod's far end: `end`.
    End {
        row: usize,
    },
    /// A box's corner (0–3): `size`, about its centre.
    Corner {
        row: usize,
        corner: usize,
    },
    /// A disc's rim: `radius`.
    Rim {
        row: usize,
    },
    /// A joint's lower or upper stop: `limits` (ADR 0117).
    Lower {
        row: usize,
    },
    Upper {
        row: usize,
    },
    /// The body itself, pressed at `from`: its joint's start coordinate,
    /// turning about a pin or sliding along a track.
    Body {
        row: usize,
        from: [f64; 2],
    },
}

/// What is selected in a sketch (ADR 0119): a body, or the joint it hangs
/// by, each by its row. They are selected apart: a body's handles change
/// its shape, a joint's where and how it joins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "part", content = "row", rename_all = "lowercase")]
pub enum Part {
    Body(usize),
    Joint(usize),
}

impl Part {
    /// The row of the body, or of the body the joint carries.
    pub fn row(&self) -> usize {
        match *self {
            Part::Body(r) | Part::Joint(r) => r,
        }
    }

    /// The same part, in another row.
    pub fn at_row(&self, row: usize) -> Part {
        match self {
            Part::Body(_) => Part::Body(row),
            Part::Joint(_) => Part::Joint(row),
        }
    }
}

impl Handle {
    /// The part it belongs to: the joint's for its pin, track and stops,
    /// the body's for its shape and the body itself.
    pub fn part(&self) -> Part {
        match *self {
            Handle::Pin { row }
            | Handle::Track { row }
            | Handle::Lower { row }
            | Handle::Upper { row } => Part::Joint(row),
            Handle::End { row }
            | Handle::Corner { row, .. }
            | Handle::Rim { row }
            | Handle::Body { row, .. } => Part::Body(row),
        }
    }

    /// The row of the body or joint it belongs to.
    pub fn row(&self) -> usize {
        match *self {
            Handle::Pin { row }
            | Handle::Track { row }
            | Handle::End { row }
            | Handle::Corner { row, .. }
            | Handle::Rim { row }
            | Handle::Lower { row }
            | Handle::Upper { row }
            | Handle::Body { row, .. } => row,
        }
    }
}

/// A handle and where it is drawn in the world.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HandleAt {
    #[serde(flatten)]
    pub handle: Handle,
    pub at: [f64; 2],
}

/// What a drag wrote: the parameters it makes take their rows' values
/// (those set beside the rows go), and a note of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Dragged {
    pub params: Vec<String>,
    pub note: String,
}

/// A body at its start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Body {
    pub name: String,
    /// Its row in `bodies`.
    pub row: usize,
    /// `point`, `rod`, `box` or `disc`.
    pub shape: String,
    /// Its shape's outline in the world, a closed polygon; empty for a
    /// point.
    pub outline: Vec<[f64; 2]>,
    /// Its centre of mass in the world.
    pub centre: [f64; 2],
    /// Its frame's origin (its joint) in the world, and its angle.
    pub origin: [f64; 2],
    pub angle: f64,
    /// Its centre of mass in its own frame.
    pub centre_local: [f64; 2],
}

/// A joint at the start.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Joint {
    pub name: String,
    /// `revolute`, `prismatic` or `fixed`.
    pub kind: String,
    /// The body it carries, by row, and its parent's name (`ground` or a
    /// body).
    pub row: usize,
    pub parent: String,
    /// Where it is in the world: a pin's centre, a weld's point, a
    /// slider's body origin.
    pub at: [f64; 2],
    /// A slider's track in the world, through its zero; none otherwise.
    pub track: Option<[[f64; 2]; 2]>,
    /// For a joint on the ground, the ground's line, marking it fixed to
    /// the world: beside a slider's track, or under a pin or weld.
    pub ground: Option<[[f64; 2]; 2]>,
    /// Its point in the world at coordinate 0 (`at` in its parent).
    pub zero: [f64; 2],
    /// Its parent's frame in the world: origin and angle (the ground's is
    /// the world's).
    pub parent_origin: [f64; 2],
    pub parent_angle: f64,
    /// The joint frame's turn from its parent's (rad).
    pub turn: f64,
    /// Its coordinate at the start; none for a weld.
    pub start: Option<f64>,
    /// Its stops (ADR 0117), lower then upper, each where given.
    pub stops: Vec<Stop>,
}

/// A joint's stop (ADR 0117): the coordinate it holds, and its mark in the
/// world. A slider's is a bar across its track where the body's origin
/// stops; a hinge's a ray from its pin along the angle the body's x axis
/// stops at.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Stop {
    pub upper: bool,
    pub value: f64,
    /// The mark: from its foot (on the track, or the pin) to its end,
    /// where its handle is.
    pub mark: [[f64; 2]; 2],
}

impl Sketch {
    /// A mechanism with no bodies yet, to draw the first in: the ground
    /// and gravity, about a metre around the origin.
    pub fn empty(gravity: f64) -> Self {
        Sketch {
            bodies: Vec::new(),
            joints: Vec::new(),
            gravity,
            bounds: [-1.0, -1.0, 1.0, 1.0],
            handles: Vec::new(),
        }
    }

    /// The mechanism `name` of `rows` at its start, its parameters at
    /// their defaults except those `value` gives.
    pub fn new(
        name: &str,
        rows: &[Row],
        value: impl Fn(&str) -> Option<f64>,
    ) -> Result<Self, String> {
        let mech = Mechanism::new(name, rows, &Default::default())?;
        let names: Vec<String> = mech.param_names().map(str::to_string).collect();
        let mut p = mech.defaults();
        for (k, n) in names.iter().enumerate() {
            if let Some(v) = value(n).filter(|v| v.is_finite()) {
                p[k] = v;
            }
        }
        let get = |n: String| names.iter().position(|m| *m == n).map(|k| p[k]);
        let x = mech.start(&p);
        let mut poses = Vec::new();
        mech.poses(&x, &p, &mut poses);
        let world = |pose: &Pose, [u, v]: [f64; 2]| {
            let (s, c) = pose.angle.sin_cos();
            [pose.x + c * u - s * v, pose.y + s * u + c * v]
        };
        let mut bodies = Vec::with_capacity(rows.len());
        for (k, (r, pose)) in rows.iter().zip(&poses).enumerate() {
            let b = &r.name;
            let num = |n: &str, or: f64| get(format!("{b}_{n}")).unwrap_or(or);
            let shape = r.shape();
            let centre = [
                num("centre_x", r.centre.unwrap_or_default()[0]),
                num("centre_y", r.centre.unwrap_or_default()[1]),
            ];
            let local: Vec<[f64; 2]> = match shape {
                Shape::Point => Vec::new(),
                Shape::Rod { end, width } => {
                    let end = [num("end_x", end[0]), num("end_y", end[1])];
                    let w = num("width", width) / 2.0;
                    let l = end[0].hypot(end[1]).max(f64::EPSILON);
                    let n = [-end[1] / l * w, end[0] / l * w];
                    vec![
                        [n[0], n[1]],
                        [end[0] + n[0], end[1] + n[1]],
                        [end[0] - n[0], end[1] - n[1]],
                        [-n[0], -n[1]],
                    ]
                }
                Shape::Box { size } => {
                    let (hx, hy) = (num("size_x", size[0]) / 2.0, num("size_y", size[1]) / 2.0);
                    let [cx, cy] = centre;
                    vec![
                        [cx - hx, cy - hy],
                        [cx + hx, cy - hy],
                        [cx + hx, cy + hy],
                        [cx - hx, cy + hy],
                    ]
                }
                Shape::Disc { radius } => {
                    let rad = num("radius", radius);
                    (0..RIM)
                        .map(|i| {
                            let a = std::f64::consts::TAU * i as f64 / RIM as f64;
                            [centre[0] + rad * a.cos(), centre[1] + rad * a.sin()]
                        })
                        .collect()
                }
            };
            bodies.push(Body {
                name: b.clone(),
                row: k,
                shape: match shape {
                    Shape::Point => "point",
                    Shape::Rod { .. } => "rod",
                    Shape::Box { .. } => "box",
                    Shape::Disc { .. } => "disc",
                }
                .to_string(),
                outline: local.into_iter().map(|q| world(pose, q)).collect(),
                centre: world(pose, centre),
                origin: [pose.x, pose.y],
                angle: pose.angle,
                centre_local: centre,
            });
        }
        // The bodies' extent sets a track's length.
        let mut bounds = Bounds::default();
        for b in &bodies {
            b.outline
                .iter()
                .chain([&b.centre, &b.origin])
                .for_each(|q| bounds.add(*q));
        }
        let reach = bounds.size().max(0.5);
        let ground = Pose::default();
        let mut joints = Vec::with_capacity(rows.len());
        for (k, r) in rows.iter().enumerate() {
            let parent = rows.iter().position(|q| q.name == r.parent);
            let pp = parent.map_or(&ground, |i| &poses[i]);
            let j = &r.joint;
            let at = r.at.unwrap_or_default();
            let at = [
                get(format!("{j}_at_x")).unwrap_or(at[0]),
                get(format!("{j}_at_y")).unwrap_or(at[1]),
            ];
            let zero = world(pp, at);
            let kind = match r.kind {
                rows::KindName::Revolute => "revolute",
                rows::KindName::Prismatic => "prismatic",
                rows::KindName::Fixed => "fixed",
            };
            let turn = get(format!("{j}_turn")).unwrap_or(r.turn.unwrap_or_default());
            let (sn, cs) = (pp.angle + turn).sin_cos();
            let along = |d: f64| [zero[0] + cs * d, zero[1] + sn * d];
            let gap = 0.015 * reach;
            let limits = r.limits.unwrap_or_default();
            let bound = |k: usize, n: &str| limits[k].map(|v| get(format!("{j}_{n}")).unwrap_or(v));
            let stops: Vec<Stop> = [(false, bound(0, "lower")), (true, bound(1, "upper"))]
                .into_iter()
                .filter_map(|(upper, v)| v.map(|value| (upper, value)))
                .filter_map(|(upper, value)| {
                    let mark = match kind {
                        "prismatic" => {
                            let foot = along(value);
                            let h = 4.0 * gap;
                            [foot, [foot[0] - sn * h, foot[1] + cs * h]]
                        }
                        "revolute" => {
                            let at = [poses[k].x, poses[k].y];
                            let (s, c) = (pp.angle + turn + value).sin_cos();
                            let l = 0.2 * reach;
                            [at, [at[0] + c * l, at[1] + s * l]]
                        }
                        _ => return None,
                    };
                    Some(Stop { upper, value, mark })
                })
                .collect();
            let track = (kind == "prismatic").then(|| {
                let o = [poses[k].x - zero[0], poses[k].y - zero[1]];
                let q = cs * o[0] + sn * o[1];
                // Between the stops where both are given, else on past
                // the body.
                let lo = stops.iter().find(|s| !s.upper).map(|s| s.value);
                let hi = stops.iter().find(|s| s.upper).map(|s| s.value);
                let ends = [
                    lo.unwrap_or(q.min(0.0) - reach),
                    hi.unwrap_or(q.max(0.0) + reach),
                ];
                [along(ends[0]), along(ends[1])]
            });
            // The ground marks a joint fixed to the world: just beside a
            // slider's track (on its right, under it when it runs along x),
            // or under a pin or weld.
            let ground = (parent.is_none()).then(|| match track {
                Some([a, b]) => {
                    let n = [sn * gap, -cs * gap];
                    [[a[0] + n[0], a[1] + n[1]], [b[0] + n[0], b[1] + n[1]]]
                }
                None => {
                    let at = [poses[k].x, poses[k].y - 2.0 * gap];
                    let w = 0.06 * reach;
                    [[at[0] - w, at[1]], [at[0] + w, at[1]]]
                }
            });
            joints.push(Joint {
                name: j.clone(),
                kind: kind.to_string(),
                row: k,
                parent: if parent.is_some() {
                    r.parent.clone()
                } else {
                    GROUND.to_string()
                },
                at: [poses[k].x, poses[k].y],
                track,
                ground,
                zero,
                parent_origin: [pp.x, pp.y],
                parent_angle: pp.angle,
                turn,
                start: mech.tree().links()[k].coord.map(|c| x[c]),
                stops,
            });
        }
        for j in &joints {
            bounds.add(j.at);
            let marks = j.stops.iter().map(|s| &s.mark);
            for [a, b] in j.track.iter().chain(&j.ground).chain(marks) {
                bounds.add(*a);
                bounds.add(*b);
            }
        }
        // The handles: each joint's pin, a track's arrow, then each
        // shape's own.
        let mut handles = Vec::new();
        for (k, j) in joints.iter().enumerate() {
            handles.push(HandleAt {
                handle: Handle::Pin { row: k },
                at: j.zero,
            });
            if let Some([_, b]) = j.track {
                handles.push(HandleAt {
                    handle: Handle::Track { row: k },
                    at: b,
                });
            }
            for s in &j.stops {
                handles.push(HandleAt {
                    handle: if s.upper {
                        Handle::Upper { row: k }
                    } else {
                        Handle::Lower { row: k }
                    },
                    at: s.mark[1],
                });
            }
        }
        for (k, (r, b)) in rows.iter().zip(&bodies).enumerate() {
            let pose = &poses[k];
            match (r.shape(), b.outline.as_slice()) {
                (Shape::Rod { .. }, [_, e, f, _]) => handles.push(HandleAt {
                    handle: Handle::End { row: k },
                    at: [(e[0] + f[0]) / 2.0, (e[1] + f[1]) / 2.0],
                }),
                (Shape::Box { .. }, corners) => {
                    for (c, q) in corners.iter().enumerate() {
                        handles.push(HandleAt {
                            handle: Handle::Corner { row: k, corner: c },
                            at: *q,
                        });
                    }
                }
                (Shape::Disc { .. }, [first, ..]) => {
                    // On the rim along the body's x axis, turning with it.
                    let rad = dist(*first, b.centre);
                    let (s, c) = pose.angle.sin_cos();
                    handles.push(HandleAt {
                        handle: Handle::Rim { row: k },
                        at: [b.centre[0] + c * rad, b.centre[1] + s * rad],
                    });
                }
                _ => {}
            }
        }
        Ok(Sketch {
            bodies,
            joints,
            gravity: p[0],
            bounds: bounds.padded(0.1 * reach),
            handles,
        })
    }

    /// What a press at the world point `q` grabs: the nearest handle of
    /// the `selected` part (a body's shape, or a joint's pin, track and
    /// stops, ADR 0119) within `tolerance`, else the body on top there if
    /// its joint moves.
    pub fn grab(&self, q: [f64; 2], tolerance: f64, selected: Option<Part>) -> Option<Handle> {
        // The last of equals: a child's pin over its parent's at the same
        // point.
        let near = self
            .handles
            .iter()
            .rev()
            .filter(|h| Some(h.handle.part()) == selected)
            .map(|h| (dist(h.at, q), h.handle))
            .filter(|(d, _)| *d <= tolerance)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, h)) = near {
            return Some(h);
        }
        let row = self.body_at(q, tolerance)?;
        self.joints[row]
            .start
            .is_some()
            .then_some(Handle::Body { row, from: q })
    }

    /// Where a handle being dragged to `q` goes when snapped (Ctrl, ADR
    /// 0116 point 4): onto another handle, a centre of mass or a joint
    /// within `tolerance`, else onto the grid of step `grid`.
    pub fn snap(&self, q: [f64; 2], dragged: Handle, grid: f64, tolerance: f64) -> [f64; 2] {
        let others = self
            .handles
            .iter()
            .filter(|h| h.handle != dragged)
            .map(|h| h.at)
            .chain(self.bodies.iter().flat_map(|b| [b.centre, b.origin]))
            .chain(self.joints.iter().map(|j| j.at));
        let near = others
            .map(|p| (dist(p, q), p))
            .filter(|(d, _)| *d <= tolerance && *d > 0.0)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        match near {
            Some((_, p)) => p,
            None if grid > 0.0 => q.map(|v| (v / grid).round() * grid),
            None => q,
        }
    }

    /// Drag `handle` to the world point `to`: the columns it changes,
    /// written into `rows` (the model file's `bodies`, from which this
    /// sketch was made). Lengths are kept to 0.1 mm and angles to 0.1 mrad.
    pub fn drag(
        &self,
        rows: &mut [Map<String, Value>],
        handle: Handle,
        to: [f64; 2],
    ) -> Result<Dragged, String> {
        let row = handle.row();
        let (Some(b), Some(j), Some(r)) = (
            self.bodies.get(row),
            self.joints.get(row),
            rows.get_mut(row),
        ) else {
            return Err(format!("no body in row {row}"));
        };
        let round = |v: f64| (v * 1e4).round() / 1e4;
        let pair = |v: [f64; 2]| json!([round(v[0]), round(v[1])]);
        let (body, joint) = (b.name.clone(), j.name.clone());
        let (params, note) = match handle {
            Handle::Pin { .. } => {
                // Dropped on another body: hung from it there.
                if let Some(d) = self.reattach(rows, row, to) {
                    return Ok(d);
                }
                let r = &mut rows[row];
                let at = local(j.parent_origin, j.parent_angle, to);
                r.insert("at".into(), pair(at));
                (
                    vec![format!("{joint}_at_x"), format!("{joint}_at_y")],
                    format!("moved joint {joint}"),
                )
            }
            Handle::Track { .. } => {
                let d = [to[0] - j.zero[0], to[1] - j.zero[1]];
                if d[0].hypot(d[1]) == 0.0 {
                    return Err(format!("the track of {joint} needs a direction"));
                }
                let turn = wrap(d[1].atan2(d[0]) - j.parent_angle);
                r.insert("turn".into(), json!(round(turn)));
                (
                    vec![format!("{joint}_turn")],
                    format!("turned the track of {joint}"),
                )
            }
            Handle::End { .. } => {
                let end = local(b.origin, b.angle, to);
                if end[0].hypot(end[1]) < 1e-4 {
                    return Err(format!("the rod {body} needs a length"));
                }
                r.insert("end".into(), pair(end));
                (
                    vec![format!("{body}_end_x"), format!("{body}_end_y")],
                    format!("moved the end of {body}"),
                )
            }
            Handle::Corner { .. } => {
                let q = local(b.origin, b.angle, to);
                let size = [0, 1].map(|k| (2.0 * (q[k] - b.centre_local[k]).abs()).max(1e-3));
                r.insert("size".into(), pair(size));
                (
                    vec![format!("{body}_size_x"), format!("{body}_size_y")],
                    format!("resized {body}"),
                )
            }
            Handle::Rim { .. } => {
                let radius = dist(to, b.centre).max(1e-3);
                r.insert("radius".into(), json!(round(radius)));
                (vec![format!("{body}_radius")], format!("resized {body}"))
            }
            Handle::Lower { .. } | Handle::Upper { .. } => {
                let upper = matches!(handle, Handle::Upper { .. });
                let v = match j.kind.as_str() {
                    "revolute" => {
                        wrap((to[1] - j.at[1]).atan2(to[0] - j.at[0]) - j.parent_angle - j.turn)
                    }
                    _ => {
                        let (s, c) = (j.parent_angle + j.turn).sin_cos();
                        c * (to[0] - j.zero[0]) + s * (to[1] - j.zero[1])
                    }
                };
                let v = round(v);
                let other = j.stops.iter().find(|s| s.upper != upper).map(|s| s.value);
                let start = j.start.unwrap_or(0.0);
                let fits = if upper {
                    other.is_none_or(|lo| v > lo) && v >= start
                } else {
                    other.is_none_or(|hi| v < hi) && v <= start
                };
                if !fits {
                    return Err(format!(
                        "the {} stop of {joint} must stay {} its start and its other stop",
                        if upper { "upper" } else { "lower" },
                        if upper { "above" } else { "below" },
                    ));
                }
                let mut limits = match r.get("limits") {
                    Some(Value::Array(a)) if a.len() == 2 => a.clone(),
                    _ => vec![Value::Null, Value::Null],
                };
                limits[upper as usize] = json!(v);
                r.insert("limits".into(), Value::Array(limits));
                let word = if upper { "upper" } else { "lower" };
                (
                    vec![format!("{joint}_{word}")],
                    format!("moved the {word} stop of {joint}"),
                )
            }
            Handle::Body { from, .. } => {
                let q0 = j
                    .start
                    .ok_or_else(|| format!("{body} is welded: it does not move"))?;
                let q = match j.kind.as_str() {
                    "revolute" => {
                        let angle = |p: [f64; 2]| (p[1] - j.at[1]).atan2(p[0] - j.at[0]);
                        wrap(q0 + angle(to) - angle(from))
                    }
                    _ => {
                        let (s, c) = (j.parent_angle + j.turn).sin_cos();
                        q0 + c * (to[0] - from[0]) + s * (to[1] - from[1])
                    }
                };
                // Kept between its stops.
                let q = j.stops.iter().fold(q, |q, s| {
                    if s.upper {
                        q.min(s.value)
                    } else {
                        q.max(s.value)
                    }
                });
                let rate = r
                    .get("start")
                    .and_then(|v| v.get(1))
                    .and_then(Value::as_f64)
                    .unwrap_or(0.0);
                r.insert("start".into(), json!([round(q), rate]));
                let word = if j.kind == "revolute" {
                    "angle"
                } else {
                    "position"
                };
                (
                    vec![format!("{joint}_{word}0")],
                    format!("moved {body} to its start"),
                )
            }
        };
        Ok(Dragged { params, note })
    }

    /// The joint at the world point `q`, within `tolerance` of where it is
    /// drawn (a pin, a weld's square, a slider's block): the last, so a
    /// child's over its parent's at the same point.
    pub fn joint_at(&self, q: [f64; 2], tolerance: f64) -> Option<usize> {
        self.joints
            .iter()
            .enumerate()
            .rev()
            .map(|(k, j)| (dist(j.at, q), k))
            .filter(|(d, _)| *d <= tolerance)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, k)| k)
    }

    /// What a press at `q` selects (ADR 0119): a joint where one is drawn,
    /// else the body on top there.
    pub fn part_at(&self, q: [f64; 2], tolerance: f64) -> Option<Part> {
        self.joint_at(q, tolerance)
            .map(Part::Joint)
            .or_else(|| self.body_at(q, tolerance).map(Part::Body))
    }

    /// The body at the world point `q`, within `tolerance` of its outline
    /// or (for a point, or a shape too thin to press) its centre and
    /// joint: the last drawn, so the one on top.
    pub fn body_at(&self, q: [f64; 2], tolerance: f64) -> Option<usize> {
        self.bodies.iter().rposition(|b| {
            inside(&b.outline, q)
                || near_edge(&b.outline, q, tolerance)
                || dist(b.centre, q) <= tolerance
        })
    }
}

#[derive(Default)]
struct Bounds(Option<[f64; 4]>);

impl Bounds {
    fn add(&mut self, [x, y]: [f64; 2]) {
        let b = self.0.get_or_insert([x, y, x, y]);
        *b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    }
    fn size(&self) -> f64 {
        self.0.map_or(0.0, |b| (b[2] - b[0]).max(b[3] - b[1]))
    }
    fn padded(&self, m: f64) -> [f64; 4] {
        let b = self.0.unwrap_or([0.0; 4]);
        [b[0] - m, b[1] - m, b[2] + m, b[3] + m]
    }
}

/// The world point `q` in the frame at `origin` turned by `angle`.
pub(crate) fn local(origin: [f64; 2], angle: f64, q: [f64; 2]) -> [f64; 2] {
    let (s, c) = angle.sin_cos();
    let d = [q[0] - origin[0], q[1] - origin[1]];
    [c * d[0] + s * d[1], -s * d[0] + c * d[1]]
}

/// An angle in (−π, π].
pub(crate) fn wrap(a: f64) -> f64 {
    let t = std::f64::consts::TAU;
    let w = a - t * (a / t).round();
    if w <= -std::f64::consts::PI {
        w + t
    } else {
        w
    }
}

pub(crate) fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Whether `q` is inside the closed polygon `poly` (even-odd).
fn inside(poly: &[[f64; 2]], q: [f64; 2]) -> bool {
    let mut odd = false;
    for (k, a) in poly.iter().enumerate() {
        let b = poly[(k + 1) % poly.len()];
        if (a[1] > q[1]) != (b[1] > q[1]) {
            let x = a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
            if q[0] < x {
                odd = !odd;
            }
        }
    }
    odd
}

fn near_edge(poly: &[[f64; 2]], q: [f64; 2], tolerance: f64) -> bool {
    poly.iter().enumerate().any(|(k, a)| {
        let b = poly[(k + 1) % poly.len()];
        let d = [b[0] - a[0], b[1] - a[1]];
        let l2 = d[0] * d[0] + d[1] * d[1];
        let t = if l2 > 0.0 {
            (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        dist([a[0] + t * d[0], a[1] + t * d[1]], q) <= tolerance
    })
}

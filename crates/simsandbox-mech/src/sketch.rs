//! A mechanism at its start pose, as its editor draws it (ADR 0116
//! point 3): each body's shape in the world, its centre of mass and its
//! joint; each joint's place, kind and, for a slider, its track. Pure
//! geometry, in metres with y up; the app's sketcher and `render
//! --definition` paint it, and `explain --definition` gives it as JSON.

use crate::block::Mechanism;
use crate::rows::{self, Row, Shape, GROUND};
use crate::tree::Pose;
use serde::{Deserialize, Serialize};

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
    /// For a joint on the ground, the ground's line: under a slider's body
    /// along its track, or under a pin or weld.
    pub ground: Option<[[f64; 2]; 2]>,
}

impl Sketch {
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
            let track = (kind == "prismatic").then(|| {
                let along = |d: f64| [zero[0] + cs * d, zero[1] + sn * d];
                let o = [poses[k].x - zero[0], poses[k].y - zero[1]];
                let q = cs * o[0] + sn * o[1];
                [along(q.min(0.0) - reach), along(q.max(0.0) + reach)]
            });
            let gap = 0.03 * reach;
            let ground = (parent.is_none()).then(|| match track {
                // Below the body it carries, on the track's right.
                Some([a, b]) => {
                    let n = [sn, -cs];
                    let below = bodies[k]
                        .outline
                        .iter()
                        .chain([&bodies[k].centre])
                        .map(|q| (q[0] - zero[0]) * n[0] + (q[1] - zero[1]) * n[1])
                        .fold(0.0, f64::max)
                        + gap;
                    let off = |q: [f64; 2]| [q[0] + n[0] * below, q[1] + n[1] * below];
                    [off(a), off(b)]
                }
                None => {
                    let at = [poses[k].x, poses[k].y - gap];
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
            });
        }
        for j in &joints {
            bounds.add(j.at);
            for [a, b] in j.track.iter().chain(&j.ground) {
                bounds.add(*a);
                bounds.add(*b);
            }
        }
        Ok(Sketch {
            bodies,
            joints,
            gravity: p[0],
            bounds: bounds.padded(0.1 * reach),
        })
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

fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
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

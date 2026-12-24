//! The mechanism's default picture (ADR 0114 point 5), `bodies`: built from
//! its rows, as a template (ADR 0113) its block offers. Each body's frame is
//! composed as the tree composes it (`tree::placement`): the joint's frame
//! at its point in the parent, turned by its turn, then the body's moved by
//! the joint's coordinate (turned for a revolute joint, slid along x for a
//! prismatic one). The template computes nothing: the coordinates are the
//! block's ports and the geometry its parameters, bound by name.

use crate::rows::{self, Row, Shape};
use crate::tree::Kind;
use serde_json::{json, Map, Value};

/// The picture's name.
pub const BODIES: &str = "bodies";

/// The template drawing these rows' bodies.
pub fn bodies(rows: &[Row]) -> Value {
    let mut inputs = Map::new();
    let mut frames = Map::new();
    let mut layers = Vec::new();
    // Sliders' tracks, under every body.
    let mut tracks = Vec::new();
    let mut input = |name: String, unit: &str, description: String| {
        inputs.insert(name, json!({"unit": unit, "description": description}));
    };
    for r in rows {
        let (b, j) = (&r.name, &r.joint);
        let kind = Kind::from(r.kind);
        for (n, u, d) in [
            (
                format!("{j}_at_x"),
                "m",
                "the joint's point, x in the parent's frame",
            ),
            (
                format!("{j}_at_y"),
                "m",
                "the joint's point, y in the parent's frame",
            ),
            (
                format!("{j}_turn"),
                "rad",
                "the joint frame's turn from the parent's",
            ),
            (
                format!("{b}_centre_x"),
                "m",
                "the centre of mass, x in the body's frame",
            ),
            (
                format!("{b}_centre_y"),
                "m",
                "the centre of mass, y in the body's frame",
            ),
        ] {
            input(n, u, d.to_string());
        }
        let joint_frame = format!("{j}_joint");
        let mut jf = json!({"x": format!("${j}_at_x"), "y": format!("${j}_at_y"), "angle": format!("${j}_turn")});
        if r.parent != "ground" {
            jf["in"] = json!(r.parent);
        }
        frames.insert(joint_frame.clone(), jf);
        if kind == Kind::Prismatic {
            // Its stops (ADR 0117): a bar across the track at each; the
            // track between them when both are given.
            let limits = r.limits.unwrap_or_default();
            let mut stop = |k: usize, n: &str| {
                limits[k].map(|_| {
                    let name = format!("{j}_{n}");
                    input(name.clone(), "m", format!("joint {j}'s {n} stop"));
                    format!("${name}")
                })
            };
            let (lo, hi) = (stop(0, "lower"), stop(1, "upper"));
            match (&lo, &hi) {
                (Some(lo), Some(hi)) => tracks
                    .push(json!({"draw": "segments", "in": joint_frame, "bind": {
                    "x1": lo, "y1": 0, "x2": hi, "y2": 0, "width": 2.0, "colour": "grey"}})),
                _ => tracks.push(json!({"draw": "boxes", "in": joint_frame, "bind": {
                    "x": 0, "y": 0, "width": "$track", "height": 0.012, "colour": "grey"}})),
            }
            for at in lo.iter().chain(&hi) {
                tracks.push(json!({"draw": "boxes", "in": joint_frame, "bind": {
                    "x": at, "y": 0, "width": 0.04, "height": 0.2, "colour": "grey"}}));
            }
        }
        let body = match rows::words(kind) {
            Some((q, _, _)) => {
                let coordinate = format!("{j}_{q}");
                let (unit, slot) = if kind == Kind::Revolute {
                    ("rad", "angle")
                } else {
                    ("m", "x")
                };
                input(coordinate.clone(), unit, format!("joint {j}'s {q}"));
                json!({"in": joint_frame, slot: format!("${coordinate}")})
            }
            None => json!({"in": joint_frame}),
        };
        frames.insert(b.clone(), body);
        let (cx, cy) = (format!("${b}_centre_x"), format!("${b}_centre_y"));
        // Its shape true to size (ADR 0116 point 2); a body without one as
        // a stick from the joint to its centre of mass and a disc there.
        let mut size = |col: &str, what: &str| {
            let n = format!("{b}_{col}");
            input(n.clone(), "m", format!("{b}'s {what}"));
            format!("${n}")
        };
        let shaped = match r.shape() {
            Shape::Point => {
                layers.push(
                    json!({"draw": "segments", "in": b, "grab": "$hand", "bind": {
                    "x1": 0, "y1": 0, "x2": cx, "y2": cy, "width": "$width", "colour": "$colour"}}),
                );
                layers.push(json!({"draw": "discs", "in": b, "grab": "$hand", "bind": {
                    "x": cx, "y": cy, "radius": "$size", "colour": "$colour", "outline": "$outline"}}));
                false
            }
            Shape::Rod { .. } => {
                let (ex, ey) = (size("end_x", "far end, x"), size("end_y", "far end, y"));
                let w = size("width", "thickness");
                layers.push(json!({"draw": "rods", "in": b, "grab": "$hand", "bind": {
                    "x1": 0, "y1": 0, "x2": ex, "y2": ey, "width": w, "colour": "$colour", "outline": "$outline"}}));
                true
            }
            Shape::Box { .. } => {
                let (w, h) = (
                    size("size_x", "side along x"),
                    size("size_y", "side along y"),
                );
                layers.push(json!({"draw": "boxes", "in": b, "grab": "$hand", "bind": {
                    "x": cx, "y": cy, "width": w, "height": h, "colour": "$colour", "outline": "$outline"}}));
                true
            }
            Shape::Disc { .. } => {
                let radius = size("radius", "radius");
                layers.push(json!({"draw": "discs", "in": b, "grab": "$hand", "bind": {
                    "x": cx, "y": cy, "radius": radius, "angle": 0, "colour": "$colour", "outline": "$outline"}}));
                true
            }
        };
        if shaped {
            // Where its mass is centred.
            layers.push(json!({"draw": "points", "in": b, "bind": {
                "x": cx, "y": cy, "size": 5.0, "colour": "grey"}}));
        }
        // The joint.
        layers.push(json!({"draw": "points", "in": b, "bind": {
            "x": 0, "y": 0, "size": 7.0, "colour": "grey"}}));
    }
    input(
        "hand".into(),
        "",
        "the pointer a press on a body grabs with: bind an input.pointer block to grab".into(),
    );
    inputs["hand"]["kind"] = json!("pointer");
    tracks.extend(layers);
    let layers = tracks;
    let offers: Vec<&String> = rows.iter().map(|r| &r.name).collect();
    json!({
        "type": "plot.scene",
        "unit": "m",
        "description": "Each body as its shape, true to size (a body without one as a stick from its joint to its centre of mass and a disc there), a dot at its joint, in its frame composed from the joints; each slider's track along its axis, between its stops where it has both, with a bar at each stop",
        "inputs": inputs,
        "params": {
            "colour": {"value": "orange", "description": "the bodies' colour"},
            "outline": {"value": "black", "description": "the line around each body's shape, to tell them apart"},
            "width": {"value": 3.0, "description": "the sticks' width, in screen points (bodies without a shape)"},
            "size": {"value": 0.05, "unit": "m", "description": "the centres' radius (bodies without a shape)"},
            "track": {"value": 5.0, "unit": "m", "description": "the length a slider's track is drawn, centred on its zero"}
        },
        "frames": frames,
        "offers": offers,
        "layers": layers,
    })
}

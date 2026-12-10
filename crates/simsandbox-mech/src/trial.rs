//! Try (ADR 0116 point 7): the mechanism run alone for a few seconds,
//! under gravity, its inputs at their defaults, as its editor animates it.
//! Nothing is recorded: the frames are the bodies' poses, and
//! [`Sketch::moved`] draws the sketch at one of them.

use crate::block::build;
use crate::sketch::Sketch;
use crate::tree::Pose;
use simsandbox_core::block::{StepContext, StepIo};
use simsandbox_core::registry::{BlockConfig, MethodSettings};

/// A trial: each body's pose `[x, y, angle]` every `every` seconds, from
/// the start.
#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    pub every: f64,
    pub frames: Vec<Vec<[f64; 3]>>,
    /// Why it ended early, if it did (numbers that grew without bound).
    pub stopped: Option<String>,
}

/// Run the mechanism `name` of `lines` (its rows, one JSON object each)
/// for `seconds` with the method `method` (`rk4` when empty), its
/// parameters at their defaults but those `value` gives, in steps of `dt`,
/// keeping a frame every `keep` steps.
pub fn trial(
    name: &str,
    lines: &[String],
    method: &str,
    value: impl Fn(&str) -> Option<f64>,
    seconds: f64,
    dt: f64,
    keep: usize,
) -> Result<Trial, String> {
    let rows = crate::rows::read(lines)?;
    let mech = crate::block::Mechanism::new(name, &rows, &Default::default())?;
    let c = BlockConfig {
        method: MethodSettings::new(if method.is_empty() { "rk4" } else { method }),
        definition: lines.to_vec(),
        ..BlockConfig::default()
    };
    let mut block = build(name, &c).map_err(|e| e.to_string())?;
    let mut p = mech.defaults();
    for (k, n) in mech.param_names().enumerate() {
        if let Some(v) = value(n).filter(|v| v.is_finite()) {
            p[k] = v;
        }
    }
    if block.spec().params.len() != p.len() {
        return Err("the mechanism's parameters do not match its block's".into());
    }
    let mut x = vec![0.0; block.spec().states.len()];
    block.init(&p, &mut x).map_err(|e| e.to_string())?;
    let mut y = vec![0.0; block.spec().output_len()];
    let mut rows_out = vec![Vec::new(); 6];
    let mut poses: Vec<Pose> = Vec::new();
    let frame = |x: &[f64], poses: &mut Vec<Pose>| {
        mech.poses(x, &p, poses);
        poses
            .iter()
            .map(|q| [q.x, q.y, q.angle])
            .collect::<Vec<_>>()
    };
    let mut frames = vec![frame(&x, &mut poses)];
    let keep = keep.max(1);
    let steps = (seconds / dt).round() as usize;
    let mut stopped = None;
    for k in 0..steps {
        let step = block.do_step(
            StepContext {
                t: k as f64 * dt,
                dt,
                step: k as u64,
                seed: 0,
            },
            StepIo {
                params: &p,
                inputs: &[],
                state: &mut x,
                outputs: &mut y,
                tables: &mut [],
                population_inputs: &[],
                population_outputs: &mut rows_out,
            },
        );
        if let Err(e) = step {
            stopped = Some(e.to_string());
            break;
        }
        if !x.iter().all(|v| v.is_finite()) {
            stopped = Some(format!(
                "its numbers grew without bound at t = {:.3} s",
                (k + 1) as f64 * dt
            ));
            break;
        }
        if (k + 1) % keep == 0 {
            frames.push(frame(&x, &mut poses));
        }
    }
    Ok(Trial {
        every: dt * keep as f64,
        frames,
        stopped,
    })
}

impl Sketch {
    /// The sketch with its bodies at `poses` (`[x, y, angle]` each, in row
    /// order) instead of their start: each body's drawing moved rigidly
    /// with it, each joint with its parent (a track on a body rides on it),
    /// the ground still. Without handles: it is only drawn.
    pub fn moved(&self, poses: &[[f64; 3]]) -> Sketch {
        // Each body's move from its start pose: a turn by `da` about its
        // start origin, then to its new origin.
        let moves: Vec<_> = self
            .bodies
            .iter()
            .zip(poses)
            .map(|(b, p)| (b.origin, b.angle, [p[0], p[1]], p[2]))
            .collect();
        let apply = |k: Option<usize>, q: [f64; 2]| -> [f64; 2] {
            let Some(&(o, a, n, b)) = k.and_then(|k| moves.get(k)) else {
                return q;
            };
            let (s, c) = (b - a).sin_cos();
            let d = [q[0] - o[0], q[1] - o[1]];
            [n[0] + c * d[0] - s * d[1], n[1] + s * d[0] + c * d[1]]
        };
        let turn = |k: Option<usize>| k.and_then(|k| moves.get(k)).map_or(0.0, |m| m.3 - m.1);
        let mut out = self.clone();
        for (k, b) in out.bodies.iter_mut().enumerate() {
            let at = Some(k);
            b.outline.iter_mut().for_each(|q| *q = apply(at, *q));
            b.centre = apply(at, b.centre);
            b.origin = apply(at, b.origin);
            b.angle += turn(at);
        }
        for j in &mut out.joints {
            let parent = self.bodies.iter().position(|b| b.name == j.parent);
            j.at = apply(Some(j.row), j.at);
            j.zero = apply(parent, j.zero);
            j.parent_origin = apply(parent, j.parent_origin);
            j.parent_angle += turn(parent);
            if let Some(t) = j.track.as_mut() {
                *t = t.map(|q| apply(parent, q));
            }
            if let Some(g) = j.ground.as_mut() {
                *g = g.map(|q| apply(parent, q));
            }
            for s in &mut j.stops {
                s.mark = s.mark.map(|q| apply(parent, q));
            }
        }
        out.handles.clear();
        out
    }
}

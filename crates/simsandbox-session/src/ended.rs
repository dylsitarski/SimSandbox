//! Where a run of a model that is not exact ended (ADR 0126 point 6), for
//! its run file, and how far from it a replay ends.

use simsandbox_core::block::Shape;
use simsandbox_core::graph::BlockId;
use simsandbox_core::sim::Simulator;
use simsandbox_file::runs::Number;
pub use simsandbox_file::runs::{Compared, Level, RunEnd};
use std::collections::BTreeMap;

/// Where the run of `sim`, whose blocks are `ids`, is now: `None` if its
/// model is exact.
pub(crate) fn of(sim: &Simulator, ids: &BTreeMap<String, BlockId>) -> Option<RunEnd> {
    let model = sim.model();
    let specs = ids
        .iter()
        .filter_map(|(n, id)| Some((n, *id, model.block(*id).ok()?.spec())));
    let level = specs.clone().map(|(_, _, s)| s.exactness).max()?;
    let mut outputs = BTreeMap::new();
    for (name, id, spec) in specs {
        for p in spec.outputs().filter(|p| p.shape == Shape::Scalar) {
            if let Some([v]) = sim.output(id, &p.name) {
                outputs.insert(format!("{name}.{}", p.name), Number(*v));
            }
        }
    }
    let versions = |label: String| {
        let runs = simsandbox_plugins::process::versions(&label)?;
        Some((label, runs))
    };
    Some(RunEnd {
        exactness: Level::of(level)?,
        system: std::env::consts::OS.into(),
        processor: std::env::consts::ARCH.into(),
        programs: model.programs().into_iter().filter_map(versions).collect(),
        t: sim.time(),
        outputs,
    })
}

/// The recorded end of the run being replayed, until the replay is there.
#[derive(Debug, Clone, Default)]
pub(crate) struct Expected(Option<Box<RunEnd>>);

impl Expected {
    pub fn new(end: Option<Box<RunEnd>>) -> Self {
        Self(end)
    }

    /// How far the replay ends from it, once, as a step takes `sim` there.
    pub fn met(
        &mut self,
        sim: &Simulator,
        ids: &BTreeMap<String, BlockId>,
        eps: f64,
    ) -> Option<Compared> {
        let t = sim.time();
        let end = self.0.take_if(|e| t >= e.t - eps)?;
        // Replaced by an exact version of its model, it has nothing to say.
        let now = of(sim, ids)?;
        Some(match (t - end.t).abs() <= eps {
            true => end.compare(&now),
            false => unmet(&end, "no step of the replay ended then"),
        })
    }

    /// The replay is over: what to say if it did not get there.
    pub fn over(&mut self, t: f64) -> Option<Compared> {
        let end = self.0.take()?;
        let short = crate::session::short;
        Some(unmet(
            &end,
            &format!("the replay ended at t = {}", short(t)),
        ))
    }
}

fn unmet(end: &RunEnd, why: &str) -> Compared {
    Compared {
        text: format!(
            "not compared with the values recorded at t = {}: {why}",
            crate::session::short(end.t)
        ),
        same: false,
    }
}

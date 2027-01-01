//! Going on through an edit (ADR 0125 point 4): a session of the edited
//! model takes the place of the one running, at its time and from its
//! state, and keeps what it recorded.

use super::probes::Probes;
use super::{short, Session};
use crate::renames::{form, matches, Renames};
use crate::undo::{same_measure, value_in, values_changed};
use simsandbox_core::block::Shape;
use simsandbox_core::graph::Model;
use simsandbox_core::sim::{Origin, Point};
use simsandbox_core::units::Unit;
use simsandbox_core::SimError;
use simsandbox_file::{BlockEntry, ModelFile};
use simsandbox_views::History;
use std::collections::BTreeMap;

/// What a session hands the one that takes its place ([`Session::pass_on`]).
pub struct Passed {
    point: Point,
    /// Programs the run goes on with (ADR 0126 point 5).
    _held: Vec<simsandbox_plugins::process::Held>,
    /// Its model: flat, and as written when the edited one was made of it.
    flat: ModelFile,
    seen: ModelFile,
    /// The values set since, by key: each with the one before.
    since: Vec<(String, f64, f64)>,
    /// Its model's own value of each thing its schedule sets.
    base: Vec<(String, f64)>,
    data: BTreeMap<String, String>,
    measures: Measures,
    renames: Renames,
    history: History,
    probes: Probes,
    /// The run is at its start, or does not run in time: there is nothing
    /// to go on from.
    starts: bool,
}

/// The unit and shape of every output, by `block.port`.
type Measures = BTreeMap<String, (Unit, Shape)>;

/// What became of a run as an edited model took its place.
#[derive(Debug, Clone, PartialEq)]
pub enum Became {
    /// It goes on from time `t`; `started` are the states with no value
    /// before, which start.
    WentOn { t: f64, started: Vec<String> },
    /// It starts again, and why, where that is to be said.
    Restarted { why: Option<String> },
}

impl std::fmt::Display for Became {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Became::WentOn { t, started } => {
                write!(f, "goes on from t = {}", short(*t))?;
                match started.len() {
                    0 => Ok(()),
                    1..=3 => write!(f, "; new: {}", started.join(", ")),
                    n => write!(f, "; new: {} and {} more", started[..3].join(", "), n - 3),
                }
            }
            Became::Restarted { why: None } => write!(f, "restarted"),
            Became::Restarted { why: Some(w) } => write!(f, "restarted: {w}"),
        }
    }
}

/// Every output's unit and shape.
fn measures(flat: &ModelFile, s: &Session) -> Measures {
    let model: &Model = s.sim.model();
    let mut out = Measures::new();
    for b in &flat.blocks {
        let Ok(block) = model.block(s.ids[&b.name]) else {
            continue;
        };
        for p in block.spec().outputs() {
            out.insert(format!("{}.{}", b.name, p.name), (p.unit, p.shape));
        }
    }
    out
}

/// The block and the port of a recorded name (`car/body.x[0]`), and what
/// follows them.
fn parts(name: &str) -> Option<(&str, &str, &str)> {
    let (block, port) = name.split_once('.')?;
    let end = port.find('[').unwrap_or(port.len());
    Some((block, &port[..end], &port[end..]))
}

/// What each block of a model was in the version before.
struct Origins {
    /// By block now.
    blocks: BTreeMap<String, Origin>,
}

impl Origins {
    fn find(p: &Passed, new: &Session) -> Self {
        let old: BTreeMap<&str, &BlockEntry> = (p.flat.blocks.iter())
            .map(|b| (b.name.as_str(), b))
            .collect();
        let mut was: BTreeMap<&str, &BlockEntry> = BTreeMap::new();
        for b in &new.flat.blocks {
            let then = p.renames.block(&b.name);
            if let Some(o) = then.and_then(|n| old.get(n.as_str()).copied()) {
                was.insert(&b.name, o);
            }
        }
        // Blocks renamed inside a used model kept in a file of its own:
        // those left over at the same place.
        let place = |n: &str| n.rsplit_once('/').map(|(p, _)| p.to_string());
        let taken: Vec<&str> = was.values().map(|o| o.name.as_str()).collect();
        let mut gone: BTreeMap<String, Vec<&BlockEntry>> = BTreeMap::new();
        for b in p
            .flat
            .blocks
            .iter()
            .filter(|b| !taken.contains(&b.name.as_str()))
        {
            if let Some(at) = place(&b.name) {
                gone.entry(at).or_default().push(b);
            }
        }
        let mut fresh: BTreeMap<String, Vec<&BlockEntry>> = BTreeMap::new();
        for b in new
            .flat
            .blocks
            .iter()
            .filter(|b| !was.contains_key(b.name.as_str()))
        {
            if let Some(at) = place(&b.name).and_then(|at| p.renames.block(&at)) {
                fresh.entry(at).or_default().push(b);
            }
        }
        for (at, f) in &fresh {
            if let Some(g) = gone.get(at) {
                for (i, j) in matches(g, f) {
                    was.insert(&f[j].name, g[i]);
                }
            }
        }
        let files = |data: &BTreeMap<String, String>, block: &str| -> Vec<(String, String)> {
            let of = format!("{block}.");
            data.iter()
                .filter_map(|(k, v)| Some((k.strip_prefix(&of)?.to_string(), v.clone())))
                .collect()
        };
        let mut blocks = BTreeMap::new();
        for b in &new.flat.blocks {
            let Some(o) = was.get(b.name.as_str()) else {
                continue;
            };
            let spec = new.sim.model().block(new.ids[&b.name]).map(|b| b.spec());
            let mut states: Vec<(String, String)> = Vec::new();
            for s in spec.iter().flat_map(|s| &s.states) {
                let now = s.split_once('[').map_or(s.as_str(), |(n, _)| n);
                let then = p.renames.state(&b.name, now);
                if then != now && states.last().is_none_or(|(_, n)| n != now) {
                    states.push((then, now.to_string()));
                }
            }
            let same = form(b) == form(o) && files(&new.data, &b.name) == files(&p.data, &o.name);
            let origin = Origin {
                block: o.name.clone(),
                unchanged: same,
                states,
            };
            blocks.insert(b.name.clone(), origin);
        }
        Self { blocks }
    }

    /// What an output recorded now as `name` was recorded as, if it was
    /// the same quantity.
    fn recorded(&self, name: &str, p: &Passed, now: &Measures) -> Option<String> {
        let Some((block, port, rest)) = parts(name) else {
            // A filter's own.
            return Some(name.to_string());
        };
        let Some(o) = self.blocks.get(block) else {
            // Not a block's, or a new one's.
            let new = now.keys().any(|k| parts(k).is_some_and(|k| k.0 == block));
            return (!new).then(|| name.to_string());
        };
        let then = o.states.iter().find(|(_, n)| n == port);
        let port_then = then.map_or(port, |(t, _)| t);
        let measured = |m: &Measures, b: &str, port: &str| m.get(&format!("{b}.{port}")).copied();
        let same = measured(&p.measures, &o.block, port_then) == measured(now, block, port);
        same.then(|| format!("{}.{port_then}{rest}", o.block))
    }
}

impl Session {
    /// Hand over where the run is and what it recorded, for a session of
    /// the model as edited, which was made of this one as `seen` with
    /// `renames`. This session is not to be run on.
    pub fn pass_on(&mut self, seen: &ModelFile, renames: Renames) -> Result<Passed, String> {
        self.flush(true);
        // What is due now acts before the edit does.
        if self.time() > 0.0 {
            self.apply_due();
        }
        let point = self.sim.point().map_err(|e| e.to_string())?;
        let held = (point.blocks.iter())
            .filter_map(|b| simsandbox_plugins::process::held(b.memory.as_deref()?))
            .collect();
        self.sync_file()?;
        let start = self.time() == 0.0 && self.sim.step_count() == 0;
        let untimed = self.timeless || self.iterates || self.unevaluated;
        let measures = measures(&self.flat, self);
        Ok(Passed {
            point,
            _held: held,
            since: values_changed(seen, &self.file),
            seen: seen.clone(),
            flat: self.flat.clone(),
            base: self.track.base().to_vec(),
            data: self.data.clone(),
            measures,
            renames,
            history: self.recording.take(),
            probes: std::mem::take(&mut self.probes),
            starts: start || untimed,
        })
    }

    /// Take the place of the session that passed this on (ADR 0125 point
    /// 4): go on from its time, each state in both versions with its value,
    /// or, where that cannot be, start again. With studies in it this waits
    /// for [`Session::evaluate`], which a caller can show and give up.
    pub fn take_over(&mut self, passed: Passed) {
        if self.timeless || self.iterates || passed.starts {
            // What was set on the run since the edit was made.
            self.take_since(&passed);
            self.became = Some(Became::Restarted { why: None });
            if !self.unevaluated {
                let _ = self.restart();
            }
            return;
        }
        let studies = self.unevaluated;
        self.passed = Some(Box::new(passed));
        if !studies {
            // It says itself what fails.
            let _ = self.go_on();
        }
    }

    /// What became of the run whose place this session took, once.
    pub fn take_became(&mut self) -> Option<Became> {
        self.became.take()
    }

    /// Whether another session's run is still to be gone on from.
    pub(super) fn is_waiting(&self) -> bool {
        self.passed.is_some()
    }

    /// Values set on the run since the edited model was made of it, where
    /// the edits left them alone.
    fn take_since(&mut self, p: &Passed) {
        for (key, was, now) in &p.since {
            let Some(here) = p.renames.key_now(&self.file, key) else {
                continue;
            };
            let kept = value_in(&self.file, &here).is_some_and(|v| v.to_bits() == was.to_bits());
            if kept && same_measure(&p.seen, key, &self.file, &here) {
                let _ = self.set_value(&here, *now);
            }
        }
    }

    /// Go on from the run passed on. Given up in a study, it can be tried
    /// again.
    pub(super) fn go_on(&mut self) -> Result<(), SimError> {
        let Some(mut p) = self.passed.take() else {
            return Ok(());
        };
        // The values as the model is written, not as its own start left
        // them.
        self.set_base();
        self.take_since(&p);
        let origins = Origins::find(&p, self);
        let rewired = self.flat.connections != p.flat.connections
            || self.file.run.loops != p.seen.run.loops
            || origins.blocks.iter().any(|(now, o)| *now != o.block);
        let of = |name: &str| origins.blocks.get(name).cloned();
        let went = match self.sim.go_on_from(&p.point, &of, rewired) {
            Ok(w) => w,
            Err(e) if crate::run::given_up(&e) => {
                self.passed = Some(p);
                return Err(SimError::Block(e));
            }
            Err(why) => {
                self.became = Some(Became::Restarted { why: Some(why) });
                self.set_base();
                self.unevaluated = false;
                return self.restart();
            }
        };
        self.unevaluated = false;
        let (t, eps) = (self.time(), self.eps());
        // What the schedule sets starts from the model's own values, unless
        // the edits set them.
        for k in 0..self.track.base().len() {
            let key = self.track.base()[k].0.clone();
            let is = |b: &&(String, f64)| {
                p.renames.key_now(&self.file, &b.0).as_deref() == Some(key.as_str())
            };
            let Some((was, v)) = p.base.iter().find(is) else {
                continue;
            };
            if value_in(&self.file, &key) == value_in(&p.seen, was) {
                self.track.base_mut()[k].1 = *v;
            }
        }
        let now = measures(&self.flat, self);
        let probes = std::mem::take(&mut p.probes);
        let mut history = std::mem::replace(&mut p.history, History::new(Vec::new()));
        let then = |name: &str| origins.recorded(name, &p, &now);
        self.probes.go_on(probes, (t, eps), &then);
        self.update_probe_io();
        self.settle_at(t, eps);
        let sample = self.sample_now();
        // Under the names things have now, without what is gone.
        let names: BTreeMap<String, &str> = self
            .catalogue
            .layout_names()
            .filter_map(|n| Some((then(n)?, n)))
            .collect();
        history.rename(|old| names.get(old).map(|n| n.to_string()));
        self.recording.go_on(history, &sample, eps, &self.catalogue);
        self.became = Some(Became::WentOn {
            t,
            started: went.started,
        });
        Ok(())
    }

    /// Go on from `at`, where a run file's run did (ADR 0125 point 4).
    pub(super) fn go_on_at(&mut self, at: &Point) -> Result<(), String> {
        self.set_base();
        go_on_at(&mut self.sim, at)?;
        let (t, eps) = (self.time(), self.eps());
        self.settle_at(t, eps);
        self.recording.restart();
        self.probes.restart();
        self.record();
        Ok(())
    }

    /// What the schedule sets, as the model is written.
    fn set_base(&mut self) {
        for (key, value) in self.track.base().to_vec() {
            let _ = self.set_value(&key, value);
        }
    }

    /// The run is at `t` as this version of its model: what a restart does
    /// at the start.
    fn settle_at(&mut self, t: f64, eps: f64) {
        self.track.clear_recorded();
        self.track.go_on(t, eps);
        if let Err(e) = self.capture_start() {
            self.warnings.push(e);
        }
        match self.sim.point() {
            Ok(p) => self.went_on = Some(p),
            Err(e) => self.warnings.push(e.to_string()),
        }
        self.rewind.restart(&self.sim);
        self.stop_at = (self.file.run.t_end)
            .or_else(|| crate::run::data_end(self.sim.model()))
            .filter(|&end| end > t + eps);
    }

    /// The time this run went on from as this version of its model, if it
    /// did.
    pub fn went_on_at(&self) -> Option<f64> {
        self.went_on.as_ref().map(|p| p.t)
    }
}

/// Take a simulator of a run file's model to where the run went on from.
pub(crate) fn go_on_at(
    sim: &mut simsandbox_core::sim::Simulator,
    at: &Point,
) -> Result<(), String> {
    let same = |name: &str| {
        Some(Origin {
            block: name.to_string(),
            unchanged: true,
            states: Vec::new(),
        })
    };
    let count = sim.model().len();
    if at.blocks.len() != count {
        return Err(format!(
            "the run goes on from t = {} with {} blocks, and the model has {count}",
            short(at.t),
            at.blocks.len()
        ));
    }
    sim.go_on_from(at, &same, false)
        .map(|_| ())
        .map_err(|e| format!("the run cannot go on from t = {}: {e}", short(at.t)))
}

#[cfg(test)]
mod tests;

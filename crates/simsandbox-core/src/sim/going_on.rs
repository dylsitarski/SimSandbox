//! Going on through an edit (ADR 0125 point 4): a run's state by names,
//! and a new version of the model, or the same one read again, going on
//! from it at the same time.

use super::{Kept, Simulator, Snapshot};
use crate::block::{BlockSpec, Shape};
use crate::graph::Clock;
use crate::table::Table;
use crate::units::Unit;
use crate::{Result, SimError};
use std::collections::BTreeMap;

/// Where a run is, by its Blocks' names: what another version of its
/// model goes on from ([`Simulator::go_on_from`]).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Point {
    pub t: f64,
    /// Steps taken.
    pub step: u64,
    /// The step's length without clocks; not a number if not known.
    pub dt: f64,
    /// With several clocks: each one's time and steps.
    pub clocks: Vec<(f64, u128)>,
    /// The clocks themselves, to compare; empty if not known.
    pub defined: Vec<Clock>,
    pub blocks: Vec<BlockPoint>,
    /// The activated parts (ADR 0088).
    pub parts: Vec<PartPoint>,
}

/// One Block at a [`Point`]: its state, tables and outputs, and what it
/// read.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BlockPoint {
    pub name: String,
    /// Its states' names; empty if they are the Block's own, in order.
    pub states: Vec<String>,
    /// The unit and shape of the states it gives as outputs, by name
    /// without an element's index.
    pub measures: BTreeMap<String, (Unit, Shape)>,
    pub state: Vec<f64>,
    pub tables: Vec<TablePoint>,
    /// Empty if not known, and then taken to be as they are.
    pub params: Vec<f64>,
    pub outputs: Vec<f64>,
    pub population_outputs: Vec<Vec<f64>>,
    /// With several clocks: its inputs as it last took them.
    pub inputs: Vec<f64>,
    pub population_inputs: Vec<Vec<f64>>,
    /// What it keeps beside its state (ADR 0123 point 5).
    pub memory: Option<Vec<u8>>,
    /// The outputs it solves equations for (ADR 0127): name, unit, values.
    pub solved: Vec<(String, Unit, Vec<f64>)>,
    /// Its clock, by place.
    pub clock: usize,
}

/// A Block's table at a [`Point`], with its columns' names.
#[derive(Debug, Clone, PartialEq)]
pub struct TablePoint {
    pub name: String,
    pub columns: Vec<String>,
    pub table: Table,
}

/// An activated part at a [`Point`]: its signals as last read (NaN before
/// they were), how often it started again and whether it is held.
#[derive(Debug, Clone, PartialEq)]
pub struct PartPoint {
    pub name: String,
    pub signals: [f64; 2],
    pub starts: u64,
    pub held: bool,
}

/// Which Block of the version before one of the new version was.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Origin {
    /// Its name then.
    pub block: String,
    /// It is defined as it was, apart from its parameters' values.
    pub unchanged: bool,
    /// States renamed since: the name then and now, without indices.
    pub states: Vec<(String, String)>,
}

/// What came of going on: what did not keep a value, and starts.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WentOn {
    /// States new to the model, or in another unit now, as `block.state`;
    /// a Block's name where all of it starts.
    pub started: Vec<String>,
}

/// A state's name without an element's index: `u` of `u[3]`.
fn base(state: &str) -> &str {
    state.split_once('[').map_or(state, |(b, _)| b)
}

/// How many states share each base name.
fn sizes<'a>(states: impl Iterator<Item = &'a String>) -> BTreeMap<&'a str, usize> {
    let mut n = BTreeMap::new();
    for s in states {
        *n.entry(base(s)).or_insert(0) += 1;
    }
    n
}

/// The unit and shape of each state an output copies.
fn measures(spec: &BlockSpec) -> BTreeMap<String, (Unit, Shape)> {
    let of = |p: &crate::block::PortSpec| {
        let state = spec.states.get(p.state?)?;
        Some((base(state).to_string(), (p.unit, p.shape)))
    };
    spec.outputs().filter_map(of).collect()
}

impl Simulator {
    /// Where the run is, for another version of its model to go on from.
    /// A parameter changed since the last step acts first, as the next
    /// step would have it.
    pub fn point(&mut self) -> Result<Point> {
        self.refresh()?;
        let several = !self.model.clocks.is_empty();
        let mut blocks = Vec::with_capacity(self.model.blocks.len());
        for (b, block) in self.model.blocks.iter().enumerate() {
            let spec = block.spec();
            let tables = spec.tables.iter().zip(&self.tables[b]);
            let taken = |v: &Vec<f64>| if several { v.clone() } else { Vec::new() };
            blocks.push(BlockPoint {
                name: spec.name.clone(),
                states: spec.states.clone(),
                measures: measures(spec),
                state: self.states[b].clone(),
                tables: tables
                    .map(|(s, t)| TablePoint {
                        name: s.name.clone(),
                        columns: s.columns.clone(),
                        table: t.clone(),
                    })
                    .collect(),
                params: self.model.params[b].clone(),
                outputs: self.outputs[b].clone(),
                population_outputs: self.population_outputs[b].clone(),
                inputs: taken(&self.inputs[b]),
                population_inputs: match several {
                    true => self.population_inputs[b].clone(),
                    false => Vec::new(),
                },
                memory: block.as_memory().map(|m| m.save()).transpose()?,
                solved: self.solved(b),
                clock: self.model.clock_of.get(b).copied().unwrap_or(0),
            });
        }
        let clocks = self.clock_t.iter().copied();
        Ok(Point {
            t: self.t,
            step: self.step,
            dt: self.dt,
            clocks: clocks.zip(self.clock_taken.iter().copied()).collect(),
            defined: self.model.clocks.clone(),
            blocks,
            parts: self
                .model
                .activations
                .iter()
                .zip(self.gates.iter().zip(&self.starts))
                .map(|(a, (&signals, &starts))| PartPoint {
                    name: a.name.clone(),
                    signals,
                    starts,
                    held: a.members.first().is_some_and(|m| self.held[m.0]),
                })
                .collect(),
        })
    }

    /// Go on from `at`, where another version of the model was: the time
    /// stays, and each state in both versions keeps its value. `origin`
    /// says which Block of that version one of this was, if any;
    /// `rewired`, that connections differ between them.
    ///
    /// Nothing is computed again for what did not change, so a model that
    /// goes on from itself gives the same bits as one never stopped. A
    /// new state starts from its starting value, and so does one in
    /// another unit now, and a Block with a memory of its own that
    /// changed. Refused, with the reason, where the run cannot go on: its
    /// clocks differ, or a state's size or a table's columns. The
    /// simulator is then to be restarted.
    pub fn go_on_from(
        &mut self,
        at: &Point,
        origin: &dyn Fn(&str) -> Option<Origin>,
        rewired: bool,
    ) -> std::result::Result<WentOn, String> {
        let clocks = &self.model.clocks;
        if at.clocks.len() != clocks.len() || (!at.defined.is_empty() && at.defined != *clocks) {
            return Err("its clocks changed".into());
        }
        let fail = |e: SimError| e.to_string();
        let mut out = WentOn::default();
        let n = self.model.blocks.len();
        // A step of another length is another `dt` for what reads it.
        if self.dt.is_nan() {
            self.dt = at.dt;
        }
        let other_step = !at.dt.is_nan() && at.dt != self.dt;
        let mut snap = Snapshot {
            t: at.t,
            step: at.step,
            states: Vec::with_capacity(n),
            tables: Vec::with_capacity(n),
            outputs: Vec::with_capacity(n),
            kept: vec![Kept::All; n],
            population_outputs: Vec::with_capacity(n),
            params: self.model.params.clone(),
            clocks: at.clocks.clone(),
            inputs: Vec::new(),
            population_inputs: Vec::new(),
            gates: self.gates.clone(),
            starts: vec![0; self.starts.len()],
            held: vec![false; n],
            memories: vec![None; n],
        };
        snap.gates.fill([f64::NAN; 2]);
        let several = !clocks.is_empty();
        // Blocks computed again, and those with something that starts.
        let mut changed = vec![false; n];
        let mut starts = vec![false; n];
        for b in 0..n {
            let spec = self.model.blocks[b].spec().clone();
            let of = origin(&spec.name);
            let was = of
                .as_ref()
                .and_then(|o| at.blocks.iter().find(|x| x.name == o.block));
            let (Some(o), Some(was)) = (of, was) else {
                if !spec.states.is_empty() || !spec.tables.is_empty() {
                    out.started.push(spec.name.clone());
                }
                (changed[b], starts[b]) = (true, true);
                self.start_here(b, at, None, &mut snap).map_err(fail)?;
                continue;
            };
            if several && !at.defined.is_empty() && was.clock != self.model.clock_of[b] {
                return Err(format!("{} is on another clock", spec.name));
            }
            let same = o.unchanged
                && was.outputs.len() == self.outputs[b].len()
                && was.population_outputs.len() == self.population_outputs[b].len();
            // Its memory goes with it only if it is the same block.
            let memory = self.model.blocks[b].as_memory().is_some();
            if memory && !same {
                out.started.push(spec.name.clone());
                (changed[b], starts[b]) = (true, true);
                self.start_here(b, at, None, &mut snap).map_err(fail)?;
                continue;
            }
            let keep = Keep::of(&spec, was, &o)?;
            for s in &keep.started {
                out.started.push(format!("{}.{s}", spec.name));
            }
            let driven = &self.driven[b];
            let values = &self.model.params[b];
            let same_values = was.params.is_empty()
                || (was.params.len() == values.len()
                    && (0..values.len())
                        .filter(|i| !driven.contains(i))
                        .all(|i| was.params[i].to_bits() == values[i].to_bits()));
            changed[b] = !(same && same_values) || other_step && self.reads_dt(b);
            starts[b] = !keep.started.is_empty();
            if starts[b] {
                self.start_here(b, at, Some(&keep), &mut snap)
                    .map_err(fail)?;
            } else {
                snap.states.push(keep.all_states());
                snap.tables.push(keep.tables.clone());
            }
            if same {
                snap.outputs.truncate(b);
                snap.population_outputs.truncate(b);
                snap.outputs.push(was.outputs.clone());
                snap.population_outputs.push(was.population_outputs.clone());
                snap.memories[b] = was.memory.clone().map(Ok);
            } else if !starts[b] {
                snap.outputs.push(self.outputs[b].clone());
                snap.population_outputs
                    .push(vec![Vec::new(); self.population_outputs[b].len()]);
            }
            if several && same {
                let fits = was.inputs.len() == self.inputs[b].len()
                    && was.population_inputs.len() == self.population_inputs[b].len();
                if fits {
                    self.inputs[b].clone_from(&was.inputs);
                    self.population_inputs[b].clone_from(&was.population_inputs);
                    // Driven parameters as it last took them (ADR 0075).
                    for (j, &i) in self.driven[b].iter().enumerate() {
                        snap.params[b][i] = self.inputs[b][self.n_in[b] + j];
                    }
                } else {
                    changed[b] = true;
                }
            }
        }
        if several {
            snap.inputs.clone_from(&self.inputs);
            snap.population_inputs.clone_from(&self.population_inputs);
        }
        let mut parts = true;
        for (k, a) in self.model.activations.iter().enumerate() {
            let Some(p) = at.parts.iter().find(|p| p.name == a.name) else {
                parts = false;
                continue;
            };
            snap.gates[k] = p.signals;
            snap.starts[k] = p.starts;
            for m in &a.members {
                snap.held[m.0] = p.held;
            }
        }
        self.restore(&snap);
        let gone = at.blocks.len() != n;
        if !(rewired || gone || !parts || changed.contains(&true)) {
            return Ok(out);
        }
        // Something changed: it acts now, whatever the clocks, as a
        // changed parameter does.
        self.active.fill(true);
        for &b in self.solving.iter().filter(|&&b| changed[b]) {
            let of = origin(&self.model.blocks[b].spec().name);
            let was = of.and_then(|o| at.blocks.iter().find(|x| x.name == o.block));
            if let Some(was) = was {
                self.search_on(b, was);
            }
        }
        let compute = |sim: &mut Self, b: usize| {
            if sim.late[b] {
                return Ok(());
            }
            sim.outputs_of_block(b, sim.time_of(b))
        };
        for b in (0..n).filter(|&b| changed[b]) {
            compute(self, b).map_err(fail)?;
        }
        self.resolve(at.t).map_err(fail)?;
        self.exchange();
        self.keep_solutions();
        // What starts from a driven value starts from it as it is now.
        let starting: Vec<usize> = (self.starting.iter().copied())
            .filter(|&b| starts[b])
            .collect();
        if !starting.is_empty() {
            let origins: Vec<Option<Keep>> = starting
                .iter()
                .map(|&b| {
                    let spec = self.model.blocks[b].spec().clone();
                    let o = origin(&spec.name)?;
                    let was = at.blocks.iter().find(|x| x.name == o.block)?;
                    let memory = self.model.blocks[b].as_memory().is_some();
                    (!memory).then(|| Keep::of(&spec, was, &o).ok()).flatten()
                })
                .collect();
            self.start_driven(&starting, at.t, &mut |sim, b| {
                sim.init_block(b, false)?;
                let k = starting.iter().position(|&x| x == b).expect("it starts");
                if let Some(keep) = &origins[k] {
                    keep.put(&mut sim.states[b], &mut sim.tables[b]);
                }
                compute(sim, b)
            })
            .map_err(fail)?;
            self.keep_solutions();
        }
        Ok(out)
    }

    /// The outputs block `b` solves for, as they are.
    fn solved(&self, b: usize) -> Vec<(String, Unit, Vec<f64>)> {
        let block = &self.model.blocks[b];
        let Some(u) = block.as_unknowns() else {
            return Vec::new();
        };
        let (ports, spec) = (u.ports(), block.spec());
        let mut at = 0;
        let mut out = Vec::new();
        for p in spec.outputs() {
            let end = at + p.shape.len();
            if ports.contains(&p.name) {
                out.push((p.name.clone(), p.unit, self.outputs[b][at..end].to_vec()));
            }
            at = end;
        }
        out
    }

    /// Block `b`, which changed, searches from the solutions `was` had for
    /// the unknowns still there.
    fn search_on(&self, b: usize, was: &BlockPoint) {
        let Some(u) = self.model.blocks[b].as_unknowns() else {
            return;
        };
        let mut outputs = vec![f64::NAN; self.outputs[b].len()];
        let mut at = 0;
        for p in self.model.blocks[b].spec().outputs() {
            let n = p.shape.len();
            let old = was.solved.iter().find(|s| s.0 == p.name && s.1 == p.unit);
            if let Some((_, _, v)) = old.filter(|s| s.2.len() == n) {
                outputs[at..at + n].copy_from_slice(v);
            }
            at += n;
        }
        u.start_from(&outputs);
    }

    /// The time block `b` computes at: its clock's, or the model's.
    fn time_of(&self, b: usize) -> f64 {
        let clock = self.model.clock_of.get(b).copied().unwrap_or(0);
        match self.model.clocks.get(clock) {
            Some(c) if !c.on_data => self.clock_t[clock],
            _ => self.t,
        }
    }

    /// Block `b` as it starts, with what `keep` keeps, put in `snap`.
    fn start_here(
        &mut self,
        b: usize,
        at: &Point,
        keep: Option<&Keep>,
        snap: &mut Snapshot,
    ) -> Result<()> {
        debug_assert_eq!(snap.states.len(), b, "blocks in order, at {}", at.t);
        self.init_block(b, true)?;
        if let Some(k) = keep {
            k.put(&mut self.states[b], &mut self.tables[b]);
        }
        snap.states.push(self.states[b].clone());
        snap.tables.push(self.tables[b].clone());
        snap.outputs.push(self.outputs[b].clone());
        snap.population_outputs
            .push(vec![Vec::new(); self.population_outputs[b].len()]);
        Ok(())
    }
}

/// What a Block keeps of what it was: a value per state it had, its
/// tables, and the names of what starts.
struct Keep {
    states: Vec<Option<f64>>,
    tables: Vec<Table>,
    started: Vec<String>,
}

impl Keep {
    fn of(spec: &BlockSpec, was: &BlockPoint, o: &Origin) -> std::result::Result<Self, String> {
        let mut started: Vec<String> = Vec::new();
        let states = if was.states.is_empty() || was.states == spec.states && o.states.is_empty() {
            if was.state.len() != spec.states.len() {
                return Err(format!(
                    "{} has {} states and had {}",
                    spec.name,
                    spec.states.len(),
                    was.state.len()
                ));
            }
            was.state.iter().map(|&v| Some(v)).collect()
        } else {
            // Each state's name then.
            let then = |s: &str| -> String {
                let b = base(s);
                match o.states.iter().find(|(_, new)| new == b) {
                    Some((old, _)) => format!("{old}{}", &s[b.len()..]),
                    None => s.to_string(),
                }
            };
            let renamed = |s: &str| o.states.iter().any(|(old, _)| old == base(s));
            let (had, has) = (sizes(was.states.iter()), sizes(spec.states.iter()));
            for (name, n) in &has {
                if let Some(m) = had.get(then(name).as_str()).filter(|m| *m != n) {
                    return Err(format!(
                        "the size of {}.{name} changed from {m} to {n}",
                        spec.name
                    ));
                }
            }
            let at: BTreeMap<&str, f64> = was
                .states
                .iter()
                .map(String::as_str)
                .zip(was.state.iter().copied())
                .collect();
            let mut out = Vec::with_capacity(spec.states.len());
            for s in &spec.states {
                let old = then(s);
                // A name another state had before it was renamed is new.
                let v = match old == *s && renamed(s) {
                    true => None,
                    false => at.get(old.as_str()).copied(),
                };
                out.push(v);
            }
            out
        };
        let mut states: Vec<Option<f64>> = states;
        // Measured otherwise: another shape is another size, another unit
        // another quantity.
        let now = measures(spec);
        for (name, (unit, shape)) in &now {
            let old = o.states.iter().find(|(_, new)| new == name);
            let Some((u, s)) = was.measures.get(old.map_or(name, |(old, _)| old)) else {
                continue;
            };
            if s != shape {
                return Err(format!("the size of {}.{name} changed", spec.name));
            }
            if u != unit {
                for (v, s) in states.iter_mut().zip(&spec.states) {
                    if base(s) == name {
                        *v = None;
                    }
                }
            }
        }
        for (v, s) in states.iter().zip(&spec.states) {
            if v.is_none() && started.last().is_none_or(|l| l != base(s)) {
                started.push(base(s).to_string());
            }
        }
        let mut tables = Vec::with_capacity(spec.tables.len());
        for t in &spec.tables {
            let Some(old) = was.tables.iter().find(|x| x.name == t.name) else {
                return Err(format!("{} has a new table {}", spec.name, t.name));
            };
            let mut columns = Vec::with_capacity(t.columns.len());
            for c in &t.columns {
                let Some(k) = old.columns.iter().position(|x| x == c) else {
                    return Err(format!("{} has a new column {}.{c}", spec.name, t.name));
                };
                columns.push(old.table.column(k).to_vec());
            }
            let (ids, next) = (old.table.ids().to_vec(), old.table.next_id());
            let table = Table::from_parts(ids, columns, next, old.table.version());
            tables.push(table.expect("columns of one table"));
        }
        Ok(Self {
            states,
            tables,
            started,
        })
    }

    /// Every state's value, when none starts.
    fn all_states(&self) -> Vec<f64> {
        self.states.iter().map(|v| v.unwrap_or(f64::NAN)).collect()
    }

    fn put(&self, state: &mut [f64], tables: &mut Vec<Table>) {
        for (x, v) in state.iter_mut().zip(&self.states) {
            if let Some(v) = v {
                *x = *v;
            }
        }
        tables.clone_from(&self.tables);
    }
}

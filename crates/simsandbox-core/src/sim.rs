//! The co-simulation master and the kernel-owned state store.
//!
//! v0 master: fixed communication step, Jacobi-style exchange (every Block
//! sees the outputs from the end of the previous step). Fused groups
//! (ADR 0023) are advanced as one system, with connections inside the group
//! resolved at every evaluation. Adaptive steps, iteration and rollback
//! build on this; see the roadmap.

use crate::block::{
    At, Block, Causality, Changes, Lanes, MethodLabels, Shape, StepContext, StepIo, TimeSemantics,
    LANES,
};
use crate::graph::{population_index, port_offset, BlockId, Model};
use crate::loops::{Ask, Link, LoopSolver, OutputPlan, Part, RowsLink};
use crate::table::Table;
use crate::{Result, SimError};
use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod going_on;
pub use going_on::{BlockPoint, Origin, PartPoint, Point, TablePoint, WentOn};

/// A saved point in a run, used for rewind and branching: time, every
/// Block's state, tables, outputs and parameter values. Outputs that can
/// be had again exactly from the state are left out (ADR 0063).
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub t: f64,
    step: u64,
    states: Vec<Vec<f64>>,
    tables: Vec<Vec<Table>>,
    /// Per Block: the outputs kept, as `kept` says.
    outputs: Vec<Vec<f64>>,
    kept: Vec<Kept>,
    population_outputs: Vec<Vec<Vec<f64>>>,
    params: Vec<Vec<f64>>,
    /// With several clocks: each clock's time and steps, and every input,
    /// since inputs are taken only at their block's instants.
    clocks: Vec<(f64, u128)>,
    inputs: Vec<Vec<f64>>,
    population_inputs: Vec<Vec<Vec<f64>>>,
    /// Activated parts' signals as last read, how often each started
    /// again, and which blocks are held (ADR 0088).
    gates: Vec<[f64; 2]>,
    starts: Vec<u64>,
    held: Vec<bool>,
    /// Per Block: what it keeps beside its state (ADR 0123 point 5), or
    /// why it could not be had.
    memories: Vec<Option<Result<Vec<u8>>>>,
}

/// Whether two runs of numbers are the same, bit for bit.
fn bits_equal(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
}

/// What a fused group's step came to: a loop not solved, else why a
/// member's equations failed (ADR 0123 point 8), else what the solver
/// says, which may only be that it met a NaN those gave.
fn check_step<T>(looped: Option<SimError>, members: &[&dyn Block], done: Result<T>) -> Result<T> {
    let mut why = None;
    // Every member is asked, so none keeps an old failure.
    for b in members {
        if let Some(e) = b.as_equations().and_then(|eq| eq.failure()) {
            why.get_or_insert(SimError::Block(e));
        }
    }
    match looped.or(why) {
        Some(e) => Err(e),
        None => done,
    }
}

/// Which of a Block's outputs a snapshot keeps (ADR 0063).
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kept {
    /// All of them.
    All,
    /// All but those copying its state, which are restored from it.
    ButCopies,
    /// None: they depend on its state and parameters only and are
    /// computed again from them, as checked when the snapshot was taken.
    None,
}

/// A route from a variable-length output to a variable-length input
/// (ADR 0034).
struct PopulationRoute {
    from_block: usize,
    from_index: usize,
    to_block: usize,
    to_index: usize,
    factor: f64,
    /// A table's rows (a `RowsFrame`), else a population.
    rows: bool,
}

impl PopulationRoute {
    /// Copy `from` to `to`, applying the unit's factor to the values only:
    /// a rows frame's version and ids come first (`RowsFrame`).
    fn copy(&self, from: &[f64], to: &mut Vec<f64>) {
        to.clear();
        let head = match self.rows {
            true => from.get(1).map_or(0, |&n| 2 + n as usize).min(from.len()),
            false => 0,
        };
        if self.factor == 1.0 {
            to.extend_from_slice(from);
        } else {
            to.extend_from_slice(&from[..head]);
            to.extend(from[head..].iter().map(|v| self.factor * v));
        }
    }
}

/// One resolved route from an output slice to an input slice.
struct Route {
    from_block: usize,
    from_offset: usize,
    to_block: usize,
    to_offset: usize,
    len: usize,
    factor: f64,
}

/// How one fused group is wired: where each member's state sits in the
/// combined state, and the connections between members.
struct GroupPlan {
    /// Block index and state offset of each member.
    members: Vec<(usize, usize)>,
    /// Per member: its number of states and of output values, from its
    /// spec, which does not change during a run.
    sizes: Vec<(usize, usize)>,
    /// Per member: its inputs' length and its driven parameters (ADR 0075),
    /// held in its inputs after them.
    driven: Vec<(usize, Vec<usize>)>,
    len: usize,
    /// Routes between members, with `from_block`/`to_block` as member
    /// positions in `members`.
    internal: Vec<Route>,
    /// Feedthrough outputs among the members, ordered, with their loops.
    outputs: OutputPlan,
    /// What [`OutputPlan::together`] gives: the members of each set that
    /// comes to rest together, as one system.
    together: Vec<GroupPlan>,
    /// What solves the loops among the members.
    solver: Option<Arc<dyn LoopSolver>>,
}

/// What block `b` is to those wired to it at the same instant.
fn part_of(model: &Model, b: usize) -> Part {
    let block = &model.blocks[b];
    let spec = block.spec();
    let when = || {
        let within = model.activations.iter().enumerate();
        let within = within.filter(|(_, a)| a.members.iter().any(|m| m.0 == b));
        let clock = model.clock_of.get(b).copied().unwrap_or(0);
        std::iter::once(clock)
            .chain(within.map(|(i, _)| i))
            .collect()
    };
    if block.as_steady().is_some() {
        return Part::Steady(when(), block.method().name.clone());
    }
    let formulas = block.as_equations().is_some()
        && block.as_memory().is_none()
        && spec.states.is_empty()
        && spec.tables.is_empty()
        && spec.time == TimeSemantics::Stateless
        && !spec.ports.iter().any(|p| p.shape.is_variable());
    if formulas {
        Part::Formulas(when())
    } else {
        Part::Alone
    }
}

/// `block`, or what moves in one that gives where that comes to rest.
fn moving(block: &dyn Block) -> &dyn Block {
    block.as_steady().map_or(block, |s| s.moving())
}

impl Route {
    fn link(&self) -> Link {
        Link {
            from: self.from_block,
            from_offset: self.from_offset,
            to: self.to_block,
            to_offset: self.to_offset,
            len: self.len,
            factor: self.factor,
        }
    }
}

impl GroupPlan {
    /// For the blocks `ids`; with `at_rest` those that give where a system
    /// comes to rest are that system.
    fn new(model: &Model, ids: Vec<usize>, at_rest: bool, routes: &[Route]) -> Result<Self> {
        let block = |b: usize| match at_rest {
            true => moving(model.blocks[b].as_ref()),
            false => model.blocks[b].as_ref(),
        };
        let mut members = Vec::new();
        let mut sizes = Vec::new();
        let mut len = 0;
        for &b in &ids {
            let spec = block(b).spec();
            members.push((b, len));
            sizes.push((spec.states.len(), spec.output_len()));
            len += spec.states.len();
        }
        let position = |b: usize| ids.iter().position(|&m| m == b);
        let internal = routes
            .iter()
            .filter_map(|r| {
                Some(Route {
                    from_block: position(r.from_block)?,
                    to_block: position(r.to_block)?,
                    ..*r
                })
            })
            .collect::<Vec<Route>>();
        let driven: Vec<(usize, Vec<usize>)> = ids
            .iter()
            .map(|&b| (block(b).spec().input_len(), model.driven_params(b)))
            .collect();
        let units: Vec<(&crate::block::BlockSpec, &str, &[usize])> = ids
            .iter()
            .zip(&driven)
            .map(|(&b, (_, d))| {
                let spec = block(b).spec();
                (spec, spec.name.as_str(), d.as_slice())
            })
            .collect();
        let links: Vec<Link> = internal.iter().map(Route::link).collect();
        let parts: Vec<Part> = ids
            .iter()
            .map(|&b| match at_rest {
                true => Part::Alone,
                false => part_of(model, b),
            })
            .collect();
        let outputs = OutputPlan::new(&units, &links, &[], &parts)?;
        drop(units);
        let together = Self::together(model, &outputs, |u| ids[u], routes)?;
        Ok(Self {
            members,
            sizes,
            driven,
            len,
            outputs,
            internal,
            together,
            solver: model.loops.clone(),
        })
    }

    /// The systems `plan` follows to rest, `id` giving a unit's block.
    fn together(
        model: &Model,
        plan: &OutputPlan,
        id: impl Fn(usize) -> usize,
        routes: &[Route],
    ) -> Result<Vec<Self>> {
        let of = |units: &Vec<usize>| {
            let ids = units.iter().map(|&u| id(u)).collect();
            Self::new(model, ids, true, routes)
        };
        plan.together().iter().map(of).collect()
    }

    /// Where the members come to rest together at `t` (ADR 0127 point 4):
    /// their outputs there are left in the scratch this gives. `whole` has
    /// the blocks that give where a system comes to rest as they are.
    fn settle(&self, whole: &Members<'_>, t: f64) -> Result<GroupScratch> {
        let members = Members {
            blocks: whole.blocks.iter().map(|b| moving(*b)).collect(),
            params: whole.params.clone(),
            held: whole.held.clone(),
        };
        let given = |k: usize, u: &[f64]| -> Vec<f64> {
            let (n, driven) = &self.driven[k];
            let mut p = members.params[k].to_vec();
            for (j, &i) in driven.iter().enumerate() {
                p[i] = u[n + j];
            }
            p
        };
        let of = |k: usize| self.members[k].1..self.members[k].1 + self.sizes[k].0;
        let steady = || {
            let all = whole.blocks.iter().enumerate();
            all.filter_map(|(k, b)| Some((k, b.as_steady()?)))
        };
        let mut x = vec![0.0; self.len];
        for (k, s) in steady() {
            s.start(&given(k, members.held[k]), &mut x[of(k)]);
        }
        let failed = RefCell::new(None);
        let cell = RefCell::new(GroupScratch::default());
        let rhs = |t: f64, x: &[f64], dx: &mut [f64]| {
            if let Err(e) = self.rhs(&members, t, x, dx, &mut cell.borrow_mut()) {
                dx.fill(f64::NAN);
                failed.borrow_mut().get_or_insert(e);
            }
        };
        let along = |t: f64, x: &[f64], by: &[Lanes], dx: &mut [Lanes]| {
            self.along(&members, t, x, by, dx, &mut cell.borrow_mut())
                .is_ok()
        };
        let system = crate::fusion::GroupSystem {
            rates: &rhs,
            along: self.has_along(&members).then_some(&along as _),
        };
        let name = |i: usize| {
            let k = (0..self.members.len()).rfind(|&k| of(k).contains(&i));
            let spec = members.blocks[k.unwrap_or(0)].spec();
            format!(
                "{}.{}",
                spec.name,
                spec.states[i - of(k.unwrap_or(0)).start]
            )
        };
        let (_, first) = steady().next().expect("one comes to rest");
        let done = first.settle(&system, &name, t, &mut x);
        // What a member could not compute says more than its NaN; where
        // the search went on past it, it is of no matter.
        // Every member is asked, so that none tells of it later.
        let equations = members.blocks.iter().filter_map(|b| b.as_equations());
        let unsolved: Vec<String> = equations.filter_map(|e| e.failure()).collect();
        if let Err(e) = done {
            let why = failed.borrow_mut().take();
            let unsolved = unsolved.into_iter().next().map(SimError::Block);
            return Err(why.or(unsolved).unwrap_or(e));
        }
        let mut dx = vec![0.0; self.len];
        let mut scratch = GroupScratch::default();
        self.rhs(&members, t, &x, &mut dx, &mut scratch)?;
        for (k, s) in steady() {
            let u = &scratch.us[k];
            s.settled(t, &u[..self.driven[k].0], &given(k, u), &x[of(k)]);
        }
        Ok(scratch)
    }

    /// The combined `dx/dt`. Member outputs first, from state, parameters
    /// and the inputs held since the last exchange; then feedthrough
    /// outputs made consistent with the inputs from inside the group, loops
    /// solved (ADR 0040); then every member's inputs from inside the group
    /// (or held, from outside), and the right-hand sides.
    /// The members' blocks, parameters and held inputs are given in member
    /// order, so a group can be advanced with its own members only.
    fn rhs(
        &self,
        members: &Members<'_>,
        t: f64,
        x: &[f64],
        dx: &mut [f64],
        scratch: &mut GroupScratch,
    ) -> Result<()> {
        let Members {
            blocks,
            params,
            held,
        } = members;
        let m = self.members.len();
        let GroupScratch {
            us,
            ys,
            ps,
            computed,
            ..
        } = scratch;
        for v in [&mut *us, &mut *ys, &mut *ps] {
            if v.len() < m {
                v.resize_with(m, Vec::new);
            }
        }
        for k in 0..m {
            us[k].clear();
            us[k].extend_from_slice(held[k]);
            ys[k].clear();
            ys[k].resize(self.sizes[k].1, 0.0);
        }
        let state = |k: usize| {
            let off = self.members[k].1;
            &x[off..off + self.sizes[k].0]
        };
        // A member's parameters with the driven ones as its inputs give
        // them (ADR 0075), in `buf`; its own when none is driven.
        let driven = &self.driven;
        let with = |k: usize, u: &[f64], buf: &mut Vec<f64>| -> bool {
            let (n, d) = &driven[k];
            if d.is_empty() {
                return false;
            }
            buf.clear();
            buf.extend_from_slice(params[k]);
            for (j, &i) in d.iter().enumerate() {
                buf[i] = u[n + j];
            }
            true
        };
        for k in 0..m {
            if let Some(eq) = blocks[k].as_equations() {
                let n = driven[k].0;
                let p: &[f64] = if with(k, &us[k], &mut ps[k]) {
                    &ps[k]
                } else {
                    params[k]
                };
                eq.outputs(t, state(k), &us[k][..n], p, &mut ys[k]);
            }
        }
        if !self.outputs.is_empty() {
            self.outputs.solve(
                self.solver.as_deref(),
                &mut ys[..m],
                &mut us[..m],
                &mut |ask| {
                    let (k, u, y) = match ask {
                        Ask::Outputs {
                            unit,
                            inputs,
                            outputs,
                        } => (unit, inputs, outputs),
                        Ask::Together {
                            place,
                            inputs,
                            outputs,
                        } => {
                            let units = &self.outputs.together()[place];
                            let these = Members {
                                blocks: units.iter().map(|&k| blocks[k]).collect(),
                                params: units.iter().map(|&k| params[k]).collect(),
                                held: units.iter().map(|&k| &inputs[k][..]).collect(),
                            };
                            let found = self.together[place].settle(&these, t)?;
                            for (&k, y) in units.iter().zip(&found.ys) {
                                outputs[k].copy_from_slice(y);
                            }
                            return Ok(());
                        }
                    };
                    if let Some(eq) = blocks[k].as_equations() {
                        let n = driven[k].0;
                        let p: &[f64] = if with(k, u, &mut ps[k]) {
                            &ps[k]
                        } else {
                            params[k]
                        };
                        eq.outputs(t, state(k), &u[..n], p, y);
                    }
                    Ok(())
                },
                computed,
            )?;
        }
        for r in &self.internal {
            for i in 0..r.len {
                us[r.to_block][r.to_offset + i] = r.factor * ys[r.from_block][r.from_offset + i];
            }
        }
        for (k, &(_, off)) in self.members.iter().enumerate() {
            let n = self.sizes[k].0;
            if let Some(eq) = blocks[k].as_equations() {
                let ni = driven[k].0;
                let p: &[f64] = if with(k, &us[k], &mut ps[k]) {
                    &ps[k]
                } else {
                    params[k]
                };
                eq.rhs(t, state(k), &us[k][..ni], p, &mut dx[off..off + n]);
            }
        }
        Ok(())
    }
}

impl GroupPlan {
    /// Whether some member has exact derivatives, and no system at rest
    /// between several members stands in the way.
    fn has_along(&self, members: &Members<'_>) -> bool {
        self.together.is_empty() && members.blocks.iter().any(|b| b.as_derivatives().is_some())
    }

    /// The changes `dx` of the combined rates with the changes `by` of the
    /// combined state, at `x` (ADR 0127 point 5): each member's given by
    /// its [`Derivatives`](crate::block::Derivatives), or by one small
    /// step of what it is given; passed on along the connections in the
    /// order [`GroupPlan::rhs`] computes them.
    fn along(
        &self,
        members: &Members<'_>,
        t: f64,
        x: &[f64],
        by: &[Lanes],
        dx: &mut [Lanes],
        scratch: &mut GroupScratch,
    ) -> Result<()> {
        // The values everywhere first: `rhs` leaves each member's inputs
        // and outputs.
        let mut rates = std::mem::take(&mut scratch.along.rates);
        rates.resize(self.len, 0.0);
        let done = self.rhs(members, t, x, &mut rates, scratch);
        scratch.along.rates = rates;
        done?;
        const STILL: Lanes = [0.0; LANES];
        let m = self.members.len();
        let GroupScratch { us, ys, along, .. } = scratch;
        let AlongScratch {
            us: du,
            ys: dy,
            ps: dp,
            computed,
            ..
        } = along;
        for v in [&mut *du, &mut *dy, &mut *dp] {
            v.resize_with(m, Vec::new);
        }
        for k in 0..m {
            du[k].clear();
            du[k].resize(us[k].len(), STILL);
            dy[k].clear();
            dy[k].resize(self.sizes[k].1, STILL);
        }
        let run = |k: usize, du: &[Lanes], dp: &mut Vec<Lanes>, out: &mut [Lanes], rates: bool| {
            let Some(eq) = members.blocks[k].as_equations() else {
                out.fill(STILL);
                return;
            };
            let (ni, driven) = &self.driven[k];
            let (off, n) = (self.members[k].1, self.sizes[k].0);
            let mut p = members.params[k].to_vec();
            dp.clear();
            if !driven.is_empty() {
                dp.resize(p.len(), STILL);
                for (j, &i) in driven.iter().enumerate() {
                    p[i] = us[k][ni + j];
                    dp[i] = du[ni + j];
                }
            }
            let at = At {
                t,
                x: &x[off..off + n],
                u: &us[k][..*ni],
                p: &p,
            };
            let by = Changes {
                x: &by[off..off + n],
                u: &du[..*ni],
                p: dp,
            };
            match members.blocks[k].as_derivatives() {
                Some(d) if rates => d.rhs_along(at, by, out),
                Some(d) => d.outputs_along(at, by, out),
                None => stepped(eq, at, by, out, rates),
            }
        };
        // As `rhs`: outputs from the state, then feedthrough ones in
        // their order, then the inputs, then the rates.
        for k in 0..m {
            run(k, &du[k], &mut dp[k], &mut dy[k], false);
        }
        let solver = self.solver.as_deref();
        let given = self
            .outputs
            .along(solver, ys, dy, du, computed, &mut |k, du, out| {
                run(k, du, &mut dp[k], out, false)
            });
        if !given {
            dx.fill([f64::NAN; LANES]);
            return Ok(());
        }
        for r in &self.internal {
            for i in 0..r.len {
                du[r.to_block][r.to_offset + i] =
                    dy[r.from_block][r.from_offset + i].map(|v| r.factor * v);
            }
        }
        for (k, &(_, off)) in self.members.iter().enumerate() {
            let n = self.sizes[k].0;
            run(k, &du[k], &mut dp[k], &mut dx[off..off + n], true);
        }
        Ok(())
    }
}

/// The changes of `eq`'s rates (or outputs) by taking each set of changes
/// as one small step: for equations without exact derivatives.
fn stepped(
    eq: &dyn crate::block::Equations,
    at: At<'_>,
    by: Changes<'_>,
    out: &mut [Lanes],
    rates: bool,
) {
    let eval = |x: &[f64], u: &[f64], p: &[f64], y: &mut [f64]| {
        if rates {
            eq.rhs(at.t, x, u, p, y)
        } else {
            eq.outputs(at.t, x, u, p, y)
        }
    };
    let moved = |v: &[f64], d: &[Lanes], l: usize| -> Vec<f64> {
        let mut v = v.to_vec();
        v.iter_mut().zip(d).for_each(|(v, d)| *v += d[l]);
        v
    };
    let (mut y0, mut y1) = (vec![0.0; out.len()], vec![0.0; out.len()]);
    eval(at.x, at.u, at.p, &mut y0);
    for l in 0..LANES {
        if [by.x, by.u, by.p]
            .iter()
            .all(|d| d.iter().all(|d| d[l] == 0.0))
        {
            out.iter_mut().for_each(|o| o[l] = 0.0);
            continue;
        }
        eval(
            &moved(at.x, by.x, l),
            &moved(at.u, by.u, l),
            &moved(at.p, by.p, l),
            &mut y1,
        );
        for (o, (a, b)) in out.iter_mut().zip(y1.iter().zip(&y0)) {
            o[l] = a - b;
        }
    }
}

/// A fused group's members, in member order: their blocks, parameters
/// and held inputs.
struct Members<'a> {
    blocks: Vec<&'a dyn Block>,
    params: Vec<&'a [f64]>,
    held: Vec<&'a [f64]>,
}

/// What a unit advances of one fused group: its plan and solver, its
/// members' slots and its working arrays.
type GroupWork<'a> = (
    &'a GroupPlan,
    &'a mut Box<dyn crate::fusion::GroupSolver>,
    Vec<Slot<'a>>,
    &'a mut GroupScratch,
);

/// A fused group's working arrays for its right-hand side, kept between
/// evaluations: each member's inputs, outputs and (when some are driven)
/// parameters, a member's outputs as its output plan computes them, and
/// the combined state.
#[derive(Default)]
struct GroupScratch {
    us: Vec<Vec<f64>>,
    ys: Vec<Vec<f64>>,
    ps: Vec<Vec<f64>>,
    computed: Vec<f64>,
    /// The combined state the solver advances.
    x: Vec<f64>,
    along: AlongScratch,
}

/// [`GroupPlan::along`]'s working arrays: the changes of each member's
/// inputs (its driven parameters after them), outputs and parameters, and
/// of a member's outputs as its output plan computes them.
#[derive(Default)]
struct AlongScratch {
    us: Vec<Vec<Lanes>>,
    ys: Vec<Vec<Lanes>>,
    ps: Vec<Vec<Lanes>>,
    computed: Vec<Lanes>,
    /// The rates, which the values are computed for and nobody reads.
    rates: Vec<f64>,
}

/// One Block's part of the run, lent to a unit of work (ADR 0066 step 6).
struct Slot<'a> {
    block: &'a mut Box<dyn Block>,
    params: &'a [f64],
    /// Its inputs, its driven parameters after them (ADR 0075).
    inputs: &'a [f64],
    n_in: usize,
    state: &'a mut Vec<f64>,
    outputs: &'a mut Vec<f64>,
    tables: &'a mut Vec<Table>,
    pin: &'a [Vec<f64>],
    pout: &'a mut Vec<Vec<f64>>,
}

/// What one clock steps between instants: its blocks and its fused
/// groups, which touch nothing another clock's do.
struct Unit<'a> {
    clock: usize,
    t0: f64,
    dt: f64,
    step: u64,
    blocks: Vec<(Slot<'a>, u64)>,
    groups: Vec<GroupWork<'a>>,
}

impl Unit<'_> {
    /// Step every block from `t0` over `dt`, then advance each group and
    /// compute its members' outputs.
    fn step(self) -> Result<()> {
        let (t0, dt) = (self.t0, self.dt);
        for (slot, seed) in self.blocks {
            slot.block.do_step(
                StepContext {
                    t: t0,
                    dt,
                    step: self.step,
                    seed,
                },
                StepIo {
                    params: slot.params,
                    inputs: &slot.inputs[..slot.n_in],
                    state: slot.state,
                    outputs: slot.outputs,
                    tables: slot.tables,
                    population_inputs: slot.pin,
                    population_outputs: slot.pout,
                },
            )?;
        }
        for (plan, solver, mut members, scratch) in self.groups {
            // The combined state, in an array kept between steps.
            let mut x = std::mem::take(&mut scratch.x);
            x.clear();
            x.reserve(plan.len);
            for m in &members {
                x.extend_from_slice(m.state);
            }
            {
                let group = Members {
                    blocks: members.iter().map(|m| m.block.as_ref()).collect(),
                    params: members.iter().map(|m| m.params).collect(),
                    held: members.iter().map(|m| m.inputs).collect(),
                };
                let failed = RefCell::new(None);
                let scratch = RefCell::new(&mut *scratch);
                let rhs = |t: f64, x: &[f64], dx: &mut [f64]| {
                    let s = &mut **scratch.borrow_mut();
                    if let Err(e) = plan.rhs(&group, t, x, dx, s) {
                        dx.fill(f64::NAN);
                        failed.borrow_mut().get_or_insert(e);
                    }
                };
                let along = |t: f64, x: &[f64], by: &[Lanes], dx: &mut [Lanes]| {
                    let s = &mut **scratch.borrow_mut();
                    plan.along(&group, t, x, by, dx, s).is_ok()
                };
                let system = crate::fusion::GroupSystem {
                    rates: &rhs,
                    along: plan.has_along(&group).then_some(&along as _),
                };
                // Members with guards have the step cut where one is
                // crossed (ADR 0117).
                let parts: Vec<crate::events::Guarded<'_>> = members
                    .iter()
                    .zip(&plan.members)
                    .filter_map(|(m, &(_, off))| {
                        Some(crate::events::Guarded {
                            events: m.block.as_events()?,
                            params: m.params,
                            offset: off,
                            len: m.state.len(),
                        })
                    })
                    .collect();
                let mut step = |t: f64, h: f64, x: &mut [f64]| solver.advance(&system, t, h, x);
                let done = crate::events::advance_located(&mut step, &parts, t0, dt, &mut x);
                check_step(failed.into_inner(), &group.blocks, done)?;
            }
            for (m, &(_, off)) in members.iter_mut().zip(&plan.members) {
                let n = m.state.len();
                m.state.copy_from_slice(&x[off..off + n]);
                m.block.compute_outputs(
                    t0 + dt,
                    StepIo {
                        params: m.params,
                        inputs: &m.inputs[..m.n_in],
                        state: m.state,
                        outputs: m.outputs,
                        tables: m.tables,
                        population_inputs: m.pin,
                        population_outputs: m.pout,
                    },
                )?;
            }
            scratch.x = x;
        }
        Ok(())
    }
}

/// One system of equations a model steps ([`Simulator::systems`]), at the
/// state it is in now.
pub struct System<'a> {
    sim: &'a Simulator,
    /// How a fused group is wired; `None` for a block on its own.
    plan: Option<&'a Arc<GroupPlan>>,
    members: Vec<BlockId>,
    method: &'a crate::block::MethodSpec,
}

impl System<'_> {
    pub fn members(&self) -> &[BlockId] {
        &self.members
    }

    /// The method that steps it.
    pub fn method(&self) -> &crate::block::MethodSpec {
        self.method
    }

    /// The step it takes, where its clock gives one: `None` with one clock
    /// (the step given to [`Simulator::step`]) and on listed times.
    pub fn clock_step(&self) -> Option<f64> {
        let m = &self.sim.model;
        let c = m.clocks.get(*m.clock_of.get(self.members[0].0)?)?;
        (c.every > 0 && !c.on_data).then_some(c.dt)
    }

    /// Its members' states now, one after another.
    pub fn state(&self) -> Vec<f64> {
        let states = self.members.iter().map(|b| &self.sim.states[b.0]);
        states.flatten().copied().collect()
    }

    /// `dx/dt` at the state `x`, with the inputs from outside as they are
    /// now; not a number where a loop inside it is not solved.
    pub fn rates(&self, t: f64, x: &[f64], dx: &mut [f64]) {
        let sim = self.sim;
        let blocks = &sim.model.blocks;
        match self.plan {
            Some(plan) => {
                let of = |b: &BlockId| blocks[b.0].as_ref();
                let members = Members {
                    blocks: self.members.iter().map(of).collect(),
                    params: self
                        .members
                        .iter()
                        .map(|b| sim.model.params[b.0].as_slice())
                        .collect(),
                    held: self
                        .members
                        .iter()
                        .map(|b| sim.inputs[b.0].as_slice())
                        .collect(),
                };
                let mut scratch = GroupScratch::default();
                if plan.rhs(&members, t, x, dx, &mut scratch).is_err() {
                    dx.fill(f64::NAN);
                }
            }
            None => {
                let b = self.members[0].0;
                let inputs = &sim.inputs[b][..sim.n_in[b]];
                match blocks[b].as_equations() {
                    Some(eq) => eq.rhs(t, x, inputs, &sim.model.params[b], dx),
                    None => dx.fill(f64::NAN),
                }
            }
        }
    }
}

/// Runs a [`Model`].
pub struct Simulator {
    model: Model,
    routes: Vec<Route>,
    /// Feedthrough outputs of all Blocks, ordered, with their loops
    /// (ADR 0040).
    outputs_plan: OutputPlan,
    /// The systems it follows to rest.
    together: Vec<GroupPlan>,
    population_routes: Vec<PopulationRoute>,
    plans: Vec<Arc<GroupPlan>>,
    states: Vec<Vec<f64>>,
    tables: Vec<Vec<Table>>,
    inputs: Vec<Vec<f64>>,
    outputs: Vec<Vec<f64>>,
    population_inputs: Vec<Vec<Vec<f64>>>,
    population_outputs: Vec<Vec<Vec<f64>>>,
    /// Each Block's random stream (ADR 0034).
    seeds: Vec<u64>,
    /// The seeds the model gives, before [`Simulator::reseed`].
    base_seeds: Vec<u64>,
    t: f64,
    /// Steps taken since the run started.
    step: u64,
    /// Blocks whose parameters changed since the last step: their outputs
    /// are recomputed before the next one, so the change acts in it.
    changed: Vec<usize>,
    /// Per Block: outputs declared copies of its state, as (output offset,
    /// state offset, length) (ADR 0063).
    copies: Vec<Vec<(usize, usize, usize)>>,
    /// Per Block: whether its outputs depend on its state and parameters
    /// only (no feedthrough, no populations), so a snapshot may compute
    /// them again instead of keeping them (ADR 0063).
    recomputable: Vec<bool>,
    /// With several clocks (ADR 0066 step 4b): each clock's time and steps
    /// taken, and per Block whether its clock has an instant now.
    clock_t: Vec<f64>,
    clock_taken: Vec<u128>,
    active: Vec<bool>,
    /// Per Block: the length of its inputs; its driven parameters (ADR
    /// 0075) follow them in `inputs`, one value each, in `driven` order.
    n_in: Vec<usize>,
    driven: Vec<Vec<usize>>,
    /// Blocks with driven starting values, in the order they are started
    /// again once their drivers' outputs are known.
    starting: Vec<usize>,
    /// Whether clocks stepping at one instant run on several cores, and
    /// what each took (ADR 0066 step 6).
    parallel: crate::parallel::Parallel,
    costs: crate::parallel::Costs,
    /// Each fused group's working arrays, kept between evaluations.
    scratch: Vec<GroupScratch>,
    /// A block's outputs as [`Simulator::resolve`] computes them, kept
    /// between steps.
    resolved: Vec<f64>,
    /// Threads kept for the run, started the first time clocks are worth
    /// stepping on several cores.
    pool: Option<crate::parallel::Pool>,
    /// Per Block: whether its outputs need not be computed when it starts,
    /// before its inputs arrive: it has no state or tables and the output
    /// plan computes every output of it from its inputs, outside loops.
    /// A study, for one, would run every point on inputs of zero.
    late: Vec<bool>,
    /// Activated parts (ADR 0088): each one's signals as last read (NaN
    /// before the first instant), how often each started again, and per
    /// Block whether it is held now.
    gates: Vec<[f64; 2]>,
    starts: Vec<u64>,
    held: Vec<bool>,
    /// Per Block: whether it is a member of a fused group, which steps it.
    grouped: Vec<bool>,
    /// The Blocks that search for unknowns from their last solution
    /// ([`Simulator::keep_solutions`]).
    solving: Vec<usize>,
    /// The Blocks told which step comes next ([`Simulator::tell`]), and
    /// the step's length without clocks: the last one's, before it the
    /// model's.
    stepped: Vec<usize>,
    dt: f64,
}

/// Stands in for a Block lent to a thread of the pool for one instant;
/// it is back before anything asks.
struct Lent;

impl Block for Lent {
    fn spec(&self) -> &crate::block::BlockSpec {
        unreachable!("a lent block is back before use")
    }
    fn method(&self) -> &crate::block::MethodSpec {
        unreachable!("a lent block is back before use")
    }
    fn init(&mut self, _: &[f64], _: &mut [f64]) -> Result<()> {
        unreachable!("a lent block is back before use")
    }
    fn do_step(&mut self, _: StepContext, _: StepIo<'_>) -> Result<()> {
        unreachable!("a lent block is back before use")
    }
    fn compute_outputs(&self, _: f64, _: StepIo<'_>) -> Result<()> {
        unreachable!("a lent block is back before use")
    }
}

/// Stands in for a fused group's solver lent to the pool.
struct LentSolver;

impl crate::fusion::GroupSolver for LentSolver {
    fn method(&self) -> &crate::block::MethodSpec {
        unreachable!("a lent solver is back before use")
    }
    fn advance(
        &mut self,
        _: &crate::fusion::GroupSystem<'_>,
        _: f64,
        _: f64,
        _: &mut [f64],
    ) -> Result<()> {
        unreachable!("a lent solver is back before use")
    }
}

/// One Block's part of the run, owned while lent to the pool: what a
/// [`Slot`] borrows.
struct OwnedSlot {
    b: usize,
    block: Box<dyn Block>,
    params: Vec<f64>,
    inputs: Vec<f64>,
    n_in: usize,
    state: Vec<f64>,
    outputs: Vec<f64>,
    tables: Vec<Table>,
    pin: Vec<Vec<f64>>,
    pout: Vec<Vec<f64>>,
    seed: u64,
}

impl OwnedSlot {
    fn lend(&mut self) -> Slot<'_> {
        Slot {
            block: &mut self.block,
            params: &self.params,
            inputs: &self.inputs,
            n_in: self.n_in,
            state: &mut self.state,
            outputs: &mut self.outputs,
            tables: &mut self.tables,
            pin: &self.pin,
            pout: &mut self.pout,
        }
    }
}

/// A fused group, owned while lent to the pool.
struct OwnedGroup {
    g: usize,
    plan: Arc<GroupPlan>,
    solver: Box<dyn crate::fusion::GroupSolver>,
    members: Vec<OwnedSlot>,
    scratch: GroupScratch,
}

/// One clock's work for an instant, owned, to step on a thread of the
/// pool and come back.
struct OwnedUnit {
    clock: usize,
    t0: f64,
    dt: f64,
    step: u64,
    blocks: Vec<OwnedSlot>,
    groups: Vec<OwnedGroup>,
}

impl OwnedUnit {
    fn step(mut self) -> (Self, Result<()>, Duration) {
        let start = Instant::now();
        let unit = Unit {
            clock: self.clock,
            t0: self.t0,
            dt: self.dt,
            step: self.step,
            blocks: self
                .blocks
                .iter_mut()
                .map(|s| {
                    let seed = s.seed;
                    (s.lend(), seed)
                })
                .collect(),
            groups: self
                .groups
                .iter_mut()
                .map(|g| {
                    let members = g.members.iter_mut().map(OwnedSlot::lend).collect();
                    (&*g.plan, &mut g.solver, members, &mut g.scratch)
                })
                .collect(),
        };
        let result = unit.step();
        let took = start.elapsed();
        (self, result, took)
    }
}

impl Snapshot {
    /// Whether every Block saved what it keeps beside its state: else it
    /// does not step on from here.
    pub fn is_whole(&self) -> bool {
        self.memories.iter().flatten().all(Result::is_ok)
    }

    /// How many numbers it holds: what it costs in memory, at 8 bytes each.
    pub fn values(&self) -> usize {
        let flat = |v: &Vec<Vec<f64>>| v.iter().map(Vec::len).sum::<usize>();
        let tables: usize = self
            .tables
            .iter()
            .flatten()
            .map(|t| t.len() * (t.columns() + 1))
            .sum();
        let populations: usize = (self.population_outputs.iter())
            .chain(&self.population_inputs)
            .map(flat)
            .sum();
        let memories: usize = self
            .memories
            .iter()
            .flatten()
            .flatten()
            .map(|m| m.len().div_ceil(8))
            .sum();
        flat(&self.states)
            + flat(&self.outputs)
            + flat(&self.params)
            + tables
            + populations
            + memories
    }
}

impl Simulator {
    /// Validate the model (every input connected), initialise all Blocks and
    /// compute outputs at `t0`.
    pub fn new(model: Model, t0: f64) -> Result<Self> {
        let mut routes = Vec::new();
        let mut population_routes = Vec::new();
        for (bi, block) in model.blocks.iter().enumerate() {
            let spec = block.spec();
            for p in spec.inputs() {
                let conn = model
                    .connections
                    .iter()
                    .find(|c| c.to.block.0 == bi && c.to.port == p.name)
                    .ok_or_else(|| {
                        SimError::UnconnectedInput(format!("{}.{}", spec.name, p.name))
                    })?;
                let from_spec = model.blocks[conn.from.block.0].spec();
                if p.shape.is_variable() {
                    let index = |ports, causality, name: &str| {
                        population_index(ports, causality, name)
                            .ok_or_else(|| SimError::BadConnection(name.to_string()))
                    };
                    population_routes.push(PopulationRoute {
                        from_block: conn.from.block.0,
                        from_index: index(&from_spec.ports, Causality::Output, &conn.from.port)?,
                        to_block: bi,
                        to_index: index(&spec.ports, Causality::Input, &p.name)?,
                        factor: conn.factor,
                        rows: matches!(p.shape, Shape::Rows { .. }),
                    });
                    continue;
                }
                let (from_offset, len) =
                    port_offset(&from_spec.ports, Causality::Output, &conn.from.port)
                        .ok_or_else(|| SimError::BadConnection(conn.from.port.clone()))?;
                let (to_offset, _) = port_offset(&spec.ports, Causality::Input, &p.name)
                    .ok_or_else(|| SimError::BadConnection(p.name.clone()))?;
                routes.push(Route {
                    from_block: conn.from.block.0,
                    from_offset,
                    to_block: bi,
                    to_offset,
                    len,
                    factor: conn.factor,
                });
            }
        }
        // Driven parameters (ADR 0075): inputs of their own after the
        // block's ports.
        let n_in: Vec<usize> = model.blocks.iter().map(|b| b.spec().input_len()).collect();
        let driven: Vec<Vec<usize>> = (0..model.blocks.len())
            .map(|b| model.driven_params(b))
            .collect();
        for c in &model.drives {
            let (bi, from_spec) = (c.to.block.0, model.blocks[c.from.block.0].spec());
            let spec = model.blocks[bi].spec();
            let (from_offset, len) = port_offset(&from_spec.ports, Causality::Output, &c.from.port)
                .ok_or_else(|| SimError::BadConnection(c.from.port.clone()))?;
            let j = driven[bi]
                .iter()
                .position(|&i| spec.params[i].name == c.to.port)
                .expect("a driven parameter");
            routes.push(Route {
                from_block: c.from.block.0,
                from_offset,
                to_block: bi,
                to_offset: n_in[bi] + j,
                len,
                factor: c.factor,
            });
        }
        let starting = starting_order(&model, &routes, &n_in, &driven)?;

        let mut states = Vec::new();
        let mut tables = Vec::new();
        let mut inputs = Vec::new();
        let mut outputs = Vec::new();
        let mut population_inputs = Vec::new();
        let mut population_outputs = Vec::new();
        let mut seeds = Vec::new();
        for block in &model.blocks {
            let spec = block.spec();
            states.push(vec![0.0; spec.states.len()]);
            tables.push(
                spec.tables
                    .iter()
                    .map(|t| Table::new(t.columns.len()))
                    .collect(),
            );
            inputs.push(vec![
                0.0;
                spec.input_len()
                    + model.driven_params(inputs.len()).len()
            ]);
            outputs.push(vec![0.0; spec.output_len()]);
            let variable = |ports: Vec<_>| -> Vec<Vec<f64>> { vec![Vec::new(); ports.len()] };
            population_inputs.push(variable(
                spec.inputs().filter(|p| p.shape.is_variable()).collect(),
            ));
            population_outputs.push(variable(
                spec.outputs().filter(|p| p.shape.is_variable()).collect(),
            ));
            seeds.push(crate::random::stream(model.seed, &spec.name));
        }
        for (s, stream) in seeds.iter_mut().zip(&model.streams) {
            if let Some(x) = stream {
                *s = *x;
            }
        }

        let plans = (0..model.groups.len())
            .map(|g| {
                let ids = model.groups[g].members.iter().map(|b| b.0).collect();
                GroupPlan::new(&model, ids, false, &routes).map(Arc::new)
            })
            .collect::<Result<Vec<_>>>()?;
        let units: Vec<(&crate::block::BlockSpec, &str, &[usize])> = model
            .blocks
            .iter()
            .zip(&driven)
            .map(|(b, d)| (b.spec(), b.spec().name.as_str(), d.as_slice()))
            .collect();
        let links: Vec<Link> = routes.iter().map(Route::link).collect();
        let rows_links: Vec<RowsLink> = population_routes
            .iter()
            .map(|r| RowsLink {
                from: r.from_block,
                from_index: r.from_index,
                to: r.to_block,
                to_index: r.to_index,
            })
            .collect();
        let parts: Vec<Part> = (0..model.blocks.len())
            .map(|b| part_of(&model, b))
            .collect();
        let outputs_plan = OutputPlan::new(&units, &links, &rows_links, &parts)?;
        let together = GroupPlan::together(&model, &outputs_plan, |b| b, &routes)?;
        if model.loops.is_none() {
            let within = together.iter().flat_map(|g| g.outputs.loops());
            if let Some(l) = outputs_plan.loops().into_iter().chain(within).next() {
                return Err(SimError::AlgebraicLoop(format!(
                    "{} form a loop, and run.loops is 'refuse'; break it, or let it be \
                     solved with 'newton'",
                    l.join(" → ")
                )));
            }
        }
        // Outputs copying a state (ADR 0063), where they fit.
        let copies = model
            .blocks
            .iter()
            .zip(&states)
            .map(|(b, x)| {
                let spec = b.spec();
                spec.outputs()
                    .filter(|p| !p.shape.is_variable())
                    .filter_map(|p| {
                        let s = p.state?;
                        let (off, len) = port_offset(&spec.ports, Causality::Output, &p.name)?;
                        (s + len <= x.len()).then_some((off, s, len))
                    })
                    .collect()
            })
            .collect();
        // A block with driven parameters may have computed its outputs with
        // values since replaced: kept.
        let stepped: Vec<bool> = (model.blocks.iter())
            .map(|b| b.as_stepped().is_some())
            .collect();
        let dt = model.step;
        let recomputable = model
            .blocks
            .iter()
            .zip(&driven)
            .map(|(b, d)| {
                // A call may change what a Block with a memory keeps; one
                // that solves equations starts from its outputs.
                d.is_empty()
                    && b.as_memory().is_none()
                    && b.as_unknowns().is_none()
                    && b.spec()
                        .outputs()
                        .all(|p| p.feedthrough.is_empty() && !p.shape.is_variable())
            })
            .collect();
        let clocks = model.clocks.len();
        let blocks = model.blocks.len();
        let groups = model.groups.len();
        let mut sim = Self {
            clock_t: vec![t0; clocks],
            clock_taken: vec![0; clocks],
            active: vec![true; blocks],
            copies,
            recomputable,
            model,
            routes,
            outputs_plan,
            together,
            population_routes,
            plans,
            states,
            tables,
            inputs,
            outputs,
            population_inputs,
            population_outputs,
            base_seeds: seeds.clone(),
            seeds,
            t: t0,
            step: 0,
            changed: Vec::new(),
            n_in,
            driven,
            starting,
            parallel: crate::parallel::Parallel::default(),
            costs: crate::parallel::Costs::pooled(clocks),
            scratch: (0..groups).map(|_| GroupScratch::default()).collect(),
            resolved: Vec::new(),
            pool: None,
            late: Vec::new(),
            gates: Vec::new(),
            starts: Vec::new(),
            held: vec![false; blocks],
            grouped: Vec::new(),
            solving: Vec::new(),
            stepped: (0..blocks).filter(|&b| stepped[b]).collect(),
            dt,
        };
        // A model with nothing in time is evaluated: each of its points
        // starts its searches afresh (ADR 0127 point 2).
        let in_time = (sim.model.blocks.iter())
            .any(|b| b.spec().follows_time() || b.spec().instants.is_some());
        sim.solving = (0..blocks)
            .filter(|&b| in_time && sim.model.blocks[b].as_unknowns().is_some())
            .collect();
        sim.grouped = (0..blocks)
            .map(|b| sim.model.group_of(BlockId(b)).is_some())
            .collect();
        sim.gates = vec![[f64::NAN; 2]; sim.model.activations.len()];
        sim.starts = vec![0; sim.model.activations.len()];
        sim.late = (0..sim.model.blocks.len())
            .map(|b| {
                let spec = sim.model.blocks[b].spec();
                spec.states.is_empty()
                    && spec.tables.is_empty()
                    && sim.population_outputs[b].is_empty()
                    && sim.outputs_plan.computes_all_of(b, sim.outputs[b].len())
            })
            .collect();
        sim.restart(t0)?;
        Ok(sim)
    }

    /// Draw from the model's seeds mixed with `salt` (an experiment's
    /// point or replicate, ADR 0067), or from them as they are (`None`),
    /// from the next [`Simulator::restart`] on.
    pub fn reseed(&mut self, salt: Option<u64>) {
        self.seeds = self
            .base_seeds
            .iter()
            .map(|&s| match salt {
                Some(k) => crate::random::stream(s, &format!("run {k}")),
                None => s,
            })
            .collect();
    }

    /// Start the run again at `t0` from the current parameter values: every
    /// Block re-initialises its state, so changed initial conditions take
    /// effect. Snapshots taken earlier stay valid.
    pub fn restart(&mut self, t0: f64) -> Result<()> {
        self.t = t0;
        self.step = 0;
        self.changed.clear();
        self.clock_t.fill(t0);
        self.clock_taken.fill(0);
        // Listed instants already past are not reached again.
        for (c, clock) in self.model.clocks.iter().enumerate() {
            self.clock_taken[c] = clock.times.partition_point(|&(_, t)| t <= t0) as u128;
        }
        self.tell(0, &|_| true);
        for bi in 0..self.model.blocks.len() {
            self.start_block(bi, t0, true)?;
        }
        self.active.fill(true);
        self.gates.fill([f64::NAN; 2]);
        self.starts.fill(0);
        self.held.fill(false);
        self.resolve(t0)?;
        self.exchange();
        // Driven starting values (ADR 0075): blocks start again from their
        // drivers' outputs, in order, until nothing they start from moves
        // (one pass per link of the longest chain).
        let starting = self.starting.clone();
        self.start_driven(&starting, t0, &mut |sim, bi| sim.start_block(bi, t0, false))?;
        self.keep_solutions();
        Ok(())
    }

    /// The step block `b` takes next, or with `after` 1 the one after it.
    fn ahead(&self, b: usize, after: u64) -> StepContext {
        let seed = self.seeds[b];
        let c = self.model.clock_of.get(b).copied().unwrap_or(0);
        let Some(clock) = self.model.clocks.get(c) else {
            return StepContext {
                t: self.t + after as f64 * self.dt,
                dt: self.dt,
                step: self.step + after,
                seed,
            };
        };
        let step = self.clock_taken[c] as u64 + after;
        if clock.times.is_empty() {
            return StepContext {
                t: self.clock_t[c] + after as f64 * clock.dt,
                dt: clock.dt,
                step,
                seed,
            };
        }
        // From one listed time to the next; past the last, where no step
        // follows, as long as the last.
        let at = |n: u64| clock.times.get(n as usize).map(|i| i.1);
        let t = match after {
            0 => self.clock_t[c],
            _ => at(step - 1).unwrap_or(self.clock_t[c]),
        };
        let dt = match (at(step), &clock.times[..]) {
            (Some(end), _) => end - t,
            (None, [.., (_, a), (_, b)]) => b - a,
            _ => 0.0,
        };
        StepContext { t, dt, step, seed }
    }

    /// Whether what block `b` shows reads the step's length.
    fn reads_dt(&self, b: usize) -> bool {
        (self.model.blocks[b].as_stepped()).is_some_and(|s| s.reads_dt())
    }

    /// Tell the Blocks `of` that ask ([`crate::block::Stepped`]) which step
    /// their evaluations are for: the next, or with `after` 1 the one after
    /// it.
    fn tell(&self, after: u64, of: &dyn Fn(usize) -> bool) {
        for &b in self.stepped.iter().filter(|&&b| of(b)) {
            if let Some(s) = self.model.blocks[b].as_stepped() {
                s.before(self.ahead(b, after));
            }
        }
    }

    /// Blocks that solve equations search from the solutions they have
    /// now: between steps, so that within one every evaluation starts from
    /// the same (ADR 0127 point 2).
    fn keep_solutions(&self) {
        for &b in &self.solving {
            if let Some(u) = self.model.blocks[b].as_unknowns() {
                u.start_from(&self.outputs[b]);
            }
        }
    }

    /// Start the blocks `starting`, whose starting values are driven, by
    /// `start`, again until nothing they start from moves.
    fn start_driven(
        &mut self,
        starting: &[usize],
        t0: f64,
        start: &mut dyn FnMut(&mut Self, usize) -> Result<()>,
    ) -> Result<()> {
        let read = |sim: &Self| -> Vec<u64> {
            starting
                .iter()
                .flat_map(|&b| {
                    sim.driven[b]
                        .iter()
                        .map(move |&i| sim.model.params[b][i].to_bits())
                })
                .collect()
        };
        for _ in 0..=starting.len() {
            let before = read(self);
            for &bi in starting {
                start(self, bi)?;
            }
            self.resolve(t0)?;
            self.exchange();
            if read(self) == before {
                break;
            }
        }
        Ok(())
    }

    /// Start Block `bi` from its parameters (or saved start) and compute
    /// its outputs at `t0`; `fresh` clears its inputs first.
    fn start_block(&mut self, bi: usize, t0: f64, fresh: bool) -> Result<()> {
        self.init_block(bi, fresh)?;
        // Its outputs come once its inputs do, in `resolve`.
        if fresh && self.late.get(bi).copied().unwrap_or(false) {
            return Ok(());
        }
        let done = self.outputs_of_block(bi, t0);
        // Equations may have no solution for inputs not there yet: those
        // that matter are solved again in `resolve`.
        if fresh && self.n_in[bi] > 0 && self.model.blocks[bi].as_unknowns().is_some() {
            return Ok(());
        }
        done
    }

    /// Block `bi`'s state and tables as it starts; `fresh` clears its
    /// inputs.
    fn init_block(&mut self, bi: usize, fresh: bool) -> Result<()> {
        self.tell(0, &|b| b == bi);
        let block = &mut self.model.blocks[bi];
        let params = &self.model.params[bi];
        // As when it was built: what it does not set starts at 0, not
        // where the last run left it.
        self.states[bi].fill(0.0);
        block.init(params, &mut self.states[bi])?;
        for t in &mut self.tables[bi] {
            t.reset();
        }
        block.init_tables(params, self.seeds[bi], &mut self.tables[bi])?;
        // A saved start replaces what the parameters give (ADR 0042).
        if let Some(start) = &self.model.starts[bi] {
            self.states[bi].copy_from_slice(&start.state);
            for (table, rows) in self.tables[bi].iter_mut().zip(&start.tables) {
                table.reset();
                for row in rows {
                    table.push(row);
                }
            }
        }
        if fresh {
            self.inputs[bi][..self.n_in[bi]].fill(0.0);
            for v in &mut self.population_inputs[bi] {
                v.clear();
            }
        }
        Ok(())
    }

    /// Compute block `bi`'s outputs at `t` from what it holds.
    fn outputs_of_block(&mut self, bi: usize, t: f64) -> Result<()> {
        self.model.blocks[bi].compute_outputs(
            t,
            StepIo {
                params: &self.model.params[bi],
                inputs: &self.inputs[bi][..self.n_in[bi]],
                state: &mut self.states[bi],
                outputs: &mut self.outputs[bi],
                tables: &mut self.tables[bi],
                population_inputs: &self.population_inputs[bi],
                population_outputs: &mut self.population_outputs[bi],
            },
        )
    }

    /// Apply changed parameters now, at the current time, as the next step
    /// would first: an input block set at a communication point by a link
    /// from another model (ADR 0065) acts on the outputs at that point.
    pub fn refresh(&mut self) -> Result<()> {
        if self.changed.is_empty() {
            return Ok(());
        }
        self.refresh_changed()
    }

    /// Recompute the outputs of Blocks whose parameters changed, then the
    /// outputs that depend on their inputs, and pass them on: a parameter
    /// changed between steps (a slider, an input block, ADR 0058) acts in
    /// the next step rather than one step later.
    fn refresh_changed(&mut self) -> Result<()> {
        let t = self.t;
        // A changed parameter acts at once, whatever the clocks.
        self.active.fill(true);
        for bi in std::mem::take(&mut self.changed) {
            self.outputs_of_block(bi, t)?;
        }
        self.resolve(t)?;
        self.exchange();
        self.keep_solutions();
        Ok(())
    }

    /// Make feedthrough outputs consistent with their inputs at time `t`,
    /// solving loops (ADR 0040).
    fn resolve(&mut self, t: f64) -> Result<()> {
        if self.outputs_plan.is_empty() {
            return Ok(());
        }
        let blocks = &self.model.blocks;
        let params = &mut self.model.params;
        let (n_in, driven) = (&self.n_in, &self.driven);
        let (states, tables) = (&mut self.states, &mut self.tables);
        let (pin, pout) = (&mut self.population_inputs, &mut self.population_outputs);
        let rows_routes = &self.population_routes;
        let resolved = &mut self.resolved;
        let (sets, together) = (self.outputs_plan.together(), &self.together);
        let active = (!self.model.clocks.is_empty() || self.held.contains(&true))
            .then_some(self.active.as_slice());
        // With several clocks a block computes at its own clock's time.
        let (clock_of, clock_t, clocks) = (&self.model.clock_of, &self.clock_t, &self.model.clocks);
        let time = |b: usize| match clocks.get(clock_of[b]) {
            Some(c) if !c.on_data => clock_t[clock_of[b]],
            _ => t,
        };
        self.outputs_plan.solve_active(
            self.model.loops.as_deref(),
            &mut self.outputs,
            &mut self.inputs,
            &mut |ask| {
                let (b, u, y) = match ask {
                    Ask::Outputs {
                        unit,
                        inputs,
                        outputs,
                    } => (unit, inputs, outputs),
                    Ask::Together {
                        place,
                        inputs,
                        outputs,
                    } => {
                        let set = &sets[place];
                        let found = together[place].settle(
                            &Members {
                                blocks: set.iter().map(|&b| blocks[b].as_ref()).collect(),
                                params: set.iter().map(|&b| params[b].as_slice()).collect(),
                                held: set.iter().map(|&b| inputs[b].as_slice()).collect(),
                            },
                            time(set[0]),
                        )?;
                        for (k, &b) in set.iter().enumerate() {
                            outputs[b].copy_from_slice(&found.ys[k]);
                            for (j, &i) in driven[b].iter().enumerate() {
                                params[b][i] = found.us[k][n_in[b] + j];
                            }
                        }
                        return Ok(());
                    }
                };
                // Driven parameters as the routes left them (ADR 0075).
                for (j, &i) in driven[b].iter().enumerate() {
                    params[b][i] = u[n_in[b] + j];
                }
                // Rows and populations as their sources now hold them: the
                // plan computes those sources first (ADR 0079 stage 1b).
                for r in rows_routes.iter().filter(|r| r.to_block == b) {
                    let (from, to) = (&pout[r.from_block][r.from_index], &mut pin[b][r.to_index]);
                    r.copy(from, to);
                }
                blocks[b].compute_outputs(
                    time(b),
                    StepIo {
                        params: &params[b],
                        inputs: &u[..n_in[b]],
                        state: &mut states[b],
                        outputs: y,
                        tables: &mut tables[b],
                        population_inputs: &pin[b],
                        population_outputs: &mut pout[b],
                    },
                )
            },
            active,
            resolved,
        )
    }

    /// The algebraic loops of the model, each as the outputs in it
    /// (`block.port`), found when it was built (ADR 0040).
    pub fn loops(&self) -> Vec<Vec<String>> {
        self.outputs_plan.loops()
    }

    /// Copy population and rows outputs to connected inputs. A rows frame
    /// carries its version and ids before its values (`RowsFrame`), which
    /// a unit's factor must not scale.
    fn route_populations(&mut self) {
        let several = !self.model.clocks.is_empty();
        for r in &self.population_routes {
            if several && !self.active[r.to_block] {
                continue;
            }
            let from = &self.population_outputs[r.from_block][r.from_index];
            r.copy(from, &mut self.population_inputs[r.to_block][r.to_index]);
        }
    }

    /// Copy outputs to connected inputs, applying unit conversion.
    fn exchange(&mut self) {
        // With several clocks a block takes its inputs only at its own
        // instants, holding them over its step (ADR 0066 step 4b).
        let several = !self.model.clocks.is_empty();
        for r in &self.routes {
            if several && !self.active[r.to_block] {
                continue;
            }
            let from = &self.outputs[r.from_block][r.from_offset..r.from_offset + r.len];
            let to = &mut self.inputs[r.to_block][r.to_offset..r.to_offset + r.len];
            // Times one is the same number, bit for bit: copied as a block.
            if r.factor == 1.0 {
                to.copy_from_slice(from);
            } else {
                to.iter_mut().zip(from).for_each(|(t, f)| *t = r.factor * f);
            }
        }
        self.route_populations();
        // Driven parameters take the values routed to them (ADR 0075).
        for (b, driven) in self.driven.iter().enumerate() {
            for (j, &i) in driven.iter().enumerate() {
                self.model.params[b][i] = self.inputs[b][self.n_in[b] + j];
            }
        }
    }

    /// Advance every Block by one communication step `dt`. With several
    /// clocks ([`Model::set_clocks`]), advance to the next instant of any
    /// of them instead; `dt` is not used.
    pub fn step(&mut self, dt: f64) -> Result<()> {
        if !self.model.clocks.is_empty() {
            return self.advance();
        }
        // What read another length before it reads this one.
        if dt != self.dt {
            self.dt = dt;
            self.tell(0, &|_| true);
            for b in 0..self.model.blocks.len() {
                if self.reads_dt(b) && !self.changed.contains(&b) {
                    self.changed.push(b);
                }
            }
        }
        if !self.changed.is_empty() {
            self.refresh_changed()?;
        }
        self.gate(&|_| true)?;
        self.tell(1, &|_| true);
        let base = StepContext {
            t: self.t,
            dt,
            step: self.step,
            seed: 0,
        };
        for (bi, block) in self.model.blocks.iter_mut().enumerate() {
            if self.held[bi] || self.grouped[bi] {
                continue;
            }
            block.do_step(
                StepContext {
                    seed: self.seeds[bi],
                    ..base
                },
                StepIo {
                    params: &self.model.params[bi],
                    inputs: &self.inputs[bi][..self.n_in[bi]],
                    state: &mut self.states[bi],
                    outputs: &mut self.outputs[bi],
                    tables: &mut self.tables[bi],
                    population_inputs: &self.population_inputs[bi],
                    population_outputs: &mut self.population_outputs[bi],
                },
            )?;
        }
        for ((plan, group), scratch) in self
            .plans
            .iter()
            .zip(&mut self.model.groups)
            .zip(&mut self.scratch)
        {
            // A held part's group stays as it is (ADR 0088).
            if plan.members.first().is_some_and(|&(b, _)| self.held[b]) {
                continue;
            }
            // The combined state, in an array kept between steps.
            let mut x = std::mem::take(&mut scratch.x);
            x.clear();
            x.reserve(plan.len);
            for &(b, _) in &plan.members {
                x.extend_from_slice(&self.states[b]);
            }
            let ids = || plan.members.iter().map(|&(b, _)| b);
            let inside = Members {
                blocks: ids().map(|b| self.model.blocks[b].as_ref()).collect(),
                params: ids().map(|b| self.model.params[b].as_slice()).collect(),
                held: ids().map(|b| self.inputs[b].as_slice()).collect(),
            };
            // The solver's right-hand side cannot fail; a loop that does
            // not converge is reported after the step.
            let failed = RefCell::new(None);
            let cell = RefCell::new(&mut *scratch);
            let rhs = |t: f64, x: &[f64], dx: &mut [f64]| {
                let s = &mut **cell.borrow_mut();
                if let Err(e) = plan.rhs(&inside, t, x, dx, s) {
                    dx.fill(f64::NAN);
                    failed.borrow_mut().get_or_insert(e);
                }
            };
            let along = |t: f64, x: &[f64], by: &[Lanes], dx: &mut [Lanes]| {
                let s = &mut **cell.borrow_mut();
                plan.along(&inside, t, x, by, dx, s).is_ok()
            };
            let system = crate::fusion::GroupSystem {
                rates: &rhs,
                along: plan.has_along(&inside).then_some(&along as _),
            };
            // Members with guards have the step cut where one is crossed
            // (ADR 0117).
            let parts: Vec<crate::events::Guarded<'_>> = plan
                .members
                .iter()
                .filter_map(|&(b, off)| {
                    Some(crate::events::Guarded {
                        events: self.model.blocks[b].as_events()?,
                        params: &self.model.params[b],
                        offset: off,
                        len: self.states[b].len(),
                    })
                })
                .collect();
            let solver = &mut group.solver;
            let mut step = |t: f64, h: f64, x: &mut [f64]| solver.advance(&system, t, h, x);
            let done = crate::events::advance_located(&mut step, &parts, base.t, dt, &mut x);
            check_step(failed.into_inner(), &inside.blocks, done)?;
            for &(b, off) in &plan.members {
                let n = self.states[b].len();
                self.states[b].copy_from_slice(&x[off..off + n]);
                self.model.blocks[b].compute_outputs(
                    base.t + dt,
                    StepIo {
                        params: &self.model.params[b],
                        inputs: &self.inputs[b][..self.n_in[b]],
                        state: &mut self.states[b],
                        outputs: &mut self.outputs[b],
                        tables: &mut self.tables[b],
                        population_inputs: &self.population_inputs[b],
                        population_outputs: &mut self.population_outputs[b],
                    },
                )?;
            }
            scratch.x = x;
        }
        self.t += dt;
        self.step += 1;
        // Held blocks keep their outputs (ADR 0088).
        for (a, h) in self.active.iter_mut().zip(&self.held) {
            *a = !h;
        }
        self.resolve(self.t)?;
        self.exchange();
        self.keep_solutions();
        Ok(())
    }

    pub fn time(&self) -> f64 {
        self.t
    }

    /// Start a Block from `start` (or from its parameters with `None`) at
    /// the next restart; see [`Model::set_start`].
    pub fn set_start(&mut self, id: BlockId, start: Option<crate::graph::Start>) -> Result<()> {
        self.model.set_start(id, start)
    }

    /// The current state and table rows of a Block, as a start (ADR 0042).
    pub fn current(&self, id: BlockId) -> crate::graph::Start {
        crate::graph::Start {
            state: self.states[id.0].clone(),
            tables: self.tables[id.0]
                .iter()
                .map(|t| (0..t.len()).map(|r| t.row(r)).collect())
                .collect(),
        }
    }

    /// Kernel-owned state of one Block.
    pub fn state(&self, id: BlockId) -> &[f64] {
        &self.states[id.0]
    }

    /// A Block's tables, in `BlockSpec::tables` order.
    pub fn tables(&self, id: BlockId) -> &[Table] {
        &self.tables[id.0]
    }

    /// A Block's table by name.
    pub fn table(&self, id: BlockId, name: &str) -> Option<&Table> {
        let spec = self.model.blocks.get(id.0)?.spec();
        let i = spec.tables.iter().position(|t| t.name == name)?;
        Some(&self.tables[id.0][i])
    }

    /// Steps taken since the run started.
    pub fn step_count(&self) -> u64 {
        self.step
    }

    /// Every fixed-length output value of a Block, its ports one after
    /// another in the order its spec declares them: for readers that find
    /// a port's place once, not by name at each step.
    pub fn outputs_of(&self, id: BlockId) -> Option<&[f64]> {
        self.outputs.get(id.0).map(Vec::as_slice)
    }

    /// Current value of a named output port (of any length for a
    /// variable-length port).
    pub fn output(&self, id: BlockId, port: &str) -> Option<&[f64]> {
        let spec = self.model.blocks.get(id.0)?.spec();
        if let Some(i) = population_index(&spec.ports, Causality::Output, port) {
            return Some(&self.population_outputs[id.0][i]);
        }
        let (off, len) = port_offset(&spec.ports, Causality::Output, port)?;
        Some(&self.outputs[id.0][off..off + len])
    }

    /// The model being run: Block specs, parameter values and connections.
    /// With several clocks, the steps each has taken.
    pub fn clock_steps(&self) -> &[u128] {
        &self.clock_taken
    }

    /// The next instant of any clock, as a time: when the next step ends.
    /// Without clocks, `None` (each step is the `dt` given); `None` too
    /// when every clock has passed its last listed instant.
    pub fn next_instant(&self) -> Option<f64> {
        self.next_tick().map(|(_, t)| t)
    }

    /// Clock `c`'s next instant, in ticks and seconds: its next step, or
    /// its next listed time (ADR 0067 step 4).
    fn instant_of(&self, c: usize) -> Option<(u128, f64)> {
        let clock = &self.model.clocks[c];
        let n = self.clock_taken[c];
        if !clock.times.is_empty() {
            return clock.times.get(n as usize).copied();
        }
        (!clock.on_data && clock.every > 0)
            .then(|| ((n + 1) * clock.every, self.clock_t[c] + clock.dt))
    }

    /// The next instant of any clock, in ticks and seconds.
    fn next_tick(&self) -> Option<(u128, f64)> {
        (0..self.model.clocks.len())
            .filter_map(|c| self.instant_of(c))
            .min_by_key(|&(tick, _)| tick)
    }

    /// One instant with several clocks (ADR 0066 step 4b): the clocks
    /// reaching it step their blocks over their own `dt`, with their
    /// inputs as they took them at their last instant; then those blocks,
    /// and those on new data, compute their outputs in dependency order
    /// and take their inputs. The others hold theirs.
    fn advance(&mut self) -> Result<()> {
        if !self.changed.is_empty() {
            self.refresh_changed()?;
        }
        let Some((tick, now)) = self.next_tick() else {
            return Ok(());
        };
        let clocks = &self.model.clocks;
        // The clocks with an instant now (`listed` those at a listed time),
        // and each stepping one's step: its `dt`, or to its listed time.
        let listed: Vec<bool> = (0..clocks.len())
            .map(|c| !clocks[c].times.is_empty() && self.instant_of(c).map(|i| i.0) == Some(tick))
            .collect();
        let reaching: Vec<bool> = (0..clocks.len())
            .map(|c| clocks[c].on_data || self.instant_of(c).map(|i| i.0) == Some(tick))
            .collect();
        let dts: Vec<f64> = (0..clocks.len())
            .map(|c| {
                if listed[c] {
                    now - self.clock_t[c]
                } else {
                    clocks[c].dt
                }
            })
            .collect();
        // On new data, blocks step only to their own listed instants: their
        // data's samples, which only a step brings (ADR 0067 step 4).
        let stepping: Vec<bool> = (0..clocks.len())
            .map(|c| reaching[c] && (!clocks[c].on_data || listed[c]))
            .collect();
        // Activated parts (ADR 0088) at this instant of their clocks.
        self.gate(&|c: usize| stepping[c])?;
        self.tell(1, &|b| stepping[self.model.clock_of[b]]);
        for (b, a) in self.active.iter_mut().enumerate() {
            *a = reaching[self.model.clock_of[b]] && !self.held[b];
        }
        // Each clock stepping now is a unit: its blocks and fused groups,
        // which touch nothing of another clock's, their inputs held. Units
        // run on several cores when worth it, with the same bits (ADR 0066
        // step 6).
        // Held blocks (ADR 0088) are not stepped either.
        let in_group: Vec<bool> = (self.grouped.iter().zip(&self.held))
            .map(|(&g, &h)| g || h)
            .collect();
        let clocks_now: Vec<usize> = (0..stepping.len()).filter(|&c| stepping[c]).collect();
        let parallel = self.costs.worth(self.parallel, &clocks_now);
        let result = if parallel {
            self.step_lent(&clocks_now, &dts, &in_group)
        } else {
            self.step_here(&clocks_now, &dts, &in_group)
        };
        result?;
        for (c, clock) in self.model.clocks.iter().enumerate() {
            if listed[c] {
                // At its listed time exactly; one on data counts its
                // instants too.
                self.clock_t[c] = now;
                self.clock_taken[c] += 1;
            } else if stepping[c] {
                self.clock_t[c] += clock.dt;
                self.clock_taken[c] += 1;
            }
        }
        self.t = now;
        self.step += 1;
        self.resolve(self.t)?;
        self.exchange();
        self.keep_solutions();
        Ok(())
    }

    /// Activated parts (ADR 0088) at the instant a step starts, on clocks
    /// for which `stepping` is true: each reads its signals (as the last
    /// exchange left them), starts its blocks again on an edge of its mode
    /// or a rise of its restart signal, and is held under `while` while
    /// its signal is low. After starting any again, outputs are made
    /// consistent at this instant before the step.
    /// Each activated part (ADR 0088), as registered: its name, whether
    /// it is held now and how often it has started again since the run
    /// began.
    pub fn activations(&self) -> Vec<(&str, bool, u64)> {
        self.model
            .activations
            .iter()
            .zip(&self.starts)
            .map(|(a, &n)| {
                let held = a.members.first().is_some_and(|m| self.held[m.0]);
                (a.name.as_str(), held, n)
            })
            .collect()
    }

    fn gate(&mut self, stepping: &dyn Fn(usize) -> bool) -> Result<()> {
        if self.model.activations.is_empty() {
            return Ok(());
        }
        let mut started = false;
        for k in 0..self.model.activations.len() {
            let a = self.model.activations[k].clone();
            let signal = a
                .activate
                .map(|x| x.0)
                .or(a.restart)
                .expect("checked: a signal");
            if !self.model.clocks.is_empty() && !stepping(self.model.clock_of[signal.0]) {
                continue;
            }
            let level = |b: BlockId| self.outputs[b.0].first().is_some_and(|v| *v > 0.5);
            let before = |v: f64| (!v.is_nan()).then_some(v > 0.5);
            let last = self.gates[k];
            let mut now = [f64::NAN; 2];
            let (mut start, mut hold) = (false, false);
            if let Some((b, mode)) = a.activate {
                let l = level(b);
                now[0] = f64::from(u8::from(l));
                start |= mode.edge(before(last[0]), l);
                hold = mode == crate::graph::ActivationMode::While && !l;
            }
            if let Some(b) = a.restart {
                let l = level(b);
                now[1] = f64::from(u8::from(l));
                start |= crate::graph::ActivationMode::Rise.edge(before(last[1]), l);
            }
            self.gates[k] = now;
            for m in &a.members {
                self.held[m.0] = hold;
            }
            if start {
                for m in &a.members {
                    let t = match self.model.clocks.get(self.model.clock_of[m.0]) {
                        Some(c) if !c.on_data => self.clock_t[self.model.clock_of[m.0]],
                        _ => self.t,
                    };
                    self.start_block(m.0, t, false)?;
                }
                self.starts[k] += 1;
                started = true;
            }
        }
        if started {
            self.resolve(self.t)?;
            self.exchange();
            self.keep_solutions();
        }
        Ok(())
    }

    /// Step the clocks `now` (each by its `dts`) one after another on this
    /// thread, their blocks borrowed where they are.
    fn step_here(&mut self, now: &[usize], dts: &[f64], in_group: &[bool]) -> Result<()> {
        let clock_of = &self.model.clock_of;
        let (params, inputs, n_in) = (&self.model.params, &self.inputs, &self.n_in);
        let pin = &self.population_inputs;
        let mut slots: Vec<Option<Slot>> = self
            .model
            .blocks
            .iter_mut()
            .zip(self.states.iter_mut())
            .zip(self.outputs.iter_mut())
            .zip(self.tables.iter_mut())
            .zip(self.population_outputs.iter_mut())
            .enumerate()
            .map(|(b, ((((block, state), outputs), tables), pout))| {
                Some(Slot {
                    block,
                    params: &params[b],
                    inputs: &inputs[b],
                    n_in: n_in[b],
                    state,
                    outputs,
                    tables,
                    pin: &pin[b],
                    pout,
                })
            })
            .collect();
        let mut units: Vec<Unit> = now
            .iter()
            .map(|&c| Unit {
                clock: c,
                t0: self.clock_t[c],
                dt: dts[c],
                step: self.clock_taken[c] as u64,
                blocks: Vec::new(),
                groups: Vec::new(),
            })
            .collect();
        let unit_of = |c: usize| units.iter().position(|u| u.clock == c);
        let mut placed: Vec<(usize, usize)> = Vec::new();
        for b in 0..slots.len() {
            if !in_group[b] {
                if let Some(u) = unit_of(clock_of[b]) {
                    placed.push((u, b));
                }
            }
        }
        for (u, b) in placed {
            let slot = slots[b].take().expect("each block once");
            units[u].blocks.push((slot, self.seeds[b]));
        }
        for ((plan, group), scratch) in self
            .plans
            .iter()
            .zip(self.model.groups.iter_mut())
            .zip(self.scratch.iter_mut())
        {
            let Some(&(first, _)) = plan.members.first() else {
                continue;
            };
            if self.held[first] {
                continue;
            }
            let Some(u) = units.iter().position(|u| u.clock == clock_of[first]) else {
                continue;
            };
            let members = plan
                .members
                .iter()
                .map(|&(b, _)| slots[b].take().expect("each member once"))
                .collect();
            units[u]
                .groups
                .push((plan, &mut group.solver, members, scratch));
        }
        let done: Vec<_> = units
            .into_iter()
            .map(|unit| {
                let start = Instant::now();
                let clock = unit.clock;
                (clock, unit.step(), start.elapsed())
            })
            .collect();
        drop(slots);
        let mut failed = None;
        for (clock, result, took) in done {
            self.costs.record(clock, took);
            if let (Err(e), None) = (result, &failed) {
                failed = Some(e);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    /// Step the clocks `now` on the pool's threads: each clock's blocks
    /// and groups are lent to it owned (moved, not copied) and come back
    /// stepped; the same bits as on one thread (ADR 0066 step 6).
    fn step_lent(&mut self, now: &[usize], dts: &[f64], in_group: &[bool]) -> Result<()> {
        let mut units: Vec<OwnedUnit> = now
            .iter()
            .map(|&c| OwnedUnit {
                clock: c,
                t0: self.clock_t[c],
                dt: dts[c],
                step: self.clock_taken[c] as u64,
                blocks: Vec::new(),
                groups: Vec::new(),
            })
            .collect();
        let unit_of = |units: &[OwnedUnit], c: usize| units.iter().position(|u| u.clock == c);
        for (b, &grouped) in in_group.iter().enumerate() {
            if grouped {
                continue;
            }
            if let Some(u) = unit_of(&units, self.model.clock_of[b]) {
                let slot = self.take_slot(b);
                units[u].blocks.push(slot);
            }
        }
        for g in 0..self.plans.len() {
            let plan = Arc::clone(&self.plans[g]);
            let Some(&(first, _)) = plan.members.first() else {
                continue;
            };
            if self.held[first] {
                continue;
            }
            let Some(u) = unit_of(&units, self.model.clock_of[first]) else {
                continue;
            };
            let members = plan
                .members
                .iter()
                .map(|&(b, _)| self.take_slot(b))
                .collect();
            let solver = std::mem::replace(&mut self.model.groups[g].solver, Box::new(LentSolver));
            let scratch = std::mem::take(&mut self.scratch[g]);
            units[u].groups.push(OwnedGroup {
                g,
                plan,
                solver,
                members,
                scratch,
            });
        }
        let threads = crate::parallel::threads();
        let pool = self
            .pool
            .get_or_insert_with(|| crate::parallel::Pool::new(threads.saturating_sub(1)));
        let done = pool.each(units, OwnedUnit::step);
        let mut failed = None;
        for (unit, result, took) in done {
            self.costs.record(unit.clock, took);
            for slot in unit.blocks {
                self.put_slot(slot);
            }
            for group in unit.groups {
                self.model.groups[group.g].solver = group.solver;
                self.scratch[group.g] = group.scratch;
                for slot in group.members {
                    self.put_slot(slot);
                }
            }
            if let (Err(e), None) = (result, &failed) {
                failed = Some(e);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    /// Block `b`'s part of the run, taken out to lend.
    fn take_slot(&mut self, b: usize) -> OwnedSlot {
        OwnedSlot {
            b,
            block: std::mem::replace(&mut self.model.blocks[b], Box::new(Lent)),
            params: std::mem::take(&mut self.model.params[b]),
            inputs: std::mem::take(&mut self.inputs[b]),
            n_in: self.n_in[b],
            state: std::mem::take(&mut self.states[b]),
            outputs: std::mem::take(&mut self.outputs[b]),
            tables: std::mem::take(&mut self.tables[b]),
            pin: std::mem::take(&mut self.population_inputs[b]),
            pout: std::mem::take(&mut self.population_outputs[b]),
            seed: self.seeds[b],
        }
    }

    /// A lent part put back.
    fn put_slot(&mut self, s: OwnedSlot) {
        let b = s.b;
        self.model.blocks[b] = s.block;
        self.model.params[b] = s.params;
        self.inputs[b] = s.inputs;
        self.states[b] = s.state;
        self.outputs[b] = s.outputs;
        self.tables[b] = s.tables;
        self.population_inputs[b] = s.pin;
        self.population_outputs[b] = s.pout;
    }

    pub fn model(&self) -> &Model {
        &self.model
    }

    /// Whether clocks stepping at one instant run on several cores (ADR
    /// 0066 step 6): by their cost (the default), never, or always. The
    /// results are the same bits in every case.
    pub fn set_parallel(&mut self, parallel: crate::parallel::Parallel) {
        self.parallel = parallel;
    }

    /// Change a parameter while running (live sliders). Checked like
    /// [`Model::set_param`].
    pub fn set_param(&mut self, id: BlockId, name: &str, value: f64) -> Result<()> {
        if self.model.is_driven(id, name) {
            return Err(SimError::InvalidSetting {
                setting: name.into(),
                reason: "it is driven by a wire (ADR 0075)".into(),
            });
        }
        self.model.set_param(id, name, value)?;
        if !self.changed.contains(&id.0) {
            self.changed.push(id.0);
        }
        Ok(())
    }

    /// Current value of a parameter.
    pub fn param(&self, id: BlockId, name: &str) -> Result<f64> {
        self.model.param(id, name)
    }

    /// What the model steps as systems of equations of their own: each
    /// fused group, and each block outside one that has equations and
    /// states.
    pub fn systems(&self) -> Vec<System<'_>> {
        let m = &self.model;
        let groups = self.plans.iter().zip(&m.groups).map(|(plan, g)| System {
            sim: self,
            plan: Some(plan),
            members: g.members().to_vec(),
            method: g.method(),
        });
        let single = m
            .block_ids()
            .filter(|&id| m.group_of(id).is_none() && !self.states[id.0].is_empty())
            .filter(|id| m.blocks[id.0].as_equations().is_some())
            .map(|id| System {
                sim: self,
                plan: None,
                members: vec![id],
                method: m.blocks[id.0].method(),
            });
        groups.chain(single).collect()
    }

    /// Speed and accuracy labels of the whole model
    /// ([`Model::labels`] also says what sets them).
    pub fn labels(&self) -> Option<MethodLabels> {
        self.model.labels().map(|l| l.labels)
    }

    pub fn snapshot(&self) -> Snapshot {
        let mut outputs = Vec::with_capacity(self.outputs.len());
        let mut kept = Vec::with_capacity(self.outputs.len());
        for (bi, y) in self.outputs.iter().enumerate() {
            // Computed again from the state, bit for bit: none kept.
            if self.recomputable[bi]
                && !y.is_empty()
                && self
                    .recompute(bi, &self.states[bi], &self.tables[bi])
                    .is_some_and(|z| bits_equal(&z, y))
            {
                outputs.push(Vec::new());
                kept.push(Kept::None);
                continue;
            }
            // Copies of the state, checked bit for bit, are left out.
            let (x, copies) = (&self.states[bi], &self.copies[bi]);
            let copied = !copies.is_empty()
                && copies
                    .iter()
                    .all(|&(o, s, n)| bits_equal(&y[o..o + n], &x[s..s + n]));
            if copied {
                let mut rest = Vec::with_capacity(y.len());
                let mut at = 0;
                let mut ranges = copies.clone();
                ranges.sort_unstable();
                for (o, _, n) in ranges {
                    rest.extend_from_slice(&y[at..o]);
                    at = o + n;
                }
                rest.extend_from_slice(&y[at..]);
                outputs.push(rest);
                kept.push(Kept::ButCopies);
            } else {
                outputs.push(y.clone());
                kept.push(Kept::All);
            }
        }
        Snapshot {
            t: self.t,
            step: self.step,
            states: self.states.clone(),
            tables: self.tables.clone(),
            outputs,
            kept,
            population_outputs: self.population_outputs.clone(),
            params: self.model.params.clone(),
            clocks: self
                .clock_t
                .iter()
                .copied()
                .zip(self.clock_taken.iter().copied())
                .collect(),
            inputs: if self.model.clocks.is_empty() {
                Vec::new()
            } else {
                self.inputs.clone()
            },
            population_inputs: if self.model.clocks.is_empty() {
                Vec::new()
            } else {
                self.population_inputs.clone()
            },
            gates: self.gates.clone(),
            starts: self.starts.clone(),
            held: self.held.clone(),
            memories: self
                .model
                .blocks
                .iter()
                .map(|b| b.as_memory().map(crate::block::Memory::save))
                .collect(),
        }
    }

    /// Block `bi`'s outputs computed from state `x` and tables at the
    /// current time and parameters, on copies, leaving the run as it is.
    fn recompute(&self, bi: usize, x: &[f64], tables: &[Table]) -> Option<Vec<f64>> {
        let mut y = vec![0.0; self.outputs[bi].len()];
        let mut x = x.to_vec();
        let mut tables = tables.to_vec();
        let mut populations: Vec<Vec<f64>> = vec![Vec::new(); self.population_outputs[bi].len()];
        self.model.blocks[bi]
            .compute_outputs(
                self.t,
                StepIo {
                    params: &self.model.params[bi],
                    inputs: &self.inputs[bi][..self.n_in[bi]],
                    state: &mut x,
                    outputs: &mut y,
                    tables: &mut tables,
                    population_inputs: &self.population_inputs[bi],
                    population_outputs: &mut populations,
                },
            )
            .ok()?;
        Some(y)
    }

    /// How many bytes Blocks hold beside their snapshots to go back
    /// ([`Memory::beside`](crate::block::Memory::beside)), together `most`
    /// at most from now on.
    pub fn beside(&self, most: usize) -> usize {
        let all = || self.model.blocks.iter().filter_map(|b| b.as_memory());
        let each = most / all().count().max(1);
        all().map(|m| m.beside(each)).sum()
    }

    /// Rewind to a snapshot taken from this simulator, including the
    /// parameter values in effect when it was taken.
    pub fn restore(&mut self, snap: &Snapshot) {
        self.changed.clear();
        self.t = snap.t;
        for (c, &(t, n)) in snap.clocks.iter().enumerate() {
            self.clock_t[c] = t;
            self.clock_taken[c] = n;
        }
        self.step = snap.step;
        self.gates.clone_from(&snap.gates);
        self.starts.clone_from(&snap.starts);
        self.held.clone_from(&snap.held);
        self.tell(0, &|_| true);
        self.states.clone_from(&snap.states);
        self.tables.clone_from(&snap.tables);
        self.model.params.clone_from(&snap.params);
        for b in 0..self.outputs.len() {
            match snap.kept[b] {
                Kept::All => self.outputs[b].clone_from(&snap.outputs[b]),
                Kept::None => {
                    // As checked when the snapshot was taken.
                    let y = self.recompute(b, &snap.states[b], &snap.tables[b]);
                    let n = self.outputs[b].len();
                    self.outputs[b] = y.unwrap_or_else(|| vec![f64::NAN; n]);
                }
                Kept::ButCopies => {
                    // The kept outputs between the copies, then the copies.
                    let mut ranges = self.copies[b].clone();
                    ranges.sort_unstable();
                    let (rest, x) = (&snap.outputs[b], &snap.states[b]);
                    let y = &mut self.outputs[b];
                    let (mut at, mut from) = (0, 0);
                    for (o, s, n) in ranges {
                        y[at..o].copy_from_slice(&rest[from..from + o - at]);
                        from += o - at;
                        y[o..o + n].copy_from_slice(&x[s..s + n]);
                        at = o + n;
                    }
                    y[at..].copy_from_slice(&rest[from..]);
                }
            }
        }
        // One that cannot be put back fails at its next step, saying so.
        for (block, memory) in self.model.blocks.iter().zip(&snap.memories) {
            if let (Some(m), Some(saved)) = (block.as_memory(), memory) {
                let _ = m.restore(saved.as_deref().unwrap_or_default());
            }
        }
        self.keep_solutions();
        self.population_outputs.clone_from(&snap.population_outputs);
        if snap.clocks.is_empty() {
            self.exchange();
        } else {
            // Inputs as each block last took them.
            self.inputs.clone_from(&snap.inputs);
            self.population_inputs.clone_from(&snap.population_inputs);
        }
    }
}

/// The blocks whose starting values are driven (ADR 0075), drivers first;
/// refused when a driven starting value depends on itself at the start,
/// through its block's outputs, feedthrough or other driven values.
fn starting_order(
    model: &Model,
    routes: &[Route],
    n_in: &[usize],
    driven: &[Vec<usize>],
) -> Result<Vec<usize>> {
    let spec = |b: usize| model.blocks[b].spec();
    let starts = |b: usize| {
        driven[b]
            .iter()
            .any(|&i| spec(b).params[i].initial_condition())
    };
    if !(0..model.blocks.len()).any(starts) {
        return Ok(Vec::new());
    }
    // Edges between blocks along which a value reaches outputs at the
    // start: a driven starting value; a driven parameter or an input an
    // output reads at the same instant.
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); model.blocks.len()];
    let mut start_edges = Vec::new();
    for r in routes {
        let (src, dst) = (r.from_block, r.to_block);
        let s = spec(dst);
        let reaches = if r.to_offset >= n_in[dst] {
            let q = &s.params[driven[dst][r.to_offset - n_in[dst]]];
            if q.initial_condition() {
                start_edges.push((src, dst, q.name.clone()));
                true
            } else {
                s.outputs().any(|p| p.reads_param(&q.name))
            }
        } else {
            let mut at = 0;
            let name = s
                .inputs()
                .find(|p| {
                    let hit = r.to_offset >= at && r.to_offset < at + p.shape.len();
                    at += p.shape.len();
                    hit
                })
                .map(|p| p.name.clone())
                .unwrap_or_default();
            s.outputs().any(|p| p.feedthrough.contains(&name))
        };
        if reaches && !edges[src].contains(&dst) {
            edges[src].push(dst);
        }
    }
    let order = crate::loops::components(&edges);
    let component = |b: usize| order.iter().position(|c| c.contains(&b));
    if let Some((src, dst, name)) = start_edges
        .iter()
        .find(|(src, dst, _)| component(*src) == component(*dst))
    {
        return Err(SimError::InvalidDefinition(format!(
            "the starting value {}.{name} is driven by {}, whose outputs at the start depend \
             on it: driven starting values cannot form a cycle",
            spec(*dst).name,
            spec(*src).name
        )));
    }
    Ok(order.into_iter().flatten().filter(|&b| starts(b)).collect())
}

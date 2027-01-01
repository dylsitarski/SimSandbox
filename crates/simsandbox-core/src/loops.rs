//! Direct feedthrough and algebraic loops (ADR 0040).
//!
//! An output that lists inputs in [`PortSpec::feedthrough`] depends on them
//! at the same instant. Given a set of units (Blocks, or the members of a
//! fused group) and the routes between them, an [`OutputPlan`] orders such
//! outputs so each is computed from inputs whose sources are already final,
//! and groups those that depend on each other in a cycle into loops, which
//! [`OutputPlan::solve`] solves by the model's [`LoopMethod`].
//!
//! [`PortSpec::feedthrough`]: crate::block::PortSpec::feedthrough

use crate::block::{BlockSpec, Causality, Lanes, LANES};
use crate::{Result, SimError};

/// How algebraic loops are solved (`run.loops`, ADR 0040).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoopMethod {
    /// Newton's method on the loop's values, Jacobian by finite differences.
    #[default]
    Newton,
    /// Repeat the loop until it settles; fails when its gain exceeds one.
    FixedPoint,
    /// A model with a loop does not run.
    Refuse,
}

impl LoopMethod {
    pub const ALL: [LoopMethod; 3] = [
        LoopMethod::Newton,
        LoopMethod::FixedPoint,
        LoopMethod::Refuse,
    ];

    /// The name used in model files.
    pub fn name(self) -> &'static str {
        match self {
            LoopMethod::Newton => "newton",
            LoopMethod::FixedPoint => "fixed_point",
            LoopMethod::Refuse => "refuse",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.name() == name)
    }
}

/// What a plan asks of its units as it computes their outputs.
pub(crate) enum Ask<'a> {
    /// All of a unit's outputs from its inputs, its state held.
    Outputs {
        unit: usize,
        inputs: &'a [f64],
        outputs: &'a mut [f64],
    },
    /// The outputs of the units of [`OutputPlan::together`] at this place,
    /// followed to rest as one system (ADR 0127 point 4), from the inputs
    /// of all units: written for those units alone.
    Together {
        place: usize,
        inputs: &'a [Vec<f64>],
        outputs: &'a mut [Vec<f64>],
    },
}

pub(crate) type Eval<'a> = dyn FnMut(Ask<'_>) -> Result<()> + 'a;

/// What a unit is to those wired to it at the same instant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Part {
    /// Evaluated by itself.
    Alone,
    /// Formulas, which can be evaluated within another's search. With when
    /// they are evaluated: their clock, the activated parts they are in.
    Formulas(Vec<usize>),
    /// Comes to rest, by this method: together with others at the same
    /// time and by the same one.
    Steady(Vec<usize>, String),
}

/// Converged when the change is below this, relative to the values.
const TOLERANCE: f64 = 1e-10;
const NEWTON_ITERATIONS: usize = 50;
const FIXED_POINT_ITERATIONS: usize = 500;

/// A route from a unit's outputs to another's inputs (offsets within the
/// fixed arrays).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Link {
    pub from: usize,
    pub from_offset: usize,
    pub to: usize,
    pub to_offset: usize,
    pub len: usize,
    pub factor: f64,
}

/// A route from a unit's output of varying length (a population, or a
/// table's rows) to another's input: their places among the unit's ports
/// of varying length.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RowsLink {
    pub from: usize,
    pub from_index: usize,
    pub to: usize,
    pub to_index: usize,
}

/// An output port of a unit: its index among the unit's outputs and where
/// its values are.
#[derive(Debug, Clone, PartialEq)]
struct Port {
    unit: usize,
    offset: usize,
    len: usize,
    name: String,
    /// An output of varying length: its place among the unit's such
    /// outputs (its values are not in the fixed arrays).
    rows: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
enum Item {
    /// Outputs outside loops of one unit, computed by one evaluation:
    /// ports next to each other in the order, of a unit not wired to
    /// itself, whose evaluation would see the same inputs each time.
    One(Vec<Port>),
    Loop(Vec<Port>),
    /// Units that come to rest together ([`OutputPlan::together`] at this
    /// place).
    Together(Vec<Port>, usize),
}

/// Evaluates the changes of a unit's outputs from those of its inputs.
type EvalAlong<'a> = dyn FnMut(usize, &[Lanes], &mut [Lanes]) + 'a;

/// The order feedthrough outputs are computed in, with their loops.
#[derive(Debug, Clone, Default)]
pub(crate) struct OutputPlan {
    items: Vec<Item>,
    /// Routes into each unit.
    into: Vec<Vec<Link>>,
    together: Vec<Vec<usize>>,
}

impl OutputPlan {
    /// Plan for `units` (their specs, named for messages, and the indices
    /// of their parameters driven by wires) linked by `links`. A unit's
    /// driven parameters are inputs of its own after its ports, one value
    /// each, in the order given (ADR 0075). Fails if a feedthrough
    /// declaration names something that is not an input or parameter of
    /// its Block.
    pub fn new(
        units: &[(&BlockSpec, &str, &[usize])],
        links: &[Link],
        rows_links: &[RowsLink],
        parts: &[Part],
    ) -> Result<Self> {
        // Nodes: outputs with feedthrough.
        let mut nodes: Vec<Port> = Vec::new();
        let mut depends: Vec<Vec<(usize, usize)>> = Vec::new(); // (unit, input offset..len) pairs
                                                                // The inputs of varying length each node depends on, by place.
        let mut depends_rows: Vec<Vec<usize>> = Vec::new();
        for (u, (spec, name, driven)) in units.iter().enumerate() {
            let mut offset = 0;
            let mut varying = 0;
            for p in spec.outputs() {
                if let Some(list) = &p.param_feedthrough {
                    if let Some(q) = list
                        .iter()
                        .find(|q| !spec.params.iter().any(|s| &s.name == *q))
                    {
                        return Err(SimError::InvalidDefinition(format!(
                            "{name}.{} depends on '{q}', which is not a parameter of '{name}'",
                            p.name
                        )));
                    }
                }
                let len = p.shape.len();
                // Driven parameters it reads at the same instant; starting
                // values are read only when the block starts.
                let params: Vec<(usize, usize)> = driven
                    .iter()
                    .enumerate()
                    .filter(|&(_, &i)| {
                        let q = &spec.params[i];
                        !q.initial_condition() && p.reads_param(&q.name)
                    })
                    .map(|(j, _)| (spec.input_len() + j, 1))
                    .collect();
                let rows = p.shape.is_variable().then_some(varying);
                if p.shape.is_variable() {
                    varying += 1;
                }
                // What comes to rest does so with those it is wired to,
                // whatever it reads itself.
                let steady = matches!(parts[u], Part::Steady(..));
                if steady || !p.feedthrough.is_empty() || !params.is_empty() {
                    let mut deps = Vec::new();
                    let mut deps_rows = Vec::new();
                    for i in &p.feedthrough {
                        if let Some(k) = spec
                            .inputs()
                            .filter(|q| q.shape.is_variable())
                            .position(|q| q.name == *i)
                        {
                            deps_rows.push(k);
                            continue;
                        }
                        let (off, n) = input_range(spec, i).ok_or_else(|| {
                            SimError::InvalidDefinition(format!(
                                "{name}.{} depends on '{i}', which is not an input of '{name}'",
                                p.name
                            ))
                        })?;
                        deps.push((off, n));
                    }
                    deps.extend(params);
                    nodes.push(Port {
                        unit: u,
                        offset,
                        len,
                        name: format!("{name}.{}", p.name),
                        rows,
                    });
                    depends.push(deps);
                    depends_rows.push(deps_rows);
                }
                offset += len;
            }
        }
        // Edges: P -> Q when a route from P's values reaches an input Q
        // depends on.
        let overlaps = |a: usize, an: usize, b: usize, bn: usize| a < b + bn && b < a + an;
        let mut edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for (q, node) in nodes.iter().enumerate() {
            for &(off, n) in &depends[q] {
                for l in links.iter().filter(|l| l.to == node.unit) {
                    if !overlaps(l.to_offset, l.len, off, n) {
                        continue;
                    }
                    for (p, src) in nodes.iter().enumerate() {
                        if src.rows.is_none()
                            && src.unit == l.from
                            && overlaps(src.offset, src.len, l.from_offset, l.len)
                        {
                            edges[p].push(q);
                        }
                    }
                }
            }
            // Through rows: from the output of varying length feeding an
            // input this one depends on.
            for &k in &depends_rows[q] {
                for l in rows_links
                    .iter()
                    .filter(|l| l.to == node.unit && l.to_index == k)
                {
                    for (p, src) in nodes.iter().enumerate() {
                        if src.unit == l.from && src.rows == Some(l.from_index) {
                            edges[p].push(q);
                        }
                    }
                }
            }
        }
        // Within a set: wired to each other, or to itself.
        let wired = |c: &[usize]| {
            c.iter().any(|&i| {
                nodes[i].unit != nodes[c[0]].unit || edges[i].iter().any(|j| c.contains(j))
            })
        };
        // What comes to rest gives all its outputs there at once.
        let mut edges = edges.clone();
        for i in 1..nodes.len() {
            let u = nodes[i].unit;
            if nodes[i - 1].unit == u && matches!(parts[u], Part::Steady(..)) {
                edges[i - 1].push(i);
                edges[i].push(i - 1);
            }
        }
        let sets = steady_sets(&edges, |i| &parts[nodes[i].unit]);
        let mut together: Vec<Vec<usize>> = Vec::new();
        let items = sets
            .into_iter()
            .map(|(c, steady)| {
                let looped = wired(&c);
                if steady && looped {
                    let ports: Vec<Port> = c.into_iter().map(|i| nodes[i].clone()).collect();
                    let mut units: Vec<usize> = ports.iter().map(|p| p.unit).collect();
                    units.sort_unstable();
                    units.dedup();
                    together.push(units);
                    return Ok(Item::Together(ports, together.len() - 1));
                }
                if looped && c.iter().any(|&i| nodes[i].rows.is_some()) {
                    let names: Vec<&str> = c.iter().map(|&i| nodes[i].name.as_str()).collect();
                    return Err(SimError::AlgebraicLoop(format!(
                        "{} form a loop through a table's rows (or a population), which cannot be solved; break it with a state",
                        names.join(" → ")
                    )));
                }
                Ok(if looped {
                    Item::Loop(c.into_iter().map(|i| nodes[i].clone()).collect())
                } else {
                    Item::One(c.into_iter().map(|i| nodes[i].clone()).collect())
                })
            })
            .collect::<Result<Vec<Item>>>()?;
        // A unit's outputs next to each other in the order are computed
        // by one evaluation, not one each, when its inputs cannot change
        // between them: none come from itself.
        let wired_to_itself = |u: usize| {
            links.iter().any(|l| l.from == u && l.to == u)
                || rows_links.iter().any(|l| l.from == u && l.to == u)
        };
        let mut merged: Vec<Item> = Vec::with_capacity(items.len());
        for item in items {
            if let (Some(Item::One(before)), Item::One(next)) = (merged.last_mut(), &item) {
                let u = next[0].unit;
                if before[0].unit == u && !wired_to_itself(u) {
                    before.extend(next.iter().cloned());
                    continue;
                }
            }
            merged.push(item);
        }
        let mut into = vec![Vec::new(); units.len()];
        for l in links {
            into[l.to].push(*l);
        }
        Ok(Self {
            items: merged,
            into,
            together,
        })
    }

    /// The sets of units followed to rest as one system each.
    pub fn together(&self) -> &[Vec<usize>] {
        &self.together
    }

    /// The loops, each as the names of its outputs (`block.port`).
    pub fn loops(&self) -> Vec<Vec<String>> {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Loop(ports) => Some(ports.iter().map(|p| p.name.clone()).collect()),
                _ => None,
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether every one of `unit`'s `len` output values is computed by
    /// [`OutputPlan::solve`] on its own, outside any loop: what it held
    /// before is then never read.
    pub fn computes_all_of(&self, unit: usize, len: usize) -> bool {
        let mut covered = 0;
        for item in &self.items {
            match item {
                Item::One(ports) | Item::Together(ports, _) => {
                    let own = ports.iter().filter(|p| p.unit == unit);
                    covered += own.map(|p| p.len).sum::<usize>()
                }
                Item::Loop(ports) if ports.iter().any(|p| p.unit == unit) => return false,
                _ => {}
            }
        }
        len > 0 && covered == len
    }

    /// Make the feedthrough outputs consistent with their inputs. Other
    /// outputs must already be final. `eval` computes what is asked.
    /// `scratch` holds a unit's outputs as computed, kept by the caller
    /// between calls.
    pub fn solve(
        &self,
        method: LoopMethod,
        outputs: &mut [Vec<f64>],
        inputs: &mut [Vec<f64>],
        eval: &mut Eval<'_>,
        scratch: &mut Vec<f64>,
    ) -> Result<()> {
        self.solve_active(method, outputs, inputs, eval, None, scratch)
    }

    /// [`OutputPlan::solve`] for the units `active` marks only (ADR 0066
    /// step 4b: the blocks whose clock has an instant now); the others
    /// keep their outputs and their inputs.
    pub fn solve_active(
        &self,
        method: LoopMethod,
        outputs: &mut [Vec<f64>],
        inputs: &mut [Vec<f64>],
        eval: &mut Eval<'_>,
        active: Option<&[bool]>,
        scratch: &mut Vec<f64>,
    ) -> Result<()> {
        let on = |u: usize| active.is_none_or(|a| a[u]);
        for item in &self.items {
            match item {
                Item::One(ports) if !on(ports[0].unit) => {}
                Item::One(ports) => {
                    self.compute(&ports[0], outputs, inputs, eval, scratch)?;
                    for p in ports {
                        outputs[p.unit][p.offset..p.offset + p.len]
                            .copy_from_slice(&scratch[p.offset..p.offset + p.len]);
                    }
                }
                Item::Together(ports, place) => {
                    // (All at the same time, by their `Part`.)
                    if !on(ports[0].unit) {
                        continue;
                    }
                    let units = &self.together[*place];
                    for &u in units {
                        self.route(u, outputs, inputs);
                    }
                    let mut found: Vec<Vec<f64>> = vec![Vec::new(); outputs.len()];
                    for &u in units {
                        found[u].resize(outputs[u].len(), 0.0);
                    }
                    eval(Ask::Together {
                        place: *place,
                        inputs,
                        outputs: &mut found,
                    })?;
                    for p in ports {
                        outputs[p.unit][p.offset..p.offset + p.len]
                            .copy_from_slice(&found[p.unit][p.offset..p.offset + p.len]);
                    }
                }
                Item::Loop(ports) if ports.iter().all(|p| on(p.unit)) => {
                    self.solve_loop(method, ports, outputs, inputs, eval)?
                }
                Item::Loop(ports) => {
                    // Part of a loop is between its instants: solved with
                    // those ports held.
                    let now: Vec<Port> = ports.iter().filter(|p| on(p.unit)).cloned().collect();
                    if !now.is_empty() {
                        self.solve_loop(method, &now, outputs, inputs, eval)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether some outputs are found together, in a loop or at rest.
    pub fn has_loops(&self) -> bool {
        self.items.iter().any(|i| !matches!(i, Item::One(_)))
    }

    /// Route a unit's inputs from the current outputs.
    fn route(&self, unit: usize, outputs: &[Vec<f64>], inputs: &mut [Vec<f64>]) {
        for l in &self.into[unit] {
            for k in 0..l.len {
                inputs[unit][l.to_offset + k] = l.factor * outputs[l.from][l.from_offset + k];
            }
        }
    }

    /// As [`OutputPlan::solve`], on the changes of outputs and inputs
    /// (ADR 0127 point 5): `eval` gives those of a unit's outputs from
    /// those of its inputs. For plans without loops.
    pub fn along(
        &self,
        outputs: &mut [Vec<Lanes>],
        inputs: &mut [Vec<Lanes>],
        scratch: &mut Vec<Lanes>,
        eval: &mut EvalAlong<'_>,
    ) {
        for item in &self.items {
            let Item::One(ports) = item else { continue };
            let unit = ports[0].unit;
            for l in &self.into[unit] {
                for k in 0..l.len {
                    inputs[unit][l.to_offset + k] =
                        outputs[l.from][l.from_offset + k].map(|v| l.factor * v);
                }
            }
            scratch.clear();
            scratch.resize(outputs[unit].len(), [0.0; LANES]);
            eval(unit, &inputs[unit], scratch);
            for p in ports {
                outputs[p.unit][p.offset..p.offset + p.len]
                    .copy_from_slice(&scratch[p.offset..p.offset + p.len]);
            }
        }
    }

    /// Route a unit's inputs from the current outputs and evaluate it into
    /// `scratch`.
    fn compute(
        &self,
        p: &Port,
        outputs: &[Vec<f64>],
        inputs: &mut [Vec<f64>],
        eval: &mut Eval<'_>,
        scratch: &mut Vec<f64>,
    ) -> Result<()> {
        self.route(p.unit, outputs, inputs);
        scratch.clear();
        scratch.resize(outputs[p.unit].len(), 0.0);
        eval(Ask::Outputs {
            unit: p.unit,
            inputs: &inputs[p.unit],
            outputs: scratch,
        })
    }

    /// The loop's values after one pass: every port computed from `v`.
    fn pass(
        &self,
        ports: &[Port],
        v: &[f64],
        outputs: &mut [Vec<f64>],
        inputs: &mut [Vec<f64>],
        eval: &mut Eval<'_>,
    ) -> Result<Vec<f64>> {
        scatter(ports, v, outputs);
        let mut out = Vec::with_capacity(v.len());
        let mut scratch = Vec::new();
        for (k, p) in ports.iter().enumerate() {
            // Outputs are not written during a pass: the unit before, the
            // same, computed the same values.
            if k == 0 || ports[k - 1].unit != p.unit {
                self.compute(p, outputs, inputs, eval, &mut scratch)?;
            }
            out.extend_from_slice(&scratch[p.offset..p.offset + p.len]);
        }
        Ok(out)
    }

    fn solve_loop(
        &self,
        method: LoopMethod,
        ports: &[Port],
        outputs: &mut [Vec<f64>],
        inputs: &mut [Vec<f64>],
        eval: &mut Eval<'_>,
    ) -> Result<()> {
        let names = || {
            ports
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>()
                .join(" → ")
        };
        let mut v: Vec<f64> = ports
            .iter()
            .flat_map(|p| outputs[p.unit][p.offset..p.offset + p.len].iter().copied())
            .collect();
        let converged = |v: &[f64], d: &[f64]| {
            let scale = v.iter().fold(1.0f64, |m, x| m.max(x.abs()));
            d.iter().all(|x| x.abs() <= TOLERANCE * scale)
        };
        let fail = |what: String| SimError::AlgebraicLoop(format!("the loop {} {what}", names()));
        match method {
            LoopMethod::Refuse => return Err(fail("is not solved (run.loops is 'refuse')".into())),
            LoopMethod::FixedPoint => {
                for _ in 0..FIXED_POINT_ITERATIONS {
                    let g = self.pass(ports, &v, outputs, inputs, eval)?;
                    let d: Vec<f64> = g.iter().zip(&v).map(|(a, b)| a - b).collect();
                    v = g;
                    if !v.iter().all(|x| x.is_finite()) {
                        break;
                    }
                    if converged(&v, &d) {
                        scatter(ports, &v, outputs);
                        return Ok(());
                    }
                }
                return Err(fail(format!(
                    "did not settle in {FIXED_POINT_ITERATIONS} passes by fixed-point \
                     iteration; try run.loops 'newton'"
                )));
            }
            LoopMethod::Newton => {}
        }
        let n = v.len();
        for _ in 0..NEWTON_ITERATIONS {
            let g = self.pass(ports, &v, outputs, inputs, eval)?;
            let r: Vec<f64> = g.iter().zip(&v).map(|(a, b)| a - b).collect();
            if converged(&v, &r) {
                v = g;
                scatter(ports, &v, outputs);
                return Ok(());
            }
            // J = dG/dv − I by forward differences; solve J Δ = −r.
            let mut j = vec![0.0; n * n];
            for c in 0..n {
                let h = 1e-7 * v[c].abs().max(1.0);
                let mut w = v.clone();
                w[c] += h;
                let gh = self.pass(ports, &w, outputs, inputs, eval)?;
                for row in 0..n {
                    j[row * n + c] = (gh[row] - g[row]) / h - if row == c { 1.0 } else { 0.0 };
                }
            }
            let rhs: Vec<f64> = r.iter().map(|x| -x).collect();
            let delta = gauss(&mut j, rhs, n)
                .ok_or_else(|| fail("has no unique solution here (singular Jacobian)".into()))?;
            for (x, d) in v.iter_mut().zip(&delta) {
                *x += d;
            }
            if !v.iter().all(|x| x.is_finite()) {
                break;
            }
        }
        Err(fail(format!(
            "did not converge in {NEWTON_ITERATIONS} Newton iterations"
        )))
    }
}

/// The sets of outputs computed together, sources first, and whether each
/// is only of units that come to rest by one method and formulas: those
/// wired to each other, directly, in a loop, or through formulas.
fn steady_sets<'a>(
    edges: &[Vec<usize>],
    part: impl Fn(usize) -> &'a Part,
) -> Vec<(Vec<usize>, bool)> {
    let n = edges.len();
    let plain = components(edges);
    let steady: Vec<usize> = (0..n)
        .filter(|&i| matches!(part(i), Part::Steady(..)))
        .collect();
    if steady.is_empty() {
        return plain.into_iter().map(|c| (c, false)).collect();
    }
    // Which outputs a set may hold, for the method of `k`.
    let fits = |k: usize, i: usize| match (part(k), part(i)) {
        (a @ Part::Steady(..), b @ Part::Steady(..)) => a == b,
        (Part::Steady(at, _), Part::Formulas(when)) => at == when,
        _ => false,
    };
    let mut back: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (p, to) in edges.iter().enumerate() {
        to.iter().for_each(|&q| back[q].push(p));
    }
    // All reached from (or reaching) one of `k`'s method through what fits.
    let reached = |k: usize, edges: &[Vec<usize>]| {
        let mut seen = vec![false; n];
        let mut next: Vec<usize> = steady.iter().copied().filter(|&i| fits(k, i)).collect();
        next.iter().for_each(|&i| seen[i] = true);
        while let Some(i) = next.pop() {
            for &j in &edges[i] {
                if !seen[j] && fits(k, j) {
                    seen[j] = true;
                    next.push(j);
                }
            }
        }
        seen
    };
    // Units between two of a method go with both: an edge back for each.
    let mut both = edges.to_vec();
    let mut done: Vec<&Part> = Vec::new();
    for &k in &steady {
        if done.contains(&part(k)) {
            continue;
        }
        done.push(part(k));
        let (after, before) = (reached(k, edges), reached(k, &back));
        for (p, to) in edges.iter().enumerate() {
            for &q in to {
                if after[p] && before[q] {
                    both[q].push(p);
                }
            }
        }
    }
    let one = |c: &[usize]| {
        let of = c.iter().find(|i| steady.contains(i));
        of.is_some_and(|&k| c.iter().all(|&i| fits(k, i)))
    };
    let said = |sets: Vec<Vec<usize>>| -> Vec<(Vec<usize>, bool)> {
        let with = |c: Vec<usize>| {
            let one = one(&c);
            (c, one)
        };
        sets.into_iter().map(with).collect()
    };
    // Where something else lies between, they are not put together.
    let sets = components(&both);
    if sets
        .iter()
        .any(|c| c.iter().any(|i| steady.contains(i)) && !one(c))
    {
        return said(plain);
    }
    said(sets)
}

fn scatter(ports: &[Port], v: &[f64], outputs: &mut [Vec<f64>]) {
    let mut k = 0;
    for p in ports {
        outputs[p.unit][p.offset..p.offset + p.len].copy_from_slice(&v[k..k + p.len]);
        k += p.len;
    }
}

/// Offset and length of a named input in a Block's fixed input array.
fn input_range(spec: &BlockSpec, name: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    for p in spec
        .ports
        .iter()
        .filter(|p| p.causality == Causality::Input)
    {
        if p.name == name {
            return (!p.shape.is_variable()).then_some((offset, p.shape.len()));
        }
        offset += p.shape.len();
    }
    None
}

/// Solve the dense system `a x = b` (n × n, row-major) by Gaussian
/// elimination with partial pivoting; `None` if singular.
fn gauss(a: &mut [f64], mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for col in 0..n {
        let pivot =
            (col..n).max_by(|&i, &k| a[i * n + col].abs().total_cmp(&a[k * n + col].abs()))?;
        if a[pivot * n + col].abs() < 1e-300 {
            return None;
        }
        if pivot != col {
            for c in 0..n {
                a.swap(pivot * n + c, col * n + c);
            }
            b.swap(pivot, col);
        }
        for row in col + 1..n {
            let f = a[row * n + col] / a[col * n + col];
            for c in col..n {
                a[row * n + c] -= f * a[col * n + c];
            }
            b[row] -= f * b[col];
        }
    }
    let mut x = vec![0.0; n];
    for row in (0..n).rev() {
        let s: f64 = (row + 1..n).map(|c| a[row * n + c] * x[c]).sum();
        x[row] = (b[row] - s) / a[row * n + row];
    }
    Some(x)
}

/// Strongly connected components (Tarjan), sources first: every edge goes
/// from a component to itself or to a later one.
pub(crate) fn components(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    struct State<'a> {
        edges: &'a [Vec<usize>],
        index: Vec<Option<usize>>,
        low: Vec<usize>,
        on_stack: Vec<bool>,
        stack: Vec<usize>,
        next: usize,
        out: Vec<Vec<usize>>,
    }
    fn visit(s: &mut State<'_>, v: usize) {
        s.index[v] = Some(s.next);
        s.low[v] = s.next;
        s.next += 1;
        s.stack.push(v);
        s.on_stack[v] = true;
        for k in 0..s.edges[v].len() {
            let w = s.edges[v][k];
            match s.index[w] {
                None => {
                    visit(s, w);
                    s.low[v] = s.low[v].min(s.low[w]);
                }
                Some(i) if s.on_stack[w] => s.low[v] = s.low[v].min(i),
                Some(_) => {}
            }
        }
        if Some(s.low[v]) == s.index[v] {
            let mut c = Vec::new();
            loop {
                let w = s.stack.pop().expect("on the stack");
                s.on_stack[w] = false;
                c.push(w);
                if w == v {
                    break;
                }
            }
            c.sort_unstable();
            s.out.push(c);
        }
    }
    let n = edges.len();
    let mut s = State {
        edges,
        index: vec![None; n],
        low: vec![0; n],
        on_stack: vec![false; n],
        stack: Vec::new(),
        next: 0,
        out: Vec::new(),
    };
    for v in 0..n {
        if s.index[v].is_none() {
            visit(&mut s, v);
        }
    }
    // Tarjan finishes sinks first.
    s.out.reverse();
    s.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_come_sources_first_with_cycles_together() {
        // 0 -> 1 -> 2 -> 1, 2 -> 3, 4 alone, 5 -> 5.
        let edges = vec![vec![1], vec![2], vec![1, 3], vec![], vec![], vec![5]];
        let c = components(&edges);
        let pos = |v: usize| c.iter().position(|x| x.contains(&v)).unwrap();
        assert!(c.contains(&vec![1, 2]));
        assert!(pos(0) < pos(1) && pos(1) < pos(3));
        assert_eq!(c.iter().map(Vec::len).sum::<usize>(), 6);
    }

    #[test]
    fn feedthrough_must_name_an_input() {
        use crate::block::{BlockSpec, Domain, PortSpec, Shape, TimeSemantics};
        use crate::units::Unit;
        let spec = BlockSpec::new("b", Domain::Equations)
            .input("u", Unit::DIMENSIONLESS, Shape::Scalar)
            .port(PortSpec::output("y", Unit::DIMENSIONLESS, Shape::Scalar).depends_on(&["v"]))
            .time(TimeSemantics::Stateless);
        let err = OutputPlan::new(&[(&spec, "b", &[])], &[], &[], &[Part::Alone]).unwrap_err();
        assert!(err.to_string().contains("b.y depends on 'v'"), "{err}");
    }

    #[test]
    fn gaussian_elimination_solves_and_detects_singularity() {
        let mut a = vec![0.0, 2.0, 1.0, 1.0];
        let x = gauss(&mut a, vec![4.0, 3.0], 2).unwrap();
        assert_eq!(x, [1.0, 2.0]);
        let mut s = vec![1.0, 2.0, 2.0, 4.0];
        assert!(gauss(&mut s, vec![1.0, 2.0], 2).is_none());
    }
}

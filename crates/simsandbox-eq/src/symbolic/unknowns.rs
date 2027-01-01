//! Finding a block's unknowns (ADR 0127): the values for which its
//! equations hold, by Newton's method ([`crate::newton`]) from the last
//! solution, and how they change with what they depend on.
//!
//! The last solution is the one the block's outputs hold at the start of
//! a step, given by the kernel (`simsandbox_core::block::Unknowns`), so
//! every evaluation within a step starts its search from the same values
//! and depends only on what it is given: a run that is rewound, replayed
//! or gone on from has the same bits. Where there is none yet, the search
//! starts from the unknown's parameter (`E0`).

use super::declare::Declared;
use super::layout::Registers;
use super::shaped::Shaped;
use super::statements::definition_error;
use super::{element_name, EquationSet};
use crate::implicit::Jacobian;
use crate::newton::{solve, Failure, Lost, Pattern, Residual, Solved};
use simsandbox_core::block::{Lanes, LANES};
use simsandbox_core::registry::{MethodOption, MethodSettings};
use simsandbox_core::{Result, SimError};
use simsandbox_expr::program::{Span, Tangents};
use simsandbox_expr::Program;
use std::cell::RefCell;

/// An unknown's correction this small beside it has converged, unless the
/// option `rtol` says otherwise.
const TOLERANCE: f64 = 1e-10;
/// An unknown is perturbed by about this part of its size for derivatives
/// by differences.
const PERTURBATION: f64 = 1.5e-8;
/// Method options the solver takes (ADR 0127 point 3).
pub const SOLVER_OPTIONS: [&str; 2] = ["rtol", "jacobian"];

/// Where the search for one unknown starts.
struct Start {
    /// Its output, and its values among the unknowns.
    name: String,
    at: usize,
    len: usize,
    /// The register of its parameter `E0` and the factor to its unit, or
    /// its values in the registers of `froms`.
    param: Option<(usize, f64)>,
    from: Option<Span>,
}

/// What finds a block's unknowns.
pub(super) struct Unknowns {
    /// Their registers: after those of all they depend on.
    pub(super) at: usize,
    pub(super) len: usize,
    starts: Vec<Start>,
    /// For each equation (an array's has one per cell), its line.
    lines: Vec<usize>,
    /// Computes every left side, then every right side, from `sides_at`.
    sides: Program,
    sides_at: usize,
    froms: Option<Program>,
    pattern: Pattern,
    /// For each unknown's value, the registers before `at` it depends on.
    reach: Vec<Vec<usize>>,
    rtol: f64,
    jacobian: Jacobian,
    /// The last solution; empty before the first step.
    last: RefCell<Vec<f64>>,
    work: RefCell<Work>,
    failure: RefCell<Option<String>>,
}

/// What is kept between evaluations to save time; none of it changes what
/// they give.
struct Work {
    sides: Vec<f64>,
    froms: Vec<f64>,
    /// The sides' derivatives with respect to the unknowns, and to what
    /// they depend on.
    by_unknowns: Option<(Tangents, Vec<Lanes>)>,
    by_given: Option<(Tangents, Vec<Lanes>)>,
    /// The latest search.
    found: Option<Found>,
}

struct Found {
    /// What the unknowns were found for.
    given: Vec<f64>,
    values: Vec<f64>,
    /// The equations' derivatives there, or why there is no solution.
    result: std::result::Result<Solved, String>,
}

/// The equations at one instant, as Newton's method asks for them.
struct Sides<'a> {
    u: &'a Unknowns,
    v: &'a mut Vec<f64>,
    along: &'a mut Option<(Tangents, Vec<Lanes>)>,
}

impl Residual for Sides<'_> {
    fn values(&mut self, x: &[f64], f: &mut [f64], size: &mut [f64]) {
        let (at, n) = (self.u.sides_at, self.u.len);
        self.v[self.u.at..self.u.at + n].copy_from_slice(x);
        self.u.sides.run(self.v);
        for i in 0..n {
            let (l, r) = (self.v[at + i], self.v[at + n + i]);
            f[i] = l - r;
            size[i] = l.abs().max(r.abs());
        }
    }

    fn jacobian(&mut self, x: &[f64], put: &mut dyn FnMut(usize, usize, f64)) {
        let (u, n) = (self.u, self.u.len);
        let (at, sides) = (u.at, u.sides_at);
        self.v[at..at + n].copy_from_slice(x);
        let colours = u.pattern.colours();
        let mut differences = Vec::new();
        if u.jacobian == Jacobian::Exact {
            let (tangents, d) = self
                .along
                .get_or_insert_with(|| (u.sides.along(at..at + n), u.sides.changes()));
            for (c, together) in colours.chunks(LANES).enumerate() {
                d[at..at + n].fill([0.0; LANES]);
                for (l, colour) in together.iter().enumerate() {
                    colour.iter().for_each(|&j| d[at + j][l] = 1.0);
                }
                u.sides.run_along(tangents, self.v, d);
                for (l, colour) in together.iter().enumerate() {
                    let of = |i: usize| d[sides + i][l] - d[sides + n + i][l];
                    let finite = colour
                        .iter()
                        .all(|&j| u.pattern.equations_of(j).all(|i| of(i).is_finite()));
                    if !finite {
                        differences.push(c * LANES + l);
                        continue;
                    }
                    for &j in colour {
                        u.pattern.equations_of(j).for_each(|i| put(j, i, of(i)));
                    }
                }
            }
        } else {
            differences.extend(0..colours.len());
        }
        if differences.is_empty() {
            return;
        }
        let largest = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        let floor = if largest > 0.0 { largest } else { 1.0 };
        let (mut f0, mut f1, mut size) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        let mut moved = x.to_vec();
        self.values(x, &mut f0, &mut size);
        for c in differences {
            for &j in &colours[c] {
                let of = if x[j] == 0.0 { floor } else { x[j].abs() };
                moved[j] = x[j] + PERTURBATION * of;
            }
            self.values(&moved, &mut f1, &mut size);
            for &j in &colours[c] {
                let by = moved[j] - x[j];
                let change = |i: usize| (f1[i] - f0[i]) / by;
                u.pattern.equations_of(j).for_each(|i| put(j, i, change(i)));
                moved[j] = x[j];
            }
        }
    }
}

impl Unknowns {
    /// For the definition `d`, whose programs compute its equations'
    /// `sides` and `froms`; `None` without unknowns. An error where the
    /// equations cannot determine them.
    pub(super) fn new(
        d: &Declared,
        s: &Shaped,
        r: &Registers,
        sides: Option<Program>,
        froms: Option<Program>,
    ) -> Result<Option<Self>> {
        let (Some(first), Some(sides)) = (d.unknowns.first(), sides) else {
            return Ok(None);
        };
        let at = r.spans[r.defined[0]].at;
        let given = 1 + r.layout.states + r.layout.inputs + r.layout.params;
        assert_eq!(at, given, "the unknowns follow what they depend on");
        let mut starts = Vec::new();
        let mut names = Vec::new();
        for (k, u) in d.unknowns.iter().enumerate() {
            let (var, len) = (r.defined[k], r.spans[r.defined[k]].len);
            starts.push(Start {
                name: u.name.clone(),
                at: names.len(),
                len,
                param: s.searches[k].map(|p| {
                    let p = r.params[p];
                    (r.spans[p].at, r.scales[p] / r.scales[var])
                }),
                from: r.froms[k].map(|f| r.spans[f]),
            });
            match s.arrays.of(&u.name).is_empty() {
                true => names.push(u.name.clone()),
                false => names.extend((0..len).map(|c| element_name(&u.name, c))),
            }
        }
        let n = names.len();
        let sides_at = r.spans[r.sides[0][0]].at;
        let lines: Vec<usize> = d
            .implicit
            .iter()
            .zip(&r.sides[0])
            .flat_map(|(i, &v)| std::iter::repeat_n(i.number, r.spans[v].len))
            .collect();
        // Which unknowns each equation holds, and what else.
        let both = |from: std::ops::Range<usize>| -> Vec<Vec<usize>> {
            let of = sides.dependencies(from, sides_at..sides_at + 2 * n);
            (0..n)
                .map(|i| {
                    let mut all = [&of[i][..], &of[n + i][..]].concat();
                    all.sort_unstable();
                    all.dedup();
                    all
                })
                .collect()
        };
        let holds = both(at..at + n);
        let pattern = Pattern::new(&holds).map_err(|j| {
            let u = starts
                .iter()
                .position(|s| (s.at..s.at + s.len).contains(&j));
            let line = d.unknowns[u.unwrap_or(0)].line;
            let why = match holds.iter().position(Vec::is_empty) {
                Some(i) => format!("the equation of line {} holds no unknown", lines[i]),
                None => "every equation that holds it is needed for another unknown".into(),
            };
            definition_error(
                line.max(first.line),
                1,
                format!("the equations do not determine {}: {why}", names[j]),
            )
        })?;
        let reach = reached(&holds, &both(0..at));
        let work = RefCell::new(Work {
            sides: sides.registers(),
            froms: froms.as_ref().map_or_else(Vec::new, Program::registers),
            by_unknowns: None,
            by_given: None,
            found: None,
        });
        Ok(Some(Self {
            at,
            len: n,
            starts,
            lines,
            sides,
            sides_at,
            froms,
            pattern,
            reach,
            rtol: TOLERANCE,
            jacobian: Jacobian::Exact,
            last: RefCell::default(),
            work,
            failure: RefCell::default(),
        }))
    }

    /// Its programs, for the code they run.
    pub(super) fn programs_mut(&mut self) -> impl Iterator<Item = &mut Program> {
        std::iter::once(&mut self.sides).chain(&mut self.froms)
    }

    /// How closely the unknowns are found, beside their size.
    pub(super) fn rtol(&self) -> f64 {
        self.rtol
    }

    /// Searches start from `E0` again.
    pub(super) fn forget(&self) {
        self.last.borrow_mut().clear();
        self.work.borrow_mut().found = None;
    }

    /// Searches start from `values` from now on; those that are not
    /// numbers start from `E0`.
    fn start_from(&self, values: &[f64]) {
        let mut last = self.last.borrow_mut();
        if last.len() != values.len()
            || last
                .iter()
                .zip(values)
                .any(|(a, b)| a.to_bits() != b.to_bits())
        {
            last.clear();
            last.extend_from_slice(values);
            self.work.borrow_mut().found = None;
        }
    }

    /// Where the search starts, `v` the registers of `froms` with what is
    /// given in them.
    fn start(&self, given: &[f64], v: &mut [f64]) -> Vec<f64> {
        if let Some(froms) = &self.froms {
            v[..self.at].copy_from_slice(given);
            froms.run(v);
        }
        let last = self.last.borrow();
        let mut x = Vec::with_capacity(self.len);
        for s in &self.starts {
            let before = last.get(s.at..s.at + s.len);
            match (s.from, before, s.param) {
                (Some(f), ..) => x.extend_from_slice(&v[f.at..f.at + f.len]),
                (None, Some(b), _) if b.iter().all(|v| v.is_finite()) => x.extend_from_slice(b),
                (None, _, Some((p, f))) => x.resize(x.len() + s.len, given[p] * f),
                (None, _, None) => unreachable!("a search starts somewhere"),
            }
        }
        x
    }

    /// The unknowns for what is `given` (the registers before theirs),
    /// put in `out`; not numbers where there is no solution, and
    /// [`EquationSet::failure`] then says why.
    pub(super) fn find(&self, block: &str, given: &[f64], out: &mut [f64]) {
        let work = &mut *self.work.borrow_mut();
        let same = |f: &Found| {
            f.given.len() == given.len()
                && f.given
                    .iter()
                    .zip(given)
                    .all(|(a, b)| a.to_bits() == b.to_bits())
        };
        if !work.found.as_ref().is_some_and(same) {
            let mut x = self.start(given, &mut work.froms);
            work.sides[..self.at].copy_from_slice(given);
            let mut system = Sides {
                u: self,
                v: &mut work.sides,
                along: &mut work.by_unknowns,
            };
            let result = solve(&self.pattern, &mut system, &mut x, self.rtol)
                .map_err(|l| self.says(block, given[0], &x, &l));
            if result.is_err() {
                x.fill(f64::NAN);
            }
            work.found = Some(Found {
                given: given.to_vec(),
                values: x,
                result,
            });
        }
        let found = work.found.as_ref().expect("just searched");
        out.copy_from_slice(&found.values);
        if let Err(why) = &found.result {
            self.failure.borrow_mut().get_or_insert_with(|| why.clone());
        }
    }

    /// Why no solution was found, where the search ended at `x`.
    fn says(&self, block: &str, t: f64, x: &[f64], lost: &Lost) -> String {
        // The equation furthest from holding, and the unknown it is for.
        let off = |i: usize| {
            let o = (lost.f[i] / lost.size[i]).abs();
            if lost.f[i] == 0.0 {
                0.0
            } else if o.is_nan() {
                f64::INFINITY
            } else {
                o
            }
        };
        let worst = (0..self.len).fold(0, |w, i| if off(i) > off(w) { i } else { w });
        let j = lost
            .unknown
            .unwrap_or_else(|| self.pattern.unknown_of(worst));
        let of = self
            .starts
            .iter()
            .find(|s| (s.at..s.at + s.len).contains(&j))
            .expect("one of them");
        let name = if of.len == 1 {
            of.name.clone()
        } else {
            element_name(&of.name, j - of.at)
        };
        let why = match lost.why {
            Failure::NotConverged => {
                "the search came no closer (there may be no solution, or one far from here)"
            }
            Failure::Singular => {
                "the equations do not determine it there (singular: their derivatives are 0, or \
                 repeat each other)"
            }
            Failure::NotANumber => "the equations give values that are not numbers there",
        };
        let line = self.lines[worst];
        let left = if lost.f[worst].is_finite() {
            format!(
                "the sides of line {line} are {:.3e} apart, {:.3e} of their size",
                lost.f[worst].abs(),
                off(worst)
            )
        } else {
            format!("line {line} has no value")
        };
        format!(
            "{block}: no solution for {name} at t = {t}: {why}; at {name} = {}, {left}",
            x[j]
        )
    }

    /// How the unknowns change, to first order, with the changes `by` of
    /// what is given, after [`Unknowns::find`] for it: by the derivatives
    /// of the equations, which go on holding. Not numbers where they have
    /// none.
    pub(super) fn along(&self, by: &[Lanes], out: &mut [Lanes]) {
        let work = &mut *self.work.borrow_mut();
        let Some(Found {
            given,
            values,
            result: Ok(m),
        }) = &work.found
        else {
            return out.fill([f64::NAN; LANES]);
        };
        if by.iter().all(|b| b.iter().all(|v| *v == 0.0)) {
            return out.fill([0.0; LANES]);
        }
        let (at, n) = (self.at, self.len);
        let (tangents, d) = work
            .by_given
            .get_or_insert_with(|| (self.sides.along(0..at), self.sides.changes()));
        d[..at].copy_from_slice(by);
        work.sides[..at].copy_from_slice(given);
        work.sides[at..at + n].copy_from_slice(values);
        self.sides.run_along(tangents, &mut work.sides, d);
        let mut b = vec![0.0; n];
        for l in 0..LANES {
            for (i, b) in b.iter_mut().enumerate() {
                *b = d[self.sides_at + n + i][l] - d[self.sides_at + i][l];
            }
            if !(b.iter().all(|v| v.is_finite()) && self.pattern.solve(m, &mut b)) {
                b.fill(f64::NAN);
            }
            out.iter_mut().zip(&b).for_each(|(o, b)| o[l] = *b);
        }
    }

    /// For each unknown's value, the registers it depends on.
    pub(super) fn reach(&self) -> &[Vec<usize>] {
        &self.reach
    }
}

/// What each unknown depends on, of what each equation `reads` beside the
/// unknowns it `holds`: unknowns that share an equation, or are linked by
/// several, depend on all that those read.
fn reached(holds: &[Vec<usize>], reads: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let n = holds.len();
    let mut up: Vec<usize> = (0..n).collect();
    fn root(up: &mut [usize], mut j: usize) -> usize {
        while up[j] != j {
            up[j] = up[up[j]];
            j = up[j];
        }
        j
    }
    for h in holds {
        for w in h.windows(2) {
            let (a, b) = (root(&mut up, w[0]), root(&mut up, w[1]));
            up[a] = b;
        }
    }
    let mut all: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (h, r) in holds.iter().zip(reads) {
        let to = root(&mut up, h[0]);
        all[to].extend(r);
    }
    for a in &mut all {
        a.sort_unstable();
        a.dedup();
    }
    (0..n).map(|j| all[root(&mut up, j)].clone()).collect()
}

impl EquationSet {
    /// Take the solver's options off `method` for a block with unknowns,
    /// and give the rest (ADR 0127 point 3). `dopri5`'s `rtol` is the
    /// tolerance of its steps; the unknowns are then found at least as
    /// closely. An implicit method's `jacobian` is for both.
    pub fn take_solver_options(&mut self, method: &MethodSettings) -> Result<MethodSettings> {
        let mut rest = method.clone();
        let Some(u) = &mut self.unknowns else {
            return Ok(rest);
        };
        let steps = method.name == "dopri5";
        match method.options.get("rtol") {
            None => {}
            Some(MethodOption::Number(v)) if *v > 0.0 && *v < 1.0 => {
                u.rtol = if steps { v.min(TOLERANCE) } else { *v };
            }
            Some(v) => {
                return Err(SimError::InvalidMethod(format!(
                    "rtol must be a number between 0 and 1, got {v}"
                )))
            }
        }
        u.jacobian = Jacobian::of(method)?;
        if !steps {
            rest.options.remove("rtol");
        }
        if !matches!(method.name.as_str(), "backward_euler" | "trbdf2") {
            rest.options.remove("jacobian");
        }
        Ok(rest)
    }
}

/// The last solution is that of the block's outputs (ADR 0127 point 2).
impl simsandbox_core::block::Unknowns for EquationSet {
    fn ports(&self) -> Vec<String> {
        let starts = self.unknowns.iter().flat_map(|u| &u.starts);
        starts.map(|s| s.name.clone()).collect()
    }

    fn start_from(&self, outputs: &[f64]) {
        if let Some(u) = &self.unknowns {
            // Its outputs are the states, then the unknowns.
            let at = self.layout.fixed;
            u.start_from(&outputs[at..at + u.len]);
        }
    }

    fn start_params(&self, outputs: &[f64]) -> Vec<(usize, f64)> {
        let Some(u) = &self.unknowns else {
            return Vec::new();
        };
        let params_at = 1 + self.layout.states + self.layout.inputs;
        u.starts
            .iter()
            .filter_map(|s| {
                let (p, f) = s.param?;
                let at = self.layout.fixed + s.at;
                let v = &outputs[at..at + s.len];
                let one = v.iter().all(|x| x.to_bits() == v[0].to_bits());
                (one && v[0].is_finite()).then(|| (p - params_at, v[0] / f))
            })
            .collect()
    }
}

impl EquationSet {
    /// Why an evaluation found no solution since this was last asked.
    pub(super) fn unsolved(&self) -> Option<String> {
        self.unknowns.as_ref()?.failure.borrow_mut().take()
    }
}

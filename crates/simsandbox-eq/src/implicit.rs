//! Implicit one-step methods for stiff systems (ADR 0060, Q17): backward
//! Euler and TR-BDF2. Both are L-stable and keep no history between
//! steps, so snapshots, rewind and restarts work as for explicit methods.
//!
//! Each step solves its equations by Newton's method with a matrix
//! `I − c·h·J`. The Jacobian `J` is taken at the start of every
//! communication step: columns that share no row together (a colouring of
//! the Jacobian's structure), so a grid needs a handful of evaluations,
//! not one per cell. It is exact where the system gives its derivatives
//! ([`System::along`]: typed equations do, ADR 0127 point 5), and by
//! differences otherwise, with the option `"jacobian": "differences"`, and
//! in a column where there is no finite derivative. The matrix is
//! factorised by a sparse LU on its own symmetric pattern without row
//! interchanges ([`crate::sparse_lu`], ADR 0087), or, when a pivot is too
//! small for that, by `faer`'s LU with partial pivoting.
//!
//! **Each state has its own tolerance** (ADR 0127 point 5): a stage has
//! converged when the last correction of every state is small beside that
//! state, by the largest value it had in the stage, or under the option
//! `atol`. So a trace of 1e-12 beside a temperature of 300 is solved as
//! well as the temperature is, in any units. What the arithmetic cannot
//! give is not asked for: a speed that should be 0, left by forces that
//! cancel, is right once its correction is within the rounding of those
//! (`noise`), or once corrections with the Jacobian taken afresh stop
//! shrinking and the rates are seen to change in the steps of their
//! rounding (`rounded`). An iteration that stops shrinking while the rates
//! are smooth has not converged, and is an error.
//!
//! A stage that fails with the step's Jacobian (the iteration creeps,
//! stops shrinking short of some state's tolerance, or runs off to values
//! that are not numbers) goes on with the Jacobian taken afresh at every
//! iteration: from where it got to, or from its start. If that fails too,
//! the step is an error and the state is left as it was before the step.
//!
//! Differences perturb each state by a part of its own size, also so that
//! a trace is seen as it is. Where that is lost in the rates' rounding (a
//! position of 1e-17 in a force of 1), the fresh Jacobians do not
//! converge either, and are then taken with every state perturbed beside
//! the largest.
//!
//! Nothing numeric is carried from one step to the next: a step's result
//! depends only on its start, so a run replays bit for bit. Only the
//! structure is kept ([`Workspace`]), and it decides which entries of the
//! Jacobian are kept, so it must not depend on where it was first found
//! (ADR 0104): a run restored into a fresh workspace finds it again at
//! another state. It is
//! - given by the system (typed equations know it exactly), or else
//! - dense, up to [`DENSE_UP_TO`] states: exact whatever the state;
//! - beyond that, found once by perturbing each state alone just beside
//!   the state and at two states offset from it, and taking the union.
//!   An entry that is zero at all three (a dependence on a velocity that
//!   starts at 0 is not: the offsets move it) is missed, and the Jacobian
//!   is then wrong in it, which changes the bits Newton's method
//!   converges to. Large systems should give their structure.

use crate::integrators::Rhs;
use faer::linalg::solvers::Solve;
use faer::sparse::linalg::solvers::{Lu, SymbolicLu};
use faer::sparse::{SparseColMat, SymbolicSparseColMat, Triplet};
use simsandbox_core::block::{Lanes, LANES};
use simsandbox_core::fusion::GroupAlong;
use simsandbox_core::{Result, SimError};

/// Which implicit method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// First order: `x₁ = x₀ + h·f(x₁)`.
    BackwardEuler,
    /// Second order: a trapezoidal stage to `t + γh`, then BDF2 to
    /// `t + h`, with γ = 2 − √2 so both stages share one matrix.
    TrBdf2,
}

/// Newton's iterations per stage with one Jacobian.
const MAX_ITERATIONS: usize = 50;
/// Newton's iterations of a stage that failed with the step's Jacobian,
/// each with the Jacobian taken afresh.
/// Far from the solution of a quadratic each only halves the distance, so
/// this allows for a state falling by many orders of magnitude.
const MAX_FRESH: usize = 50;
/// A state has converged when its last correction is this small beside
/// the largest value it had in the stage.
const TOLERANCE: f64 = 1e-10;
/// Corrections within this many times the rounding of what a stage's
/// equations add up are as good as 0 ([`Arrays::noise`]).
const NOISE: f64 = 16.0;
/// A state is perturbed by about this much of its size for a Jacobian by
/// differences (about the square root of the rounding error).
const PERTURBATION: f64 = 1.5e-8;

/// How the Jacobian is found (the option `jacobian`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Jacobian {
    /// Exactly where the system gives its derivatives, else by
    /// differences.
    #[default]
    Exact,
    /// By differences.
    Differences,
}

/// The implicit methods' options besides `substeps`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Newton {
    pub jacobian: Jacobian,
    /// A correction this small is as good as 0, whatever the state's size
    /// (the option `atol`); 0 if not given.
    pub atol: f64,
}

/// A system of equations as a method sees it: its rates, and what else it
/// can say of itself to an implicit one.
#[derive(Clone, Copy)]
pub struct System<'a> {
    pub rates: &'a Rhs<'a>,
    /// For each rate, the states it reads.
    pub structure: Option<&'a dyn Fn() -> Option<Vec<Vec<usize>>>>,
    /// The changes of the rates with small changes of the states.
    pub along: Option<&'a GroupAlong<'a>>,
}

impl<'a> System<'a> {
    /// Known by its rates only.
    pub fn new(rates: &'a Rhs<'a>) -> Self {
        Self {
            rates,
            structure: None,
            along: None,
        }
    }
}

/// A size to perturb a state relative to when it has none of its own: 1,
/// or the largest state when all are smaller (a system in small units).
fn perturbation_floor(x: &[f64]) -> f64 {
    let largest = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if largest > 0.0 && largest < 1.0 {
        largest
    } else {
        1.0
    }
}

/// The power of two at or just below `v`, so that a change of it is made
/// and divided by exactly; `v` is positive.
pub(crate) fn power_of_two(v: f64) -> f64 {
    let p = f64::from_bits(v.to_bits() & 0x7ff0_0000_0000_0000);
    if p > 0.0 && p.is_finite() {
        p
    } else {
        f64::MIN_POSITIVE
    }
}

/// Why a stage gave no solution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Failure {
    /// Newton's corrections did not shrink to the tolerance.
    NotConverged,
    /// A correction was NaN or infinite.
    NotANumber,
}

impl Failure {
    fn error(self, scheme: Scheme) -> SimError {
        SimError::Block(
            match self {
                // TR-BDF2's first stage is half explicit: where a state
                // falls much faster than the step it may have no solution,
                // which backward Euler's has.
                Failure::NotConverged if scheme == Scheme::TrBdf2 => {
                    "an implicit step did not converge (Newton's method, also with the Jacobian \
                     taken afresh at every iteration): take a shorter step or more substeps, or \
                     the method backward_euler, which stands a state falling much faster than \
                     the step; where all is nearly at rest at 0, give the method an atol"
                }
                Failure::NotConverged => {
                    "an implicit step did not converge (Newton's method, also with the Jacobian \
                     taken afresh at every iteration): take a shorter step or more substeps; \
                     where all is nearly at rest at 0, give the method an atol"
                }
                Failure::NotANumber => {
                    "an implicit step gave values that are not numbers (NaN or infinite): the \
                     equations cannot be evaluated near this state, or the step is too long"
                }
            }
            .into(),
        )
    }
}

/// Systems up to this many states that do not give their structure are
/// taken as dense: `n` evaluations per Jacobian instead of a handful,
/// but no entry can be missed.
pub const DENSE_UP_TO: usize = 128;

/// The Jacobian's structure and how it is coloured and ordered; kept
/// between steps. It is the same wherever it is found (see the module's
/// notes), so keeping it never changes the numbers a step gives.
#[derive(Default)]
pub struct Workspace {
    structure: Option<Structure>,
    /// Explicit methods' working arrays, kept between steps instead of
    /// allocated at each.
    buffers: Vec<Vec<f64>>,
    /// The implicit methods' working arrays, likewise.
    arrays: Arrays,
}

/// The implicit methods' working arrays, kept between steps. Each is set
/// (filled, or zeroed where a fresh one was) where one was allocated
/// before, so a step computes the same numbers.
#[derive(Default)]
struct Arrays {
    /// [`factorise`]'s perturbed state and rates, the matrix's values and
    /// a colour's perturbations.
    xp: Vec<f64>,
    f1: Vec<f64>,
    values: Vec<f64>,
    deltas: Vec<f64>,
    /// The changes of the states, a few colours at once, and of the rates.
    by: Vec<Lanes>,
    change: Vec<Lanes>,
    /// Each state's largest value in the stage, and the rounding in its
    /// correction, once worked out.
    scale: Vec<f64>,
    noise: Vec<f64>,
    /// Newton's rates and corrections, and the state a stage starts from.
    fy: Vec<f64>,
    g: Vec<f64>,
    from: Vec<f64>,
    /// A substep's right side and stage.
    r: Vec<f64>,
    y: Vec<f64>,
    /// A step's rates at its start, and its start.
    f0: Vec<f64>,
    start: Vec<f64>,
    /// The LU's working arrays, and a factor's storage given back.
    lu: crate::sparse_lu::Work,
    spare: Option<crate::sparse_lu::Numeric>,
}

/// `v` as `n` zeros, as a fresh `vec![0.0; n]`.
fn zeros(v: &mut Vec<f64>, n: usize) {
    v.clear();
    v.resize(n, 0.0);
}

/// `v` as a copy of `x`, as a fresh `x.to_vec()`.
fn copy(v: &mut Vec<f64>, x: &[f64]) {
    v.clear();
    v.extend_from_slice(x);
}

impl Workspace {
    /// `count` working arrays of `n` values each. They hold what the last
    /// step left: every value is written before it is read, since a
    /// right-hand side writes all of `dx` (`Equations::rhs`).
    pub(crate) fn buffers(&mut self, count: usize, n: usize) -> &mut [Vec<f64>] {
        if self.buffers.len() < count {
            self.buffers.resize_with(count, Vec::new);
        }
        for b in &mut self.buffers[..count] {
            if b.len() != n {
                b.clear();
                b.resize(n, 0.0);
            }
        }
        &mut self.buffers[..count]
    }
}

pub(crate) struct Structure {
    /// For each column, the rows it appears in (the diagonal included).
    pub(crate) rows_of: Vec<Vec<usize>>,
    /// Columns perturbed together.
    pub(crate) colours: Vec<Vec<usize>>,
    /// The matrix's rows, column after column, where each column starts
    /// among them, and its LU's structure.
    pub(crate) row_idx: Vec<usize>,
    pub(crate) col_ptr: Vec<usize>,
    lu: crate::sparse_lu::Symbolic,
    /// `faer`'s, made when a pivot first refuses the LU above.
    fallback: std::sync::OnceLock<std::result::Result<Pivoting, String>>,
}

/// `faer`'s pattern and structure for an LU with partial pivoting.
type Pivoting = (SymbolicSparseColMat<usize>, SymbolicLu<usize>);

/// A factorised matrix.
pub(crate) enum Factor {
    Own(crate::sparse_lu::Numeric),
    Pivoted(Box<Lu<usize, f64>>),
}

impl Factor {
    /// Solve in place.
    pub(crate) fn solve(&self, s: &Structure, x: &mut [f64], work: &mut crate::sparse_lu::Work) {
        match self {
            Factor::Own(f) => s.lu.solve_with(f, x, work),
            Factor::Pivoted(lu) => {
                let mut g = faer::Mat::<f64>::from_fn(x.len(), 1, |i, _| x[i]);
                lu.solve_in_place(g.as_mut());
                simsandbox_compiled::vector_state::clear_upper();
                for (i, v) in x.iter_mut().enumerate() {
                    *v = g[(i, 0)];
                }
            }
        }
    }
}

impl Workspace {
    /// Forget the structure (after the system changes).
    pub fn reset(&mut self) {
        self.structure = None;
    }
}

impl Structure {
    /// From each row's columns (`deps[i]`: the states rate `i` reads).
    pub(crate) fn new(n: usize, deps: &[Vec<usize>]) -> Result<Self> {
        let mut rows_of: Vec<Vec<usize>> = vec![Vec::new(); n];
        for (i, cols) in deps.iter().enumerate() {
            for &j in cols {
                rows_of[j].push(i);
            }
        }
        for (j, rows) in rows_of.iter_mut().enumerate() {
            rows.push(j);
            rows.sort_unstable();
            rows.dedup();
        }
        // Greedy colouring: a column takes the first colour none of whose
        // columns shares a row with it.
        let mut colours: Vec<Vec<usize>> = Vec::new();
        let mut used: Vec<Vec<bool>> = Vec::new();
        for (j, rows) in rows_of.iter().enumerate() {
            let c = (0..colours.len())
                .find(|&c| rows.iter().all(|&i| !used[c][i]))
                .unwrap_or_else(|| {
                    colours.push(Vec::new());
                    used.push(vec![false; n]);
                    colours.len() - 1
                });
            colours[c].push(j);
            for &i in rows {
                used[c][i] = true;
            }
        }
        let mut col_ptr = vec![0];
        let mut row_idx = Vec::new();
        for rows in &rows_of {
            row_idx.extend(rows);
            col_ptr.push(row_idx.len());
        }
        let lu = crate::sparse_lu::Symbolic::new(n, &col_ptr, &row_idx);
        Ok(Self {
            rows_of,
            colours,
            row_idx,
            col_ptr,
            lu,
            fallback: std::sync::OnceLock::new(),
        })
    }

    /// `faer`'s structure for the LU with partial pivoting.
    fn pivoted(&self) -> Result<&Pivoting> {
        let made = self.fallback.get_or_init(|| {
            let n = self.rows_of.len();
            let entries: Vec<Triplet<usize, usize, f64>> = self
                .rows_of
                .iter()
                .enumerate()
                .flat_map(|(j, rows)| rows.iter().map(move |&i| Triplet::new(i, j, 1.0)))
                .collect();
            let matrix = SparseColMat::<usize, f64>::try_new_from_triplets(n, n, &entries)
                .map_err(|e| format!("{e:?}"))?;
            let pattern = matrix.symbolic().to_owned().map_err(|e| format!("{e:?}"))?;
            let symbolic = SymbolicLu::try_new(pattern.as_ref()).map_err(|e| format!("{e:?}"))?;
            Ok((pattern, symbolic))
        });
        made.as_ref()
            .map_err(|e| SimError::Block(format!("implicit method: {e}")))
    }

    /// The matrix of `values`, in the pattern's order, factorised.
    pub(crate) fn factor(
        &self,
        values: &[f64],
        spare: Option<crate::sparse_lu::Numeric>,
        work: &mut crate::sparse_lu::Work,
    ) -> Result<Factor> {
        if let Some(f) = self.lu.factorise_with(values, spare, work) {
            return Ok(Factor::Own(f));
        }
        // A pivot too small without row interchanges: with them.
        let (pattern, symbolic) = self.pivoted()?;
        let matrix = SparseColMat::<usize, f64>::new(pattern.clone(), values.to_vec());
        Lu::try_new_with_symbolic(symbolic.clone(), matrix.as_ref())
            .map(|lu| Factor::Pivoted(Box::new(lu)))
            .map_err(|e| {
                SimError::Block(format!("implicit method: the matrix is singular ({e:?})"))
            })
    }

    /// The structure of `f` when the system does not give it: dense up
    /// to [`DENSE_UP_TO`] states, else probed around `x`.
    pub(crate) fn undeclared(f: &Rhs<'_>, t: f64, x: &[f64]) -> Vec<Vec<usize>> {
        let n = x.len();
        if n <= DENSE_UP_TO {
            return vec![(0..n).collect(); n];
        }
        Self::probe(f, t, x)
    }

    /// The structure of `f` found by perturbing each state alone, beside
    /// `x` and at two states offset from it, taking the union: a rate
    /// that changes at any of them depends on that state. At `x` itself a
    /// product hides what it depends on wherever its other factor is 0 (a
    /// velocity starting at rest, a reaction `k·a·b` with no `b`), and
    /// equal states hide what their difference multiplies; the offsets
    /// move every state by a quarter to three quarters of its size plus
    /// the state's scale, up at one and down at the other (alternating
    /// from state to state). Steps and offsets are relative to the
    /// state's scale (ADR 0097), so other units probe alike. A rate that
    /// is not a number counts as depending on the state moved, which is
    /// safe.
    fn probe(f: &Rhs<'_>, t: f64, x: &[f64]) -> Vec<Vec<usize>> {
        let n = x.len();
        let floor = perturbation_floor(x);
        // A fixed sequence, the same for every run: no two states alike.
        let golden = |j: usize| (j as f64 * 0.618_033_988_749_895).fract();
        let mut deps: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut f0 = vec![0.0; n];
        let mut f1 = vec![0.0; n];
        for k in 0..3usize {
            let mut xp: Vec<f64> = x
                .iter()
                .enumerate()
                .map(|(j, &v)| {
                    if k == 0 {
                        // Just beside `x`: between 1 and 2 thousandths.
                        return v + 1e-3 * v.abs().max(floor) * (1.0 + golden(j));
                    }
                    let r = 0.25 + 0.5 * golden(j + 1);
                    let sign = if (j + k) % 2 == 0 { 1.0 } else { -1.0 };
                    v + sign * r * (floor + v.abs())
                })
                .collect();
            f(t, &xp, &mut f0);
            for j in 0..n {
                let kept = xp[j];
                xp[j] = kept + 1e-3 * kept.abs().max(floor) * (1.0 + golden(j));
                f(t, &xp, &mut f1);
                xp[j] = kept;
                for i in 0..n {
                    let finite = f0[i].is_finite() && f1[i].is_finite();
                    if !finite || f1[i] != f0[i] {
                        deps[i].push(j);
                    }
                }
            }
        }
        for row in &mut deps {
            row.sort_unstable();
            row.dedup();
        }
        deps
    }
}

/// What a stage's equations come from: the method, the system and how its Jacobian is
/// taken, by differences with every state perturbed beside the largest if
/// `wide`.
#[derive(Clone, Copy)]
struct Equations<'a> {
    scheme: Scheme,
    system: System<'a>,
    newton: Newton,
    wide: bool,
}

/// The matrix `I − c·h·J` factorised, `J` at `(t, x)` where the rates are
/// `f0`, and whether any of it was by differences. faer's matrix products
/// leave the upper halves of the vector registers in use, which slows
/// every later SSE instruction on this thread on Intel processors: they
/// are cleared before returning (`simsandbox_compiled::vector_state`).
fn factorise(
    s: &Structure,
    eq: &Equations<'_>,
    point: (f64, &[f64], &[f64]),
    ch: f64,
    a: &mut Arrays,
) -> Result<(Factor, bool)> {
    let factor = factorise_with_faer(s, eq, point, ch, a);
    simsandbox_compiled::vector_state::clear_upper();
    factor
}

fn factorise_with_faer(
    s: &Structure,
    eq: &Equations<'_>,
    (t, x, f0): (f64, &[f64], &[f64]),
    ch: f64,
    a: &mut Arrays,
) -> Result<(Factor, bool)> {
    let n = x.len();
    let Arrays {
        xp,
        f1,
        values,
        deltas,
        by,
        change,
        scale,
        lu,
        spare,
        ..
    } = a;
    // Values in the pattern's order: column by column, rows ascending;
    // each column is in one colour, so every value is written.
    values.clear();
    values.resize(s.row_idx.len(), 0.0);
    // How far each state is moved: a part of its own size, by the largest
    // value it had and by how far the step takes it.
    let floor = perturbation_floor(x);
    deltas.clear();
    deltas.extend((0..n).map(|j| {
        let size = if eq.wide {
            x[j].abs().max(floor)
        } else {
            scale[j].max((ch * f0[j]).abs())
        };
        let d = (PERTURBATION * size).max(eq.newton.atol);
        // Nothing to go by (at 0 and staying there), or not a number.
        let d = if d > 0.0 { d } else { PERTURBATION * floor };
        power_of_two(d)
    }));
    // One column's entries from the changes of its rows' rates; false if
    // one is not finite.
    let write = |j: usize, values: &mut [f64], change: &dyn Fn(usize) -> f64| -> bool {
        let at = s.col_ptr[j];
        let mut finite = true;
        for (k, &i) in s.rows_of[j].iter().enumerate() {
            let identity = if i == j { 1.0 } else { 0.0 };
            let jac = change(i) / deltas[j];
            finite &= jac.is_finite();
            values[at + k] = identity - ch * jac;
        }
        finite
    };
    let mut differences = Vec::new();
    match eq.system.along {
        Some(along) if eq.newton.jacobian == Jacobian::Exact => {
            change.clear();
            change.resize(n, [0.0; LANES]);
            for (c, colours) in s.colours.chunks(LANES).enumerate() {
                by.clear();
                by.resize(n, [0.0; LANES]);
                for (l, colour) in colours.iter().enumerate() {
                    for &j in colour {
                        by[j][l] = deltas[j];
                    }
                }
                let given = along(t, x, by, change);
                for (l, colour) in colours.iter().enumerate() {
                    let mut finite = given;
                    for &j in colour {
                        finite &= write(j, values, &|i| change[i][l]);
                    }
                    if !finite {
                        differences.push(c * LANES + l);
                    }
                }
            }
        }
        _ => differences.extend(0..s.colours.len()),
    }
    if !differences.is_empty() {
        copy(xp, x);
        zeros(f1, n);
    }
    for &c in &differences {
        let colour = &s.colours[c];
        for &j in colour {
            xp[j] = x[j] + deltas[j];
        }
        (eq.system.rates)(t, xp, f1);
        for &j in colour {
            // The step actually taken, in floating point.
            let taken = xp[j] - x[j];
            xp[j] = x[j];
            let exact = deltas[j] / taken;
            write(j, values, &|i| (f1[i] - f0[i]) * exact);
        }
    }
    let differences = !differences.is_empty();
    let factor = s.factor(values, spare.take(), lu)?;
    Ok((factor, differences))
}

/// How a stage's corrections stand.
enum Standing {
    Converged,
    Going,
    /// Small beside the largest state, but some state's is not beside its
    /// own size and has stopped shrinking.
    Stalled,
}

/// Take the corrections `g` from `y`, and see whether each state's is
/// small enough. `worst` is how far the worst was from it, updated.
fn correct(
    (s, lu): (&Structure, &Factor),
    newton: Newton,
    (y, r): (&mut [f64], &[f64]),
    worst: &mut f64,
    a: &mut Arrays,
) -> std::result::Result<Standing, Failure> {
    let Arrays {
        g,
        scale,
        noise,
        values,
        lu: work,
        ..
    } = a;
    let (mut size, mut largest, mut sum) = (0.0f64, 0.0f64, 0.0f64);
    for ((y, g), scale) in y.iter_mut().zip(g.iter()).zip(scale.iter_mut()) {
        *y -= g;
        *scale = scale.max(y.abs());
        size = size.max(g.abs());
        largest = largest.max(*scale);
        sum += g.abs();
    }
    // `max` passes over NaN; a sum does not.
    if !sum.is_finite() && (size.is_infinite() || g.iter().any(|v| v.is_nan())) {
        return Err(Failure::NotANumber);
    }
    let least = |i: usize| (TOLERANCE * scale[i]).max(newton.atol);
    if (0..g.len()).all(|i| g[i].abs() <= least(i)) {
        return Ok(Standing::Converged);
    }
    if size > TOLERANCE * largest {
        return Ok(Standing::Going);
    }
    if noise.is_empty() {
        // The rounding of each equation: of its right side and of what
        // its matrix's row adds up, as the solve passes it on.
        noise.extend(r.iter().map(|v| v.abs()));
        for (j, y) in y.iter().enumerate() {
            for k in s.col_ptr[j]..s.col_ptr[j + 1] {
                noise[s.row_idx[k]] += values[k].abs() * y.abs();
            }
        }
        lu.solve(s, noise, work);
        noise
            .iter_mut()
            .for_each(|v| *v = NOISE * f64::EPSILON * v.abs());
    }
    let now = (0..g.len())
        .filter(|&i| g[i] != 0.0)
        .map(|i| g[i].abs() / least(i).max(noise[i]))
        .fold(0.0f64, f64::max);
    if now <= 1.0 {
        return Ok(Standing::Converged);
    }
    let stalled = now > 0.5 * *worst;
    *worst = now;
    Ok(if stalled {
        Standing::Stalled
    } else {
        Standing::Going
    })
}

/// Newton's iterations for `y − c·h·f(t, y) = r` from `y` with one
/// factorised matrix.
fn iterate(
    eq: &Equations<'_>,
    (s, lu): (&Structure, &Factor),
    t: f64,
    ch: f64,
    r: &[f64],
    y: &mut [f64],
    a: &mut Arrays,
) -> std::result::Result<(), Failure> {
    let n = y.len();
    zeros(&mut a.fy, n);
    zeros(&mut a.g, n);
    a.noise.clear();
    let mut worst = f64::INFINITY;
    for _ in 0..MAX_ITERATIONS {
        (eq.system.rates)(t, y, &mut a.fy);
        for i in 0..n {
            a.g[i] = y[i] - ch * a.fy[i] - r[i];
        }
        lu.solve(s, &mut a.g, &mut a.lu);
        match correct((s, lu), eq.newton, (y, r), &mut worst, a)? {
            Standing::Converged => return Ok(()),
            Standing::Going => {}
            Standing::Stalled => break,
        }
    }
    Err(Failure::NotConverged)
}

/// What solves a stage: the structure, the factorised matrix `I − c·h·J`
/// (replaced when a stage takes the Jacobian afresh, and then used for
/// the rest of the step) and `c·h`.
struct Solver<'a> {
    s: &'a Structure,
    lu: Factor,
    ch: f64,
}

/// Solve `y − c·h·f(t, y) = r` for `y` by Newton's method from `y`:
/// with the step's matrix, and if that fails with the Jacobian taken
/// afresh at every iteration, from where the first got to, or from the
/// start again if it ran off to values that are not numbers.
fn stage(
    eq: &Equations<'_>,
    solver: &mut Solver<'_>,
    t: f64,
    r: &[f64],
    y: &mut [f64],
    a: &mut Arrays,
) -> Result<()> {
    copy(&mut a.from, y);
    a.scale.clear();
    a.scale
        .extend(r.iter().zip(y.iter()).map(|(r, y)| r.abs().max(y.abs())));
    let first = match iterate(eq, (solver.s, &solver.lu), t, solver.ch, r, y, a) {
        Ok(()) => return Ok(()),
        Err(failure) => failure,
    };
    let mut failure = first;
    for wide in [false, true] {
        if failure == Failure::NotANumber {
            y.copy_from_slice(&a.from);
        }
        let eq = Equations { wide, ..*eq };
        match afresh(&eq, solver, t, r, y, a)? {
            Afresh::Converged => return Ok(()),
            // Another way to perturb changes nothing.
            Afresh::Failed { exact: true, .. } => break,
            Afresh::Failed { why, .. } => failure = why,
        }
    }
    Err(first.error(eq.scheme))
}

/// What came of iterating with the Jacobian taken afresh, and whether
/// none of the last one was by differences.
enum Afresh {
    Converged,
    Failed { why: Failure, exact: bool },
}

/// Newton's iterations from `y`, the Jacobian taken afresh at each.
fn afresh(
    eq: &Equations<'_>,
    solver: &mut Solver<'_>,
    t: f64,
    r: &[f64],
    y: &mut [f64],
    a: &mut Arrays,
) -> Result<Afresh> {
    let n = y.len();
    let mut worst = f64::INFINITY;
    let mut exact = true;
    for _ in 0..MAX_FRESH {
        // Taken out while `factorise` uses the rest.
        let mut fy = std::mem::take(&mut a.fy);
        zeros(&mut fy, n);
        (eq.system.rates)(t, y, &mut fy);
        let fresh = if fy.iter().all(|v| v.is_finite()) {
            Some(factorise(solver.s, eq, (t, y, &fy), solver.ch, a))
        } else {
            None
        };
        a.fy = fy;
        let Some(fresh) = fresh else {
            let why = Failure::NotANumber;
            return Ok(Afresh::Failed { why, exact });
        };
        let (fresh, differences) = fresh?;
        exact = !differences;
        if let Factor::Own(old) = std::mem::replace(&mut solver.lu, fresh) {
            a.spare = Some(old);
        }
        zeros(&mut a.g, n);
        for i in 0..n {
            a.g[i] = y[i] - solver.ch * a.fy[i] - r[i];
        }
        solver.lu.solve(solver.s, &mut a.g, &mut a.lu);
        // Of this matrix.
        a.noise.clear();
        match correct((solver.s, &solver.lu), eq.newton, (y, r), &mut worst, a) {
            Ok(Standing::Converged) => return Ok(Afresh::Converged),
            Ok(Standing::Going) => {}
            Ok(Standing::Stalled) => {
                if rounded(eq, solver, t, y, a) {
                    // As near as the arithmetic gets, unless it is the
                    // differences that are lost in it.
                    if exact || eq.wide {
                        return Ok(Afresh::Converged);
                    }
                    let why = Failure::NotConverged;
                    return Ok(Afresh::Failed { why, exact });
                }
            }
            Err(why) => return Ok(Afresh::Failed { why, exact }),
        }
    }
    let why = Failure::NotConverged;
    Ok(Afresh::Failed { why, exact })
}

/// Whether the corrections `a.g`, which stopped shrinking, are within what
/// the rates' rounding makes of them: a force `k·((x + L) − L)` changes in
/// steps of `L`'s rounding however small `x` is, so no `x` may solve the
/// stage better. The last correction is halved again and again, each time
/// keeping the half in which the rates depart further from what their
/// derivatives say. Where they are smooth that departure shrinks with the
/// piece; a step of their rounding stays as it is, and how far it puts
/// the stage's equations off is then how far the states may be. So may
/// what a rate should have changed by, if it did not at all. An iteration
/// that goes round without a solution, its rates smooth, is no rounding.
///
/// A rate that jumps (a comparison) looks the same. Asked only of
/// corrections that are small beside the largest state ([`correct`]), so
/// nothing larger is ever let pass.
fn rounded(eq: &Equations<'_>, solver: &Solver<'_>, t: f64, y: &[f64], a: &mut Arrays) -> bool {
    // To neighbouring numbers.
    const HALVINGS: usize = 60;
    let n = y.len();
    let rates = |part: f64| -> Vec<f64> {
        let at: Vec<f64> = y.iter().zip(&a.g).map(|(y, g)| y + part * g).collect();
        let mut f = vec![0.0; n];
        (eq.system.rates)(t, &at, &mut f);
        f
    };
    // c·h times the changes the derivatives say: g − (I − c·h·J)·g.
    let mut said = a.g.clone();
    let s = solver.s;
    for (j, g) in a.g.iter().enumerate() {
        for k in s.col_ptr[j]..s.col_ptr[j + 1] {
            said[s.row_idx[k]] -= a.values[k] * g;
        }
    }
    // How far the rates depart from those over a piece of it, as a part
    // of each state's size.
    let departs = |(from, to): (f64, f64), f0: &[f64], f1: &[f64]| -> f64 {
        (0..n)
            .filter(|&i| a.scale[i] > 0.0)
            .map(|i| (solver.ch * (f1[i] - f0[i]) - (to - from) * said[i]).abs() / a.scale[i])
            .fold(0.0, f64::max)
    };
    let mut piece = (0.0, 1.0);
    let (mut f0, mut f1) = (rates(0.0), rates(1.0));
    let still: Vec<f64> = (0..n)
        .map(|i| if f0[i] == f1[i] { said[i].abs() } else { 0.0 })
        .collect();
    let whole = departs(piece, &f0, &f1);
    for _ in 0..HALVINGS {
        let middle = 0.5 * (piece.0 + piece.1);
        if middle <= piece.0 || middle >= piece.1 {
            break;
        }
        let f = rates(middle);
        let (low, high) = ((piece.0, middle), (middle, piece.1));
        if departs(low, &f0, &f) >= departs(high, &f, &f1) {
            (piece, f1) = (low, f);
        } else {
            (piece, f0) = (high, f);
        }
    }
    let steps = departs(piece, &f0, &f1) > 0.1 * whole;
    let mut off = still;
    if steps {
        for (i, off) in off.iter_mut().enumerate() {
            *off = off.max((solver.ch * (f1[i] - f0[i])).abs());
        }
    }
    solver.lu.solve(s, &mut off, &mut a.lu);
    (0..n).all(|i| {
        let least = (TOLERANCE * a.scale[i]).max(eq.newton.atol).max(a.noise[i]);
        a.g[i].abs() <= least.max(NOISE * off[i].abs())
    })
}

/// One step of the method from `t0` to `t0 + h`, replacing `x` by the
/// result. `f0` is `f(t0, x)` (TR-BDF2 reads it).
fn substep(
    eq: &Equations<'_>,
    solver: &mut Solver<'_>,
    (t0, h): (f64, f64),
    f0: &[f64],
    x: &mut [f64],
    a: &mut Arrays,
) -> Result<()> {
    let n = x.len();
    let gamma = 2.0 - std::f64::consts::SQRT_2;
    // Taken out while the stages use the rest.
    let mut r = std::mem::take(&mut a.r);
    let mut y = std::mem::take(&mut a.y);
    zeros(&mut r, n);
    let done = (|| {
        match eq.scheme {
            Scheme::BackwardEuler => {
                r.copy_from_slice(x);
                stage(eq, solver, t0 + h, &r, x, a)?;
            }
            Scheme::TrBdf2 => {
                let ch = solver.ch;
                // Trapezoid to t + γh: y − (γh/2)f(y) = x + (γh/2)f(x).
                for i in 0..n {
                    r[i] = x[i] + ch * f0[i];
                }
                copy(&mut y, x);
                stage(eq, solver, t0 + gamma * h, &r, &mut y, a)?;
                // BDF2 to t + h: z − c·h·f(z) = (y − (1−γ)²·x) / (γ(2−γ)),
                // from z = y.
                let w = gamma * (2.0 - gamma);
                for i in 0..n {
                    r[i] = (y[i] - (1.0 - gamma).powi(2) * x[i]) / w;
                }
                stage(eq, solver, t0 + h, &r, &mut y, a)?;
                x.copy_from_slice(&y);
            }
        }
        Ok(())
    })();
    a.r = r;
    a.y = y;
    done
}

/// Advance `x` from `t` to `t + dt` in `substeps` steps of `scheme`. On an
/// error `x` is as it was given.
pub fn advance(
    (scheme, substeps, newton): (Scheme, usize, Newton),
    system: &System<'_>,
    t: f64,
    dt: f64,
    x: &mut [f64],
    ws: &mut Workspace,
) -> Result<()> {
    let n = x.len();
    if n == 0 {
        return Ok(());
    }
    if ws.structure.as_ref().is_none_or(|s| s.rows_of.len() != n) {
        let deps = system
            .structure
            .and_then(|s| s())
            .unwrap_or_else(|| Structure::undeclared(system.rates, t, x));
        ws.structure = Some(Structure::new(n, &deps)?);
    }
    let Workspace {
        structure, arrays, ..
    } = ws;
    let s = structure.as_ref().expect("set above");
    let steps = substeps.max(1);
    let h = dt / steps as f64;
    let c = match scheme {
        Scheme::BackwardEuler => 1.0,
        Scheme::TrBdf2 => (2.0 - std::f64::consts::SQRT_2) / 2.0,
    };
    // One Jacobian and factorisation per communication step, unless a
    // stage needs another.
    let mut f0 = std::mem::take(&mut arrays.f0);
    let mut start = std::mem::take(&mut arrays.start);
    zeros(&mut f0, n);
    copy(&mut start, x);
    let eq = Equations {
        scheme,
        system: *system,
        newton,
        wide: false,
    };
    let done = run(&eq, (s, c * h), (t, h, steps), (&mut f0, &start), x, arrays);
    arrays.f0 = f0;
    arrays.start = start;
    done
}

/// [`advance`]'s steps, with its rates at the start `f0` and the state it
/// was given `start`.
fn run(
    eq: &Equations<'_>,
    (s, ch): (&Structure, f64),
    (t, h, steps): (f64, f64, usize),
    (f0, start): (&mut [f64], &[f64]),
    x: &mut [f64],
    arrays: &mut Arrays,
) -> Result<()> {
    (eq.system.rates)(t, x, f0);
    arrays.scale.clear();
    arrays.scale.extend(x.iter().map(|v| v.abs()));
    let (lu, _) = factorise(s, eq, (t, x, f0), ch, arrays)?;
    let mut solver = Solver { s, lu, ch };
    for k in 0..steps {
        let t0 = t + k as f64 * h;
        if k > 0 && eq.scheme == Scheme::TrBdf2 {
            (eq.system.rates)(t0, x, f0);
        }
        if let Err(e) = substep(eq, &mut solver, (t0, h), f0, x, arrays) {
            x.copy_from_slice(start);
            return Err(e);
        }
    }
    // The factor's storage, for the next step's.
    if let Factor::Own(f) = solver.lu {
        arrays.spare = Some(f);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One step of a system known by its rates only.
    fn go(
        scheme: Scheme,
        substeps: usize,
        f: &Rhs<'_>,
        (t, dt): (f64, f64),
        x: &mut [f64],
        ws: &mut Workspace,
    ) {
        let method = (scheme, substeps, Newton::default());
        advance(method, &System::new(f), t, dt, x, ws).unwrap();
    }

    #[test]
    fn a_matrix_needing_row_interchanges_falls_back_and_stays_exact() {
        // x' = w·y, y' = −w·x with w·h = 1000: I − h·J = [[1, −1000],
        // [1000, 1]], whose first pivot is far too small without row
        // interchanges. Backward Euler solves that linear system exactly.
        let w = 1000.0;
        let f = move |_: f64, x: &[f64], dx: &mut [f64]| {
            dx[0] = w * x[1];
            dx[1] = -w * x[0];
        };
        let mut x = [1.0, 0.0];
        let mut ws = Workspace::default();
        go(Scheme::BackwardEuler, 1, &f, (0.0, 1.0), &mut x, &mut ws);
        let s = ws.structure.as_ref().unwrap();
        assert!(s.fallback.get().is_some(), "faer's LU was used");
        // (1 + w²)·x₁ = x₀, y₁ = −w·x₁.
        let x1 = 1.0 / (1.0 + w * w);
        assert!(
            (x[0] - x1).abs() < 1e-15 && (x[1] + w * x1).abs() < 1e-12,
            "{x:?}"
        );
        // A diagonally dominant system never needs it.
        let g = |_: f64, x: &[f64], dx: &mut [f64]| {
            dx[0] = -2.0 * x[0] + x[1];
            dx[1] = x[0] - 2.0 * x[1];
        };
        let mut y = [1.0, 0.0];
        let mut ws = Workspace::default();
        go(Scheme::TrBdf2, 2, &g, (0.0, 0.1), &mut y, &mut ws);
        assert!(ws.structure.as_ref().unwrap().fallback.get().is_none());
    }

    /// Two oscillators coupled through their velocities, `x₁' = v₁,
    /// v₁' = −x₁ + v₁v₂, x₂' = v₂, v₂' = −x₂ − v₁v₂` (as a Coriolis term),
    /// in `groups` copies: at rest, perturbing one velocity alone leaves
    /// the product 0, so its entries vanish there.
    fn coupled(groups: usize) -> impl Fn(f64, &[f64], &mut [f64]) {
        move |_: f64, x: &[f64], dx: &mut [f64]| {
            for k in 0..groups {
                let s = &x[4 * k..4 * k + 4];
                let d = &mut dx[4 * k..4 * k + 4];
                let q = s[1] * s[3];
                d[0] = s[1];
                d[1] = -s[0] + q;
                d[2] = s[3];
                d[3] = -s[2] - q;
            }
        }
    }

    /// At rest, `groups` copies.
    fn at_rest(groups: usize) -> Vec<f64> {
        (0..groups)
            .flat_map(|k| [0.5 + 0.001 * k as f64, 0.0, 0.3, 0.0])
            .collect()
    }

    /// Run `steps` steps of TR-BDF2 from `x` in `ws`.
    fn run(f: &Rhs<'_>, x: &mut [f64], from: usize, steps: usize, ws: &mut Workspace) {
        let dt = 0.05;
        for k in from..from + steps {
            go(Scheme::TrBdf2, 1, f, (k as f64 * dt, dt), x, ws);
        }
    }

    /// Started at rest, snapshot, run on; the snapshot restored into a
    /// fresh workspace (which finds the structure again, away from rest)
    /// runs on to the same bits: dense (small) and probed (large).
    #[test]
    fn a_run_restored_into_a_fresh_workspace_gives_the_same_bits() {
        for groups in [1, DENSE_UP_TO / 2] {
            let f = coupled(groups);
            let mut x = at_rest(groups);
            let mut ws = Workspace::default();
            run(&f, &mut x, 0, 100, &mut ws);
            let snapshot = x.clone();
            run(&f, &mut x, 100, 100, &mut ws);
            let mut y = snapshot;
            run(&f, &mut y, 100, 100, &mut Workspace::default());
            let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&x), bits(&y), "{groups} groups");
            assert!(x.iter().all(|v| v.is_finite() && v.abs() < 1.0), "{x:?}");
        }
    }

    /// The probe finds entries that are 0 at the state it starts from;
    /// a small system that does not give its structure is dense.
    #[test]
    fn the_probe_finds_entries_that_vanish_at_the_state() {
        let f = coupled(1);
        let x = at_rest(1);
        let deps = Structure::probe(&f, 0.0, &x);
        assert_eq!(deps, vec![vec![1], vec![0, 1, 3], vec![3], vec![1, 2, 3]]);
        assert_eq!(
            Structure::undeclared(&f, 0.0, &x),
            vec![(0..4).collect::<Vec<_>>(); 4]
        );
    }

    /// A dense system, factorised with faer's matrix products: the upper
    /// halves of the vector registers are left unused (performance notes,
    /// 2026-11-19). Without clearing them, a 200-link chain stepped
    /// afterwards on this thread ran 17 times slower.
    #[test]
    fn factorising_leaves_the_upper_vector_registers_unused() {
        use simsandbox_compiled::vector_state::{clear_upper, upper_in_use};
        // faer's product of two 64 × 64 matrices, as the LU's dense
        // blocks: whether it leaves them in use here (it does on x86-64
        // with AVX, faer 0.24).
        clear_upper();
        let a = faer::Mat::<f64>::from_fn(64, 64, |i, j| (i + 2 * j) as f64);
        let mut c = faer::Mat::<f64>::zeros(64, 64);
        faer::linalg::matmul::matmul(
            c.as_mut(),
            faer::Accum::Add,
            a.as_ref(),
            a.as_ref(),
            1.0,
            faer::Par::Seq,
        );
        let dirtied = upper_in_use();
        let n = 64;
        let f = move |_: f64, x: &[f64], dx: &mut [f64]| {
            let total: f64 = x.iter().sum();
            for i in 0..n {
                dx[i] = -3.0 * x[i] + 0.01 * total;
            }
        };
        let mut x = vec![1.0; n];
        let mut ws = Workspace::default();
        go(Scheme::TrBdf2, 2, &f, (0.0, 0.1), &mut x, &mut ws);
        if dirtied == Some(true) {
            assert_eq!(upper_in_use(), Some(false));
        }
    }
}

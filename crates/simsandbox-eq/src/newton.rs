//! Newton's method, damped, for equations `f(x) = 0` with as many
//! unknowns as equations (ADR 0127 point 3).
//!
//! Each iteration solves `J·Δ = −f` and takes `x + λ·Δ`, with `λ` halved
//! from 1 until the step brings the equations closer: until the
//! correction the *same* matrix gives at the new point is smaller than
//! the one it gave here ("natural" monotonicity: it does not depend on
//! the equations' units or how each is scaled). Where full steps do, as
//! is usual, this is plain Newton.
//!
//! It has converged when the last correction of every unknown is below
//! the tolerance (1e-10 unless the block says otherwise) of that unknown's
//! own size, so an unknown of 1e-12 beside one of 300 is solved as well. Newton's corrections square from one to the
//! next near a solution, so what is left then is rounding. It has also
//! converged when every equation holds to the rounding of its terms,
//! which is all there is where two solutions meet.
//!
//! The Jacobian is kept by its structure, the equations put in an order
//! that pairs each with an unknown it holds ([`Pattern`]); where there is
//! no such order the equations cannot determine the unknowns, whatever
//! their values.

use crate::implicit::{Factor, Structure};

/// Iterations at most. Where two solutions meet each only halves the
/// distance.
const MAX_ITERATIONS: usize = 200;
/// The shortest part of a correction that is tried.
const SHORTEST: f64 = 1.0 / (1u64 << 30) as f64;
/// An unknown smaller than this part of the largest it was in the search
/// is as good as 0.
const ZERO: f64 = 1e-18;
/// An equation holds when its two sides differ by this many roundings of
/// its terms.
const ROUNDING: f64 = 4.0 * f64::EPSILON;
/// A correction this small beside what the unknowns have been is near the
/// solution: it is taken whole. What is left is to find the digits of the
/// small unknowns beside large ones, whose rounding hides whether a step
/// came closer.
const NEAR: f64 = 1e-9;
/// Near the solution for this many iterations, what is left may be rounding
/// inside the equations, which their sides do not show: they hold when
/// their sides differ by this many times more.
const SETTLED: usize = 8;
const INSIDE: f64 = 64.0;
/// Up to this many unknowns the matrix is solved as a dense one.
const DENSE_UP_TO: usize = 48;

/// Equations `f(x) = 0` as the solver sees them.
pub(crate) trait Residual {
    /// Each equation's left side less its right, and the size of the two.
    fn values(&mut self, x: &[f64], f: &mut [f64], size: &mut [f64]);
    /// Their derivatives at `x`, as [`Pattern`] keeps them: `put(j, i, v)`
    /// for equation `i` and unknown `j`, for every pair in the structure.
    fn jacobian(&mut self, x: &[f64], put: &mut dyn FnMut(usize, usize, f64));
}

/// Why no solution was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Failure {
    /// No step brings the equations closer, or too many were taken.
    NotConverged,
    /// The equations do not determine the unknowns where the search is.
    Singular,
    /// The equations cannot be evaluated where the search starts.
    NotANumber,
}

/// Which equation holds which unknowns, and the order the matrix is kept
/// in.
pub(crate) struct Pattern {
    /// For each place, the equation there: one that holds the unknown of
    /// that place.
    equation: Vec<usize>,
    /// The place of each equation.
    place: Vec<usize>,
    s: Structure,
}

/// A factorised Jacobian, with the scales it was factorised in.
pub(crate) struct Solved {
    lu: Lu,
    /// What each row was multiplied by and each unknown is a multiple of.
    rows: Vec<f64>,
    columns: Vec<f64>,
}

enum Lu {
    /// Row by row, with each elimination step's pivot row.
    Dense(Vec<f64>, Vec<usize>),
    Sparse(Factor),
}

impl Pattern {
    /// For equations holding the unknowns `deps[i]` each. Where they
    /// cannot determine all: one that is left over.
    pub fn new(deps: &[Vec<usize>]) -> Result<Self, usize> {
        let equation = paired(deps)?;
        let n = deps.len();
        let mut place = vec![0; n];
        for (k, &i) in equation.iter().enumerate() {
            place[i] = k;
        }
        let ordered: Vec<Vec<usize>> = equation.iter().map(|&i| deps[i].clone()).collect();
        let s = Structure::new(n, &ordered).expect("a square structure");
        Ok(Self { equation, place, s })
    }

    /// Unknowns whose derivatives can be had together, none in an
    /// equation with another.
    pub fn colours(&self) -> &[Vec<usize>] {
        &self.s.colours
    }

    /// The equations unknown `j` is in, its pair among them.
    pub fn equations_of(&self, j: usize) -> impl Iterator<Item = usize> + '_ {
        self.s.rows_of[j].iter().map(|&k| self.equation[k])
    }

    /// The unknown equation `i` is paired with.
    pub fn unknown_of(&self, i: usize) -> usize {
        self.place[i]
    }

    fn jacobian(&self, system: &mut dyn Residual, x: &[f64], values: &mut Vec<f64>) {
        values.clear();
        values.resize(self.s.row_idx.len(), 0.0);
        system.jacobian(x, &mut |j, i, v| {
            let at = self.s.rows_of[j]
                .binary_search(&self.place[i])
                .expect("in the structure");
            values[self.s.col_ptr[j] + at] = v;
        });
    }

    /// The Jacobian of `system` at `x`, factorised; `None` if singular.
    pub fn at(&self, system: &mut dyn Residual, x: &[f64]) -> Option<Solved> {
        let mut values = Vec::new();
        self.jacobian(system, x, &mut values);
        let sizes: Vec<f64> = x.iter().map(|v| v.abs()).collect();
        self.factorise(&values, &sizes)
    }

    /// The matrix of `values` factorised, for unknowns about as large as
    /// `sizes`; `None` if singular.
    fn factorise(&self, values: &[f64], sizes: &[f64]) -> Option<Solved> {
        let n = sizes.len();
        let entries = |j: usize| (self.s.col_ptr[j]..self.s.col_ptr[j + 1]).zip(&self.s.rows_of[j]);
        let columns: Vec<f64> = sizes
            .iter()
            .map(|&s| if s > 0.0 && s.is_finite() { s } else { 1.0 })
            .collect();
        let mut rows = vec![0.0f64; n];
        for (j, c) in columns.iter().enumerate() {
            for (k, &i) in entries(j) {
                rows[i] = rows[i].max((values[k] * c).abs());
            }
        }
        for r in &mut rows {
            *r = 1.0 / *r;
            if !r.is_finite() || *r == 0.0 {
                return None;
            }
        }
        let scaled = |k: usize, i: usize, j: usize| values[k] * columns[j] * rows[i];
        let lu = if n <= DENSE_UP_TO {
            let mut a = vec![0.0; n * n];
            for j in 0..n {
                for (k, &i) in entries(j) {
                    a[i * n + j] = scaled(k, i, j);
                }
            }
            let pivots = dense(&mut a, n)?;
            Lu::Dense(a, pivots)
        } else {
            let mut all = vec![0.0; values.len()];
            for j in 0..n {
                for (k, &i) in entries(j) {
                    all[k] = scaled(k, i, j);
                }
            }
            let f = self.s.factor(&all, None, &mut Default::default()).ok();
            simsandbox_compiled::vector_state::clear_upper();
            Lu::Sparse(f?)
        };
        Some(Solved { lu, rows, columns })
    }

    /// `x` with `J·x = b`, `b` by equation, given and left in `b` by
    /// unknown; false if the matrix is as good as singular.
    pub fn solve(&self, m: &Solved, b: &mut [f64]) -> bool {
        let n = b.len();
        let mut y: Vec<f64> = (0..n).map(|k| b[self.equation[k]] * m.rows[k]).collect();
        let given = y.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        match &m.lu {
            Lu::Dense(a, pivots) => {
                for k in 0..n {
                    y.swap(k, pivots[k]);
                    for i in k + 1..n {
                        y[i] -= a[i * n + k] * y[k];
                    }
                }
                for k in (0..n).rev() {
                    for j in k + 1..n {
                        y[k] -= a[k * n + j] * y[j];
                    }
                    y[k] /= a[k * n + k];
                }
            }
            Lu::Sparse(f) => f.solve(&self.s, &mut y, &mut Default::default()),
        }
        let largest = y.iter().fold(0.0f64, |a, v| a.max(v.abs()));
        for ((b, y), c) in b.iter_mut().zip(&y).zip(&m.columns) {
            *b = y * c;
        }
        // (A matrix this far from regular has no digits left.)
        !(matches!(m.lu, Lu::Sparse(_)) && largest > 1e14 * given)
    }
}

/// Factorise `a` in place, rows interchanged; `None` if singular. Each
/// row's largest entry is 1.
fn dense(a: &mut [f64], n: usize) -> Option<Vec<usize>> {
    let least = 8.0 * n as f64 * f64::EPSILON;
    let mut pivots = Vec::with_capacity(n);
    for k in 0..n {
        let p = (k..n).fold(k, |p, i| {
            if a[i * n + k].abs() > a[p * n + k].abs() {
                i
            } else {
                p
            }
        });
        let pivot = a[p * n + k];
        if !pivot.is_finite() || pivot.abs() <= if n == 1 { 0.0 } else { least } {
            return None;
        }
        pivots.push(p);
        if p != k {
            // The factors so far go with their rows.
            for j in 0..n {
                a.swap(k * n + j, p * n + j);
            }
        }
        for i in k + 1..n {
            let f = a[i * n + k] / pivot;
            a[i * n + k] = f;
            if f != 0.0 {
                for j in k + 1..n {
                    a[i * n + j] -= f * a[k * n + j];
                }
            }
        }
    }
    Some(pivots)
}

/// For each unknown, an equation of its own that holds it; else an
/// unknown left without one.
fn paired(deps: &[Vec<usize>]) -> Result<Vec<usize>, usize> {
    let n = deps.len();
    // The equation of each unknown, and the unknown of each equation.
    let mut equation = vec![usize::MAX; n];
    let mut unknown = vec![usize::MAX; n];
    for (i, d) in deps.iter().enumerate() {
        if d.contains(&i) {
            (equation[i], unknown[i]) = (i, i);
        }
    }
    let mut came = vec![usize::MAX; n];
    for first in 0..n {
        if unknown[first] != usize::MAX {
            continue;
        }
        // Breadth first over the equations that would have to give up
        // their unknown, `came` the one each unknown was reached from.
        came.fill(usize::MAX);
        let mut queue = std::collections::VecDeque::from([first]);
        let free = 'search: loop {
            let Some(i) = queue.pop_front() else {
                break None;
            };
            for &j in &deps[i] {
                if came[j] != usize::MAX {
                    continue;
                }
                came[j] = i;
                if equation[j] == usize::MAX {
                    break 'search Some(j);
                }
                queue.push_back(equation[j]);
            }
        };
        let Some(mut j) = free else {
            continue;
        };
        loop {
            let i = came[j];
            equation[j] = i;
            j = std::mem::replace(&mut unknown[i], j);
            if j == usize::MAX {
                break;
            }
        }
    }
    match equation.iter().position(|&i| i == usize::MAX) {
        Some(j) => Err(j),
        None => Ok(equation),
    }
}

/// Where a search ended that found nothing: why, and there each
/// equation's two sides' difference and size.
#[derive(Debug)]
pub(crate) struct Lost {
    pub why: Failure,
    pub f: Vec<f64>,
    pub size: Vec<f64>,
    /// The unknown furthest from a solution, by the last correction.
    pub unknown: Option<usize>,
}

/// Solve from `x`, leaving the solution in it (or where the search
/// ended), and give the Jacobian there, factorised: of the iterate whose
/// correction was within the tolerance.
pub(crate) fn solve(
    pattern: &Pattern,
    system: &mut dyn Residual,
    x: &mut [f64],
    tolerance: f64,
) -> Result<Solved, Lost> {
    let n = x.len();
    let (mut f, mut size) = (vec![0.0; n], vec![0.0; n]);
    let (mut g, mut gsize) = (vec![0.0; n], vec![0.0; n]);
    let mut values = Vec::new();
    let mut next = x.to_vec();
    let mut largest: Vec<f64> = x.iter().map(|v| v.abs()).collect();
    system.values(x, &mut f, &mut size);
    if !f.iter().all(|v| v.is_finite()) {
        let why = Failure::NotANumber;
        return Err(Lost {
            why,
            f,
            size,
            unknown: None,
        });
    }
    let mut near = 0;
    for _ in 0..MAX_ITERATIONS {
        pattern.jacobian(system, x, &mut values);
        if !values.iter().all(|v| v.is_finite()) {
            let why = Failure::NotANumber;
            return Err(Lost {
                why,
                f,
                size,
                unknown: None,
            });
        }
        let singular = Failure::Singular;
        let Some(m) = pattern.factorise(&values, &largest) else {
            return Err(Lost {
                why: singular,
                f,
                size,
                unknown: None,
            });
        };
        let mut step: Vec<f64> = f.iter().map(|v| -v).collect();
        if !pattern.solve(&m, &mut step) {
            return Err(Lost {
                why: singular,
                f,
                size,
                unknown: None,
            });
        }
        let small = |part: f64, least: f64| {
            (0..n).all(|j| step[j].abs() <= part * x[j].abs().max(least * largest[j]))
        };
        // At the solution already, to the last bits: left as it is, so
        // that a search that starts at a solution gives it back.
        if small(2.0 * f64::EPSILON, 0.0) {
            return Ok(m);
        }
        if small(tolerance, ZERO) {
            for (x, d) in x.iter_mut().zip(&step) {
                *x += d;
            }
            return Ok(m);
        }
        // What each equation's terms round to.
        let mut terms = size.clone();
        for j in 0..n {
            for (k, i) in (pattern.s.col_ptr[j]..).zip(pattern.equations_of(j)) {
                terms[i] += (values[k] * x[j]).abs();
            }
        }
        let rounding = ROUNDING * if near > SETTLED { INSIDE } else { 1.0 };
        if (0..n).all(|i| f[i].abs() <= rounding * terms[i]) {
            return Ok(m);
        }
        let length = |d: &[f64]| {
            let of = |j: usize| {
                let size = largest[j].max(step[j].abs());
                if size > 0.0 {
                    d[j] / size
                } else {
                    0.0
                }
            };
            (0..n).map(|j| of(j) * of(j)).sum::<f64>().sqrt()
        };
        let here = length(&step);
        near += usize::from(here <= NEAR);
        let mut part = 1.0;
        loop {
            for j in 0..n {
                next[j] = x[j] + part * step[j];
            }
            system.values(&next, &mut g, &mut gsize);
            if g.iter().all(|v| v.is_finite()) {
                if here <= NEAR {
                    break;
                }
                let mut then = g.clone();
                pattern.solve(&m, &mut then);
                if length(&then) <= (1.0 - 0.25 * part) * here {
                    break;
                }
            }
            part *= 0.5;
            if part < SHORTEST {
                let far = |j: usize| (step[j] / largest[j].max(step[j].abs())).abs();
                let unknown = (0..n).fold(0, |w, j| if far(j) > far(w) { j } else { w });
                return Err(Lost {
                    why: Failure::NotConverged,
                    f,
                    size,
                    unknown: Some(unknown),
                });
            }
        }
        x.copy_from_slice(&next);
        std::mem::swap(&mut f, &mut g);
        std::mem::swap(&mut size, &mut gsize);
        for (l, v) in largest.iter_mut().zip(x.iter()) {
            *l = l.max(v.abs());
        }
    }
    Err(Lost {
        why: Failure::NotConverged,
        f,
        size,
        unknown: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `f`, with its derivatives by small differences.
    struct By<F: Fn(&[f64]) -> Vec<f64>> {
        f: F,
        deps: Vec<Vec<usize>>,
    }

    impl<F: Fn(&[f64]) -> Vec<f64>> Residual for By<F> {
        fn values(&mut self, x: &[f64], f: &mut [f64], size: &mut [f64]) {
            f.copy_from_slice(&(self.f)(x));
            size.fill(0.0);
        }
        fn jacobian(&mut self, x: &[f64], put: &mut dyn FnMut(usize, usize, f64)) {
            for j in 0..x.len() {
                let h = 1e-6 * x[j].abs().max(1e-3);
                let at = |v: f64| {
                    let mut x = x.to_vec();
                    x[j] = v;
                    (self.f)(&x)
                };
                let (a, b) = (at(x[j] - h), at(x[j] + h));
                for (i, d) in self.deps.iter().enumerate() {
                    if d.contains(&j) {
                        put(j, i, (b[i] - a[i]) / (2.0 * h));
                    }
                }
            }
        }
    }

    fn run(
        f: impl Fn(&[f64]) -> Vec<f64>,
        deps: &[Vec<usize>],
        x: &[f64],
    ) -> Result<Vec<f64>, Failure> {
        let pattern = Pattern::new(deps).unwrap();
        let mut system = By {
            f,
            deps: deps.to_vec(),
        };
        let mut x = x.to_vec();
        solve(&pattern, &mut system, &mut x, 1e-10)
            .map(|_| x)
            .map_err(|l| l.why)
    }

    #[test]
    fn equations_are_paired_with_unknowns_whatever_their_order() {
        assert_eq!(paired(&[vec![1], vec![0, 1]]), Ok(vec![1, 0]));
        assert_eq!(
            paired(&[vec![0, 1], vec![0], vec![1, 2]]),
            Ok(vec![1, 0, 2])
        );
        // Two equations of one unknown leave the other out.
        assert_eq!(paired(&[vec![0], vec![0]]), Err(1));
        // A long chain of them, each giving up its own.
        let n = 5000;
        let mut deps: Vec<Vec<usize>> = (0..n - 1).map(|i| vec![i, i + 1]).collect();
        deps.push(vec![0]);
        let e = paired(&deps).unwrap();
        assert!((0..n).all(|j| deps[e[j]].contains(&j)));
    }

    #[test]
    fn a_step_too_far_is_halved() {
        // Plain Newton runs away from |x| > 1.39.
        let x = run(|x| vec![x[0].atan()], &[vec![0]], &[20.0]).unwrap();
        assert!(x[0].abs() < 1e-12, "{x:?}");
        // Past the edge of where it can be evaluated.
        let x = run(|x| vec![x[0].ln() + 2.0], &[vec![0]], &[10.0]).unwrap();
        assert!((x[0] - (-2.0f64).exp()).abs() < 1e-15, "{x:?}");
    }

    #[test]
    fn each_unknown_has_its_own_size() {
        // 1e-12 beside 300, from guesses of 1.
        let f = |x: &[f64]| vec![x[0] * x[0] - 9e4, 1e-12 * x[0] - 300.0 * x[1]];
        let x = run(f, &[vec![0], vec![0, 1]], &[1.0, 1.0]).unwrap();
        assert!((x[0] - 300.0).abs() < 1e-10 && (x[1] / 1e-12 - 1.0).abs() < 1e-10);
        // The square of it, which halves its way there from 1.
        let x = run(|x| vec![x[0] * x[0] - 1e-24], &[vec![0]], &[1.0]).unwrap();
        assert!((x[0] / 1e-12 - 1.0).abs() < 1e-10, "{x:?}");
    }

    #[test]
    fn nothing_found_says_why() {
        let one = [vec![0]];
        let no = run(|x| vec![x[0] * x[0] + 1.0], &one, &[1.0]);
        assert!(matches!(no, Err(Failure::NotConverged | Failure::Singular)));
        let flat = run(|x| vec![x[0] * x[0] - 4.0], &one, &[0.0]);
        assert_eq!(flat, Err(Failure::Singular));
        let nan = run(|x| vec![x[0].sqrt() - 1.0], &one, &[-1.0]);
        assert_eq!(nan, Err(Failure::NotANumber));
        // Two lines that are the same.
        let same = |x: &[f64]| vec![x[0] + x[1] - 1.0, 2.0 * x[0] + 2.0 * x[1] - 2.0];
        let all = [vec![0, 1], vec![0, 1]];
        assert!(run(same, &all, &[3.0, 1.0]).is_err());
    }

    #[test]
    fn many_unknowns_by_a_sparse_matrix() {
        // x'' = -1 on 300 cells, 0 at both ends: a parabola, exactly.
        let n = 300;
        let f = move |x: &[f64]| {
            let at = |i: isize| {
                if i < 0 || i >= n as isize {
                    0.0
                } else {
                    x[i as usize]
                }
            };
            (0..n as isize)
                .map(|i| at(i - 1) - 2.0 * at(i) + at(i + 1) + 1.0)
                .collect()
        };
        let deps: Vec<Vec<usize>> = (0..n)
            .map(|i: usize| (i.saturating_sub(1)..(i + 2).min(n)).collect())
            .collect();
        let x = run(f, &deps, &vec![1.0; n]).unwrap();
        for (i, v) in x.iter().enumerate() {
            let exact = 0.5 * (i + 1) as f64 * (n - i) as f64;
            assert!((v / exact - 1.0).abs() < 1e-9, "{i}: {v} {exact}");
        }
    }
}

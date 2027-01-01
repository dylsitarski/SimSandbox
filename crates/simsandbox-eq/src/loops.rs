//! What solves algebraic loops (`run.loops`, ADR 0040): outputs that
//! depend on each other at one instant, found by the kernel.
//!
//! - `newton`, the default: Newton's method on the loop's values, its
//!   derivatives by differences. Where that fails, the damped method that
//!   finds unknowns and steady states ([`crate::newton`]) searches again
//!   from the same start (ADR 0127 point 6).
//! - `fixed_point`: the loop passed until it settles; fails when its gain
//!   exceeds one.

use crate::newton::{solve, Pattern, Residual};
use simsandbox_core::block::{AccuracyClass, Lanes, MethodSpec, SpeedClass, LANES};
use simsandbox_core::loops::{LoopSolver, LoopSystem};
use simsandbox_core::{Result, SimError};
use std::sync::Arc;

/// Converged when the change is below this, relative to the values.
const TOLERANCE: f64 = 1e-10;
const NEWTON_ITERATIONS: usize = 50;
/// Values this many times larger than where the search began are a
/// solution only if the next correction is small beside them too: far
/// enough out, what is left of any loop is.
const RAN_OFF: f64 = 1e3;
const STAYS: f64 = 1e-6;
const FIXED_POINT_ITERATIONS: usize = 500;

/// The methods, the default first.
pub fn solvers() -> [Arc<dyn LoopSolver>; 2] {
    [Arc::new(Newton::new()), Arc::new(FixedPoint::new())]
}

fn converged(v: &[f64], d: &[f64]) -> bool {
    let scale = v.iter().fold(1.0f64, |m, x| m.max(x.abs()));
    d.iter().all(|x| x.abs() <= TOLERANCE * scale)
}

fn failed(system: &LoopSystem<'_>, what: &str) -> SimError {
    SimError::AlgebraicLoop(format!("the loop {} {what}", (system.name)()))
}

fn method(name: &str) -> MethodSpec {
    MethodSpec::new(name, SpeedClass::RealTime, AccuracyClass::Quantitative)
}

/// The changes `by` of a loop's values, those of one pass given: from
/// `d = gains d + by`.
fn changes(gains: &[f64], by: &mut [Lanes]) -> bool {
    let n = by.len();
    let mut finite = true;
    for l in 0..LANES {
        let mut a: Vec<f64> = gains.iter().map(|g| -g).collect();
        (0..n).for_each(|k| a[k * n + k] += 1.0);
        let b = by.iter().map(|b| b[l]).collect();
        let Some(d) = gauss(&mut a, b, n) else {
            return false;
        };
        finite &= d.iter().all(|d| d.is_finite());
        by.iter_mut().zip(&d).for_each(|(b, d)| b[l] = *d);
    }
    finite
}

pub struct Newton(MethodSpec);

impl Newton {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(method("Newton's method on the loop"))
    }

    /// Plain Newton; on failure, what to say.
    fn plain(
        &self,
        system: &mut LoopSystem<'_>,
        v: &mut Vec<f64>,
    ) -> Result<std::result::Result<(), String>> {
        let n = v.len();
        let size = |v: &[f64]| v.iter().fold(1.0f64, |m, x| m.max(x.abs()));
        let start = size(v);
        for _ in 0..NEWTON_ITERATIONS {
            let g = (system.pass)(v)?;
            let r: Vec<f64> = g.iter().zip(&*v).map(|(a, b)| a - b).collect();
            let done = converged(v, &r);
            if done && size(v) <= RAN_OFF * start {
                *v = g;
                return Ok(Ok(()));
            }
            // J = dG/dv − I by forward differences; solve J Δ = −r.
            let mut j = vec![0.0; n * n];
            for c in 0..n {
                let h = step(v[c]);
                let mut w = v.clone();
                w[c] += h;
                let gh = (system.pass)(&w)?;
                for row in 0..n {
                    j[row * n + c] = (gh[row] - g[row]) / h - if row == c { 1.0 } else { 0.0 };
                }
            }
            let rhs: Vec<f64> = r.iter().map(|x| -x).collect();
            let delta = gauss(&mut j, rhs, n);
            if done {
                let stays = |d: &Vec<f64>| d.iter().all(|d| d.abs() <= STAYS * size(v));
                if delta.as_ref().is_some_and(stays) {
                    *v = g;
                    return Ok(Ok(()));
                }
                return Ok(Err(
                    "has no solution found: its values grow without end".into()
                ));
            }
            let Some(delta) = delta else {
                let why = "has no unique solution here (singular Jacobian)";
                return Ok(Err(why.into()));
            };
            for (x, d) in v.iter_mut().zip(&delta) {
                *x += d;
            }
            if !v.iter().all(|x| x.is_finite()) {
                break;
            }
        }
        Ok(Err(format!(
            "did not converge in {NEWTON_ITERATIONS} Newton iterations"
        )))
    }
}

/// The change of a value for derivatives by differences.
fn step(v: f64) -> f64 {
    1e-7 * v.abs().max(1.0)
}

/// What a pass changes, for the damped method: 0 at a solution.
struct Loop<'a, 'b> {
    system: &'a mut LoopSystem<'b>,
    error: Option<SimError>,
}

impl Loop<'_, '_> {
    fn pass(&mut self, v: &[f64]) -> Vec<f64> {
        (self.system.pass)(v).unwrap_or_else(|e| {
            self.error.get_or_insert(e);
            vec![f64::NAN; v.len()]
        })
    }
}

impl Residual for Loop<'_, '_> {
    fn values(&mut self, v: &[f64], f: &mut [f64], size: &mut [f64]) {
        let g = self.pass(v);
        for i in 0..v.len() {
            f[i] = g[i] - v[i];
            size[i] = g[i].abs().max(v[i].abs());
        }
    }

    fn jacobian(&mut self, v: &[f64], put: &mut dyn FnMut(usize, usize, f64)) {
        let g = self.pass(v);
        let mut w = v.to_vec();
        for j in 0..v.len() {
            let h = step(v[j]);
            w[j] = v[j] + h;
            let gh = self.pass(&w);
            w[j] = v[j];
            for i in 0..v.len() {
                put(j, i, (gh[i] - g[i]) / h - f64::from(u8::from(i == j)));
            }
        }
    }
}

impl LoopSolver for Newton {
    fn name(&self) -> &str {
        "newton"
    }

    fn method(&self) -> &MethodSpec {
        &self.0
    }

    fn solve(&self, system: &mut LoopSystem<'_>, v: &mut [f64]) -> Result<()> {
        let mut x = v.to_vec();
        if let Err(why) = self.plain(system, &mut x)? {
            // Again from the start, each step only as long as it helps.
            x.copy_from_slice(v);
            let n = v.len();
            let pattern = Pattern::new(&vec![(0..n).collect(); n])
                .unwrap_or_else(|_| unreachable!("every value is in every equation"));
            let mut damped = Loop {
                system,
                error: None,
            };
            if solve(&pattern, &mut damped, &mut x, TOLERANCE).is_err() {
                return Err(damped.error.unwrap_or_else(|| failed(system, &why)));
            }
        }
        v.copy_from_slice(&x);
        Ok(())
    }

    fn along(&self, gains: &[f64], by: &mut [Lanes]) -> bool {
        changes(gains, by)
    }
}

pub struct FixedPoint(MethodSpec);

impl FixedPoint {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(method("Fixed-point iteration on the loop"))
    }
}

impl LoopSolver for FixedPoint {
    fn name(&self) -> &str {
        "fixed_point"
    }

    fn method(&self) -> &MethodSpec {
        &self.0
    }

    fn solve(&self, system: &mut LoopSystem<'_>, v: &mut [f64]) -> Result<()> {
        for _ in 0..FIXED_POINT_ITERATIONS {
            let g = (system.pass)(v)?;
            let d: Vec<f64> = g.iter().zip(&*v).map(|(a, b)| a - b).collect();
            v.copy_from_slice(&g);
            if !v.iter().all(|x| x.is_finite()) {
                break;
            }
            if converged(v, &d) {
                return Ok(());
            }
        }
        let why = format!(
            "did not settle in {FIXED_POINT_ITERATIONS} passes by fixed-point iteration; try \
             run.loops 'newton'"
        );
        Err(failed(system, &why))
    }

    fn along(&self, gains: &[f64], by: &mut [Lanes]) -> bool {
        changes(gains, by)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn solved(
        by: &dyn LoopSolver,
        f: impl Fn(&[f64]) -> Vec<f64>,
        v: &[f64],
    ) -> std::result::Result<Vec<f64>, String> {
        let mut v = v.to_vec();
        let mut system = LoopSystem {
            pass: &mut |v| Ok(f(v)),
            name: &|| "a.y → b.y".into(),
        };
        by.solve(&mut system, &mut v)
            .map(|()| v)
            .map_err(|e| e.to_string())
    }

    #[test]
    fn gaussian_elimination_solves_and_detects_singularity() {
        let mut a = vec![0.0, 2.0, 1.0, 1.0];
        let x = gauss(&mut a, vec![4.0, 3.0], 2).unwrap();
        assert_eq!(x, [1.0, 2.0]);
        let mut s = vec![1.0, 2.0, 2.0, 4.0];
        assert!(gauss(&mut s, vec![1.0, 2.0], 2).is_none());
    }

    #[test]
    fn damping_finds_what_plain_newton_steps_over() {
        // v = v - atan(v - 3): from 0 plain steps overshoot ever further.
        let f = |v: &[f64]| vec![v[0] - (v[0] - 3.0).atan()];
        let newton = Newton::new();
        let mut plain = vec![0.0];
        let mut system = LoopSystem {
            pass: &mut |v| Ok(f(v)),
            name: &String::new,
        };
        let found = newton.plain(&mut system, &mut plain).unwrap();
        assert!(found.is_err(), "{plain:?}");
        let v = solved(&newton, f, &[0.0]).unwrap();
        assert!((v[0] - 3.0).abs() < 1e-9, "{v:?}");
    }

    #[test]
    fn a_solution_far_from_the_start_is_one_still() {
        let v = solved(&Newton::new(), |v| vec![0.5 * v[0] + 1e7], &[0.0]).unwrap();
        assert!((v[0] - 2e7).abs() < 1e-3, "{v:?}");
    }

    #[test]
    fn nothing_found_names_the_loop_and_says_why() {
        let newton = Newton::new();
        let e = solved(&newton, |v| vec![v[0] + 1.0], &[0.0]).unwrap_err();
        assert!(e.contains("a.y → b.y") && e.contains("without end"), "{e}");
        let e = solved(&newton, |v| vec![v[0] + 1.0 + v[0] * v[0]], &[0.3]).unwrap_err();
        assert!(e.contains("did not converge"), "{e}");
        let e = solved(&FixedPoint::new(), |v| vec![2.0 * v[0] + 1.0], &[0.0]).unwrap_err();
        assert!(e.contains("try run.loops 'newton'"), "{e}");
    }

    #[test]
    fn changes_go_round_the_loop() {
        // d0 = 0.5 d1 + 1, d1 = d0 + 2: 4 and 6.
        let mut by = [[1.0; LANES], [2.0; LANES]];
        assert!(Newton::new().along(&[0.0, 0.5, 1.0, 0.0], &mut by));
        assert_eq!(by, [[4.0; LANES], [6.0; LANES]]);
        assert!(!Newton::new().along(&[1.0], &mut by[..1]));
    }
}

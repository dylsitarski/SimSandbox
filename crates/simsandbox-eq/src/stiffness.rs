//! How fast a system of equations settles at a state, to tell a step an
//! explicit method cannot take (ADR 0060).

use crate::integrators::Rhs;

/// Evaluations spent at most: enough for the finest grids, whose fastest
/// rates lie close together, to come within a few percent.
const ITERATIONS: usize = 60;

/// The rate `r` (1/s) of the fastest decay of `dx/dt = f(t, x)` linearised
/// at `x`: its largest eigenvalue in size, when that is real and negative
/// (`-r`), as diffusion, damping and fast reactions have. For a symmetric
/// Jacobian (diffusion on a regular grid) never above the true rate.
///
/// `None` where the largest is something else (growth, a wave), where the
/// iteration does not settle on one, or where `f` is not smooth at `x` (a
/// switch), so that a difference of it is no slope.
///
/// Power iteration on differences of `f`: no Jacobian is formed, and the
/// cost is at most some 60 evaluations.
pub fn fastest_decay(f: &Rhs<'_>, t: f64, x: &[f64]) -> Option<f64> {
    let n = x.len();
    if n == 0 {
        return None;
    }
    let mut base = vec![0.0; n];
    f(t, x, &mut base);
    if !base.iter().chain(x).all(|v| v.is_finite()) {
        return None;
    }
    let largest = x.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let step = 1e-6 * if largest > 0.0 { largest } else { 1.0 };
    let mut at = vec![0.0; n];
    // J v, for v of largest element 1, from a difference over `h`.
    let mut slope = |v: &[f64], h: f64, out: &mut [f64]| {
        for ((a, x), v) in at.iter_mut().zip(x).zip(v) {
            *a = x + h * v;
        }
        f(t, &at, out);
        for (o, b) in out.iter_mut().zip(&base) {
            *o = (*o - b) / h;
        }
    };
    // A start with something of every direction, the same every time:
    // neighbours of opposite sign, uneven in size.
    let mut v: Vec<f64> = (0..n)
        .map(|i| {
            let uneven = (i as f64 * 0.618_033_988_749_895).fract();
            (0.5 + 0.5 * uneven) * if i % 2 == 0 { 1.0 } else { -1.0 }
        })
        .collect();
    let mut w = vec![0.0; n];
    let mut before = 0.0;
    for k in 0..ITERATIONS {
        slope(&v, step, &mut w);
        let (vv, vw, ww) = v.iter().zip(&w).fold((0.0, 0.0, 0.0), |(a, b, c), (v, w)| {
            (a + v * v, b + v * w, c + w * w)
        });
        if !ww.is_finite() || ww == 0.0 {
            return None;
        }
        // The Rayleigh quotient, and how nearly v is an eigenvector: the
        // cosine of the angle between v and J v.
        let rate = -vw / vv;
        let along = -vw / (vv * ww).sqrt();
        let settled = (rate - before).abs() <= 1e-3 * rate.abs();
        if along > 0.95 && (settled || k + 1 == ITERATIONS) {
            // A slope is the same over a shorter difference; a jump is not.
            let mut shorter = vec![0.0; n];
            slope(&v, 0.25 * step, &mut shorter);
            let off: f64 = w.iter().zip(&shorter).map(|(a, b)| (a - b).powi(2)).sum();
            return (off < 0.01 * ww).then_some(rate);
        }
        before = rate;
        let scale = w.iter().fold(0.0_f64, |m, w| m.max(w.abs()));
        for (v, w) in v.iter_mut().zip(&w) {
            *v = w / scale;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    /// Diffusion on `n` cells with fixed ends has the eigenvalues
    /// `-4 a sin²(k π / (2 (n + 1)))`.
    #[test]
    fn diffusions_fastest_rate_is_the_known_one() {
        for n in [1, 2, 9, 50, 400] {
            let a = 2500.0;
            let f = |_: f64, x: &[f64], dx: &mut [f64]| {
                for i in 0..n {
                    let left = if i > 0 { x[i - 1] } else { 0.0 };
                    let right = if i + 1 < n { x[i + 1] } else { 0.0 };
                    dx[i] = a * (left - 2.0 * x[i] + right);
                }
            };
            let exact = 4.0 * a * (n as f64 * PI / (2.0 * (n + 1) as f64)).sin().powi(2);
            for start in [0.0, 300.0] {
                let r = fastest_decay(&f, 0.0, &vec![start; n]).unwrap();
                assert!(
                    r < exact * (1.0 + 1e-6) && r > 0.95 * exact,
                    "{n} cells at {start}: {r}, exactly {exact}"
                );
            }
        }
    }

    #[test]
    fn a_wave_growth_and_a_switch_have_no_fastest_decay() {
        let wave = |_: f64, x: &[f64], dx: &mut [f64]| {
            dx[0] = x[1];
            dx[1] = -1e6 * x[0];
        };
        assert_eq!(fastest_decay(&wave, 0.0, &[1.0, 0.0]), None);
        let growth = |_: f64, x: &[f64], dx: &mut [f64]| dx[0] = 1e6 * x[0];
        assert_eq!(fastest_decay(&growth, 0.0, &[1.0]), None);
        // Dry friction at rest: a jump, however short the difference.
        let friction = |_: f64, x: &[f64], dx: &mut [f64]| {
            dx[0] = if x[0] == 0.0 { 0.0 } else { -x[0].signum() };
        };
        assert_eq!(fastest_decay(&friction, 0.0, &[0.0]), None);
        let still = |_: f64, _: &[f64], dx: &mut [f64]| dx.fill(1.0);
        assert_eq!(fastest_decay(&still, 0.0, &[0.0, 1.0]), None);
    }
}

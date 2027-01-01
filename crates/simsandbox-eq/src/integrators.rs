//! Methods for the equation domain, each with speed and accuracy labels.

use crate::implicit::{Jacobian, Newton, Scheme, System, Workspace};
use simsandbox_core::block::{AccuracyClass, MethodLabels, MethodSpec, SpeedClass};
use simsandbox_core::registry::{MethodOption, MethodSettings};
use simsandbox_core::{Result, SimError};

/// Right-hand side as seen by an integrator: `f(t, x, dx)`.
pub type Rhs<'a> = dyn Fn(f64, &[f64], &mut [f64]) + 'a;

/// An ODE integration method.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Integrator {
    /// Explicit Euler with `substeps` per communication step. First order.
    Euler { substeps: usize },
    /// Classic fourth-order Runge–Kutta, fixed step.
    Rk4 { substeps: usize },
    /// Dormand–Prince 5(4) with adaptive step-size control.
    Dopri5 { rtol: f64, atol: f64 },
    /// Backward (implicit) Euler, `substeps` per communication step.
    /// First order, L-stable: for stiff systems (ADR 0060).
    BackwardEuler { substeps: usize, newton: Newton },
    /// TR-BDF2, `substeps` per communication step. Second order,
    /// L-stable: for stiff systems such as diffusion on fine grids.
    TrBdf2 { substeps: usize, newton: Newton },
}

impl Jacobian {
    /// The option `jacobian` of `m`.
    pub(crate) fn of(m: &MethodSettings) -> Result<Self> {
        match m.options.get("jacobian") {
            None => Ok(Jacobian::Exact),
            Some(MethodOption::Choice(c)) if c == EXACT => Ok(Jacobian::Exact),
            Some(MethodOption::Choice(c)) if c == DIFFERENCES => Ok(Jacobian::Differences),
            Some(v) => Err(SimError::InvalidMethod(format!(
                "jacobian must be '{EXACT}' or '{DIFFERENCES}', got {v}"
            ))),
        }
    }
}

impl Integrator {
    pub fn labels(&self) -> MethodLabels {
        match self {
            Integrator::Euler { .. } => MethodLabels {
                speed: SpeedClass::RealTime,
                accuracy: AccuracyClass::Qualitative,
            },
            Integrator::Rk4 { .. } => MethodLabels {
                speed: SpeedClass::RealTime,
                accuracy: AccuracyClass::Quantitative,
            },
            Integrator::Dopri5 { .. } => MethodLabels {
                speed: SpeedClass::Responsive,
                accuracy: AccuracyClass::Quantitative,
            },
            // A fixed amount of work per step (one factorisation), so
            // real-time for systems of moderate size; first order is
            // qualitative, as for explicit Euler.
            Integrator::BackwardEuler { .. } => MethodLabels {
                speed: SpeedClass::RealTime,
                accuracy: AccuracyClass::Qualitative,
            },
            Integrator::TrBdf2 { .. } => MethodLabels {
                speed: SpeedClass::RealTime,
                accuracy: AccuracyClass::Quantitative,
            },
        }
    }

    pub fn method_spec(&self) -> MethodSpec {
        let name = match self {
            Integrator::Euler { substeps } => format!("Explicit Euler ({substeps} substeps)"),
            Integrator::Rk4 { substeps } => format!("RK4 ({substeps} substeps)"),
            Integrator::Dopri5 { rtol, atol } => {
                format!("Dormand–Prince 5(4), rtol={rtol:e}, atol={atol:e}")
            }
            Integrator::BackwardEuler { substeps, newton } => {
                format!("Backward Euler ({substeps} substeps{})", chosen(newton))
            }
            Integrator::TrBdf2 { substeps, newton } => {
                format!("TR-BDF2 ({substeps} substeps{})", chosen(newton))
            }
        };
        MethodSpec {
            name,
            labels: self.labels(),
            // Where each reaches along the negative real axis: Euler's
            // |1 + z| <= 1, RK4's |1 + z + z²/2 + z³/6 + z⁴/24| <= 1.
            stable_to: match self {
                Integrator::Euler { substeps } => Some(2.0 * *substeps as f64),
                Integrator::Rk4 { substeps } => Some(2.785_293_563 * *substeps as f64),
                _ => None,
            },
            stated: false,
        }
    }

    /// Advance `x` from `t` to `t + dt` in place.
    /// Build from file settings: `euler`, `rk4`, `backward_euler` or
    /// `trbdf2` with optional `substeps` (default 1), the last two also
    /// with `jacobian` (`exact`, the default, or `differences`) and `atol`
    /// (none by default), or `dopri5` with optional `rtol` (default 1e-8)
    /// and `atol` (default 1e-10).
    pub fn from_settings(m: &MethodSettings) -> Result<Self> {
        let allowed: &[&str] = match m.name.as_str() {
            "euler" | "rk4" => &["substeps"],
            "backward_euler" | "trbdf2" => IMPLICIT_OPTIONS,
            "dopri5" => &["rtol", "atol"],
            other => {
                return Err(SimError::InvalidMethod(format!(
                "unknown method '{other}' (expected euler, rk4, dopri5, backward_euler or trbdf2)"
            )))
            }
        };
        if let Some(k) = m.options.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(SimError::InvalidMethod(format!(
                "'{}' has no option '{k}'",
                m.name
            )));
        }
        let number = |key: &str| -> Result<Option<f64>> {
            match m.options.get(key) {
                None => Ok(None),
                Some(MethodOption::Number(v)) => Ok(Some(*v)),
                Some(v) => Err(SimError::InvalidMethod(format!(
                    "{key} must be a number, got {v}"
                ))),
            }
        };
        let substeps = || -> Result<usize> {
            match number("substeps")? {
                None => Ok(1),
                Some(n) if n >= 1.0 && n.fract() == 0.0 && n <= 1e6 => Ok(n as usize),
                Some(n) => Err(SimError::InvalidMethod(format!(
                    "substeps must be a whole number from 1 to 1e6, got {n}"
                ))),
            }
        };
        let tol = |key: &str, default: f64| -> Result<f64> {
            match number(key)? {
                None => Ok(default),
                Some(v) if v.is_finite() && v > 0.0 => Ok(v),
                Some(v) => Err(SimError::InvalidMethod(format!(
                    "{key} must be positive, got {v}"
                ))),
            }
        };
        let newton = || -> Result<Newton> {
            Ok(Newton {
                jacobian: Jacobian::of(m)?,
                atol: tol("atol", 0.0)?,
            })
        };
        Ok(match m.name.as_str() {
            "euler" => Integrator::Euler {
                substeps: substeps()?,
            },
            "rk4" => Integrator::Rk4 {
                substeps: substeps()?,
            },
            "backward_euler" => Integrator::BackwardEuler {
                substeps: substeps()?,
                newton: newton()?,
            },
            "trbdf2" => Integrator::TrBdf2 {
                substeps: substeps()?,
                newton: newton()?,
            },
            _ => Integrator::Dopri5 {
                rtol: tol("rtol", 1e-8)?,
                atol: tol("atol", 1e-10)?,
            },
        })
    }

    /// Settings that rebuild this integrator with [`Integrator::from_settings`].
    pub fn settings(&self) -> MethodSettings {
        match *self {
            Integrator::Euler { substeps } => {
                MethodSettings::new("euler").with("substeps", substeps as f64)
            }
            Integrator::Rk4 { substeps } => {
                MethodSettings::new("rk4").with("substeps", substeps as f64)
            }
            Integrator::Dopri5 { rtol, atol } => MethodSettings::new("dopri5")
                .with("rtol", rtol)
                .with("atol", atol),
            Integrator::BackwardEuler { substeps, newton } => with_newton(
                MethodSettings::new("backward_euler").with("substeps", substeps as f64),
                newton,
            ),
            Integrator::TrBdf2 { substeps, newton } => with_newton(
                MethodSettings::new("trbdf2").with("substeps", substeps as f64),
                newton,
            ),
        }
    }

    /// Advance `x` from `t` to `t + dt` in place. Implicit methods find
    /// the Jacobian's structure afresh each call; see
    /// [`Integrator::advance_in`] to keep it.
    pub fn advance(&self, f: &Rhs<'_>, t: f64, dt: f64, x: &mut [f64]) -> Result<()> {
        self.advance_in(&System::new(f), t, dt, x, &mut Workspace::default())
    }

    /// As [`Integrator::advance`], keeping what implicit methods learn of
    /// the system's structure in `ws`, and using what `system` can say of
    /// itself: its structure instead of probing, its derivatives instead
    /// of differences.
    pub fn advance_in(
        &self,
        system: &System<'_>,
        t: f64,
        dt: f64,
        x: &mut [f64],
        ws: &mut Workspace,
    ) -> Result<()> {
        let f = system.rates;
        match *self {
            Integrator::BackwardEuler { substeps, newton } => {
                let method = (Scheme::BackwardEuler, substeps, newton);
                crate::implicit::advance(method, system, t, dt, x, ws)
            }
            Integrator::TrBdf2 { substeps, newton } => {
                let method = (Scheme::TrBdf2, substeps, newton);
                crate::implicit::advance(method, system, t, dt, x, ws)
            }
            Integrator::Euler { substeps } => {
                let h = dt / substeps.max(1) as f64;
                let dx = &mut ws.buffers(1, x.len())[0];
                if x.len() >= SPLIT {
                    return euler_split(f, t, h, substeps.max(1), x, dx);
                }
                for i in 0..substeps.max(1) {
                    f(t + i as f64 * h, x, dx);
                    x.iter_mut()
                        .zip(dx.iter())
                        .for_each(|(xi, di)| *xi += h * di);
                }
                Ok(())
            }
            Integrator::Rk4 { substeps } => {
                let h = dt / substeps.max(1) as f64;
                let n = x.len();
                let step = if n >= SPLIT { rk4_step_split } else { rk4_step };
                for i in 0..substeps.max(1) {
                    step(f, t + i as f64 * h, h, x, ws.buffers(5, n));
                }
                Ok(())
            }
            Integrator::Dopri5 { rtol, atol } => {
                let n = x.len();
                dopri5(f, t, dt, x, rtol, atol, ws.buffers(9, n))
            }
        }
    }
}

/// The options of the implicit methods, for [`TypeInfo::method`].
///
/// [`TypeInfo::method`]: simsandbox_core::registry::TypeInfo::method
pub const IMPLICIT_OPTIONS: &[&str] = &["substeps", "jacobian", "atol"];
/// The choices of the option `jacobian`.
const EXACT: &str = "exact";
const DIFFERENCES: &str = "differences";

/// An implicit method's options other than the defaults, in its name:
/// blocks with the same name are solved together.
fn chosen(n: &Newton) -> String {
    let mut out = String::new();
    if n.jacobian == Jacobian::Differences {
        out += ", jacobian by differences";
    }
    if n.atol > 0.0 {
        out += &format!(", atol={:e}", n.atol);
    }
    out
}

/// Settings with the options other than the defaults.
fn with_newton(mut m: MethodSettings, n: Newton) -> MethodSettings {
    if n.jacobian == Jacobian::Differences {
        m = m.with("jacobian", DIFFERENCES);
    }
    if n.atol > 0.0 {
        m = m.with("atol", n.atol);
    }
    m
}

/// One RK4 step; `w` holds five working arrays of `x`'s length.
fn rk4_step(f: &Rhs<'_>, t: f64, h: f64, x: &mut [f64], w: &mut [Vec<f64>]) {
    let n = x.len();
    let [k1, k2, k3, k4, tmp] = w else {
        unreachable!("five working arrays")
    };
    f(t, x, k1);
    axpy(tmp, x, &[(0.5 * h, k1)]);
    f(t + 0.5 * h, tmp, k2);
    axpy(tmp, x, &[(0.5 * h, k2)]);
    f(t + 0.5 * h, tmp, k3);
    axpy(tmp, x, &[(h, k3)]);
    f(t + h, tmp, k4);
    for i in 0..n {
        x[i] += h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
    }
}

/// out = x + Σ c_j k_j
fn axpy(out: &mut [f64], x: &[f64], terms: &[(f64, &Vec<f64>)]) {
    for i in 0..x.len() {
        out[i] = x[i] + terms.iter().map(|(c, k)| c * k[i]).sum::<f64>();
    }
}

/// From this many values Euler's and RK4's vector updates are split over
/// the cores (ADR 0062 step 3's companion for integrators). An update
/// reads and writes memory more than it computes: on a 4-core virtual
/// machine (2026-11-06) four cores gained nothing at 2^17 values
/// (starting threads costs about 0.1 ms), a third at 2^19 and more than
/// half from 2^21. Below it the original loops run, in functions of their
/// own: adding the split to them made a 128 × 128 grid 3% slower.
const SPLIT: usize = 1 << 20;

#[cfg(test)]
thread_local! {
    /// Tests: every update in one part, to compare with split ones.
    static ONE_PART: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f(first, part)` over parts of `out` on several cores. Each value
/// is computed by itself, from the same values in the same order, so the
/// results are the same bits in any split.
fn by_parts(out: &mut [f64], f: impl Fn(usize, &mut [f64]) + Sync) {
    let cores = simsandbox_core::parallel::threads();
    #[cfg(test)]
    let cores = if ONE_PART.get() { 1 } else { cores };
    if cores < 2 {
        return f(0, out);
    }
    let size = out.len().div_ceil(cores);
    let parts: Vec<(usize, &mut [f64])> = out
        .chunks_mut(size)
        .enumerate()
        .map(|(c, part)| (c * size, part))
        .collect();
    simsandbox_core::parallel::each(parts, true, |(lo, part)| f(lo, part));
}

/// Euler's steps with the update split over the cores.
fn euler_split(
    f: &Rhs<'_>,
    t: f64,
    h: f64,
    substeps: usize,
    x: &mut [f64],
    dx: &mut [f64],
) -> Result<()> {
    for i in 0..substeps {
        f(t + i as f64 * h, x, dx);
        let dx = &*dx;
        by_parts(x, |lo, part| {
            for (j, xi) in part.iter_mut().enumerate() {
                *xi += h * dx[lo + j];
            }
        });
    }
    Ok(())
}

/// [`rk4_step`] with its updates split over the cores: the same
/// arithmetic per value.
fn rk4_step_split(f: &Rhs<'_>, t: f64, h: f64, x: &mut [f64], w: &mut [Vec<f64>]) {
    let [k1, k2, k3, k4, tmp] = w else {
        unreachable!("five working arrays")
    };
    let axpy = |out: &mut [f64], x: &[f64], c: f64, k: &[f64]| {
        let terms = [(c, k)];
        by_parts(out, |lo, part| {
            for (j, o) in part.iter_mut().enumerate() {
                let i = lo + j;
                *o = x[i] + terms.iter().map(|(c, k)| c * k[i]).sum::<f64>();
            }
        });
    };
    f(t, x, k1);
    axpy(tmp, x, 0.5 * h, k1);
    f(t + 0.5 * h, tmp, k2);
    axpy(tmp, x, 0.5 * h, k2);
    f(t + 0.5 * h, tmp, k3);
    axpy(tmp, x, h, k3);
    f(t + h, tmp, k4);
    let (k1, k2, k3, k4) = (&*k1, &*k2, &*k3, &*k4);
    by_parts(x, |lo, part| {
        for (j, xi) in part.iter_mut().enumerate() {
            let i = lo + j;
            *xi += h / 6.0 * (k1[i] + 2.0 * k2[i] + 2.0 * k3[i] + k4[i]);
        }
    });
}

// Dormand–Prince 5(4) tableau.
const C: [f64; 7] = [0.0, 1.0 / 5.0, 3.0 / 10.0, 4.0 / 5.0, 8.0 / 9.0, 1.0, 1.0];
const A: [&[f64]; 7] = [
    &[],
    &[1.0 / 5.0],
    &[3.0 / 40.0, 9.0 / 40.0],
    &[44.0 / 45.0, -56.0 / 15.0, 32.0 / 9.0],
    &[
        19372.0 / 6561.0,
        -25360.0 / 2187.0,
        64448.0 / 6561.0,
        -212.0 / 729.0,
    ],
    &[
        9017.0 / 3168.0,
        -355.0 / 33.0,
        46732.0 / 5247.0,
        49.0 / 176.0,
        -5103.0 / 18656.0,
    ],
    &[
        35.0 / 384.0,
        0.0,
        500.0 / 1113.0,
        125.0 / 192.0,
        -2187.0 / 6784.0,
        11.0 / 84.0,
    ],
];
/// Difference between the 5th- and 4th-order weights (error estimate).
const E: [f64; 7] = [
    71.0 / 57600.0,
    0.0,
    -71.0 / 16695.0,
    71.0 / 1920.0,
    -17253.0 / 339200.0,
    22.0 / 525.0,
    -1.0 / 40.0,
];

/// Dormand–Prince 5(4) with step control; `w` holds nine working arrays
/// of `x`'s length.
fn dopri5(
    f: &Rhs<'_>,
    t0: f64,
    dt: f64,
    x: &mut [f64],
    rtol: f64,
    atol: f64,
    w: &mut [Vec<f64>],
) -> Result<()> {
    let n = x.len();
    let t_end = t0 + dt;
    let mut t = t0;
    let mut h = dt;
    let (k, rest) = w.split_at_mut(7);
    let [stage, x_new] = rest else {
        unreachable!("nine working arrays")
    };
    let mut rejected = 0usize;
    // Kept to put back if the step fails: `x` is then as it was given.
    let start = x.to_vec();

    while t < t_end - 1e-14 * dt.abs().max(1.0) {
        h = h.min(t_end - t);
        f(t, x, &mut k[0]);
        for s in 1..7 {
            for i in 0..n {
                stage[i] = x[i]
                    + h * A[s]
                        .iter()
                        .enumerate()
                        .map(|(j, a)| a * k[j][i])
                        .sum::<f64>();
            }
            let (_, rest) = k.split_at_mut(s);
            f(t + C[s] * h, stage, &mut rest[0]);
        }
        // The 7th stage is evaluated at the 5th-order solution (FSAL).
        x_new.copy_from_slice(stage);

        let mut err = 0.0f64;
        for i in 0..n {
            let e = h * (0..7).map(|j| E[j] * k[j][i]).sum::<f64>();
            let scale = atol + rtol * x[i].abs().max(x_new[i].abs());
            err += (e / scale).powi(2);
        }
        let err = (err / n.max(1) as f64).sqrt();

        if err <= 1.0 {
            t += h;
            x.copy_from_slice(x_new);
        } else {
            rejected += 1;
            if rejected > 10_000 || h < 1e-14 * dt.abs().max(1.0) {
                x.copy_from_slice(&start);
                return Err(SimError::Block(if err.is_finite() {
                    "Dopri5: step size underflow: the tolerances cannot be met (a stiff system \
                     wants trbdf2)"
                        .into()
                } else {
                    format!(
                        "Dopri5: the equations give values that are not numbers (NaN or \
                         infinite) near t = {t}, however short the step"
                    )
                }));
            }
        }
        // An estimate that is not a number rejects the step and shortens
        // it as far as one rejection may: the rates may be numbers
        // closer to the state.
        let factor = if err == 0.0 {
            5.0
        } else if err.is_finite() {
            0.9 * err.powf(-0.2)
        } else {
            0.2
        };
        h *= factor.clamp(0.2, 5.0);
    }
    Ok(())
}

/// An [`Integrator`] advancing a fused group (ADR 0023).
pub struct GroupIntegrator {
    integrator: Integrator,
    method: MethodSpec,
    /// What an implicit method learns of the group's structure.
    workspace: Workspace,
}

impl GroupIntegrator {
    pub fn new(integrator: Integrator) -> Self {
        Self {
            method: integrator.method_spec(),
            integrator,
            workspace: Workspace::default(),
        }
    }
}

impl simsandbox_core::fusion::GroupSolver for GroupIntegrator {
    fn method(&self) -> &MethodSpec {
        &self.method
    }

    fn advance(
        &mut self,
        group: &simsandbox_core::fusion::GroupSystem<'_>,
        t: f64,
        dt: f64,
        x: &mut [f64],
    ) -> Result<()> {
        let system = System {
            rates: group.rates,
            structure: None,
            along: group.along,
        };
        self.integrator
            .advance_in(&system, t, dt, x, &mut self.workspace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Updates split over the cores give the same bits as the loops for
    /// smaller states, for Euler and RK4, on a state long enough to split.
    #[test]
    fn long_updates_split_give_the_same_bits() {
        let n = SPLIT + 3;
        let rhs = |t: f64, x: &[f64], dx: &mut [f64]| {
            for (i, (d, v)) in dx.iter_mut().zip(x).enumerate() {
                *d = -(1.0 + (i % 7) as f64 * 0.1) * v + (t + i as f64 * 1e-3).sin();
            }
        };
        let start: Vec<f64> = (0..n).map(|i| (i as f64 * 0.37).cos()).collect();
        let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        // RK4: the split step against the step for smaller states.
        let (mut a, mut b) = (start.clone(), start.clone());
        let mut w: Vec<Vec<f64>> = (0..5).map(|_| vec![0.0; n]).collect();
        rk4_step_split(&rhs, 0.0, 0.05, &mut a, &mut w);
        rk4_step(&rhs, 0.0, 0.05, &mut b, &mut w);
        assert_eq!(bits(&a), bits(&b), "rk4");
        // In one part, as on one core, too.
        let mut c = start.clone();
        ONE_PART.set(true);
        rk4_step_split(&rhs, 0.0, 0.05, &mut c, &mut w);
        ONE_PART.set(false);
        assert_eq!(bits(&c), bits(&b), "rk4 in one part");
        // Euler, through the integrator, against the loop for smaller states.
        let mut e = start.clone();
        Integrator::Euler { substeps: 3 }
            .advance(&rhs, 0.0, 0.1, &mut e)
            .unwrap();
        let mut by_hand = start.clone();
        let mut dx = vec![0.0; n];
        for i in 0..3 {
            rhs(i as f64 * (0.1 / 3.0), &by_hand, &mut dx);
            by_hand
                .iter_mut()
                .zip(&dx)
                .for_each(|(xi, di)| *xi += 0.1 / 3.0 * di);
        }
        assert_eq!(bits(&e), bits(&by_hand), "euler");
    }

    /// x' = -x, x(0) = 1  =>  x(t) = exp(-t)
    fn decay(_t: f64, x: &[f64], dx: &mut [f64]) {
        dx[0] = -x[0];
    }

    fn error(m: Integrator, steps: usize) -> f64 {
        let mut x = [1.0];
        let dt = 1.0 / steps as f64;
        for i in 0..steps {
            m.advance(&decay, i as f64 * dt, dt, &mut x).unwrap();
        }
        (x[0] - (-1.0f64).exp()).abs()
    }

    #[test]
    fn euler_is_first_order() {
        let ratio = error(Integrator::Euler { substeps: 1 }, 100)
            / error(Integrator::Euler { substeps: 1 }, 200);
        assert!((1.8..2.2).contains(&ratio), "ratio {ratio}");
    }

    #[test]
    fn rk4_is_fourth_order() {
        let ratio =
            error(Integrator::Rk4 { substeps: 1 }, 20) / error(Integrator::Rk4 { substeps: 1 }, 40);
        assert!((14.0..18.0).contains(&ratio), "ratio {ratio}");
    }

    #[test]
    fn dopri5_meets_tolerance() {
        let e = error(
            Integrator::Dopri5 {
                rtol: 1e-10,
                atol: 1e-12,
            },
            1,
        );
        assert!(e < 1e-8, "error {e}");
    }

    #[test]
    fn backward_euler_is_first_order_and_trbdf2_second() {
        let be = |n| {
            error(
                Integrator::BackwardEuler {
                    substeps: 1,
                    newton: Newton::default(),
                },
                n,
            )
        };
        let ratio = be(100) / be(200);
        assert!((1.8..2.2).contains(&ratio), "backward Euler ratio {ratio}");
        let tr = |n| {
            error(
                Integrator::TrBdf2 {
                    substeps: 1,
                    newton: Newton::default(),
                },
                n,
            )
        };
        let ratio = tr(20) / tr(40);
        assert!((3.6..4.4).contains(&ratio), "TR-BDF2 ratio {ratio}");
        // Substeps are steps: 2 substeps of 1/20 match 40 steps of 1/40.
        let sub = error(
            Integrator::TrBdf2 {
                substeps: 2,
                newton: Newton::default(),
            },
            20,
        );
        assert!((sub - tr(40)).abs() < 1e-12 * tr(40).max(1e-30) + 1e-15);
    }

    #[test]
    fn implicit_methods_take_stiff_steps_explicit_ones_cannot() {
        // x' = -1000 (x - cos t): x follows cos t closely; steps of 0.1
        // are 50 times the explicit limit (about 0.0028 for RK4).
        let stiff = |t: f64, x: &[f64], dx: &mut [f64]| dx[0] = -1000.0 * (x[0] - t.cos());
        let run = |m: Integrator| {
            let mut x = [0.0];
            for i in 0..20 {
                m.advance(&stiff, i as f64 * 0.1, 0.1, &mut x).unwrap();
            }
            x[0]
        };
        let exact = 2f64.cos();
        for m in [
            Integrator::BackwardEuler {
                substeps: 1,
                newton: Newton::default(),
            },
            Integrator::TrBdf2 {
                substeps: 1,
                newton: Newton::default(),
            },
        ] {
            let x = run(m);
            assert!((x - exact).abs() < 2e-3, "{m:?}: {x} vs {exact}");
        }
        let blown = run(Integrator::Rk4 { substeps: 1 });
        assert!(
            !blown.is_finite() || blown.abs() > 1e10,
            "RK4 stayed bounded: {blown}"
        );
        // A system whose Newton iteration fails is an error, not a guess.
        let wild = |_t: f64, x: &[f64], dx: &mut [f64]| dx[0] = x[0].exp() * 1e6;
        let mut x = [1.0];
        let r = Integrator::BackwardEuler {
            substeps: 1,
            newton: Newton::default(),
        }
        .advance(&wild, 0.0, 1.0, &mut x);
        assert!(r.is_err());
    }

    #[test]
    fn implicit_methods_are_read_and_written_as_settings() {
        for name in ["backward_euler", "trbdf2"] {
            let m = MethodSettings::new(name).with("substeps", 4.0);
            let i = Integrator::from_settings(&m).unwrap();
            assert_eq!(i.settings(), m);
            assert!(
                Integrator::from_settings(&MethodSettings::new(name).with("rtol", 1.0)).is_err()
            );
        }
    }

    /// φ(t) = 1 + sin(t)/2 and its rate.
    fn phi(t: f64) -> (f64, f64) {
        (1.0 + 0.5 * t.sin(), 0.5 * t.cos())
    }

    /// A stiff nonlinear problem with a known solution (Prothero and
    /// Robinson's, made nonlinear): y' = −L·(y² − φ²) + φ', y(0) = φ(0),
    /// whose solution is φ. Its Jacobian −2L·y changes with the state.
    /// The error at t = 2 in `steps` steps, with every value in units of
    /// `unit` (1e-9: the same system in nano-units).
    fn stiff_error(m: Integrator, stiffness: f64, steps: usize, unit: f64) -> f64 {
        let f = move |t: f64, y: &[f64], dy: &mut [f64]| {
            let (p, dp) = phi(t);
            let v = y[0] / unit;
            dy[0] = unit * (-stiffness * (v * v - p * p) + dp);
        };
        let mut y = [unit * phi(0.0).0];
        let dt = 2.0 / steps as f64;
        for i in 0..steps {
            m.advance(&f, i as f64 * dt, dt, &mut y).unwrap();
        }
        (y[0] / unit - phi(2.0).0).abs()
    }

    #[test]
    fn implicit_methods_keep_their_order_on_a_stiff_nonlinear_problem() {
        // Steps of 0.05 and 0.025 with L = 50: the explicit limit is
        // about 0.018 (RK4, at y = 1.5), so these are stiff steps.
        let be = |n| {
            stiff_error(
                Integrator::BackwardEuler {
                    substeps: 1,
                    newton: Newton::default(),
                },
                50.0,
                n,
                1.0,
            )
        };
        let tr = |n| {
            stiff_error(
                Integrator::TrBdf2 {
                    substeps: 1,
                    newton: Newton::default(),
                },
                50.0,
                n,
                1.0,
            )
        };
        let ratio = be(40) / be(80);
        assert!((1.7..2.3).contains(&ratio), "backward Euler ratio {ratio}");
        let ratio = tr(40) / tr(80);
        assert!((3.4..4.6).contains(&ratio), "TR-BDF2 ratio {ratio}");
        // Far stiffer (L = 1e6, steps 5000 times the explicit limit) both
        // stay on the solution.
        for m in [
            Integrator::BackwardEuler {
                substeps: 1,
                newton: Newton::default(),
            },
            Integrator::TrBdf2 {
                substeps: 1,
                newton: Newton::default(),
            },
        ] {
            let e = stiff_error(m, 1e6, 20, 1.0);
            assert!(e < 1e-5, "{m:?}: {e}");
        }
    }

    /// The same system in other units converges the same way: tolerances
    /// and the Jacobian's perturbations are relative to the state's
    /// size, not to 1. In nano-units a tolerance of 1e-10 on values near
    /// 1e-9 would accept a tenth of the state, and a perturbation of
    /// 1.5e-8 would be fifteen times it.
    #[test]
    fn implicit_methods_do_not_depend_on_the_units_of_the_state() {
        for m in [
            Integrator::BackwardEuler {
                substeps: 1,
                newton: Newton::default(),
            },
            Integrator::TrBdf2 {
                substeps: 1,
                newton: Newton::default(),
            },
        ] {
            let plain = stiff_error(m, 50.0, 40, 1.0);
            for unit in [1e-9, 1e-3, 1e6] {
                let scaled = stiff_error(m, 50.0, 40, unit);
                assert!(
                    (scaled - plain).abs() < 1e-7 * plain,
                    "{m:?} in units of {unit}: {scaled} against {plain}"
                );
            }
        }
    }

    /// Robertson's reactions, the standard stiff test: three states of
    /// very different sizes (y2 near 1e-5) and rates from 0.04 to 3e7.
    /// Against the reference solution at t = 40 (Hairer and Wanner,
    /// Solving Ordinary Differential Equations II).
    #[test]
    fn trbdf2_solves_robertsons_problem() {
        let f = |_t: f64, y: &[f64], dy: &mut [f64]| {
            dy[0] = -0.04 * y[0] + 1e4 * y[1] * y[2];
            dy[1] = 0.04 * y[0] - 1e4 * y[1] * y[2] - 3e7 * y[1] * y[1];
            dy[2] = 3e7 * y[1] * y[1];
        };
        let run = |steps: usize| {
            let mut y = [1.0, 0.0, 0.0];
            let dt = 40.0 / steps as f64;
            for i in 0..steps {
                Integrator::TrBdf2 {
                    substeps: 1,
                    newton: Newton::default(),
                }
                .advance(&f, i as f64 * dt, dt, &mut y)
                .unwrap();
            }
            y
        };
        let reference = [
            0.715_827_068_719_4,
            9.185_534_764_557e-6,
            0.284_163_745_745_8,
        ];
        let y = run(4000);
        for (v, r) in y.iter().zip(reference) {
            assert!((v - r).abs() < 2e-5 * r, "{y:?}");
        }
        // Mass is conserved to rounding.
        assert!((y.iter().sum::<f64>() - 1.0).abs() < 1e-12);
    }

    /// A Jacobian taken at the start of a step can be far from the one
    /// the solution needs (here hundreds of times too large once the state
    /// has fallen): Newton's method then creeps and, before, gave up. The
    /// stage now takes the Jacobian afresh where it has got to.
    #[test]
    fn a_stage_that_does_not_converge_is_retried_with_a_fresh_jacobian() {
        let f = |_t: f64, y: &[f64], dy: &mut [f64]| dy[0] = -1e3 * y[0].powi(3);
        for scheme in [
            |substeps| Integrator::BackwardEuler {
                substeps,
                newton: Newton::default(),
            },
            |substeps| Integrator::TrBdf2 {
                substeps,
                newton: Newton::default(),
            },
        ] {
            let mut together = [10.0];
            scheme(10).advance(&f, 0.0, 1.0, &mut together).unwrap();
            // The same steps, each with its own Jacobian.
            let mut apart = [10.0];
            for i in 0..10 {
                scheme(1)
                    .advance(&f, i as f64 * 0.1, 0.1, &mut apart)
                    .unwrap();
            }
            assert!((together[0] - apart[0]).abs() < 1e-8 * apart[0]);
        }
    }

    #[test]
    fn a_failed_step_leaves_the_state_as_it_was() {
        // Rates that are not numbers once the state has moved: the first
        // substeps succeed, a later one cannot.
        let f = |_t: f64, y: &[f64], dy: &mut [f64]| dy[0] = -(y[0] - 0.5).sqrt();
        for m in [
            Integrator::BackwardEuler {
                substeps: 8,
                newton: Newton::default(),
            },
            Integrator::TrBdf2 {
                substeps: 8,
                newton: Newton::default(),
            },
            Integrator::Dopri5 {
                rtol: 1e-8,
                atol: 1e-10,
            },
        ] {
            let mut y = [1.0];
            let e = m.advance(&f, 0.0, 4.0, &mut y).unwrap_err().to_string();
            assert_eq!(y, [1.0], "{m:?}");
            assert!(e.contains("not numbers"), "{m:?}: {e}");
        }
    }

    #[test]
    fn dopri5_shortens_a_step_whose_stages_are_not_numbers_and_gives_up_soon() {
        // y' = −√y from 1: (1 − t/2)². A first step of 1.5 has stages
        // below 0, where the rate is not a number; shorter steps do not.
        let calls = std::cell::Cell::new(0usize);
        let f = |_t: f64, y: &[f64], dy: &mut [f64]| {
            calls.set(calls.get() + 1);
            dy[0] = -y[0].sqrt();
        };
        let m = Integrator::Dopri5 {
            rtol: 1e-10,
            atol: 1e-12,
        };
        let mut y = [1.0];
        m.advance(&f, 0.0, 1.5, &mut y).unwrap();
        assert!((y[0] - 0.0625).abs() < 1e-8, "{y:?}");
        // Rates that are never numbers: an error after a few dozen
        // steps tried, not ten thousand.
        calls.set(0);
        let never = |_t: f64, _y: &[f64], dy: &mut [f64]| {
            calls.set(calls.get() + 1);
            dy[0] = f64::NAN;
        };
        let mut y = [1.0];
        let e = m.advance(&never, 0.0, 1.0, &mut y).unwrap_err().to_string();
        assert!(e.contains("not numbers"), "{e}");
        assert!(calls.get() < 400, "{} evaluations", calls.get());
        assert_eq!(y, [1.0]);
    }

    /// Van der Pol's oscillator (μ = 5), nonlinear, with fast and slow
    /// stretches, so steps are rejected and resized: a loose tolerance
    /// against a tight one over one long communication step.
    #[test]
    fn dopri5_meets_its_tolerance_on_a_nonlinear_problem() {
        let f = |_t: f64, y: &[f64], dy: &mut [f64]| {
            dy[0] = y[1];
            dy[1] = 5.0 * (1.0 - y[0] * y[0]) * y[1] - y[0];
        };
        let run = |rtol: f64| {
            let mut y = [2.0, 0.0];
            Integrator::Dopri5 {
                rtol,
                atol: rtol * 1e-2,
            }
            .advance(&f, 0.0, 20.0, &mut y)
            .unwrap();
            y
        };
        let (tight, loose) = (run(1e-13), run(1e-8));
        for (a, b) in tight.iter().zip(loose) {
            assert!(
                (a - b).abs() < 1e-5 * a.abs().max(1.0),
                "{tight:?} {loose:?}"
            );
        }
        // And against RK4 with very short steps.
        let mut y = [2.0, 0.0];
        Integrator::Rk4 { substeps: 200_000 }
            .advance(&f, 0.0, 20.0, &mut y)
            .unwrap();
        for (a, b) in tight.iter().zip(y) {
            assert!((a - b).abs() < 1e-8 * a.abs().max(1.0), "{tight:?} {y:?}");
        }
    }
}

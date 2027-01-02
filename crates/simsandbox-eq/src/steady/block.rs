//! Typed equations with the method `steady`: a block whose states are
//! where they come to rest (ADR 0127 point 4).
//!
//! It is like a formula: no states of its own, its outputs depending on
//! its inputs and parameters at the same instant. What moves is a block
//! within it ([`simsandbox_core::block::Steady::moving`]), which the
//! kernel joins with others like it into one system.

use super::{find, lost, pattern, Moving, Restless, Search, Stage};
use crate::implicit::{Jacobian, Structure};
use crate::integrators::Integrator;
use crate::newton::{Pattern, Residual};
use crate::ode::{OdeBlock, OdeSystem};
use crate::symbolic::EquationSet;
use simsandbox_core::block::{
    AccuracyClass, At, Block, BlockSpec, Causality, Changes, Derivatives, Equations, GeneratedCode,
    Lanes, MethodSpec, ParamRole, Pictures, SpeedClass, Steady, StepContext, StepIo, Stepped,
    TimeSemantics, Unknowns, LANES,
};
use simsandbox_core::fusion::GroupSystem;
use simsandbox_core::registry::{MethodOption, MethodSettings};
use simsandbox_core::{Result, SimError};
use std::cell::{OnceCell, RefCell};

/// The method's name in model files.
pub const STEADY: &str = "steady";
/// Its options.
pub const STEADY_OPTIONS: &[&str] = &["search", "from", "rtol", "jacobian"];
/// The last correction of each state beside its size, unless the option
/// `rtol` says otherwise.
const TOLERANCE: f64 = 1e-10;

/// A block of typed equations at rest.
pub struct SteadyBlock {
    /// The system that comes to rest.
    inner: OdeBlock,
    spec: BlockSpec,
    method: MethodSpec,
    search: Search,
    /// Every search starts from `x0`, not from the last solution.
    from_start: bool,
    /// The system's structure alone, and with those it is wired to.
    alone: OnceCell<Pattern>,
    joined: RefCell<Option<(usize, Pattern)>>,
    /// The last solution; empty before the first step.
    last: RefCell<Vec<f64>>,
    found: RefCell<Option<Found>>,
    failure: RefCell<Option<String>>,
}

/// The latest state found.
struct Found {
    /// What it was found for: the time if it matters, inputs, parameters.
    given: Vec<u64>,
    state: std::result::Result<Vec<f64>, String>,
}

/// What `method` chooses: the search, and whether each starts from `x0`.
fn options(method: &MethodSettings) -> Result<(Search, bool)> {
    let other = |k: &&String| !STEADY_OPTIONS.contains(&k.as_str());
    if let Some(k) = method.options.keys().find(other) {
        return Err(SimError::InvalidMethod(format!(
            "'{STEADY}' has no option '{k}' (it has {})",
            STEADY_OPTIONS.join(", ")
        )));
    }
    // Whether an option is the second of its two choices.
    let second = |key: &str, of: [&str; 2]| match method.options.get(key) {
        None => Ok(false),
        Some(MethodOption::Choice(c)) if of.contains(&c.as_str()) => Ok(c == of[1]),
        Some(v) => Err(SimError::InvalidMethod(format!(
            "{key} must be '{}' or '{}', got {v}",
            of[0], of[1]
        ))),
    };
    let rtol = match method.options.get("rtol") {
        None => TOLERANCE,
        Some(MethodOption::Number(v)) if *v > 0.0 && *v < 1.0 => *v,
        Some(v) => {
            return Err(SimError::InvalidMethod(format!(
                "rtol must be a number between 0 and 1, got {v}"
            )))
        }
    };
    let search = Search {
        nearest: second("search", ["settle", "nearest"])?,
        rtol,
        jacobian: Jacobian::of(method)?,
    };
    Ok((search, second("from", ["last", "x0"])?))
}

impl SteadyBlock {
    /// Where `set`, equations with `dx/dt` lines, comes to rest.
    pub fn new(mut set: EquationSet, method: &MethodSettings) -> Result<Self> {
        let (search, from_start) = options(method)?;
        if set.has_tables() {
            return Err(SimError::InvalidMethod(format!(
                "'{STEADY}' is not for equations with tables; run it with another method until \
                 it rests"
            )));
        }
        set.take_solver_options(method)?;
        let mut spec = OdeSystem::spec(&set).clone();
        spec.states.clear();
        spec.time = TimeSemantics::Stateless;
        let inputs: Vec<String> = spec.inputs().map(|p| p.name.clone()).collect();
        for p in &mut spec.ports {
            if p.causality == Causality::Output {
                p.state = None;
                p.feedthrough.clone_from(&inputs);
                p.param_feedthrough = None;
            }
        }
        if from_start {
            // It says how the search goes, at every instant, not where a
            // run starts.
            for p in spec.params.iter_mut().filter(|p| p.initial_condition()) {
                p.role = ParamRole::Numerics;
            }
        }
        let chosen = [
            search.nearest.then(|| "nearest".to_string()),
            from_start.then(|| "each time from x0".to_string()),
            (search.jacobian == Jacobian::Differences).then(|| "differences".to_string()),
            Some(format!("rtol={:e}", search.rtol)),
        ];
        let chosen: Vec<String> = chosen.into_iter().flatten().collect();
        Ok(Self {
            // (The integrator is never used: it does not step.)
            inner: OdeBlock::new(set, Integrator::Rk4 { substeps: 1 }),
            spec,
            method: MethodSpec::new(
                &format!("Steady state ({})", chosen.join(", ")),
                SpeedClass::Responsive,
                AccuracyClass::Quantitative,
            ),
            search,
            from_start,
            alone: OnceCell::new(),
            joined: RefCell::default(),
            last: RefCell::default(),
            found: RefCell::default(),
            failure: RefCell::default(),
        })
    }

    fn system(&self) -> &dyn OdeSystem {
        self.inner.system()
    }

    fn states(&self) -> usize {
        self.system().spec().states.len()
    }

    fn pattern(&self) -> &Pattern {
        self.alone.get_or_init(|| {
            let n = self.states();
            pattern(self.system().sparsity().unwrap_or_else(|| {
                // (Typed equations give theirs.)
                vec![(0..n).collect(); n]
            }))
        })
    }

    fn given(&self, t: f64, u: &[f64], p: &[f64]) -> Vec<u64> {
        let t = if self.spec.reads_t() { t } else { 0.0 };
        let all = std::iter::once(&t).chain(u).chain(p);
        all.map(|v| v.to_bits()).collect()
    }

    /// Use the system with time, inputs and parameters standing still.
    fn with<R>(&self, t: f64, u: &[f64], p: &[f64], f: impl FnOnce(&Moving<'_>) -> R) -> R {
        let sys = self.system();
        let rates = |x: &[f64], g: &mut [f64]| sys.rhs(t, x, u, p, g);
        let d = sys.as_derivatives();
        let along = |x: &[f64], by: &[Lanes], g: &mut [Lanes]| match d {
            Some(d) => {
                let by = Changes {
                    x: by,
                    ..Default::default()
                };
                d.rhs_along(At { t, x, u, p }, by, g);
                true
            }
            None => false,
        };
        f(&Moving {
            rates: &rates,
            along: d.is_some().then_some(&along as _),
        })
    }

    /// The state at rest for what is given, or why there is none.
    fn rest<R>(
        &self,
        (t, u, p): (f64, &[f64], &[f64]),
        then: impl FnOnce(std::result::Result<&[f64], &String>) -> R,
    ) -> R {
        let given = self.given(t, u, p);
        let same = |f: &Found| f.given == given;
        if !self.found.borrow().as_ref().is_some_and(same) {
            let mut x = vec![0.0; self.states()];
            self.start(p, &mut x);
            let done = self.with(t, u, p, |m| find(m, self.pattern(), self.search, &mut x));
            // (Unknowns of its own that were not found on the way are of no
            // matter where the search went on.)
            let unsolved = self.system().failure();
            let state = done.map(|()| x).map_err(|e| {
                let name = |i: usize| self.system().spec().states[i].clone();
                unsolved
                    .unwrap_or_else(|| format!("{}: {}", self.spec.name, self.says(t, &e, &name)))
            });
            *self.found.borrow_mut() = Some(Found { given, state });
        }
        let found = self.found.borrow();
        let state = &found.as_ref().expect("just searched").state;
        then(state.as_ref().map(Vec::as_slice))
    }

    /// Why nothing was found.
    fn says(&self, t: f64, why: &Restless, name: &dyn Fn(usize) -> String) -> String {
        const RUN: &str = "run it in time with another method to see what it does";
        match why {
            Restless::Lost(l, x) => {
                let i = l.unknown.unwrap_or(0);
                format!(
                    "no steady state found near the start at t = {t}: {}; the search ended at {} \
                     = {}",
                    lost(l.why),
                    name(i),
                    x[i]
                )
            }
            Restless::Moving { time, state } => format!(
                "does not come to rest at t = {t}: followed for {time:.3e} s, {} still moves (it \
                 may go round for ever, or settle very slowly); {RUN}",
                name(*state)
            ),
            Restless::Swings { state } => format!(
                "does not come to rest at t = {t}: {} goes on swinging; {RUN}, or find the state \
                 it swings about with \"search\": \"nearest\"",
                name(*state)
            ),
            Restless::Grows { time, state } => format!(
                "does not come to rest at t = {t}: {} grows without end, or the equations stop \
                 having a value, after {time:.3e} s; {RUN}",
                name(*state)
            ),
            Restless::NotANumber { state } => format!(
                "the rate of {} is not a number where the search starts at t = {t}",
                name(*state)
            ),
        }
    }

    fn checked(&self) -> Result<()> {
        self.failure().map_or(Ok(()), |e| Err(SimError::Block(e)))
    }
}

impl Block for SteadyBlock {
    fn spec(&self) -> &BlockSpec {
        &self.spec
    }

    fn method(&self) -> &MethodSpec {
        &self.method
    }

    fn init(&mut self, _: &[f64], _: &mut [f64]) -> Result<()> {
        self.system().start();
        self.last.borrow_mut().clear();
        *self.found.borrow_mut() = None;
        *self.failure.borrow_mut() = None;
        Ok(())
    }

    fn do_step(&mut self, ctx: StepContext, io: StepIo<'_>) -> Result<()> {
        self.compute_outputs(ctx.t + ctx.dt, io)
    }

    fn compute_outputs(&self, t: f64, io: StepIo<'_>) -> Result<()> {
        self.outputs(t, &[], io.inputs, io.params, io.outputs);
        self.checked()
    }

    fn as_equations(&self) -> Option<&dyn Equations> {
        Some(self)
    }

    fn as_steady(&self) -> Option<&dyn Steady> {
        Some(self)
    }

    fn as_unknowns(&self) -> Option<&dyn Unknowns> {
        Some(self)
    }

    fn as_stepped(&self) -> Option<&dyn Stepped> {
        self.system().as_stepped()
    }

    fn as_derivatives(&self) -> Option<&dyn Derivatives> {
        self.system().as_derivatives().is_some().then_some(self)
    }

    fn as_generated_code(&self) -> Option<&dyn GeneratedCode> {
        self.system().as_generated_code()
    }

    fn as_pictures(&self) -> Option<&dyn Pictures> {
        self.system().as_pictures()
    }
}

/// As a formula: no states, and outputs at once.
impl Equations for SteadyBlock {
    fn rhs(&self, _: f64, _: &[f64], _: &[f64], _: &[f64], _: &mut [f64]) {}

    fn outputs(&self, t: f64, _: &[f64], u: &[f64], p: &[f64], y: &mut [f64]) {
        self.rest((t, u, p), |found| match found {
            Ok(x) => self.system().outputs(t, x, u, p, y),
            Err(why) => {
                y.fill(f64::NAN);
                self.failure.borrow_mut().get_or_insert_with(|| why.clone());
            }
        });
    }

    fn failure(&self) -> Option<String> {
        self.failure
            .borrow_mut()
            .take()
            .or_else(|| self.system().failure())
    }
}

/// The last solution is that of the block's outputs, as for unknowns
/// (ADR 0127 point 2).
impl Unknowns for SteadyBlock {
    fn ports(&self) -> Vec<String> {
        if self.from_start {
            return Vec::new();
        }
        let of_states = self.system().spec().outputs().filter(|p| p.state.is_some());
        let mut names: Vec<String> = of_states.map(|p| p.name.clone()).collect();
        names.extend(self.system().as_unknowns().iter().flat_map(|u| u.ports()));
        names
    }

    fn start_from(&self, outputs: &[f64]) {
        if self.from_start {
            return;
        }
        let Some(x) = state_of(self.system().spec(), outputs) else {
            return;
        };
        let mut last = self.last.borrow_mut();
        let same =
            last.len() == x.len() && last.iter().zip(&x).all(|(a, b)| a.to_bits() == b.to_bits());
        if !same {
            *last = x;
            *self.found.borrow_mut() = None;
        }
        if let Some(u) = self.system().as_unknowns() {
            u.start_from(outputs);
        }
    }

    fn start_params(&self, outputs: &[f64]) -> Vec<(usize, f64)> {
        if self.from_start {
            return Vec::new();
        }
        let inner = self.system().spec();
        let mut all = self
            .system()
            .as_unknowns()
            .map_or_else(Vec::new, |u| u.start_params(outputs));
        let Some(x) = state_of(inner, outputs) else {
            return all;
        };
        for (s, v) in inner.states.iter().zip(x) {
            let named = format!("{s}0");
            let of =
                |p: &simsandbox_core::block::ParamSpec| p.initial_condition() && p.name == named;
            if let Some(i) = inner.params.iter().position(of) {
                if v.is_finite() {
                    all.push((i, v));
                }
            }
        }
        all
    }
}

/// The states, which are among the outputs.
fn state_of(spec: &BlockSpec, outputs: &[f64]) -> Option<Vec<f64>> {
    let mut x = vec![f64::NAN; spec.states.len()];
    let mut at = 0;
    for p in spec.outputs() {
        let n = p.shape.len();
        if let Some(s) = p.state {
            x.get_mut(s..s + n)?
                .copy_from_slice(outputs.get(at..at + n)?);
        }
        at += n;
    }
    Some(x)
}

impl Steady for SteadyBlock {
    fn moving(&self) -> &dyn Block {
        &self.inner
    }

    fn start(&self, p: &[f64], x: &mut [f64]) {
        let last = self.last.borrow();
        if last.len() == x.len() && last.iter().all(|v| v.is_finite()) {
            x.copy_from_slice(&last);
        } else {
            self.system().initial_state(p, x);
        }
    }

    fn settle(
        &self,
        system: &GroupSystem<'_>,
        name: &dyn Fn(usize) -> String,
        t: f64,
        x: &mut [f64],
    ) -> Result<()> {
        let n = x.len();
        let mut joined = self.joined.borrow_mut();
        if joined.as_ref().is_none_or(|(of, _)| *of != n) {
            *joined = Some((n, pattern(Structure::undeclared(system.rates, t, x))));
        }
        let (_, pattern) = joined.as_ref().expect("just put there");
        let rates = |x: &[f64], f: &mut [f64]| (system.rates)(t, x, f);
        let along = |x: &[f64], by: &[Lanes], f: &mut [Lanes]| match system.along {
            Some(along) => along(t, x, by, f),
            None => false,
        };
        let m = Moving {
            rates: &rates,
            along: system.along.is_some().then_some(&along as _),
        };
        find(&m, pattern, self.search, x)
            .map_err(|e| SimError::Block(format!("the model {}", self.says(t, &e, name))))
    }

    fn settled(&self, t: f64, u: &[f64], p: &[f64], x: &[f64]) {
        *self.found.borrow_mut() = Some(Found {
            given: self.given(t, u, p),
            state: Ok(x.to_vec()),
        });
    }
}

/// How the outputs change with inputs and parameters: where the system
/// comes to rest moves so that the rates stay 0. Not numbers where that
/// does not determine it (a total that stays as it was at the start).
impl Derivatives for SteadyBlock {
    fn rhs_along(&self, _: At<'_>, _: Changes<'_>, _: &mut [Lanes]) {}

    fn outputs_along(&self, at: At<'_>, by: Changes<'_>, y: &mut [Lanes]) {
        let sys = self.system();
        let Some(d) = sys.as_derivatives() else {
            return y.fill([f64::NAN; LANES]);
        };
        let At { t, u, p, .. } = at;
        self.rest((t, u, p), |found| {
            let Ok(x) = found else {
                return y.fill([f64::NAN; LANES]);
            };
            let n = x.len();
            let at = At { t, x, u, p };
            let given = Changes { x: &[], ..by };
            let mut f = vec![[0.0; LANES]; n];
            d.rhs_along(at, given, &mut f);
            if f.iter().any(|f| f.iter().any(|v| *v != 0.0)) {
                let solved = self.with(t, u, p, |m| {
                    let mut stage = Stage {
                        m,
                        pattern: self.pattern(),
                        jacobian: self.search.jacobian,
                        step: None,
                        f: vec![0.0; n],
                    };
                    self.pattern().at(&mut stage as &mut dyn Residual, x)
                });
                for l in 0..LANES {
                    let mut b: Vec<f64> = f.iter().map(|f| -f[l]).collect();
                    let fine = b.iter().all(|v| v.is_finite())
                        && solved
                            .as_ref()
                            .is_some_and(|s| self.pattern().solve(s, &mut b));
                    if !fine {
                        b.fill(f64::NAN);
                    }
                    f.iter_mut().zip(&b).for_each(|(f, b)| f[l] = *b);
                }
            }
            d.outputs_along(at, Changes { x: &f, ..by }, y);
        });
    }
}

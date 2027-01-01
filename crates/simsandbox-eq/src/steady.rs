//! Where a system comes to rest: `f(x) = 0` found by following its run
//! (ADR 0127 point 4).
//!
//! Newton's method goes to any solution near, often one the run would
//! leave, and forgets what the run keeps (a closed chain's total). The
//! search here takes the run itself, in backward Euler steps
//! `y = x + h·f(y)`:
//!
//! - **Each step stays true to the run** ([`TRUE_TO`]): its error is
//!   estimated from the change of the rates, and the next step is longer
//!   or shorter by it. A step that turns the rates round has passed over
//!   the place where they are 0 and is taken again, shorter: only what
//!   the run would not settle at does that to backward Euler.
//! - **As the run comes to rest its steps grow** without bound, until they
//!   are Newton's steps. Near the end Newton's method takes over, if it
//!   ends close by.
//! - **Where the equations do not determine the state** (a total that stays
//!   as it was at the start), Newton's method has no answer. The steps then
//!   end the search, each long beside the slowest change but not so long
//!   that rounding moves the total.
//!
//! Backward Euler damps what swings, so a system that swings for ever
//! would seem to come to rest: where the search ends is looked at
//! ([`Ends`]), and a start whose search ended at a state the run leaves is
//! followed again more closely.

use crate::implicit::{power_of_two, Jacobian};
use crate::newton::{solve, Failure, Lost, Pattern, Residual};
use simsandbox_core::block::{Lanes, LANES};

/// A step's estimated error, beside each state's size, for the first
/// search, and for those after it if it ends where the run would not stay.
const TRUE_TO: [f64; 3] = [0.1, 0.01, 0.001];
/// Steps at most of each.
const STEPS: [usize; 3] = [2_000, 4_000, 8_000];
/// A step is at most this many times the one before.
const GROWTH: f64 = 10.0;
/// How closely each step's equations are solved, with exact derivatives:
/// what the run keeps, a step then keeps whatever its tolerance. With
/// differences only as far as it is solved, so that it is solved fully.
/// Looser is hardly cheaper, and gets stuck just past a fold, where the
/// run lingers and then goes on: nearer to it than about the square of
/// this, as a part of the parameter's value (measured 2027-01-01).
const STEP_TOLERANCE: f64 = 1e-6;
/// Newton's method takes over when a step moves no state by more than
/// this, beside its size, and may itself move it by this much.
const NEAR: f64 = 1e-3;
/// A state smaller than this part of the largest it was is as good as 0.
const ZERO: f64 = 1e-18;
/// A rate within this many roundings of its terms is as good as 0.
const ROUNDING: f64 = 16.0 * f64::EPSILON;
/// Up to this many states, what becomes of the run at the end is looked at.
const LOOK_UP_TO: usize = 48;
/// A state is perturbed by about this part of its size for derivatives by
/// differences.
const PERTURBATION: f64 = 1.5e-8;

/// The rates at the instant asked about.
pub(crate) type Rates<'a> = dyn Fn(&[f64], &mut [f64]) + 'a;
/// Their changes with those of the states; false where they have none.
pub(crate) type Along<'a> = dyn Fn(&[f64], &[Lanes], &mut [Lanes]) -> bool + 'a;

/// A system as the search sees it: its rates, with time standing still.
pub(crate) struct Moving<'a> {
    pub rates: &'a Rates<'a>,
    pub along: Option<&'a Along<'a>>,
}

/// How to search (a method's options).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Search {
    /// Newton's method from the start, to the nearest solution, instead of
    /// following the run.
    pub nearest: bool,
    pub rtol: f64,
    pub jacobian: Jacobian,
}

/// Why no steady state was found.
#[derive(Debug)]
pub(crate) enum Restless {
    /// Newton's method alone (`nearest`) found none; where it ended.
    Lost(Lost, Vec<f64>),
    /// The run goes on moving: for how long it was followed, and the state
    /// that moved most.
    Moving { time: f64, state: usize },
    /// It swings about a state without coming to rest there.
    Swings { state: usize },
    /// It grows beyond all numbers, or meets values that are not numbers.
    Grows { time: f64, state: usize },
    /// The rates are not numbers at the start.
    NotANumber { state: usize },
}

/// `y - x = h·f(y)`, or `f(y) = 0` without a step, for Newton's method.
struct Stage<'a, 'b> {
    m: &'a Moving<'b>,
    pattern: &'a Pattern,
    jacobian: Jacobian,
    /// The state the step starts from, and how long it is.
    step: Option<(&'a [f64], f64)>,
    /// The rates at the point last evaluated.
    f: Vec<f64>,
}

impl Residual for Stage<'_, '_> {
    fn values(&mut self, y: &[f64], g: &mut [f64], size: &mut [f64]) {
        (self.m.rates)(y, &mut self.f);
        for i in 0..y.len() {
            (g[i], size[i]) = match self.step {
                Some((x, h)) => {
                    let moved = h * self.f[i];
                    (y[i] - x[i] - moved, x[i].abs().max(moved.abs()))
                }
                None => (self.f[i], 0.0),
            };
        }
    }

    fn jacobian(&mut self, y: &[f64], put: &mut dyn FnMut(usize, usize, f64)) {
        let (p, step) = (self.pattern, self.step.map(|s| s.1));
        derivatives(self.m, p, self.jacobian, y, &mut |j, i, v| {
            let v = match step {
                Some(h) => f64::from(u8::from(i == j)) - h * v,
                None => v,
            };
            put(j, i, v);
        });
    }
}

/// The rates' derivatives at `x`: `put(j, i, v)` for rate `i` and state
/// `j`, for every pair of the pattern.
fn derivatives(
    m: &Moving<'_>,
    pattern: &Pattern,
    jacobian: Jacobian,
    x: &[f64],
    put: &mut dyn FnMut(usize, usize, f64),
) {
    let n = x.len();
    let colours = pattern.colours();
    let largest = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    let floor = if largest > 0.0 { largest } else { 1.0 };
    let mut differences = Vec::new();
    match m.along {
        Some(along) if jacobian == Jacobian::Exact => {
            // Small, for parts of the system that can only take a step.
            let small: Vec<f64> = x
                .iter()
                .map(|v| power_of_two(PERTURBATION * if *v == 0.0 { floor } else { v.abs() }))
                .collect();
            let mut by = vec![[0.0; LANES]; n];
            let mut change = vec![[0.0; LANES]; n];
            for (c, together) in colours.chunks(LANES).enumerate() {
                by.fill([0.0; LANES]);
                for (l, colour) in together.iter().enumerate() {
                    colour.iter().for_each(|&j| by[j][l] = small[j]);
                }
                let given = along(x, &by, &mut change);
                for (l, colour) in together.iter().enumerate() {
                    let finite =
                        |j: usize| pattern.equations_of(j).all(|i| change[i][l].is_finite());
                    if !(given && colour.iter().all(|&j| finite(j))) {
                        differences.push(c * LANES + l);
                        continue;
                    }
                    for &j in colour {
                        pattern
                            .equations_of(j)
                            .for_each(|i| put(j, i, change[i][l] / small[j]));
                    }
                }
            }
        }
        _ => differences.extend(0..colours.len()),
    }
    if differences.is_empty() {
        return;
    }
    let (mut f0, mut f1) = (vec![0.0; n], vec![0.0; n]);
    let mut moved = x.to_vec();
    (m.rates)(x, &mut f0);
    for c in differences {
        for &j in &colours[c] {
            let of = if x[j] == 0.0 { floor } else { x[j].abs() };
            moved[j] = x[j] + PERTURBATION * of;
        }
        (m.rates)(&moved, &mut f1);
        for &j in &colours[c] {
            let by = moved[j] - x[j];
            pattern
                .equations_of(j)
                .for_each(|i| put(j, i, (f1[i] - f0[i]) / by));
            moved[j] = x[j];
        }
    }
}

/// What becomes of a run near a state where the rates are 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ends {
    /// It stays, or is left to the search that found it (too many states
    /// to look).
    Stays,
    /// It leaves.
    Leaves,
    /// It swings about the state, ever as wide or wider.
    Swings,
}

/// The pattern of a system whose rate `i` reads the states `deps[i]`: with
/// every state in its own equation, as a step's has.
pub(crate) fn pattern(mut deps: Vec<Vec<usize>>) -> Pattern {
    for (i, d) in deps.iter_mut().enumerate() {
        d.push(i);
        d.sort_unstable();
        d.dedup();
    }
    Pattern::new(&deps).unwrap_or_else(|_| unreachable!("each state is in its own equation"))
}

/// The steady state the search finds from `x`, left in it.
pub(crate) fn find(
    m: &Moving<'_>,
    pattern: &Pattern,
    search: Search,
    x: &mut [f64],
) -> Result<(), Restless> {
    let mut f = vec![0.0; x.len()];
    (m.rates)(x, &mut f);
    if let Some(state) = f.iter().position(|v| !v.is_finite()) {
        return Err(Restless::NotANumber { state });
    }
    if search.nearest {
        let mut stage = Stage {
            m,
            pattern,
            jacobian: search.jacobian,
            step: None,
            f,
        };
        return match solve(pattern, &mut stage, x, search.rtol) {
            Ok(_) => Ok(()),
            Err(lost) => Err(Restless::Lost(lost, x.to_vec())),
        };
    }
    // At rest already: the run stays, whatever a push would do.
    if f.iter().all(|v| *v == 0.0) {
        return Ok(());
    }
    // So it does where it is as near as a search comes: a solution given
    // as the start is the solution, bit for bit.
    let mut here = Stage {
        m,
        pattern,
        jacobian: search.jacobian,
        step: None,
        f: vec![0.0; x.len()],
    };
    if let Some(solved) = pattern.at(&mut here, x) {
        let mut off = f.clone();
        let near = |(d, v): (&f64, &f64)| d.abs() <= search.rtol * v.abs();
        if pattern.solve(&solved, &mut off) && off.iter().zip(x.iter()).all(near) {
            return Ok(());
        }
    }
    let start = x.to_vec();
    let mut found = None;
    for (k, (&close, &steps)) in TRUE_TO.iter().zip(&STEPS).enumerate() {
        x.copy_from_slice(&start);
        let last = k + 1 == TRUE_TO.len();
        match follow(m, pattern, search, (close, steps), x) {
            Ok(()) => match ends(m, pattern, search.jacobian, x) {
                Ends::Stays => return Ok(()),
                // Followed closely, and there all the same: the start lies
                // on the way to it.
                Ends::Leaves if last => return Ok(()),
                Ends::Swings if last => {
                    return Err(Restless::Swings {
                        state: most(x, &start),
                    })
                }
                at => found = Some(at),
            },
            // Followed closely it swings on, where it seemed to rest.
            Err(Restless::Moving { state, .. }) if found == Some(Ends::Swings) => {
                return Err(Restless::Swings { state })
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!("the last search returns")
}

/// The state that differs most between `a` and `b`, beside its size.
fn most(a: &[f64], b: &[f64]) -> usize {
    let far = |i: usize| {
        let size = a[i].abs().max(b[i].abs());
        if size > 0.0 {
            (a[i] - b[i]).abs() / size
        } else {
            0.0
        }
    };
    (0..a.len()).fold(0, |w, i| if far(i) > far(w) { i } else { w })
}

/// Follow the run from `x` until it rests.
fn follow(
    m: &Moving<'_>,
    pattern: &Pattern,
    search: Search,
    (close, steps): (f64, usize),
    x: &mut [f64],
) -> Result<(), Restless> {
    let n = x.len();
    let (mut f, mut g) = (vec![0.0; n], vec![0.0; n]);
    (m.rates)(x, &mut f);
    let mut largest: Vec<f64> = x.iter().map(|v| v.abs()).collect();
    let mut terms = rounding(m, pattern, search.jacobian, x, &f);
    // The first step moves no state by more than a part of its size; one
    // that starts at 0 by a part of its rate's own time, if it has one.
    let mut h = first(x, &f, &terms);
    let mut time = 0.0;
    let mut y = x.to_vec();
    // How far the last step moved each state, and the length beyond which
    // Newton's method is asked again.
    let mut before: Option<Vec<f64>> = None;
    let mut ask = 0.0;
    let exact = m.along.is_some() && search.jacobian == Jacobian::Exact;
    let tolerance = if exact { STEP_TOLERANCE } else { search.rtol };
    // The sizes half way, to tell growth from motion.
    let mut half = largest.clone();
    for step in 0..steps {
        if step == steps / 2 {
            half.copy_from_slice(&largest);
        }
        y.copy_from_slice(x);
        let mut stage = Stage {
            m,
            pattern,
            jacobian: search.jacobian,
            step: Some((x, h)),
            f: vec![0.0; n],
        };
        let solved = match solve(pattern, &mut stage, &mut y, tolerance) {
            Ok(s) => s,
            Err(lost) => {
                h *= 0.25;
                // No step is short enough.
                if h <= f64::EPSILON * time || h < 1e-290 {
                    let state = lost.unknown.unwrap_or_else(|| most(&y, x));
                    return Err(Restless::Grows { time, state });
                }
                continue;
            }
        };
        (m.rates)(&y, &mut g);
        if !g.iter().all(|v| v.is_finite()) {
            h *= 0.25;
            continue;
        }
        let size = |i: usize| largest[i].max(y[i].abs());
        let noise = |i: usize| ROUNDING * terms[i];
        // The step's error: what the rates' change over it leaves out.
        let mut error: Vec<f64> = (0..n).map(|i| 0.5 * h * (g[i] - f[i])).collect();
        pattern.solve(&solved, &mut error);
        let mut worst = 0.0f64;
        for i in 0..n {
            // A state that was 0 until now has no size to be true to yet.
            let part = if largest[i] == 0.0 { 1.0 } else { close };
            let allowed = part * size(i) + h * noise(i);
            if allowed > 0.0 {
                worst = worst.max(error[i].abs() / allowed);
            }
        }
        // Turned round: beside the sizes, the rates point back.
        let (mut same, mut there) = (0.0, 0.0);
        for i in 0..n {
            if size(i) > 0.0 && f[i].abs().max(g[i].abs()) > noise(i) {
                same += f[i] / size(i) * (g[i] / size(i));
                there += (f[i] / size(i)).powi(2);
            }
        }
        let turned = same < -1e-3 * there;
        if worst > 2.0 || turned {
            h *= if turned {
                0.25
            } else {
                (0.8 / worst.sqrt()).clamp(0.1, 0.7)
            };
            continue;
        }
        // The step is taken.
        time += h;
        let moved: Vec<f64> = (0..n).map(|i| (y[i] - x[i]).abs()).collect();
        x.copy_from_slice(&y);
        f.copy_from_slice(&g);
        for (l, v) in largest.iter_mut().zip(x.iter()) {
            *l = l.max(v.abs());
        }
        if !x.iter().all(|v| v.is_finite() && v.abs() < 1e250) {
            let state = (0..n).fold(0, |w, i| if moved[i] > moved[w] { i } else { w });
            return Err(Restless::Grows { time, state });
        }
        let still = (0..n).all(|i| moved[i] <= NEAR * largest[i]);
        if still {
            terms = rounding(m, pattern, search.jacobian, x, &f);
        }
        if still && h >= ask {
            let mut end = x.to_vec();
            let mut rest = Stage {
                m,
                pattern,
                jacobian: search.jacobian,
                step: None,
                f: vec![0.0; n],
            };
            let met = solve(pattern, &mut rest, &mut end, search.rtol).is_ok();
            if met && (0..n).all(|i| (end[i] - x[i]).abs() <= NEAR * largest[i]) {
                x.copy_from_slice(&end);
                return Ok(());
            }
            ask = 100.0 * h;
        }
        // At rest by the steps alone: what is left to go, from how much
        // less each moves, is within the tolerance.
        if let Some(before) = &before {
            let rests = (0..n).all(|i| {
                let least = search.rtol * x[i].abs().max(ZERO * largest[i]);
                let slows = moved[i] < 0.5 * before[i];
                moved[i] <= least
                    && (slows || moved[i] <= h * ROUNDING * terms[i] || moved[i] <= 1e-3 * least)
            });
            if rests {
                return Ok(());
            }
        }
        before = Some(moved);
        let grow = if worst > 0.0 {
            0.8 / worst.sqrt()
        } else {
            GROWTH
        };
        let mut next = h * grow.clamp(0.2, GROWTH);
        // Not so long that the rounding of the rates adds up, where nothing
        // in the equations takes it back.
        for sign in [1.0, -1.0] {
            let of = |i: usize| if i.is_multiple_of(2) { 1.0 } else { sign };
            let mut drift: Vec<f64> = (0..n)
                .map(|i| of(i) * h * f64::EPSILON * terms[i])
                .collect();
            pattern.solve(&solved, &mut drift);
            for i in 0..n {
                let allowed = 0.1 * search.rtol * largest[i];
                if allowed > 0.0 && drift[i].abs() > 0.0 {
                    next = next.min(h * (allowed / drift[i].abs()).max(0.1));
                }
            }
        }
        h = next;
    }
    let grown = |i: &usize| largest[*i] > 1e3 * half[*i];
    if let Some(state) = (0..n).find(grown) {
        return Err(Restless::Grows { time, state });
    }
    let state = before.map_or(0, |b| {
        let part = |i: usize| b[i] / largest[i].max(f64::MIN_POSITIVE);
        (0..n).fold(0, |w, i| if part(i) > part(w) { i } else { w })
    });
    Err(Restless::Moving { time, state })
}

/// The size of each rate's terms at `x`: what its rounding is a part of.
fn rounding(m: &Moving<'_>, p: &Pattern, jacobian: Jacobian, x: &[f64], f: &[f64]) -> Vec<f64> {
    let mut terms: Vec<f64> = f.iter().map(|v| v.abs()).collect();
    derivatives(m, p, jacobian, x, &mut |j, i, v| {
        let t = (v * x[j]).abs();
        if t.is_finite() {
            terms[i] += t;
        }
    });
    terms
}

/// How long the first step is.
fn first(x: &[f64], f: &[f64], terms: &[f64]) -> f64 {
    let of = |i: usize| (f[i] != 0.0 && x[i] != 0.0).then(|| 0.1 * (x[i] / f[i]).abs());
    let least = (0..x.len()).filter_map(of).fold(f64::INFINITY, f64::min);
    if least.is_finite() {
        return least;
    }
    // All that moves starts at 0: a small part of a unit of time, by what
    // the rates say of it.
    let largest = x.iter().fold(0.0f64, |a, v| a.max(v.abs()));
    let fastest = f.iter().chain(terms).fold(0.0f64, |a, v| a.max(v.abs()));
    if largest > 0.0 && fastest > 0.0 {
        1e-3 * largest / fastest
    } else {
        1e-3
    }
}

/// What a run near `x` does, by the eigenvalues of the rates' derivatives.
fn ends(m: &Moving<'_>, pattern: &Pattern, jacobian: Jacobian, x: &[f64]) -> Ends {
    let n = x.len();
    if n > LOOK_UP_TO {
        return Ends::Stays;
    }
    let mut a = faer::Mat::<f64>::zeros(n, n);
    derivatives(m, pattern, jacobian, x, &mut |j, i, v| a[(i, j)] = v);
    // In sizes of the states, so that units do not matter.
    let size = |i: usize| if x[i] == 0.0 { 1.0 } else { x[i].abs() };
    for j in 0..n {
        for i in 0..n {
            a[(i, j)] *= size(j) / size(i);
            if !a[(i, j)].is_finite() {
                return Ends::Stays;
            }
        }
    }
    let values = a.eigenvalues();
    simsandbox_compiled::vector_state::clear_upper();
    let Ok(values) = values else {
        return Ends::Stays;
    };
    let fastest = values.iter().fold(0.0f64, |s, v| s.max(v.norm()));
    // What an eigenvalue of 0 can come out as, two of them meeting.
    let zero = 1e-7 * fastest;
    // Without closing in, or ever wider.
    let swings = |re: f64, im: f64| im.abs() > zero && re > -1e-6 * im.abs();
    if values.iter().any(|v| swings(v.re, v.im)) {
        return Ends::Swings;
    }
    match values.iter().any(|v| v.re > zero) {
        true => Ends::Leaves,
        false => Ends::Stays,
    }
}

/// What to say of a failure of Newton's method alone.
pub(crate) fn lost(why: Failure) -> &'static str {
    match why {
        Failure::NotConverged => "Newton's method came no closer",
        Failure::Singular => {
            "the rates being 0 does not determine it (singular), such as where a total stays as \
             it was at the start; \"search\": \"settle\" keeps what the run keeps"
        }
        Failure::NotANumber => "the rates are not numbers there",
    }
}

mod block;
pub use block::{SteadyBlock, STEADY, STEADY_OPTIONS};

#[cfg(test)]
mod tests;

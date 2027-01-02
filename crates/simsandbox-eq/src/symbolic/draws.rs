//! Random numbers and the step's length in typed equations (ADR 0128):
//! `uniform(sheep)`, `normal(sheep)` and `dt`. Each draw as written
//! becomes a quantity of its own, under a name no one can write, so the
//! phases after this one see only a name with its axes. Its values are
//! filled in with the inputs, for the step told
//! ([`simsandbox_core::block::Stepped`]).

use super::functions::Fail;
use super::shapes::Shapes;
use super::{Axis, EquationSet};
use simsandbox_core::block::{StepContext, Stepped};
use simsandbox_core::random::{stream, Draws};
use simsandbox_expr::{Ast, DRAWS};
use std::cell::Cell;

/// A draw as written: a number for each cell of `axes`.
pub(super) struct DrawDecl {
    /// Its quantity's name.
    pub(super) name: String,
    /// The line it is in, by what the line gives.
    line: String,
    pub(super) axes: Vec<usize>,
    /// `normal`, else `uniform`.
    pub(super) normal: bool,
    /// What it is for, among its block's draws at one step for one row:
    /// the line it is in and its place there, so that another line's
    /// editing leaves it as it was.
    pub(super) purpose: u64,
}

/// Whether the call `name(args)` is a draw: `normal(f, k, x, y)`, with a
/// number second, is a side's normal.
pub(super) fn is_draw(name: &str, args: &[Ast]) -> bool {
    DRAWS.contains(&name) && !(name == "normal" && matches!(args.get(1), Some(Ast::Num(_))))
}

/// The first draw in `ast`, by its column.
fn first(ast: &Ast) -> Option<usize> {
    match ast {
        Ast::Num(_) | Ast::Name(..) => None,
        Ast::Neg(a) => first(a),
        Ast::Bin(_, a, b) => first(a).or_else(|| first(b)),
        Ast::Apply(n, args, col) if is_draw(n, args) => Some(*col),
        Ast::Call(_, args) | Ast::Apply(_, args, _) => args.iter().find_map(first),
    }
}

/// `ast` stands where nothing is drawn, for the reason `why`.
pub(super) fn refuse(ast: &Ast, why: &str) -> Result<(), Fail> {
    match first(ast) {
        Some(col) => Err((col, why.to_string())),
        None => Ok(()),
    }
}

/// Name the draws of `ast`, an expression of the line `line`: each call
/// becomes its quantity's name, listed in `draws` and, with its axes, in
/// `shapes`.
pub(super) fn name(
    ast: &mut Ast,
    line: &str,
    grid: &[Axis],
    draws: &mut Vec<DrawDecl>,
    shapes: &mut Shapes,
) -> Result<(), Fail> {
    match ast {
        Ast::Num(_) | Ast::Name(..) => {}
        Ast::Neg(a) => name(a, line, grid, draws, shapes)?,
        Ast::Bin(_, a, b) => {
            name(a, line, grid, draws, shapes)?;
            name(b, line, grid, draws, shapes)?;
        }
        Ast::Apply(n, args, col) if is_draw(n, args) => {
            let axes = axes(n, args, grid).map_err(|m| (*col, m))?;
            let place = draws.iter().filter(|d| d.line == line).count();
            let over: Vec<&str> = axes.iter().map(|&a| grid[a].name.as_str()).collect();
            let quantity = format!("{n}({}), {} in {line}", over.join(", "), place + 1);
            if !axes.is_empty() {
                shapes.insert(quantity.clone(), axes.clone());
            }
            draws.push(DrawDecl {
                name: quantity.clone(),
                line: line.to_string(),
                axes,
                normal: n == "normal",
                purpose: stream(place as u64, line),
            });
            *ast = Ast::Name(quantity, *col);
        }
        Ast::Call(_, args) | Ast::Apply(_, args, _) => {
            for a in args {
                name(a, line, grid, draws, shapes)?;
            }
        }
    }
    Ok(())
}

/// The axes a draw names, in grid order.
fn axes(name: &str, args: &[Ast], grid: &[Axis]) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    for a in args {
        let axis = match a {
            Ast::Name(n, _) => grid.iter().position(|g| &g.name == n),
            _ => None,
        };
        match axis {
            Some(i) if !out.contains(&i) => out.push(i),
            _ => {
                return Err(format!(
                    "'{name}' takes what it gives a number for each of: a table ({name}(sheep)), \
                     a grid's axes ({name}(x, y)), or nothing for one number ({name}())"
                ))
            }
        }
    }
    if out.len() > 1 && out.iter().any(|&i| grid[i].table.is_some()) {
        return Err(format!(
            "'{name}' gives a number for each row of one table or for each cell of a grid, not of both"
        ));
    }
    out.sort_unstable();
    Ok(out)
}

/// A draw as the block makes it.
pub(super) struct DrawRun {
    /// Its registers.
    pub(super) at: usize,
    pub(super) len: usize,
    /// Where its rows' ids are; a grid's cells count from 0.
    pub(super) ids: Option<usize>,
    pub(super) normal: bool,
    pub(super) purpose: u64,
    /// Which programs read it, by their place in `EquationSet::scratch`.
    pub(super) used: [bool; 4],
}

/// What a block's equations take from the step they are evaluated for.
pub(super) struct PerStep {
    /// The register of `dt`, if read.
    pub(super) dt: Option<usize>,
    pub(super) draws: Vec<DrawRun>,
    /// How many registers these are, after the inputs'.
    pub(super) len: usize,
    /// The step evaluations are for.
    pub(super) now: Cell<StepContext>,
}

impl PerStep {
    /// Before any step is told.
    pub(super) const UNTOLD: StepContext = StepContext {
        t: 0.0,
        dt: f64::NAN,
        step: 0,
        seed: 0,
    };

    /// Whether the equations read any of it.
    pub(super) fn any(&self) -> bool {
        self.len > 0
    }

    /// Put what program `which` reads in the registers `v`, which hold the
    /// rows' ids.
    pub(super) fn fill(&self, which: usize, v: &mut [f64]) {
        let now = self.now.get();
        if let Some(at) = self.dt {
            v[at] = now.dt;
        }
        for d in self.draws.iter().filter(|d| d.used[which]) {
            for k in 0..d.len {
                let id = d.ids.map_or(k as u64, |at| v[at + k] as u64);
                let place = Draws::new(now.seed, now.step, id);
                v[d.at + k] = match d.normal {
                    true => place.normal(d.purpose),
                    false => place.unit(d.purpose),
                };
            }
        }
    }
}

impl EquationSet {
    /// The step its evaluations are for, set to `now`: the one it was.
    pub(super) fn at_step(&self, now: StepContext) -> StepContext {
        self.per_step.now.replace(now)
    }

    /// The step its evaluations are for.
    pub(super) fn step(&self) -> StepContext {
        self.per_step.now.get()
    }

    /// For a block taking the step `ctx`, having been told the one after:
    /// that one, evaluations being for `ctx` from now on.
    pub(super) fn take_step(&self, ctx: StepContext) -> StepContext {
        let told = self.at_step(ctx);
        if told.step > ctx.step {
            return told;
        }
        // Stepped without being told (a block on its own, in a test).
        StepContext {
            t: ctx.t + ctx.dt,
            step: ctx.step + 1,
            ..ctx
        }
    }

    pub(super) fn stepped(&self) -> Option<&dyn Stepped> {
        self.per_step.any().then_some(self as _)
    }
}

impl Stepped for EquationSet {
    fn before(&self, next: StepContext) {
        self.at_step(next);
    }

    fn reads_dt(&self) -> bool {
        self.per_step.dt.is_some()
    }

    fn draws(&self) -> bool {
        !self.per_step.draws.is_empty()
    }
}

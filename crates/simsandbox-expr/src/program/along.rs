//! A program's exact derivatives (ADR 0127 point 5): every instruction
//! run with the change of each of its registers beside the value, to
//! first order ("forward mode"). Given small changes of the registers the
//! caller fills, it gives the changes of those the program computes, for
//! [`LANES`] sets of changes at once.
//!
//! Where a derivative jumps (`abs` at 0, `max` of equal values) a change
//! gives what moving that way gives, as a small step would. Comparisons,
//! `sign`, `floor`, `ceil` and places do not change. Where there is no
//! finite derivative (`sqrt` at 0), or none is worked out ([`ArrayOp::Rcond`]),
//! the change is infinite or not a number, and the caller falls back on a
//! small step.
//!
//! [`ArrayOp::Rcond`]: crate::ArrayOp::Rcond

use super::{
    along_rest, ghost, reduce, scalar_regs, solve_into, walk_places, ArrIns, EdgeAt, EdgeValue,
    Ins, Program, Reduce, Src,
};
use crate::{Func, Op};
use simsandbox_core::block::{Lanes, LANES};

const ZERO: Lanes = [0.0; LANES];

/// What to run of a [`Program`] to have its derivatives with respect to
/// the registers it was made for ([`Program::along`]).
#[derive(Debug, Clone, PartialEq)]
pub struct Tangents {
    /// For each instruction, whether its result changes with those.
    active: Vec<bool>,
    /// For each instruction whose result does not, whether its registers
    /// may hold the changes of another's, to set to 0.
    clear: Vec<bool>,
}

fn is_zero(a: &Lanes) -> bool {
    a.iter().all(|v| *v == 0.0)
}

/// `c·a`, 0 where `a` is, though `c` be infinite.
#[inline]
fn scale(c: f64, a: &Lanes) -> Lanes {
    if c.is_finite() {
        a.map(|v| c * v)
    } else {
        a.map(|v| if v == 0.0 { 0.0 } else { c * v })
    }
}

/// `c·a + d·b`, as [`scale`].
#[inline]
fn blend(c: f64, a: &Lanes, d: f64, b: &Lanes) -> Lanes {
    if c.is_finite() && d.is_finite() {
        std::array::from_fn(|l| c * a[l] + d * b[l])
    } else {
        let (x, y) = (scale(c, a), scale(d, b));
        std::array::from_fn(|l| x[l] + y[l])
    }
}

fn add(a: &Lanes, b: &Lanes) -> Lanes {
    std::array::from_fn(|l| a[l] + b[l])
}

/// `a^b` and its change.
fn pow(a: f64, b: f64, da: &Lanes, db: &Lanes) -> (f64, Lanes) {
    let v = a.powf(b);
    let c = if b == 0.0 || is_zero(da) {
        0.0
    } else if b == 1.0 {
        1.0
    } else if b == 2.0 {
        2.0 * a
    } else {
        b * a.powf(b - 1.0)
    };
    let d = if is_zero(db) || (v == 0.0 && b > 0.0) {
        0.0
    } else {
        v * a.ln()
    };
    (v, blend(c, da, d, db))
}

fn bin(op: Op, a: f64, b: f64, da: &Lanes, db: &Lanes) -> (f64, Lanes) {
    match op {
        Op::Add => (a + b, add(da, db)),
        Op::Sub => (a - b, std::array::from_fn(|l| da[l] - db[l])),
        Op::Mul => (a * b, blend(b, da, a, db)),
        Op::Div => {
            let v = a / b;
            (v, blend(1.0 / b, da, -v / b, db))
        }
        Op::Pow => pow(a, b, da, db),
        op => (op.apply(a, b), ZERO),
    }
}

/// A function of one value and its change.
fn call1(f: Func, a: f64, da: &Lanes) -> (f64, Lanes) {
    let v = f.apply(a, 0.0);
    let c = match f {
        Func::Abs if a == 0.0 => return (v, da.map(f64::abs)),
        Func::Abs => a.signum(),
        Func::Sin => a.cos(),
        Func::Cos => -a.sin(),
        Func::Tan => 1.0 + v * v,
        Func::Asin => 1.0 / (1.0 - a * a).sqrt(),
        Func::Acos => -1.0 / (1.0 - a * a).sqrt(),
        Func::Atan => 1.0 / (1.0 + a * a),
        Func::Sinh => a.cosh(),
        Func::Cosh => a.sinh(),
        // 1 − v² would round to 0 long before the derivative is.
        Func::Tanh => 1.0 / (a.cosh() * a.cosh()),
        Func::Exp => v,
        Func::Ln => 1.0 / a,
        Func::Log10 => 1.0 / (a * std::f64::consts::LN_10),
        Func::Sqrt => 0.5 / v,
        Func::Sign | Func::Floor | Func::Ceil => 0.0,
        Func::Atan2 | Func::Min | Func::Max | Func::Pow | Func::Mod => {
            unreachable!("a function of two values")
        }
    };
    (v, scale(c, da))
}

fn call2(f: Func, a: f64, b: f64, da: &Lanes, db: &Lanes) -> (f64, Lanes) {
    match f {
        Func::Pow => pow(a, b, da, db),
        Func::Atan2 => {
            let r2 = a * a + b * b;
            (a.atan2(b), blend(b / r2, da, -a / r2, db))
        }
        // a less a whole number of b's, which stays as it is.
        Func::Mod => {
            let v = f.apply(a, b);
            (v, blend(1.0, da, -((a - v) / b).round(), db))
        }
        Func::Min | Func::Max => {
            let v = f.apply(a, b);
            let d = if a == b {
                std::array::from_fn(|l| f.apply(da[l], db[l]))
            } else if v == a {
                *da
            } else {
                *db
            };
            (v, d)
        }
        // Written with a second value nobody reads.
        f => call1(f, a, da),
    }
}

/// A reduction and its change, the cells given with theirs.
fn reduced(op: Reduce, cells: &[f64], d: &[Lanes]) -> (f64, Lanes) {
    let v = reduce(op, cells);
    let total = || d.iter().fold(ZERO, |s, x| add(&s, x));
    let c = match op {
        Reduce::Sum => total(),
        Reduce::Mean => total().map(|x| x / cells.len() as f64),
        Reduce::Min | Reduce::Max => {
            // Among the cells that hold it, the one that moves furthest.
            let pick = |a: f64, b: f64| {
                if op == Reduce::Min {
                    a.min(b)
                } else {
                    a.max(b)
                }
            };
            let mut at = cells.iter().zip(d).filter(|(c, _)| **c == v);
            let first = at.next().map_or(ZERO, |(_, x)| *x);
            at.fold(first, |s, (_, x)| std::array::from_fn(|l| pick(s[l], x[l])))
        }
        Reduce::ArgMin | Reduce::ArgMax => ZERO,
    };
    (v, c)
}

/// An edge and its change, read.
fn edge(e: EdgeAt, r: &[f64], d: &[Lanes]) -> (EdgeValue, Lanes) {
    match e {
        EdgeAt::Value(v) => (EdgeValue::Value(r[v]), d[v]),
        EdgeAt::Gradient(Some(g)) => (EdgeValue::Gradient(r[g]), d[g]),
        EdgeAt::Gradient(None) => (EdgeValue::Gradient(0.0), ZERO),
        EdgeAt::Periodic => (EdgeValue::Periodic, ZERO),
    }
}

impl Src {
    fn place(self, k: usize) -> usize {
        if self.array {
            self.at + k
        } else {
            self.at
        }
    }
}

/// Cell by cell, a function of one or two operands.
fn cells(
    (r, d): (&mut [f64], &mut [Lanes]),
    to: usize,
    (a, b): (Src, Src),
    n: usize,
    f: impl Fn(f64, f64, &Lanes, &Lanes) -> (f64, Lanes),
) {
    for k in 0..n {
        let (i, j) = (a.place(k), b.place(k));
        (r[to + k], d[to + k]) = f(r[i], r[j], &d[i], &d[j]);
    }
}

impl ArrIns {
    /// Whether its result can change with what it reads.
    fn changes(&self) -> bool {
        match self {
            ArrIns::Bin { op, .. } => !op.compares(),
            ArrIns::Call1 { f, .. } => changes(*f),
            ArrIns::Reduce { op, .. } | ArrIns::Along { op, .. } => {
                !matches!(op, Reduce::ArgMin | Reduce::ArgMax)
            }
            _ => true,
        }
    }

    /// As [`ArrIns::run`], with the changes `d` beside the registers `r`.
    fn run_along(&self, r: &mut [f64], dr: &mut [Lanes]) {
        match *self {
            ArrIns::Copy { d, a, n } => cells((r, dr), d, (a, a), n, |x, _, dx, _| (x, *dx)),
            ArrIns::Neg { d, a, n } => {
                cells((r, dr), d, (a, a), n, |x, _, dx, _| (-x, dx.map(|v| -v)))
            }
            // One loop per operation, so each is a plain pass.
            ArrIns::Bin { op, d, a, b, n } => match op {
                Op::Add => cells((r, dr), d, (a, b), n, |x, y, p, q| bin(Op::Add, x, y, p, q)),
                Op::Sub => cells((r, dr), d, (a, b), n, |x, y, p, q| bin(Op::Sub, x, y, p, q)),
                Op::Mul => cells((r, dr), d, (a, b), n, |x, y, p, q| bin(Op::Mul, x, y, p, q)),
                Op::Div => cells((r, dr), d, (a, b), n, |x, y, p, q| bin(Op::Div, x, y, p, q)),
                op => cells((r, dr), d, (a, b), n, |x, y, p, q| bin(op, x, y, p, q)),
            },
            ArrIns::Call1 { f, d, a, n } => {
                cells((r, dr), d, (a, a), n, |x, _, dx, _| call1(f, x, dx))
            }
            ArrIns::Call2 { f, d, a, b, n } => {
                cells((r, dr), d, (a, b), n, |x, y, p, q| call2(f, x, y, p, q))
            }
            ArrIns::Axis { d, lo, h, n, line } => {
                let (at, step) = (dr[lo], dr[h]);
                self.run(r);
                for k in 0..n {
                    let j = (k / line.stride) % line.count;
                    dr[d + k] = blend(1.0, &at, j as f64 + 0.5, &step);
                }
            }
            ArrIns::Stencil {
                second,
                d,
                a,
                h: at_h,
                n,
                line,
                edges,
            } => {
                let (h, dh) = (r[at_h], dr[at_h]);
                let [(low, dlow), (high, dhigh)] = edges.map(|e| edge(e, r, dr));
                // The change beyond an end cell changing by `end`, its
                // line's far end by `far`.
                let beyond = |e: EdgeValue, de: &Lanes, end: &Lanes, far: &Lanes| match e {
                    EdgeValue::Value(_) => blend(2.0, de, -1.0, end),
                    EdgeValue::Gradient(g) => add(end, &blend(h, de, g, &dh)),
                    EdgeValue::Periodic => *far,
                };
                let inv = if second {
                    1.0 / (h * h)
                } else {
                    1.0 / (2.0 * h)
                };
                let (s, c) = (line.stride, line.count);
                let mut out = vec![ZERO; n];
                for l in 0..n / c {
                    let base = (l / s) * s * c + l % s;
                    let at = |j: usize| a + base + j * s;
                    let (first, last) = (at(0), at(c - 1));
                    let before = beyond(low, &dlow, &dr[first], &dr[last]);
                    let after = beyond(high, &dhigh, &dr[last], &dr[first]);
                    for j in 0..c {
                        let below = if j == 0 { &before } else { &dr[at(j - 1)] };
                        let above = if j + 1 == c { &after } else { &dr[at(j + 1)] };
                        let here = &dr[at(j)];
                        out[base + j * s] = if second {
                            std::array::from_fn(|l| (below[l] - 2.0 * here[l] + above[l]) * inv)
                        } else {
                            std::array::from_fn(|l| (above[l] - below[l]) * inv)
                        };
                    }
                    if !is_zero(&dh) {
                        // The spacing changes too: 1/h² by −2/h³, 1/(2h)
                        // by −1/(2h²).
                        let before = ghost(low, r[first], r[last], h);
                        let after = ghost(high, r[last], r[first], h);
                        for j in 0..c {
                            let below = if j == 0 { before } else { r[at(j - 1)] };
                            let above = if j + 1 == c { after } else { r[at(j + 1)] };
                            let by = if second {
                                (below - 2.0 * r[at(j)] + above) * -2.0 * inv / h
                            } else {
                                (above - below) * -inv / h
                            };
                            let o = &mut out[base + j * s];
                            *o = blend(1.0, o, by, &dh);
                        }
                    }
                }
                self.run(r);
                dr[d..d + n].copy_from_slice(&out);
            }
            ArrIns::Shift {
                up,
                d,
                a,
                h: at_h,
                n,
                line,
                edges,
            } => {
                let (h, dh) = (r[at_h], dr[at_h]);
                let (e, de) = edge(edges[usize::from(up)], r, dr);
                let (s, c) = (line.stride, line.count);
                let mut out = vec![ZERO; n];
                for l in 0..n / c {
                    let base = (l / s) * s * c + l % s;
                    let at = |j: usize| a + base + j * s;
                    let (end, far) = if up { (c - 1, 0) } else { (0, c - 1) };
                    for j in 0..c {
                        out[base + j * s] = if j != end {
                            dr[at(if up { j + 1 } else { j - 1 })]
                        } else {
                            match e {
                                EdgeValue::Value(_) => de,
                                EdgeValue::Gradient(g) => add(&dr[at(end)], &blend(h, &de, g, &dh)),
                                EdgeValue::Periodic => dr[at(far)],
                            }
                        };
                    }
                }
                self.run(r);
                dr[d..d + n].copy_from_slice(&out);
            }
            ArrIns::Reduce { op, d, a, n } => {
                (r[d], dr[d]) = reduced(op, &r[a..a + n], &dr[a..a + n]);
            }
            ArrIns::Gather {
                d,
                a,
                rank,
                ref dims,
                ref strides,
                ..
            } => {
                let mut k = 0;
                walk_places(rank, dims, strides, |at| {
                    r[d + k] = r[a + at];
                    dr[d + k] = dr[a + at];
                    k += 1;
                });
            }
            ArrIns::Rcond {
                d,
                a,
                n,
                rows,
                cols,
            } => {
                // Not worked out: where the matrix changes, not a number.
                let changed: Lanes = std::array::from_fn(|l| {
                    let still =
                        (0..n * n).all(|k| dr[a + (k / n) * rows + (k % n) * cols][l] == 0.0);
                    if still {
                        0.0
                    } else {
                        f64::NAN
                    }
                });
                self.run(r);
                dr[d] = changed;
            }
            ArrIns::Solve {
                d,
                a,
                b,
                n,
                rows,
                cols,
            } => {
                // a·x = b changes by a·dx = db − da·x.
                let at = |k: usize| a + (k / n) * rows + (k % n) * cols;
                let m: Vec<f64> = (0..n * n).map(|k| r[at(k)]).collect();
                let dm: Vec<Lanes> = (0..n * n).map(|k| dr[at(k)]).collect();
                let db = dr[b..b + n].to_vec();
                self.run(r);
                let x = r[d..d + n].to_vec();
                let mut dx = vec![0.0; n];
                for l in 0..LANES {
                    let mut right: Vec<f64> = (0..n)
                        .map(|i| db[i][l] - (0..n).map(|j| dm[i * n + j][l] * x[j]).sum::<f64>())
                        .collect();
                    if right.iter().all(|v| *v == 0.0) {
                        dx.fill(0.0);
                    } else {
                        solve_into(n, &mut m.clone(), &mut right, &mut dx);
                    }
                    for (k, v) in dx.iter().enumerate() {
                        dr[d + k][l] = *v;
                    }
                }
            }
            ArrIns::Along {
                op,
                d,
                a,
                rank,
                ref dims,
                axis,
                ..
            } => {
                let (rest, rest_strides, m) = along_rest(rank, dims, axis);
                let stride: usize = dims[..axis].iter().product();
                let (mut line, mut dline) = (Vec::new(), Vec::new());
                let mut k = 0;
                walk_places(m, &rest, &rest_strides, |base| {
                    line.clear();
                    dline.clear();
                    for j in 0..dims[axis] {
                        line.push(r[a + base + j * stride]);
                        dline.push(dr[a + base + j * stride]);
                    }
                    (r[d + k], dr[d + k]) = reduced(op, &line, &dline);
                    k += 1;
                });
            }
            ArrIns::Pick { d, a, n, i } => {
                let p = r[i].round();
                let change = if p >= 0.0 && p < n as f64 {
                    dr[a + p as usize]
                } else {
                    ZERO
                };
                self.run(r);
                dr[d] = change;
            }
            ArrIns::Take { d, a, n, i, m } => {
                let out: Vec<Lanes> = (0..m)
                    .map(|k| {
                        let p = r[i + k].round();
                        if p >= 0.0 && p < n as f64 {
                            dr[a + p as usize]
                        } else {
                            ZERO
                        }
                    })
                    .collect();
                self.run(r);
                dr[d..d + m].copy_from_slice(&out);
            }
            ArrIns::Scatter { d, a, al, i, m, n } => {
                let mut sums = vec![ZERO; n];
                for k in 0..m {
                    let p = r[i + k].round();
                    if p >= 0.0 && p < n as f64 {
                        let s = &mut sums[p as usize];
                        *s = add(s, &dr[a + if al > 1 { k } else { 0 }]);
                    }
                }
                self.run(r);
                dr[d..d + n].copy_from_slice(&sums);
            }
        }
    }
}

/// Whether a function changes with its argument, but where it jumps.
fn changes(f: Func) -> bool {
    !matches!(f, Func::Sign | Func::Floor | Func::Ceil)
}

impl Program {
    /// What to run for its derivatives with respect to the registers
    /// `from`: the instructions whose results depend on them carry their
    /// change along, the others only run.
    pub fn along(&self, from: std::ops::Range<usize>) -> Tangents {
        // Which registers hold a change after each instruction.
        let mut moving = vec![false; self.template.len()];
        moving[from].fill(true);
        let mut active = Vec::with_capacity(self.code.len());
        let mut writes = Vec::with_capacity(self.code.len());
        for &ins in &self.code {
            let ((to, n), reads, may) = match ins {
                Ins::Arr(k) => {
                    let ins = &self.arrays[k as usize];
                    let all = ins.touches();
                    (all[0], all[1..].to_vec(), ins.changes())
                }
                ins => {
                    let (to, reads) = scalar_regs(ins).expect("a scalar instruction");
                    let may = match ins {
                        Ins::Cmp(..) => false,
                        Ins::Call1(f, ..) => changes(f),
                        _ => true,
                    };
                    ((to, 1), reads.into_iter().map(|r| (r, 1)).collect(), may)
                }
            };
            let on = may
                && reads
                    .iter()
                    .any(|&(a, m)| moving[a..a + m].iter().any(|x| *x));
            moving[to..to + n].fill(on);
            active.push(on);
            writes.push((to, n));
        }
        // Registers some instruction leaves a change in, in this run or
        // the one before it on the same buffer.
        let mut held = vec![false; self.template.len()];
        for (&(to, n), on) in writes.iter().zip(&active) {
            if *on {
                held[to..to + n].fill(true);
            }
        }
        let clear = writes
            .iter()
            .zip(&active)
            .map(|(&(to, n), on)| !on && held[to..to + n].iter().any(|x| *x))
            .collect();
        Tangents { active, clear }
    }

    /// A buffer of changes for [`Program::run_along`], all 0.
    pub fn changes(&self) -> Vec<Lanes> {
        vec![ZERO; self.template.len()]
    }

    /// Run every step on `r` as [`Program::run`], on one core and
    /// interpreted (the same bits), with the changes `d` of its registers:
    /// the caller puts in those of the registers `along` was made for, and
    /// reads those of the results.
    pub fn run_along(&self, along: &Tangents, r: &mut [f64], d: &mut [Lanes]) {
        for (k, &ins) in self.code.iter().enumerate() {
            if along.active[k] {
                self.one_along(ins, r, d);
                continue;
            }
            self.one(ins, r);
            if along.clear[k] {
                match ins {
                    Ins::Arr(k) => {
                        let (to, n) = self.arrays[k as usize].touches()[0];
                        d[to..to + n].fill(ZERO);
                    }
                    ins => d[scalar_regs(ins).expect("a scalar instruction").0] = ZERO,
                }
            }
        }
    }

    fn one_along(&self, ins: Ins, r: &mut [f64], d: &mut [Lanes]) {
        let u = |x: u32| x as usize;
        let (to, (v, c)) = match ins {
            Ins::Arr(k) => return self.arrays[k as usize].run_along(r, d),
            Ins::Copy(t, a) => (t, (r[u(a)], d[u(a)])),
            Ins::Neg(t, a) => (t, (-r[u(a)], d[u(a)].map(|v| -v))),
            Ins::Sqr(t, a) => {
                let x = r[u(a)];
                (t, (x * x, scale(2.0 * x, &d[u(a)])))
            }
            Ins::Call1(f, t, a) => (t, call1(f, r[u(a)], &d[u(a)])),
            Ins::Call2(f, t, a, b) => (t, call2(f, r[u(a)], r[u(b)], &d[u(a)], &d[u(b)])),
            Ins::Add(t, a, b)
            | Ins::Sub(t, a, b)
            | Ins::Mul(t, a, b)
            | Ins::Div(t, a, b)
            | Ins::Pow(t, a, b)
            | Ins::Cmp(_, t, a, b) => {
                let op = match ins {
                    Ins::Add(..) => Op::Add,
                    Ins::Sub(..) => Op::Sub,
                    Ins::Mul(..) => Op::Mul,
                    Ins::Div(..) => Op::Div,
                    Ins::Pow(..) => Op::Pow,
                    Ins::Cmp(op, ..) => op,
                    _ => unreachable!("matched above"),
                };
                (t, bin(op, r[u(a)], r[u(b)], &d[u(a)], &d[u(b)]))
            }
        };
        r[u(to)] = v;
        d[u(to)] = c;
    }
}

#[cfg(test)]
mod tests {
    use super::super::Span;
    use super::*;
    use crate::{Along as Axiswise, ArrayOp, Edge, Expr, Line};

    fn var(i: usize) -> Expr {
        Expr::Var(i)
    }
    fn op(op: Op, a: Expr, b: Expr) -> Expr {
        Expr::Bin(op, Box::new(a), Box::new(b))
    }
    fn call(f: Func, args: Vec<Expr>) -> Expr {
        Expr::Call(f, args)
    }
    fn arr(op: ArrayOp, args: Vec<Expr>) -> Expr {
        Expr::Array(op, args)
    }

    /// The variables of every case: 0 the spacing, 1 an edge's value, 2 a
    /// scalar, 3 an array of 6 cells (2 by 3), 4 a matrix (2 by 2, in 4
    /// cells), 5 a vector of 2, 6 places; then the results: 7 a scalar, 8
    /// of 6 cells, 9 of 2, 10 of 3.
    const LENS: [usize; 11] = [1, 1, 1, 6, 4, 2, 3, 1, 6, 2, 3];
    const INPUTS: usize = 18;

    fn spans() -> Vec<Span> {
        let mut at = 0;
        LENS.map(|len| {
            at += len;
            Span { at: at - len, len }
        })
        .to_vec()
    }

    /// `e` into the variable `to`: its changes with every input against
    /// differences at two steps, whose agreement says how near they are.
    fn check(name: &str, to: usize, e: &Expr) {
        let spans = spans();
        let size: usize = LENS.iter().sum();
        let p = Program::with_layout(&spans, size, &[(to, e)]);
        let mut r = p.registers();
        r[..INPUTS].copy_from_slice(&[
            0.5, 1.3, 0.7, 0.31, 1.2, -0.4, 0.9, 2.1, 0.55, 3.0, 1.0, 0.5, 2.0, 1.5, -0.25, 1.0,
            0.0, 1.0,
        ]);
        // Places do not change.
        let inputs = spans[6].at;
        let tangents = p.along(0..inputs);
        let mut d = p.changes();
        let run = |r: &[f64]| {
            let mut r = r.to_vec();
            p.run(&mut r);
            r[spans[to].at..spans[to].at + spans[to].len].to_vec()
        };
        let value = run(&r);
        // Twice on the same buffers, so nothing left from the first tells.
        for first in (0..inputs).step_by(LANES).chain((0..inputs).step_by(LANES)) {
            for (j, d) in d[..inputs].iter_mut().enumerate() {
                *d = std::array::from_fn(|l| if j == first + l { 1.0 } else { 0.0 });
            }
            let mut r1 = r.clone();
            p.run_along(&tangents, &mut r1, &mut d);
            let bits = |v: &[f64]| v.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            let out = spans[to].at..spans[to].at + spans[to].len;
            assert_eq!(
                bits(&r1[out.clone()]),
                bits(&value),
                "{name}: the same values"
            );
            for l in 0..LANES.min(inputs - first) {
                let by = |h: f64| {
                    let mut up = r.clone();
                    up[first + l] += h;
                    let mut down = r.clone();
                    down[first + l] -= h;
                    let (up, down) = (run(&up), run(&down));
                    up.iter()
                        .zip(&down)
                        .map(|(a, b)| (a - b) / (2.0 * h))
                        .collect::<Vec<_>>()
                };
                let near = by(1e-5);
                for (k, c) in d[out.clone()].iter().enumerate() {
                    assert!(
                        (c[l] - near[k]).abs() < 1e-7 * (1.0 + near[k].abs()),
                        "{name}: result {k} by input {}: {} against {}",
                        first + l,
                        c[l],
                        near[k]
                    );
                }
            }
        }
    }

    /// Every operation and function, of scalars and of arrays, against
    /// central differences.
    #[test]
    fn every_instruction_gives_its_derivative() {
        for (name, o) in [
            ("+", Op::Add),
            ("-", Op::Sub),
            ("*", Op::Mul),
            ("/", Op::Div),
            ("<", Op::Lt),
            (">=", Op::Ge),
        ] {
            check(name, 7, &op(o, var(1), var(2)));
            check(name, 8, &op(o, var(3), var(2)));
            check(name, 8, &op(o, var(2), var(3)));
            check(name, 8, &op(o, var(3), var(3)));
        }
        let positive = || call(Func::Abs, vec![var(3)]);
        check("^", 7, &op(Op::Pow, var(1), var(2)));
        check("^", 8, &op(Op::Pow, positive(), var(2)));
        check("^", 8, &op(Op::Pow, var(1), var(3)));
        for k in [0.0, 1.0, 2.0, 3.0, -1.0] {
            check("^k", 7, &op(Op::Pow, var(1), Expr::Num(k)));
            check("^k", 8, &op(Op::Pow, var(3), Expr::Num(k)));
        }
        check("neg", 7, &Expr::Neg(Box::new(var(1))));
        check("neg", 8, &Expr::Neg(Box::new(var(3))));
        check("copy", 8, &var(1));
        for (name, f) in Func::ALL {
            match f {
                // Off its jumps, one of which is where 2.1 is three times 0.7.
                Func::Mod => {
                    let off = |v| op(Op::Add, var(v), Expr::Num(0.05));
                    check(name, 7, &call(*f, vec![off(1), var(2)]));
                    check(name, 8, &call(*f, vec![off(3), var(2)]));
                    check(name, 8, &call(*f, vec![off(1), positive()]));
                }
                Func::Atan2 | Func::Min | Func::Max | Func::Pow => {
                    check(name, 7, &call(*f, vec![var(1), var(2)]));
                    check(name, 8, &call(*f, vec![positive(), var(2)]));
                }
                // Within (-1, 1) and above 0.
                Func::Asin | Func::Acos => check(name, 7, &call(*f, vec![var(2)])),
                _ => {
                    check(name, 7, &call(*f, vec![var(1)]));
                    check(name, 8, &call(*f, vec![positive()]));
                }
            }
        }
    }

    #[test]
    fn every_operation_on_arrays_gives_its_derivative() {
        let x = Line {
            stride: 1,
            count: 2,
        };
        let y = Line {
            stride: 2,
            count: 3,
        };
        for edges in [
            [Edge::Value(1), Edge::Gradient(Some(1))],
            [Edge::Gradient(None), Edge::Value(2)],
            [Edge::Periodic; 2],
        ] {
            for line in [x, y] {
                let args = || vec![var(3), var(0)];
                check("second", 8, &arr(ArrayOp::Second { line, edges }, args()));
                check("first", 8, &arr(ArrayOp::First { line, edges }, args()));
                for up in [false, true] {
                    check("shift", 8, &arr(ArrayOp::Shift { line, edges, up }, args()));
                }
            }
        }
        check(
            "axis",
            8,
            &arr(ArrayOp::Axis { line: y, cells: 6 }, vec![var(1), var(0)]),
        );
        for o in [
            ArrayOp::Sum,
            ArrayOp::Mean,
            ArrayOp::MinOf,
            ArrayOp::MaxOf,
            ArrayOp::ArgMinOf,
            ArrayOp::ArgMaxOf,
            ArrayOp::At(4),
        ] {
            check("reduce", 7, &arr(o, vec![var(3)]));
        }
        let mut dims = [1; crate::MAX_AXES];
        (dims[0], dims[1]) = (2, 3);
        for of in [
            Axiswise::Sum,
            Axiswise::Mean,
            Axiswise::MinOf,
            Axiswise::ArgMaxOf,
        ] {
            for (axis, to) in [(0, 10), (1, 9)] {
                let o = ArrayOp::Along {
                    of,
                    rank: 2,
                    dims,
                    axis,
                };
                check("along", to, &arr(o, vec![var(3)]));
            }
        }
        check("take", 10, &arr(ArrayOp::Take, vec![var(5), var(6)]));
        check(
            "scatter",
            9,
            &arr(
                ArrayOp::Scatter { cells: 2 },
                vec![arr(ArrayOp::Take, vec![var(3), var(6)]), var(6)],
            ),
        );
        let solve = ArrayOp::Solve {
            n: 2,
            rows: 1,
            cols: 2,
        };
        check("solve", 9, &arr(solve, vec![var(4), var(5)]));
    }

    /// At a jump of the derivative: what moving that way gives. Where
    /// there is none: infinite, for what moves, and 0 for what does not.
    #[test]
    fn where_a_derivative_jumps_or_is_none() {
        let along = |e: &Expr, a: f64, b: f64| {
            let p = Program::new(3, &[(2, e)]);
            let mut r = p.registers();
            (r[0], r[1]) = (a, b);
            let mut d = p.changes();
            d[0] = [1.0, -1.0, 0.0, 0.0];
            d[1] = [0.0, 0.0, 1.0, 0.0];
            p.run_along(&p.along(0..2), &mut r, &mut d);
            d[2]
        };
        let f = |f: Func, args: Vec<Expr>| call(f, args);
        assert_eq!(
            along(&f(Func::Abs, vec![var(0)]), 0.0, 0.0),
            [1.0, 1.0, 0.0, 0.0]
        );
        let max = f(Func::Max, vec![var(1), var(0)]);
        assert_eq!(along(&max, 2.0, 2.0), [1.0, 0.0, 1.0, 0.0]);
        let root = f(Func::Sqrt, vec![var(0)]);
        let d = along(&root, 0.0, 0.0);
        assert!(d[0].is_infinite() && d[2] == 0.0 && d[3] == 0.0, "{d:?}");
        // x^2 and x^y at 0.
        let square = op(Op::Pow, var(0), var(1));
        assert_eq!(along(&square, 0.0, 2.0), [0.0; 4]);
    }
}

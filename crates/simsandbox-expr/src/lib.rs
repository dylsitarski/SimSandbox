//! # simsandbox-expr
//!
//! A small expression language for typed equations and, later, derived
//! signals (ADR 0017). No dependencies.
//!
//! ```text
//! sigma*(y - x)     x*(rho - z) - y     -g/L*sin(theta)     2^-k
//! ```
//!
//! - Numbers (`3`, `0.5`, `1e-3`), names (`x`, `rho`, `theta_1`), `+ - * / ^`
//!   (`^` is right-associative and binds tighter than a leading minus, so
//!   `-x^2` is `-(x^2)`), parentheses, and the functions in [`Func`].
//! - `pi` is the constant π.
//! - [`parse`] gives an [`Ast`] that still uses names; [`Ast::resolve`] maps
//!   names to slots in a value buffer and gives an [`Expr`] that evaluates
//!   quickly. Errors carry a 1-based column.

mod cells;
pub mod program;
pub mod units;

pub use cells::{Arg, EdgeView, OpKind, OpView, Outside, PhaseKernel, PhaseView};
pub use program::Program;

use std::fmt;

/// A parse or name-resolution error at a 1-based character column.
#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub column: usize,
    pub message: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "column {}: {}", self.column, self.message)
    }
}

impl std::error::Error for Error {}

fn err<T>(column: usize, message: impl Into<String>) -> Result<T, Error> {
    Err(Error {
        column,
        message: message.into(),
    })
}

/// Binary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    /// Comparisons (ADR 0070): 1 if they hold, else 0 (NaN never holds).
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    /// `a op b`.
    pub fn apply(self, a: f64, b: f64) -> f64 {
        match self {
            Op::Add => a + b,
            Op::Sub => a - b,
            Op::Mul => a * b,
            Op::Div => a / b,
            Op::Pow => a.powf(b),
            Op::Lt => f64::from(u8::from(a < b)),
            Op::Le => f64::from(u8::from(a <= b)),
            Op::Gt => f64::from(u8::from(a > b)),
            Op::Ge => f64::from(u8::from(a >= b)),
        }
    }

    /// Whether it compares, giving 1 or 0.
    pub fn compares(self) -> bool {
        matches!(self, Op::Lt | Op::Le | Op::Gt | Op::Ge)
    }
}

/// Built-in functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Func {
    Sin,
    Cos,
    Tan,
    Asin,
    Acos,
    Atan,
    Atan2,
    Sinh,
    Cosh,
    Tanh,
    Exp,
    Ln,
    Log10,
    Sqrt,
    Abs,
    Sign,
    Floor,
    Ceil,
    Min,
    Max,
    Pow,
    Mod,
}

impl Func {
    /// Function names as written, with their functions.
    pub const ALL: &'static [(&'static str, Func)] = &[
        ("sin", Func::Sin),
        ("cos", Func::Cos),
        ("tan", Func::Tan),
        ("asin", Func::Asin),
        ("acos", Func::Acos),
        ("atan", Func::Atan),
        ("atan2", Func::Atan2),
        ("sinh", Func::Sinh),
        ("cosh", Func::Cosh),
        ("tanh", Func::Tanh),
        ("exp", Func::Exp),
        ("ln", Func::Ln),
        ("log", Func::Ln),
        ("log10", Func::Log10),
        ("sqrt", Func::Sqrt),
        ("abs", Func::Abs),
        ("sign", Func::Sign),
        ("floor", Func::Floor),
        ("ceil", Func::Ceil),
        ("min", Func::Min),
        ("max", Func::Max),
        ("pow", Func::Pow),
        ("mod", Func::Mod),
    ];

    pub fn by_name(name: &str) -> Option<Func> {
        Self::ALL.iter().find(|(n, _)| *n == name).map(|(_, f)| *f)
    }

    pub fn arity(self) -> usize {
        match self {
            Func::Atan2 | Func::Min | Func::Max | Func::Pow | Func::Mod => 2,
            _ => 1,
        }
    }

    /// The function of `a` (and `b`, for those of two arguments).
    pub fn apply(self, a: f64, b: f64) -> f64 {
        match self {
            Func::Sin => a.sin(),
            Func::Cos => a.cos(),
            Func::Tan => a.tan(),
            Func::Asin => a.asin(),
            Func::Acos => a.acos(),
            Func::Atan => a.atan(),
            Func::Atan2 => a.atan2(b),
            Func::Sinh => a.sinh(),
            Func::Cosh => a.cosh(),
            Func::Tanh => a.tanh(),
            Func::Exp => a.exp(),
            Func::Ln => a.ln(),
            Func::Log10 => a.log10(),
            Func::Sqrt => a.sqrt(),
            Func::Abs => a.abs(),
            Func::Sign => {
                if a > 0.0 {
                    1.0
                } else if a < 0.0 {
                    -1.0
                } else {
                    0.0
                }
            }
            Func::Floor => a.floor(),
            Func::Ceil => a.ceil(),
            Func::Min => a.min(b),
            Func::Max => a.max(b),
            Func::Pow => a.powf(b),
            Func::Mod => modulo(a, b),
        }
    }
}

/// What is left of `a` after whole times `b`: from 0 up to, never at,
/// `|b|`, for a negative `a` too.
pub fn modulo(a: f64, b: f64) -> f64 {
    let (r, b) = (a % b, b.abs());
    let r = if r < 0.0 { r + b } else { r };
    // Just below 0 rounds to the whole of b, which is where 0 is; and a
    // plain 0, whatever sign the remainder had.
    if r == b || r == 0.0 {
        0.0
    } else {
        r
    }
}

/// Names that cannot be used for variables: `pi` and the function names.
pub fn is_reserved(name: &str) -> bool {
    name == "pi" || Func::by_name(name).is_some()
}

/// Operations on arrays (ADR 0060), written like functions: stencils,
/// reductions, one element, an axis's spacing, relabelling and a linear
/// solve. A derivative along an axis is `dd` and the axis name (`ddx`),
/// or `dd(T, x)`. Only typed equations with a grid give them a meaning
/// ([`Ast::resolve_with`]).
pub const ARRAY_OPS: &[&str] = &[
    "lap", "sum", "mean", "minof", "maxof", "argminof", "argmaxof", "at", "spacing", "prev",
    "next", "on", "solve", "rcond", "id", "rows", "of", "dd", "from_end", "to_end", "corner",
    "centre", "measure", "normal", "inner", "outer", "across", "boundary", "outflow", "uniform",
];

/// Those that draw random numbers (ADR 0128), `uniform(sheep)`,
/// `uniform()`; `normal(f, k, x, y)` is a side's normal.
pub const DRAWS: &[&str] = &["uniform", "normal"];

/// The most axes an array or an intermediate value has (ADR 0080).
pub const MAX_AXES: usize = 8;

/// A reduction along one axis (ADR 0080).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Along {
    Sum,
    Mean,
    MinOf,
    MaxOf,
    /// The place along the axis of the least or greatest value.
    ArgMinOf,
    ArgMaxOf,
}

/// Whether `name(...)` is an array operation: one of [`ARRAY_OPS`] or
/// `dd` followed by a name.
pub fn is_array_op(name: &str) -> bool {
    ARRAY_OPS.contains(&name)
        || name
            .strip_prefix("dd")
            .is_some_and(|a| a.starts_with(|c: char| c.is_alphabetic() || c == '_'))
}

/// How a stencil finds the values beyond an end of a grid (ADR 0060).
/// Registers are variables of the program.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Edge {
    /// Held at a value (Dirichlet), at the face of the end cell.
    Value(usize),
    /// The outward derivative (Neumann); `None` is 0 (insulated).
    Gradient(Option<usize>),
    /// The far end continues the near one.
    Periodic,
}

/// How one axis runs through the cells of a grid stored row by row
/// (x fastest): cell `k` lies at place `(k / stride) % count` along it.
/// The x axis of an `nx` by `ny` grid is `{stride: 1, count: nx}`, its y
/// axis `{stride: nx, count: ny}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub stride: usize,
    pub count: usize,
}

impl Line {
    /// A line of `count` cells, the only axis of its grid.
    pub fn along(count: usize) -> Self {
        Self { stride: 1, count }
    }
}

/// An array operation in an [`Expr`], resolved by typed equations.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ArrayOp {
    /// The cell centres along an axis, for each of `cells` cells;
    /// arguments the axis's low end and spacing.
    Axis {
        line: Line,
        cells: usize,
    },
    /// The second derivative along an axis (central differences);
    /// arguments the array and the spacing; edges at the low and high
    /// ends. The Laplacian is their sum over the axes.
    Second {
        line: Line,
        edges: [Edge; 2],
    },
    /// The first derivative along an axis (central differences);
    /// arguments as for `Second`.
    First {
        line: Line,
        edges: [Edge; 2],
    },
    /// The neighbour along an axis (ADR 0069): the cell before (`up`
    /// false, `prev`) or after (`next`); arguments as for `Second`. Beyond
    /// an end: the held value itself, the end cell plus gradient times
    /// spacing, or the far end (periodic).
    Shift {
        line: Line,
        edges: [Edge; 2],
        up: bool,
    },
    Sum,
    Mean,
    MinOf,
    MaxOf,
    /// The cell (0-based, in storage order) holding the least or greatest
    /// value, the first if several do; NaN if every cell is NaN (ADR 0070).
    ArgMinOf,
    ArgMaxOf,
    /// One element, 0-based.
    At(usize),
    /// One element by a computed cell number (the second argument, in
    /// storage order, rounded); NaN outside the array (ADR 0070).
    Cell,
    /// [`ArrayOp::Cell`] for each of the second argument's cells: an array
    /// as long as the places, each the first argument's cell at that place
    /// (rounded), NaN outside (ADR 0079 stage 2: a value at each edge's
    /// end).
    Take,
    /// The reverse of [`ArrayOp::Take`]: an array of `cells` cells, each
    /// the sum of the first argument's values whose place (the second
    /// argument's cell, rounded) is that cell, added in order; places
    /// outside are left out (ADR 0085 step 3: a sum over each cell's
    /// sides).
    Scatter {
        cells: usize,
    },
    /// An array over `rank` axes of `dims` cells (the first fastest), each
    /// cell read from the argument at the sum of its place along each axis
    /// times `strides` (0: the argument does not run along that axis). It
    /// spreads an array over more axes, or puts its axes in another order
    /// (ADR 0080).
    Gather {
        rank: usize,
        dims: [usize; MAX_AXES],
        strides: [usize; MAX_AXES],
    },
    /// The solution `x` of `A x = b` (ADR 0080): `A` the first argument,
    /// `n` by `n` with element (i, j) at `i*rows + j*cols`, `b` the second
    /// (`n` cells). Gaussian elimination with partial pivoting in a fixed
    /// order (the first of equal pivots); NaN throughout when `A` is
    /// singular or a value is not finite.
    Solve {
        n: usize,
        rows: usize,
        cols: usize,
    },
    /// The reciprocal condition number of `A` (laid out as for
    /// [`ArrayOp::Solve`]) in the 1-norm, `1/(‖A‖₁‖A⁻¹‖₁)`: near 1 for a
    /// well-conditioned matrix, near 0 for a nearly singular one, 0 for a
    /// singular one, NaN if a value is not finite (ADR 0080).
    Rcond {
        n: usize,
        rows: usize,
        cols: usize,
    },
    /// A reduction of the argument, over `rank` axes of `dims` cells,
    /// along axis `axis`, leaving the others in order (ADR 0080).
    Along {
        of: Along,
        rank: usize,
        dims: [usize; MAX_AXES],
        axis: usize,
    },
}

/// A parsed expression that still refers to variables by name.
#[derive(Debug, Clone, PartialEq)]
pub enum Ast {
    Num(f64),
    /// A name and the column where it appears.
    Name(String, usize),
    Neg(Box<Ast>),
    Bin(Op, Box<Ast>, Box<Ast>),
    Call(Func, Vec<Ast>),
    /// An array operation ([`is_array_op`]) by name, with its arguments
    /// and the column of its name.
    Apply(String, Vec<Ast>, usize),
}

/// What an array operation means ([`Ast::resolve_with`]): from its name,
/// its arguments as written and resolved, and its column.
pub type ApplyOp<'a> = &'a dyn Fn(&str, &[Ast], Vec<Expr>, usize) -> Result<Expr, Error>;

/// An expression with variables resolved to slots; evaluate with
/// [`Expr::eval`], or as part of a [`Program`] when it uses arrays.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Num(f64),
    Var(usize),
    Neg(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Call(Func, Vec<Expr>),
    Array(ArrayOp, Vec<Expr>),
}

impl Ast {
    /// Variable names in order of first appearance, with their columns.
    pub fn names(&self) -> Vec<(String, usize)> {
        let mut out: Vec<(String, usize)> = Vec::new();
        self.collect_names(&mut out);
        out
    }

    fn collect_names(&self, out: &mut Vec<(String, usize)>) {
        match self {
            Ast::Num(_) => {}
            Ast::Name(n, c) => {
                if !out.iter().any(|(m, _)| m == n) {
                    out.push((n.clone(), *c));
                }
            }
            Ast::Neg(a) => a.collect_names(out),
            Ast::Bin(_, a, b) => {
                a.collect_names(out);
                b.collect_names(out);
            }
            Ast::Call(_, args) | Ast::Apply(_, args, _) => {
                args.iter().for_each(|a| a.collect_names(out))
            }
        }
    }

    /// Map each name to a slot with `slot`; a name it does not know is an
    /// error at that name's column. Array operations are an error: only
    /// typed equations with a grid have arrays.
    pub fn resolve(&self, slot: &impl Fn(&str) -> Option<usize>) -> Result<Expr, Error> {
        self.resolve_with(slot, &|name, _, _, column| {
            err(
                column,
                format!("'{name}' works on arrays, which only typed equations with a grid have"),
            )
        })
    }

    /// As [`Ast::resolve`], with `apply` giving the meaning of an array
    /// operation: its name, its arguments as written and resolved, and its
    /// column.
    pub fn resolve_with(
        &self,
        slot: &impl Fn(&str) -> Option<usize>,
        apply: ApplyOp<'_>,
    ) -> Result<Expr, Error> {
        Ok(match self {
            Ast::Num(v) => Expr::Num(*v),
            Ast::Name(n, c) => match slot(n) {
                Some(i) => Expr::Var(i),
                None => return err(*c, format!("unknown name '{n}'")),
            },
            Ast::Neg(a) => Expr::Neg(Box::new(a.resolve_with(slot, apply)?)),
            Ast::Bin(op, a, b) => Expr::Bin(
                *op,
                Box::new(a.resolve_with(slot, apply)?),
                Box::new(b.resolve_with(slot, apply)?),
            ),
            Ast::Call(f, args) => Expr::Call(
                *f,
                args.iter()
                    .map(|a| a.resolve_with(slot, apply))
                    .collect::<Result<_, _>>()?,
            ),
            Ast::Apply(name, args, column) => {
                let resolved = args
                    .iter()
                    .map(|a| a.resolve_with(slot, apply))
                    .collect::<Result<_, _>>()?;
                apply(name, args, resolved, *column)?
            }
        })
    }
}

impl Expr {
    /// Evaluate with variable `i` taken from `vars[i]`.
    pub fn eval(&self, vars: &[f64]) -> f64 {
        match self {
            Expr::Num(v) => *v,
            Expr::Var(i) => vars[*i],
            Expr::Neg(a) => -a.eval(vars),
            Expr::Bin(op, a, b) => op.apply(a.eval(vars), b.eval(vars)),
            Expr::Call(f, args) => {
                let a = args[0].eval(vars);
                let b = args.get(1).map_or(0.0, |x| x.eval(vars));
                f.apply(a, b)
            }
            // Arrays are evaluated by programs only.
            Expr::Array(..) => f64::NAN,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Name(String),
    Sym(char),
    /// `<`, `<=`, `>`, `>=`.
    Cmp(Op),
    End,
}

/// `dotted`: names may continue with `.name` segments and end with `[i]`,
/// as signal and parameter names do (`a.v`, `lorenz.xyz[0]`).
fn lex(src: &str, dotted: bool) -> Result<Vec<(Tok, usize)>, Error> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let col = i + 1;
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit()
            || (c == '.' && chars.get(i + 1).is_some_and(|d| d.is_ascii_digit()))
        {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            // Exponent: 1e-3, 2.5E4.
            if i < chars.len() && (chars[i] == 'e' || chars[i] == 'E') {
                let mut j = i + 1;
                if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
                    j += 1;
                }
                if j < chars.len() && chars[j].is_ascii_digit() {
                    i = j;
                    while i < chars.len() && chars[i].is_ascii_digit() {
                        i += 1;
                    }
                }
            }
            let text: String = chars[start..i].iter().collect();
            match text.parse::<f64>() {
                Ok(v) => out.push((Tok::Num(v), col)),
                Err(_) => return err(col, format!("'{text}' is not a number")),
            }
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            if dotted {
                let starts_name =
                    |j: usize| chars.get(j).is_some_and(|c| c.is_alphabetic() || *c == '_');
                // A path through used models (ADR 0066), `plant/car.v`: a
                // use's name has no dot and is not `t`, so `car.v/car.m`
                // and `t/tau` stay divisions.
                loop {
                    let segment: String = chars[start..i].iter().collect();
                    let last = segment.rsplit('/').next().unwrap_or(&segment);
                    if chars.get(i) == Some(&'/')
                        && starts_name(i + 1)
                        && segment != "t"
                        && !last.contains('.')
                    {
                        i += 1;
                        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                            i += 1;
                        }
                    } else {
                        break;
                    }
                }
                while chars.get(i) == Some(&'.') && starts_name(i + 1) {
                    i += 1;
                    while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                        i += 1;
                    }
                }
                // An element index such as [0].
                if chars.get(i) == Some(&'[') {
                    let mut j = i + 1;
                    while chars.get(j).is_some_and(|c| c.is_ascii_digit()) {
                        j += 1;
                    }
                    if j > i + 1 && chars.get(j) == Some(&']') {
                        i = j + 1;
                    }
                }
            }
            out.push((Tok::Name(chars[start..i].iter().collect()), col));
        } else if "+-*/^(),".contains(c) {
            out.push((Tok::Sym(c), col));
            i += 1;
        } else if c == '<' || c == '>' {
            let eq = chars.get(i + 1) == Some(&'=');
            let op = match (c, eq) {
                ('<', false) => Op::Lt,
                ('<', true) => Op::Le,
                (_, false) => Op::Gt,
                (_, true) => Op::Ge,
            };
            out.push((Tok::Cmp(op), col));
            i += 1 + usize::from(eq);
        } else {
            return err(col, format!("unexpected '{c}'"));
        }
    }
    out.push((Tok::End, chars.len() + 1));
    Ok(out)
}

struct Parser {
    toks: Vec<(Tok, usize)>,
    pos: usize,
    /// Read [`REDUCTIONS`] as calls ([`parse_reductions`]).
    reductions: bool,
    /// How deep the tree being built is here: nested signs, powers and
    /// parentheses, and the operators of a chain (`a + b + c` nests to
    /// the left). Bounded by [`MAX_DEPTH`].
    depth: usize,
}

/// The deepest tree an expression may give. Everything that walks a tree
/// (evaluation, units, lowering, dropping it) recurses once per level, so
/// without a bound a long enough line overflows the stack instead of
/// giving an error.
pub const MAX_DEPTH: usize = 1000;

/// Reductions of a run over time (ADR 0067, ADR 0070), calls in
/// [`parse_reductions`]: `min` and `max` with one argument, the others
/// by name.
pub const REDUCTIONS: &[&str] = &[
    "final",
    "mean",
    "min",
    "max",
    "amplitude",
    "period",
    "first_time",
    "at_times",
    "at_samples",
];

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].0
    }

    fn col(&self) -> usize {
        self.toks[self.pos].1
    }

    fn next(&mut self) -> (Tok, usize) {
        let t = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    /// One level deeper, or the error that it is too deep.
    fn enter(&mut self) -> Result<(), Error> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return err(
                self.col(),
                format!(
                    "the expression is too long or too deeply nested (more than {MAX_DEPTH} \
                     levels): give parts of it names of their own"
                ),
            );
        }
        Ok(())
    }

    fn expect(&mut self, c: char) -> Result<(), Error> {
        match self.next() {
            (Tok::Sym(s), _) if s == c => Ok(()),
            (t, col) => err(col, format!("expected '{c}', found {}", describe(&t))),
        }
    }

    /// A comparison: sum (('<' | '<=' | '>' | '>=') sum)?, one at most.
    fn compare(&mut self) -> Result<Ast, Error> {
        let lhs = self.expr()?;
        let Tok::Cmp(op) = *self.peek() else {
            return Ok(lhs);
        };
        self.next();
        let rhs = self.expr()?;
        if let Tok::Cmp(_) = self.peek() {
            return err(
                self.col(),
                "one comparison at a time: write (a < b)*(b < c) for both",
            );
        }
        Ok(Ast::Bin(op, Box::new(lhs), Box::new(rhs)))
    }

    /// Sums: term (('+' | '-') term)*
    fn expr(&mut self) -> Result<Ast, Error> {
        let mut lhs = self.term()?;
        let before = self.depth;
        while let Tok::Sym(c @ ('+' | '-')) = *self.peek() {
            self.next();
            self.enter()?;
            let rhs = self.term()?;
            let op = if c == '+' { Op::Add } else { Op::Sub };
            lhs = Ast::Bin(op, Box::new(lhs), Box::new(rhs));
        }
        self.depth = before;
        Ok(lhs)
    }

    /// Products: unary (('*' | '/') unary)*
    fn term(&mut self) -> Result<Ast, Error> {
        let mut lhs = self.unary()?;
        let before = self.depth;
        loop {
            match *self.peek() {
                Tok::Sym(c @ ('*' | '/')) => {
                    self.next();
                    self.enter()?;
                    let rhs = self.unary()?;
                    let op = if c == '*' { Op::Mul } else { Op::Div };
                    lhs = Ast::Bin(op, Box::new(lhs), Box::new(rhs));
                }
                // Two operands side by side, e.g. "2x" or "x y".
                Tok::Num(_) | Tok::Name(_) | Tok::Sym('(') => {
                    return err(self.col(), "missing operator (write 2*x, not 2x)");
                }
                _ => {
                    self.depth = before;
                    return Ok(lhs);
                }
            }
        }
    }

    /// Signs: ('-' | '+') unary | power
    fn unary(&mut self) -> Result<Ast, Error> {
        self.enter()?;
        let ast = self.signed()?;
        self.depth -= 1;
        Ok(ast)
    }

    fn signed(&mut self) -> Result<Ast, Error> {
        match *self.peek() {
            Tok::Sym('-') => {
                self.next();
                Ok(Ast::Neg(Box::new(self.unary()?)))
            }
            Tok::Sym('+') => {
                self.next();
                self.unary()
            }
            _ => self.power(),
        }
    }

    /// Powers, right-associative: atom ('^' unary)?
    fn power(&mut self) -> Result<Ast, Error> {
        let base = self.atom()?;
        if *self.peek() == Tok::Sym('^') {
            self.next();
            let exp = self.unary()?;
            return Ok(Ast::Bin(Op::Pow, Box::new(base), Box::new(exp)));
        }
        Ok(base)
    }

    fn atom(&mut self) -> Result<Ast, Error> {
        match self.next() {
            (Tok::Num(v), _) => Ok(Ast::Num(v)),
            (Tok::Sym('('), _) => {
                let inner = self.compare()?;
                self.expect(')')?;
                Ok(inner)
            }
            (Tok::Name(n), col) => {
                if self.reductions
                    && *self.peek() == Tok::Sym('(')
                    && REDUCTIONS.contains(&n.as_str())
                {
                    self.next();
                    let mut args = vec![self.compare()?];
                    while *self.peek() == Tok::Sym(',') {
                        self.next();
                        args.push(self.compare()?);
                    }
                    self.expect(')')?;
                    // min(a, b) and max(a, b) stay functions.
                    return Ok(match Func::by_name(&n) {
                        Some(f) if args.len() == f.arity() => Ast::Call(f, args),
                        _ => Ast::Apply(n, args, col),
                    });
                }
                if *self.peek() == Tok::Sym('(') && Func::by_name(&n).is_none() && is_array_op(&n) {
                    self.next();
                    if *self.peek() == Tok::Sym(')') && DRAWS.contains(&n.as_str()) {
                        self.next();
                        return Ok(Ast::Apply(n, Vec::new(), col));
                    }
                    let mut args = vec![self.compare()?];
                    while *self.peek() == Tok::Sym(',') {
                        self.next();
                        args.push(self.compare()?);
                    }
                    self.expect(')')?;
                    return Ok(Ast::Apply(n, args, col));
                }
                if *self.peek() == Tok::Sym('(') {
                    let Some(f) = Func::by_name(&n) else {
                        return err(col, format!("unknown function '{n}'"));
                    };
                    self.next();
                    let mut args = vec![self.compare()?];
                    while *self.peek() == Tok::Sym(',') {
                        self.next();
                        args.push(self.compare()?);
                    }
                    self.expect(')')?;
                    if args.len() != f.arity() {
                        return err(
                            col,
                            format!("'{n}' takes {} argument(s), got {}", f.arity(), args.len()),
                        );
                    }
                    Ok(Ast::Call(f, args))
                } else if n == "pi" {
                    Ok(Ast::Num(std::f64::consts::PI))
                } else if Func::by_name(&n).is_some() {
                    err(col, format!("'{n}' is a function; write {n}(...)"))
                } else {
                    Ok(Ast::Name(n, col))
                }
            }
            (t, col) => err(
                col,
                format!("expected a number, name or '(', found {}", describe(&t)),
            ),
        }
    }
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Num(v) => format!("number {v}"),
        Tok::Name(n) => format!("'{n}'"),
        Tok::Sym(c) => format!("'{c}'"),
        Tok::Cmp(_) => "a comparison".into(),
        Tok::End => "the end".into(),
    }
}

/// Parse one expression.
pub fn parse(src: &str) -> Result<Ast, Error> {
    parse_with(src, false, false)
}

/// Parse an expression over signal names, which may be dotted and indexed:
/// `0.5*(a.v^2 + b.v^2)`, `lorenz.xyz[0] - lorenz.xyz[1]`. Used for derived
/// signals (ADR 0015).
pub fn parse_signals(src: &str) -> Result<Ast, Error> {
    parse_with(src, true, false)
}

/// Parse an expression over signal names, as [`parse_signals`], in which
/// the [`REDUCTIONS`] of a run are calls ([`Ast::Apply`]):
/// `max(car.v) - min(car.v)`, `first_time(abs(e) < 0.1)`. Used for the
/// `reduce` formulas of studies (ADR 0070).
pub fn parse_reductions(src: &str) -> Result<Ast, Error> {
    parse_with(src, true, true)
}

fn parse_with(src: &str, dotted: bool, reductions: bool) -> Result<Ast, Error> {
    let mut p = Parser {
        toks: lex(src, dotted)?,
        pos: 0,
        reductions,
        depth: 0,
    };
    if p.peek() == &Tok::End {
        return err(1, "empty expression");
    }
    let ast = p.compare()?;
    match p.next() {
        (Tok::End, _) => Ok(ast),
        (Tok::Sym(')'), col) => err(col, "unmatched ')'"),
        (t, col) => err(col, format!("unexpected {}", describe(&t))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Evaluate with x = 2, y = 3.
    fn eval(src: &str) -> f64 {
        let names = ["x", "y"];
        parse(src)
            .unwrap()
            .resolve(&|n| names.iter().position(|m| *m == n))
            .unwrap()
            .eval(&[2.0, 3.0])
    }

    fn error(src: &str) -> Error {
        parse(src).unwrap_err()
    }

    #[test]
    fn comparisons_give_one_or_zero() {
        // With x = 2, y = 3 (ADR 0070).
        assert_eq!(eval("x < y"), 1.0);
        assert_eq!(eval("x > y"), 0.0);
        assert_eq!(eval("x <= 2"), 1.0);
        assert_eq!(eval("y >= 4"), 0.0);
        // Below sums: both sides are whole sums.
        assert_eq!(eval("x + 2 > y + 1"), 0.0);
        assert_eq!(eval("(x < y)*10 + 1"), 11.0);
        assert_eq!(eval("max(x > 1, 0)"), 1.0);
        // NaN never holds.
        assert_eq!(eval("0/0 < 1") + eval("0/0 >= 1"), 0.0);
        assert!(error("x < y < 4")
            .message
            .contains("one comparison at a time"));
        assert!(error("x <").message.contains("expected"));
        // In a program, scalars and arrays alike.
        let ast = parse("(a > 1)*a").unwrap();
        let e = ast.resolve(&|n| (n == "a").then_some(0)).unwrap();
        let p = crate::program::Program::new(2, &[(1, &e)]);
        let mut r = p.registers();
        r[0] = 3.0;
        p.run(&mut r);
        assert_eq!(r[1], 3.0);
        r[0] = 0.5;
        p.run(&mut r);
        assert_eq!(r[1], 0.0);
        // Units: the same on both sides, none on the result.
        let of = |n: &str| {
            if n == "x" {
                [1, 0, 0, 0, 0, 0, 0]
            } else {
                units::NO_DIM
            }
        };
        assert_eq!(
            units::dimension(&parse("x > x").unwrap(), &of),
            Ok(units::NO_DIM)
        );
        let e = units::dimension(&parse("x > 1").unwrap(), &of).unwrap_err();
        assert!(e.1.contains("cannot compare"), "{e:?}");
    }

    #[test]
    fn precedence_and_associativity() {
        assert_eq!(eval("1 + 2*3"), 7.0);
        assert_eq!(eval("(1 + 2)*3"), 9.0);
        assert_eq!(eval("10 - 4 - 3"), 3.0);
        assert_eq!(eval("12/2/3"), 2.0);
        assert_eq!(eval("2^3^2"), 512.0);
        assert_eq!(eval("-x^2"), -4.0);
        assert_eq!(eval("2^-1"), 0.5);
        assert_eq!(eval("--x"), 2.0);
        assert_eq!(eval("x*(y - x)"), 2.0);
        assert_eq!(eval("1e-3*1000 + .5 + 2.5E1"), 26.5);
    }

    #[test]
    fn functions_and_constants() {
        assert_eq!(eval("sin(0) + cos(0)"), 1.0);
        assert!((eval("pi") - std::f64::consts::PI).abs() < 1e-15);
        assert_eq!(eval("max(x, y) - min(x, y)"), 1.0);
        assert_eq!(eval("pow(x, y)"), 8.0);
        assert!((eval("atan2(1, 1)") - std::f64::consts::FRAC_PI_4).abs() < 1e-15);
        assert_eq!(eval("ln(exp(y))"), 3.0);
        assert_eq!(eval("log(exp(y))"), 3.0);
        assert_eq!(eval("sqrt(abs(-16))"), 4.0);
        assert_eq!(eval("sign(-x) + floor(2.7) + ceil(0.2)"), 2.0);
    }

    #[test]
    fn errors_point_at_the_problem() {
        assert_eq!(error("x + ").column, 5);
        assert_eq!(error("2x").column, 2);
        assert!(error("2x").message.contains("2*x"));
        assert_eq!(error("(x + 1").column, 7);
        assert_eq!(error("x + 1)").column, 6);
        assert_eq!(error("x $ y").column, 3);
        assert!(error("foo(x)").message.contains("unknown function"));
        assert!(error("atan2(x)").message.contains("2 argument"));
        assert!(error("sin + 1").message.contains("is a function"));
        assert_eq!(error("").message, "empty expression");
        let unknown = parse("x + zeta")
            .unwrap()
            .resolve(&|n| (n == "x").then_some(0));
        assert_eq!(unknown.unwrap_err().column, 5);
    }

    #[test]
    fn signal_expressions_take_dotted_and_indexed_names() {
        let ast = parse_signals("0.5*a.v^2 + lorenz.xyz[2] - t").unwrap();
        let names: Vec<_> = ast.names().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["a.v", "lorenz.xyz[2]", "t"]);
        // Numbers with decimals are not names; plain parsing rejects dots.
        assert_eq!(parse_signals("x.y*1.5").unwrap().names()[0].0, "x.y");
        assert!(parse("a.v").is_err());
    }

    #[test]
    fn names_in_order_of_first_appearance() {
        let ast = parse("sigma*(y - x) + y*sigma").unwrap();
        let names: Vec<_> = ast.names().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["sigma", "y", "x"]);
        assert!(is_reserved("pi") && is_reserved("sin") && !is_reserved("x"));
    }

    #[test]
    fn array_operations_parse_and_need_typed_equations() {
        let ast = parse("alpha*lap(T) - ddx(T) + at(T, 0)/sum(T)").unwrap();
        let names: Vec<_> = ast.names().into_iter().map(|(n, _)| n).collect();
        assert_eq!(names, ["alpha", "T"]);
        assert!(matches!(&ast, Ast::Bin(..)));
        assert!(is_array_op("ddr") && is_array_op("spacing"));
        // `dd(T, x)` names its axis as an argument (ADR 0080).
        assert!(is_array_op("dd") && is_array_op("solve") && !is_array_op("d"));
        // Elsewhere (parameter formulas, filters) they are an error.
        let e = parse("2*lap(T)")
            .unwrap()
            .resolve(&|_| Some(0))
            .unwrap_err();
        assert_eq!(e.column, 3);
        assert!(e.message.contains("only typed equations with a grid"));
        // Unknown functions are still refused when parsing.
        assert!(error("foo(x)").message.contains("unknown function"));
    }

    /// Everything that walks a tree recurses once per level, so a tree
    /// may not be deeper than [`MAX_DEPTH`]: a longer line is an error at
    /// its column, not a stack overflow.
    #[test]
    fn too_deep_an_expression_is_an_error() {
        // Parentheses, signs, powers, and the chains that nest to the left.
        let deep = [
            format!("{}x{}", "(".repeat(200_000), ")".repeat(200_000)),
            format!("{}x", "-".repeat(200_000)),
            format!("x{}", "^x".repeat(200_000)),
            format!("x{}", " + x".repeat(200_000)),
            format!("x{}", "*x".repeat(200_000)),
            format!("sin({}x{})", "sin(".repeat(200_000), ")".repeat(200_000)),
        ];
        for src in &deep {
            let e = parse(src).unwrap_err();
            assert!(e.message.contains("too deeply nested"), "{e}");
        }
        // Long, but within the bound: parsed and evaluated (x = 2).
        let n = MAX_DEPTH - 100;
        let sum = format!("x{}", " + x".repeat(n - 1));
        let nested = format!("{}x{}", "(".repeat(n), ")".repeat(n));
        assert_eq!(eval(&sum), 2.0 * n as f64);
        assert_eq!(eval(&nested), 2.0);
        // Sums beside each other do not add up: each is its own depth.
        let wide = format!("({sum})*({sum})");
        assert_eq!(eval(&wide), 4.0 * (n * n) as f64);
    }
}

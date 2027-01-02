//! What a definition declares: its axes and tables, then the names its
//! lines introduce (states, parameters, inputs, defined quantities) with
//! their units and axes as written, its equations, edges and rules.

use super::axes::{check_starts, read_axes};
use super::draws::{self, DrawDecl};
use super::rules::RuleLine;
use super::shapes::{cells_of, Shapes};
use super::starts::{quoted_file, read_starts, StartCsv, Starts};
use super::statements::{
    as_read, column_of, definition_error, is_name, name_and_unit, read_edges, read_unit,
    split_dims, split_top, EdgeKind, EdgeLine, EquationLine, Implicit, Lhs, Line, Statement,
    Written,
};
use super::{element_name, Axis, Kind};
use simsandbox_core::units::Unit;
use simsandbox_core::{Result, SimError};
use simsandbox_expr::{is_reserved, parse, Ast};

/// A `state` line (ADR 0049), once its state is found among the
/// equations' left sides.
pub(super) struct StateDecl {
    pub(super) name: String,
    pub(super) line: usize,
    /// Its place among the states.
    pub(super) state: usize,
    /// Whether it is declared over axes, `state T[x]`: it starts from
    /// its initial expression, not from a parameter `T0`.
    pub(super) array: bool,
    /// An array's initial value as written.
    pub(super) init: Option<Written>,
}

/// An `unknown` line (ADR 0127).
pub(super) struct UnknownDecl {
    pub(super) name: String,
    pub(super) line: usize,
    /// Where every search for it starts, `from M`, with its column; else
    /// it starts from the last solution, and the first from its parameter
    /// `E0`.
    pub(super) from: Option<(Ast, usize)>,
}

/// An array parameter (ADR 0069), `param m[k] = 1000`: a parameter per
/// cell, `m[0]`, `m[1]`, …, one after another.
pub(super) struct ArrayParam {
    pub(super) name: String,
    pub(super) cells: usize,
    /// The place of its first element among the declared parameters.
    pub(super) first: usize,
}

/// What the lines declare, each line read: what [`declare`] establishes
/// for every later phase. Names are checked for clashes and for what
/// they may be; nothing is yet known of the axes of defined quantities,
/// of the units of names without one, or of the parameters only used.
pub(super) struct Declared {
    /// The axes and tables, in the order of their lines: the first is x
    /// (the fastest in the grid's cells), the second y (ADR 0060).
    pub(super) grid: Vec<Axis>,
    /// Each axis's starting rows, if it is a table (0 if not).
    pub(super) start_rows: Vec<usize>,
    pub(super) starts: Starts,
    /// Units by name, as declared (ADR 0045) or given by a rate's.
    pub(super) units: std::collections::HashMap<String, Unit>,
    pub(super) kind: Kind,
    /// The unknowns (ADR 0127), in written order, and the equations they
    /// are found from.
    pub(super) unknowns: Vec<UnknownDecl>,
    pub(super) implicit: Vec<Implicit>,
    /// The other equations, in written order, their right sides parsed.
    pub(super) equations: Vec<Line>,
    /// For each equation, its left side's place: among the states for a
    /// state's, among the defined quantities for one of those.
    pub(super) places: Vec<usize>,
    /// The states, those over a table's rows after the others: the block
    /// keeps them in its tables, the rest in its fixed state (ADR 0079).
    /// Each has one equation.
    pub(super) states: Vec<String>,
    /// The quantities computed at each instant: the unknowns, then those
    /// defined by a line, each in written order.
    pub(super) defined: Vec<String>,
    pub(super) inputs: Vec<String>,
    /// The declared parameters (an array's elements each), with their
    /// defaults and lines.
    pub(super) params: Vec<(String, f64, usize)>,
    /// Parameters that are inputs with a default (ADR 0115).
    pub(super) input_params: Vec<String>,
    pub(super) state_decls: Vec<StateDecl>,
    /// The axes of each name declared over some (an axis is over itself).
    pub(super) arrays: Shapes,
    pub(super) array_params: Vec<ArrayParam>,
    pub(super) edges: Vec<EdgeLine>,
    pub(super) rules: Vec<RuleLine>,
    /// The random numbers its equations and rules draw (ADR 0128), named
    /// there by their quantities.
    pub(super) draws: Vec<DrawDecl>,
    /// Whether `dt` is the block's step: in maps and rules, unless a line
    /// declares a `dt` of its own.
    pub(super) steps: bool,
}

impl Declared {
    /// Every side of an equation there is, and where searches start, in
    /// written order: where the names a definition uses stand.
    pub(super) fn expressions(&self) -> Vec<&Ast> {
        let mut all: Vec<(usize, &Ast)> = Vec::new();
        all.extend(self.equations.iter().map(|l| (l.number, &l.ast)));
        for i in &self.implicit {
            all.extend(i.sides.iter().map(|s| (i.number, &s.0)));
        }
        for u in &self.unknowns {
            all.extend(u.from.iter().map(|f| (u.line, &f.0)));
        }
        all.sort_by_key(|a| a.0);
        all.into_iter().map(|a| a.1).collect()
    }

    /// The names `of` uses, and those the defined quantities among them
    /// use, and so on.
    pub(super) fn used_by(&self, of: &[&Ast]) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let add = |a: &Ast, names: &mut Vec<String>| {
            for (n, _) in a.names() {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        };
        of.iter().for_each(|a| add(a, &mut names));
        let mut k = 0;
        while k < names.len() {
            let line = self
                .equations
                .iter()
                .find(|l| matches!(&l.lhs, Lhs::Defined(n) if *n == names[k]));
            if let Some(l) = line {
                add(&l.ast, &mut names);
            }
            k += 1;
        }
        names
    }
}

/// The axes' names, by place.
pub(super) fn axis_names(grid: &[Axis]) -> Vec<&str> {
    grid.iter().map(|a| a.name.as_str()).collect()
}

/// The table whose rows `name` is over, by its axis: `shapes` has its
/// axes.
pub(super) fn row_table(shapes: &Shapes, grid: &[Axis], name: &str) -> Option<usize> {
    shapes
        .get(name)
        .and_then(|d| d.first().copied())
        .filter(|&a| grid[a].table.is_some())
}

/// The names the lines after the axes introduce, gathered line by line.
struct Names<'a> {
    grid: &'a [Axis],
    axes: Vec<&'a str>,
    units: std::collections::HashMap<String, Unit>,
    inputs: Vec<String>,
    /// Declared parameters with their defaults and lines.
    params: Vec<(String, f64, usize)>,
    /// Inputs with a default, `input F [N] = 0` (ADR 0115): declared as
    /// parameters a wire may feed.
    input_params: Vec<String>,
    /// `state` lines: name, line, and for an array its initial value as
    /// written, if any.
    states: Vec<(String, usize, Option<Option<Written>>)>,
    /// `unknown` lines: name, line, and where its searches start if given.
    unknowns: Vec<(String, usize, Option<Written>)>,
    arrays: Shapes,
    array_params: Vec<ArrayParam>,
    edges: Vec<EdgeLine>,
    rules: Vec<RuleLine>,
    /// Units given for a rate, `dx/dt = … [m/s]`: unit, line, column.
    rates: Vec<(String, Unit, usize, usize)>,
    /// The equations: line and what was read.
    equations: Vec<(usize, &'a EquationLine)>,
}

impl Names<'_> {
    /// Whether `n` may name a state, a parameter or an input.
    fn free(&self, n: &str) -> bool {
        is_name(n) && n != "t" && !is_reserved(n) && !self.axes.contains(&n)
    }

    /// `state x [m] = 0`, `state x [m]`, `state x = 0`, and arrays
    /// `state T[x] [K] = expression`; `rest` after `state`.
    fn state(&mut self, number: usize, text: &str, rest: &str) -> Result<()> {
        let (head, value) = match rest.split_once('=') {
            Some((h, v)) => (h, Some(v)),
            None => (rest, None),
        };
        let (head, array) = split_dims(head, &self.axes, number)?;
        let (n, unit) = name_and_unit(&head);
        if !self.free(&n) {
            return Err(definition_error(
                number,
                1,
                format!("'{n}' cannot be a state name"),
            ));
        }
        if self.states.iter().any(|d| d.0 == n) {
            return Err(definition_error(
                number,
                1,
                format!("'{n}' is declared twice"),
            ));
        }
        if let Some(u) = unit {
            self.units.insert(n.clone(), read_unit(&u, number, 1)?);
        }
        let mut init = None;
        if let Some(dims) = array {
            init = Some(value.map(|v| (v.to_string(), number, column_of(text, v.trim()))));
            self.arrays.insert(n.clone(), dims);
        } else if let Some(v) = value {
            self.start_param(number, &n, v, "initial value")?;
        }
        self.states.push((n, number, init));
        Ok(())
    }

    /// The parameter `n0` where `n` starts, declared by its own line.
    fn start_param(&mut self, number: usize, n: &str, v: &str, what: &str) -> Result<()> {
        let v = v
            .trim()
            .parse::<f64>()
            .map_err(|_| definition_error(number, 1, format!("'{}' is not a number", v.trim())))?;
        let p = format!("{n}0");
        if self.params.iter().any(|d| d.0 == p) {
            return Err(definition_error(
                number,
                1,
                format!("{p} is declared twice (here as the {what} of {n})"),
            ));
        }
        self.params.push((p, v, number));
        Ok(())
    }

    /// `unknown E [rad] = 1`, `unknown f[x] = 0`, `unknown E [rad] from M`
    /// (ADR 0127); `rest` after `unknown`.
    fn unknown(&mut self, number: usize, text: &str, rest: &str) -> Result<()> {
        // `from` stands after the name, its axes and its unit.
        let from = rest
            .match_indices(" from ")
            .map(|(i, w)| (&rest[..i], &rest[i + w.len()..]))
            .find(|(head, _)| head.matches('[').count() == head.matches(']').count());
        let (head, from, value) = match (from, rest.split_once('=')) {
            (Some((h, f)), _) if !h.contains('=') => (h, Some(f), None),
            (_, Some((h, v))) => (h, None, Some(v)),
            _ => (rest, None, None),
        };
        let (head, array) = split_dims(head, &self.axes, number)?;
        let (n, unit) = name_and_unit(&head);
        if !self.free(&n) {
            let how = if n.contains([',', ' ']) {
                "write a line for each unknown, 'unknown E [rad] = 1'".to_string()
            } else {
                format!("'{n}' cannot be an unknown's name")
            };
            return Err(definition_error(number, 1, how));
        }
        if self.unknowns.iter().any(|d| d.0 == n) {
            return Err(definition_error(
                number,
                1,
                format!("'{n}' is declared twice"),
            ));
        }
        if let Some(u) = unit {
            self.units.insert(n.clone(), read_unit(&u, number, 1)?);
        }
        if let Some(dims) = array {
            self.arrays.insert(n.clone(), dims);
        }
        if let Some(v) = value {
            self.start_param(number, &n, v, "start of the search for")?;
        }
        let from = from.map(|f| (f.to_string(), number, column_of(text, f.trim())));
        self.unknowns.push((n, number, from));
        Ok(())
    }

    /// `param k [N/m] = 4`, `param k [N/m]`, `param k = 4`; an array's
    /// values from a file, `param m[k] [kg] = file "masses.csv"` (ADR
    /// 0069 step 3); `rest` after `param`.
    fn param(&mut self, number: usize, rest: &str) -> Result<()> {
        let mut from_file = None;
        let (head, value) = match rest.split_once('=') {
            Some((h, v)) => match quoted_file(v) {
                Some(file) => {
                    let path = file.map_err(|()| {
                        definition_error(
                            number,
                            1,
                            "write an array's file as 'param m[k] = file \"m.csv\"'",
                        )
                    })?;
                    let csv = StartCsv::load(&path).map_err(|e| definition_error(number, 1, e))?;
                    from_file = Some(csv);
                    (h, 1.0)
                }
                None => {
                    let v = v.trim().parse::<f64>().map_err(|_| {
                        definition_error(number, 1, format!("'{}' is not a number", v.trim()))
                    })?;
                    (h, v)
                }
            },
            None => (rest, 1.0),
        };
        // `param m[k] [kg] = 1000` (ADR 0069): a value per cell,
        // each its own parameter `m[0]`, `m[1]`, ….
        let (head, array) = split_dims(head, &self.axes, number)?;
        let (n, unit) = name_and_unit(&head);
        if !self.free(&n) {
            return Err(definition_error(
                number,
                1,
                format!("'{n}' cannot be a parameter name"),
            ));
        }
        // A parameter per cell is its elements among the parameters.
        if self.array_params.iter().any(|a| a.name == n) {
            return Err(definition_error(
                number,
                1,
                format!("'{n}' is declared twice"),
            ));
        }
        if let Some(d) = self.params.iter().find(|d| d.0 == n) {
            let x = n.strip_suffix('0').unwrap_or_default();
            let why = match () {
                _ if self.states.iter().any(|s| s.0 == x) => format!(
                    "{n} is declared twice (line {} gives it as the initial value of {x})",
                    d.2
                ),
                _ if self.unknowns.iter().any(|s| s.0 == x) => format!(
                    "{n} is declared twice (line {} gives it as the start of the search for {x})",
                    d.2
                ),
                _ => format!("'{n}' is declared twice"),
            };
            return Err(definition_error(number, 1, why));
        }
        if let Some(u) = unit {
            self.units.insert(n.clone(), read_unit(&u, number, 1)?);
        }
        let Some(dims) = array else {
            if from_file.is_some() {
                return Err(definition_error(
                    number,
                    1,
                    format!("'{n}' is one value: a file gives an array's values ('param {n}[k] = file …')"),
                ));
            }
            self.params.push((n, value, number));
            return Ok(());
        };
        let cells = cells_of(&dims, self.grid);
        let values = match &from_file {
            None => None,
            Some(csv) => Some(self.file_values(csv, &n, cells, number)?),
        };
        let first = self
            .params
            .iter()
            .position(|d| d.0 == element_name(&n, 0))
            .unwrap_or(self.params.len());
        for k in 0..cells {
            let e = element_name(&n, k);
            if let Some(u) = self.units.get(&n).copied() {
                self.units.insert(e.clone(), u);
            }
            let v = values.as_ref().map_or(value, |v| v[k]);
            self.params.push((e, v, number));
        }
        self.array_params.push(ArrayParam {
            name: n.clone(),
            cells,
            first,
        });
        self.arrays.insert(n, dims);
        Ok(())
    }

    /// An array parameter's values from a file: the column named after
    /// it, or its only column; a value per cell, in the cells' order, in
    /// the parameter's unit.
    fn file_values(
        &self,
        csv: &StartCsv,
        n: &str,
        cells: usize,
        number: usize,
    ) -> Result<Vec<f64>> {
        let col = csv
            .columns
            .iter()
            .find(|c| c.0 == n)
            .or(if csv.columns.len() == 1 {
                csv.columns.first()
            } else {
                None
            })
            .ok_or_else(|| {
                definition_error(number, 1, format!("{} has no column '{n}'", csv.path))
            })?;
        if col.2.len() != cells {
            return Err(definition_error(
                number,
                1,
                format!(
                    "{} has {} values of {n}, for {cells} cells",
                    csv.path,
                    col.2.len()
                ),
            ));
        }
        let f = match (&col.1, self.units.get(n)) {
            (Some(u), Some(want)) => {
                let given = read_unit(u, number, 1)?;
                if given.dim != want.dim {
                    return Err(definition_error(
                        number,
                        1,
                        format!("{}: '{n}' is in {u}, which is not {n}'s unit", csv.path),
                    ));
                }
                given.scale / want.scale
            }
            _ => 1.0,
        };
        Ok(col.2.iter().map(|v| v * f).collect())
    }

    /// `input F [N], q[x] [W/m^3]`, `names` after `input`.
    fn input(&mut self, number: usize, names: &str) -> Result<()> {
        // `input F [N] = 0`: an input with a default (ADR 0115), a
        // parameter a wire may feed.
        if names.contains('=') {
            let head = names.split_once('=').map_or(names, |(h, _)| h);
            if head.contains(',') {
                return Err(definition_error(
                    number,
                    1,
                    "an input with a default is one name: 'input F [N] = 0'",
                ));
            }
            let before = self.params.len();
            self.param(number, names)?;
            if self.params.len() != before + 1 {
                return Err(definition_error(
                    number,
                    1,
                    "an input with a default is one number, not an array: 'input F [N] = 0'",
                ));
            }
            let name = self.params[before].0.clone();
            self.input_params.push(name);
            return Ok(());
        }
        for item in split_top(names)
            .into_iter()
            .filter(|n| !n.trim().is_empty())
        {
            let (item, array) = split_dims(item, &self.axes, number)?;
            let (item, unit) = name_and_unit(&item);
            // Names may also be separated by spaces (no units then).
            let parts: Vec<&str> = item.split(' ').filter(|n| !n.is_empty()).collect();
            if (unit.is_some() || array.is_some()) && parts.len() != 1 {
                return Err(definition_error(
                    number,
                    1,
                    "separate inputs with commas when giving units or grids: 'input F [N], q[x] [W/m^3]'",
                ));
            }
            if let Some(u) = unit {
                self.units.insert(item.clone(), read_unit(&u, number, 1)?);
            }
            for n in parts {
                if !self.free(n) {
                    return Err(definition_error(
                        number,
                        1,
                        format!("'{n}' cannot be an input name"),
                    ));
                }
                if self.inputs.iter().any(|i| i == n) {
                    return Err(definition_error(
                        number,
                        1,
                        format!("'{n}' is an input twice"),
                    ));
                }
                self.inputs.push(n.to_string());
                if let Some(dims) = &array {
                    self.arrays.insert(n.to_string(), dims.clone());
                }
            }
        }
        Ok(())
    }

    /// An equation's unit, written after it: its left side's (ADR 0049).
    fn equation_unit(&mut self, number: usize, eq: &EquationLine) -> Result<()> {
        let Some((unit, column)) = eq.unit else {
            return Ok(());
        };
        match &eq.lhs {
            None => {
                return Err(definition_error(
                    number,
                    column,
                    "a unit after an equation is that of the name on its left; here there is \
                     an expression",
                ))
            }
            Some(Lhs::State(n)) => self.rates.push((n.clone(), unit, number, column)),
            Some(Lhs::Map(n) | Lhs::Defined(n)) => {
                if let Some(d) = self.units.get(n).filter(|d| d.dim != unit.dim) {
                    return Err(definition_error(
                        number,
                        column,
                        format!("{n} is declared in {d}, not {unit}"),
                    ));
                }
                self.units.entry(n.clone()).or_insert(unit);
            }
        }
        Ok(())
    }
}

/// The kind of block the equations' left sides make (ADR 0019).
fn kind_of(equations: &[(usize, &EquationLine)]) -> Result<Kind> {
    if equations.is_empty() {
        return Err(SimError::InvalidDefinition(
            "no equations: write lines like 'dx/dt = -k*x', 'x[n+1] = r*x*(1 - x)' or 'y = a*x^2'"
                .into(),
        ));
    }
    let continuous = equations
        .iter()
        .find(|s| matches!(s.1.lhs, Some(Lhs::State(_))));
    let map = equations
        .iter()
        .find(|s| matches!(s.1.lhs, Some(Lhs::Map(_))));
    match (continuous, map) {
        (Some(_), Some(m)) => Err(definition_error(
            m.0,
            1,
            "a block is either continuous (dx/dt) or a map (x[n+1]), not both",
        )),
        (Some(_), None) => Ok(Kind::Continuous),
        (None, Some(_)) => Ok(Kind::Map),
        (None, None) => Ok(Kind::Formulas),
    }
}

/// A rate's unit gives its state's (ADR 0049), where the state has none.
fn units_from_rates(
    rates: &[(String, Unit, usize, usize)],
    units: &mut std::collections::HashMap<String, Unit>,
) -> Result<()> {
    for (n, rate, number, column) in rates {
        let from_rate = *rate * Unit::SECOND;
        match units.get(n) {
            Some(x) if x.dim != from_rate.dim => {
                return Err(definition_error(
                    *number,
                    *column,
                    format!(
                        "d{n}/dt is in {rate}, so {n} would be in {}, but {n} is in {x}",
                        Unit::new(from_rate.dim.0, 1.0)
                    ),
                ));
            }
            Some(_) => {}
            None => {
                // A unit without a name (km/h times s) becomes SI.
                let named = !from_rate
                    .to_string()
                    .starts_with(|c: char| c.is_ascii_digit());
                let x = if named {
                    from_rate
                } else {
                    Unit::new(from_rate.dim.0, 1.0)
                };
                units.insert(n.clone(), x);
            }
        }
    }
    Ok(())
}

/// The lines after the axes, in written order: the names they
/// introduce, the edges, the rules and the equations as read.
fn read_names<'a>(
    statements: &'a [Statement],
    grid: &'a [Axis],
    units: std::collections::HashMap<String, Unit>,
) -> Result<Names<'a>> {
    let axes = axis_names(grid);
    let mut names = Names {
        grid,
        // An axis is over itself.
        arrays: axes
            .iter()
            .enumerate()
            .map(|(i, a)| (a.to_string(), vec![i]))
            .collect(),
        axes,
        units,
        inputs: Vec::new(),
        params: Vec::new(),
        input_params: Vec::new(),
        states: Vec::new(),
        unknowns: Vec::new(),
        array_params: Vec::new(),
        edges: Vec::new(),
        rules: Vec::new(),
        rates: Vec::new(),
        equations: Vec::new(),
    };
    let solves = statements
        .iter()
        .any(|s| matches!(s, Statement::Unknown { .. }));
    for s in statements {
        match s {
            Statement::Blank
            | Statement::Grid { .. }
            | Statement::Table { .. }
            | Statement::Edges { .. }
            | Statement::Cells { .. }
            | Statement::Sides { .. }
            | Statement::Start { .. } => {}
            Statement::Rule { read } => names.rules.push(as_read(read)?.clone()),
            Statement::Edge { line, text, rest } => {
                let edges = read_edges(text, rest, *line, &names.axes)?;
                names.edges.extend(edges);
            }
            Statement::State { line, text, rest } => names.state(*line, text, rest)?,
            Statement::Unknown { line, text, rest } => names.unknown(*line, text, rest)?,
            Statement::Param { line, rest } => names.param(*line, rest)?,
            Statement::Input { line, rest } => names.input(*line, rest)?,
            Statement::Equation { line, read } => {
                let eq = as_read(read)?;
                if eq.lhs.is_none() && !solves {
                    return Err(eq.unnamed(*line));
                }
                names.equation_unit(*line, eq)?;
                names.equations.push((*line, eq));
            }
        }
    }
    Ok(names)
}

/// The equations, parsed: those giving what their left side names, and
/// those the unknowns are found from, whose left side is an expression or
/// a name `known` by another line.
fn parse_equations(
    kind: Kind,
    sides: &[(usize, &EquationLine)],
    solves: bool,
    known: &dyn Fn(&str) -> bool,
) -> Result<(Vec<Line>, Vec<Implicit>)> {
    let mut equations: Vec<Line> = Vec::new();
    let mut implicit = Vec::new();
    for &(number, eq) in sides {
        // In maps, x[n] is the current value: blank out "[n]" so columns stay put.
        let read = |text: &str, offset: usize| {
            let text = if kind == Kind::Map {
                text.replace("[n]", "   ")
            } else {
                text.to_string()
            };
            parse(&text).map_err(|e| definition_error(number, offset + e.column, e.message))
        };
        let ast = read(&eq.rhs, eq.offset)?;
        let defined = |n: &str| {
            equations
                .iter()
                .any(|l| matches!(&l.lhs, Lhs::Defined(m) if m == n))
        };
        match &eq.lhs {
            Some(lhs) if !(solves && matches!(lhs, Lhs::Defined(n) if known(n) || defined(n))) => {
                equations.push(Line {
                    number,
                    offset: eq.offset,
                    lhs: lhs.clone(),
                    ast,
                })
            }
            _ => implicit.push(Implicit {
                number,
                sides: [(read(&eq.left, 0)?, 0), (ast, eq.offset)],
            }),
        }
    }
    Ok((equations, implicit))
}

/// Read what the statements declare, in the language's order: the
/// `cells` lines, the `start` lines, the axes in written order, then
/// every other line in written order. `rows` gives each table's rows
/// when the block is compiled again for them.
pub(super) fn declare(
    statements: &[Statement],
    rows: &std::collections::BTreeMap<String, usize>,
) -> Result<Declared> {
    let starts = read_starts(statements, rows)?;
    let mut units = Default::default();
    let (grid, start_rows) = read_axes(statements, &starts, rows, &mut units)?;
    check_starts(&grid, &starts)?;

    // Then the left-hand sides, which decide the kind of block, and
    // the declarations.
    let Names {
        axes,
        mut units,
        inputs,
        params,
        input_params,
        states: state_lines,
        unknowns: unknown_lines,
        mut arrays,
        array_params,
        edges,
        mut rules,
        rates,
        equations: sides,
        ..
    } = read_names(statements, &grid, units)?;
    let kind = kind_of(&sides)?;
    // In a block with unknowns a line whose left side is not a new name
    // is an equation for them (ADR 0127 point 1).
    let is_state = |n: &str| {
        sides
            .iter()
            .any(|s| matches!(&s.1.lhs, Some(Lhs::State(m) | Lhs::Map(m)) if m == n))
            || state_lines.iter().any(|s| s.0 == n)
    };
    let (mut equations, implicit) =
        parse_equations(kind, &sides, !unknown_lines.is_empty(), &|n| {
            unknown_lines.iter().any(|u| u.0 == n)
                || is_state(n)
                || n == "t"
                || inputs.iter().any(|i| i == n)
                || params.iter().any(|p| p.0 == n)
                || array_params.iter().any(|a| a.name == n)
                || axes.contains(&n)
        })?;
    let mut unknowns = Vec::new();
    for (name, line, from) in unknown_lines {
        let clash = equations
            .iter()
            .any(|l| matches!(&l.lhs, Lhs::State(n) | Lhs::Map(n) | Lhs::Defined(n) if *n == name))
            || inputs.contains(&name)
            || params.iter().any(|p| p.0 == name)
            || array_params.iter().any(|a| a.name == name)
            || state_lines.iter().any(|s| s.0 == name);
        if clash {
            return Err(definition_error(
                line,
                1,
                format!("'{name}' is defined twice"),
            ));
        }
        let from = match from {
            Some((src, number, col)) => Some((
                parse(&src).map_err(|e| definition_error(number, col + e.column - 1, e.message))?,
                col,
            )),
            None => None,
        };
        unknowns.push(UnknownDecl { name, line, from });
    }

    // Names of states and defined quantities, checked for clashes; each
    // state with its equation.
    let mut states: Vec<(String, usize)> = Vec::new();
    let mut defined: Vec<String> = unknowns.iter().map(|u| u.name.clone()).collect();
    let mut places = vec![0; equations.len()];
    for (k, line) in equations.iter().enumerate() {
        let n = match &line.lhs {
            Lhs::State(n) | Lhs::Map(n) | Lhs::Defined(n) => n,
        };
        if n == "t" || is_reserved(n) {
            return Err(definition_error(
                line.number,
                1,
                format!("'{n}' is a reserved name"),
            ));
        }
        if states.iter().any(|s| &s.0 == n)
            || defined.contains(n)
            || inputs.contains(n)
            || axes.contains(&n.as_str())
            || array_params.iter().any(|a| &a.name == n)
        {
            return Err(definition_error(
                line.number,
                1,
                format!("'{n}' is defined twice"),
            ));
        }
        match &line.lhs {
            Lhs::State(_) | Lhs::Map(_) => states.push((n.clone(), k)),
            Lhs::Defined(_) => {
                places[k] = defined.len();
                defined.push(n.clone());
            }
        }
    }
    // States over tables' rows after the others: the block keeps them
    // in its tables, the rest in its fixed state (ADR 0079).
    states.sort_by_key(|(n, _)| row_table(&arrays, &grid, n).is_some());
    for (i, (_, k)) in states.iter().enumerate() {
        places[*k] = i;
    }
    let states: Vec<String> = states.into_iter().map(|s| s.0).collect();
    // Every declared state has dynamics.
    let mut state_decls = Vec::new();
    for (n, number, init) in state_lines {
        let Some(state) = states.iter().position(|s| *s == n) else {
            let how = if defined.contains(&n) {
                format!("'{n}' is defined by '{n} = …', so it is not a state")
            } else {
                format!("{n} is declared as a state but no line gives d{n}/dt or {n}[n+1]")
            };
            return Err(definition_error(number, 1, how));
        };
        state_decls.push(StateDecl {
            name: n,
            line: number,
            state,
            array: init.is_some(),
            init: init.flatten(),
        });
    }
    units_from_rates(&rates, &mut units)?;
    let own_dt = [&states, &defined, &inputs]
        .into_iter()
        .any(|names| names.iter().any(|n| n == "dt"))
        || params.iter().any(|p| p.0 == "dt")
        || array_params.iter().any(|a| a.name == "dt")
        || axes.contains(&"dt");
    let steps = !own_dt && (kind == Kind::Map || !rules.is_empty());
    if kind != Kind::Map && !own_dt {
        no_dt(kind, &equations, &implicit, &unknowns)?;
    }
    let draws = name_draws(
        kind,
        &grid,
        &mut equations,
        &implicit,
        &unknowns,
        &edges,
        &mut rules,
        &mut arrays,
    )?;
    Ok(Declared {
        grid,
        start_rows,
        starts,
        units,
        kind,
        unknowns,
        implicit,
        equations,
        places,
        states,
        defined,
        inputs,
        params,
        input_params,
        state_decls,
        arrays,
        array_params,
        edges,
        rules,
        draws,
        steps,
    })
}

/// `dt`, where no line declares it, is the step of maps and rules: rates
/// and formulas have none, and it is not a parameter like another
/// undeclared name, which would be 1 (ADR 0128).
fn no_dt(
    kind: Kind,
    equations: &[Line],
    implicit: &[Implicit],
    unknowns: &[UnknownDecl],
) -> Result<()> {
    let what = match kind {
        Kind::Continuous => "a block with rates (dx/dt)",
        _ => "a block without states",
    };
    let mut all: Vec<(usize, usize, &Ast)> = Vec::new();
    all.extend(equations.iter().map(|l| (l.number, l.offset, &l.ast)));
    for i in implicit {
        all.extend(i.sides.iter().map(|(ast, at)| (i.number, *at, ast)));
    }
    for u in unknowns {
        all.extend(u.from.iter().map(|(ast, col)| (u.line, col - 1, ast)));
    }
    for (line, offset, ast) in all {
        if let Some((_, c)) = ast.names().iter().find(|n| n.0 == "dt") {
            return Err(definition_error(
                line,
                offset + c,
                format!(
                    "'dt' is the step of maps (x[n+1] = …) and of rules, and the equations of \
                     {what} do not see it; for a value of your own declare it: 'param dt = 1'"
                ),
            ));
        }
    }
    Ok(())
}

/// The random numbers the lines draw, each named where it stands (ADR
/// 0128 point 1): in the equations of maps and in their rules.
#[allow(clippy::too_many_arguments)]
fn name_draws(
    kind: Kind,
    grid: &[Axis],
    equations: &mut [Line],
    implicit: &[Implicit],
    unknowns: &[UnknownDecl],
    edges: &[EdgeLine],
    rules: &mut [RuleLine],
    shapes: &mut Shapes,
) -> Result<Vec<DrawDecl>> {
    let why = match kind {
        Kind::Map => "random numbers are not drawn here: draw them in a line above (r = uniform()) and use r",
        Kind::Continuous => "a block with rates (dx/dt) draws random numbers only for starting values: noise in a rate needs a method of its own; draw in a block of maps (x[n+1] = …) and connect it",
        Kind::Formulas => "a block without states does not draw random numbers: draw them in a block of maps (x[n+1] = …) and connect it",
    };
    let none = |ast: &Ast, line: usize, offset: usize| {
        draws::refuse(ast, why).map_err(|(c, m)| definition_error(line, offset + c, m))
    };
    for a in grid {
        none(&a.lo, a.line, 0)?;
        none(&a.hi, a.line, 0)?;
    }
    for i in implicit {
        for (ast, at) in &i.sides {
            none(ast, i.number, *at)?;
        }
    }
    for u in unknowns {
        if let Some((ast, col)) = &u.from {
            none(ast, u.line, col - 1)?;
        }
    }
    for e in edges {
        if let EdgeKind::Value(ast) | EdgeKind::Gradient(ast) = &e.kind {
            none(ast, e.line, e.column - 1)?;
        }
    }
    let mut out = Vec::new();
    for l in equations {
        if kind != Kind::Map {
            none(&l.ast, l.number, l.offset)?;
            continue;
        }
        let (Lhs::State(n) | Lhs::Map(n) | Lhs::Defined(n)) = &l.lhs;
        draws::name(&mut l.ast, n, grid, &mut out, shapes)
            .map_err(|(c, m)| definition_error(l.number, l.offset + c, m))?;
    }
    // A rule by what it does to which table, and which of those it is.
    let mut seen: Vec<String> = Vec::new();
    for r in rules {
        let what = format!("{:?} {}", r.kind, r.table).to_lowercase();
        let which = seen.iter().filter(|s| **s == what).count() + 1;
        let line = format!("{what} {which}");
        seen.push(what);
        let given = r.add.iter_mut().flat_map(|a| &mut a.1);
        let values = given.map(|(_, ast, col)| (ast, *col));
        for (ast, col) in std::iter::once((&mut r.cond, r.cond_column)).chain(values) {
            if kind != Kind::Map {
                none(ast, r.line, col - 1)?;
                continue;
            }
            draws::name(ast, &line, grid, &mut out, shapes)
                .map_err(|(c, m)| definition_error(r.line, col + c - 1, m))?;
        }
    }
    Ok(out)
}

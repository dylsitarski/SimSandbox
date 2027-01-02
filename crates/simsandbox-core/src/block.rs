//! The Block contract.
//!
//! See `docs/decisions/0002-layered-block-contract.md`. In short:
//!
//! - Every Block implements the required [`Block`] trait, which is enough for
//!   the co-simulation master to step it as a black box.
//! - Optional capability traits ([`Equations`], [`Memory`], [`Derivatives`],
//!   [`Realtime`], [`GeneratedCode`]) are exposed through the `as_*` accessors. The kernel checks
//!   them to decide how to schedule a Block, e.g. fusing equation Blocks of the
//!   same domain into one system.
//! - The kernel owns Block state as a flat `[f64]` slice so snapshots, rewind
//!   and saving work the same for every native Block.
//! - Each Block runs one chosen *method*, labelled for speed and accuracy.

use crate::table::{Table, TableSpec};
use crate::units::Unit;
use crate::Result;
use std::time::Duration;

/// How a Block is fused with its neighbours. Blocks in the same domain can be
/// merged into one problem; different domains meet through the master.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Domain {
    Equations,
    Agents,
    External,
}

/// Speed class of a method (see the plan's "Method classification").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpeedClass {
    /// Keeps a 30–60 fps loop and accepts live input.
    RealTime,
    /// Seconds to minutes; change a parameter, then rerun.
    Responsive,
    /// Hours or more; runs as a job.
    Batch,
}

/// Accuracy class of a method.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccuracyClass {
    /// Right behaviour; numbers not to be trusted.
    Qualitative,
    /// Numerically controlled, not yet checked for this case.
    Quantitative,
    /// Error estimated for this case; benchmarks pass.
    Verified,
}

/// Where a block's results are the same bits (ADR 0082), the least
/// last. Every block SimSandbox computes is exact.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Exactness {
    /// On any machine and number of cores.
    #[default]
    Exact,
    /// On this machine, with what is installed on it.
    ExactHere,
    /// Nowhere: two runs may differ.
    Approximate,
}

impl Exactness {
    /// As a line of labels says it.
    pub fn text(self) -> &'static str {
        match self {
            Self::Exact => "Exact",
            Self::ExactHere => "Exact on one machine",
            Self::Approximate => "Not repeatable to the bit",
        }
    }
}

/// The speed and accuracy labels a method carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodLabels {
    pub speed: SpeedClass,
    pub accuracy: AccuracyClass,
}

impl MethodLabels {
    /// Labels of a composite model: as slow as its slowest method and capped
    /// by its least accurate method.
    pub fn combine(labels: impl IntoIterator<Item = MethodLabels>) -> Option<MethodLabels> {
        labels.into_iter().reduce(|a, b| MethodLabels {
            speed: a.speed.max(b.speed),
            accuracy: a.accuracy.min(b.accuracy),
        })
    }
}

/// The method a Block is currently running.
#[derive(Debug, Clone, PartialEq)]
pub struct MethodSpec {
    pub name: String,
    pub labels: MethodLabels,
    /// For an explicit method of fixed steps, the largest product of the
    /// communication step and a rate of decay (1/s) it stays stable at;
    /// `None` for methods with no such limit.
    pub stable_to: Option<f64>,
    /// Its labels are what a plugin's author says (ADR 0123 point 11), not
    /// SimSandbox's own.
    pub stated: bool,
}

impl MethodSpec {
    pub fn new(name: &str, speed: SpeedClass, accuracy: AccuracyClass) -> Self {
        Self {
            name: name.into(),
            labels: MethodLabels { speed, accuracy },
            stable_to: None,
            stated: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Causality {
    Input,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Scalar,
    Vector(usize),
    /// A field on a regular grid, `nx` by `ny` values, stored row by row
    /// (`ny` = 1 for a line of cells). Views show it as a whole (ADR 0015).
    Grid {
        nx: usize,
        ny: usize,
    },
    /// `count` points of `dim` coordinates each, stored point by point.
    Points {
        count: usize,
        dim: usize,
    },
    /// Points of `dim` values each whose number changes from step to step,
    /// such as the positions of a population (ADR 0034). Such ports take no
    /// room in the fixed input and output arrays; their values are in
    /// [`StepIo::population_inputs`] and [`StepIo::population_outputs`].
    Population {
        dim: usize,
    },
    /// A value (or `dim` values) per row of a table whose rows change
    /// between steps (ADR 0079): its frames carry the rows' ids and the
    /// table's structure version with the values ([`crate::table::RowsFrame`]).
    /// Like a population it takes no room in the fixed arrays.
    Rows {
        dim: usize,
    },
    /// Values over three or more axes, `dims` cells along each (the first
    /// varying fastest), up to [`MAX_PORT_AXES`] (ADR 0081). Fewer axes
    /// are a [`Shape::Grid`]: [`Shape::of_axes`] gives the canonical one.
    Tensor {
        rank: usize,
        dims: [usize; MAX_PORT_AXES],
    },
}

/// The most axes a port has (ADR 0081).
pub const MAX_PORT_AXES: usize = 8;

/// The length of one axis of a shape (ADR 0081): a number of cells, or a
/// table's rows, whose number changes between steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AxisLen {
    Cells(usize),
    Rows,
}

impl Shape {
    /// Whether an output of this shape feeds an input of `other`: the same,
    /// or a vector and a line of the same length, which hold the same
    /// numbers in the same order.
    pub fn feeds(&self, other: &Shape) -> bool {
        let line = |s: &Shape| match *s {
            Shape::Vector(n) => Shape::of_axes(&[n]),
            s => s,
        };
        line(self) == line(other)
    }

    /// The canonical shape over axes of these lengths, the first varying
    /// fastest (ADR 0081): none is a scalar, one or two a grid (a line
    /// when one), more a tensor.
    ///
    /// # Panics
    /// With more than [`MAX_PORT_AXES`] axes.
    pub fn of_axes(dims: &[usize]) -> Self {
        match *dims {
            [] => Shape::Scalar,
            [nx] => Shape::Grid { nx, ny: 1 },
            [nx, ny] => Shape::Grid { nx, ny },
            _ => {
                assert!(dims.len() <= MAX_PORT_AXES, "at most {MAX_PORT_AXES} axes");
                let mut d = [1; MAX_PORT_AXES];
                d[..dims.len()].copy_from_slice(dims);
                Shape::Tensor {
                    rank: dims.len(),
                    dims: d,
                }
            }
        }
    }

    /// Its axes, the first varying fastest (ADR 0081): a vector's
    /// components; a grid's x then y (one axis for a line); points' values
    /// then the points; a population's values then its rows.
    pub fn axes(&self) -> Vec<AxisLen> {
        use AxisLen::{Cells, Rows};
        match *self {
            Shape::Scalar => Vec::new(),
            Shape::Vector(n) => vec![Cells(n)],
            Shape::Grid { nx, ny: 1 } => vec![Cells(nx)],
            Shape::Grid { nx, ny } => vec![Cells(nx), Cells(ny)],
            Shape::Points { count, dim } => vec![Cells(dim), Cells(count)],
            Shape::Population { dim } => vec![Cells(dim), Rows],
            Shape::Rows { dim: 1 } => vec![Rows],
            Shape::Rows { dim } => vec![Cells(dim), Rows],
            Shape::Tensor { rank, dims } => dims[..rank].iter().map(|&n| Cells(n)).collect(),
        }
    }

    /// The axes' lengths in cells, for a shape of fixed size.
    pub fn dims(&self) -> Option<Vec<usize>> {
        self.axes()
            .into_iter()
            .map(|a| match a {
                AxisLen::Cells(n) => Some(n),
                AxisLen::Rows => None,
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        match self {
            Shape::Scalar => 1,
            Shape::Vector(n) => *n,
            Shape::Grid { nx, ny } => nx * ny,
            Shape::Points { count, dim } => count * dim,
            Shape::Tensor { rank, dims } => dims[..*rank].iter().product(),
            // Not in the fixed arrays.
            Shape::Population { .. } | Shape::Rows { .. } => 0,
        }
    }

    /// Fields and point sets are recorded and shown as a whole, not as one
    /// signal per element.
    pub fn is_field(&self) -> bool {
        matches!(
            self,
            Shape::Grid { .. }
                | Shape::Points { .. }
                | Shape::Population { .. }
                | Shape::Rows { .. }
                | Shape::Tensor { .. }
        )
    }

    /// The number of values changes from step to step.
    pub fn is_variable(&self) -> bool {
        matches!(self, Shape::Population { .. } | Shape::Rows { .. })
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A shape for messages: `scalar`, or its axes' lengths (`3 × 4`, `rows`),
/// with what kind of shape it is.
pub fn describe_shape(shape: &Shape) -> String {
    let axes: Vec<String> = shape
        .axes()
        .iter()
        .map(|a| match a {
            AxisLen::Cells(n) => n.to_string(),
            AxisLen::Rows => "rows".into(),
        })
        .collect();
    let kind = match shape {
        Shape::Scalar => return "scalar".into(),
        Shape::Vector(_) => "vector",
        Shape::Grid { ny: 1, .. } => "line",
        Shape::Grid { .. } => "grid",
        Shape::Points { .. } => "points",
        Shape::Population { .. } => "population",
        Shape::Rows { .. } => "rows",
        Shape::Tensor { .. } => "axes",
    };
    format!("{kind} {}", axes.join(" × "))
}

/// A typed, unit-aware port. Signal (causal) ports only in v0; physical
/// (acausal) ports arrive with the equation-domain compiler.
#[derive(Debug, Clone, PartialEq)]
pub struct PortSpec {
    pub name: String,
    pub causality: Causality,
    pub unit: Unit,
    pub shape: Shape,
    /// Its axes' names, in [`Shape::axes`] order (ADR 0081), as its Block
    /// calls them (`x`, `feature`, `run`); empty when the Block does not
    /// name them. Names belong to the Block: wires do not compare them.
    pub axis_names: Vec<String>,
    /// The outputs whose cells this output gives the positions of, along
    /// one grid axis (ADR 0024), e.g. a rod's `position` for its
    /// `temperature`; an axis of typed equations (ADR 0060) for every
    /// array on its grid.
    pub coordinate: Vec<CoordinateOf>,
    /// For an output: the inputs of its Block it depends on at the same
    /// instant (direct feedthrough, ADR 0040). Empty if it depends on state
    /// and parameters only.
    pub feedthrough: Vec<String>,
    /// For an output: the parameters it depends on at the same instant, so
    /// a parameter driven by a wire feeds through to it (ADR 0075).
    /// `None` when the Block does not say: then every parameter, unless the
    /// output copies the state (`state`).
    pub param_feedthrough: Option<Vec<String>>,
    /// For an output: its values are the Block's state from this offset,
    /// exactly, so rewind snapshots need not keep them (ADR 0063). The
    /// kernel checks it at every snapshot and keeps them if not.
    pub state: Option<usize>,
    /// For an output of a mesh's cells (ADR 0085, ADR 0086): how to draw
    /// it. Its rows are the cells, each its corners as ids of its points.
    pub mesh: Option<MeshOf>,
    /// The group naming and ordering it among its Block's ports, such as a
    /// mechanism's `joints` (ADR 0109); `None` if ungrouped.
    pub group: Option<String>,
    /// What it carries, in a sentence; empty if not said (ADR 0109).
    pub description: String,
    /// Whether its Block type suggests showing it on the Block's node,
    /// where the model does not say (ADR 0115 point 5).
    pub shown: bool,
}

/// How a mesh's cells are drawn (ADR 0086): structure only, no geometry
/// beyond the corners' order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshOf {
    /// The cells' shape as written (`triangle`, `hexa`, `box 3`).
    pub shape: String,
    /// 2: each cell drawn filled; 3: the mesh's outer surface.
    pub dim: usize,
    /// The polygons drawn of each cell, as places among its corners in
    /// order around: the cell itself in 2D, each of its sides in 3D.
    pub faces: Vec<Vec<usize>>,
    /// The outputs of the same Block giving its points' coordinates, one
    /// per dimension, each over the points' rows.
    pub coordinates: Vec<String>,
}

/// What an output is a coordinate of: another output of the same Block, of
/// the same shape, along grid axis `axis` (0 = x, 1 = y).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoordinateOf {
    pub port: String,
    pub axis: usize,
}

impl PortSpec {
    pub fn input(name: &str, unit: Unit, shape: Shape) -> Self {
        Self {
            name: name.into(),
            causality: Causality::Input,
            unit,
            shape,
            axis_names: Vec::new(),
            coordinate: Vec::new(),
            feedthrough: Vec::new(),
            param_feedthrough: None,
            state: None,
            mesh: None,
            group: None,
            description: String::new(),
            shown: true,
        }
    }

    /// Not suggested for its node: shown only where the model says or a
    /// wire needs it (ADR 0115 point 5).
    pub fn hidden(mut self) -> Self {
        self.shown = false;
        self
    }

    /// Put it in a group (ADR 0109).
    pub fn grouped(mut self, group: &str) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Say what it carries (ADR 0109).
    pub fn described(mut self, description: &str) -> Self {
        self.description = description.into();
        self
    }

    /// Name its axes, in [`Shape::axes`] order (ADR 0081).
    pub fn axes_named(mut self, names: &[&str]) -> Self {
        self.axis_names = names.iter().map(|n| n.to_string()).collect();
        self
    }

    /// Declare this output a mesh's cells (ADR 0086).
    pub fn mesh_of(mut self, mesh: MeshOf) -> Self {
        self.mesh = Some(mesh);
        self
    }

    /// Declare that this output depends on these inputs at the same
    /// instant (direct feedthrough, ADR 0040).
    pub fn depends_on(mut self, inputs: &[&str]) -> Self {
        self.feedthrough = inputs.iter().map(|i| i.to_string()).collect();
        self
    }

    /// Declare the parameters this output depends on at the same instant
    /// (ADR 0075); without it, every parameter but for state copies.
    pub fn depends_on_params(mut self, params: &[&str]) -> Self {
        self.param_feedthrough = Some(params.iter().map(|p| p.to_string()).collect());
        self
    }

    /// Whether this output depends on parameter `name` at the same instant:
    /// as declared, or, undeclared, unless it copies the state (ADR 0075).
    pub fn reads_param(&self, name: &str) -> bool {
        match &self.param_feedthrough {
            Some(list) => list.iter().any(|p| p == name),
            None => self.state.is_none(),
        }
    }

    /// Declare this output a coordinate of output `port` along grid axis
    /// `axis` (ADR 0024); call again for each output it is a coordinate of.
    pub fn coordinate_of(mut self, port: &str, axis: usize) -> Self {
        self.coordinate.push(CoordinateOf {
            port: port.into(),
            axis,
        });
        self
    }

    /// An output whose values are the Block's state from `offset`.
    pub fn from_state(mut self, offset: usize) -> Self {
        self.state = Some(offset);
        self
    }

    pub fn output(name: &str, unit: Unit, shape: Shape) -> Self {
        Self {
            name: name.into(),
            causality: Causality::Output,
            unit,
            shape,
            axis_names: Vec::new(),
            coordinate: Vec::new(),
            feedthrough: Vec::new(),
            param_feedthrough: None,
            state: None,
            mesh: None,
            group: None,
            description: String::new(),
            shown: true,
        }
    }
}

/// A named, unit-aware parameter. Interfaces generate an entry field for each
/// one, plus an optional slider.
///
/// The suggested range is a hint for the slider's initial range, not a limit:
/// any finite value is accepted (ADR 0011).
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSpec {
    pub name: String,
    pub unit: Unit,
    pub default: f64,
    pub suggested_min: f64,
    pub suggested_max: f64,
    pub description: String,
    /// What kind of value it is (ADR 0109). [`ParamRole::Start`] sets
    /// initial state, so a change takes effect when the run restarts
    /// (`Simulator::restart`), not while it runs.
    pub role: ParamRole,
    /// Suggested by its Block type as one that matters, shown first where
    /// its model pins nothing of the Block (ADR 0109).
    pub key: bool,
    /// An input with a default (ADR 0115): a wire may feed it, replacing
    /// its value while wired; unwired it is set as any parameter is. Block
    /// types mark what is expected, not required, to be driven (a
    /// mechanism's forces); a model makes others inputs by listing them.
    pub input: bool,
    /// For an input: whether its Block type suggests showing it on the
    /// Block's node (ADR 0115 point 5).
    pub shown: bool,
}

/// What kind of value a parameter is (ADR 0109), for grouping and
/// explaining; only [`ParamRole::Start`] changes how it acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParamRole {
    /// A physical or model property: masses, damping, rates.
    #[default]
    Property,
    /// Where things are and how big: lengths, points, turns.
    Geometry,
    /// The state it starts from; acts on restart.
    Start,
    /// A design choice: gains, limits, set points.
    Tuning,
    /// How it is computed rather than what is modelled.
    Numerics,
}

impl ParamRole {
    /// Every role, in the order interfaces group them.
    pub const ALL: [ParamRole; 5] = [
        ParamRole::Property,
        ParamRole::Geometry,
        ParamRole::Start,
        ParamRole::Tuning,
        ParamRole::Numerics,
    ];

    /// Its name as written (`as tuning`) and listed by `describe`.
    pub fn name(self) -> &'static str {
        match self {
            ParamRole::Property => "property",
            ParamRole::Geometry => "geometry",
            ParamRole::Start => "start",
            ParamRole::Tuning => "tuning",
            ParamRole::Numerics => "numerics",
        }
    }

    /// The role of a name, if it is one.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }
}

impl ParamSpec {
    /// A parameter with no description that does not set initial state;
    /// `suggested` is the slider's initial range.
    pub fn new(name: &str, unit: Unit, default: f64, suggested: [f64; 2]) -> Self {
        Self {
            name: name.into(),
            unit,
            default,
            suggested_min: suggested[0],
            suggested_max: suggested[1],
            description: String::new(),
            role: ParamRole::Property,
            key: false,
            input: false,
            shown: true,
        }
    }

    /// Make it an input with a default (ADR 0115): a wire may feed it.
    pub fn as_input(mut self) -> Self {
        self.input = true;
        self
    }

    /// An input not suggested for its node (ADR 0115 point 5).
    pub fn hidden(mut self) -> Self {
        self.shown = false;
        self
    }

    pub fn described(mut self, description: &str) -> Self {
        self.description = description.into();
        self
    }

    /// Declare that it sets initial state (applied on restart).
    pub fn sets_initial_state(mut self) -> Self {
        self.role = ParamRole::Start;
        self
    }

    /// Give it a role (ADR 0109).
    pub fn role(mut self, role: ParamRole) -> Self {
        self.role = role;
        self
    }

    /// Suggest it as one that matters (ADR 0109).
    pub fn key(mut self) -> Self {
        self.key = true;
        self
    }

    /// Whether it sets initial state, acting on restart: its role is
    /// [`ParamRole::Start`].
    pub fn initial_condition(&self) -> bool {
        self.role == ParamRole::Start
    }
}

/// How a Block advances in time. Continuous time with events is the general
/// case (as in FMI 3.0); the others are special cases.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum TimeSemantics {
    #[default]
    Continuous,
    FixedStep {
        dt: f64,
    },
    DiscreteEvent,
    Stateless,
}

/// Everything the kernel needs to know about a Block before running it.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockSpec {
    pub name: String,
    /// What the Block is, in a sentence or two: a typed-equations block's
    /// leading comment lines (ADR 0109); empty if not said.
    pub summary: String,
    pub domain: Domain,
    pub ports: Vec<PortSpec>,
    pub params: Vec<ParamSpec>,
    /// Names of the kernel-owned state variables, in slice order.
    pub states: Vec<String>,
    /// Kernel-owned populations of rows that grow and shrink (ADR 0034).
    pub tables: Vec<TableSpec>,
    pub time: TimeSemantics,
    /// Whether its outputs or next state depend on the time itself, beyond
    /// its state, inputs and parameters (ADR 0083): `Some(false)` for a
    /// block that never reads `t`, so a model of such blocks with only
    /// maps iterates instead of running in time. `None`: not said, as for
    /// most blocks; one without states is then taken to
    /// ([`BlockSpec::reads_t`]).
    pub reads_time: Option<bool>,
    /// The times its outputs change at, known before the run, such as the
    /// sample times of recorded data (ADR 0067 step 4): a model with no
    /// states is evaluated there. `None` for most blocks.
    pub instants: Option<Vec<f64>>,
    /// Where its results are the same bits (ADR 0082).
    pub exactness: Exactness,
    /// The plugins, by name and version, in whose programs on the user's
    /// machine its values are computed (ADR 0126). They start only to
    /// compute: until then the values are NaN.
    pub programs: Vec<String>,
}

/// Built step by step: `BlockSpec::new(name, domain)` then `.input(..)`,
/// `.output(..)`, `.port(..)`, `.param(..)`, `.state(..)`, `.table(..)`
/// and `.time(..)`, each adding to what is there.
impl BlockSpec {
    /// A Block with no ports, parameters, states or tables, in continuous
    /// time, saying nothing of `t` or its instants.
    pub fn new(name: &str, domain: Domain) -> Self {
        Self {
            name: name.into(),
            domain,
            ports: Vec::new(),
            params: Vec::new(),
            states: Vec::new(),
            tables: Vec::new(),
            time: TimeSemantics::default(),
            reads_time: None,
            instants: None,
            summary: String::new(),
            exactness: Exactness::Exact,
            programs: Vec::new(),
        }
    }

    /// Whether its outputs are to be taken as depending on the time: it
    /// says so, or says nothing. An input block that says nothing gives its
    /// own parameters, set between steps (a pointer), and does not.
    pub fn reads_t(&self) -> bool {
        self.reads_time.unwrap_or_else(|| {
            !self.ports.iter().all(|p| {
                let params = p.param_feedthrough.as_ref();
                params.is_some_and(|l| !l.is_empty())
            })
        })
    }

    /// Whether it gives other values as time passes, its inputs held: it
    /// has states or tables, or reads the time (ADR 0124). A model of
    /// blocks that do not is evaluated, not run (ADR 0072), unless one
    /// reads recorded data ([`BlockSpec::instants`]).
    pub fn follows_time(&self) -> bool {
        !self.states.is_empty() || !self.tables.is_empty() || self.reads_t()
    }

    pub fn input(self, name: &str, unit: Unit, shape: Shape) -> Self {
        self.port(PortSpec::input(name, unit, shape))
    }

    pub fn output(self, name: &str, unit: Unit, shape: Shape) -> Self {
        self.port(PortSpec::output(name, unit, shape))
    }

    /// A port with more said of it than `input` or `output` say, such as
    /// its feedthrough (`PortSpec::depends_on`).
    pub fn port(mut self, port: PortSpec) -> Self {
        self.ports.push(port);
        self
    }

    pub fn param(mut self, param: ParamSpec) -> Self {
        self.params.push(param);
        self
    }

    /// The next state variable, in slice order.
    pub fn state(mut self, name: &str) -> Self {
        self.states.push(name.into());
        self
    }

    pub fn table(mut self, table: TableSpec) -> Self {
        self.tables.push(table);
        self
    }

    pub fn time(mut self, time: TimeSemantics) -> Self {
        self.time = time;
        self
    }
}

impl BlockSpec {
    pub fn inputs(&self) -> impl Iterator<Item = &PortSpec> {
        self.ports
            .iter()
            .filter(|p| p.causality == Causality::Input)
    }

    pub fn outputs(&self) -> impl Iterator<Item = &PortSpec> {
        self.ports
            .iter()
            .filter(|p| p.causality == Causality::Output)
    }

    pub fn input_len(&self) -> usize {
        self.inputs().map(|p| p.shape.len()).sum()
    }

    pub fn output_len(&self) -> usize {
        self.outputs().map(|p| p.shape.len()).sum()
    }

    pub fn default_params(&self) -> Vec<f64> {
        self.params.iter().map(|p| p.default).collect()
    }
}

/// Time context for one step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StepContext {
    pub t: f64,
    pub dt: f64,
    /// Steps taken since the run (re)started: 0 for the first.
    pub step: u64,
    /// The Block's random stream ([`crate::random`], ADR 0034).
    pub seed: u64,
}

/// Data for one step. Inputs and outputs are flattened in port order;
/// variable-length ports (`Shape::Population`) have one vector each, in port
/// order among such ports.
pub struct StepIo<'a> {
    pub params: &'a [f64],
    pub inputs: &'a [f64],
    pub state: &'a mut [f64],
    pub outputs: &'a mut [f64],
    /// The Block's tables, in `BlockSpec::tables` order.
    pub tables: &'a mut [Table],
    pub population_inputs: &'a [Vec<f64>],
    pub population_outputs: &'a mut [Vec<f64>],
}

/// The required contract. Enough for the master to step any Block as a black box.
///
/// The smallest complete Block, x' = -k x by Euler steps:
///
/// ```
/// use simsandbox_core::block::*;
/// use simsandbox_core::{graph::Model, sim::Simulator, units::Unit, Result};
///
/// struct Decay { spec: BlockSpec, method: MethodSpec }
///
/// impl Decay {
///     fn new(name: &str) -> Self {
///         let spec = BlockSpec::new(name, Domain::Equations)
///             .param(ParamSpec::new("k", Unit::DIMENSIONLESS, 1.0, [0.0, 10.0]))
///             .state("x")
///             .output("x", Unit::DIMENSIONLESS, Shape::Scalar);
///         let method = MethodSpec::new("euler", SpeedClass::RealTime, AccuracyClass::Qualitative);
///         Self { spec, method }
///     }
/// }
///
/// impl Block for Decay {
///     fn spec(&self) -> &BlockSpec { &self.spec }
///     fn method(&self) -> &MethodSpec { &self.method }
///     fn init(&mut self, _params: &[f64], state: &mut [f64]) -> Result<()> {
///         state[0] = 1.0;
///         Ok(())
///     }
///     fn do_step(&mut self, ctx: StepContext, io: StepIo<'_>) -> Result<()> {
///         io.state[0] -= ctx.dt * io.params[0] * io.state[0];
///         self.compute_outputs(ctx.t + ctx.dt, io)
///     }
///     fn compute_outputs(&self, _t: f64, io: StepIo<'_>) -> Result<()> {
///         io.outputs[0] = io.state[0];
///         Ok(())
///     }
/// }
///
/// let mut model = Model::new();
/// let id = model.add(Box::new(Decay::new("decay")));
/// let mut sim = Simulator::new(model, 0.0)?;
/// sim.step(0.5)?;
/// assert_eq!(sim.output(id, "x").unwrap(), [0.5]);
/// # Ok::<(), simsandbox_core::SimError>(())
/// ```
pub trait Block: Send {
    fn spec(&self) -> &BlockSpec;

    /// The method this Block is currently running, with its labels.
    fn method(&self) -> &MethodSpec;

    /// Set initial state from parameters.
    fn init(&mut self, params: &[f64], state: &mut [f64]) -> Result<()>;

    /// Fill the Block's tables, empty when called, with their first rows
    /// (ADR 0034); `seed` is the Block's random stream. Blocks without
    /// tables need not implement it.
    fn init_tables(&mut self, params: &[f64], seed: u64, tables: &mut [Table]) -> Result<()> {
        let _ = (params, seed, tables);
        Ok(())
    }

    /// Parameter values whose initial state (`init`) is exactly `state`,
    /// if the Block's initial-condition parameters can express it; `None`
    /// otherwise, and then a start state is saved instead (ADR 0042).
    fn initial_params(&self, state: &[f64], params: &[f64]) -> Option<Vec<f64>> {
        let _ = (state, params);
        None
    }

    /// Advance from `ctx.t` to `ctx.t + ctx.dt`, then write outputs.
    fn do_step(&mut self, ctx: StepContext, io: StepIo<'_>) -> Result<()>;

    /// Write outputs for the current state without advancing (used at t0).
    fn compute_outputs(&self, t: f64, io: StepIo<'_>) -> Result<()>;

    fn as_equations(&self) -> Option<&dyn Equations> {
        None
    }
    fn as_memory(&self) -> Option<&dyn Memory> {
        None
    }
    fn as_unknowns(&self) -> Option<&dyn Unknowns> {
        None
    }
    fn as_steady(&self) -> Option<&dyn Steady> {
        None
    }
    fn as_stepped(&self) -> Option<&dyn Stepped> {
        None
    }
    fn as_derivatives(&self) -> Option<&dyn Derivatives> {
        None
    }
    fn as_realtime(&self) -> Option<&dyn Realtime> {
        None
    }
    fn as_generated_code(&self) -> Option<&dyn GeneratedCode> {
        None
    }
    fn as_pictures(&self) -> Option<&dyn Pictures> {
        None
    }
    /// Guards on its state crossed within a step (ADR 0117): the kernel
    /// cuts a fused group's step at each.
    fn as_events(&self) -> Option<&dyn crate::events::Events> {
        None
    }
}

/// Capability: the Block can expose its equations, so the equation domain can
/// fuse it with neighbours into one system solved by one integrator.
///
/// Outputs may depend on the inputs `u` only where their ports declare it
/// (`PortSpec::feedthrough`, ADR 0040); the kernel orders such outputs and
/// solves loops between them.
pub trait Equations {
    /// dx/dt = f(t, x, u, p), every element of `dx` written: integrators
    /// reuse their arrays between steps.
    fn rhs(&self, t: f64, x: &[f64], u: &[f64], p: &[f64], dx: &mut [f64]);
    /// y = g(t, x, u, p)
    fn outputs(&self, t: f64, x: &[f64], u: &[f64], p: &[f64], y: &mut [f64]);
    /// Why an evaluation since the last call of this failed, once: neither
    /// `rhs` nor `outputs` can say so (they write NaN), so the kernel asks
    /// after each step, which then fails (ADR 0123 point 8). `None` for
    /// equations that cannot fail.
    fn failure(&self) -> Option<String> {
        None
    }
}

/// Capability: the Block keeps something between steps beside its state,
/// which the kernel saves with every snapshot and puts back on rewind
/// (ADR 0123 point 5), such as the memory of a code that cannot hand over
/// its state. `init` starts it afresh. Such a Block gives no
/// [`Equations`]: solvers evaluate those any number of times a step.
pub trait Memory {
    fn save(&self) -> Result<Vec<u8>>;
    /// Be as when [`Memory::save`] gave `memory`; given nothing, as where
    /// that failed, its next step fails. An error likewise.
    fn restore(&self, memory: &[u8]) -> Result<()>;
    /// How many bytes it holds beside what it gave, for going back (ADR
    /// 0126 point 5); from now on `most` at most, past which it cannot
    /// save.
    fn beside(&self, most: usize) -> usize {
        let _ = most;
        0
    }
}

/// Capability: the Block solves equations for some of its outputs, and
/// each search starts from the last solution (ADR 0127 point 2). That is
/// what its outputs hold, so nothing else is saved: between steps the
/// kernel gives it its own outputs, in a model that runs in time, and
/// until the next step every evaluation searches from those. `init` starts
/// it afresh. Its [`Equations`] are then still what solvers may evaluate any
/// number of times a step.
pub trait Unknowns {
    /// The outputs it solves for.
    fn ports(&self) -> Vec<String>;
    /// Search from the values in `outputs` from now on; for one that is
    /// not a number, from where the first search starts.
    fn start_from(&self, outputs: &[f64]);
    /// Parameters, by place, with the values with which the first search
    /// would start from `outputs`, where there are any.
    fn start_params(&self, outputs: &[f64]) -> Vec<(usize, f64)>;
}

/// Capability: what the Block gives depends on which step comes next, for
/// it draws random numbers or reads the step's length (ADR 0128).
/// `do_step` has its [`StepContext`]; `init`, `init_tables` and
/// `compute_outputs` are for the step told here.
pub trait Stepped {
    /// Evaluations outside `do_step` are for the step `next` from now on.
    /// The kernel tells before the Block starts, after a rewind, and before
    /// each `do_step`, for the outputs that one writes: there `next` is the
    /// step after it.
    fn before(&self, next: StepContext);
    /// Whether what it gives outside `do_step` reads the step's length: its
    /// outputs are computed again where that changes.
    fn reads_dt(&self) -> bool;
    /// Whether it draws random numbers: another seed then gives another run.
    fn draws(&self) -> bool;
}

/// Capability: the Block gives where a system comes to rest, with its
/// inputs as they are at that instant (ADR 0127 point 4). It has no states
/// of its own; those wired together that run the same method are followed
/// to rest as one system, with the formulas between them: the kernel makes
/// that system, and the first of them searches.
pub trait Steady {
    /// The system that comes to rest: a Block with its states, which gives
    /// its [`Equations`] and is never stepped.
    fn moving(&self) -> &dyn Block;
    /// Where the next search starts, with the parameters `p`: the states
    /// of [`Steady::moving`].
    fn start(&self, p: &[f64], x: &mut [f64]);
    /// Find where `system` comes to rest from `x`, and leave it there;
    /// `name` gives a state's name, for errors.
    fn settle(
        &self,
        system: &crate::fusion::GroupSystem<'_>,
        name: &dyn Fn(usize) -> String,
        t: f64,
        x: &mut [f64],
    ) -> Result<()>;
    /// This Block's part of what was found, `x`, for what it was given:
    /// its next evaluation with the same gives its outputs there.
    fn settled(&self, t: f64, u: &[f64], p: &[f64], x: &[f64]);
}

/// How many sets of changes [`Derivatives`] carries at once.
pub const LANES: usize = 4;
/// A value's change in each of [`LANES`] sets of changes.
pub type Lanes = [f64; LANES];

/// Where equations are evaluated.
#[derive(Debug, Clone, Copy)]
pub struct At<'a> {
    pub t: f64,
    pub x: &'a [f64],
    pub u: &'a [f64],
    pub p: &'a [f64],
}

/// Small changes of an [`At`]'s states, inputs and parameters; an empty
/// slice where none of them changes.
#[derive(Debug, Clone, Copy, Default)]
pub struct Changes<'a> {
    pub x: &'a [Lanes],
    pub u: &'a [Lanes],
    pub p: &'a [Lanes],
}

/// Capability: exact derivatives of the [`Equations`] (ADR 0127 point 5),
/// for implicit methods and, later, sensitivity analysis and fitting:
/// how `rhs` and `outputs` change, to first order, with small changes of
/// what they are given. A change is infinite or not a number where there
/// is no derivative, and the solver then takes a small step instead.
pub trait Derivatives {
    /// The changes of every rate.
    fn rhs_along(&self, at: At<'_>, by: Changes<'_>, dx: &mut [Lanes]);
    /// The changes of every output.
    fn outputs_along(&self, at: At<'_>, by: Changes<'_>, y: &mut [Lanes]);
}

/// Capability: a guaranteed worst-case step time, which admits the Block into
/// real-time models.
pub trait Realtime {
    fn worst_case_step(&self) -> Duration;
}

/// A picture a block offers (ADR 0114): a template in the form of ADR 0113
/// (a view, usually a scene, with inputs, parameters and offered frames,
/// its own names written with `$`), as JSON text the file crate reads.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub name: String,
    pub description: String,
    pub template: String,
}

/// Capability: the Block offers pictures of itself, built from its
/// configuration (ADR 0114). Each is offered as `BLOCK/NAME`, its inputs
/// bound by name to the block's ports and parameters.
pub trait Pictures {
    fn pictures(&self) -> Vec<Picture>;
}

/// Capability: SimSandbox makes the Block's code from its equations (typed
/// equations, ADR 0084, ADR 0089). Blocks written in Rust do not have it.
pub trait GeneratedCode {
    /// How that code runs now (`interpreted`, `compiled`, `native`), for
    /// `check`; it changes while the model runs, as a native build ends.
    fn code(&self) -> String;
}

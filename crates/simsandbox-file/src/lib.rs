//! # simsandbox-file
//!
//! Model files: plain-text JSON that names each Block by a registered type
//! (ADR 0007, `docs/decisions/0007-json-model-files.md`), plus an optional
//! `controls` section describing how the model is meant to be explored
//! (ADR 0012, `docs/decisions/0012-controls-in-model-files.md`).
//!
//! ```json
//! {
//!   "format": 1,
//!   "run": { "dt": 0.01 },
//!   "blocks": [
//!     { "name": "lorenz", "type": "eq.lorenz", "method": { "name": "rk4" },
//!       "params": { "rho": 28.0 } }
//!   ],
//!   "controls": { "params": { "lorenz.rho": { "slider": true, "range": [0.0, 30.0] } } }
//! }
//! ```
//!
//! - [`load`] parses a file and builds a runnable [`Model`] with a
//!   [`Registry`]. Errors carry a line and column (syntax and structure) or a
//!   path such as `blocks[0].params.rho` (meaning).
//! - `run` holds settings that affect results, such as the step `dt`
//!   (ADR 0013); invalid values are load errors.
//! - Results never depend on `controls`: a malformed or dangling control is
//!   dropped with a warning, never a load failure.
//! - [`ModelFile::capture_params`] copies current parameter values back into
//!   the file before saving; [`ModelFile::to_json`] writes it with a stable
//!   key order.
//!
//! The JSON Schema for the format is `crates/simsandbox-file/model.schema.json`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use simsandbox_core::block::Shape;
use simsandbox_core::graph::{BlockId, Model};
use simsandbox_core::registry::{BlockConfig, MethodSettings, Registry};
use simsandbox_core::SimError;
use std::collections::BTreeMap;
use std::fmt;

pub mod compose;
pub mod encapsulate;
pub mod hold;
pub mod inputs;
pub mod layout;
pub mod packages;
pub mod runs;
pub mod sampling;
pub mod schedule;
pub mod subsystems;
pub mod templates;
pub use subsystems::{
    Declared, Derived, InputPort, OutputPort, ParamDecl, ParamPlan, ParamValue, Subsystem,
};

/// The format version this crate reads and writes.
pub const FORMAT_VERSION: u32 = 1;

/// The block type of a study (ADR 0070): its model (`settings.model`, a
/// definition in scope, or `settings.file`) run at each point of its
/// `sample`.
pub const STUDY: &str = "study";

/// Conventional file extension.
pub const EXTENSION: &str = ".ssbx.json";

/// The JSON Schema describing the format.
pub const SCHEMA: &str = include_str!("../model.schema.json");

/// Whether a file gives block or subsystem port places as `at`, the
/// spelling before ADR 0052.
fn places_written_at(v: &Value) -> bool {
    let has_at = |list: Option<&Value>| {
        list.and_then(Value::as_array)
            .is_some_and(|items| items.iter().any(|b| b.get("at").is_some()))
    };
    has_at(v.get("blocks"))
        || v.get("subsystems")
            .and_then(Value::as_object)
            .is_some_and(|defs| {
                defs.values().any(|d| {
                    has_at(d.get("blocks")) || has_at(d.get("inputs")) || has_at(d.get("outputs"))
                })
            })
}

/// What a model or block says about itself beyond its definition, for
/// the model card (ADR 0107): agents must write them for what they make
/// (`check --agent`); people may.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notes {
    /// What it is for. A model's purpose is its `description`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    /// What it takes to be true.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumptions: Vec<String>,
    /// Why a value was chosen, by parameter name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reasons: BTreeMap<String, String>,
}

impl Notes {
    pub fn is_empty(&self) -> bool {
        self.purpose.is_none() && self.assumptions.is_empty() && self.reasons.is_empty()
    }
}

/// A model file as written on disk.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModelFile {
    pub format: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The model's assumptions and reasons (ADR 0107); its purpose is its
    /// description.
    #[serde(skip_serializing_if = "Notes::is_empty")]
    pub notes: Notes,
    /// Made or last changed through an agent interface (ADR 0107): its
    /// description, run settings, controls or declarations. A person's
    /// edit or review clears it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub agent: bool,
    #[serde(skip_serializing_if = "RunSettings::writes_nothing")]
    pub run: RunSettings,
    /// Parameters of the model itself, which block parameters can use in
    /// formulas, e.g. a field size shared by two blocks (ADR 0043).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamDecl>,
    /// Plugin packages by the short name used here: their folders, found
    /// from this file's (ADR 0123); see [`packages`].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, String>,
    /// Groups of blocks used like block types by name (ADR 0043).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub subsystems: BTreeMap<String, Subsystem>,
    /// Models defined in this file, used by name from `blocks` (ADR 0068):
    /// each written like a model file, `format` optional.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<String, Value>,
    /// Views with an interface (ADR 0113), by name: each a view that
    /// declares `inputs`, `params` and, for a scene, frames it `offers`.
    /// Read by [`templates`].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub templates: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<BlockEntry>,
    /// The outputs it offers to models that use it (ADR 0066 step 4b), by
    /// name: `from` is one of its blocks' outputs (`car.v`), or a path
    /// into a model it uses (`plant/car.v`).
    /// Block inputs it exposes to models using it (ADR 0074): signals
    /// with no default, each wired by every use.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<InputPort>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<OutputPort>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub connections: Vec<ConnectionEntry>,
    /// Whether connected equation blocks are solved together
    /// automatically (ADR 0023).
    #[serde(skip_serializing_if = "Fusion::is_auto")]
    pub fusion: Fusion,
    /// Blocks to solve together with a chosen method, whatever `fusion` says.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<GroupEntry>,
    #[serde(skip_serializing_if = "Controls::is_empty")]
    pub controls: Controls,
    /// Older spellings converted as the file was read (ADR 0044); never
    /// written.
    #[serde(skip)]
    pub converted: Vec<String>,
    /// The folder the file was read from, where blocks read the files
    /// their settings name (ADR 0063); never written.
    #[serde(skip)]
    pub folder: Option<std::path::PathBuf>,
}

/// The clock of a model file's use (ADR 0066): its own, at the used
/// file's `run.dt` or a step given here, or its parent's (`"shared"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawClock", into = "RawClock")]
pub enum UseClock {
    /// Its own clock, at this step.
    Step(f64),
    /// Its parent's clock: flattened into the parent's model.
    Shared,
    /// Its own clock, at these instants after the start, ascending
    /// (ADR 0067 step 4): it steps from one to the next.
    Times(Vec<f64>),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum RawClock {
    Word(String),
    Step { dt: f64 },
    Times { times: Vec<f64> },
}

impl TryFrom<RawClock> for UseClock {
    type Error = String;
    fn try_from(r: RawClock) -> Result<Self, String> {
        match r {
            RawClock::Word(w) if w == "shared" => Ok(Self::Shared),
            RawClock::Word(w) => Err(format!(
                "'{w}': a clock is \"shared\", {{\"dt\": step}} or {{\"times\": [t1, t2, …]}}"
            )),
            RawClock::Step { dt } => Ok(Self::Step(dt)),
            RawClock::Times { times } => {
                if times.is_empty()
                    || times.iter().any(|t| !(t.is_finite() && *t > 0.0))
                    || times.windows(2).any(|w| w[1] <= w[0])
                {
                    return Err("clock times are positive and ascending, e.g. [0.5, 1.2, 4]".into());
                }
                Ok(Self::Times(times))
            }
        }
    }
}

impl From<UseClock> for RawClock {
    fn from(c: UseClock) -> Self {
        match c {
            UseClock::Step(dt) => RawClock::Step { dt },
            UseClock::Shared => RawClock::Word("shared".into()),
            UseClock::Times(times) => RawClock::Times { times },
        }
    }
}

/// Automatic fusion of equation blocks (ADR 0023).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fusion {
    /// Connected continuous equation blocks with identical methods are
    /// solved together as one system.
    #[default]
    Auto,
    /// Only explicit `groups` are solved together.
    Off,
}

impl Fusion {
    fn is_auto(&self) -> bool {
        *self == Fusion::Auto
    }
}

/// Blocks solved together as one system with one method (ADR 0023).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupEntry {
    pub blocks: Vec<String>,
    pub method: MethodEntry,
}

/// Blocks the loader fused, for display.
#[derive(Debug, Clone, PartialEq)]
pub struct FusedGroup {
    /// Block names, in file order for automatic groups.
    pub blocks: Vec<String>,
    /// The method's display name, e.g. "RK4 (4 substeps)".
    pub method: String,
    /// From `groups` rather than automatic fusion.
    pub explicit: bool,
}

/// Default communication step when a file has no `run.dt`.
pub const DEFAULT_DT: f64 = 0.01;

fn default_dt() -> f64 {
    DEFAULT_DT
}

/// How a sweep chooses its parameter values (ADR 0028).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Design {
    /// Every combination of evenly spaced values.
    #[default]
    Grid,
    /// The points given in `values`.
    List,
    /// Independent uniform values from a seeded generator.
    Random,
    /// One value in each of `count` slices of every parameter.
    LatinHypercube,
    /// The first `count` points of the Sobol sequence.
    Sobol,
    /// The rows of a CSV file (`file`), its columns named by path
    /// (ADR 0067): measured conditions, a test set.
    File,
    /// `count` points that arrive through the study's inputs, one array
    /// input per parameter (ADR 0078): chosen by another model, such as
    /// a search strategy.
    Inputs,
    /// One point per row of a table (ADR 0079 stage 1d): each swept
    /// parameter's values arrive through the study's input of its name as
    /// a table's rows, and each result leaves as rows with the same ids.
    /// A row runs again only when it is new or its values changed.
    Rows,
}

impl Design {
    /// Whether its points arrive through the study's inputs (no ranges).
    pub fn from_inputs(self) -> bool {
        matches!(self, Design::Inputs | Design::Rows)
    }
}

/// What an experiment keeps of each run (ADR 0067).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    /// Each output's value at the end: one row per point.
    #[default]
    Final,
    /// Each point's whole run.
    Series,
}

/// The seeds an experiment's runs draw from (ADR 0067).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Seeds {
    /// The run's seed at every point (common random numbers): differences
    /// between points come from the parameters.
    #[default]
    #[serde(rename = "common")]
    Common,
    /// The point's index mixed into the seed (Monte Carlo).
    #[serde(rename = "per point")]
    PerPoint,
}

impl Design {
    /// Grids keep their order along each parameter; the others are clouds
    /// of points.
    pub fn structured(self) -> bool {
        self == Design::Grid
    }
}

/// A sweep (ADR 0027, ADR 0028): the swept parameters and how their values
/// are chosen. Unlike `controls`, this decides what is computed, so invalid
/// values are load errors.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Sampling {
    #[serde(default)]
    pub design: Design,
    /// The swept parameters: range (the slider's or the suggested range if
    /// absent) and, for grids, number of values; for a file design, its
    /// columns.
    #[serde(default)]
    pub params: Vec<SweepControl>,
    /// Random, Latin hypercube and Sobol: how many points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// Random and Latin hypercube: the generator's seed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// List: the points, one value per parameter each.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Vec<f64>>,
    /// File: the CSV of points, from the model's folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// For a model that runs in time (ADR 0067): what each run keeps.
    #[serde(default, skip_serializing_if = "is_default")]
    pub keep: Keep,
    /// For a model that runs in time: the seed at each point.
    #[serde(default, skip_serializing_if = "is_default")]
    pub seeds: Seeds,
    /// For a model that runs in time: runs of each point, each with a seed
    /// mixed from its replicate's number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replicates: Option<usize>,
    /// For a model that runs in time: named results, each one reduction
    /// of an expression over the run (`"v_max": "max(plant/car.v)"`,
    /// ADR 0067 step 3); given, the rows hold these instead of final values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub reduce: BTreeMap<String, String>,
}

fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// Where a CSV of points named `name` is: from the model's folder (or the
/// thread's), if the model may read it.
fn points_path(file: &ModelFile, name: &str) -> Result<std::path::PathBuf, String> {
    simsandbox_core::reading::find(name, file.folder.as_deref())
}

/// The parameter columns and rows of a CSV of points (ADR 0067), and the
/// points' ids if a column is named `id` (ADR 0070 step 4): whole numbers
/// from 0, each once.
fn read_points(file: &ModelFile, name: &str) -> Result<Points, FileError> {
    let at = points_path(file, name).map_err(|e| invalid("sample.file", e))?;
    let text = std::fs::read_to_string(&at)
        .map_err(|e| invalid("sample.file", format!("{}: {e}", at.display())))?;
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let mut columns: Vec<String> = lines
        .next()
        .ok_or_else(|| invalid("sample.file", format!("{} is empty", at.display())))?
        .split(',')
        .map(|c| c.trim().to_string())
        .collect();
    let mut rows = Vec::new();
    for (k, line) in lines.enumerate() {
        let row: Result<Vec<f64>, _> = line.split(',').map(|v| v.trim().parse::<f64>()).collect();
        match row {
            Ok(r) if r.len() == columns.len() && r.iter().all(|v| v.is_finite()) => rows.push(r),
            _ => {
                return Err(invalid(
                    "sample.file",
                    format!(
                        "{} row {}: give {} numbers",
                        at.display(),
                        k + 1,
                        columns.len()
                    ),
                ))
            }
        }
    }
    let ids = match columns.iter().position(|c| c == "id") {
        None => None,
        Some(c) => {
            columns.remove(c);
            let mut ids = Vec::with_capacity(rows.len());
            for (k, row) in rows.iter_mut().enumerate() {
                let v = row.remove(c);
                if !(v >= 0.0 && v.fract() == 0.0 && v < 2f64.powi(53)) {
                    return Err(invalid(
                        "sample.file",
                        format!(
                            "{} row {}: an id is a whole number from 0, not {v}",
                            at.display(),
                            k + 1
                        ),
                    ));
                }
                if ids.contains(&(v as u64)) {
                    return Err(invalid(
                        "sample.file",
                        format!("{} row {}: the id {v} is given twice", at.display(), k + 1),
                    ));
                }
                ids.push(v as u64);
            }
            Some(ids)
        }
    };
    Ok((columns, rows, ids))
}

/// A CSV's parameter columns, rows of points and ids if given.
type Points = (Vec<String>, Vec<Vec<f64>>, Option<Vec<u64>>);

/// Points in a design that takes a count, unless the file says otherwise.
pub const DEFAULT_SAMPLE_COUNT: usize = 1000;
/// Seed of random designs unless the file says otherwise.
pub const DEFAULT_SEED: u64 = 1;

/// A sweep made concrete: where the model is evaluated.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// `"block.param"` of each swept parameter.
    pub keys: Vec<String>,
    /// One value per key for each sample.
    pub points: Vec<Vec<f64>>,
    /// The range of each swept parameter, as given or defaulted.
    pub ranges: Vec<[f64; 2]>,
    /// For a grid design: values per parameter (first varies fastest).
    pub grid: Option<Vec<usize>>,
    pub design: Design,
    /// An experiment's runs of each point (ADR 0067), 1 for a sweep.
    pub replicates: usize,
    pub keep: Keep,
    pub seeds: Seeds,
    /// Named reductions of each run (ADR 0067 step 3).
    pub reduce: BTreeMap<String, String>,
    /// Each point's id when a points file gives them (ADR 0070 step 4);
    /// otherwise a point's id is its place.
    pub ids: Option<Vec<u64>>,
}

impl Plan {
    /// Point `p`'s id: given, or its place.
    pub fn id(&self, p: usize) -> u64 {
        self.ids.as_ref().map_or(p as u64, |ids| ids[p])
    }
}

impl Sampling {
    /// Check against the model and make the points; errors carry a path
    /// such as `sample.params[1].range`.
    pub fn plan(
        &self,
        file: &ModelFile,
        model: &Model,
        ids: &BTreeMap<String, BlockId>,
    ) -> Result<Plan, FileError> {
        use crate::sampling as design;
        // From a file: its columns are the parameters (ADR 0067).
        let from_file = match (self.design, &self.file) {
            (Design::File, Some(name)) => Some(read_points(file, name)?),
            (Design::File, None) => {
                return Err(invalid(
                    "sample.file",
                    "a file design names its CSV of points",
                ))
            }
            _ => None,
        };
        let params: Vec<SweepControl> = match &from_file {
            Some((columns, _, _)) => columns
                .iter()
                .map(|c| SweepControl {
                    param: c.clone(),
                    range: None,
                    points: None,
                })
                .collect(),
            None => self.params.clone(),
        };
        if params.is_empty() {
            return Err(invalid("sample.params", "sweep at least one parameter"));
        }
        let mut keys: Vec<String> = Vec::new();
        let mut ranges = Vec::new();
        for (i, p) in params.iter().enumerate() {
            let path = format!("sample.params[{i}]");
            // A declared parameter of the model (ADR 0067: by path).
            if let Some(d) = file.params.get(&p.param) {
                let [lo, hi] = p
                    .range
                    .or(d.range)
                    .or_else(|| file.controls.params.get(&p.param).and_then(|c| c.range))
                    .unwrap_or([0.0, 2.0 * d.value.abs().max(1.0)]);
                keys.push(p.param.clone());
                ranges.push([lo, hi]);
                continue;
            }
            let spec = port_ref(&p.param, ids).ok().and_then(|(id, name)| {
                model
                    .block(id)
                    .ok()?
                    .spec()
                    .params
                    .iter()
                    .find(|q| q.name == name)
                    .cloned()
            });
            let Some(spec) = spec else {
                return Err(invalid(
                    format!("{path}.param"),
                    format!("no parameter '{}'", p.param),
                ));
            };
            if keys.contains(&p.param) {
                return Err(invalid(
                    format!("{path}.param"),
                    format!("'{}' is swept twice", p.param),
                ));
            }
            let [lo, hi] = p
                .range
                .or_else(|| file.controls.params.get(&p.param).and_then(|c| c.range))
                .unwrap_or([spec.suggested_min, spec.suggested_max]);
            if !(lo.is_finite() && hi.is_finite() && lo < hi) {
                return Err(invalid(
                    format!("{path}.range"),
                    format!("[{lo}, {hi}] is not an increasing finite range"),
                ));
            }
            keys.push(p.param.clone());
            ranges.push([lo, hi]);
        }
        let count = |default: usize| -> Result<usize, FileError> {
            let n = self.count.unwrap_or(default);
            if (1..=MAX_SAMPLES).contains(&n) {
                Ok(n)
            } else {
                Err(invalid(
                    "sample.count",
                    format!("{n} is outside 1 to {MAX_SAMPLES}"),
                ))
            }
        };
        let seed = self.seed.unwrap_or(DEFAULT_SEED);
        let (points, grid) = match self.design {
            Design::Grid => {
                let default = if keys.len() == 1 {
                    DEFAULT_SWEEP_POINTS
                } else {
                    DEFAULT_GRID_POINTS
                };
                let mut axes = Vec::new();
                for (i, (p, range)) in self.params.iter().zip(&ranges).enumerate() {
                    let n = p.points.unwrap_or(default);
                    if !(2..=100_000).contains(&n) {
                        return Err(invalid(
                            format!("sample.params[{i}].points"),
                            format!("{n} is outside 2 to 100000"),
                        ));
                    }
                    axes.push(design::Axis {
                        range: *range,
                        points: n,
                    });
                }
                let total = axes.iter().try_fold(1usize, |t, a| t.checked_mul(a.points));
                if total.is_none_or(|t| t > MAX_SAMPLES) {
                    return Err(invalid(
                        "sample.params",
                        format!("the grid has more than {MAX_SAMPLES} points"),
                    ));
                }
                let shape = axes.iter().map(|a| a.points).collect();
                (design::grid(&axes), Some(shape))
            }
            Design::Random => (
                design::random(&ranges, count(DEFAULT_SAMPLE_COUNT)?, seed),
                None,
            ),
            Design::LatinHypercube => (
                design::latin_hypercube(&ranges, count(DEFAULT_SAMPLE_COUNT)?, seed),
                None,
            ),
            Design::Sobol => (
                design::sobol(&ranges, count(DEFAULT_SAMPLE_COUNT)?)
                    .map_err(|e| invalid("sample.params", e))?,
                None,
            ),
            Design::File => {
                let (_, rows, _) = from_file.clone().expect("read above");
                if rows.is_empty() || rows.len() > MAX_SAMPLES {
                    return Err(invalid(
                        "sample.file",
                        format!("give 1 to {MAX_SAMPLES} rows of points"),
                    ));
                }
                (rows, None)
            }
            // Placeholders until the inputs give them: the ranges' middles.
            Design::Inputs => {
                let Some(n) = self.count else {
                    return Err(invalid(
                        "sample.count",
                        "points from inputs need a count: how many arrive",
                    ));
                };
                let n = count(n)?;
                let middle: Vec<f64> = ranges.iter().map(|[lo, hi]| 0.5 * (lo + hi)).collect();
                (vec![middle; n], None)
            }
            // One placeholder: the rows give the points, as many as come.
            Design::Rows => {
                if self.count.is_some() {
                    return Err(invalid(
                        "sample.count",
                        "points from a table's rows are as many as its rows: give no count",
                    ));
                }
                let middle: Vec<f64> = ranges.iter().map(|[lo, hi]| 0.5 * (lo + hi)).collect();
                (vec![middle], None)
            }
            Design::List => {
                if self.values.is_empty() || self.values.len() > MAX_SAMPLES {
                    return Err(invalid(
                        "sample.values",
                        format!("give 1 to {MAX_SAMPLES} points"),
                    ));
                }
                for (k, row) in self.values.iter().enumerate() {
                    if row.len() != keys.len() || !row.iter().all(|v| v.is_finite()) {
                        return Err(invalid(
                            format!("sample.values[{k}]"),
                            format!("give {} finite values, one per parameter", keys.len()),
                        ));
                    }
                }
                (self.values.clone(), None)
            }
        };
        let replicates = self.replicates.unwrap_or(1);
        if replicates == 0 || replicates.saturating_mul(points.len()) > MAX_SAMPLES {
            return Err(invalid(
                "sample.replicates",
                format!("1 or more, and at most {MAX_SAMPLES} runs in all"),
            ));
        }
        Ok(Plan {
            keys,
            ranges,
            points,
            grid,
            design: self.design,
            replicates,
            keep: self.keep,
            seeds: self.seeds,
            reduce: self.reduce.clone(),
            ids: from_file.and_then(|(_, _, ids)| ids),
        })
    }
}

/// How the model is run (ADR 0013). Unlike `controls`, these affect results.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunSettings {
    /// Simulated seconds per communication step.
    #[serde(default = "default_dt")]
    pub dt: f64,
    /// Where batch runs stop and where the app pauses; none runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t_end: Option<f64>,
    /// The seed every random draw derives from (ADR 0034); 1 if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    /// How algebraic loops are solved (ADR 0040): `newton` (the default if
    /// absent), `fixed_point` or `refuse`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loops: Option<String>,
    /// The model's default schedule (ADR 0058, ADR 0059): values changed at
    /// set times in every run. Recordings live in run files, never here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<ScheduledChange>,
    /// Whether `dt` was written in the file: a use without a clock then
    /// runs on its own at it, else on its user's (ADR 0068). `dt` is
    /// written back when it was read or differs from the default.
    #[serde(skip)]
    pub dt_written: bool,
}

impl RunSettings {
    /// Whether `dt` is written when saving.
    pub fn writes_dt(&self) -> bool {
        self.dt_written || self.dt != DEFAULT_DT
    }

    /// Nothing to write: the section is left out.
    pub fn writes_nothing(&self) -> bool {
        !self.writes_dt()
            && self.t_end.is_none()
            && self.seed.is_none()
            && self.loops.is_none()
            && self.inputs.is_empty()
    }
}

impl Serialize for RunSettings {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut st = s.serialize_struct("RunSettings", 5)?;
        if self.writes_dt() {
            st.serialize_field("dt", &self.dt)?;
        }
        if let Some(t) = &self.t_end {
            st.serialize_field("t_end", t)?;
        }
        if let Some(seed) = &self.seed {
            st.serialize_field("seed", seed)?;
        }
        if let Some(l) = &self.loops {
            st.serialize_field("loops", l)?;
        }
        if !self.inputs.is_empty() {
            st.serialize_field("inputs", &self.inputs)?;
        }
        st.end()
    }
}

impl Default for RunSettings {
    fn default() -> Self {
        Self {
            dt: DEFAULT_DT,
            t_end: None,
            seed: None,
            loops: None,
            inputs: Vec::new(),
            dt_written: false,
        }
    }
}

/// A value changed at a set time (ADR 0058): `{"t": 10, "set": "car.F",
/// "to": 500}`. It applies at the first step boundary at or after `t`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScheduledChange {
    pub t: f64,
    /// A parameter key: `"block.param"`, or a declared parameter.
    pub set: String,
    pub to: f64,
}

/// Whether `s` is a name: a letter or `_`, then letters, digits or `_`.
fn is_identifier(s: &str) -> bool {
    let mut c = s.chars();
    c.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && c.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A probe (ADR 0062): what it records, when, how long, and the file it
/// writes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeEntry {
    pub name: String,
    /// Signals and fields, by the names views bind (`car.v`, `rod.T`);
    /// empty for a probe that records nothing yet.
    #[serde(default)]
    pub record: Vec<String>,
    /// When it records; every step if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<ProbeEvery>,
    /// How long it keeps samples in memory; thinned past 100 000 samples
    /// (fewer for grids) if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep: Option<ProbeKeep>,
    /// The file it writes, beside the model: a CSV of its signals, and
    /// a `.npy` file per grid or point field beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Write the file as it records, every sample, instead of when asked
    /// (ADR 0063): the file holds the whole run whatever `keep` keeps.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stream: bool,
    /// Where its node sits on the canvas's data layer (ADR 0050).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<[f64; 2]>,
}

impl ProbeEntry {
    /// When it records, as the kernel samples (every step if not given).
    pub fn schedule(&self) -> crate::schedule::Every {
        use crate::schedule::Every;
        match &self.every {
            Some(ProbeEvery { steps: Some(n), .. }) => Every::Steps(*n),
            Some(ProbeEvery {
                seconds: Some(dt), ..
            }) => Every::Seconds(*dt),
            Some(ProbeEvery {
                times: Some(ts), ..
            }) => Every::Times(ts.clone()),
            _ => Every::Steps(1),
        }
    }

    /// Check the settings the file can check alone (what it records is
    /// checked against the model by the session); an error says what is
    /// wrong.
    pub fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !is_identifier(&self.name) {
            return Err(format!(
                "'{}' is not a name (letters, digits, _)",
                self.name
            ));
        }
        if let Some(e) = &self.every {
            let set = [e.steps.is_some(), e.seconds.is_some(), e.times.is_some()];
            if set.iter().filter(|s| **s).count() != 1 {
                return Err("'every' gives one of steps, seconds or times".into());
            }
            let ok = e.steps.is_none_or(|n| n >= 1)
                && e.seconds.is_none_or(positive)
                && e.times.as_ref().is_none_or(|ts| {
                    !ts.is_empty() && ts.iter().all(|t| t.is_finite() && *t >= 0.0)
                });
            if !ok {
                return Err(
                    "'every': steps is at least 1, seconds positive, times 0 or more".into(),
                );
            }
        }
        if self.stream && self.to.is_none() {
            return Err("'stream' writes its file: give 'to' too".into());
        }
        if let Some(kp) = &self.keep {
            if kp.samples.is_some_and(|n| n < 2) {
                return Err("'keep': samples is at least 2".into());
            }
            let set = [
                kp.samples.is_some(),
                kp.mb.is_some(),
                kp.last.is_some(),
                kp.all,
            ];
            if set.iter().filter(|s| **s).count() > 1 {
                return Err("'keep' gives at most one of samples, mb, last or all".into());
            }
            if !(kp.mb.is_none_or(positive) && kp.last.is_none_or(|n| n >= 1)) {
                return Err("'keep': mb is positive and last at least 1".into());
            }
        }
        if let Some(to) = &self.to {
            let plain = !to.contains(['/', '\\']) && to.len() > 4 && to.ends_with(".csv");
            if !plain {
                return Err(format!(
                    "'to': '{to}' is a file name ending in .csv, written beside the model"
                ));
            }
        }
        Ok(())
    }
}

/// The recorder (ADR 0064): rewind's snapshots and their settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecorderEntry {
    /// Steps between snapshots; 10 if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u64>,
    /// The memory snapshots may use, in MB; 256 if absent. Past it they
    /// thin, every other one dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mb: Option<f64>,
    /// Where its node sits on the canvas's data layer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<[f64; 2]>,
}

impl RecorderEntry {
    pub const EVERY: u64 = 10;
    pub const MB: f64 = 256.0;

    /// Steps between snapshots.
    pub fn every(&self) -> u64 {
        self.every.unwrap_or(Self::EVERY)
    }

    /// Its memory budget in MB.
    pub fn mb(&self) -> f64 {
        self.mb.unwrap_or(Self::MB)
    }

    /// What is wrong with its settings, if anything.
    pub fn check(&self) -> Result<(), String> {
        if self.every.is_some_and(|n| n == 0) {
            return Err("'every' is at least 1 step".into());
        }
        if self.mb.is_some_and(|mb| !(mb.is_finite() && mb > 0.0)) {
            return Err("'mb' is a positive size".into());
        }
        Ok(())
    }
}

/// When a probe records: one of the three.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeEvery {
    /// Every this many steps, from t = 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<u64>,
    /// Every this much simulated time, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// At these times, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub times: Option<Vec<f64>>,
}

/// How long a probe keeps samples: at most one of these; thinned when
/// long if none.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeKeep {
    /// Thinned (every other sample dropped) past this many samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub samples: Option<usize>,
    /// Thinned (every other sample dropped) past this many megabytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mb: Option<f64>,
    /// Only the newest this many samples.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<usize>,
    /// Every sample, never thinned.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
}

/// How keys and views drive an input block (ADR 0058), in
/// `controls.inputs` by the block's name. Never affects results: a run
/// records the values, not the keys.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputBinding {
    /// Two keys moving an `input.value` down and up, e.g. `["Left",
    /// "Right"]` (egui key names).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// With keys: how fast the value moves while a key is held, per
    /// second; it stays where it is let go. Without a rate the value is
    /// its range's end while a key is held and 0 when none is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<f64>,
    /// An `input.pointer` fed by this view (its place in `controls.views`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<usize>,
}

/// One Block: a unique name, a registered type, a method and parameter
/// values in each parameter's declared unit. Omitted parameters take their
/// defaults.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockEntry {
    pub name: String,
    /// A registered block type, or a subsystem of this file (ADR 0043);
    /// empty for a use of a model file.
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_name: String,
    /// A use of a model file (ADR 0066), found from this file's folder, in
    /// place of a `type`; its `params` are values for this use only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// A model file use's clock: its own at the file's `run.dt` if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock: Option<UseClock>,
    /// A model file use's replacements of the files of uses inside it, by
    /// path (`plant`, `plant/engine`), found from this file's folder
    /// (ADR 0066 step 4c): only this use sees them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
    /// A use of a model defined in this file (`models`), or in a model
    /// holding this one, by name (ADR 0068), in place of a `file`; or of
    /// a listed plugin, as `plugin.model` (ADR 0123).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The folder of the plugin `model` names, as `plugins` lists it, found
    /// as the file was read; never written.
    #[serde(skip)]
    pub package: Option<String>,
    /// The definition `model` names, found as the file was read; never
    /// written.
    #[serde(skip)]
    pub resolved: Option<Box<ModelFile>>,
    /// Absent for a subsystem, whose blocks have their own; for a block,
    /// absent means the type's default method.
    #[serde(default, skip_serializing_if = "MethodEntry::is_empty")]
    pub method: MethodEntry,
    /// Agent blocks: the order agents act in within a step (ADR 0034),
    /// e.g. `random_order`; the type's default if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<String>,
    /// Text settings of the type, e.g. `{"from": "km/h", "to": "m/s"}` for
    /// `units.convert` (ADR 0045); see `simsandbox describe TYPE`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, String>,
    /// A study's points and what it keeps of each run (ADR 0070); only a
    /// `study` block has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sample: Option<Sampling>,
    /// When it acts, by its `activate` input (ADR 0088): `rise`, `fall`,
    /// `change` or `while`. A study or a use of a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activate: Option<String>,
    /// A use of a model with a `restart` input: it starts again when the
    /// input rises (ADR 0088).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub restart: bool,
    /// A study's model when `model` names a definition: its text,
    /// with the definitions in scope; found as the file was read, never
    /// written.
    #[serde(skip)]
    pub study_model: Option<String>,
    /// The equations of an `eq.equations` block, one per line (ADR 0017),
    /// e.g. `"dx/dt = sigma*(y - x)"`. Absent for types with built-in
    /// equations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub equations: Vec<String>,
    /// The bodies of a mechanism (`mech.*`), one object per body and its
    /// joint (ADR 0105); the columns are the type's, listed by `simsandbox
    /// describe mech.planar`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bodies: Vec<serde_json::Map<String, serde_json::Value>>,
    /// Its purpose, assumptions and reasons for its values (ADR 0107).
    #[serde(default, skip_serializing_if = "Notes::is_empty")]
    pub notes: Notes,
    /// Made or last changed through an agent interface, values included
    /// (ADR 0107). A person's edit or review clears it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent: bool,
    /// Numbers, or formulas of the declared parameters in scope
    /// (ADR 0043). For a use: its model's declared parameters (ADR 0110);
    /// inner values by path (`"block.param"`) are an older form, converted
    /// as the file is read ([`crate::encapsulate`]), or reported for a
    /// separate model file. The loader's own subsystems still use them.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
    /// Where the block sits on the node canvas, `[x, y]` in canvas units,
    /// y downwards (ADR 0042). Blocks without one are laid out
    /// automatically. Written `canvas`, like every node's place (ADR 0052);
    /// the older `at` is read and converted.
    #[serde(default, alias = "at", skip_serializing_if = "Option::is_none")]
    pub canvas: Option<[f64; 2]>,
    /// The state the block starts from instead of the one its parameters
    /// give, e.g. a steady state reached before (ADR 0042).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<StartEntry>,
    /// A subsystem's start states, by inner block (`"grass"`, nested
    /// `"field/grass"`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub starts: BTreeMap<String, StartEntry>,
    /// Parameters this model makes inputs (ADR 0115 point 4, "Make it an
    /// input"): a wire may feed each, its value the default while unwired.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// The ports its node shows (ADR 0115 point 5); absent, those its type
    /// suggests. A wired port is shown whatever this says.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub show: Vec<String>,
}

impl BlockEntry {
    /// How its type builds it, reading files from `folder`: its method,
    /// definition (a study's from [`BlockEntry::study_definition`]),
    /// update order and settings.
    pub fn config(&self, folder: Option<&std::path::Path>) -> BlockConfig {
        let mut settings = self.settings.clone();
        // A study's file is read (and hashed) as a setting of its type.
        if self.type_name == STUDY {
            // A plugin's model that is not found was reported as loading
            // began ([`packages`]).
            if let Some(Ok(f)) = self.model_file(folder) {
                settings.insert("file".into(), f);
            }
        }
        // When a study acts (ADR 0088), as a setting of its type.
        if let (true, Some(a)) = (self.type_name == STUDY, &self.activate) {
            settings.insert("activate".into(), a.clone());
        }
        BlockConfig {
            method: (&self.method).into(),
            definition: if self.type_name == STUDY {
                self.study_definition()
            } else if !self.bodies.is_empty() {
                // A mechanism's rows, one JSON object a line (ADR 0105).
                self.bodies
                    .iter()
                    .map(|b| serde_json::to_string(b).expect("rows serialize"))
                    .collect()
            } else {
                self.equations.clone()
            },
            update: self.update.clone(),
            settings,
            folder: folder.map(Into::into),
        }
    }

    /// What a study block is built from (ADR 0070): its `sample` as JSON
    /// (empty if none), then its model's text when `settings.model` names
    /// a definition, then its equations (which it refuses).
    pub fn study_definition(&self) -> Vec<String> {
        let mut d = vec![self
            .sample
            .as_ref()
            .map(|s| serde_json::to_string(s).expect("samples serialize"))
            .unwrap_or_default()];
        d.push(self.study_model.clone().unwrap_or_default());
        d.extend(self.equations.iter().cloned());
        d
    }

    /// A use of a model, by file or as a local copy (ADR 0066): an entry
    /// with no type that names a model.
    pub fn is_use(&self) -> bool {
        self.type_name.is_empty() && self.names_model()
    }

    /// Whether it names a model (`file` or `model`): a use, or a study of
    /// that model (ADR 0070), which the app opens and edits the same way.
    pub fn names_model(&self) -> bool {
        self.file.is_some() || self.model.is_some()
    }
}

/// A saved start (ADR 0042): every state, in the block's state order, and
/// the rows of its tables by table name.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StartEntry {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub state: Vec<f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, Vec<Vec<f64>>>,
}

impl StartEntry {
    /// As the kernel takes it, with tables in the block's order.
    pub fn to_start(
        &self,
        spec: &simsandbox_core::block::BlockSpec,
    ) -> Result<simsandbox_core::graph::Start, String> {
        if let Some(name) = self
            .tables
            .keys()
            .find(|n| !spec.tables.iter().any(|t| &t.name == *n))
        {
            return Err(format!("{} has no table '{name}'", spec.name));
        }
        Ok(simsandbox_core::graph::Start {
            state: self.state.clone(),
            tables: spec
                .tables
                .iter()
                .map(|t| self.tables.get(&t.name).cloned().unwrap_or_default())
                .collect(),
        })
    }

    /// From the kernel's form.
    pub fn from_start(
        start: &simsandbox_core::graph::Start,
        spec: &simsandbox_core::block::BlockSpec,
    ) -> Self {
        Self {
            state: start.state.clone(),
            tables: spec
                .tables
                .iter()
                .zip(&start.tables)
                .map(|(t, rows)| (t.name.clone(), rows.clone()))
                .collect(),
        }
    }
}

/// A method name plus numeric options, e.g. `{"name": "rk4", "substeps": 4}`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MethodEntry {
    pub name: String,
    #[serde(flatten)]
    pub options: BTreeMap<String, f64>,
}

impl MethodEntry {
    pub fn is_empty(&self) -> bool {
        self.name.is_empty() && self.options.is_empty()
    }
}

impl From<&MethodEntry> for MethodSettings {
    fn from(m: &MethodEntry) -> Self {
        MethodSettings {
            name: m.name.clone(),
            options: m.options.clone(),
        }
    }
}

impl From<MethodSettings> for MethodEntry {
    fn from(m: MethodSettings) -> Self {
        MethodEntry {
            name: m.name,
            options: m.options,
        }
    }
}

/// A signal connection, `"block.port"` to `"block.port"`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionEntry {
    pub from: String,
    pub to: String,
    /// Made or last changed through an agent interface (ADR 0107).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agent: bool,
}

/// How the model is meant to be explored (ADR 0012). Never affects results.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Controls {
    /// Keyed by `"block.param"`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamControl>,
    /// Default playback speed: simulated seconds per wall-clock second.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<f64>,
    /// The views the model opens with (ADR 0015); the app shows the first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<ViewEntry>,
    /// How the app arranges its panes: inspector, diagram and views as
    /// tabs, split and stacked (ADR 0053).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<layout::Layout>,
    /// Diagram nodes whose values are shown (ADR 0055): model-level names,
    /// and `subsystem::block` inside a subsystem. Unknown names are ignored.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub open: Vec<String>,
    /// Uses shown expanded in place on the diagram, by path (`car1`,
    /// `vehicle/plant`), one level each (ADR 0066 step 4d).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub expand: Vec<String>,
    /// Keys and views driving input blocks, by block name (ADR 0058).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, InputBinding>,
    /// Filters turning recorded data into new signals and fields
    /// (ADR 0030, ADR 0032): derived expressions, cuts. Checked by the app;
    /// invalid ones are dropped with a warning.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<FilterEntry>,
    /// Probes recording chosen signals and fields at chosen times, and
    /// the files they write (ADR 0062). Checked by the session; one that
    /// records nothing the model has is dropped with a warning.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub probes: Vec<ProbeEntry>,
    /// The recorder (ADR 0064): with one, the model can be rewound; its
    /// settings say how often snapshots are taken and how much memory
    /// they may use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recorder: Option<RecorderEntry>,
    /// Derived signals as written before filters (name to expression).
    /// Still read; converted into `expression` filters on load and never
    /// written.
    #[serde(default, skip_serializing)]
    pub signals: BTreeMap<String, String>,
    /// The sweep as written before the `sample` section (ADR 0021,
    /// ADR 0022): one object, or a list of two. Still read; converted into
    /// a grid `sample` on load (ADR 0027) and never written.
    #[serde(
        default,
        skip_serializing,
        deserialize_with = "one_or_many::deserialize"
    )]
    pub sweep: Vec<SweepControl>,
    /// The single view of ADR 0014. Still read; converted into `views` on
    /// load and never written.
    #[serde(default, skip_serializing)]
    pub view: Option<ViewControl>,
}

/// A filter (ADR 0030, ADR 0032): a named transformation of recorded data
/// into new signals or fields. It names its inputs; its type decides its
/// settings:
///
/// - `expression`: `{"expr": "0.5*a.v^2"}`, one signal named after the
///   filter, from recorded signals, other expressions, parameters and `t`;
/// - `cut` (ADR 0031): through the 2D grid named in `inputs`, `{"mode":
///   "along_x" | "along_y" | "free", "at": [...] | "lines": [...], "whole":
///   bool, "range": [a, b], "interpolation": "bilinear" | "nearest"}`, one
///   line field per cut (`name[k]`) and their coordinate (`name.x`,
///   `name.y` or `name.fraction`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterEntry {
    pub name: String,
    #[serde(rename = "type")]
    pub type_name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// Where its node sits on the canvas's data layer (ADR 0050); not
    /// `at`, which cut filters use for their cuts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<[f64; 2]>,
    /// The probe its inputs come from (ADR 0063), unless `from` says
    /// otherwise; the model at every step if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probe: Option<String>,
    /// The probe each of these inputs comes from (ADR 0063).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub from: BTreeMap<String, String>,
    /// When a filter with inputs from probes runs: `paired` (the default)
    /// at the times all its sources recorded, or `any` whenever one does,
    /// with each other input's latest value (ADR 0063).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// Settings of the filter's type.
    #[serde(flatten)]
    pub settings: BTreeMap<String, Value>,
}

impl FilterEntry {
    pub fn expression(name: &str, expr: &str, inputs: Vec<String>) -> Self {
        Self {
            name: name.into(),
            type_name: "expression".into(),
            inputs,
            canvas: None,
            probe: None,
            from: BTreeMap::new(),
            when: None,
            settings: [("expr".to_string(), Value::String(expr.into()))].into(),
        }
    }

    /// The probe an input comes from (ADR 0063); `None` for the model.
    pub fn source_of(&self, input: &str) -> Option<&str> {
        self.from
            .get(input)
            .map(String::as_str)
            .or(self.probe.as_deref())
    }

    /// Whether any input comes from a probe, so it has a clock of its own.
    pub fn on_probes(&self) -> bool {
        self.probe.is_some() || !self.from.is_empty()
    }

    /// Whether it runs whenever one of its sources records (`when: any`).
    pub fn on_any(&self) -> bool {
        self.when.as_deref() == Some("any")
    }

    /// An expression filter's text.
    pub fn expr(&self) -> Option<&str> {
        self.settings.get("expr").and_then(Value::as_str)
    }

    /// The names of what this filter makes, as views and other filters
    /// refer to them.
    pub fn outputs(&self) -> Vec<String> {
        match self.type_name.as_str() {
            "expression" => vec![self.name.clone()],
            "cut" => {
                let mode = self.settings.get("mode").and_then(Value::as_str);
                let list = if mode == Some("free") { "lines" } else { "at" };
                let count = self
                    .settings
                    .get(list)
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                let coordinate = match mode {
                    Some("along_y") => "y",
                    Some("free") => "fraction",
                    _ => "x",
                };
                (0..count)
                    .map(|k| format!("{}[{k}]", self.name))
                    .chain([format!("{}.{coordinate}", self.name)])
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// A profile selection of ADR 0029 (end points per cut) as a cut filter
/// (ADR 0031): all horizontal cuts become `along_x`, all vertical ones
/// `along_y`, anything else free lines.
fn cut_filter_from_selection(name: &str, grid: &str, selection: &Value) -> Option<FilterEntry> {
    let cuts = selection.get("cuts")?.as_array()?;
    let ends: Vec<[[f64; 2]; 2]> = cuts
        .iter()
        .map(|c| {
            let p = |k: &str| -> Option<[f64; 2]> {
                let a = c.get(k)?.as_array()?;
                Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?])
            };
            Some([p("from")?, p("to")?])
        })
        .collect::<Option<_>>()?;
    let mut settings = BTreeMap::new();
    let along = |axis: usize| ends.iter().all(|[a, b]| a[axis] == b[axis]);
    if along(1) {
        settings.insert("mode".into(), Value::from("along_x"));
        settings.insert("at".into(), ends.iter().map(|[a, _]| a[1]).collect());
    } else if along(0) {
        settings.insert("mode".into(), Value::from("along_y"));
        settings.insert("at".into(), ends.iter().map(|[a, _]| a[0]).collect());
    } else {
        settings.insert("mode".into(), Value::from("free"));
        settings.insert("whole".into(), Value::from(false));
        let lines: Vec<Value> = ends
            .iter()
            .map(|[a, b]| serde_json::json!([[a[0], a[1]], [b[0], b[1]]]))
            .collect();
        settings.insert("lines".into(), Value::from(lines));
    }
    if let Some(i) = selection.get("interpolation") {
        settings.insert("interpolation".into(), i.clone());
    }
    Some(FilterEntry {
        name: name.into(),
        type_name: "cut".into(),
        inputs: vec![grid.into()],
        canvas: None,
        probe: None,
        from: BTreeMap::new(),
        when: None,
        settings,
    })
}

/// One view: a registered view type, slot bindings and style values
/// (ADR 0015). The file checks that bindings name real signals; the app
/// checks types, slots and style names against its view registry.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewEntry {
    /// E.g. `plot.xy`, `plot.3d`; empty for a view that is a template's
    /// (`template`).
    #[serde(rename = "type", default, skip_serializing_if = "String::is_empty")]
    pub type_name: String,
    /// A template this view is (ADR 0113): its `bind` then binds the
    /// template's inputs, and `params` sets its parameters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template: Option<String>,
    /// A template's parameters set for this view, by name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
    /// Slot name to signal: `"t"`, `"block.port"` (scalar) or
    /// `"block.port[i]"`; a list for slots that take several.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bind: BTreeMap<String, Binding>,
    /// Style property values, e.g. `trail_length`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub style: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraControl>,
    /// What the user picked inside the view, e.g. profile cuts (ADR 0029);
    /// checked by the view type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection: Option<Value>,
    /// Where its node sits on the canvas's data layer (ADR 0050); not
    /// `at`, which cut filters use for their cuts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub canvas: Option<[f64; 2]>,
    /// The probe it showed, as written on 2026-10-29 (ADR 0062). Still
    /// read; converted into bindings from the probe (ADR 0063) and never
    /// written.
    #[serde(default, skip_serializing)]
    pub probe: Option<String>,
    /// A scene's `unit`, `extent`, `frames`, `layers` and `view_from`
    /// (ADR 0093), written beside the other keys; empty for other views.
    /// The view type checks what they mean (signals, units, frames).
    #[serde(flatten)]
    pub scene: SceneSettings,
}

/// What a scene (`plot.scene`, ADR 0093 point 8) holds beyond slots: its
/// layers do not fit a slot-to-signals map. The file keeps their form;
/// the view type checks what they mean and refuses them on other views.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneSettings {
    /// The length unit of every position and size (`m` if absent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// The region shown, `{"x": [low, high], "y": [low, high]}`; absent,
    /// it follows what is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent: Option<Value>,
    /// Named frames, each a pose in another.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub frames: BTreeMap<String, SceneFrame>,
    /// Drawn first to last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<SceneLayer>,
    /// The frame whose coordinates the picture is drawn in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view_from: Option<String>,
}

/// A frame: its pose in its parent (`in`, the scene's own if absent).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneFrame {
    #[serde(rename = "in", default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<SceneValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<SceneValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<SceneValue>,
    /// Keys a frame does not take, kept for the view type to report where
    /// they are.
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}

/// A layer: one primitive, the frame it is in, its attributes' bindings
/// and the `input.pointer` block pressing on its instances sends the
/// pointer to (ADR 0093 point 6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneLayer {
    pub draw: String,
    #[serde(rename = "in", default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bind: BTreeMap<String, SceneValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grab: Option<String>,
    /// Keys a layer does not take, kept for the view type to report.
    #[serde(flatten)]
    pub other: BTreeMap<String, Value>,
}

/// An attribute's binding: a constant, or a name (a signal, a quantity
/// over a table's rows, or for a colour a palette name).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SceneValue {
    Number(f64),
    Name(String),
    /// Anything else, kept for the view type to report where it is.
    Other(Value),
}

impl SceneSettings {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// As the view type reads them: key to JSON.
    pub fn to_map(&self) -> BTreeMap<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(m)) => m.into_iter().collect(),
            _ => BTreeMap::new(),
        }
    }

    /// From what a view gives to save; `None` if it is not a scene's form.
    pub fn from_map(map: &BTreeMap<String, Value>) -> Option<Self> {
        let object: serde_json::Map<String, Value> =
            map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        serde_json::from_value(Value::Object(object)).ok()
    }
}

impl ViewEntry {
    /// Convert older forms: the view types that `plot.xy` replaced
    /// (ADR 0018) — `plot.time` becomes `plot.xy` against `t`, `plot.phase`
    /// becomes `plot.xy` with its bindings and style kept — and the heat
    /// map's `position` and `time_axis` (ADR 0024).
    /// Returns whether anything changed.
    pub fn upgrade(&mut self) -> bool {
        let before = self.clone();
        match self.type_name.as_str() {
            "plot.time" => {
                self.type_name = "plot.xy".into();
                self.bind
                    .entry("x".into())
                    .or_insert_with(|| Binding::One("t".into()));
            }
            "plot.phase" => self.type_name = "plot.xy".into(),
            // ADR 0024: `position` and `time_axis` became bindings of the
            // `x` and `y` axes.
            "plot.heatmap" => {
                let upwards = self.style.remove("time_axis").is_some_and(|v| v != 0.0);
                let position = self.bind.remove("position");
                let time = Binding::One("t".into());
                if position.is_some() || upwards {
                    let (along, up) = if upwards {
                        (position, Some(time))
                    } else {
                        (Some(time), position)
                    };
                    for (slot, b) in [("x", along), ("y", up)] {
                        if let Some(b) = b {
                            self.bind.entry(slot.into()).or_insert(b);
                        }
                    }
                }
            }
            _ => {}
        }
        // ADR 0063: a view showing a probe reads each signal from it.
        if let Some(probe) = self.probe.take() {
            for b in self.bind.values_mut() {
                let from: Vec<String> = b
                    .signals()
                    .into_iter()
                    .map(|s| {
                        if s == "t" || s.starts_with("probe:") {
                            s
                        } else {
                            format!("probe:{probe}/{s}")
                        }
                    })
                    .collect();
                *b = Binding::from(from);
            }
        }
        *self != before
    }
}

/// A swept parameter: its range and, in a grid, how many values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SweepControl {
    /// `"block.param"`.
    pub param: String,
    /// The parameter's slider range or suggested range if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    /// [`DEFAULT_SWEEP_POINTS`] for one parameter or
    /// [`DEFAULT_GRID_POINTS`] each for two if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<usize>,
}

/// Values of a one-parameter grid unless a file says otherwise.
pub const DEFAULT_SWEEP_POINTS: usize = 400;
/// Values along each parameter of a grid over several parameters unless a
/// file says otherwise (100 × 100 evaluations for two).
pub const DEFAULT_GRID_POINTS: usize = 100;
/// The most samples a sweep may ask for.
pub const MAX_SAMPLES: usize = 250_000;

/// `controls.sweep`: one object, or a list of them.
mod one_or_many {
    use super::SweepControl;
    use serde::{Deserialize, Deserializer};

    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(SweepControl),
        Many(Vec<SweepControl>),
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<SweepControl>, D::Error> {
        Ok(match OneOrMany::deserialize(d)? {
            OneOrMany::One(one) => vec![one],
            OneOrMany::Many(many) => many,
        })
    }
}

/// One signal, or a list for slots that take several.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Binding {
    One(String),
    Many(Vec<String>),
}

impl Binding {
    pub fn signals(&self) -> Vec<String> {
        match self {
            Binding::One(s) => vec![s.clone()],
            Binding::Many(v) => v.clone(),
        }
    }
}

impl From<Vec<String>> for Binding {
    /// A single signal is written as a plain string.
    fn from(mut v: Vec<String>) -> Self {
        if v.len() == 1 {
            Binding::One(v.remove(0))
        } else {
            Binding::Many(v)
        }
    }
}

impl Controls {
    /// Whether there is nothing to write: every section empty.
    pub fn is_empty(&self) -> bool {
        self.params.is_empty()
            && self.speed.is_none()
            && self.views.is_empty()
            && self.layout.is_none()
            && self.open.is_empty()
            && self.expand.is_empty()
            && self.inputs.is_empty()
            && self.filters.is_empty()
            && self.probes.is_empty()
            && self.recorder.is_none()
            && self.sweep.is_empty()
            && self.signals.is_empty()
            && self.view.is_none()
    }
}

/// Which view a model opens in, and on which outputs (ADR 0014; superseded
/// in files by [`ViewEntry`], still read).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewControl {
    /// `"time"`, `"phase"` or `"3d"`.
    pub kind: String,
    /// Output elements on the view's axes, as `"block.port"` (scalar) or
    /// `"block.port[i]"`: two for `phase`, three for `3d`, none for `time`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axes: Vec<String>,
    /// Orientation of the `3d` view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<CameraControl>,
}

/// Orientation of a 3D view, in radians; `zoom` 1 fits the data.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraControl {
    pub yaw: f64,
    pub pitch: f64,
    pub zoom: f64,
}

impl ViewControl {
    /// The equivalent `views` entry: `phase` and `3d` become `plot.xy` and
    /// `plot.3d` with the axes in the `x`, `y`, `z` slots and the trail
    /// fading with time as it did; `time` becomes `plot.xy` against `t`.
    pub fn into_entry(self) -> ViewEntry {
        let type_name = if self.kind == "3d" {
            "plot.3d"
        } else {
            "plot.xy"
        };
        let mut bind: BTreeMap<String, Binding> = ["x", "y", "z"]
            .into_iter()
            .zip(self.axes)
            .map(|(slot, s)| (slot.to_string(), Binding::One(s)))
            .collect();
        if self.kind == "time" {
            bind.insert("x".into(), Binding::One("t".into()));
        } else {
            bind.insert("colour".into(), Binding::One("t".into()));
        }
        ViewEntry {
            type_name: type_name.into(),
            bind,
            camera: self.camera,
            ..Default::default()
        }
    }

    /// Number of axes a view kind takes, or `None` for an unknown kind.
    pub fn axis_count(kind: &str) -> Option<usize> {
        match kind {
            "time" => Some(0),
            "phase" => Some(2),
            "3d" => Some(3),
            _ => None,
        }
    }
}

/// Presentation of one parameter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ParamControl {
    /// Show a slider in addition to the typed entry field, among the
    /// Controls. A slider in older files pins the parameter too.
    #[serde(default)]
    pub slider: bool,
    /// Slider range `[min, max]`; the parameter's suggested range if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    /// Shown among the Controls (ADR 0053).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pin: bool,
}

impl ParamControl {
    /// Shown among the Controls. A slider in a file read before pins
    /// existed pins its value on reading.
    pub fn pinned(&self) -> bool {
        self.pin || self.slider
    }

    /// Pin or unpin; unpinning removes the slider too, keeping its range.
    pub fn set_pinned(&mut self, pinned: bool) {
        self.pin = pinned;
        if !pinned {
            self.slider = false;
        }
    }
}

/// Whether a parameter control has a slider and no pin: written before
/// pins decided the Controls (ADR 0054).
fn slider_without_pin(v: &Value) -> bool {
    v.pointer("/controls/params")
        .and_then(Value::as_object)
        .is_some_and(|params| {
            params.values().any(|c| {
                c.get("slider").and_then(Value::as_bool) == Some(true)
                    && c.get("pin").and_then(Value::as_bool) != Some(true)
            })
        })
}

/// Why a file could not be loaded.
#[derive(Debug, Clone, PartialEq)]
pub enum FileError {
    /// Invalid JSON, or JSON that does not have the file's structure.
    Syntax {
        line: usize,
        column: usize,
        message: String,
    },
    /// The `format` version is not one this build reads.
    UnsupportedFormat(u32),
    /// Well-formed, but meaningless: unknown type, parameter, port, etc.
    Invalid { path: String, message: String },
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FileError::Syntax {
                line,
                column,
                message,
            } => write!(f, "line {line}, column {column}: {message}"),
            FileError::UnsupportedFormat(v) if *v > FORMAT_VERSION => write!(
                f,
                "format {v} comes from a newer SimSandbox; this build reads formats up to \
                 {FORMAT_VERSION}: update SimSandbox to open it"
            ),
            FileError::UnsupportedFormat(v) => write!(
                f,
                "unsupported format version {v} (this build reads formats 1 to {FORMAT_VERSION})"
            ),
            FileError::Invalid { path, message } => write!(f, "{path}: {message}"),
        }
    }
}

impl std::error::Error for FileError {}

fn invalid(path: impl Into<String>, message: impl fmt::Display) -> FileError {
    FileError::Invalid {
        path: path.into(),
        message: message.to_string(),
    }
}

/// A loaded model, ready to hand to `Simulator::new`.
pub struct Loaded {
    /// The file as read, with invalid controls removed.
    pub file: ModelFile,
    /// The same with every subsystem expanded into its blocks (named
    /// `instance/inner`) and formulas evaluated: one entry per Block in
    /// `model` (ADR 0043). Equal to `file` for a file without subsystems
    /// or declared parameters.
    pub flat: ModelFile,
    /// Declared parameters and the formulas they feed.
    pub params: ParamPlan,
    pub model: Model,
    /// Flat block names mapped to their ids in `model`.
    pub ids: BTreeMap<String, BlockId>,
    /// Problems that did not stop loading, e.g. dropped controls.
    pub warnings: Vec<String>,
    /// Older forms the file was written in, converted as it was read;
    /// saving writes the current form (ADR 0044).
    pub conversions: Vec<String>,
    /// Blocks solved together (ADR 0023).
    pub groups: Vec<FusedGroup>,
    /// The files blocks read (ADR 0063), as `block.setting` and the
    /// SHA-256 of the file's contents: part of a run's model hash.
    pub data: BTreeMap<String, String>,
    /// Declared outputs of the models it uses (ADR 0066 step 4b), by full
    /// name (`fast/x`), and the flat output each is (`fast/count.x`).
    pub aliases: BTreeMap<String, String>,
}

impl Loaded {
    /// A study's `sample` (ADR 0070) made concrete for this model: its
    /// points, by block parameter or declared parameter (ADR 0067); errors
    /// carry a path such as `sample.params[1].range`.
    pub fn plan_of(&self, sampling: &Sampling) -> Result<Plan, FileError> {
        // The flat file has turned declared parameters into formulas.
        let mut f = self.flat.clone();
        f.params.clone_from(&self.file.params);
        f.folder.clone_from(&self.file.folder);
        sampling.plan(&f, &self.model, &self.ids)
    }

    /// The SHA-256 of a study's points file (ADR 0070 step 4), found from
    /// this model's folder: part of the run hash; `None` for other designs.
    pub fn points_digest(&self, sampling: &Sampling) -> Option<String> {
        let (Design::File, Some(name)) = (sampling.design, &sampling.file) else {
            return None;
        };
        Some(digest_of(points_path(&self.file, name)))
    }

    /// Whether no block has states, nor reads recorded data, nor is a
    /// study: such a model is evaluated, not stepped (ADR 0067).
    pub fn stateless(&self) -> bool {
        stateless(&self.flat.blocks, &self.model, &self.ids)
    }
}

/// Parse a model file and build its model, one that uses models too
/// (ADR 0066 step 5): those are put in place as one model, each part on
/// its own clock ([`compose::load_merged`]), as the app runs them. Files
/// are found from `folder`, else the thread's ([`reading::in_folder`]).
///
/// [`reading::in_folder`]: simsandbox_core::reading::in_folder
pub fn load_any(
    text: &str,
    registry: &Registry,
    folder: Option<&std::path::Path>,
) -> Result<Loaded, FileError> {
    if compose::is_composition(text) {
        compose::load_merged(text, registry, folder)
    } else {
        load_in(text, registry, folder)
    }
}

/// Whether no block has states. A study block counts as having some
/// (ADR 0070): a model holding one is not swept by default.
/// A use (ADR 0066) is stateless when every block it was merged into
/// (`use/…`) is.
fn stateless(blocks: &[BlockEntry], model: &Model, ids: &BTreeMap<String, BlockId>) -> bool {
    // Recorded data runs in time at its own samples (ADR 0067 step 4).
    let no_states = |id: &BlockId| {
        model
            .block(*id)
            .is_ok_and(|x| x.spec().states.is_empty() && x.spec().instants.is_none())
    };
    blocks.iter().all(|b| {
        if b.type_name == STUDY {
            false
        } else if b.is_use() {
            let prefix = format!("{}/", b.name);
            ids.iter()
                .filter(|(n, _)| n.starts_with(&prefix))
                .all(|(_, id)| no_states(id))
        } else {
            ids.get(&b.name).is_some_and(no_states)
        }
    })
}

thread_local! {
    /// For each model being loaded on this thread, innermost last: the
    /// data its blocks reported (see [`report_data`]).
    static REPORTED: std::cell::RefCell<Vec<BTreeMap<String, String>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// The data reported while one model loads; dropped when it is loaded.
struct Reports;

impl Reports {
    fn begin() -> Self {
        REPORTED.with(|r| r.borrow_mut().push(BTreeMap::new()));
        Reports
    }

    /// What was reported so far for the model loading now.
    fn taken() -> BTreeMap<String, String> {
        REPORTED.with(|r| {
            r.borrow_mut()
                .last_mut()
                .map(std::mem::take)
                .unwrap_or_default()
        })
    }
}

impl Drop for Reports {
    fn drop(&mut self) {
        REPORTED.with(|r| {
            r.borrow_mut().pop();
        });
    }
}

/// For a block that loads a model of its own as it is built, such as a
/// study (ADR 0070): the data that model reads, its points file included,
/// so the run hash of the model loading it covers them. Kept as
/// `block:key`; nothing happens outside a load.
pub fn report_data(block: &str, data: &BTreeMap<String, String>) {
    REPORTED.with(|r| {
        if let Some(top) = r.borrow_mut().last_mut() {
            for (k, v) in data {
                top.insert(format!("{block}:{k}"), v.clone());
            }
        }
    });
}

/// The sample times (after the start, in exact ticks and seconds) of the
/// recorded data in `model`, if it reads some and nothing in it has
/// states (ADR 0067 step 4).
pub fn data_times(model: &Model) -> Option<Vec<(u128, f64)>> {
    let mut times: Vec<f64> = Vec::new();
    for id in model.block_ids() {
        let b = model.block(id).ok()?;
        if !(b.spec().states.is_empty() && b.spec().tables.is_empty()) {
            return None;
        }
        times.extend(
            b.spec()
                .instants
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .filter(|t| **t > 0.0),
        );
    }
    listed(times).ok().flatten()
}

/// Instants in exact ticks of their own and seconds, ascending, once
/// each; `None` if there are none.
pub fn listed(mut times: Vec<f64>) -> Result<Option<Vec<(u128, f64)>>, String> {
    times.sort_by(f64::total_cmp);
    times.dedup();
    if times.is_empty() {
        return Ok(None);
    }
    let ticks =
        simsandbox_core::clock::Ticks::with_times(&[], &times).map_err(|e| e.to_string())?;
    times
        .iter()
        .map(|&t| ticks.at(t).map(|k| (k, t)).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// Parse a model file and build its model. Blocks that read files accept
/// only absolute names: see [`load_in`].
pub fn load(text: &str, registry: &Registry) -> Result<Loaded, FileError> {
    load_in(text, registry, None)
}

/// Parse a model file saved in `folder` and build its model: blocks read
/// the files their settings name from there (ADR 0063).
pub fn load_in(
    text: &str,
    registry: &Registry,
    folder: Option<&std::path::Path>,
) -> Result<Loaded, FileError> {
    in_model_folder(folder, |folder| load_in_folder(text, registry, folder))
}

/// Run `f` with the files a model names found from `folder`, else the
/// thread's, once the marker of its project folder is one this version
/// reads (ADR 0092). Blocks that read files while they are built (a mesh,
/// ADR 0085) find them there too.
pub(crate) fn in_model_folder<T>(
    folder: Option<&std::path::Path>,
    f: impl FnOnce(Option<&std::path::Path>) -> Result<T, FileError>,
) -> Result<T, FileError> {
    use simsandbox_core::reading;
    // In full: the files used models name are found from here, then found
    // again when the merged model is built.
    let folder = folder
        .map(Into::into)
        .or_else(reading::current_folder)
        .map(|f| std::path::absolute(&f).unwrap_or(f));
    reading::in_folder(folder.as_deref(), || {
        if let Some(project) = reading::current().project() {
            check_marker(&project.join(reading::MARKER))?;
        }
        f(folder.as_deref())
    })
}

/// A project folder's marker says `{"format": 1}`; a folder without one
/// is a model's own.
fn check_marker(marker: &std::path::Path) -> Result<(), FileError> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Marker {
        format: u32,
    }
    let bad = |m: String| invalid(marker.display().to_string(), m);
    let text = match std::fs::read_to_string(marker) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(bad(e.to_string())),
    };
    match serde_json::from_str::<Marker>(&text) {
        Ok(Marker { format: 1 }) => Ok(()),
        Ok(Marker { format }) => Err(bad(format!(
            "format {format} is not known to this version (1)"
        ))),
        Err(e) => Err(bad(format!("expected {{\"format\": 1}}: {e}"))),
    }
}

/// Every error of a model file that `check` finds cheaply: the first
/// error loading it stops at, and, when that came from building its
/// blocks and wires, the errors of every other block and of every wire
/// between blocks that were built. Empty when the file loads. Errors in
/// the file's syntax, in flattening, in a subsystem built alone, in fused
/// groups and in the controls stop at the first; so does each block's
/// definition (typed equations report their first error).
pub fn load_errors(text: &str, registry: &Registry) -> Vec<FileError> {
    let first = match load(text, registry) {
        Ok(_) => return Vec::new(),
        Err(e) => e,
    };
    let all = (|| -> Option<Vec<FileError>> {
        let _reports = Reports::begin();
        let registry = &*packages::types_of_text(registry, text, None);
        let (text, _) = inputs::wired_parameters(text, registry, None);
        let (mut file, _) = ModelFile::from_json(&text).ok()?;
        compose::runs_alone(&file).ok()?;
        if file.blocks.iter().any(BlockEntry::is_use) {
            return None;
        }
        file.folder = simsandbox_core::reading::current_folder();
        let flat = file.flatten().ok()?;
        if !compose::subsystems_checked() {
            for c in &flat.checks {
                c.verify(registry, None).ok()?;
            }
        }
        let (_, _, errors) = flat.file.build_collecting(registry, None, true);
        let o = |e| origin(e, &flat.block_origins, &flat.connection_origins);
        Some(errors.into_iter().map(o).collect())
    })();
    // Only errors found the same way as the load's own, first.
    match all {
        Some(all) if all.first().map(ToString::to_string) == Some(first.to_string()) => all,
        _ => vec![first],
    }
}

fn load_in_folder(
    text: &str,
    registry: &Registry,
    folder: Option<&std::path::Path>,
) -> Result<Loaded, FileError> {
    // What blocks that load models of their own report as they are built.
    let _reports = Reports::begin();
    // With the block types its plugins offer (ADR 0123).
    let registry = &*packages::types_of_text(registry, text, folder);
    // Older wires into parameters feed inputs (ADR 0115).
    let (text, made_inputs) = inputs::wired_parameters(text, registry, folder);
    let text = text.as_str();
    let (mut file, mut warnings) = ModelFile::from_json(text)?;
    file.converted.extend(made_inputs);
    compose::runs_alone(&file)?;
    if let Some(k) = file.blocks.iter().position(BlockEntry::is_use) {
        return Err(invalid(
            format!("blocks[{k}]"),
            "this model uses model files (ADR 0066): run it with `simsandbox run` or \
             Python; the app opens such models later",
        ));
    }
    file.folder = folder
        .map(Into::into)
        .or_else(simsandbox_core::reading::current_folder);
    packages::check(&file, file.folder.as_deref())?;
    let subsystems::Flat {
        file: mut flat,
        plan: mut params,
        block_origins,
        connection_origins,
        checks,
    } = file.flatten()?;
    // Each subsystem built alone, used or not; not again for a file whose
    // parts were built and checked before it was put together.
    if !compose::subsystems_checked() {
        for c in &checks {
            c.verify(registry, folder)?;
        }
    }
    // Errors name the place in the file as written.
    let origin = |e: FileError| origin(e, &block_origins, &connection_origins);
    let (mut model, ids) = flat.build(registry, folder).map_err(origin)?;
    // Declared outputs name real outputs (ADR 0066 step 4b).
    for (k, o) in file.outputs.iter().enumerate() {
        let Some((block, port)) = o.from.split_once('.').filter(|(b, _)| !b.contains('/')) else {
            continue;
        };
        let found = match file.blocks.iter().find(|b| b.name == block) {
            Some(b) if file.subsystems.contains_key(&b.type_name) => file.subsystems[&b.type_name]
                .outputs
                .iter()
                .any(|p| p.name == port),
            _ => ids.get(block).is_some_and(|&id| {
                model
                    .block(id)
                    .is_ok_and(|b| b.spec().outputs().any(|p| p.name == port))
            }),
        };
        if !found {
            return Err(invalid(
                format!("outputs[{k}].from"),
                format!("'{}' is not an output of the model", o.from),
            ));
        }
    }
    let mut data = data_digests(&flat, registry, folder);
    data.extend(Reports::taken());
    // Formulas give each block parameter in its unit (ADR 0045).
    params.fit_blocks(&mut model, &ids)?;
    for (block, param, value) in params.evaluate() {
        if let Some(b) = flat.blocks.iter_mut().find(|b| b.name == block) {
            b.params.insert(param, ParamValue::Number(value));
        }
    }
    // Every parameter of a block inside an instance has a base value (the
    // subsystem's, or the type's default), so saving writes only changes.
    for b in flat.blocks.iter().filter(|b| b.name.contains('/')) {
        let block = model.block(ids[&b.name]).map_err(|e| invalid(&b.name, e))?;
        for p in &block.spec().params {
            let known = params
                .inner
                .iter()
                .any(|n| n.block == b.name && n.param == p.name)
                || params.formula_of(&b.name, &p.name).is_some();
            if !known {
                params.inner.push(subsystems::Inner {
                    block: b.name.clone(),
                    param: p.name.clone(),
                    base: p.default,
                });
            }
        }
    }
    let groups = flat.fuse(&mut model, &ids, registry)?;
    // What its plugins' types say of themselves, once each.
    for b in &flat.blocks {
        let plugin = registry.info(&b.type_name).and_then(|i| i.plugin.as_ref());
        for n in plugin.into_iter().flat_map(|p| &p.notices) {
            let n = format!("{}: {n}", b.type_name);
            if !warnings.contains(&n) {
                warnings.push(n);
            }
        }
    }
    flat.controls = file.controls.clone();
    let mut conversions = file.converted.clone();
    warnings.extend(flat.check_controls(&model, &ids, &params, &mut conversions));
    file.controls = flat.controls.clone();
    file.controls = flat.controls.clone();
    // A model with no states reading recorded data steps at the data's
    // sample times (ADR 0067 step 4), unless it writes a step of its own.
    if let Some(times) = data_times(&model).filter(|_| !file.run.writes_dt()) {
        let n = model.block_ids().count();
        let clock = simsandbox_core::graph::Clock {
            dt: file.run.dt,
            times,
            ..Default::default()
        };
        model
            .set_clocks(vec![clock], vec![0; n])
            .map_err(|e| invalid("run", e))?;
    }
    Ok(Loaded {
        conversions,
        file,
        flat,
        params,
        model,
        ids,
        warnings,
        groups,
        data,
        aliases: BTreeMap::new(),
    })
}

/// The file a typed-equations line starts a table from, if it is one
/// (`start c = file "part.msh" at x, y`, ADR 0085; `start pts = file
/// "nodes.csv"`, ADR 0069 step 3).
fn mesh_file(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix("start ")?;
    file_of(rest)
}

/// The file a typed-equations line reads an array parameter's values
/// from, if it is one (`param m[k] = file "masses.csv"`, ADR 0069 step 3).
fn param_file(line: &str) -> Option<String> {
    let rest = line.trim().strip_prefix("param ")?;
    file_of(rest)
}

/// The quoted path after `= file` in `rest`, if any.
fn file_of(rest: &str) -> Option<String> {
    let (_, spec) = rest.split_once('=')?;
    let quoted = spec
        .trim()
        .strip_prefix("file ")?
        .trim()
        .strip_prefix('"')?;
    Some(quoted.split_once('"')?.0.to_string())
}

/// The SHA-256 of a file a model reads; one that cannot be read, or may
/// not be, is `missing`.
fn digest_of(path: Result<std::path::PathBuf, String>) -> String {
    match path.map(std::fs::read) {
        Ok(Ok(bytes)) => compose::digest(&bytes),
        _ => "missing".into(),
    }
}

/// The SHA-256 of each file a block reads, by `block.setting`, of each
/// file a typed-equations block starts a table from, by `block.mesh:path`
/// (meshes and CSV tables alike), and of each file it reads an array
/// parameter from, by `block.param:path`.
fn data_digests(
    flat: &ModelFile,
    registry: &Registry,
    folder: Option<&std::path::Path>,
) -> BTreeMap<String, String> {
    let mut data = BTreeMap::new();
    // Each module once, however many blocks run it.
    let mut modules: BTreeMap<std::path::PathBuf, String> = BTreeMap::new();
    for b in &flat.blocks {
        // Mesh files typed equations start from (ADR 0085): `start c =
        // file "part.msh" at x, y`.
        for line in &b.equations {
            let (key, path) = match (mesh_file(line), param_file(line)) {
                (Some(p), _) => ("mesh", p),
                (_, Some(p)) => ("param", p),
                _ => continue,
            };
            let file = simsandbox_core::reading::find(&path, folder);
            // Named from the folder, where a used model's was made a full
            // path: the hash does not depend on where the project is.
            let path = std::path::Path::new(&path);
            let path = folder
                .and_then(|f| path.strip_prefix(f).ok())
                .unwrap_or(path);
            data.insert(
                format!("{}.{key}:{}", b.name, path.display()),
                digest_of(file),
            );
        }
        let Some(info) = registry.info(&b.type_name) else {
            continue;
        };
        // A plugin's code, and what its manifest says of it (ADR 0123).
        if let Some(p) = &info.plugin {
            let module = modules
                .entry(p.module.clone())
                .or_insert_with(|| digest_of(Ok(p.module.clone())));
            data.insert(format!("{}.code", b.name), module.clone());
            data.insert(
                format!("{}.plugin", b.name),
                compose::digest(p.entry.as_bytes()),
            );
        }
        let config = BlockConfig {
            settings: b.config(folder).settings,
            folder: folder.map(Into::into),
            ..Default::default()
        };
        for setting in &info.files {
            // The block was built, so its files were read; one that cannot
            // be read again hashes as missing.
            let Some(Ok(path)) = config.file(setting) else {
                continue;
            };
            data.insert(format!("{}.{setting}", b.name), digest_of(Ok(path)));
        }
    }
    data
}

/// Map an error at a flat path (`blocks[3].method`) to where it is
/// written (`subsystems.lag.blocks[0].method`).
pub(crate) fn origin(e: FileError, blocks: &[String], connections: &[String]) -> FileError {
    match e {
        FileError::Invalid { path, message } => {
            let mapped = [("blocks[", blocks), ("connections[", connections)]
                .iter()
                .find_map(|(head, origins)| {
                    let rest = path.strip_prefix(head)?;
                    let (i, tail) = rest.split_once(']')?;
                    Some(format!("{}{tail}", origins.get(i.parse::<usize>().ok()?)?))
                });
            FileError::Invalid {
                path: mapped.unwrap_or(path),
                message,
            }
        }
        e => e,
    }
}

/// What is read from disk: like [`ModelFile`], but `controls` stays raw JSON
/// so a malformed section can be dropped instead of failing the load.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    format: u32,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    notes: Notes,
    #[serde(default)]
    agent: bool,
    #[serde(default)]
    run: RunSettings,
    /// Removed (ADR 0071): read only to refuse it with what to write.
    #[serde(default)]
    sample: Option<Value>,
    #[serde(default)]
    params: BTreeMap<String, ParamDecl>,
    #[serde(default)]
    plugins: BTreeMap<String, String>,
    #[serde(default)]
    subsystems: BTreeMap<String, Subsystem>,
    #[serde(default)]
    models: BTreeMap<String, Value>,
    #[serde(default)]
    templates: BTreeMap<String, Value>,
    #[serde(default)]
    blocks: Vec<BlockEntry>,
    #[serde(default)]
    inputs: Vec<InputPort>,
    #[serde(default)]
    outputs: Vec<OutputPort>,
    #[serde(default)]
    connections: Vec<ConnectionEntry>,
    #[serde(default)]
    fusion: Fusion,
    #[serde(default)]
    groups: Vec<GroupEntry>,
    #[serde(default)]
    controls: Option<Value>,
}

impl ModelFile {
    /// An empty model file of the current format.
    pub fn new() -> Self {
        Self {
            format: FORMAT_VERSION,
            description: None,
            notes: Notes::default(),
            agent: false,
            run: RunSettings::default(),
            params: BTreeMap::new(),
            plugins: BTreeMap::new(),
            subsystems: BTreeMap::new(),
            models: BTreeMap::new(),
            templates: BTreeMap::new(),
            blocks: Vec::new(),
            inputs: Vec::new(),
            outputs: Vec::new(),
            connections: Vec::new(),
            fusion: Fusion::Auto,
            groups: Vec::new(),
            controls: Controls::default(),
            converted: Vec::new(),
            folder: None,
        }
    }

    /// Parse without building. Returns warnings for a malformed `controls`
    /// section, which is replaced by empty controls.
    pub fn from_json(text: &str) -> Result<(Self, Vec<String>), FileError> {
        let (mut file, warnings) = Self::from_json_unresolved(text)?;
        compose::resolve_models(&mut file, &Default::default(), &mut Vec::new())?;
        Ok((file, warnings))
    }

    /// Find again the definitions this file's uses name (ADR 0068), after
    /// it was changed in memory.
    pub fn resolve_models(&mut self) -> Result<(), FileError> {
        compose::resolve_models(self, &Default::default(), &mut Vec::new())
    }

    /// Parse, leaving uses of definitions unresolved.
    pub(crate) fn from_json_unresolved(text: &str) -> Result<(Self, Vec<String>), FileError> {
        // The format number first: a newer file may not parse as this one.
        let mut converted = Vec::new();
        let mut dt_written = false;
        if let Ok(v) = serde_json::from_str::<Value>(text) {
            dt_written = v.get("run").and_then(|r| r.get("dt")).is_some();
            if let Some(n) = v.get("format").and_then(Value::as_u64) {
                if n > FORMAT_VERSION as u64 {
                    return Err(FileError::UnsupportedFormat(n as u32));
                }
            }
            if slider_without_pin(&v) {
                converted.push(
                    "a slider now pins its value to the Controls, where the slider can be \
                     turned off without unpinning (ADR 0054)"
                        .to_string(),
                );
            }
            if places_written_at(&v) {
                converted.push(
                    "block and subsystem port places 'at' became 'canvas', like every node's \
                     (ADR 0052)"
                        .to_string(),
                );
            }
        }
        let mut raw: RawFile = serde_json::from_str(text).map_err(|e| {
            let mut message = e.to_string();
            if message.contains("unknown field") {
                // ADR 0044: within a format, newer versions only add.
                message.push_str(
                    " (a field this build does not know: check its spelling against \
                     `simsandbox schema`, or update SimSandbox if the file comes from a newer \
                     version)",
                );
            }
            FileError::Syntax {
                line: e.line(),
                column: e.column(),
                message,
            }
        })?;
        if raw.format != FORMAT_VERSION {
            return Err(FileError::UnsupportedFormat(raw.format));
        }
        raw.run.dt_written = dt_written;
        // Subsystems became models defined in the file (ADR 0068); the
        // loader still flattens shared uses through them inside.
        if !raw.subsystems.is_empty() && !compose::subsystems_allowed() {
            return Err(invalid(
                "subsystems",
                "subsystems became models defined in the file (ADR 0068): write each under \
                 `models`, its input ports as input.value blocks and its output ports as \
                 declared `outputs`, and use it as {\"name\": ..., \"model\": ...}",
            ));
        }
        let positive = |v: f64| v.is_finite() && v > 0.0;
        for (k, c) in raw.run.inputs.iter().enumerate() {
            if !(c.t.is_finite() && c.t >= 0.0) {
                return Err(invalid(
                    format!("run.inputs[{k}].t"),
                    format!("a time is 0 or more, got {}", c.t),
                ));
            }
            if !c.to.is_finite() {
                return Err(invalid(
                    format!("run.inputs[{k}].to"),
                    format!("must be a finite number, got {}", c.to),
                ));
            }
        }
        if !positive(raw.run.dt) {
            return Err(invalid(
                "run.dt",
                format!("must be positive, got {}", raw.run.dt),
            ));
        }
        if let Some(name) = raw.run.loops.as_deref() {
            if simsandbox_core::loops::LoopMethod::from_name(name).is_none() {
                return Err(invalid(
                    "run.loops",
                    format!("unknown method '{name}' (expected newton, fixed_point or refuse)"),
                ));
            }
        }
        if let Some(t) = raw.run.t_end.filter(|&t| !positive(t)) {
            return Err(invalid("run.t_end", format!("must be positive, got {t}")));
        }
        compose::check_uses(&raw.blocks, &raw.subsystems)?;
        packages::check_list(&raw.plugins)?;
        // A mechanism's forces and loads became parameters (ADR 0106): the
        // lists of what had inputs go; wires to them now drive parameters
        // of the same names.
        for b in raw
            .blocks
            .iter_mut()
            .filter(|b| b.type_name.starts_with("mech."))
        {
            for key in ["actuated", "loaded"] {
                if b.settings.remove(key).is_some() {
                    converted.push(format!(
                        "{}: settings.{key} removed: a mechanism's forces and loads are \
                         parameters, driven by wires of the same names (ADR 0106)",
                        b.name
                    ));
                }
            }
        }
        compose::check_outputs(&raw.outputs, &raw.blocks)?;
        compose::check_inputs(&raw.inputs, &raw.outputs, &raw.blocks)?;
        compose::check_driven(&raw.params, &raw.inputs, &raw.outputs)?;
        if raw.sample.is_some() {
            return Err(invalid(
                "sample",
                "the `sample` section is removed (ADR 0071): put the model under `models` \
                 and a study block over it (`{\"name\": \"study\", \"type\": \"study\", \
                 \"model\": NAME, \"sample\": {…}}`); Python's `Model.as_study` does both",
            ));
        }
        let mut warnings = Vec::new();
        let mut controls: Controls = match raw.controls {
            None => Controls::default(),
            Some(v) => serde_json::from_value(v).unwrap_or_else(|e| {
                warnings.push(format!("controls: ignored, {e}"));
                Controls::default()
            }),
        };
        // A slider written before pins (ADR 0054) pins its value, so the
        // two can then be changed apart.
        for c in controls.params.values_mut() {
            c.pin |= c.slider;
        }
        // Nor does the recorder.
        if let Some(Err(e)) = controls.recorder.as_ref().map(RecorderEntry::check) {
            warnings.push(format!("controls.recorder: {e}; ignored"));
            controls.recorder = None;
        }
        // Probes never change results: an invalid one is dropped, not the file.
        let mut names = std::collections::BTreeSet::new();
        let mut k = 0;
        controls.probes.retain(|pr| {
            let checked = pr.check().and_then(|()| {
                names
                    .insert(pr.name.clone())
                    .then_some(())
                    .ok_or_else(|| format!("'{}' is used twice", pr.name))
            });
            if let Err(e) = &checked {
                warnings.push(format!("controls.probes[{k}]: {e}; ignored"));
            }
            k += 1;
            checked.is_ok()
        });
        Ok((
            Self {
                format: raw.format,
                description: raw.description,
                notes: raw.notes,
                agent: raw.agent,
                run: raw.run,
                params: raw.params,
                plugins: raw.plugins,
                subsystems: raw.subsystems,
                models: raw.models,
                templates: raw.templates,
                blocks: raw.blocks,
                inputs: raw.inputs,
                outputs: raw.outputs,
                connections: raw.connections,
                fusion: raw.fusion,
                groups: raw.groups,
                controls,
                converted,
                folder: None,
            },
            warnings,
        ))
    }

    /// Pretty-printed JSON with a stable key order and a trailing newline.
    pub fn to_json(&self) -> String {
        let mut s = serde_json::to_string_pretty(self).expect("model files always serialize");
        s.push('\n');
        s
    }

    /// Copy every parameter's current value from `model` into the file, so a
    /// save records exactly what is running. `ids` comes from [`load`].
    pub fn capture_params(
        &mut self,
        model: &Model,
        ids: &BTreeMap<String, BlockId>,
    ) -> Result<(), FileError> {
        for (bi, entry) in self.blocks.iter_mut().enumerate() {
            let path = format!("blocks[{bi}]");
            let id = *ids
                .get(&entry.name)
                .ok_or_else(|| invalid(&path, format!("no block '{}' in model", entry.name)))?;
            let block = model.block(id).map_err(|e| invalid(&path, e))?;
            let values = model.params(id).map_err(|e| invalid(&path, e))?;
            // A driven parameter runs on its signal's value; its own, as
            // written, stays (ADR 0075).
            let own = std::mem::take(&mut entry.params);
            entry.params = block
                .spec()
                .params
                .iter()
                .zip(values)
                .filter_map(|(p, v)| match model.is_driven(id, &p.name) {
                    true => own.get(&p.name).map(|w| (p.name.clone(), w.clone())),
                    false => Some((p.name.clone(), ParamValue::Number(*v))),
                })
                .collect();
        }
        Ok(())
    }

    pub(crate) fn build(
        &self,
        registry: &Registry,
        folder: Option<&std::path::Path>,
    ) -> Result<(Model, BTreeMap<String, BlockId>), FileError> {
        let (model, ids, mut errors) = self.build_collecting(registry, folder, false);
        if errors.is_empty() {
            Ok((model, ids))
        } else {
            Err(errors.swap_remove(0))
        }
    }

    /// Build the model: stop at the first error, or with `all` go on to
    /// find the errors of every block and of every wire between blocks
    /// that were built (for `check`). The model is usable only when there
    /// are no errors.
    pub(crate) fn build_collecting(
        &self,
        registry: &Registry,
        folder: Option<&std::path::Path>,
        all: bool,
    ) -> (Model, BTreeMap<String, BlockId>, Vec<FileError>) {
        let mut model = Model::new();
        model.set_seed(
            self.run
                .seed
                .unwrap_or(simsandbox_core::graph::DEFAULT_SEED),
        );
        let loops = self.run.loops.as_deref().unwrap_or("newton");
        model.set_loop_method(
            simsandbox_core::loops::LoopMethod::from_name(loops).unwrap_or_default(),
        );
        let mut ids = BTreeMap::new();
        let mut errors = Vec::new();
        // Blocks that failed: wires to them are not checked.
        let mut failed: Vec<&str> = Vec::new();
        for (bi, entry) in self.blocks.iter().enumerate() {
            if let Err(e) = self.add_block(bi, entry, registry, folder, &mut model, &mut ids) {
                errors.push(e);
                if !all {
                    return (model, ids, errors);
                }
                if !ids.contains_key(&entry.name) {
                    failed.push(&entry.name);
                }
            }
        }
        // Probes feeding the model: a hold per probe signal (ADR 0063).
        let mut holds: BTreeMap<String, BlockId> = BTreeMap::new();
        for (ci, c) in self.connections.iter().enumerate() {
            let ends = [c.to.as_str(), c.from.as_str()].map(|end| {
                // `probe:NAME.block.port` names the block after the probe.
                let end = end
                    .strip_prefix("probe:")
                    .and_then(|rest| rest.split_once('.'))
                    .map_or(end, |(_, signal)| signal);
                end.split_once('.').map_or(end, |(block, _)| block)
            });
            if ends.iter().any(|b| failed.contains(b)) {
                continue;
            }
            if let Err(e) = self.add_connection(ci, c, &mut model, &ids, &mut holds) {
                errors.push(e);
                if !all {
                    return (model, ids, errors);
                }
            }
        }
        (model, ids, errors)
    }

    /// Build the block `entry` (at `bi`) into `model`, named in `ids`.
    fn add_block(
        &self,
        bi: usize,
        entry: &BlockEntry,
        registry: &Registry,
        folder: Option<&std::path::Path>,
        model: &mut Model,
        ids: &mut BTreeMap<String, BlockId>,
    ) -> Result<(), FileError> {
        let path = format!("blocks[{bi}]");
        if entry.name.is_empty() || entry.name.contains('.') {
            return Err(invalid(
                format!("{path}.name"),
                format!(
                    "'{}': names must be non-empty and contain no '.'",
                    entry.name
                ),
            ));
        }
        if entry
            .canvas
            .is_some_and(|p| !p.iter().all(|v| v.is_finite()))
        {
            return Err(invalid(
                format!("{path}.canvas"),
                "positions must be finite numbers",
            ));
        }
        if ids.contains_key(&entry.name) {
            return Err(invalid(
                format!("{path}.name"),
                format!("duplicate block name '{}'", entry.name),
            ));
        }
        if !registry.contains(&entry.type_name) {
            let known: Vec<_> = registry.type_names().collect();
            return Err(invalid(
                format!("{path}.type"),
                format!(
                    "unknown block type '{}' (known: {}){}",
                    entry.type_name,
                    known.join(", "),
                    // It may be meant as a plugin's.
                    match packages::split(&entry.type_name) {
                        Some((alias, _))
                            if !packages::BUILT_IN.contains(&alias)
                                && !self.plugins.contains_key(alias) =>
                        {
                            format!("; {}", packages::not_listed(alias))
                        }
                        _ => String::new(),
                    }
                ),
            ));
        }
        if entry.sample.is_some() && entry.type_name != STUDY {
            return Err(invalid(
                format!("{path}.sample"),
                "only a study block has a sample (ADR 0070)",
            ));
        }
        if entry.activate.is_some() && entry.type_name != STUDY {
            return Err(invalid(
                format!("{path}.activate"),
                "only a study or a use of a model is activated (ADR 0088)",
            ));
        }
        if entry.restart {
            return Err(invalid(
                format!("{path}.restart"),
                "only a use of a model starts again on a restart input (ADR 0088)",
            ));
        }
        let config = entry.config(folder);
        let block = registry
            .build(&entry.type_name, &entry.name, &config)
            .map_err(|e| match e {
                // What is wrong in a plugin's block is wrong in its type.
                SimError::InvalidDefinition(_) if entry.type_name.starts_with("eq.") => {
                    invalid(format!("{path}.equations"), e)
                }
                SimError::InvalidDefinition(_) => invalid(format!("{path}.type"), e),
                SimError::InvalidSetting { ref setting, .. } => {
                    invalid(format!("{path}.{setting}"), e)
                }
                _ => invalid(format!("{path}.method"), e),
            })?;
        // What the model makes inputs and shows (ADR 0115) names what the
        // block has.
        let spec = block.spec();
        for (k, name) in entry.inputs.iter().enumerate() {
            if !spec.params.iter().any(|p| p.name == *name) {
                return Err(invalid(
                    format!("{path}.inputs[{k}]"),
                    format!(
                        "'{name}' is not a parameter of {} (only a parameter is made an input)",
                        entry.name
                    ),
                ));
            }
        }
        for (k, name) in entry.show.iter().enumerate() {
            let port = spec.ports.iter().any(|p| p.name == *name);
            let input = spec
                .params
                .iter()
                .any(|p| p.name == *name && (p.input || entry.inputs.contains(name)));
            if !port && !input {
                return Err(invalid(
                    format!("{path}.show[{k}]"),
                    format!("'{name}' is not an input or output of {}", entry.name),
                ));
            }
        }
        let start = entry
            .start
            .as_ref()
            .map(|s| s.to_start(block.spec()))
            .transpose()
            .map_err(|e| invalid(format!("{path}.start"), e))?;
        let id = model.add(block);
        for (name, value) in &entry.params {
            // Formulas were evaluated when the file was flattened.
            let value = value
                .number()
                .ok_or_else(|| invalid(format!("{path}.params.{name}"), "not evaluated"))?;
            model
                .set_param(id, name, value)
                .map_err(|e| invalid(format!("{path}.params.{name}"), e))?;
        }
        model
            .set_start(id, start)
            .map_err(|e| invalid(format!("{path}.start"), e))?;
        ids.insert(entry.name.clone(), id);
        Ok(())
    }

    /// Wire connection `c` (at `ci`) into `model`.
    fn add_connection(
        &self,
        ci: usize,
        c: &ConnectionEntry,
        model: &mut Model,
        ids: &BTreeMap<String, BlockId>,
        holds: &mut BTreeMap<String, BlockId>,
    ) -> Result<(), FileError> {
        let path = format!("connections[{ci}]");
        let to = port_ref(&c.to, ids).map_err(|m| invalid(format!("{path}.to"), m))?;
        let from = match c.from.strip_prefix("probe:") {
            Some(rest) => {
                let hold = match holds.get(rest) {
                    Some(&h) => h,
                    None => {
                        let h = self
                            .hold(model, rest, ids)
                            .map_err(|m| invalid(format!("{path}.from"), m))?;
                        holds.insert(rest.to_string(), h);
                        h
                    }
                };
                (hold, "y")
            }
            None => port_ref(&c.from, ids).map_err(|m| invalid(format!("{path}.from"), m))?,
        };
        // Into a parameter: only one that is an input, by its type or as
        // this model made it (ADR 0115); it is then driven (ADR 0075).
        let spec = model.block(to.0).map_err(|e| invalid(&path, e))?.spec();
        let param = spec
            .params
            .iter()
            .find(|p| p.name == to.1)
            .filter(|_| !spec.inputs().any(|p| p.name == to.1));
        if let Some(p) = param {
            let block = c.to.rsplit_once('.').map_or(c.to.as_str(), |(b, _)| b);
            let made = self
                .blocks
                .iter()
                .find(|b| b.name == block)
                .is_some_and(|b| b.inputs.contains(&p.name));
            if !p.input && !made {
                return Err(invalid(
                    format!("{path}.to"),
                    format!(
                        "'{}' is a parameter, and a wire feeds only inputs (ADR 0115): make it an input by \
                         listing \"{}\" in {block}'s \"inputs\" (in typed equations, write \
                         'input {} [unit] = value')",
                        c.to, p.name, p.name
                    ),
                ));
            }
            model.drive(from, to).map_err(|e| invalid(&path, e))?;
        } else {
            model.connect(from, to).map_err(|e| invalid(&path, e))?;
        }
        Ok(())
    }

    /// The hold of `probe.signal` (ADR 0063): a sample-and-hold of the
    /// signal's output, sampling when the probe records.
    fn hold(
        &self,
        model: &mut Model,
        probe_signal: &str,
        ids: &BTreeMap<String, BlockId>,
    ) -> Result<BlockId, String> {
        let (probe, signal) = probe_signal
            .split_once('.')
            .ok_or_else(|| format!("'probe:{probe_signal}' must be 'probe:NAME.signal'"))?;
        let p = self
            .controls
            .probes
            .iter()
            .find(|p| p.name == probe)
            .ok_or_else(|| format!("no probe '{probe}'"))?;
        if !p.record.iter().any(|r| r == signal) {
            return Err(format!("probe {probe} does not record '{signal}'"));
        }
        let (id, port) = port_ref(signal, ids).map_err(|_| {
            format!("'{signal}' is not a block's output: a probe feeds the model whole outputs")
        })?;
        let spec = model.block(id).map_err(|e| e.to_string())?.spec();
        let out = spec
            .outputs()
            .find(|q| q.name == port)
            .ok_or_else(|| format!("'{signal}' is not a block's output"))?;
        if out.shape.is_variable() {
            return Err(format!(
                "'{signal}' varies in length (a population, or a table's rows): a probe records it but cannot pass it on to a block yet"
            ));
        }
        let hold = hold::SampleHold::new(
            &format!("probe:{probe}/{signal}"),
            out.unit,
            out.shape,
            p.schedule(),
        );
        let h = model.add(Box::new(hold));
        model
            .connect((id, port), (h, "u"))
            .map_err(|e| e.to_string())?;
        Ok(h)
    }

    /// Fuse the explicit groups, then (unless `fusion` is off) every set of
    /// connected continuous equation blocks with identical methods
    /// (ADR 0023).
    fn fuse(
        &self,
        model: &mut Model,
        ids: &BTreeMap<String, BlockId>,
        registry: &Registry,
    ) -> Result<Vec<FusedGroup>, FileError> {
        let mut fused = Vec::new();
        let mut taken: Vec<&str> = Vec::new();
        let make = |model: &mut Model,
                    members: Vec<BlockId>,
                    method: &MethodEntry,
                    path: &str|
         -> Result<String, FileError> {
            let domain = model
                .block(members[0])
                .map_err(|e| invalid(path, e))?
                .spec()
                .domain;
            let solver = registry
                .group_solver(domain, &method.into())
                .ok_or_else(|| invalid(path, format!("{domain:?} blocks cannot be fused")))?
                .map_err(|e| invalid(format!("{path}.method"), e))?;
            let name = solver.method().name.clone();
            model
                .fuse(&members, solver)
                .map_err(|e| invalid(format!("{path}.blocks"), e))?;
            Ok(name)
        };
        for (gi, g) in self.groups.iter().enumerate() {
            let path = format!("groups[{gi}]");
            if g.blocks.is_empty() {
                return Err(invalid(
                    format!("{path}.blocks"),
                    "a group needs at least one block",
                ));
            }
            let mut members = Vec::new();
            for (k, name) in g.blocks.iter().enumerate() {
                let id = *ids.get(name).ok_or_else(|| {
                    invalid(format!("{path}.blocks[{k}]"), format!("no block '{name}'"))
                })?;
                if taken.contains(&name.as_str()) {
                    return Err(invalid(
                        format!("{path}.blocks[{k}]"),
                        format!("'{name}' is already in a group"),
                    ));
                }
                let domain = |id| model.block(id).map(|b| b.spec().domain).ok();
                if domain(id) != domain(members.first().copied().unwrap_or(id)) {
                    return Err(invalid(
                        format!("{path}.blocks[{k}]"),
                        "all blocks in a group must belong to one domain",
                    ));
                }
                taken.push(name);
                members.push(id);
            }
            let method = make(model, members, &g.method, &path)?;
            fused.push(FusedGroup {
                blocks: g.blocks.clone(),
                method,
                explicit: true,
            });
        }
        if self.fusion == Fusion::Off {
            return Ok(fused);
        }
        // Automatic: union connected candidates, then fuse each set of two
        // or more blocks that has a block with states. Stateless equation
        // blocks (formulas, conversions) join the set they connect,
        // whatever its method, but never merge two sets with different
        // methods (ADR 0051); one block with states and a formula it is
        // wired to are a set (ADR 0095): apart, the formula's values would
        // reach the block a step late.
        let candidate = |i: usize| {
            let e = &self.blocks[i];
            !taken.contains(&e.name.as_str()) && model.is_fusable(ids[&e.name])
        };
        let stateless: Vec<bool> = self
            .blocks
            .iter()
            .map(|b| model.is_algebraic(ids[&b.name]))
            .collect();
        let algebraic = |i: usize| stateless[i];
        let index = |name: &str| self.blocks.iter().position(|b| b.name == name);
        let mut parent: Vec<usize> = (0..self.blocks.len()).collect();
        // Each set's method (by root): that of its blocks with states, as
        // built, so a block whose method is left out (its type's default)
        // matches one that names it, options included (`RK4 (1 substeps)`).
        let resolved: Vec<String> = self
            .blocks
            .iter()
            .map(|b| {
                model
                    .block(ids[&b.name])
                    .map(|x| x.method().name.clone())
                    .unwrap_or_default()
            })
            .collect();
        let mut method: Vec<Option<&String>> = (0..self.blocks.len())
            .map(|i| (!algebraic(i)).then_some(&resolved[i]))
            .collect();
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        for c in &self.connections {
            let block_of = |s: &str| s.split_once('.').and_then(|(b, _)| index(b));
            let (Some(a), Some(b)) = (block_of(&c.from), block_of(&c.to)) else {
                continue;
            };
            let domain = |k: usize| {
                model
                    .block(ids[&self.blocks[k].name])
                    .map(|x| x.spec().domain)
                    .ok()
            };
            if a == b || !candidate(a) || !candidate(b) || domain(a) != domain(b) {
                continue;
            }
            // Not across the edge of an activated part (ADR 0088), which
            // steps or holds apart from the rest.
            if crate::compose::activated_part(&self.blocks[a].name)
                != crate::compose::activated_part(&self.blocks[b].name)
            {
                continue;
            }
            let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
            if ra == rb {
                continue;
            }
            let joined = match (method[ra], method[rb]) {
                (Some(x), Some(y)) if x != y => continue,
                (x, y) => x.or(y),
            };
            let (keep, gone) = (ra.min(rb), ra.max(rb));
            parent[gone] = keep;
            method[keep] = joined;
        }
        let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for i in (0..self.blocks.len()).filter(|&i| candidate(i)) {
            let r = root(&mut parent, i);
            sets.entry(r).or_default().push(i);
        }
        for set in sets
            .into_values()
            .filter(|s| s.len() > 1 && s.iter().any(|&i| !algebraic(i)))
        {
            let first = *set.iter().find(|&&i| !algebraic(i)).expect("filtered");
            let members = set.iter().map(|&i| ids[&self.blocks[i].name]).collect();
            let path = format!("blocks[{first}]");
            // The method as written by a member that names it, else the
            // type's default (its first), which those left out run.
            let written = set
                .iter()
                .filter(|&&i| !algebraic(i))
                .map(|&i| &self.blocks[i])
                .find(|b| !b.method.name.is_empty())
                .map(|b| b.method.clone());
            let entry = written.unwrap_or_else(|| MethodEntry {
                name: registry
                    .info(&self.blocks[first].type_name)
                    .and_then(|t| t.methods.first().map(|(m, _)| m.clone()))
                    .unwrap_or_default(),
                options: BTreeMap::new(),
            });
            let method = make(model, members, &entry, &path)?;
            fused.push(FusedGroup {
                blocks: set.iter().map(|&i| self.blocks[i].name.clone()).collect(),
                method,
                explicit: false,
            });
        }
        Ok(fused)
    }

    /// Drop controls that refer to nothing or carry bad values; return a
    /// warning for each.
    fn check_controls(
        &mut self,
        model: &Model,
        ids: &BTreeMap<String, BlockId>,
        declared: &ParamPlan,
        conversions: &mut Vec<String>,
    ) -> Vec<String> {
        let mut warnings = Vec::new();
        let c = &mut self.controls;
        c.params.retain(|key, pc| {
            let known = declared.declared(key).is_some() || port_ref(key, ids).ok().is_some_and(|(id, name)| {
                model
                    .block(id)
                    .is_ok_and(|b| b.spec().params.iter().any(|p| p.name == name))
            });
            if !known {
                warnings.push(format!("controls.params.{key}: no such parameter; ignored"));
                return false;
            }
            if let Some([lo, hi]) = pc.range {
                if !(lo.is_finite() && hi.is_finite() && lo < hi) {
                    warnings.push(format!(
                        "controls.params.{key}.range: [{lo}, {hi}] is not an increasing finite range; ignored"
                    ));
                    pc.range = None;
                }
            }
            true
        });
        if let Some(s) = c.speed {
            if !(s.is_finite() && s > 0.0) {
                warnings.push(format!("controls.speed: {s} is not positive; ignored"));
                c.speed = None;
            }
        }
        if let Some(v) = c.view.take() {
            conversions.push("controls.view became the first of controls.views (ADR 0016)".into());
            match view_problem(&v, model, ids) {
                Some(problem) => warnings.push(format!("controls.view: {problem}; ignored")),
                // ADR 0014's single view becomes the first of `views`.
                None if c.views.is_empty() => c.views.push(v.into_entry()),
                None => {}
            }
        }
        let c = &mut self.controls;
        // Derived signals as written before filters become expression
        // filters (ADR 0030); their inputs are filled in by the app.
        if !c.signals.is_empty() {
            conversions.push(
                "controls.signals became expression filters in controls.filters (ADR 0030)".into(),
            );
        }
        for (name, expr) in std::mem::take(&mut c.signals) {
            if c.filters.iter().any(|f| f.name == name) {
                warnings.push(format!(
                    "controls.signals.{name}: a filter has that name; ignored"
                ));
                continue;
            }
            c.filters
                .push(FilterEntry::expression(&name, &expr, Vec::new()));
        }
        // Filters need a unique, plain name and a known type.
        let mut names: Vec<String> = Vec::new();
        c.filters.retain(|f| {
            let plain = f
                .name
                .chars()
                .next()
                .is_some_and(|ch| ch.is_alphabetic() || ch == '_')
                && f.name.chars().all(|ch| ch.is_alphanumeric() || ch == '_');
            let problem = if !plain {
                Some("names must be letters, digits and _".to_string())
            } else if names.contains(&f.name) {
                Some("defined twice".to_string())
            } else if !["expression", "cut"].contains(&f.type_name.as_str()) {
                Some(format!("unknown filter type '{}'", f.type_name))
            } else {
                None
            };
            if let Some(p) = problem {
                warnings.push(format!("controls.filters.{}: {p}; ignored", f.name));
                return false;
            }
            names.push(f.name.clone());
            true
        });
        // A profile with ADR 0029 cuts becomes a profile of a cut filter
        // (ADR 0031).
        for v in &mut c.views {
            let Some(sel) = v.selection.as_ref().filter(|s| s.get("cuts").is_some()) else {
                continue;
            };
            conversions.push("a profile's cuts became a cut filter (ADR 0031)".into());
            let grid = v.bind.get("y").and_then(|b| b.signals().into_iter().next());
            let mut k = 1;
            while c.filters.iter().any(|f| f.name == format!("cuts{k}")) {
                k += 1;
            }
            let filter = grid.and_then(|g| cut_filter_from_selection(&format!("cuts{k}"), &g, sel));
            if let Some(f) = filter {
                let outputs = f.outputs();
                let (lines, coordinate) = outputs.split_at(outputs.len() - 1);
                v.bind.insert("y".into(), Binding::from(lines.to_vec()));
                v.bind
                    .insert("x".into(), Binding::One(coordinate[0].clone()));
                c.filters.push(f);
            }
            v.selection = None;
        }
        // The sweep as written before `sample` (ADR 0027): sweeps are
        // studies now (ADR 0071), so it is dropped with what to write.
        if !std::mem::take(&mut c.sweep).is_empty() {
            warnings.push(
                "controls.sweep: sweeps are studies (ADR 0071): put the model under `models` \
                 and a study block over it; ignored"
                    .into(),
            );
        }
        let c = &mut self.controls;
        // Views may bind filter outputs as well as outputs.
        let derived: Vec<String> = c.filters.iter().flat_map(FilterEntry::outputs).collect();
        let mut kept = Vec::new();
        // Each view's new place, for the layout.
        let mut moved: Vec<Option<usize>> = vec![None; c.views.len()];
        let filter_outputs: Vec<String> = c.filters.iter().flat_map(FilterEntry::outputs).collect();
        for (i, mut v) in std::mem::take(&mut c.views).into_iter().enumerate() {
            let before = v.type_name.clone();
            if v.upgrade() {
                conversions.push(format!("controls.views[{i}]: the older {before} became today's form (ADR 0018, ADR 0024, ADR 0063)"));
            }
            // A filter's outputs are bound by name, wherever it runs
            // (ADR 0063); `probe:NAME/output` was written on 2026-10-29.
            let mut renamed = false;
            for b in v.bind.values_mut() {
                let plain: Vec<String> = b
                    .signals()
                    .into_iter()
                    .map(|s| {
                        let inner = s
                            .strip_prefix("probe:")
                            .and_then(|r| r.split_once('/'))
                            .map(|(_, o)| o.to_string());
                        match inner {
                            Some(o) if filter_outputs.contains(&o) => {
                                renamed = true;
                                o
                            }
                            _ => s,
                        }
                    })
                    .collect();
                *b = Binding::from(plain);
            }
            if renamed {
                conversions.push(format!(
                    "controls.views[{i}]: filter outputs are bound by name (ADR 0063)"
                ));
            }
            let scalar =
                |s: &str| derived.iter().any(|d| d == s) || output_element_exists(s, model, ids);
            let unknown = v.bind.values().flat_map(Binding::signals).find(|s| {
                // From a probe (ADR 0063): the model's signal it records.
                let s = s
                    .strip_prefix("probe:")
                    .and_then(|r| r.split_once('/'))
                    .map_or(s.as_str(), |(_, s)| s);
                s != "t" && !scalar(s)
            });
            if let Some(s) = unknown {
                warnings.push(format!("controls.views[{i}]: no signal '{s}'; ignored"));
                continue;
            }
            v.style.retain(|name, value| {
                let ok = value.is_finite();
                if !ok {
                    warnings.push(format!(
                        "controls.views[{i}].style.{name}: not finite; ignored"
                    ));
                }
                ok
            });
            let bad_camera = v.camera.is_some_and(|cam| {
                ![cam.yaw, cam.pitch, cam.zoom].iter().all(|x| x.is_finite()) || cam.zoom <= 0.0
            });
            if bad_camera {
                warnings.push(format!(
                    "controls.views[{i}].camera: needs finite angles and a positive zoom; ignored"
                ));
                v.camera = None;
            }
            moved[i] = Some(kept.len());
            kept.push(v);
        }
        c.views = kept;
        if let Some(l) = c.layout.take() {
            let map = |k: usize| moved.get(k).copied().flatten();
            c.layout = l.checked(c.views.len(), &map, &mut warnings);
        }
        warnings
    }
}

/// Why a view cannot be used, if it cannot.
fn view_problem(v: &ViewControl, model: &Model, ids: &BTreeMap<String, BlockId>) -> Option<String> {
    let Some(n) = ViewControl::axis_count(&v.kind) else {
        return Some(format!(
            "unknown kind '{}' (expected time, phase or 3d)",
            v.kind
        ));
    };
    if v.axes.len() != n {
        return Some(format!("'{}' takes {n} axes, got {}", v.kind, v.axes.len()));
    }
    v.axes
        .iter()
        .find(|a| !output_element_exists(a, model, ids))
        .map(|a| format!("no output element '{a}'"))
}

/// `"block.port"` for a scalar output, `"block.port[i]"` for an element of
/// a vector output.
fn output_element_exists(key: &str, model: &Model, ids: &BTreeMap<String, BlockId>) -> bool {
    let Ok((id, rest)) = port_ref(key, ids) else {
        return false;
    };
    let (port, index) = match rest.strip_suffix(']').and_then(|r| r.rsplit_once('[')) {
        Some((port, i)) => match i.parse::<usize>() {
            Ok(i) => (port, Some(i)),
            Err(_) => return false,
        },
        None => (rest, None),
    };
    model.block(id).is_ok_and(|b| {
        b.spec().outputs().any(|p| {
            p.name == port
                && match (p.shape, index) {
                    (Shape::Scalar, None) => true,
                    (Shape::Vector(n), Some(i)) => i < n,
                    // Fields and point sets are bound as a whole, of any
                    // rank, and rows (ADR 0086).
                    (
                        Shape::Grid { .. }
                        | Shape::Points { .. }
                        | Shape::Population { .. }
                        | Shape::Tensor { .. }
                        | Shape::Rows { .. },
                        None,
                    ) => true,
                    _ => false,
                }
        })
    })
}

impl Default for ModelFile {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolve `"block.rest"`: the block name ends at the first '.', so the rest
/// may itself contain dots (as fused-group ports do).
fn port_ref<'a>(s: &'a str, ids: &BTreeMap<String, BlockId>) -> Result<(BlockId, &'a str), String> {
    let (block, rest) = s
        .split_once('.')
        .ok_or_else(|| format!("'{s}' must have the form 'block.name'"))?;
    let id = ids
        .get(block)
        .ok_or_else(|| format!("no block named '{block}'"))?;
    Ok((*id, rest))
}

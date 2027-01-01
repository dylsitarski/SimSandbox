//! The blocks a plugin package offers, as its manifest states them (ADR
//! 0123 point 3): all but their code, so that a model using one is shown
//! and checked without running it.

use crate::subsystems::valid_name;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use simsandbox_core::block::{
    AccuracyClass, BlockSpec, Domain, Exactness, MethodSpec, ParamRole, ParamSpec, PortSpec, Shape,
    SpeedClass, TimeSemantics,
};
use simsandbox_core::units::Unit;
use std::collections::{BTreeMap, BTreeSet};

/// The contract between a module and SimSandbox this version runs (ADR
/// 0123 point 4).
pub const CONTRACT: u32 = 1;

/// Where a package's code is: in a module or a program.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Code {
    /// A WebAssembly module, a file in the package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm: Option<String>,
    /// A program of the user's machine (ADR 0126).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub process: Option<Process>,
    pub contract: u32,
}

/// A program a package's blocks run in (ADR 0126 point 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Process {
    /// A name looked up on the machine, `python3`, or a file in the
    /// package, which has a `/`: `bin/solver`.
    pub program: String,
    /// Given as they are, those that are files of the package in full.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// What to install, said where the program is missing.
    pub needs: String,
    /// How long one call may take, where the user does not say (ADR 0126
    /// point 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds_per_call: Option<f64>,
}

impl Process {
    /// Its program as a file of the package, if it is one: `bin/solver`, or
    /// `./solver` beside the manifest.
    pub fn own_file(&self) -> Option<&str> {
        let file = self.program.strip_prefix("./").unwrap_or(&self.program);
        self.program.contains('/').then_some(file)
    }

    /// What of it bears on what is computed, for a model's hash.
    pub fn without_words(&self) -> String {
        serde_json::json!([self.program, self.args]).to_string()
    }

    fn check(&self) -> Result<(), String> {
        let named = match self.own_file() {
            Some(f) => super::inside(f),
            None => !self.program.trim().is_empty() && !self.program.contains(['\\', ':']),
        };
        if !named {
            return Err(format!(
                "program: '{}' is neither a name to look up, such as python3, nor a file in \
                 the package, such as ./solver",
                self.program
            ));
        }
        if self.needs.trim().is_empty() {
            return Err("needs: say what a user installs to run it".into());
        }
        if self
            .seconds_per_call
            .is_some_and(|s| !s.is_finite() || s <= 0.0)
        {
            return Err("seconds_per_call: must be more than 0".into());
        }
        Ok(())
    }
}

impl Code {
    /// Whether it is as it can be, with `blocks`; an error says where.
    pub(super) fn check(&self, blocks: &BTreeMap<String, BlockDef>) -> Result<(), String> {
        match (&self.wasm, &self.process) {
            (Some(_), Some(_)) | (None, None) => {
                return Err("code: needs either `wasm` or `process`".into())
            }
            (Some(w), None) if !super::inside(w) => {
                return Err(format!("code.wasm: '{w}' is not a file in the package"))
            }
            (None, Some(p)) => p.check().map_err(|e| format!("code.process.{e}"))?,
            _ => {}
        }
        if self.contract != CONTRACT {
            return Err(format!(
                "code.contract: {} is not known to this version ({CONTRACT})",
                self.contract
            ));
        }
        for (name, b) in blocks {
            let wrong = match (&self.process, b.exactness) {
                (Some(_), None) => {
                    "exactness: a block that runs in a program says `here`, if it gives the same \
                     bits again on the same machine, or `approximate`"
                }
                (None, Some(_)) => {
                    "exactness: only a block that runs in a program says it; a module's is exact"
                }
                (None, None) if b.memory == Some(MemoryUse::Replayed) => {
                    "memory: only a block that runs in a program is `replayed`; a module's \
                     memory can be `saved`"
                }
                _ => continue,
            };
            return Err(format!("blocks.{name}.{wrong}"));
        }
        Ok(())
    }
}

/// Where a program's results are the same bits (ADR 0126 point 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeats {
    Here,
    Approximate,
}

/// One block type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockDef {
    pub summary: String,
    /// Where its model or method is described: a paper, a book.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<PortDef>,
    pub outputs: Vec<PortDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<StateDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<ParamDef>,
    /// Its own method. Absent, it is equations (with states), which
    /// SimSandbox integrates, or formulas (without).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<MethodDef>,
    /// It remembers more than its states (ADR 0123 point 5, ADR 0126
    /// point 5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<MemoryUse>,
    /// Said by every block that runs in a program, and by no other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exactness: Option<Repeats>,
    /// `false`: a formula whose outputs do not depend on the time. Absent,
    /// it is taken to, since its code does not show it (ADR 0124).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reads_time: Option<bool>,
    /// Pictures of it, by name: templates (ADR 0113, ADR 0114).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pictures: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryUse {
    /// Its memory, or what its program hands over, is saved with each
    /// snapshot.
    Saved,
    /// Its program is started again and given the same calls.
    Replayed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortDef {
    pub name: String,
    #[serde(default)]
    pub unit: String,
    /// Absent for one number; `[3]` a vector, `[nx, ny]` a grid stored row
    /// by row, more for more axes, the first varying fastest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub size: Vec<usize>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// The group it is shown in among its block's ports (ADR 0109).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// For an output: the inputs it reads at the same instant (ADR 0040).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<String>,
}

/// A state variable, or several: `x`, or `{"name": "q", "size": 4}` for
/// `q[0]` to `q[3]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum StateDef {
    One(String),
    Many { name: String, size: usize },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParamDef {
    pub name: String,
    #[serde(default)]
    pub unit: String,
    pub default: f64,
    /// The slider's first range; any finite value is accepted (ADR 0011).
    pub range: [f64; 2],
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// `property` (if absent), `geometry`, `start`, `tuning`, `numerics`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// One that matters, shown first (ADR 0109).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key: bool,
    /// An input with a default: a wire may feed it (ADR 0115).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub input: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MethodDef {
    pub name: String,
    /// `realtime`, `responsive` or `batch`.
    pub speed: String,
    /// `qualitative` or `quantitative`; `verified` is earned per case
    /// (ADR 0061).
    pub accuracy: String,
}

impl MethodDef {
    fn labels(&self) -> Result<(SpeedClass, AccuracyClass), String> {
        let speed = match self.speed.as_str() {
            "realtime" => SpeedClass::RealTime,
            "responsive" => SpeedClass::Responsive,
            "batch" => SpeedClass::Batch,
            s => {
                return Err(format!(
                    "method.speed: '{s}' is none of realtime, responsive, batch"
                ))
            }
        };
        let accuracy = match self.accuracy.as_str() {
            "qualitative" => AccuracyClass::Qualitative,
            "quantitative" => AccuracyClass::Quantitative,
            "verified" => {
                return Err(
                    "method.accuracy: 'verified' cannot be declared; it is earned by each \
                     case (ADR 0061)"
                        .into(),
                )
            }
            s => {
                return Err(format!(
                    "method.accuracy: '{s}' is neither qualitative nor quantitative"
                ))
            }
        };
        Ok((speed, accuracy))
    }
}

/// How a block computes, by what it declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// States and no method: SimSandbox integrates it, with its neighbours.
    Equations,
    /// Neither: its outputs at an instant, from its inputs and the time.
    Formulas,
    /// A method of its own.
    Own,
}

impl BlockDef {
    pub fn kind(&self) -> Kind {
        match (&self.method, self.states.is_empty()) {
            (Some(_), _) => Kind::Own,
            (None, false) => Kind::Equations,
            (None, true) => Kind::Formulas,
        }
    }

    /// The method of its own with its author's labels: `quantitative` only
    /// if a test of the package compares it with a known solution
    /// (`tested`, ADR 0123 point 11).
    pub fn method_spec(&self, tested: bool) -> Option<MethodSpec> {
        let m = self.method.as_ref()?;
        let (speed, accuracy) = m.labels().ok()?;
        let accuracy = match tested {
            true => accuracy,
            false => AccuracyClass::Qualitative,
        };
        let mut spec = MethodSpec::new(&m.name, speed, accuracy);
        spec.stated = true;
        Some(spec)
    }

    /// Whether its author calls it quantitative.
    pub fn claims_quantitative(&self) -> bool {
        self.method
            .as_ref()
            .is_some_and(|m| m.accuracy == "quantitative")
    }

    /// What it computes, without the words about it: what a model's hash
    /// takes of the manifest, so a reworded description changes nothing.
    pub fn without_words(&self) -> String {
        let mut b = self.clone();
        b.summary.clear();
        b.reference = None;
        b.pictures.clear();
        for p in b.inputs.iter_mut().chain(&mut b.outputs) {
            p.description.clear();
            p.group = None;
        }
        for p in &mut b.params {
            p.description.clear();
            p.key = false;
        }
        serde_json::to_string(&b).expect("a manifest's block serializes")
    }

    /// Its interface as the kernel takes it, for a block named `name`; an
    /// error says where in the entry it is.
    pub fn spec(&self, name: &str) -> Result<BlockSpec, String> {
        let kind = self.kind();
        let domain = match kind {
            Kind::Own => Domain::External,
            _ => Domain::Equations,
        };
        let mut s = BlockSpec::new(name, domain);
        s.summary = self.summary.clone();
        s.exactness = match self.exactness {
            None => Exactness::Exact,
            Some(Repeats::Here) => Exactness::ExactHere,
            Some(Repeats::Approximate) => Exactness::Approximate,
        };
        if self.outputs.is_empty() {
            return Err("outputs: a block gives at least one".into());
        }
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for (causality, ports) in [("inputs", &self.inputs), ("outputs", &self.outputs)] {
            for (k, p) in ports.iter().enumerate() {
                let at = format!("{causality}[{k}]");
                plain(&at, &p.name)?;
                if ports[..k].iter().any(|q| q.name == p.name) {
                    return Err(format!("{at}.name: '{}' is there twice", p.name));
                }
                let u = unit(&at, &p.unit)?;
                let shape = shape(&p.size).map_err(|e| format!("{at}.size: {e}"))?;
                let mut port = if causality == "inputs" {
                    if !p.reads.is_empty() {
                        return Err(format!("{at}.reads: only an output reads inputs"));
                    }
                    PortSpec::input(&p.name, u, shape)
                } else {
                    let reads: Vec<&str> = p.reads.iter().map(String::as_str).collect();
                    for r in &reads {
                        if !self.inputs.iter().any(|i| i.name == *r) {
                            return Err(format!("{at}.reads: no input '{r}'"));
                        }
                    }
                    PortSpec::output(&p.name, u, shape).depends_on(&reads)
                };
                port.group.clone_from(&p.group);
                s = s.port(port.described(&p.description));
            }
        }
        for (k, p) in self.params.iter().enumerate() {
            let at = format!("params[{k}]");
            plain(&at, &p.name)?;
            if !names.insert(&p.name) || self.inputs.iter().any(|i| i.name == p.name) {
                return Err(format!(
                    "{at}.name: '{}' names another parameter or an input",
                    p.name
                ));
            }
            let [from, to] = p.range;
            if !p.default.is_finite() || from.is_nan() || to.is_nan() || from >= to {
                return Err(format!(
                    "{at}: needs a finite default and a range from less to more"
                ));
            }
            let role = match &p.role {
                None => ParamRole::Property,
                Some(r) => ParamRole::parse(r).ok_or_else(|| {
                    let known: Vec<&str> = ParamRole::ALL.iter().map(|r| r.name()).collect();
                    format!("{at}.role: '{r}' is none of {}", known.join(", "))
                })?,
            };
            let mut q = ParamSpec::new(&p.name, unit(&at, &p.unit)?, p.default, p.range)
                .described(&p.description)
                .role(role);
            q.key = p.key;
            q.input = p.input;
            s = s.param(q);
        }
        for (k, x) in self.states.iter().enumerate() {
            let (name, size) = match x {
                StateDef::One(n) => (n, None),
                StateDef::Many { name, size } => (name, Some(*size)),
            };
            plain(&format!("states[{k}]"), name)?;
            if size == Some(0) {
                return Err(format!("states[{k}].size: must be 1 or more"));
            }
            match size {
                None => s = s.state(name),
                Some(n) => {
                    for i in 0..n {
                        s = s.state(&format!("{name}[{i}]"));
                    }
                }
            }
        }
        let each: BTreeSet<&String> = s.states.iter().collect();
        if each.len() < s.states.len() {
            return Err("states: a name is there twice".into());
        }
        if let Some(m) = &self.method {
            if m.name.trim().is_empty() {
                return Err("method.name: is empty".into());
            }
            m.labels()?;
        }
        if self.memory.is_some() && kind != Kind::Own {
            return Err(
                "memory: a block that keeps a memory steps itself, so it names its `method` \
                 (equations are evaluated any number of times a step)"
                    .into(),
            );
        }
        if self.memory.is_some() && self.states.is_empty() {
            return Err(
                "memory: list at least one state, such as its clock: a block without states \
                 is evaluated, not stepped"
                    .into(),
            );
        }
        if self.reads_time.is_some() && !self.states.is_empty() {
            return Err("reads_time: only a block without states says it; one with \
                        states runs in time as it is"
                .into());
        }
        if self.states.is_empty() {
            s.reads_time = Some(self.reads_time.unwrap_or(true));
        }
        for (name, template) in &self.pictures {
            crate::templates::Template::read(name, template)
                .map_err(|e| format!("pictures.{name}: {e}"))?;
        }
        Ok(s.time(match self.states.is_empty() {
            true => TimeSemantics::Stateless,
            false => TimeSemantics::Continuous,
        }))
    }
}

pub(super) fn plain(at: &str, name: &str) -> Result<(), String> {
    match valid_name(name) {
        true => Ok(()),
        false => Err(format!(
            "{at}.name: '{name}' is not letters, digits and '_'"
        )),
    }
}

pub(super) fn unit(at: &str, u: &str) -> Result<Unit, String> {
    Unit::parse(u).map_err(|e| format!("{at}.unit: {e}"))
}

/// The shape of a port's `size`.
fn shape(size: &[usize]) -> Result<Shape, String> {
    if size.contains(&0) {
        return Err("a length must be 1 or more".into());
    }
    if size.len() > simsandbox_core::block::MAX_PORT_AXES {
        return Err(format!(
            "at most {} axes",
            simsandbox_core::block::MAX_PORT_AXES
        ));
    }
    Ok(match *size {
        [] => Shape::Scalar,
        [n] => Shape::Vector(n),
        _ => Shape::of_axes(size),
    })
}

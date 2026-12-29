//! What a plugin says of itself, read without running its code.

use serde::Deserialize;
use simsandbox_core::block::{
    AccuracyClass, BlockSpec, Domain, MethodSpec, ParamRole, ParamSpec, PortSpec, Shape,
    SpeedClass, TimeSemantics,
};
use simsandbox_core::units::Unit;
use std::collections::BTreeMap;
use std::path::Path;

pub const FORMAT: &str = "simsandbox.plugin.spike";

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    /// The WebAssembly file, beside the manifest.
    pub module: String,
    #[serde(default)]
    pub blocks: BTreeMap<String, BlockEntry>,
    #[serde(default)]
    pub views: BTreeMap<String, ViewEntry>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockEntry {
    pub summary: String,
    #[serde(default)]
    pub inputs: Vec<Port>,
    pub outputs: Vec<Port>,
    #[serde(default)]
    pub states: Vec<String>,
    #[serde(default)]
    pub params: Vec<Param>,
    /// Its own method; absent for equations, which SimSandbox integrates.
    #[serde(default)]
    pub method: Option<Method>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    pub name: String,
    pub unit: String,
    #[serde(default)]
    pub size: Option<usize>,
    #[serde(default)]
    pub description: String,
    /// The inputs an output reads at the same instant.
    #[serde(default)]
    pub reads: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub name: String,
    pub unit: String,
    pub default: f64,
    pub range: [f64; 2],
    #[serde(default)]
    pub start: bool,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Method {
    pub name: String,
    pub speed: String,
    pub accuracy: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewEntry {
    pub summary: String,
    pub signals: Vec<String>,
}

fn one<T>(names: &[(&str, T)], given: &str) -> Result<T, String>
where
    T: Copy,
{
    let all: Vec<&str> = names.iter().map(|(n, _)| *n).collect();
    names
        .iter()
        .find(|(n, _)| *n == given)
        .map(|(_, v)| *v)
        .ok_or_else(|| format!("'{given}' is none of {}", all.join(", ")))
}

impl Manifest {
    /// The manifest at `path` and its module's bytes. Both are read as the
    /// model's own files are (ADR 0092).
    pub fn read(path: &Path) -> Result<(Self, Vec<u8>), String> {
        let bytes = simsandbox_core::reading::read(path, None)?;
        let m: Manifest =
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        if m.format != FORMAT {
            return Err(format!("{}: not a plugin", path.display()));
        }
        let module = path.parent().unwrap_or(Path::new("")).join(&m.module);
        let bytes = simsandbox_core::reading::read(module, None)?;
        Ok((m, bytes))
    }
}

impl BlockEntry {
    pub fn spec(&self, name: &str, equations: bool) -> Result<BlockSpec, String> {
        let unit = |u: &str| Unit::parse(u).map_err(|e| e.to_string());
        let shape = |p: &Port| p.size.map_or(Shape::Scalar, Shape::Vector);
        let mut s = BlockSpec::new(
            name,
            if equations {
                Domain::Equations
            } else {
                Domain::External
            },
        );
        s.summary = self.summary.clone();
        for p in &self.inputs {
            s = s
                .port(PortSpec::input(&p.name, unit(&p.unit)?, shape(p)).described(&p.description));
        }
        for p in &self.outputs {
            let reads: Vec<&str> = p.reads.iter().map(String::as_str).collect();
            s = s.port(
                PortSpec::output(&p.name, unit(&p.unit)?, shape(p))
                    .described(&p.description)
                    .depends_on(&reads),
            );
        }
        for p in &self.params {
            let mut q = ParamSpec::new(&p.name, unit(&p.unit)?, p.default, p.range)
                .described(&p.description);
            if p.start {
                q = q.role(ParamRole::Start);
            }
            s = s.param(q);
        }
        for x in &self.states {
            s = s.state(x);
        }
        Ok(s.time(if self.states.is_empty() {
            TimeSemantics::Stateless
        } else {
            TimeSemantics::Continuous
        }))
    }
}

impl Method {
    pub fn spec(&self) -> Result<MethodSpec, String> {
        use {AccuracyClass as A, SpeedClass as S};
        let speed = [
            ("realtime", S::RealTime),
            ("responsive", S::Responsive),
            ("batch", S::Batch),
        ];
        // Not `verified`: that is earned here, not said (ADR 0061).
        let accuracy = [
            ("qualitative", A::Qualitative),
            ("quantitative", A::Quantitative),
        ];
        Ok(MethodSpec::new(
            &self.name,
            one(&speed, &self.speed)?,
            one(&accuracy, &self.accuracy)?,
        ))
    }
}

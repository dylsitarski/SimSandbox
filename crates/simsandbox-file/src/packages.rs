//! Plugin packages (ADR 0123): a folder with a manifest, `plugin.json`,
//! listed by a model under a short name (`"plugins": {"sat":
//! "plugins/satellite"}`). What a package offers is `sat.NAME`; its models
//! are used by name, `"model": "sat.tracking"`, and are then model files
//! like any other. Code (blocks and views) is not built yet.

use crate::{invalid, BlockEntry, FileError, ModelFile};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Component, Path};

/// The manifest's file name.
pub const MANIFEST: &str = "plugin.json";

/// The JSON Schema of a manifest.
pub const PLUGIN_SCHEMA: &str = include_str!("../plugin.schema.json");

/// The manifest format this version reads.
pub const PLUGIN_FORMAT: u32 = 1;

/// Short names a plugin may not take: what built-in types start with.
pub const BUILT_IN: [&str; 7] = ["agents", "eq", "input", "mech", "plot", "study", "units"];

/// What a package says of itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub name: String,
    pub version: String,
    pub summary: String,
    pub license: String,
    /// Its models by name: files in the package.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<Test>,
}

/// A model run and compared with values known from elsewhere.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Test {
    /// The model file run, in the package.
    pub model: String,
    /// Where the expected values come from.
    pub source: String,
    pub expect: Vec<Expected>,
}

/// One value a [`Test`] expects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expected {
    /// An output of the run, as its results name it: `spring.x`.
    pub signal: String,
    /// A time of the run; its last if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub t: Option<f64>,
    pub value: f64,
    /// How far from `value` it may be.
    pub tolerance: f64,
}

/// A file of a package: a relative path that stays in it.
fn inside(file: &str) -> bool {
    !file.is_empty()
        && !file.contains('\\')
        && Path::new(file)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

impl Manifest {
    /// Read and check a manifest's text.
    pub fn read(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if let Some(n) = v.get("format").and_then(Value::as_u64) {
            if n != u64::from(PLUGIN_FORMAT) {
                return Err(format!(
                    "format {n} is not known to this version ({PLUGIN_FORMAT})"
                ));
            }
        }
        if let Some(k) = ["code", "blocks", "views"]
            .iter()
            .find(|k| v.get(**k).is_some())
        {
            return Err(format!(
                "`{k}`: this version reads packages of models; plugin code is not \
                 built yet (ADR 0123)"
            ));
        }
        let m: Manifest = serde_json::from_str(text).map_err(|e| e.to_string())?;
        for (key, text) in [
            ("name", &m.name),
            ("version", &m.version),
            ("summary", &m.summary),
            ("license", &m.license),
        ] {
            if text.trim().is_empty() {
                return Err(format!("`{key}` is empty"));
            }
        }
        for (name, file) in &m.models {
            if !crate::subsystems::valid_name(name) {
                return Err(format!(
                    "models.{name}: a model's name is letters, digits and '_'"
                ));
            }
            if !inside(file) {
                return Err(format!(
                    "models.{name}: '{file}' is not a file in the package"
                ));
            }
        }
        for (k, t) in m.tests.iter().enumerate() {
            if !inside(&t.model) {
                return Err(format!(
                    "tests[{k}].model: '{}' is not a file in the package",
                    t.model
                ));
            }
            if t.source.trim().is_empty() {
                return Err(format!(
                    "tests[{k}].source: say where the expected values come from"
                ));
            }
            if t.expect.is_empty() {
                return Err(format!("tests[{k}].expect: a test expects some value"));
            }
            for (j, e) in t.expect.iter().enumerate() {
                if !(e.tolerance.is_finite() && e.tolerance >= 0.0) {
                    return Err(format!(
                        "tests[{k}].expect[{j}].tolerance: must be 0 or more, got {}",
                        e.tolerance
                    ));
                }
            }
        }
        Ok(m)
    }

    /// The manifest of the package at `package`, found from `folder`, else
    /// the thread's, as every file a model names (ADR 0092).
    pub fn of(package: &str, folder: Option<&Path>) -> Result<Self, String> {
        let at = simsandbox_core::reading::find(Path::new(package).join(MANIFEST), folder)?;
        let text = std::fs::read_to_string(&at).map_err(|e| format!("{}: {e}", at.display()))?;
        Self::read(&text).map_err(|e| format!("{}: {e}", at.display()))
    }
}

/// `sat.tracking` in parts: a plugin's short name and what it offers.
pub fn split(name: &str) -> Option<(&str, &str)> {
    name.split_once('.')
}

/// The file of the model `name` in the package at `package`, written as a
/// use's `file` is: found from `folder`.
fn file_in(package: &str, name: &str, folder: Option<&Path>) -> Result<String, String> {
    let m = Manifest::of(package, folder)?;
    let file = m.models.get(name).ok_or_else(|| {
        let known: Vec<&str> = m.models.keys().map(String::as_str).collect();
        format!(
            "the plugin {} offers no model '{name}' (it offers: {})",
            m.name,
            if known.is_empty() {
                "none".to_string()
            } else {
                known.join(", ")
            }
        )
    })?;
    Ok(Path::new(package).join(file).to_string_lossy().into_owned())
}

/// The file the model `name` (`sat.tracking`) is, by the plugins listed in
/// `plugins`, written as a use's `file` is.
pub fn file_named(
    name: &str,
    plugins: &BTreeMap<String, String>,
    folder: Option<&Path>,
) -> Result<String, String> {
    let (alias, model) = split(name).ok_or_else(|| format!("'{name}' names no plugin"))?;
    let package = plugins.get(alias).ok_or_else(|| not_listed(alias))?;
    file_in(package, model, folder)
}

fn not_listed(alias: &str) -> String {
    format!("no plugin '{alias}' is listed here (`plugins`)")
}

impl BlockEntry {
    /// The model file it names, found from `folder`: its `file`, or the
    /// file of a package's model. `None` if it names none (a model defined
    /// in the file, or no model).
    pub fn model_file(&self, folder: Option<&Path>) -> Option<Result<String, String>> {
        if let Some(f) = &self.file {
            return Some(Ok(f.clone()));
        }
        let (_, name) = split(self.model.as_deref()?)?;
        Some(match &self.package {
            Some(p) => file_in(p, name, folder),
            None => Err(not_listed(
                self.model
                    .as_deref()
                    .and_then(split)
                    .map_or("", |(alias, _)| alias),
            )),
        })
    }

    /// The model defined in the file that it names, if it names one.
    pub fn definition_name(&self) -> Option<&str> {
        self.model.as_deref().filter(|m| split(m).is_none())
    }
}

/// The `plugins` of a file checked as it is read: plain short names that
/// no built-in type starts with, each with a folder.
pub(crate) fn check_list(plugins: &BTreeMap<String, String>) -> Result<(), FileError> {
    for (alias, package) in plugins {
        let at = format!("plugins.{alias}");
        if !crate::subsystems::valid_name(alias) {
            return Err(invalid(
                at,
                "a plugin's short name is letters, digits and '_'",
            ));
        }
        if BUILT_IN.contains(&alias.as_str()) {
            return Err(invalid(
                at,
                format!("'{alias}' is what built-in types start with: choose another short name"),
            ));
        }
        if package.trim().is_empty() {
            return Err(invalid(at, "names the plugin's folder"));
        }
    }
    Ok(())
}

/// Every plugin `file` lists is read, used or not, and every model its
/// blocks name in one is offered, so a mistake shows where it is written.
/// Those of the models defined in it too.
pub(crate) fn check(file: &ModelFile, folder: Option<&Path>) -> Result<(), FileError> {
    fn walk(
        file: &ModelFile,
        outer: &BTreeMap<String, String>,
        at: &str,
        folder: Option<&Path>,
    ) -> Result<(), FileError> {
        for (alias, package) in &file.plugins {
            Manifest::of(package, folder)
                .map_err(|e| invalid(format!("{at}plugins.{alias}"), e))?;
        }
        let mut scope = outer.clone();
        scope.extend(file.plugins.clone());
        for (k, b) in file.blocks.iter().enumerate() {
            if let Some(name) = b.model.as_deref().filter(|m| split(m).is_some()) {
                file_named(name, &scope, folder)
                    .map_err(|e| invalid(format!("{at}blocks[{k}].model"), e))?;
            }
        }
        for (name, v) in &file.models {
            if let Ok(d) = crate::compose::read_definition(name, v) {
                walk(&d, &scope, &format!("{at}models.{name}."), folder)?;
            }
        }
        Ok(())
    }
    walk(file, &BTreeMap::new(), "", folder)
}

/// Whether anything in `v`, a model as written, names what the plugin
/// `alias` offers.
pub(crate) fn names(v: &Value, alias: &str) -> bool {
    match v {
        Value::Object(o) => o.iter().any(|(k, x)| match x {
            Value::String(s) if k == "model" => split(s).is_some_and(|(a, _)| a == alias),
            x => names(x, alias),
        }),
        Value::Array(a) => a.iter().any(|x| names(x, alias)),
        _ => false,
    }
}

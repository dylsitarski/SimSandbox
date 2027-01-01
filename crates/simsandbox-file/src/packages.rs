//! Plugin packages (ADR 0123): a folder with a manifest, `plugin.json`,
//! listed by a model under a short name (`"plugins": {"sat":
//! "plugins/satellite"}`). What a package offers is `sat.NAME`; its models
//! are used by name, `"model": "sat.tracking"`, and are then model files
//! like any other. Its blocks are types, `"type": "sat.sgp4"`, of the model
//! that lists it ([`types`]), and its views view types; their code runs in
//! `simsandbox-plugins`.

pub mod blocks;
pub mod files;
pub mod views;

use crate::{invalid, BlockEntry, FileError, ModelFile};
use blocks::{BlockDef, Code};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use simsandbox_core::registry::Registry;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use views::ViewDef;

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
    /// The code of its blocks and views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Code>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub blocks: BTreeMap<String, BlockDef>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub views: BTreeMap<String, ViewDef>,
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
        match (&m.code, m.blocks.is_empty() && m.views.is_empty()) {
            (None, false) => {
                return Err("`blocks` and `views` need `code`: the module they are in".into())
            }
            (Some(c), _) => {
                c.check(&m.blocks)?;
                if c.process.is_some() && !m.views.is_empty() {
                    return Err(
                        "views: a program draws none: a view's code is a WebAssembly \
                                module, in a package of its own"
                            .into(),
                    );
                }
            }
            _ => {}
        }
        let blocks = m.blocks.keys().map(|n| ("blocks", n));
        for (what, name) in blocks.chain(m.views.keys().map(|n| ("views", n))) {
            // Its functions are named after it.
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || name.is_empty()
                || name.starts_with(|c: char| c.is_ascii_digit())
            {
                return Err(format!(
                    "{what}.{name}: its name is to be ASCII letters, digits and '_', not \
                     starting with a digit"
                ));
            }
        }
        for (name, b) in &m.blocks {
            b.spec(name).map_err(|e| format!("blocks.{name}.{e}"))?;
        }
        for (name, v) in &m.views {
            v.check().map_err(|e| format!("views.{name}.{e}"))?;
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

impl Manifest {
    /// The files of its package, in `folder`, that may bear on what its
    /// program computes: all but the manifest and its models (ADR 0126
    /// point 6).
    pub fn program_files(&self, folder: &Path) -> Result<Vec<String>, String> {
        let models = self
            .models
            .values()
            .chain(self.tests.iter().map(|t| &t.model));
        let models: std::collections::BTreeSet<&String> = models.collect();
        let mut files = files::all(folder)?;
        files.retain(|f| f != MANIFEST && !models.contains(f));
        Ok(files)
    }

    /// Whether a test of the package, whose folder is `package`, runs a
    /// model that uses its block `name` (ADR 0123 point 11).
    pub fn tests_block(&self, name: &str, package: &Path) -> bool {
        self.tests.iter().any(|t| {
            let Ok(at) = simsandbox_core::reading::find(&t.model, Some(package)) else {
                return false;
            };
            let Some(v) = std::fs::read(&at)
                .ok()
                .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            else {
                return false;
            };
            let here = simsandbox_core::reading::resolve(package);
            let folder = at.parent().unwrap_or(package);
            v.get("plugins")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .filter(|(_, p)| {
                    p.as_str()
                        .is_some_and(|p| simsandbox_core::reading::resolve(&folder.join(p)) == here)
                })
                .any(|(alias, _)| {
                    let wanted = format!("{alias}.{name}");
                    has_type(&v, &wanted)
                })
        })
    }
}

/// Whether a block anywhere in the model `v` is of type `wanted`.
fn has_type(v: &Value, wanted: &str) -> bool {
    match v {
        Value::Object(o) => o
            .iter()
            .any(|(k, x)| (k == "type" && x.as_str() == Some(wanted)) || has_type(x, wanted)),
        Value::Array(a) => a.iter().any(|x| has_type(x, wanted)),
        _ => false,
    }
}

/// `registry` with the block types of `plugins`, found from `folder`,
/// else the thread's (ADR 0123 point 7). A package that cannot be read adds
/// none; [`check`] says why where the model is loaded.
pub fn types<'a>(
    registry: &'a Registry,
    plugins: &BTreeMap<String, String>,
    folder: Option<&Path>,
) -> Cow<'a, Registry> {
    let mut out = Cow::Borrowed(registry);
    for (alias, at) in found(plugins, folder) {
        let _ = out.to_mut().add_plugin(alias, &at);
    }
    out
}

/// The packages of `plugins` that are there, each by its short name and
/// its folder in full, so that it is not looked for again from another.
pub fn found<'a>(
    plugins: &'a BTreeMap<String, String>,
    folder: Option<&'a Path>,
) -> impl Iterator<Item = (&'a str, PathBuf)> {
    plugins.iter().filter_map(move |(alias, package)| {
        let at = simsandbox_core::reading::find(Path::new(package).join(MANIFEST), folder).ok()?;
        let at = at.parent().filter(|_| at.is_file())?;
        let at = std::path::absolute(at).unwrap_or_else(|_| at.to_path_buf());
        Some((alias.as_str(), at))
    })
}

/// [`types`] for the model file `file`, with those its definitions list
/// themselves where the short name is not the file's own.
pub fn types_of<'a>(registry: &'a Registry, file: &ModelFile) -> Cow<'a, Registry> {
    let mut all = file.plugins.clone();
    fn inner(v: &Value, all: &mut BTreeMap<String, String>) {
        for d in v.as_object().into_iter().flat_map(|o| o.values()) {
            if let Some(p) = d.get("plugins").and_then(Value::as_object) {
                for (k, x) in p {
                    if let Some(x) = x.as_str() {
                        all.entry(k.clone()).or_insert_with(|| x.to_string());
                    }
                }
            }
            if let Some(m) = d.get("models") {
                inner(m, all);
            }
        }
    }
    for (name, v) in &file.models {
        inner(&serde_json::json!({ name: v }), &mut all);
    }
    types(registry, &all, file.folder.as_deref())
}

/// [`types_of`] for a model file's text, found from `folder`; the registry
/// as it is if the text is no model.
pub fn types_of_text<'a>(
    registry: &'a Registry,
    text: &str,
    folder: Option<&Path>,
) -> Cow<'a, Registry> {
    // Most models list none: not parsed.
    if !text.contains("\"plugins\"") {
        return Cow::Borrowed(registry);
    }
    match ModelFile::from_json_unresolved(text, false) {
        Ok((mut f, _)) => {
            f.folder = folder.map(Path::to_path_buf);
            types_of(registry, &f)
        }
        Err(_) => Cow::Borrowed(registry),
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

pub(crate) fn not_listed(alias: &str) -> String {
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
            block_type(&b.type_name, &scope, folder)
                .map_err(|e| invalid(format!("{at}blocks[{k}].type"), e))?;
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

/// The block type `name`, if it names a plugin's, is one the plugin
/// offers. Built-in types and others are left to the registry.
fn block_type(
    name: &str,
    plugins: &BTreeMap<String, String>,
    folder: Option<&Path>,
) -> Result<(), String> {
    let Some((alias, block)) = split(name) else {
        return Ok(());
    };
    let Some(package) = plugins.get(alias) else {
        return Ok(());
    };
    let m = Manifest::of(package, folder)?;
    if m.blocks.contains_key(block) {
        return Ok(());
    }
    let known: Vec<&str> = m.blocks.keys().map(String::as_str).collect();
    Err(format!(
        "the plugin {} offers no block '{block}' (it offers: {}){}",
        m.name,
        if known.is_empty() {
            "none".to_string()
        } else {
            known.join(", ")
        },
        if m.models.contains_key(block) {
            format!(": it is a model, used by \"model\": \"{name}\"")
        } else {
            String::new()
        }
    ))
}

/// Put `child`'s plugins in `file`'s list, for the blocks of `child` that
/// are put in place in `file` (ADR 0123 point 2): under the same short
/// name where it is free or the same package, else under one of its own,
/// which `child`'s blocks then use. `folder` is where `file`'s are found
/// from, `at` where `child`'s are, if elsewhere.
pub(crate) fn adopt(
    file: &mut ModelFile,
    child: &mut ModelFile,
    folder: Option<&Path>,
    at: Option<&Path>,
) {
    let place = |p: &str| match folder {
        Some(f) => simsandbox_core::reading::resolve(&f.join(p)),
        None => PathBuf::from(p),
    };
    let mut renamed: BTreeMap<String, String> = BTreeMap::new();
    for (alias, package) in std::mem::take(&mut child.plugins) {
        let package = match at {
            Some(f) => f.join(&package).to_string_lossy().into_owned(),
            None => package,
        };
        let there = file
            .plugins
            .iter()
            .find(|(_, p)| **p == package || place(p) == place(&package))
            .map(|(a, _)| a.clone());
        let name = there.unwrap_or_else(|| {
            let mut name = alias.clone();
            let mut n = 2;
            while file.plugins.contains_key(&name) {
                name = format!("{alias}_{n}");
                n += 1;
            }
            file.plugins.insert(name.clone(), package);
            name
        });
        if name != alias {
            renamed.insert(alias, name);
        }
    }
    if renamed.is_empty() {
        return;
    }
    let new = |name: &str| {
        let (alias, rest) = split(name)?;
        Some(format!("{}.{rest}", renamed.get(alias)?))
    };
    let inner = child.subsystems.values_mut().flat_map(|s| &mut s.blocks);
    for b in child.blocks.iter_mut().chain(inner) {
        if let Some(n) = new(&b.type_name) {
            b.type_name = n;
        }
        // A use on its own clock keeps the folder found for it.
        if let Some(n) = b.model.as_deref().and_then(new) {
            b.model = Some(n);
        }
    }
}

/// Whether anything in `v`, a model as written, names what the plugin
/// `alias` offers.
pub(crate) fn names(v: &Value, alias: &str) -> bool {
    match v {
        Value::Object(o) => o.iter().any(|(k, x)| match x {
            Value::String(s) if k == "model" || k == "type" => {
                split(s).is_some_and(|(a, _)| a == alias)
            }
            x => names(x, alias),
        }),
        Value::Array(a) => a.iter().any(|x| names(x, alias)),
        _ => false,
    }
}

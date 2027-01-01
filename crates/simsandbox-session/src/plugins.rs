//! Plugin packages (ADR 0123): what one offers, and running its tests.

use crate::run::Results;
use crate::Session;
use serde_json::{json, Value};
use simsandbox_core::block::BlockSpec;
use simsandbox_core::reading;
use simsandbox_core::registry::{BlockConfig, Registry};
use simsandbox_file::packages::{self, Expected, Manifest, Test, MANIFEST};
use simsandbox_file::ModelFile;
use simsandbox_plugins::checks::{self, Trial};
use simsandbox_views::ViewRegistry;
use std::path::{Path, PathBuf};

/// The package `name` leads to, if it is one: a folder holding a
/// manifest, or the manifest itself.
pub fn package_at(name: &str) -> Option<PathBuf> {
    let p = Path::new(name);
    if p.join(MANIFEST).is_file() {
        return Some(p.to_path_buf());
    }
    (p.is_file() && p.file_name().is_some_and(|n| n == MANIFEST)).then(|| {
        match p.parent() {
            Some(f) if !f.as_os_str().is_empty() => f,
            _ => Path::new("."),
        }
        .to_path_buf()
    })
}

/// Run `f` with the package `folder` as the project read.
fn opened<T>(folder: &Path, f: impl FnOnce(&Path) -> T) -> T {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_path_buf());
    reading::opening(Some(&folder), || f(&folder))
}

fn read_model(file: &str, folder: &Path) -> Result<(ModelFile, String, PathBuf), String> {
    let at = reading::find(file, Some(folder))?;
    let text = std::fs::read_to_string(&at).map_err(|e| format!("{}: {e}", at.display()))?;
    let (m, _) = ModelFile::from_json(&text).map_err(|e| format!("{file}: {e}"))?;
    let inner = at.parent().unwrap_or(folder).to_path_buf();
    Ok((m, text, inner))
}

/// `views` with the view types of the plugins `file` lists (ADR 0123
/// point 7).
pub fn view_types(views: &ViewRegistry, file: &ModelFile) -> ViewRegistry {
    let mut r = views.clone();
    let folder = file.folder.clone().or_else(reading::current_folder);
    simsandbox_plugins::view::register(&mut r, &file.plugins, folder.as_deref());
    r
}

/// What the package a model lists as `package` is and offers, as
/// `describe` and `check` give it.
pub fn describe(package: &str, folder: Option<&Path>) -> Result<Value, String> {
    let m = Manifest::of(package, folder)?;
    let root = match folder {
        Some(f) => f.join(package),
        None => PathBuf::from(package),
    };
    let models: serde_json::Map<String, Value> = m
        .models
        .iter()
        .map(|(name, file)| {
            let v = match read_model(file, &root) {
                Ok((d, _, _)) => {
                    let mut v = crate::compose::interface(&d);
                    v["summary"] = json!(d.description);
                    v["params"] = d
                        .params
                        .iter()
                        .map(|(n, p)| json!({"name": n, "value": p.value, "unit": p.unit, "description": p.description}))
                        .collect();
                    v
                }
                Err(e) => json!({"error": e}),
            };
            (name.clone(), v)
        })
        .collect();
    Ok(json!({
        "package": m.name,
        "version": m.version,
        "summary": m.summary,
        "license": m.license,
        "folder": package,
        "blocks": blocks(&m, &root),
        "views": views(&m, &root),
        "models": models,
        "tests": m.tests.len(),
    }))
}

/// The blocks of the package `m` in `root`, from its manifest: none is run.
fn blocks(m: &Manifest, root: &Path) -> serde_json::Map<String, Value> {
    let r = own_types(&crate::examples::registry(), root);
    m.blocks
        .keys()
        .map(|name| {
            let mut v = crate::describe::block_type(&r, &format!("{SELF}.{name}"));
            // The name is the model's to give.
            if let Some(o) = v.as_object_mut() {
                o.remove("type");
                o.remove("plugin");
                o.remove("settings");
            }
            (name.clone(), v)
        })
        .collect()
}

/// The views of the package `m` in `root`, from its manifest.
fn views(m: &Manifest, root: &Path) -> serde_json::Map<String, Value> {
    let mut r = ViewRegistry::new();
    let own = [(SELF.to_string(), ".".to_string())].into();
    simsandbox_plugins::view::register(&mut r, &own, Some(root));
    (m.views.iter())
        .filter_map(|(name, def)| {
            let mut v = crate::describe::view_type(r.get(&format!("{SELF}.{name}"))?);
            if let Some(o) = v.as_object_mut() {
                for k in ["type", "label", "presets", "applies_to"] {
                    o.remove(k);
                }
            }
            v["camera"] = json!(def.camera);
            Some((name.clone(), v))
        })
        .collect()
}

/// The short name a package has for itself here.
const SELF: &str = "this";

fn own_types(r: &Registry, package: &Path) -> Registry {
    let mut r = r.clone();
    // A package that does not read was reported before this.
    let _ = r.add_plugin(SELF, package);
    r
}

/// The values a type is tried with: its parameters as given, its inputs
/// near 1, else 0.
fn trials(spec: &BlockSpec, params: Vec<f64>, dt: f64) -> [Trial; 2] {
    let n = spec.input_len();
    let near: Vec<f64> = (0..n).map(|k| 1.0 + 0.125 * (k % 8) as f64).collect();
    [near, vec![0.0; n]].map(|inputs| Trial {
        params: params.clone(),
        inputs,
        dt,
    })
}

/// The errors `check` gives for the plugins' blocks of a model that loads:
/// each type once, with the parameters of the first block of it.
pub(crate) fn misbehaving(text: &str, registry: &Registry) -> Vec<Value> {
    if !text.contains("\"plugins\"") {
        return Vec::new();
    }
    let loaded = crate::study::without_running_studies(|| Session::load("check", text, registry));
    let Ok(s) = loaded else {
        return Vec::new();
    };
    let folder = s.flat.folder.clone().or_else(reading::current_folder);
    let r = packages::types(registry, &s.flat.plugins, folder.as_deref());
    let rows = s.params();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for b in &s.flat.blocks {
        // A program does not start to be looked at: `test` runs these.
        let plugin = r.info(&b.type_name).and_then(|i| i.plugin.as_ref());
        let of_plugin = plugin.is_some_and(|p| p.program.is_none());
        if !of_plugin || !seen.insert(&b.type_name) {
            continue;
        }
        let Some(block) = s
            .ids
            .get(&b.name)
            .and_then(|&i| s.sim_model().block(i).ok())
        else {
            continue;
        };
        let spec = block.spec();
        let params: Vec<f64> = (spec.params.iter())
            .map(|p| {
                let key = format!("{}.{}", b.name, p.name);
                let row = rows.iter().find(|r| r.key == key);
                row.map_or(p.default, |r| r.value)
            })
            .collect();
        let config = b.config(folder.as_deref());
        let tried = checks::problems(&r, &b.type_name, &config, &trials(spec, params, s.dt));
        // One that ran with none of the values may still run in the model.
        for p in tried.unwrap_or_default() {
            out.push(json!({"block": b.name, "message": format!("{}: {p}", b.type_name)}));
        }
    }
    out
}

/// [`misbehaving`] for every block of the package in `folder`, with its
/// manifest's own parameters.
fn blocks_tested(m: &Manifest, folder: &Path, registry: &Registry) -> Vec<(String, Value)> {
    let r = own_types(registry, folder);
    let one = |name: &String| -> Value {
        let ty = format!("{SELF}.{name}");
        let spec = match r.build(&ty, name, &BlockConfig::default()) {
            Ok(b) => b.spec().clone(),
            Err(e) => return json!({"ok": false, "errors": [{"message": e.to_string()}]}),
        };
        let params = spec.params.iter().map(|p| p.default).collect();
        let c = BlockConfig::default();
        match checks::problems(&r, &ty, &c, &trials(&spec, params, 0.01)) {
            Ok(found) => json!({
                "ok": found.is_empty(),
                "errors": found.iter().map(|p| json!({"message": p})).collect::<Vec<_>>(),
            }),
            Err(e) => json!({
                "ok": false,
                "errors": [{"message": format!("its steps could not be repeated, as it fails with its default parameters: {e}")}],
            }),
        }
    };
    m.blocks.keys().map(|n| (n.clone(), one(n))).collect()
}

/// [`describe`] for a package on its own, not listed by a model.
pub fn describe_folder(folder: &Path) -> Result<Value, String> {
    opened(folder, |f| {
        let mut v = describe(".", Some(f))?;
        v["folder"] = json!(reading::shown(f));
        Ok(v)
    })
}

/// Test a package: the steps of every block repeated
/// ([`checks`](simsandbox_plugins::checks)), every view drawn
/// ([`tried`](simsandbox_plugins::view::tried)), `check` on every model it offers, its inputs given
/// zeros as a study gives them, and each of its tests run. `ok` when all pass.
pub fn test(folder: &Path, registry: &Registry) -> Value {
    // Its programs start (ADR 0126 point 3), if allowed.
    reading::computing(true, || tested(folder, registry))
}

fn tested(folder: &Path, registry: &Registry) -> Value {
    opened(folder, |folder| {
        let m = match Manifest::of(".", Some(folder)) {
            Ok(m) => m,
            Err(e) => return json!({"ok": false, "errors": [{"message": e}]}),
        };
        let mut ok = true;
        let mut models = serde_json::Map::new();
        for (name, file) in &m.models {
            let errors = match checked(file, folder, registry) {
                Ok(report) => report["errors"].clone(),
                Err(e) => json!([{"message": e}]),
            };
            let passed = errors.as_array().is_some_and(Vec::is_empty);
            ok &= passed;
            models.insert(name.clone(), json!({"ok": passed, "errors": errors}));
        }
        let mut blocks = serde_json::Map::new();
        for (name, v) in blocks_tested(&m, folder, registry) {
            ok &= v["ok"] == true;
            blocks.insert(name, v);
        }
        let mut views = serde_json::Map::new();
        let mut notices = Vec::new();
        for (name, def) in &m.views {
            let module = m.code.as_ref().and_then(|c| c.wasm.as_deref());
            let module = folder.join(module.unwrap_or_default());
            let t = simsandbox_plugins::view::tried(&module, name, def);
            ok &= t.errors.is_empty();
            let errors: Vec<Value> = t.errors.iter().map(|e| json!({"message": e})).collect();
            views.insert(
                name.clone(),
                json!({"ok": errors.is_empty(), "errors": errors}),
            );
            notices.extend(t.warnings.iter().map(|w| format!("{name}: {w}")));
        }
        let unproven = (m.blocks.iter())
            .filter(|(n, b)| b.claims_quantitative() && !m.tests_block(n, folder))
            .map(|(n, _)| {
                format!("{n} counts as qualitative: no test compares it with a known solution")
            });
        notices.extend(unproven);
        // What `check` warns of in the tests' models, such as a view that
        // is not there: a run does not look at it.
        let mut looked = std::collections::BTreeSet::new();
        for t in m.tests.iter().filter(|t| looked.insert(&t.model)) {
            let report = checked(&t.model, folder, registry).unwrap_or_default();
            let warnings = report["warnings"].as_array().into_iter().flatten();
            notices.extend(warnings.map(|w| {
                let text = w["message"].as_str().map_or(w.to_string(), str::to_string);
                format!("{}: {text}", t.model)
            }));
        }
        let tests: Vec<Value> = m.tests.iter().map(|t| run(t, folder, registry)).collect();
        ok &= tests.iter().all(|t| t["ok"] == true);
        json!({"ok": ok, "package": m.name, "version": m.version,
               "errors": [], "warnings": notices, "blocks": blocks, "views": views, "models": models, "tests": tests})
    })
}

fn checked(file: &str, folder: &Path, registry: &Registry) -> Result<Value, String> {
    let (mut model, _, inner) = read_model(file, folder)?;
    simsandbox_file::compose::expose_inputs(&mut model);
    Ok(reading::in_folder(Some(&inner), || {
        crate::describe::check(&model.to_json(), registry)
    }))
}

fn run(t: &Test, folder: &Path, registry: &Registry) -> Value {
    let results = read_model(&t.model, folder).and_then(|(_, text, inner)| {
        // To the last time asked for; to the model's own end if one is
        // compared there.
        let times: Option<Vec<f64>> = t.expect.iter().map(|e| e.t).collect();
        let end = times.and_then(|ts| ts.into_iter().reduce(f64::max));
        reading::in_folder(Some(&inner), || {
            crate::run::run(&text, registry, end.filter(|&t| t > 0.0), None)
        })
    });
    let mut v = json!({"model": t.model, "source": t.source});
    match results {
        Err(e) => {
            v["ok"] = json!(false);
            v["error"] = json!(e);
        }
        Ok(r) => {
            let compared: Vec<Value> = t.expect.iter().map(|e| compare(e, &r)).collect();
            v["ok"] = json!(compared.iter().all(|c| c["ok"] == true));
            v["compared"] = json!(compared);
        }
    }
    v
}

/// One expected value beside the run's.
fn compare(e: &Expected, r: &Results) -> Value {
    let mut v = json!({"signal": e.signal, "t": e.t, "value": e.value, "tolerance": e.tolerance});
    match value_at(&e.signal, e.t, r) {
        Ok(got) => {
            v["got"] = json!(got);
            // A NaN is within no tolerance.
            v["ok"] = json!((got - e.value).abs() <= e.tolerance);
        }
        Err(why) => {
            v["error"] = json!(why);
            v["ok"] = json!(false);
        }
    }
    v
}

fn value_at(signal: &str, t: Option<f64>, r: &Results) -> Result<f64, String> {
    let times = r
        .index
        .iter()
        .find(|(n, _)| n == "t")
        .map(|(_, v)| v)
        .ok_or("the run has no times: a test compares a model's outputs in time")?;
    let row = match t {
        None => times.len().checked_sub(1),
        Some(t) => times
            .iter()
            .position(|x| (x - t).abs() <= 1e-9 * t.abs().max(1.0)),
    }
    .ok_or_else(|| match t {
        Some(t) => format!("{t} is not a time of the run: choose a multiple of its step"),
        None => "the run has no rows".to_string(),
    })?;
    let (name, element) = match signal.strip_suffix(']').and_then(|s| s.rsplit_once('[')) {
        Some((n, i)) => (n, Some(i)),
        None => (signal, None),
    };
    let o = r.outputs.iter().find(|o| o.name == name).ok_or_else(|| {
        let known: Vec<&str> = r.outputs.iter().map(|o| o.name.as_str()).collect();
        format!("no output '{name}'; the run has {}", known.join(", "))
    })?;
    let n = o.shape.len();
    let k = match element {
        None if n == 1 => 0,
        None => return Err(format!("{name} has {n} values: name one, {name}[0]")),
        Some(i) => i
            .parse::<usize>()
            .ok()
            .filter(|&i| i < n)
            .ok_or_else(|| format!("{name} has {n} values: no element '{i}'"))?,
    };
    Ok(o.values[row * n + k])
}

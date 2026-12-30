//! Plugin packages (ADR 0123): what one offers, and running its tests.

use crate::run::Results;
use serde_json::{json, Value};
use simsandbox_core::reading;
use simsandbox_core::registry::Registry;
use simsandbox_file::packages::{Expected, Manifest, Test, MANIFEST};
use simsandbox_file::ModelFile;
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
        "models": models,
        "tests": m.tests.len(),
    }))
}

/// [`describe`] for a package on its own, not listed by a model.
pub fn describe_folder(folder: &Path) -> Result<Value, String> {
    opened(folder, |f| {
        let mut v = describe(".", Some(f))?;
        v["folder"] = json!(reading::shown(f));
        Ok(v)
    })
}

/// Test a package: `check` on every model it offers, its inputs given
/// zeros as a study gives them, and each of its tests run. `ok` when all pass.
pub fn test(folder: &Path, registry: &Registry) -> Value {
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
        let tests: Vec<Value> = m.tests.iter().map(|t| run(t, folder, registry)).collect();
        ok &= tests.iter().all(|t| t["ok"] == true);
        json!({"ok": ok, "package": m.name, "version": m.version,
               "errors": [], "models": models, "tests": tests})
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

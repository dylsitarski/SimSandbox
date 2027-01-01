//! The Definitions projection (ADR 0108 point 1): each block shown where it
//! is defined, with what it is now. Typed equations as an equation sheet
//! (each line, what it declares, its unit and current value); a
//! mechanism as its bodies and the picture it offers; a study as its
//! design; any other block as its parameters. The app's Definitions pane
//! and the headless `explain --definition` read the same JSON.

use crate::edit_use::Target;
use crate::session::Session;
use serde_json::{json, Value};

/// What a line of typed equations declares or defines, and its name:
/// `param k`, `state x`, `input u`, `rate x` (`dx/dt = …`), `map x`
/// (`x[n+1] = …`), `defined y` (`y = …`), another statement by its word
/// (`table pts`), `equation` for one between expressions (`x^2 = a`), or
/// `note` for a comment line.
pub fn declares(line: &str) -> Option<(&'static str, String)> {
    let code = line.split('#').next().unwrap_or("").trim();
    if code.is_empty() {
        return line
            .trim()
            .starts_with('#')
            .then(|| ("note", String::new()));
    }
    let ident = |s: &str| -> String {
        s.trim()
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect()
    };
    for (word, what) in [
        ("param", "param"),
        ("state", "state"),
        ("unknown", "unknown"),
        ("input", "input"),
        ("grid", "grid"),
        ("table", "table"),
        ("edges", "edges"),
        ("cells", "cells"),
        ("sides", "sides"),
        ("start", "start"),
    ] {
        if let Some(rest) = code.strip_prefix(word).and_then(|r| r.strip_prefix(' ')) {
            if !rest.trim_start().starts_with('=') {
                return Some((what, ident(rest)));
            }
        }
    }
    let (lhs, _) = code.split_once('=')?;
    let lhs = lhs.trim();
    if let Some(x) = lhs.strip_prefix('d').and_then(|r| r.strip_suffix("/dt")) {
        return Some(("rate", ident(x)));
    }
    if let Some(x) = lhs.strip_suffix('\'') {
        return Some(("rate", ident(x)));
    }
    if lhs.contains("[n+1]") {
        return Some(("map", ident(lhs)));
    }
    let name = ident(lhs);
    if name != lhs || name.starts_with(|c: char| c.is_ascii_digit()) {
        return Some(("equation", String::new()));
    }
    Some(("defined", name))
}

/// [`declares`] of each line of a block: with unknowns (ADR 0127), a line
/// `name = …` whose name another declares is an equation for them.
pub fn declared_by(lines: &[String]) -> Vec<Option<(&'static str, String)>> {
    let mut all: Vec<_> = lines.iter().map(|l| declares(l)).collect();
    if !all.iter().flatten().any(|d| d.0 == "unknown") {
        return all;
    }
    for k in 0..all.len() {
        let Some(("defined", name)) = &all[k] else {
            continue;
        };
        let of = |j: usize| all[j].as_ref().filter(|d| d.1 == *name).map(|d| d.0);
        let known = (0..all.len()).any(|j| match of(j) {
            Some("defined") => j < k,
            Some(what) => what != "equation",
            None => false,
        });
        if known {
            all[k] = Some(("equation", String::new()));
        }
    }
    all
}

/// The definition of a node of the data layer (ADR 0118 point 6): a
/// probe (`probe:NAME`), a filter (`filter:NAME`) or the recorder
/// (`recorder`), as its entry in the file with what it does; `None` for
/// any other name.
fn observer_definition(s: &Session, node: &str) -> Option<Result<Value, String>> {
    let c = &s.file.controls;
    let as_json = |v: Result<Value, serde_json::Error>| v.map_err(|e| e.to_string());
    if let Some(name) = node.strip_prefix("probe:") {
        let Some(p) = c.probes.iter().find(|p| p.name == name) else {
            return Some(Err(format!("no probe '{name}'")));
        };
        return Some(
            as_json(serde_json::to_value(p))
                .map(|entry| json!({"block": node, "kind": "probe", "name": name, "probe": entry})),
        );
    }
    if let Some(name) = node.strip_prefix("filter:") {
        let Some(f) = c.filters.iter().find(|f| f.name == name) else {
            return Some(Err(format!("no filter '{name}'")));
        };
        return Some(as_json(serde_json::to_value(f)).map(|entry| {
            json!({
                "block": node,
                "kind": "filter",
                "name": name,
                "type": f.type_name,
                "filter": entry,
                "outputs": f.outputs(),
            })
        }));
    }
    if node == crate::observers::RECORDER {
        let Some(r) = &c.recorder else {
            return Some(Err("the model has no recorder".into()));
        };
        return Some(Ok(json!({
            "block": node,
            "kind": "recorder",
            "every": r.every(),
            "mb": r.mb(),
        })));
    }
    None
}

/// Where a block inside a used or studied model is written: the uses
/// leading to it (`inside`), the `file` holding its model (none: this one)
/// and the `model` defined there (none: the file itself), and, for one
/// defined in this file, how many `uses` it has.
pub fn written_in(file: &simsandbox_file::ModelFile, path: &str, target: &Target) -> Value {
    let mut at = json!({"inside": path});
    if let Some(f) = &target.file {
        at["file"] = json!(f.display().to_string());
    }
    if !target.def.is_empty() {
        at["model"] = json!(target.def.join("/"));
        if target.file.is_none() {
            at["uses"] = json!(crate::edit_use::uses_of(file, target));
        }
    }
    at
}

/// A block's values, with units, as its file writes them, for one that does not run
/// (the inside of a study): set on the block, else its equations' default.
fn as_written(
    entry: &simsandbox_file::BlockEntry,
    folder: Option<&std::path::Path>,
) -> std::collections::BTreeMap<String, (f64, String)> {
    let mut out = std::collections::BTreeMap::new();
    if entry.type_name == simsandbox_eq::registry::EQUATIONS {
        let set = simsandbox_core::reading::in_folder(folder, || {
            simsandbox_eq::EquationSet::parse(&entry.name, &entry.equations)
        });
        if let Ok(set) = set {
            for p in &simsandbox_eq::OdeSystem::spec(&set).params {
                let unit = if p.unit == simsandbox_core::units::Unit::DIMENSIONLESS {
                    String::new()
                } else {
                    p.unit.to_string()
                };
                out.insert(p.name.clone(), (p.default, unit));
            }
        }
    }
    for (name, v) in &entry.params {
        match v.number() {
            Some(v) => out.entry(name.clone()).or_default().0 = v,
            // Set by a formula: its value is not known here.
            None => {
                out.remove(name);
            }
        }
    }
    out
}

/// The definition of block `block`, with its values now: one of the
/// model's own level by name, or one inside a used or studied model by its
/// path (`car1/car`), then with `written` saying where; with `block`
/// empty, the model's own (`model_definition`).
pub fn definition(s: &Session, block: &str) -> Result<Value, String> {
    if block.is_empty() {
        return Ok(model_definition(s));
    }
    if !s.file.blocks.iter().any(|b| b.name == block) {
        if let Some(d) = observer_definition(s, block) {
            return d;
        }
    }
    let (level, name, written) = match block.rsplit_once('/') {
        None => (None, block, None),
        Some((path, name)) => {
            let steps: Vec<String> = path.split('/').map(str::to_string).collect();
            let (m, target) = crate::edit_use::level_at(&s.file, s.file.folder.as_deref(), &steps)?;
            let at = written_in(&s.file, path, &target);
            (Some(m), name, Some(at))
        }
    };
    let file = level.as_ref().unwrap_or(&s.file);
    let entry = file
        .blocks
        .iter()
        .find(|b| b.name == name)
        .ok_or_else(|| match &written {
            None => format!("no block '{block}'"),
            Some(w) => format!(
                "no block '{name}' in {}",
                w["inside"].as_str().unwrap_or("")
            ),
        })?;
    let mut d = defined(s, block, entry, file.folder.as_deref(), false);
    if let Some(w) = written {
        d["written"] = w;
    }
    Ok(d)
}

/// The definition of `entry`, `block` as edited and not running yet (ADR
/// 0125): with the values the run has for it, else those written.
pub fn edited(
    s: &Session,
    block: &str,
    entry: &simsandbox_file::BlockEntry,
    folder: Option<&std::path::Path>,
) -> Value {
    defined(s, block, entry, folder, true)
}

/// The definition of `entry`, which the run knows as `block`, its files
/// found from `folder`; `edited` when it is not the one running.
fn defined(
    s: &Session,
    block: &str,
    entry: &simsandbox_file::BlockEntry,
    folder: Option<&std::path::Path>,
    edited: bool,
) -> Value {
    let params = s.params();
    let outputs = s.outputs_of(block);
    // Inside a study nothing runs here, nor what waits: the values as
    // written.
    let still = if edited || block.contains('/') && !s.ids.contains_key(block) {
        as_written(entry, folder)
    } else {
        Default::default()
    };
    let value_of = |name: &str| -> Option<(f64, String)> {
        let key = format!("{block}.{name}");
        params
            .iter()
            .find(|r| r.key == key)
            .map(|r| (r.value, r.unit.clone()))
            .or_else(|| {
                outputs
                    .iter()
                    .find(|(n, _, _)| n == name)
                    .map(|(_, v, u)| (*v, u.clone()))
            })
            // An input: what its wire carries now.
            .or_else(|| {
                let c = s.flat.connections.iter().find(|c| c.to == key)?;
                let (from, port) = c.from.rsplit_once('.')?;
                s.outputs_of(from)
                    .into_iter()
                    .find(|(n, _, _)| n == port)
                    .map(|(_, v, u)| (v, u))
            })
            .or_else(|| still.get(name).cloned())
    };
    if entry.is_use() {
        return json!({
            "block": block,
            "kind": "model",
            "model": entry.model.clone().or_else(|| entry.file.clone()),
        });
    }
    if entry.type_name == simsandbox_eq::registry::EQUATIONS {
        let lines: Vec<Value> = entry
            .equations
            .iter()
            .zip(declared_by(&entry.equations))
            .enumerate()
            .map(|(k, (text, declared))| {
                let mut line = json!({"line": k + 1, "text": text});
                if let Some((what, name)) = declared {
                    line["what"] = json!(what);
                    if !name.is_empty() {
                        line["name"] = json!(name);
                        if let Some((v, unit)) = value_of(&name) {
                            line["value"] = json!(v);
                            line["unit"] = json!(unit);
                        }
                        // The signal feeding an input, as the run names it.
                        let key = format!("{block}.{name}");
                        if let Some(c) = s.flat.connections.iter().find(|c| c.to == key) {
                            line["from"] = json!(c.from);
                        }
                    }
                }
                if let Some((_, note)) = text.split_once('#') {
                    if !text.trim_start().starts_with('#') {
                        line["note"] = json!(note.trim());
                    }
                }
                line
            })
            .collect();
        return json!({
            "block": block,
            "type": entry.type_name,
            "kind": "equations",
            "editor": "equations",
            "lines": lines,
        });
    }
    if !entry.bodies.is_empty() {
        let pictures: Vec<String> = s
            .templates()
            .keys()
            .filter(|k| {
                k.strip_prefix(block)
                    .is_some_and(|r| r.starts_with('/') && !r[1..].contains('/'))
            })
            .cloned()
            .collect();
        let mut d = json!({
            "block": block,
            "type": entry.type_name,
            "kind": "bodies",
            "editor": "mechanism",
            "bodies": entry.bodies,
            "pictures": pictures,
            "graph": bodies_graph(&entry.bodies),
        });
        // Its sketch at the start pose with its values now (ADR 0116
        // point 3), or why there is none.
        let values = |name: &str| {
            params
                .iter()
                .find(|r| r.owner == block && r.name == name)
                .map(|r| r.value)
                .or_else(|| still.get(name).map(|(v, _)| *v))
        };
        match sketch(block, &entry.bodies, values) {
            Ok(sk) => d["sketch"] = serde_json::to_value(sk).unwrap_or(Value::Null),
            Err(e) => d["sketch_error"] = json!(e),
        }
        // Each body's ports and its joint's (ADR 0116 point 6), and those
        // the model chose to show on the node (empty: what the type
        // suggests).
        if let Ok(rows) = simsandbox_mech::rows::read(&lines_of(&entry.bodies)) {
            let ports: Vec<_> = rows
                .iter()
                .map(simsandbox_mech::drawing::ports_of)
                .collect();
            d["ports"] = serde_json::to_value(ports).unwrap_or(Value::Null);
        }
        d["show"] = json!(entry.show);
        return d;
    }
    if entry.type_name == simsandbox_file::STUDY {
        return json!({
            "block": block,
            "type": entry.type_name,
            "kind": "study",
            "model": entry.model.clone().or_else(|| entry.file.clone()),
            "sample": entry.sample,
        });
    }
    let values: Vec<Value> = params
        .iter()
        .filter(|r| r.owner == block)
        .map(|r| json!({"name": r.name, "value": r.value, "unit": r.unit, "role": r.role.name()}))
        .chain(
            still
                .iter()
                .map(|(n, (v, _))| json!({"name": n, "value": v})),
        )
        .collect();
    json!({
        "block": block,
        "type": entry.type_name,
        "kind": "parameters",
        "params": values,
    })
}

/// A mechanism's sketch at its start (ADR 0116 point 3) from its rows as
/// the model file writes them, its parameters' values from `value`.
pub fn sketch(
    block: &str,
    rows: &[serde_json::Map<String, Value>],
    value: impl Fn(&str) -> Option<f64>,
) -> Result<simsandbox_mech::sketch::Sketch, String> {
    if rows.is_empty() {
        // Nothing drawn yet: the ground to draw the first body on.
        let g = value("g").unwrap_or(9.81);
        return Ok(simsandbox_mech::sketch::Sketch::empty(g));
    }
    let rows = simsandbox_mech::rows::read(&lines_of(rows))?;
    simsandbox_mech::sketch::Sketch::new(block, &rows, value)
}

/// A mechanism's bodies and joints as a graph (ADR 0115 step 5): the
/// ground and each body a node, with its depth in the tree (the ground 0)
/// and its place among the nodes of that depth; each joint an edge from
/// the parent to the body it carries, with its kind.
pub fn bodies_graph(rows: &[serde_json::Map<String, Value>]) -> Value {
    let text = |r: &serde_json::Map<String, Value>, k: &str| {
        r.get(k).and_then(Value::as_str).unwrap_or("").to_string()
    };
    let mut depth: std::collections::BTreeMap<String, usize> = [("ground".to_string(), 0)].into();
    let mut slots: Vec<usize> = vec![1];
    let mut nodes = vec![json!({"name": "ground", "depth": 0, "slot": 0, "row": null})];
    let mut edges = Vec::new();
    for (k, r) in rows.iter().enumerate() {
        let (name, parent) = (text(r, "name"), text(r, "parent"));
        let d = depth.get(&parent).copied().unwrap_or(0) + 1;
        depth.insert(name.clone(), d);
        if slots.len() <= d {
            slots.resize(d + 1, 0);
        }
        nodes.push(
            json!({"name": name, "depth": d, "slot": slots[d], "row": k, "mass": r.get("mass")}),
        );
        slots[d] += 1;
        edges.push(
            json!({"from": parent, "to": name, "joint": text(r, "joint"), "kind": text(r, "kind")}),
        );
    }
    json!({"nodes": nodes, "edges": edges})
}

/// The rows as the block's definition lines, one JSON object each.
fn lines_of(rows: &[serde_json::Map<String, Value>]) -> Vec<String> {
    rows.iter()
        .map(|r| Value::Object(r.clone()).to_string())
        .collect()
}

/// How long Try runs (s), its step (s) and how many steps a frame is:
/// 60 frames a second.
pub const TRY_SECONDS: f64 = 3.0;
const TRY_DT: f64 = 1.0 / 600.0;
const TRY_KEEP: usize = 10;

/// Try (ADR 0116 point 7): mechanism `block` of `rows` run alone for
/// [`TRY_SECONDS`] with `method`, its parameters at `value` where given,
/// else their defaults (its inputs at their defaults: nothing is wired).
/// Nothing is recorded; the frames are the bodies' poses.
pub fn trial(
    block: &str,
    rows: &[serde_json::Map<String, Value>],
    method: &str,
    value: impl Fn(&str) -> Option<f64>,
) -> Result<simsandbox_mech::trial::Trial, String> {
    simsandbox_mech::trial::trial(
        block,
        &lines_of(rows),
        method,
        value,
        TRY_SECONDS,
        TRY_DT,
        TRY_KEEP,
    )
}

/// The model's own definition (ADR 0118 point 4), as Definitions shows it
/// with nothing selected: `{"kind": "own"}` with its `title`, its own
/// `params` (each `name`, `value`, `unit`, `description` and `formula`
/// when one sets it), the `outputs` and `inputs` it offers to models using
/// it (ADR 0073, ADR 0074), and its `uses`: each model it defines with the
/// blocks that use it.
pub fn model_definition(s: &Session) -> Value {
    let params: Vec<Value> = s
        .params()
        .iter()
        .filter(|r| r.owner.is_empty())
        .map(|r| {
            let mut p = json!({
                "name": r.name,
                "value": r.value,
                "unit": r.unit,
                "description": r.description,
            });
            if let Some(f) = &r.formula {
                p["formula"] = f.clone().into();
            }
            p
        })
        .collect();
    let outputs: Vec<Value> = s
        .file
        .outputs
        .iter()
        .map(|o| json!({"name": o.name, "from": o.from}))
        .collect();
    let inputs: Vec<Value> = s
        .file
        .inputs
        .iter()
        .map(|i| json!({"name": i.name, "to": i.to, "unit": i.unit}))
        .collect();
    let uses: Vec<Value> = s
        .file
        .models
        .keys()
        .map(|m| {
            let by: Vec<&str> = s
                .file
                .blocks
                .iter()
                .filter(|b| b.model.as_deref() == Some(m.as_str()))
                .map(|b| b.name.as_str())
                .collect();
            json!({"model": m, "uses": by})
        })
        .collect();
    json!({
        "block": "",
        "kind": "own",
        "title": s.title,
        "params": params,
        "outputs": outputs,
        "inputs": inputs,
        "uses": uses,
    })
}

#[cfg(test)]
mod tests {
    use super::{bodies_graph, declares};

    #[test]
    fn a_probe_a_filter_and_the_recorder_have_definitions() {
        use serde_json::{json, Value};
        // ADR 0118 point 6: the data layer's nodes are edited in
        // Definitions, and read headless by their node names.
        let r = crate::examples::registry();
        let text = include_str!("../../../examples/coupled-oscillators.ssbx.json");
        let mut file: Value = serde_json::from_str(text).unwrap();
        file["controls"]["probes"] =
            json!([{"name": "p", "record": ["a.x"], "every": {"steps": 5}}]);
        file["controls"]["recorder"] = json!({"every": 4});
        let s = crate::session::Session::load_in("osc", &file.to_string(), &r, None).unwrap();
        let d = super::definition(&s, "filter:energy").unwrap();
        assert_eq!(
            (d["kind"].as_str(), d["type"].as_str()),
            (Some("filter"), Some("expression"))
        );
        assert_eq!(d["outputs"], json!(["energy"]));
        assert!(d["filter"]["expr"].as_str().unwrap().starts_with("0.5*"));
        let d = super::definition(&s, "probe:p").unwrap();
        assert_eq!(d["kind"], "probe");
        assert_eq!(d["probe"]["record"], json!(["a.x"]));
        assert_eq!(d["probe"]["every"]["steps"], 5);
        let d = super::definition(&s, "recorder").unwrap();
        assert_eq!(
            (d["kind"].as_str(), d["every"].as_u64()),
            (Some("recorder"), Some(4))
        );
        assert!(super::definition(&s, "probe:none")
            .unwrap_err()
            .contains("no probe"));
        assert!(super::definition(&s, "filter:none").is_err());
    }

    #[test]
    fn with_no_block_the_definition_is_the_models_own() {
        // ADR 0118 point 4: its own parameters, what it offers and its uses.
        let r = crate::examples::registry();
        let platoon = include_str!("../../../examples/platoon.ssbx.json");
        let s = crate::session::Session::load_in("platoon", platoon, &r, None).unwrap();
        let d = super::definition(&s, "").unwrap();
        assert_eq!(d["kind"], "own");
        let names: Vec<&str> = d["params"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|p| p["name"].as_str())
            .collect();
        assert!(names.contains(&"kp") && names.contains(&"ki"), "{names:?}");
        let follower = d["uses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|u| u["model"] == "follower")
            .unwrap();
        assert_eq!(follower["uses"].as_array().unwrap().len(), 3);
        let cartpole = include_str!("../../../examples/cartpole.ssbx.json");
        let s = crate::session::Session::load_in("cartpole", cartpole, &r, None).unwrap();
        let d = super::definition(&s, "").unwrap();
        let offered: Vec<&str> = d["outputs"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|o| o["name"].as_str())
            .collect();
        assert_eq!(offered, ["x", "theta"]);
    }

    #[test]
    fn a_mechanisms_bodies_are_a_tree_from_the_ground() {
        let rows: Vec<serde_json::Map<String, serde_json::Value>> = serde_json::from_value(serde_json::json!([
            {"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1},
            {"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute", "mass": 0.1},
            {"name": "arm", "parent": "cart", "joint": "elbow", "kind": "revolute", "mass": 0.2}
        ]))
        .unwrap();
        let g = bodies_graph(&rows);
        let node = |n: &str| {
            g["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| x["name"] == n)
                .unwrap()
                .clone()
        };
        assert_eq!(
            (
                node("ground")["depth"].clone(),
                node("cart")["depth"].clone()
            ),
            (0.into(), 1.into())
        );
        assert_eq!(
            (node("pole")["slot"].clone(), node("arm")["slot"].clone()),
            (0.into(), 1.into())
        );
        assert_eq!(node("arm")["row"], 2);
        let e = &g["edges"][1];
        assert_eq!(
            (e["from"].as_str(), e["to"].as_str(), e["joint"].as_str()),
            (Some("cart"), Some("pole"), Some("hinge"))
        );
    }

    #[test]
    fn a_lines_declaration_is_read_by_its_first_word_or_its_left_side() {
        assert_eq!(
            declares("param k [1/s] = 2 as tuning # gain"),
            Some(("param", "k".into()))
        );
        assert_eq!(declares("state x [m] = 0"), Some(("state", "x".into())));
        assert_eq!(declares("input u, F"), Some(("input", "u".into())));
        assert_eq!(declares("dx/dt = v"), Some(("rate", "x".into())));
        assert_eq!(declares("v' = -x"), Some(("rate", "v".into())));
        assert_eq!(
            declares("x[n+1] = r*x[n]*(1 - x[n])"),
            Some(("map", "x".into()))
        );
        assert_eq!(
            declares("F = -k*x # the spring"),
            Some(("defined", "F".into()))
        );
        assert_eq!(declares("# what it is"), Some(("note", String::new())));
        assert_eq!(declares("param = 2"), Some(("defined", "param".into())));
        assert_eq!(declares(""), None);
        assert_eq!(
            declares("unknown E [rad] = 1"),
            Some(("unknown", "E".into()))
        );
        assert_eq!(declares("x^2 = 4"), Some(("equation", String::new())));
        assert_eq!(declares("0 = x + 1"), Some(("equation", String::new())));
    }
}

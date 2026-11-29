//! Older files' wires into parameters, converted as they are read (ADR
//! 0115 point 8). A wire now feeds only an input: a parameter its block
//! type makes an input (a mechanism's forces), one written as an input in
//! typed equations (`input F [N] = 0`), or one the model lists in the
//! block's `inputs`. A file written before, where a wire drives any
//! parameter (ADR 0075), is converted:
//!
//! - into a block's parameter: in typed equations the `param` line becomes
//!   an `input` line, keeping its value as the default; in a block of
//!   another type the parameter is listed in `inputs`;
//! - into a used model's declared parameter (`shaken/F`, a model defined
//!   in the file): each block value inside that the parameter sets
//!   becomes an input the same way, so the declared parameter acts as the
//!   model's input with a default, settable per use.
//!
//! Each level is converted: the file and every model defined in it.

use crate::BlockEntry;
use serde_json::Value;
use simsandbox_core::registry::Registry;
use std::path::Path;

/// The file with its wires into parameters made wires into inputs, and a
/// sentence per change; the text as given when nothing changed.
pub fn wired_parameters(
    text: &str,
    registry: &Registry,
    folder: Option<&Path>,
) -> (String, Vec<String>) {
    let Ok(mut root) = serde_json::from_str::<Value>(text) else {
        return (text.to_string(), Vec::new());
    };
    // The retired `drive` role (ADR 0115 point 9): its parameters are
    // inputs with defaults.
    let mut notes = drive_lines(&mut root);
    // What each level's wires feed: (level, block, name), a level being
    // `None` for the file or a model's name.
    let mut wanted: Vec<(Option<String>, String, String)> = Vec::new();
    let mut levels: Vec<(Option<String>, &Value)> = vec![(None, &root)];
    if let Some(models) = root.get("models").and_then(Value::as_object) {
        levels.extend(models.iter().map(|(k, v)| (Some(k.clone()), v)));
    }
    for (level, value) in levels {
        let blocks = value.get("blocks").and_then(Value::as_array);
        for c in value
            .get("connections")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(to) = c.get("to").and_then(Value::as_str) else {
                continue;
            };
            // A used model's declared parameter: what it sets inside.
            if let Some((use_name, param)) = to.split_once('/') {
                if param.contains(['/', '.']) {
                    continue;
                }
                let model = blocks
                    .into_iter()
                    .flatten()
                    .find(|b| b.get("name").and_then(Value::as_str) == Some(use_name))
                    .and_then(|b| b.get("model").and_then(Value::as_str));
                let Some(model) = model else { continue };
                let def = root.get("models").and_then(|m| m.get(model));
                let declared = def
                    .and_then(|d| d.get("params"))
                    .and_then(Value::as_object)
                    .is_some_and(|p| p.contains_key(param));
                if !declared {
                    continue;
                }
                for b in def
                    .and_then(|d| d.get("blocks"))
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let Some(values) = b.get("params").and_then(Value::as_object) else {
                        continue;
                    };
                    for (k, v) in values {
                        if v.as_str().map(str::trim) == Some(param) {
                            let name = b.get("name").and_then(Value::as_str).unwrap_or("");
                            wanted.push((Some(model.to_string()), name.to_string(), k.clone()));
                        }
                    }
                }
                continue;
            }
            if let Some((block, name)) = to.split_once('.') {
                wanted.push((level.clone(), block.to_string(), name.to_string()));
            }
        }
    }
    // Each model's declared parameters, for studies of it.
    let root_models: std::collections::BTreeMap<String, Vec<String>> = root
        .get("models")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(k, v)| {
            let declared = v
                .get("params")
                .and_then(Value::as_object)
                .map(|p| p.keys().cloned().collect())
                .unwrap_or_default();
            (k.clone(), declared)
        })
        .collect();
    for (level, block, name) in wanted {
        let (at, target) = match &level {
            None => (String::new(), &mut root),
            Some(m) => match root.get_mut("models").and_then(|ms| ms.get_mut(m.as_str())) {
                Some(def) => (format!("models.{m}: "), def),
                None => continue,
            },
        };
        let Some(b) = target
            .get_mut("blocks")
            .and_then(Value::as_array_mut)
            .and_then(|bs| {
                bs.iter_mut()
                    .find(|b| b.get("name").and_then(Value::as_str) == Some(block.as_str()))
            })
        else {
            continue;
        };
        // A study's parameters are its model's declared ones (ADR 0070); it
        // is not built alone.
        let study_param = b.get("type").and_then(Value::as_str) == Some(crate::STUDY)
            && b.get("model")
                .and_then(Value::as_str)
                .and_then(|m| root_models.get(m))
                .is_some_and(|declared| declared.contains(&name));
        if study_param {
            if let Some(list) = b
                .as_object_mut()
                .map(|o| {
                    o.entry("inputs")
                        .or_insert_with(|| Value::Array(Vec::new()))
                })
                .and_then(Value::as_array_mut)
            {
                if !list.iter().any(|v| v.as_str() == Some(name.as_str())) {
                    list.push(Value::String(name.clone()));
                    notes.push(format!(
                        "{at}{block}: '{name}' listed in its inputs, keeping its value as the default: a wire feeds it, and a wire feeds only inputs (ADR 0115)"
                    ));
                }
            }
            continue;
        }
        if let Some(note) = make_input(b, &name, registry, folder) {
            notes.push(format!("{at}{note}"));
        }
    }
    if notes.is_empty() {
        return (text.to_string(), notes);
    }
    let text = serde_json::to_string_pretty(&root).unwrap_or_else(|_| text.to_string());
    (text, notes)
}

/// A typed-equations line declaring parameter `name`, as `param NAME…`.
fn param_line(lines: &[Value], name: &str) -> Option<usize> {
    lines.iter().position(|l| {
        let t = l.as_str().unwrap_or("").trim_start();
        t.strip_prefix("param ").is_some_and(|rest| {
            rest.trim_start()
                .strip_prefix(name)
                .is_some_and(|after| after.is_empty() || after.starts_with([' ', '[', '=']))
        })
    })
}

/// Make parameter `name` of block `b` an input, if it is a parameter and
/// not one already; a sentence saying so.
fn make_input(
    b: &mut Value,
    name: &str,
    registry: &Registry,
    folder: Option<&Path>,
) -> Option<String> {
    let entry = serde_json::from_value::<BlockEntry>(b.clone()).ok()?;
    if entry.is_use() || entry.inputs.iter().any(|i| i == name) {
        return None;
    }
    let built = registry
        .build(&entry.type_name, &entry.name, &entry.config(folder))
        .ok()?;
    let spec = built.spec();
    let p = spec.params.iter().find(|p| p.name == name)?;
    if p.input || spec.inputs().any(|q| q.name == name) {
        return None;
    }
    let block = &entry.name;
    // Typed equations (`eq.equations`; the file crate does not depend on
    // the domain crate).
    if entry.type_name == "eq.equations" {
        let lines = b.get_mut("equations").and_then(Value::as_array_mut)?;
        if let Some(k) = param_line(lines, name) {
            let line = lines[k].as_str().unwrap_or("").to_string();
            let indent = line.len() - line.trim_start().len();
            lines[k] = Value::String(format!(
                "{}input {}",
                &line[..indent],
                &line[indent + "param ".len()..]
            ));
            return Some(format!(
                "{block}: 'param {name}' is now 'input {name}', keeping its value as the default: a wire feeds it, and a wire feeds only inputs (ADR 0115)"
            ));
        }
    }
    let list = b
        .as_object_mut()?
        .entry("inputs")
        .or_insert_with(|| Value::Array(Vec::new()));
    list.as_array_mut()?.push(Value::String(name.to_string()));
    Some(format!(
        "{block}: '{name}' listed in its inputs, keeping its value as the default: a wire feeds it, and a wire feeds only inputs (ADR 0115)"
    ))
}

/// Typed-equations lines `param NAME … as drive` (ADR 0109's role, retired
/// by ADR 0115) rewritten `input NAME … = value`, at every level; a
/// sentence per line.
fn drive_lines(root: &mut Value) -> Vec<String> {
    let mut notes = Vec::new();
    let mut levels: Vec<(String, &mut Value)> = Vec::new();
    let (top, models) = match root.as_object_mut() {
        Some(o) => {
            let models = o.remove("models");
            (o, models)
        }
        None => return notes,
    };
    let mut models = models;
    if let Some(blocks) = top.get_mut("blocks") {
        levels.push((String::new(), blocks));
    }
    let mut defs: Vec<(String, &mut Value)> = Vec::new();
    if let Some(Value::Object(ms)) = models.as_mut() {
        for (k, v) in ms.iter_mut() {
            if let Some(blocks) = v.get_mut("blocks") {
                defs.push((format!("models.{k}: "), blocks));
            }
        }
    }
    levels.extend(defs);
    for (at, blocks) in levels {
        for b in blocks.as_array_mut().into_iter().flatten() {
            if b.get("type").and_then(Value::as_str) != Some("eq.equations") {
                continue;
            }
            let name = b
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            for line in b
                .get_mut("equations")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                let Some(text) = line.as_str() else { continue };
                let (code, note) = match text.split_once('#') {
                    Some((c, n)) => (c, Some(n)),
                    None => (text, None),
                };
                let trimmed = code.trim_start();
                let Some(rest) = trimmed.strip_prefix("param ") else {
                    continue;
                };
                let Some(head) = rest.trim_end().strip_suffix("as drive") else {
                    continue;
                };
                let indent = &code[..code.len() - trimmed.len()];
                let head = head.trim_end();
                let head = if head.contains('=') {
                    head.to_string()
                } else {
                    format!("{head} = 1")
                };
                let mut rewritten = format!("{indent}input {head}");
                if let Some(n) = note {
                    rewritten.push_str("  #");
                    rewritten.push_str(n);
                }
                let param = head.split_whitespace().next().unwrap_or("").to_string();
                *line = Value::String(rewritten);
                notes.push(format!(
                    "{at}{name}: 'param {param} … as drive' is now 'input {param}': the drive role is retired, its values are inputs with defaults (ADR 0115)"
                ));
            }
        }
    }
    if let (Some(m), Some(o)) = (models, root.as_object_mut()) {
        o.insert("models".into(), m);
    }
    notes
}

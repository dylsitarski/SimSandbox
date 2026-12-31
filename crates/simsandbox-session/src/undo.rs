//! Undo for canvas edits (ADR 0050). The app keeps the model file as it
//! was before each edit; undoing restores the parts the canvas edits
//! (blocks, wires, subsystems, declared parameters, groups, filters, views,
//! probes and their places) while keeping what changed elsewhere since: parameter
//! values, sliders, speed and the run settings. How much changed decides
//! how it applies: a layout alone or filters and views apply to the
//! running model, anything else rebuilds it.
//!
//! While the edited model does not work, the one that runs goes on and is
//! still changed live (sliders, pins, places): [`follow`] brings those
//! changes into the edited one (ADR 0125).

use serde_json::Value;
use simsandbox_file::{BlockEntry, ModelFile, ParamValue};

/// What separates two model files, as far as applying one goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Only where nodes sit.
    Layout,
    /// Filters and views (and places), not the model.
    Data,
    /// The model itself: it is rebuilt and the run restarts.
    Model,
}

/// `now` with the canvas-edited parts of `target`, keeping `now`'s
/// parameter values wherever a block (or declared parameter) of the same
/// name and type still has them.
pub fn canvas_state(now: &ModelFile, target: &ModelFile) -> ModelFile {
    let mut out = now.clone();
    out.blocks = carried(&now.blocks, &target.blocks);
    out.connections = target.connections.clone();
    out.subsystems = target.subsystems.clone();
    for (name, def) in &mut out.subsystems {
        if let Some(old) = now.subsystems.get(name) {
            def.blocks = carried(&old.blocks, &def.blocks);
            for (p, d) in &mut def.params {
                if let Some(o) = old.params.get(p) {
                    d.value = o.value;
                }
            }
        }
    }
    out.params = target.params.clone();
    for (p, d) in &mut out.params {
        if let Some(o) = now.params.get(p) {
            d.value = o.value;
        }
    }
    out.groups = target.groups.clone();
    // Models defined in the file and declared outputs (ADR 0068).
    out.models = target.models.clone();
    out.plugins = target.plugins.clone();
    out.outputs = target.outputs.clone();
    let _ = out.resolve_models();
    out.controls.filters = target.controls.filters.clone();
    out.controls.views = target.controls.views.clone();
    out.controls.probes = target.controls.probes.clone();
    out.controls.recorder = target.controls.recorder.clone();
    // Changed by edits only, never by the run going on.
    out.agent = target.agent;
    out.fusion = target.fusion;
    out.run.inputs = target.run.inputs.clone();
    // What is kept by a block's or parameter's name follows it: gone with
    // one that goes, back with one that comes back.
    let node = |key: &str| key.split(['.', '/']).next().unwrap_or(key).to_string();
    let named = |f: &ModelFile, key: &str| {
        let n = node(key);
        f.blocks.iter().any(|b| b.name == n) || f.params.contains_key(&n)
    };
    let c = &mut out.controls;
    c.params.retain(|k, _| named(target, k));
    for (k, v) in &target.controls.params {
        c.params.entry(k.clone()).or_insert_with(|| v.clone());
    }
    c.inputs.retain(|k, _| named(target, k));
    for (k, v) in &target.controls.inputs {
        c.inputs.entry(k.clone()).or_insert_with(|| v.clone());
    }
    for (mine, theirs) in [
        (&mut c.open, &target.controls.open),
        (&mut c.expand, &target.controls.expand),
    ] {
        if theirs.iter().all(|k| named(now, k)) && mine.iter().all(|k| named(target, k)) {
            continue;
        }
        mine.retain(|k| named(target, k));
        let back: Vec<String> = theirs.iter().filter(|k| !named(now, k)).cloned().collect();
        mine.extend(back);
        // In the order they were in.
        mine.sort_by_key(|k| theirs.iter().position(|t| t == k).unwrap_or(usize::MAX));
    }
    out
}

/// Whether `param` is measured the same in both forms of a block, so that
/// a value set in one can be set in the other: false only where typed
/// equations give it another unit.
pub fn same_unit(a: &BlockEntry, b: &BlockEntry, param: &str) -> bool {
    if a.type_name != b.type_name {
        return false;
    }
    if a.equations == b.equations {
        return true;
    }
    let unit = |e: &BlockEntry| -> Option<simsandbox_core::units::Unit> {
        let set = simsandbox_eq::EquationSet::parse(&e.name, &e.equations).ok()?;
        let spec = simsandbox_eq::OdeSystem::spec(&set);
        spec.params.iter().find(|p| p.name == param).map(|p| p.unit)
    };
    match (unit(a), unit(b)) {
        (Some(x), Some(y)) => x == y,
        _ => true,
    }
}

/// The block of the model itself a value's key is written in, and its name
/// there: `car1.mass`, and `car1/car.c`, a value inside a use.
pub fn written_at(key: &str) -> Option<(&str, &str)> {
    key.split_once(['.', '/'])
}

/// The number `key` (`block.param`, or a declared parameter) has in
/// `file`, where it is written there.
pub fn value_in(file: &ModelFile, key: &str) -> Option<f64> {
    match written_at(key) {
        None => file.params.get(key).map(|p| p.value),
        Some((block, param)) => {
            let b = file.blocks.iter().find(|b| b.name == block)?;
            b.params.get(param)?.number()
        }
    }
}

/// Write `value` for `key` in `file`, unless a formula gives it or there is
/// nothing of that name; returns whether it is written.
pub fn write_value(file: &mut ModelFile, key: &str, value: f64) -> bool {
    match written_at(key) {
        None => (file.params.get_mut(key).map(|p| p.value = value)).is_some(),
        Some((block, param)) => {
            let Some(b) = file.blocks.iter_mut().find(|b| b.name == block) else {
                return false;
            };
            if b.params.get(param).is_some_and(|v| v.number().is_none()) {
                return false;
            }
            b.params.insert(param.to_string(), value.into());
            true
        }
    }
}

/// Whether `key` of `now` is measured as `was` of `before` is
/// ([`same_unit`]).
pub fn same_measure(before: &ModelFile, was: &str, now: &ModelFile, key: &str) -> bool {
    let find = |f: &ModelFile, key: &str| {
        let (block, _) = written_at(key)?;
        f.blocks.iter().find(|b| b.name == block).cloned()
    };
    match (written_at(was), written_at(key)) {
        (None, None) => true,
        (Some(_), Some((_, param))) => match (find(before, was), find(now, key)) {
            (Some(a), Some(b)) => same_unit(&a, &b, param),
            _ => false,
        },
        _ => false,
    }
}

/// The values that differ between two states of one model: each by key,
/// before and now.
pub fn values_changed(before: &ModelFile, now: &ModelFile) -> Vec<(String, f64, f64)> {
    let params = now.params.keys().cloned();
    let blocks = now.blocks.iter().flat_map(|b| {
        let key = |p: &String| match p.contains('.') {
            true => format!("{}/{p}", b.name),
            false => format!("{}.{p}", b.name),
        };
        b.params.keys().map(key).collect::<Vec<_>>()
    });
    params
        .chain(blocks)
        .filter_map(|key| {
            let (was, is) = (value_in(before, &key)?, value_in(now, &key)?);
            (was.to_bits() != is.to_bits()).then_some((key, was, is))
        })
        .collect()
}

/// `document`, a model edited from the running one, with what changed on
/// the running one since (`run` then, `now` now): values, pins, places,
/// views. What the edits removed or made something else stays so.
pub fn follow(document: &ModelFile, run: &ModelFile, now: &ModelFile) -> ModelFile {
    if run == now {
        return document.clone();
    }
    // A value in a unit the edited block no longer has is not its value.
    let mut now = now.clone();
    for b in &mut now.blocks {
        let find = |f: &ModelFile| f.blocks.iter().find(|x| x.name == b.name).cloned();
        let (Some(d), Some(r)) = (find(document), find(run)) else {
            continue;
        };
        for (k, v) in &mut b.params {
            if let Some(was) = r.params.get(k).filter(|was| *was != v) {
                if !same_unit(&d, &r, k) {
                    *v = was.clone();
                }
            }
        }
    }
    let value = |f: &ModelFile| serde_json::from_str::<Value>(&f.to_json()).unwrap_or(Value::Null);
    let mut out = value(document);
    merge(&mut out, &value(run), &value(&now));
    match ModelFile::as_written(&out.to_string()) {
        Ok(mut f) => {
            f.folder.clone_from(&document.folder);
            f
        }
        // Not a form the file takes: the edits come first.
        Err(_) => document.clone(),
    }
}

/// Make in `doc` the changes from `base` to `now`.
fn merge(doc: &mut Value, base: &Value, now: &Value) {
    if base == now {
        return;
    }
    if doc == base {
        *doc = now.clone();
        return;
    }
    match (doc, base, now) {
        (Value::Object(d), Value::Object(b), Value::Object(n)) => {
            for (k, was) in b {
                match (n.get(k), d.get_mut(k)) {
                    (Some(is), Some(x)) => merge(x, was, is),
                    (None, Some(x)) if x == was => {
                        d.remove(k);
                    }
                    _ => {}
                }
            }
            for (k, is) in n {
                if !b.contains_key(k) && !d.contains_key(k) {
                    d.insert(k.clone(), is.clone());
                }
            }
        }
        (Value::Array(d), Value::Array(b), Value::Array(n)) => {
            if let (Some(_), Some(bn), Some(nn)) = (names(d), names(b), names(n)) {
                for (was, name) in b.iter().zip(&bn) {
                    let at = d.iter().position(|x| x["name"] == *name);
                    let is = nn.iter().position(|x| x == name).map(|k| &n[k]);
                    match (at, is) {
                        (Some(k), Some(is)) => merge(&mut d[k], was, is),
                        (Some(k), None) if d[k] == *was => {
                            d.remove(k);
                        }
                        _ => {}
                    }
                }
                for (is, name) in n.iter().zip(&nn) {
                    if !bn.contains(name) && !d.iter().any(|x| x["name"] == *name) {
                        d.push(is.clone());
                    }
                }
            } else if b.len() == n.len() {
                // Things without names (views), each in its place, or
                // where the edits put it.
                let same = d.len() == b.len();
                for (k, (was, is)) in b.iter().zip(n).enumerate() {
                    if was == is {
                        continue;
                    }
                    if let Some(j) = d.iter().position(|x| x == was) {
                        d[j] = is.clone();
                    } else if same {
                        merge(&mut d[k], was, is);
                    }
                }
            } else {
                d.retain(|x| !b.contains(x) || n.contains(x));
                d.extend(n.iter().filter(|x| !b.contains(x)).cloned());
            }
        }
        (d, b, n) => {
            // A number where the edits put a formula stays the formula.
            if std::mem::discriminant(d) == std::mem::discriminant(b) {
                *d = n.clone();
            }
        }
    }
}

/// The names of an array's elements, where each has its own.
fn names(v: &[Value]) -> Option<Vec<Value>> {
    let names: Vec<Value> = v
        .iter()
        .map(|x| x.get("name").filter(|n| n.is_string()).cloned())
        .collect::<Option<_>>()?;
    let own = names
        .iter()
        .enumerate()
        .all(|(k, n)| !names[..k].contains(n));
    own.then_some(names)
}

/// `target`'s blocks with the numeric parameter values of `now`'s blocks
/// of the same name and type: those `target` writes, and, where the block's
/// definition is the same (so its parameters are), those it leaves at
/// their defaults.
fn carried(now: &[BlockEntry], target: &[BlockEntry]) -> Vec<BlockEntry> {
    target
        .iter()
        .map(|b| {
            let mut b = b.clone();
            if let Some(o) = now
                .iter()
                .find(|o| o.name == b.name && o.type_name == b.type_name)
            {
                for (k, v) in &mut b.params {
                    if let (ParamValue::Number(_), Some(ParamValue::Number(x))) =
                        (&*v, o.params.get(k))
                    {
                        *v = ParamValue::Number(*x);
                    }
                }
                if o.equations == b.equations && o.settings == b.settings {
                    for (k, v) in &o.params {
                        if matches!(v, ParamValue::Number(_)) && !b.params.contains_key(k) {
                            b.params.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
            b
        })
        .collect()
}

/// A file without places: where nodes sit does not change the model.
fn unplaced(f: &ModelFile) -> ModelFile {
    let mut f = f.clone();
    for b in &mut f.blocks {
        b.canvas = None;
    }
    for def in f.subsystems.values_mut() {
        for b in &mut def.blocks {
            b.canvas = None;
        }
        for p in &mut def.inputs {
            p.canvas = None;
        }
        for p in &mut def.outputs {
            p.canvas = None;
        }
    }
    for x in &mut f.controls.filters {
        x.canvas = None;
    }
    for v in &mut f.controls.views {
        v.canvas = None;
    }
    for p in &mut f.controls.probes {
        p.canvas = None;
    }
    if let Some(r) = &mut f.controls.recorder {
        r.canvas = None;
    }
    f
}

/// How `next` differs from `now`.
pub fn change(now: &ModelFile, next: &ModelFile) -> Change {
    let (mut a, mut b) = (unplaced(now), unplaced(next));
    if a == b {
        return Change::Layout;
    }
    // A probe feeding the model is part of it (ADR 0063): when it records
    // changes the model.
    let feeding = |f: &ModelFile| -> Vec<(String, Option<simsandbox_file::ProbeEvery>)> {
        f.controls
            .probes
            .iter()
            .filter(|p| {
                f.connections
                    .iter()
                    .any(|c| c.from.starts_with(&format!("probe:{}.", p.name)))
            })
            .map(|p| (p.name.clone(), p.every.clone()))
            .collect()
    };
    if feeding(&a) != feeding(&b) {
        return Change::Model;
    }
    for f in [&mut a, &mut b] {
        f.controls.filters.clear();
        f.controls.views.clear();
        f.controls.probes.clear();
        f.controls.recorder = None;
    }
    if a == b {
        Change::Data
    } else {
        Change::Model
    }
}

/// Copy where every model node sits (blocks and subsystem ports at every
/// level) from `from` into `to`.
pub fn copy_layout(from: &ModelFile, to: &mut ModelFile) {
    let place = |src: &[BlockEntry], dst: &mut [BlockEntry]| {
        for b in dst {
            b.canvas = src.iter().find(|s| s.name == b.name).and_then(|s| s.canvas);
        }
    };
    place(&from.blocks, &mut to.blocks);
    for (name, def) in &mut to.subsystems {
        if let Some(src) = from.subsystems.get(name) {
            place(&src.blocks, &mut def.blocks);
            for p in &mut def.inputs {
                p.canvas = src
                    .inputs
                    .iter()
                    .find(|q| q.name == p.name)
                    .and_then(|q| q.canvas);
            }
            for p in &mut def.outputs {
                p.canvas = src
                    .outputs
                    .iter()
                    .find(|q| q.name == p.name)
                    .and_then(|q| q.canvas);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagram::{apply, Edit};
    use crate::examples::{registry, EXAMPLES};

    fn cruise() -> ModelFile {
        let e = EXAMPLES.iter().find(|e| e.name.contains("Cruise")).unwrap();
        ModelFile::from_json(e.text).unwrap().0
    }

    #[test]
    fn undoing_tells_layout_data_and_model_apart_and_keeps_values() {
        let r = registry();
        let before = cruise();
        let edited = |e: Edit| {
            let mut f = before.clone();
            apply(&mut f, &r, &e).unwrap();
            f
        };
        let moved = edited(Edit::Move {
            block: "car".into(),
            at: [5.0, 5.0],
        });
        assert_eq!(
            change(&moved, &canvas_state(&moved, &before)),
            Change::Layout
        );
        let shown = edited(Edit::Bind {
            from: "car.v".into(),
            to: "view:1.y".into(),
            many: true,
        });
        assert_eq!(change(&shown, &canvas_state(&shown, &before)), Change::Data);
        let mut cut = edited(Edit::Disconnect { to: "car.F".into() });
        assert_eq!(change(&cut, &canvas_state(&cut, &before)), Change::Model);
        // A slider moved after the edit keeps its value when undoing.
        cut.blocks[0]
            .params
            .insert("m".into(), ParamValue::Number(1234.0));
        let undone = canvas_state(&cut, &before);
        assert_eq!(undone.connections, before.connections);
        assert_eq!(undone.blocks[0].params["m"], ParamValue::Number(1234.0));
        // Layouts copy level by level.
        let mut back = moved.clone();
        copy_layout(&before, &mut back);
        assert_eq!(back.blocks[0].canvas, before.blocks[0].canvas);
    }

    #[test]
    fn what_changes_on_the_run_reaches_the_edited_model() {
        // ADR 0125 point 5: values, pins and places made on the run while
        // an edit waits; what the edit changed stays.
        let r = registry();
        let run = cruise();
        let mut doc = run.clone();
        for e in [
            Edit::Disconnect { to: "car.F".into() },
            Edit::SetFormula {
                block: "cruise".into(),
                param: "ki".into(),
                formula: "2*20".into(),
            },
            Edit::Add {
                type_name: "eq.pendulum".into(),
                at: [0.0, 0.0],
            },
        ] {
            apply(&mut doc, &r, &e).unwrap();
        }
        assert_eq!(follow(&doc, &run, &run), doc);
        let mut now = run.clone();
        now.blocks[0]
            .params
            .insert("m".into(), ParamValue::Number(1234.0));
        now.blocks[1]
            .params
            .insert("ki".into(), ParamValue::Number(7.0));
        now.blocks[0].canvas = Some([7.0, 8.0]);
        now.controls
            .params
            .insert("car.m".into(), simsandbox_file::ParamControl::default());
        now.controls.views.push(run.controls.views[0].clone());
        now.controls.speed = Some(3.0);
        let mut want = doc.clone();
        want.blocks[0].params = now.blocks[0].params.clone();
        want.blocks[0].canvas = now.blocks[0].canvas;
        want.controls = now.controls.clone();
        assert_eq!(follow(&doc, &run, &now).to_json(), want.to_json());
        // A block the edit removed stays removed.
        apply(
            &mut doc,
            &r,
            &Edit::Delete {
                block: "car".into(),
            },
        )
        .unwrap();
        let out = follow(&doc, &run, &now);
        assert!(!out.blocks.iter().any(|b| b.name == "car"));
        assert_eq!(out.connections, doc.connections);
    }

    #[test]
    fn a_value_in_another_unit_is_not_carried_over() {
        let text = |unit: &str| {
            format!(
                r#"{{"format": 1, "blocks": [{{"name": "a", "type": "eq.equations",
                "equations": ["param k [{unit}] = 2", "param g = 1", "y = k*g [{unit}]"],
                "params": {{"k": 2, "g": 1}}, "method": {{"name": "evaluate"}}}}]}}"#
            )
        };
        let read = |t: &str| ModelFile::from_json(t).unwrap().0;
        let (run, doc) = (read(&text("m")), read(&text("s")));
        let mut now = run.clone();
        for k in ["k", "g"] {
            now.blocks[0]
                .params
                .insert(k.into(), ParamValue::Number(5.0));
        }
        let out = follow(&doc, &run, &now);
        assert_eq!(out.blocks[0].params["k"], ParamValue::Number(2.0));
        assert_eq!(out.blocks[0].params["g"], ParamValue::Number(5.0));
    }

    #[test]
    fn undoing_any_edits_gives_the_first_file_again() {
        // ADR 0125: whether or not the models between work.
        let r = registry();
        let mut seed = 7u64;
        let mut pick = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 33) as usize % n.max(1)
        };
        for name in ["Cruise", "Platoon", "Cart-pole", "Predator"] {
            let e = EXAMPLES.iter().find(|e| e.name.contains(name)).unwrap();
            let (first, _) = ModelFile::from_json(e.text).unwrap();
            for round in 0..20 {
                let mut now = first.clone();
                let mut undo = Vec::new();
                for step in 0..12 {
                    let block = match now.blocks.len() {
                        0 => "none".to_string(),
                        n => now.blocks[pick(n)].name.clone(),
                    };
                    let e = match pick(8) {
                        0 => Edit::Delete { block },
                        1 => Edit::Rename {
                            from: block,
                            to: format!("new{round}_{step}"),
                        },
                        2 => Edit::Add {
                            type_name: "units.convert".into(),
                            at: [1.0, 2.0],
                        },
                        3 => match now.connections.len() {
                            0 => continue,
                            n => Edit::Disconnect {
                                to: now.connections[pick(n)].to.clone(),
                            },
                        },
                        4 => Edit::SetFormula {
                            block,
                            param: "k".into(),
                            formula: "nothing + (".into(),
                        },
                        5 => Edit::SetEquations {
                            block,
                            equations: vec!["dx/dt = -k*".into()],
                        },
                        6 => Edit::DeclareParam {
                            name: format!("p{step}"),
                            value: 1.0,
                            unit: "m".into(),
                        },
                        _ => match now.params.keys().next().cloned() {
                            None => continue,
                            Some(name) => Edit::RemoveParam { name },
                        },
                    };
                    let before = now.clone();
                    if apply(&mut now, &r, &e).is_ok() {
                        undo.push(before);
                    } else {
                        now = before;
                    }
                }
                for before in undo.iter().rev() {
                    now = canvas_state(&now, before);
                    assert_eq!(now.to_json(), before.to_json(), "{name}, round {round}");
                }
                assert_eq!(now.to_json(), first.to_json());
            }
        }
    }
}

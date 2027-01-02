//! What SimSandbox offers and what a model file holds, as JSON, for people
//! and AI agents working without the window (ADR 0039): the catalogue of
//! block, view and filter types (`simsandbox describe`) and the check of a
//! model file (`simsandbox check`).

use crate::Session;
use serde_json::{json, Value};
use simsandbox_core::block::{Block, Causality, MethodLabels, PortSpec, Shape};
use simsandbox_core::reading;
use simsandbox_core::registry::{BlockConfig, MethodSettings, Registry};
use simsandbox_file::FileError;
use simsandbox_views::{SlotKind, ViewRegistry, ViewType};

/// A port's shape. Grids are stored row by row (x fastest), points and
/// populations point by point.
pub fn shape(s: &Shape) -> Value {
    match *s {
        Shape::Scalar => json!({"kind": "scalar"}),
        Shape::Vector(n) => json!({"kind": "vector", "len": n}),
        Shape::Grid { nx, ny } => {
            json!({"kind": "grid", "nx": nx, "ny": ny, "order": "row by row, x fastest"})
        }
        Shape::Points { count, dim } => json!({"kind": "points", "count": count, "dim": dim}),
        Shape::Population { dim } => json!({"kind": "population", "dim": dim}),
        Shape::Rows { dim } => {
            json!({"kind": "rows", "dim": dim, "with": "ids and a structure version"})
        }
        Shape::Tensor { rank, dims } => {
            json!({"kind": "axes", "axes": dims[..rank].to_vec(), "order": "first axis fastest"})
        }
    }
}

/// A shape with its axes (ADR 0081): [`shape`], and `axes` as each axis's
/// name (when given) and length (`"rows"` for a table's), the first
/// varying fastest.
pub fn shape_with_axes(s: &Shape, names: &[String]) -> Value {
    let mut v = shape(s);
    let axes: Vec<Value> = s
        .axes()
        .iter()
        .enumerate()
        .map(|(k, a)| {
            let length = match a {
                simsandbox_core::block::AxisLen::Cells(n) => json!(n),
                simsandbox_core::block::AxisLen::Rows => json!("rows"),
            };
            match names.get(k) {
                Some(n) => json!({"name": n, "length": length}),
                None => json!({"length": length}),
            }
        })
        .collect();
    v["axes"] = Value::Array(axes);
    v
}

fn port(p: &PortSpec) -> Value {
    let mut v = json!({
        "name": p.name,
        "direction": if p.causality == Causality::Input { "input" } else { "output" },
        "unit": p.unit.to_string(),
        "shape": shape(&p.shape),
    });
    // Not suggested for its node (ADR 0115 point 5), when so.
    if !p.shown {
        v["shown"] = json!(false);
    }
    if !p.axis_names.is_empty() {
        v["axes"] = json!(p.axis_names);
    }
    if !p.feedthrough.is_empty() {
        v["depends_on"] = json!(p.feedthrough);
    }
    if !p.coordinate.is_empty() {
        let of: Vec<Value> = p
            .coordinate
            .iter()
            .map(|c| json!({"port": c.port, "axis": c.axis}))
            .collect();
        v["coordinate_of"] = json!(of);
    }
    // Its group and description (ADR 0109), when said.
    if let Some(g) = &p.group {
        v["group"] = json!(g);
    }
    if !p.description.is_empty() {
        v["description"] = json!(p.description);
    }
    v
}

/// Speed and accuracy labels (ADR 0004).
pub fn labels(l: MethodLabels) -> Value {
    json!({"speed": format!("{:?}", l.speed), "accuracy": format!("{:?}", l.accuracy)})
}

/// A Block's interface: ports, parameters, states and tables.
pub fn block(b: &dyn Block) -> Value {
    interface(b.spec())
}

fn interface(s: &simsandbox_core::block::BlockSpec) -> Value {
    json!({
        "domain": format!("{:?}", s.domain),
        // What the block is (ADR 0109): a typed-equations block's leading
        // comment lines.
        "summary": s.summary,
        "ports": s.ports.iter().map(port).collect::<Vec<_>>(),
        "params": s.params.iter().map(|p| json!({
            "name": p.name,
            "unit": p.unit.to_string(),
            "default": p.default,
            "suggested": [p.suggested_min, p.suggested_max],
            "initial_condition": p.initial_condition(),
            "role": p.role.name(),
            "key": p.key,
            "input": p.input,
            "shown": p.input && p.shown,
            "description": p.description,
        })).collect::<Vec<_>>(),
        "states": s.states.len(),
        "exactness": format!("{:?}", s.exactness),
        "tables": s.tables.iter().map(|t| json!({"name": t.name, "columns": t.columns})).collect::<Vec<_>>(),
    })
}

/// A file error as `check` reports it: where it is and what.
pub fn file_error(e: &FileError) -> Value {
    match e {
        FileError::Syntax {
            line,
            column,
            message,
        } => json!({"line": line, "column": column, "message": message}),
        FileError::Invalid { path, message } => json!({"path": path, "message": message}),
        FileError::UnsupportedFormat(_) => json!({"path": "format", "message": e.to_string()}),
    }
}

/// One block type: what it is, its methods (with their labels), settings
/// and, from an example built with its defaults, its interface.
pub fn block_type(r: &Registry, name: &str) -> Value {
    let Some(info) = r.info(name) else {
        return json!({"type": name, "summary": "(not described)"});
    };
    let plugin = info.plugin.as_ref();
    let methods: Vec<Value> = info
        .methods
        .iter()
        .map(|(m, options)| {
            let config = BlockConfig {
                method: MethodSettings::new(m),
                definition: info.definition.clone().unwrap_or_default(),
                update: None,
                ..Default::default()
            };
            // A plugin's from its manifest, its code not run (ADR 0123).
            let labels = match plugin {
                Some(p) => p.method.as_ref().map(|m| m.labels).or_else(|| {
                    let i = simsandbox_eq::Integrator::from_settings(&config.method);
                    i.ok().map(|i| i.labels())
                }),
                None => r
                    .build(name, "example", &config)
                    .ok()
                    .map(|b| b.method().labels),
            };
            json!({
                "name": m,
                "options": options,
                "labels": labels.map(self::labels),
            })
        })
        .collect();
    let mut v = json!({
        "type": name,
        "summary": info.summary,
        "methods": methods,
        "settings": info.settings.iter().map(|(n, c)| json!({"name": n, "choices": c})).collect::<Vec<_>>(),
    });
    if let Some(d) = &info.definition {
        v["definition_example"] = json!(d);
        v["note"] =
            json!("Defined by its 'equations' lines: the interface below is the example's.");
    }
    if let Some(editor) = &info.editor {
        v["editor"] = json!(editor);
    }
    if let Some(text) = &info.reference {
        v["reference"] = json!(text);
    }
    if name == simsandbox_eq::registry::EQUATIONS {
        v["functions"] = functions();
    }
    if !info.files.is_empty() {
        v["files"] = json!(info.files);
        v["note"] = json!(
            "Reads the files these settings name, from the model's folder: its outputs come from the file."
        );
    }
    if let Some(p) = plugin {
        v["plugin"] = json!(p.package);
        v["interface"] = p.spec.as_ref().map_or(Value::Null, interface);
        if p.program.is_some() {
            v["runs_a_program"] = json!(true);
        }
        if !p.notices.is_empty() {
            v["notices"] = json!(p.notices);
        }
        return v;
    }
    if let Ok(b) = r.example(name) {
        v["interface"] = block(b.as_ref());
        // The pictures it offers (ADR 0114), as its example offers them;
        // each block builds its own from its configuration.
        if let Some(p) = b.as_pictures() {
            v["pictures"] = json!(p
                .pictures()
                .iter()
                .map(|p| json!({"name": p.name, "description": p.description}))
                .collect::<Vec<_>>());
        }
    }
    v
}

/// The functions typed equations know, so that an agent has the list
/// without reading the reference: those of numbers with their number of
/// arguments, and those of arrays with how each is called, what it gives
/// and its unit.
fn functions() -> Value {
    json!({
        "of_numbers": simsandbox_expr::Func::ALL
            .iter()
            .map(|(name, f)| json!({"name": name, "arity": f.arity()}))
            .collect::<Vec<_>>(),
        "of_arrays": simsandbox_eq::symbolic::FUNCTIONS
            .iter()
            .map(|f| json!({
                "name": f.name,
                "signature": f.signature,
                "gives": f.gives,
                "unit": f.unit,
            }))
            .collect::<Vec<_>>(),
    })
}

fn slot_kind(k: SlotKind) -> &'static str {
    match k {
        SlotKind::Scalar => "scalar",
        SlotKind::Values => "scalar or line",
        SlotKind::Grid => "grid",
        SlotKind::Points => "points",
        SlotKind::Line => "line",
        SlotKind::Axis => "axis",
        SlotKind::Coordinate => "coordinate",
        SlotKind::Rows => "rows",
        SlotKind::Mesh => "mesh",
    }
}

/// One view type: its slots, style properties and presets.
pub fn view_type(t: &ViewType) -> Value {
    let mut v = json!({
        "type": t.name,
        "label": t.label,
        "description": t.description,
        "slots": t.slots.iter().map(|s| json!({
            "name": s.name,
            "kind": slot_kind(s.kind),
            "of": s.of,
            "many": s.many,
            "required": s.required,
            "unit": s.unit,
            "description": s.description,
        })).collect::<Vec<_>>(),
        "style": t.style.iter().map(|p| json!({
            "name": p.name,
            "default": p.default,
            "suggested": p.suggested,
            "unit": p.unit,
            "description": p.description,
        })).collect::<Vec<_>>(),
        "presets": t.presets.iter().map(|p| json!({"label": p.label, "description": p.description})).collect::<Vec<_>>(),
        "applies_to": t.applies_to,
    });
    // Beyond slots: a scene's frames, layers and primitives (ADR 0093).
    if let Some(describe) = t.settings {
        v["takes"] = describe();
    }
    v
}

/// The filter types (ADR 0030–0032).
pub fn filter_types() -> Value {
    json!([
        {
            "type": "expression",
            "description": "A signal computed from others: 'expr' uses recorded signals, other filters, parameters and t, with the operators and functions of typed equations.",
            "settings": {"expr": "the expression"},
        },
        {
            "type": "cut",
            "description": "Lines cut through a 2D grid (its one input): outputs name[k] and the coordinate name.x, name.y or name.fraction.",
            "settings": {
                "mode": "along_x (default) | along_y | free",
                "at": "along_x/along_y: the fixed values of the other coordinate, one per cut",
                "lines": "free: [[x0, y0], [x1, y1]] per cut",
                "whole": "true (default): sample the whole field; false: only 'range' (free: stop at the end points)",
                "range": "[from, to] when 'whole' is false",
                "interpolation": "bilinear (default) | nearest",
            },
        },
    ])
}

/// The units model files accept (ADR 0045, ADR 0047): every symbol with
/// its name, SI dimension, factor to SI and whether SI prefixes apply.
pub fn units() -> Value {
    use simsandbox_core::units::{prefixes, symbols, Unit};
    json!({
        "grammar": "Symbols (with an SI prefix where 'prefixes' is true), positive numbers and \
                    groups in parentheses, joined by '*', '·' or '/' and read left to right, each \
                    with an optional whole power '^n': 'N*s/m', 'kg/(m*s^2)', '(m/s)^2', \
                    '0.3048*m'. 'a/b*c' is refused as ambiguous. Temperatures with an offset (°C, \
                    °F) are not units: use K.",
        "symbols": symbols().map(|s| json!({
            "symbol": s.symbol,
            "name": s.name,
            "si": Unit::new(s.unit.dim.0, 1.0).to_string(),
            "factor": s.unit.scale,
            "prefixes": s.prefixed,
        })).collect::<Vec<_>>(),
        "prefixes": prefixes().iter().map(|(p, f)| json!({"prefix": p, "factor": f})).collect::<Vec<_>>(),
    })
}

/// Everything a model can be built from.
pub fn catalogue(r: &Registry, views: &ViewRegistry) -> Value {
    json!({
        // A type's reference is long: the catalogue says where it is.
        "block_types": r
            .type_names()
            .map(|n| {
                let mut v = block_type(r, n);
                if v.get("reference").is_some() {
                    v["reference"] = json!(format!("simsandbox describe {n} gives the whole reference"));
                }
                v
            })
            .collect::<Vec<_>>(),
        "view_types": views.types().iter().map(view_type).collect::<Vec<_>>(),
        "filter_types": filter_types(),
        "units": units(),
        "file_schema": "simsandbox schema prints the model file's JSON Schema",
        // What agents owe the people who read their models (ADR 0107).
        "for_agents": "Mark what you make or change with \"agent\": true (the model, blocks, wires; Python's agent_mode does it), describe it (a model's description; a block's notes: purpose, assumptions, reasons for the values you set; `# …` after each typed-equations line, `as ROLE` on parameters), then run `simsandbox check FILE --agent` until it is ok and read `simsandbox explain FILE` as a person will.",
    })
}

/// A model file rewritten in the current form (ADR 0044): the text, the
/// older forms it converted and what it dropped as unusable.
pub fn upgrade(text: &str, r: &Registry) -> Result<(String, Vec<String>, Vec<String>), String> {
    // A model that uses models loads as one (ADR 0090), and keeps the file
    // as written, converted (ADR 0110).
    let (loaded, reads) = reading::recording(|| {
        if simsandbox_file::compose::is_composition(text) {
            simsandbox_file::compose::load_merged(text, r, None)
        } else {
            simsandbox_file::load(text, r)
        }
    });
    let mut loaded = loaded.map_err(|e| {
        if reads.values().any(|p| *p == reading::Place::Refused) {
            format!("{e}. Upgrading cannot change what a model may read")
        } else {
            e.to_string()
        }
    })?;
    // Where files lie is not of the file's form (ADR 0092).
    for (path, _) in reads.iter().filter(|(_, p)| **p == reading::Place::Granted) {
        loaded.warnings.push(format!(
            "it reads {}, outside its project folder: upgrading leaves that as it is, \
             and the model still needs the folder allowed or a {} above both",
            reading::shown(path),
            reading::MARKER
        ));
    }
    Ok((loaded.file.to_json(), loaded.conversions, loaded.warnings))
}

/// [`check`], and with `agent` also what agents must write for the parts
/// they made (ADR 0107 point 3, [`crate::card::agent_problems`]) and what
/// those parts reach inside separate model files (ADR 0110 point 7): each
/// is an error at its path, and the model is then not `ok`.
pub fn check_with(text: &str, r: &Registry, agent: bool) -> Value {
    let mut report = check(text, r);
    if agent && report["ok"] == true {
        let written = simsandbox_file::ModelFile::from_json(text).map(|(f, _)| f);
        if let (Ok(s), Ok(written)) = (Session::load("check", text, r), written) {
            let missing = crate::card::agent_problems(&s, &written);
            let reaching = reaching_files(text, &mut report);
            report["agent"] = json!({"missing": missing.len(), "reaching": reaching.len()});
            let problems = [missing, reaching].concat();
            if !problems.is_empty() {
                report["ok"] = json!(false);
                report["errors"] = json!(problems);
            }
        }
    }
    report
}

/// What an agent's parts reach inside separate model files, as errors;
/// they are taken out of the report's warnings, which say the same.
fn reaching_files(text: &str, report: &mut Value) -> Vec<Value> {
    let Ok(root) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut errors = Vec::new();
    for r in simsandbox_file::encapsulate::into_files(&root) {
        if !r.agent {
            continue;
        }
        if let Some(warnings) = report["warnings"].as_array_mut() {
            let same = format!("{}: {}", r.path, r.message);
            warnings.retain(|w| w.as_str() != Some(&same));
        }
        errors.push(json!({"path": r.path, "message": r.message}));
    }
    errors
}

/// Check a model file: load it as the app does (building the model,
/// evaluating its sweep) and report every problem found. `ok` is false
/// when it cannot run. `reads` lists the files it and the models it uses
/// name, links followed, and whether each lies in the project folder, one
/// granted, or neither (ADR 0092). `unavailable`, if there is any, lists the
/// plugins whose programs cannot run on this machine, the blocks that need
/// them and what to do (ADR 0126): the model is sound, but running it fails.
pub fn check(text: &str, r: &Registry) -> Value {
    // To look at it: no program starts (ADR 0126 point 3).
    let ((mut report, mut reads), missing) = reading::computing(false, || {
        reading::noting_unavailable(|| reading::recording(|| check_loading(text, r)))
    });
    if !missing.is_empty() {
        report["unavailable"] = missing
            .iter()
            .map(|((package, why), needed)| {
                json!({"plugin": package, "blocks": needed.blocks, "message": why})
            })
            .collect();
    }
    if report["ok"] != true {
        // Loading stops at the first file refused; all of them are listed.
        reads.extend(files_read(text, r));
    }
    report["reads"] = reads
        .iter()
        .map(|(p, place)| json!({"path": reading::shown(p), "in": place.name()}))
        .collect();
    report
}

/// Every file the model `text` and the models it uses name, found by
/// reading the model files alone, and where each lies (ADR 0092).
pub fn files_read(text: &str, r: &Registry) -> reading::Reads {
    reading::recording(|| simsandbox_file::compose::name_files(text, r)).1
}

fn check_loading(text: &str, r: &Registry) -> Value {
    // What its plugins' blocks do that their manifests cannot show
    // (ADR 0123 points 3 and 5).
    let mut report = check_file(text, r);
    if report["ok"] == true {
        let wrong = crate::plugins::misbehaving(text, r);
        if !wrong.is_empty() {
            report["ok"] = json!(false);
            report["errors"] = json!(wrong);
        }
    }
    report
}

fn check_file(text: &str, r: &Registry) -> Value {
    if simsandbox_file::compose::is_composition(text) {
        return crate::compose::check(text, r);
    }
    match Session::load("check", text, r) {
        Err(e) => failed(text, r, e),
        Ok(s) => session_report(&s),
    }
}

/// What `check` reports of a model that does not load for the reason `e`:
/// every problem, at its path (ADR 0125 point 8).
pub(crate) fn failed(text: &str, r: &Registry, e: String) -> Value {
    let errors: Vec<Value> = match simsandbox_file::ModelFile::as_written(text) {
        Err(e) => vec![file_error(&e)],
        Ok(file) => crate::problems::of_failed(&file, r, None, e)
            .iter()
            .map(|p| match p.path.is_empty() {
                true => json!({"message": p.message}),
                false => json!({"path": p.path, "message": p.message}),
            })
            .collect(),
    };
    json!({"ok": false, "errors": errors, "warnings": []})
}

/// What `check` reports of a model that loads: its views and templates,
/// what each block shows and offers, its parameters, groups and code. A
/// model using models reports these too, beside its composition.
pub fn session_report(s: &Session) -> Value {
    let labels = s.labels();
    // Views that cannot be shown, as the app and `render` find
    // them: a scene's layers at their paths (ADR 0093).
    let mut warnings = s.warnings.clone();
    {
        let h = s.signals();
        let mut views = crate::views::Views::new(crate::examples::view_registry());
        views.of_model(&s.file);
        views.templates = s.templates();
        warnings.extend(views.open(&s.available(&h), &s.file.controls.views));
    }
    // Templates that do not read, used or not (ADR 0113), and the
    // pictures the blocks offer (ADR 0114).
    let (templates, problems) = templates(&s.file);
    warnings.extend(problems);
    let (pictures, problems) =
        templates_listed(&crate::session::block_pictures(s.sim_model(), &s.ids));
    warnings.extend(problems);
    json!({
        "ok": true,
        "errors": [],
        "warnings": warnings,
        "conversions": s.conversions,
        "labels": labels.as_ref().map(crate::labels::json),
        // What it offers to models that use it (ADR 0066 step 4b).
        "declared_outputs": s.file.outputs.iter().map(|o| json!({"name": o.name, "from": o.from})).collect::<Vec<_>>(),
        "fused_groups": s.groups.iter().map(|g| json!({"blocks": g.blocks, "method": g.method.to_string()})).collect::<Vec<_>>(),
        // What views and probes can take (ADR 0063); what the history
        // records follows the views.
        "recorded": {
            "signals": s.bindable_scalars(),
            "fields": recorded_fields(s),
        },
        "params": s.params().iter().map(|p| json!({
            "key": p.key,
            "value": p.value,
            "formula": p.formula,
            "unit": p.unit,
            "suggested": p.suggested,
            "initial_condition": p.initial_condition,
            "role": p.role.name(),
            "suggested_key": p.suggested_key,
            "input": p.input,
            "description": p.description,
            "driven_by": p.driven,
        })).collect::<Vec<_>>(),
        // Parameters driven by wires (ADR 0075).
        "driven": crate::session::drives(s.sim_model()).into_iter().map(|(to, from)| json!({"param": to, "from": from})).collect::<Vec<_>>(),
        "definitions": crate::compose::definitions(&s.file),
        // Its plugins and what each offers (ADR 0123).
        "plugins": crate::compose::plugins(&s.file),
        "blocks": s.flat.blocks.iter().map(|b| &b.name).collect::<Vec<_>>(),
        // The ports each block's node shows (ADR 0115 point 5).
        "shown": s.flat.blocks.iter().map(|b| (b.name.clone(), json!(s.shown_ports(&b.name)))).collect::<serde_json::Map<_, _>>(),
        // How each block made from equations runs (ADR 0084, 0089).
        "code": code(s.sim_model(), &s.ids, |n| n.to_string()),
        // Blocks for which another seed gives another run (ADR 0128).
        "draws": draws(s.sim_model(), &s.ids, |n| n.to_string()),
        "filters": s.filters().iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
        "views": s.file.controls.views.iter().map(|v| v.template.as_ref().map_or_else(|| v.type_name.clone(), |t| format!("template {t}"))).collect::<Vec<_>>(),
        // Views with an interface (ADR 0113): what each takes.
        "templates": templates,
        // What the blocks offer to draw, by `block/name` (ADR 0114).
        "pictures": pictures,
    })
}

/// A file's templates (ADR 0113), as `check` lists them: each one's view
/// type, inputs, parameters and offered frames; and the problems of those
/// that do not read.
pub fn templates(file: &simsandbox_file::ModelFile) -> (Value, Vec<String>) {
    templates_listed(&file.templates)
}

/// Templates by name, as `check` lists them, and the problems of those
/// that do not read.
pub fn templates_listed(
    templates: &std::collections::BTreeMap<String, Value>,
) -> (Value, Vec<String>) {
    let mut out = serde_json::Map::new();
    let mut problems = Vec::new();
    for (name, written) in templates {
        match simsandbox_file::templates::Template::read(name, written) {
            Ok(t) => {
                out.insert(
                    name.clone(),
                    json!({
                        "type": t.view.type_name,
                        "description": t.description,
                        "inputs": t.inputs.iter().map(|(n, i)| (n.clone(), json!({"unit": i.unit, "kind": i.kind, "description": i.description}))).collect::<serde_json::Map<_, _>>(),
                        "params": t.params.iter().map(|(n, p)| (n.clone(), json!({"value": p.value, "unit": p.unit, "description": p.description}))).collect::<serde_json::Map<_, _>>(),
                        "offers": t.offers,
                    }),
                );
            }
            Err(e) => problems.push(e),
        }
    }
    (Value::Object(out), problems)
}

/// How each block whose code SimSandbox makes from equations runs, by
/// name as `full` gives it: `interpreted`, `compiled`, `native`, or
/// `compiled` and why not native ([`simsandbox_core::block::GeneratedCode`]).
pub(crate) fn code(
    model: &simsandbox_core::graph::Model,
    ids: &std::collections::BTreeMap<String, simsandbox_core::graph::BlockId>,
    full: impl Fn(&str) -> String,
) -> serde_json::Map<String, Value> {
    ids.iter()
        .filter_map(|(name, &id)| {
            let code = model.block(id).ok()?.as_generated_code()?.code();
            Some((full(name), Value::String(code)))
        })
        .collect()
}

/// The blocks that draw random numbers, by name as `full` gives it: with
/// another seed their run is another (ADR 0128).
pub(crate) fn draws(
    model: &simsandbox_core::graph::Model,
    ids: &std::collections::BTreeMap<String, simsandbox_core::graph::BlockId>,
    full: impl Fn(&str) -> String,
) -> Vec<String> {
    ids.iter()
        .filter(|(_, &id)| model.block(id).is_ok_and(draws_random))
        .map(|(name, _)| full(name))
        .collect()
}

/// Whether a block draws random numbers.
pub(crate) fn draws_random(b: &dyn simsandbox_core::block::Block) -> bool {
    b.as_stepped().is_some_and(|s| s.draws())
}

/// The fields views and probes can take: grids, point sets and rows.
fn recorded_fields(s: &Session) -> Vec<String> {
    let b = s.bindable();
    [b[0], b[1], b[4]].concat()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::examples::{registry, view_registry, EXAMPLES};

    #[test]
    fn every_block_type_is_described_with_a_working_example() {
        let r = registry();
        for name in r.type_names() {
            let v = block_type(&r, name);
            assert_ne!(v["summary"], "(not described)", "{name}");
            // A type reading a file has its ports from the file.
            if v["files"].is_array() {
                continue;
            }
            assert!(v["interface"].is_object(), "{name}: no example");
            for m in v["methods"].as_array().unwrap() {
                // Every listed method builds (formulas need the example to
                // be continuous, so typed equations list theirs anyway).
                if name != simsandbox_eq::registry::EQUATIONS {
                    assert!(m["labels"]["speed"].is_string(), "{name}: {m}");
                }
            }
        }
        let grass = block_type(&r, "eq.grass");
        let ports = grass["interface"]["ports"].as_array().unwrap();
        assert!(ports
            .iter()
            .any(|p| p["name"] == "x" && p["coordinate_of"][0]["axis"] == 0));
        let typed = block_type(&r, "eq.equations");
        let e = typed["interface"]["ports"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "E")
            .cloned()
            .unwrap();
        assert!(e.get("depends_on").is_none());
        let sheep = block_type(&r, "agents.grazers");
        assert_eq!(sheep["settings"][0]["name"], "update");
        let all = catalogue(&r, &view_registry());
        assert!(all["view_types"].as_array().unwrap().len() >= 8);
    }

    #[test]
    fn typed_equations_list_every_function() {
        let r = registry();
        let typed = block_type(&r, simsandbox_eq::registry::EQUATIONS);
        let listed = |kind: &str| -> Vec<String> {
            typed["functions"][kind]
                .as_array()
                .unwrap()
                .iter()
                .map(|f| f["name"].as_str().unwrap().to_string())
                .collect()
        };
        let numbers = listed("of_numbers");
        for (name, _) in simsandbox_expr::Func::ALL {
            assert!(numbers.iter().any(|n| n == name), "{name}");
        }
        assert_eq!(numbers.len(), simsandbox_expr::Func::ALL.len());
        let arrays = listed("of_arrays");
        for name in simsandbox_expr::ARRAY_OPS {
            assert!(arrays.iter().any(|n| n == name), "{name}");
        }
        assert!(arrays.iter().any(|n| n == simsandbox_eq::symbolic::DD_AXIS));
        // And `dd<axis>`, and `normal` the draw beside a side's.
        assert_eq!(arrays.len(), simsandbox_expr::ARRAY_OPS.len() + 2);
        for f in typed["functions"]["of_arrays"].as_array().unwrap() {
            for key in ["signature", "gives", "unit"] {
                assert!(f[key].as_str().is_some_and(|s| !s.is_empty()), "{f}");
            }
        }
        assert_eq!(typed["functions"]["of_numbers"][0]["arity"], 1);
        // Only typed equations have a language of their own.
        assert!(block_type(&r, "eq.grass").get("functions").is_none());
    }

    #[test]
    fn checks_report_where_problems_are_and_what_a_model_records() {
        let r = registry();
        let ok = check(EXAMPLES[0].text, &r);
        assert_eq!(ok["ok"], true);
        assert_eq!(ok["recorded"]["signals"][0], "lorenz.xyz[0]");
        let rho = ok["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["key"] == "lorenz.rho")
            .unwrap();
        assert_eq!(rho["value"], 28.0);
        let bad = check(
            r#"{"format": 1, "blocks": [{"name": "a", "type": "eq.nothing", "method": {"name": "rk4"}}]}"#,
            &r,
        );
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["errors"][0]["path"], "blocks[0].type");
        let syntax = check("{\n  \"format\": 1,,\n}", &r);
        assert_eq!(syntax["errors"][0]["line"], 2);
        // How blocks made from equations run (ADR 0084, 0089): a large grid
        // compiled (native where a library was built before), a small one
        // interpreted, built-in blocks not listed.
        let text = |name: &str| {
            EXAMPLES
                .iter()
                .find(|e| e.name.starts_with(name))
                .unwrap()
                .text
        };
        let gs = check(text("Gray–Scott"), &r);
        let code = gs["code"]["gs"].as_str().unwrap();
        assert!(code == "compiled" || code == "native", "{code}");
        let rod = check(text("Typed heat equation"), &r);
        assert_eq!(rod["code"]["rod"], "interpreted");
        assert_eq!(ok["code"], json!({}), "Lorenz is built in");
        // What draws random numbers, here and on the card.
        assert_eq!(ok["draws"], json!([]));
        let grazing = check(text("Sheep grazing"), &r);
        assert_eq!(grazing["draws"], json!(["sheep"]));
        let walk = r#"{"format": 1, "blocks": [
            {"name": "calm", "type": "eq.equations", "equations": ["x[n+1] = x + dt"]},
            {"name": "walk", "type": "eq.equations", "equations": ["x[n+1] = x + normal()"]}]}"#;
        let checked = check(walk, &r);
        assert_eq!(checked["draws"], json!(["walk"]), "{checked}");
        let s = crate::session::Session::load("walk", walk, &r).unwrap();
        let card = crate::card::card(&s, &|_| None);
        let says = "Draws random numbers: another seed gives another run.";
        assert_eq!(crate::card::markdown(&card).matches(says).count(), 1);
    }

    #[test]
    fn units_are_listed_with_their_factors() {
        let u = units();
        let symbols = u["symbols"].as_array().unwrap();
        let ft = symbols.iter().find(|s| s["symbol"] == "ft").unwrap();
        assert_eq!(
            (ft["si"].as_str(), ft["factor"].as_f64()),
            (Some("m"), Some(0.3048))
        );
        let n = symbols.iter().find(|s| s["symbol"] == "N").unwrap();
        assert_eq!(n["prefixes"], true);
        assert!(u["prefixes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["prefix"] == "k"));
    }
}

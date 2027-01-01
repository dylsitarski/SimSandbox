//! Loading, saving and validating model files.

use simsandbox_core::graph::BlockId;
use simsandbox_core::graph::Model;
use simsandbox_core::registry::Registry;
use simsandbox_core::sim::Simulator;
use simsandbox_eq::integrators::GroupIntegrator;
use simsandbox_eq::systems::{CoupledOscillator, Lorenz};
use simsandbox_eq::{Integrator, OdeBlock};
use simsandbox_file::{load, Binding, FileError, FusedGroup, ModelFile, SCHEMA};

const LORENZ: &str = include_str!("../../../examples/lorenz.ssbx.json");
const OSCILLATORS: &str = include_str!("../../../examples/coupled-oscillators.ssbx.json");
const PREDATOR_PREY: &str = include_str!("../../../examples/predator-prey.ssbx.json");
const LOGISTIC: &str = include_str!("../../../examples/logistic-map.ssbx.json");
const RESONANCE: &str = include_str!("../../../examples/resonance.ssbx.json");
const HEAT_ROD: &str = include_str!("../../../examples/heat-rod.ssbx.json");
const HEAT_ROD_TYPED: &str = include_str!("../../../examples/heat-rod-typed.ssbx.json");
const PENDULUM_DRAG: &str = include_str!("../../../examples/pendulum-drag.ssbx.json");
const CRUISE_STEER: &str = include_str!("../../../examples/cruise-steer.ssbx.json");
const GRAY_SCOTT: &str = include_str!("../../../examples/gray-scott.ssbx.json");
const ORBITS: &str = include_str!("../../../examples/orbits.ssbx.json");
const PENDULUM: &str = include_str!("../../../examples/pendulum.ssbx.json");
const RESONANCE_MAP: &str = include_str!("../../../examples/resonance-map.ssbx.json");
const RESONANCE_SAMPLES: &str = include_str!("../../../examples/resonance-samples.ssbx.json");
const GRAZING: &str = include_str!("../../../examples/grazing.ssbx.json");
const CRUISE: &str = include_str!("../../../examples/cruise-control.ssbx.json");
const PLATOON: &str = include_str!("../../../examples/platoon.ssbx.json");
const UNITS: &str = include_str!("../../../examples/units.ssbx.json");

fn registry() -> Registry {
    let mut r = Registry::new();
    simsandbox_eq::register(&mut r).unwrap();
    simsandbox_agents::register(&mut r).unwrap();
    r
}

fn invalid_path(text: &str) -> String {
    match load(text, &registry()) {
        Err(FileError::Invalid { path, .. }) => path,
        Err(e) => panic!("expected an Invalid error, got {e}"),
        Ok(_) => panic!("expected an error"),
    }
}

// The resonance examples hold study blocks, which the session crate
// registers; it loads every example (`every_example_is_current_and_runs`).
#[test]
fn examples_load_without_warnings() {
    for text in [
        LORENZ,
        OSCILLATORS,
        PREDATOR_PREY,
        LOGISTIC,
        HEAT_ROD,
        ORBITS,
        PENDULUM,
        GRAZING,
        CRUISE,
        PLATOON,
        UNITS,
    ] {
        // A model that uses models (ADR 0068) loads as the app loads it.
        let loaded = if simsandbox_file::compose::is_composition(text) {
            simsandbox_file::compose::load_merged(text, &registry(), None).unwrap()
        } else {
            load(text, &registry()).unwrap()
        };
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        Simulator::new(loaded.model, 0.0).unwrap();
    }
}

#[test]
fn examples_are_written_exactly_as_saved() {
    for text in [
        LORENZ,
        OSCILLATORS,
        PREDATOR_PREY,
        LOGISTIC,
        RESONANCE,
        HEAT_ROD,
        ORBITS,
        PENDULUM,
        RESONANCE_MAP,
        RESONANCE_SAMPLES,
        GRAZING,
        CRUISE,
        UNITS,
        HEAT_ROD_TYPED,
        PENDULUM_DRAG,
        CRUISE_STEER,
        GRAY_SCOTT,
    ] {
        let (file, _) = ModelFile::from_json(text).unwrap();
        assert_eq!(file.to_json(), text);
    }
}

#[test]
fn lorenz_from_file_matches_lorenz_from_code() {
    let loaded = load(LORENZ, &registry()).unwrap();
    let id = loaded.ids["lorenz"];
    let mut from_file = Simulator::new(loaded.model, 0.0).unwrap();

    let mut model = Model::new();
    let code_id = model.add(Box::new(OdeBlock::new(
        Lorenz::new("lorenz"),
        Integrator::Rk4 { substeps: 1 },
    )));
    let mut from_code = Simulator::new(model, 0.0).unwrap();

    for _ in 0..1000 {
        from_file.step(0.01).unwrap();
        from_code.step(0.01).unwrap();
    }
    assert_eq!(from_file.state(id), from_code.state(code_id));
}

/// The oscillator pair built in code, fused by the master or not.
fn oscillators_from_code(fused: bool) -> (Simulator, BlockId) {
    let rk4 = Integrator::Rk4 { substeps: 4 };
    let mut model = Model::new();
    let a = model.add(Box::new(OdeBlock::new(
        CoupledOscillator::new("a", 1.0),
        rk4,
    )));
    let b = model.add(Box::new(OdeBlock::new(
        CoupledOscillator::new("b", 0.0),
        rk4,
    )));
    model.connect((a, "x"), (b, "neighbor_x")).unwrap();
    model.connect((b, "x"), (a, "neighbor_x")).unwrap();
    if fused {
        model
            .fuse(&[a, b], Box::new(GroupIntegrator::new(rk4)))
            .unwrap();
    }
    (Simulator::new(model, 0.0).unwrap(), a)
}

fn run_both(text: &str, fused: bool) -> (Option<Vec<f64>>, Option<Vec<f64>>) {
    let loaded = load(text, &registry()).unwrap();
    let a = loaded.ids["a"];
    let mut from_file = Simulator::new(loaded.model, 0.0).unwrap();
    let (mut from_code, ca) = oscillators_from_code(fused);
    for _ in 0..1000 {
        from_file.step(0.01).unwrap();
        from_code.step(0.01).unwrap();
    }
    (
        from_file.output(a, "x").map(<[f64]>::to_vec),
        from_code.output(ca, "x").map(<[f64]>::to_vec),
    )
}

#[test]
fn connected_equation_blocks_with_one_method_are_fused_automatically() {
    let loaded = load(OSCILLATORS, &registry()).unwrap();
    assert_eq!(
        loaded.groups,
        [FusedGroup {
            blocks: vec!["a".into(), "b".into()],
            method: "RK4 (4 substeps)".into(),
            explicit: false,
        }]
    );
    let (file, code) = run_both(OSCILLATORS, true);
    assert_eq!(file, code);
}

#[test]
fn fusion_off_co_simulates_and_explicit_groups_choose_the_method() {
    let off = OSCILLATORS.replacen(
        "\"connections\"",
        "\"fusion\": \"off\",\n  \"connections\"",
        1,
    );
    assert!(load(&off, &registry()).unwrap().groups.is_empty());
    let (file, code) = run_both(&off, false);
    assert_eq!(file, code);

    // An explicit group overrides the blocks' own methods.
    let grouped = off.replacen(
        "\"connections\"",
        "\"groups\": [{\"blocks\": [\"b\", \"a\"], \"method\": {\"name\": \"dopri5\"}}],\n  \"connections\"",
        1,
    );
    let loaded = load(&grouped, &registry()).unwrap();
    assert_eq!(loaded.groups.len(), 1);
    assert!(loaded.groups[0].explicit);
    assert!(
        loaded.groups[0].method.starts_with("Dormand"),
        "{}",
        loaded.groups[0].method
    );
    // Saving keeps both settings.
    let saved = loaded.file.to_json();
    assert!(saved.contains("\"fusion\": \"off\""), "{saved}");
    assert!(saved.contains("\"groups\""), "{saved}");
}

#[test]
fn blocks_with_different_methods_stay_separate() {
    let mixed = OSCILLATORS.replacen("\"substeps\": 4.0", "\"substeps\": 2.0", 1);
    assert!(load(&mixed, &registry()).unwrap().groups.is_empty());
}

#[test]
fn bad_groups_are_load_errors() {
    let with = |groups: &str| {
        OSCILLATORS.replacen(
            "\"connections\"",
            &format!("\"groups\": {groups},\n  \"connections\""),
            1,
        )
    };
    assert_eq!(
        invalid_path(&with(
            r#"[{"blocks": ["a", "z"], "method": {"name": "rk4"}}]"#
        )),
        "groups[0].blocks[1]"
    );
    assert_eq!(
        invalid_path(&with(
            r#"[{"blocks": ["a"], "method": {"name": "rk4"}}, {"blocks": ["a"], "method": {"name": "rk4"}}]"#
        )),
        "groups[1].blocks[0]"
    );
    assert_eq!(
        invalid_path(&with(r#"[{"blocks": ["a"], "method": {"name": "rk5"}}]"#)),
        "groups[0].method"
    );
    assert_eq!(
        invalid_path(&with(r#"[{"blocks": [], "method": {"name": "rk4"}}]"#)),
        "groups[0].blocks"
    );
}

#[test]
fn captured_params_survive_a_save_and_load() {
    let mut loaded = load(LORENZ, &registry()).unwrap();
    let id = loaded.ids["lorenz"];
    loaded.model.set_param(id, "rho", 150.0).unwrap();
    loaded
        .file
        .capture_params(&loaded.model, &loaded.ids)
        .unwrap();
    let again = load(&loaded.file.to_json(), &registry()).unwrap();
    assert_eq!(
        again.model.param(again.ids["lorenz"], "rho").unwrap(),
        150.0
    );
    assert_eq!(again.file.controls, loaded.file.controls);
}

#[test]
fn omitted_params_take_defaults() {
    let text = r#"{"format": 1, "blocks": [{"name": "l", "type": "eq.lorenz", "method": {"name": "euler"}}]}"#;
    let loaded = load(text, &registry()).unwrap();
    assert_eq!(loaded.model.param(loaded.ids["l"], "rho").unwrap(), 28.0);
}

#[test]
fn syntax_errors_carry_line_and_column() {
    let text = "{\n  \"format\": 1,\n  \"blocks\": [\n    {\"name\": \"l\",}\n  ]\n}";
    match load(text, &registry()) {
        Err(FileError::Syntax { line, .. }) => assert_eq!(line, 4),
        other => panic!("unexpected {:?}", other.err()),
    }
    // Unknown fields are structural errors too, so typos are caught.
    let typo = r#"{"format": 1, "blocks": [], "conections": []}"#;
    assert!(matches!(
        load(typo, &registry()),
        Err(FileError::Syntax { .. })
    ));
}

#[test]
fn unsupported_format_is_rejected() {
    assert!(matches!(
        load(r#"{"format": 2, "blocks": []}"#, &registry()),
        Err(FileError::UnsupportedFormat(2))
    ));
}

#[test]
fn meaning_errors_name_the_offending_path() {
    let block = |extra: &str| {
        format!(
            r#"{{"format": 1, "blocks": [{{"name": "l", "type": "eq.lorenz", "method": {{"name": "rk4"}}{extra}}}]}}"#
        )
    };
    assert_eq!(
        invalid_path(&block(r#", "params": {"rhoo": 1.0}"#)),
        "blocks[0].params.rhoo"
    );
    assert_eq!(
        invalid_path(&block("").replace("eq.lorenz", "eq.lorentz")),
        "blocks[0].type"
    );
    assert_eq!(
        invalid_path(&block("").replace(r#""rk4""#, r#""rk5""#)),
        "blocks[0].method"
    );
    assert_eq!(
        invalid_path(&block("").replace(r#""l""#, r#""l.x""#)),
        "blocks[0].name"
    );

    let two = |conn: &str| {
        format!(
            r#"{{"format": 1, "blocks": [
              {{"name": "a", "type": "eq.coupled_oscillator", "method": {{"name": "rk4"}}}},
              {{"name": "a2", "type": "eq.coupled_oscillator", "method": {{"name": "rk4"}}}}
            ], "connections": [{conn}]}}"#
        )
    };
    assert_eq!(
        invalid_path(&two(r#"{"from": "a.x", "to": "nope.neighbor_x"}"#)),
        "connections[0].to"
    );
    // v [m/s] into neighbor_x [m]: unit mismatch.
    assert_eq!(
        invalid_path(&two(r#"{"from": "a.v", "to": "a2.neighbor_x"}"#)),
        "connections[0]"
    );
    assert_eq!(
        invalid_path(&two(r#"{"from": "a.x", "to": "a2.neighbor_x"}"#).replace("\"a2\"", "\"a\"")),
        "blocks[1].name"
    );
}

#[test]
fn bad_controls_are_dropped_with_warnings() {
    let malformed = LORENZ.replace(r#""speed": 1.0"#, r#""speed": "fast""#);
    let loaded = load(&malformed, &registry()).unwrap();
    assert_eq!(loaded.warnings.len(), 1, "{:?}", loaded.warnings);
    assert!(loaded.file.controls.is_empty());

    let dangling = LORENZ
        .replace("lorenz.sigma", "lorenz.sigmaa")
        .replace(r#""speed": 1.0"#, r#""speed": -1.0"#)
        .replace("0.0,\n          30.0", "30.0,\n          0.0");
    let loaded = load(&dangling, &registry()).unwrap();
    assert_eq!(loaded.warnings.len(), 3, "{:?}", loaded.warnings);
    let c = &loaded.file.controls;
    assert_eq!(c.params.len(), 1);
    assert!(c.params["lorenz.rho"].slider);
    assert_eq!(c.params["lorenz.rho"].range, None);
    assert_eq!(c.speed, None);
}

#[test]
fn bad_probes_are_dropped_with_warnings() {
    let with = |probes: &str| {
        let mut v: serde_json::Value = serde_json::from_str(LORENZ).unwrap();
        v["controls"]["probes"] = serde_json::from_str(probes).unwrap();
        v.to_string()
    };
    let text = with(
        r#"[{"name": "ok", "record": ["lorenz.x"], "every": {"seconds": 0.5}, "to": "ok.csv"},
            {"name": "ok", "record": ["lorenz.x"]},
            {"name": "two", "record": ["lorenz.x"], "every": {"steps": 2, "seconds": 1}},
            {"name": "deep", "record": ["lorenz.x"], "to": "../x.csv"},
            {"name": "keep", "record": ["lorenz.x"], "keep": {"last": 0}}]"#,
    );
    let (file, warnings) = ModelFile::from_json(&text).unwrap();
    let names: Vec<&str> = file
        .controls
        .probes
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["ok"]);
    assert_eq!(warnings.len(), 4, "{warnings:?}");
    assert!(warnings[0].starts_with("controls.probes[1]") && warnings[0].contains("twice"));
    // Saved as read, defaults left out.
    let again = ModelFile::from_json(&file.to_json()).unwrap().0;
    assert_eq!(again.controls.probes, file.controls.probes);
}

#[test]
fn a_view_showing_a_probe_reads_its_signals_from_it() {
    // As written on 2026-10-29 (ADR 0062), converted on reading (ADR 0063).
    let mut v: serde_json::Value = serde_json::from_str(LORENZ).unwrap();
    v["controls"]["views"][0]["probe"] = "p".into();
    let loaded = load(&v.to_string(), &registry()).unwrap();
    let view = &loaded.file.controls.views[0];
    let signals: Vec<String> = view.bind.values().flat_map(Binding::signals).collect();
    assert!(
        signals
            .iter()
            .all(|s| s == "t" || s.starts_with("probe:p/")),
        "{signals:?}"
    );
    assert!(loaded
        .conversions
        .iter()
        .any(|c| c.contains("controls.views[0]")));
    assert!(!loaded.file.to_json().contains("\"probe\":"));
}

#[test]
fn filter_outputs_are_bound_by_name_wherever_they_run() {
    // `probe:NAME/output` for a filter on a probe, as written 2026-10-29.
    let mut v: serde_json::Value = serde_json::from_str(LORENZ).unwrap();
    v["controls"]["filters"] = serde_json::json!([
        {"name": "sq", "type": "expression", "expr": "lorenz.xyz[0]^2", "probe": "p"}
    ]);
    v["controls"]["views"][0]["bind"]["y"] =
        serde_json::json!(["probe:p/sq", "probe:p/lorenz.xyz[1]"]);
    let loaded = load(&v.to_string(), &registry()).unwrap();
    let y = loaded.file.controls.views[0].bind["y"].signals();
    assert_eq!(y, ["sq", "probe:p/lorenz.xyz[1]"]);
    assert!(loaded
        .conversions
        .iter()
        .any(|c| c.contains("bound by name")));
}

#[test]
fn controls_with_only_newer_sections_are_written() {
    // A recorder, a probe, open nodes or a layout alone are not "empty".
    for controls in [
        serde_json::json!({"recorder": {}}),
        serde_json::json!({"probes": [{"name": "p", "record": []}]}),
        serde_json::json!({"open": ["lorenz"]}),
    ] {
        let mut v: serde_json::Value = serde_json::from_str(LORENZ).unwrap();
        v["controls"] = controls.clone();
        let (f, _) = ModelFile::from_json(&v.to_string()).unwrap();
        let again: serde_json::Value = serde_json::from_str(&f.to_json()).unwrap();
        assert_eq!(again["controls"], controls);
    }
}

#[test]
fn sliders_written_before_pins_pin_and_open_nodes_are_kept() {
    // LORENZ gives lorenz.rho a slider and no pin.
    let (mut file, _) = ModelFile::from_json(LORENZ).unwrap();
    let rho = file.controls.params["lorenz.rho"].clone();
    assert!(rho.slider && rho.pin);
    // The slider can now go without unpinning.
    let c = file.controls.params.get_mut("lorenz.rho").unwrap();
    c.slider = false;
    file.controls.open = vec!["lorenz".into()];
    let (again, _) = ModelFile::from_json(&file.to_json()).unwrap();
    let rho = &again.controls.params["lorenz.rho"];
    assert!(!rho.slider && rho.pinned());
    assert_eq!(again.controls.open, ["lorenz"]);
}

#[test]
fn schema_is_valid_json_and_lists_the_file_fields() {
    let schema: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
    let mut props: Vec<_> = schema["properties"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    props.sort();
    assert_eq!(
        props,
        [
            "agent",
            "blocks",
            "connections",
            "controls",
            "description",
            "format",
            "fusion",
            "groups",
            "inputs",
            "models",
            "notes",
            "outputs",
            "params",
            "plugins",
            "run",
            "templates"
        ]
    );
    assert_eq!(schema["properties"]["format"]["const"], 1);
}

/// The keys of `value` the schema does not allow, by path: objects with
/// `additionalProperties: false` are checked key by key, through `$ref`,
/// `items` and the branches of `oneOf` and `anyOf` (a value fits if it
/// fits one branch). Types and ranges are not checked here: the reader
/// does that. This is what catches a field added to the file's structs
/// and not to the hand-written schema.
fn not_in_schema(
    root: &serde_json::Value,
    schema: &serde_json::Value,
    value: &serde_json::Value,
    path: &str,
    out: &mut Vec<String>,
) {
    use serde_json::Value;
    if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
        let target = r
            .strip_prefix('#')
            .and_then(|p| root.pointer(p))
            .unwrap_or_else(|| panic!("{path}: $ref {r} leads nowhere"));
        return not_in_schema(root, target, value, path, out);
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(branches) = schema.get(key).and_then(Value::as_array) {
            let tried: Vec<Vec<String>> = branches
                .iter()
                .map(|b| {
                    let mut o = Vec::new();
                    not_in_schema(root, b, value, path, &mut o);
                    o
                })
                .collect();
            if !tried.iter().any(Vec::is_empty) {
                out.extend(tried.into_iter().min_by_key(Vec::len).unwrap_or_default());
            }
        }
    }
    match value {
        Value::Object(map) => {
            let props = schema.get("properties").and_then(Value::as_object);
            let extra = schema.get("additionalProperties");
            for (k, v) in map {
                let here = format!("{path}.{k}");
                match (props.and_then(|p| p.get(k)), extra) {
                    (Some(s), _) => not_in_schema(root, s, v, &here, out),
                    (None, Some(Value::Bool(false))) => out.push(here),
                    (None, Some(s @ Value::Object(_))) => not_in_schema(root, s, v, &here, out),
                    _ => {}
                }
            }
        }
        Value::Array(items) => {
            if let Some(s) = schema.get("items") {
                for (i, v) in items.iter().enumerate() {
                    not_in_schema(root, s, v, &format!("{path}[{i}]"), out);
                }
            }
        }
        _ => {}
    }
}

/// The schema is written by hand beside the structs the reader fills, so
/// it can fall behind them: every key a current file holds must be in it.
/// Checked over every example, every older fixture in its current form,
/// and a file holding the fields no example uses.
#[test]
fn schema_allows_every_key_the_reader_writes() {
    let schema: serde_json::Value = serde_json::from_str(SCHEMA).unwrap();
    let check = |name: &str, text: &str| {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        let mut out = Vec::new();
        not_in_schema(&schema, &schema, &value, "", &mut out);
        assert!(out.is_empty(), "{name}: not in model.schema.json: {out:?}");
    };
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut folders = vec![root.join("../../examples"), root.join("tests/old")];
    let mut files = 0;
    while let Some(dir) = folders.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                folders.push(path);
            } else if name.ends_with(".ssbx.json") || name.ends_with(".current.json") {
                check(&name, &std::fs::read_to_string(&path).unwrap());
                files += 1;
            }
        }
    }
    assert!(files >= 20, "only {files} files found");
    // Fields no example uses, written back by the reader itself.
    let text = r#"{"format": 1,
        "models": {"m": {"blocks": [
            {"name": "u", "type": "input.value"},
            {"name": "e", "type": "eq.equations", "equations": ["input u", "dx/dt = u - x"]}],
            "connections": [{"from": "u.y", "to": "e.u"}]}},
        "blocks": [
            {"name": "on", "type": "input.value"},
            {"name": "again", "type": "input.value"},
            {"name": "a", "model": "m", "clock": {"dt": 0.1}, "activate": "while", "restart": true}],
        "connections": [{"from": "on.y", "to": "a.activate"}, {"from": "again.y", "to": "a.restart"}],
        "controls": {"open": ["on"], "expand": ["a"]}}"#;
    let (file, _) = ModelFile::from_json(text).unwrap();
    let written = file.to_json();
    for key in ["activate", "restart", "open", "expand"] {
        assert!(written.contains(&format!("\"{key}\"")), "{key} not written");
    }
    check("fields no example uses", &written);
    // And the check itself sees a key the schema lacks.
    let value = serde_json::json!({"format": 1, "blocks": [{"name": "x", "type": "t", "nope": 1}]});
    let mut out = Vec::new();
    not_in_schema(&schema, &schema, &value, "", &mut out);
    assert_eq!(out, [".blocks[0].nope"]);
}

#[test]
fn run_settings_default_validate_and_round_trip() {
    let bare = r#"{"format": 1, "blocks": [{"name": "l", "type": "eq.lorenz", "method": {"name": "rk4"}}]}"#;
    let (file, _) = ModelFile::from_json(bare).unwrap();
    assert_eq!(file.run.dt, simsandbox_file::DEFAULT_DT);
    assert_eq!(file.run.t_end, None);
    // The default step is written only when it was (ADR 0068).
    assert!(!file.to_json().contains("\"run\""));
    let (written, _) =
        ModelFile::from_json(&bare.replace(r#""blocks""#, r#""run": {"dt": 0.01}, "blocks""#))
            .unwrap();
    assert!(written.to_json().contains("\"dt\": 0.01"));
    assert!(written.run.dt_written && !file.run.dt_written);

    let with = bare.replace(
        r#""blocks""#,
        r#""run": {"dt": 0.005, "t_end": 12.5}, "blocks""#,
    );
    let (file, _) = ModelFile::from_json(&with).unwrap();
    assert_eq!((file.run.dt, file.run.t_end), (0.005, Some(12.5)));
    let (again, _) = ModelFile::from_json(&file.to_json()).unwrap();
    assert_eq!(again.run, file.run);

    // The seed (ADR 0034): 1 unless given, and given to the model.
    assert_eq!(load(bare, &registry()).unwrap().model.seed(), 1);
    let seeded = bare.replace(r#""blocks""#, r#""run": {"seed": 42}, "blocks""#);
    let loaded = load(&seeded, &registry()).unwrap();
    assert_eq!(loaded.model.seed(), 42);
    assert!(loaded.file.to_json().contains("\"seed\": 42"));
    // Not a whole number from 0 up: reported where it is written.
    assert!(matches!(
        load(
            &bare.replace(r#""blocks""#, r#""run": {"seed": -1}, "blocks""#),
            &registry()
        ),
        Err(FileError::Syntax { .. })
    ));

    for (bad, path) in [
        (r#""run": {"dt": 0}, "blocks""#, "run.dt"),
        (r#""run": {"dt": -0.1}, "blocks""#, "run.dt"),
        (r#""run": {"t_end": 0}, "blocks""#, "run.t_end"),
    ] {
        assert_eq!(invalid_path(&bare.replace(r#""blocks""#, bad)), path);
    }
    // Unknown run fields are errors: run settings change results.
    assert!(matches!(
        load(
            &bare.replace(r#""blocks""#, r#""run": {"step": 0.1}, "blocks""#),
            &registry()
        ),
        Err(FileError::Syntax { .. })
    ));
}

#[test]
fn views_are_validated_leniently() {
    let loaded = load(LORENZ, &registry()).unwrap();
    let v = &loaded.file.controls.views[0];
    assert_eq!(v.type_name, "plot.3d");
    assert_eq!(v.bind["colour"], Binding::One("t".into()));

    let views_before = loaded.file.controls.views.len();
    // (replacement, views dropped): both Lorenz views use xyz[2]; only the
    // 3D view has a colour slot.
    for (from, to, dropped) in [
        (r#""lorenz.xyz[2]""#, r#""lorenz.xyz[3]""#, 2),
        (r#""lorenz.xyz[2]""#, r#""lorenz.xyz""#, 2),
        (r#""colour": "t""#, r#""colour": "time""#, 1),
    ] {
        let loaded = load(&LORENZ.replace(from, to), &registry()).unwrap();
        assert_eq!(
            loaded.warnings.len(),
            dropped,
            "{to}: {:?}",
            loaded.warnings
        );
        assert_eq!(loaded.file.controls.views.len(), views_before - dropped);
        // The rest of controls survives a bad view.
        assert!(loaded.file.controls.params["lorenz.rho"].slider);
    }

    let bad_camera = LORENZ.replace(r#""zoom": 1.0"#, r#""zoom": 0.0"#);
    let loaded = load(&bad_camera, &registry()).unwrap();
    assert_eq!(loaded.warnings.len(), 1);
    assert!(loaded.file.controls.views[0].camera.is_none());

    // Slots that take several signals use a list; scalar outputs have no index.
    let osc = OSCILLATORS.replace(
        r#""type": "plot.xy",
        "bind": {
          "x": "t","#,
        r#""type": "plot.xy", "style": {"w": 2.0},
        "bind": {
          "x": "t","#,
    );
    let loaded = load(&osc, &registry()).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let v = &loaded.file.controls.views[0];
    assert_eq!(v.bind["y"].signals(), ["a.x", "b.x"]);
    assert_eq!(v.style["w"], 2.0);
}

/// A scene's layers do not fit slots (ADR 0093): they are kept as the
/// view's settings, written back as given, and checked by the view type.
#[test]
fn a_scene_keeps_its_frames_and_layers() {
    let scene = r#"{"type": "plot.scene", "unit": "m", "extent": {"x": [-2.0, 2.0], "y": [-2.0, 1.0]},
        "frames": {"pivot": {"angle": -1.5707963267948966}, "rod": {"in": "pivot", "angle": "bob.angle"}},
        "layers": [
          {"draw": "segments", "in": "rod", "bind": {"x1": 0.0, "y1": 0.0, "x2": 1.0, "y2": 0.0, "colour": "grey"}},
          {"draw": "discs", "in": "rod", "bind": {"x": 1.0, "y": 0.0, "radius": 0.1}, "grab": "hand"}],
        "view_from": "rod"}"#;
    let text = PENDULUM.replacen(r#""views": ["#, &format!(r#""views": [{scene},"#), 1);
    let loaded = load(&text, &registry()).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let v = &loaded.file.controls.views[0];
    assert_eq!(v.type_name, "plot.scene");
    assert!(v.bind.is_empty());
    let keys: Vec<String> = v.scene.to_map().into_keys().collect();
    assert_eq!(keys, ["extent", "frames", "layers", "unit", "view_from"]);
    assert_eq!(v.scene.layers[1].grab.as_deref(), Some("hand"));
    assert_eq!(v.scene.frames["rod"].parent.as_deref(), Some("pivot"));
    // Written back as read, in the order the ADR gives.
    let (again, _) = ModelFile::from_json(&loaded.file.to_json()).unwrap();
    assert_eq!(again.controls.views[0], *v);
    let written: serde_json::Value = serde_json::from_str(&loaded.file.to_json()).unwrap();
    let wanted: serde_json::Value = serde_json::from_str(scene).unwrap();
    assert_eq!(written["controls"]["views"][0], wanted);
    let text = loaded.file.to_json();
    let order = [
        "\"unit\"",
        "\"extent\"",
        "\"frames\"",
        "\"layers\"",
        "\"view_from\"",
    ];
    let at: Vec<usize> = order.iter().map(|k| text.find(k).unwrap()).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{text}");
    assert!(text.find("\"draw\"").unwrap() < text.find("\"x1\"").unwrap());
    // What a layer does not take is kept, for the view type to report at
    // its path (the rest of controls stays).
    let bad = text.replace(r#""draw": "discs""#, r#""draw": "discs", "fill": true"#);
    let (file, warnings) = ModelFile::from_json(&bad).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(file.controls.views[0].scene.layers[1].other["fill"], true);
    assert!(file.controls.params["bob.L"].slider);
}

#[test]
fn the_single_view_of_adr_0014_is_converted() {
    let with_view = |view: &str| {
        format!(
            r#"{{"format": 1, "blocks": [
              {{"name": "a", "type": "eq.coupled_oscillator", "method": {{"name": "rk4"}}}},
              {{"name": "b", "type": "eq.coupled_oscillator", "method": {{"name": "rk4"}}}}
            ], "connections": [
              {{"from": "a.x", "to": "b.neighbor_x"}}, {{"from": "b.x", "to": "a.neighbor_x"}}
            ], "controls": {{"view": {view}}}}}"#
        )
    };
    let loaded = load(
        &with_view(r#"{"kind": "phase", "axes": ["a.x", "b.x"]}"#),
        &registry(),
    )
    .unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let c = &loaded.file.controls;
    assert!(c.view.is_none());
    assert_eq!(c.views.len(), 1);
    assert_eq!(c.views[0].type_name, "plot.xy");
    assert_eq!(c.views[0].bind["x"], Binding::One("a.x".into()));
    assert_eq!(c.views[0].bind["colour"], Binding::One("t".into()));
    // Saving writes the new form only.
    let saved = loaded.file.to_json();
    assert!(saved.contains("\"views\"") && !saved.contains("\"view\""));

    let bad = load(&with_view(r#"{"kind": "4d", "axes": []}"#), &registry()).unwrap();
    assert_eq!(bad.warnings.len(), 1);
    assert!(bad.file.controls.views.is_empty());

    // When a file has both, `views` wins.
    let both = OSCILLATORS.replace(
        r#""speed": 1.0,"#,
        r#""speed": 1.0, "view": {"kind": "time", "axes": []},"#,
    );
    let loaded = load(&both, &registry()).unwrap();
    assert_eq!(loaded.file.controls.views.len(), 3);
}

#[test]
fn typed_equations_load_and_report_mistakes_at_their_line() {
    let loaded = load(PREDATOR_PREY, &registry()).unwrap();
    let id = loaded.ids["ecosystem"];
    assert_eq!(loaded.model.param(id, "alpha").unwrap(), 1.1);
    let spec = loaded.model.block(id).unwrap().spec();
    let outs: Vec<_> = spec.outputs().map(|p| p.name.as_str()).collect();
    assert_eq!(outs, ["prey", "predators", "total"]);

    let broken = PREDATOR_PREY.replace("alpha*prey - beta", "alpha*prey -- beta *");
    match load(&broken, &registry()) {
        Err(FileError::Invalid { path, message }) => {
            assert_eq!(path, "blocks[0].equations");
            // After the parameters and states declared above it.
            assert!(message.starts_with("line 9, column"), "{message}");
        }
        other => panic!("unexpected {:?}", other.err()),
    }
    // Built-in types take no equations.
    let fixed = LORENZ.replace(
        r#""type": "eq.lorenz","#,
        r#""type": "eq.lorenz", "equations": ["dx/dt = 1"],"#,
    );
    assert!(matches!(
        load(&fixed, &registry()),
        Err(FileError::Invalid { path, .. }) if path == "blocks[0].equations"
    ));
}

#[test]
fn time_and_phase_views_are_converted_to_xy_plots() {
    let old = OSCILLATORS
        .replacen(
            r#""type": "plot.xy",
        "bind": {
          "x": "t","#,
            r#""type": "plot.time",
        "bind": {"#,
            1,
        )
        .replacen(r#""type": "plot.xy""#, r#""type": "plot.phase""#, 1);
    assert!(old.contains("plot.time") && old.contains("plot.phase"));
    let loaded = load(&old, &registry()).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    // Saving writes exactly the example, which uses plot.xy.
    assert_eq!(loaded.file.to_json(), OSCILLATORS);
}

#[test]
fn old_heat_map_placement_is_converted_to_axes() {
    let new = r#""x": "t",
          "y": "rod.position""#;
    assert!(HEAT_ROD.contains(new), "the example uses the axes");
    let old = HEAT_ROD.replace(new, r#""position": "rod.position""#);
    let loaded = load(&old, &registry()).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.file.to_json(), HEAT_ROD);
    // Time upwards: the position runs across instead.
    let upwards = old.replace(
        r#""position": "rod.position""#,
        r#""position": "rod.position"
        },
        "style": {
          "time_axis": 1.0"#,
    );
    let loaded = load(&upwards, &registry()).unwrap();
    let bind = &loaded.file.controls.views[0].bind;
    assert_eq!(bind["x"], Binding::One("rod.position".into()));
    assert_eq!(bind["y"], Binding::One("t".into()));
    assert!(loaded.file.controls.views[0].style.is_empty());
}

#[test]
fn older_derived_signals_and_profile_cuts_become_filters() {
    // controls.signals as written before filters (ADR 0030).
    let old = OSCILLATORS.replace(
        r#""filters": [
      {
        "name": "energy",
        "type": "expression",
        "inputs": [
          "a.v",
          "b.v",
          "a.x",
          "b.x"
        ],
        "expr":"#,
        r#""signals": {
      "energy":"#,
    );
    let old = old.replacen("\n      }\n    ]\n  }\n}", "\n    }\n  }\n}", 1);
    assert!(old.contains("\"signals\""), "{old}");
    let loaded = load(&old, &registry()).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let f = &loaded.file.controls.filters[0];
    assert_eq!(
        (f.name.as_str(), f.type_name.as_str()),
        ("energy", "expression")
    );
    assert!(f.expr().unwrap().starts_with("0.5*(a.v^2"));

    // A profile with ADR 0029 cuts becomes a cut filter through the grid
    // and its lines.
    let mut v: serde_json::Value = serde_json::from_str(GRAY_SCOTT).unwrap();
    let c = &mut v["controls"];
    c.as_object_mut().unwrap().remove("filters");
    c["views"] = serde_json::json!([
        {"type": "plot.heatmap", "bind": {"field": "gs.v", "x": "gs.x", "y": "gs.y"}},
        {
            "type": "plot.profile",
            "bind": {"y": "gs.v"},
            "selection": {
                "against": "x",
                "cuts": [{"from": [0.0, 0.05], "to": [3.0, 0.05]}, {"from": [0.0, 0.2], "to": [3.0, 0.2]}],
                "interpolation": "nearest"
            }
        }
    ]);
    let text = v.to_string();
    let loaded = load(&text, &registry()).unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let f = &loaded.file.controls.filters[0];
    assert_eq!(f.type_name, "cut");
    assert_eq!(f.inputs, ["gs.v"]);
    assert_eq!(f.settings["mode"], "along_x");
    assert_eq!(f.settings["at"], serde_json::json!([0.05, 0.2]));
    assert_eq!(f.settings["interpolation"], "nearest");
    let v = &loaded.file.controls.views[1];
    assert_eq!(v.bind["y"].signals(), ["cuts1[0]", "cuts1[1]"]);
    assert_eq!(v.bind["x"].signals(), ["cuts1.x"]);
    assert!(v.selection.is_none());
}

/// A plain driven, damped spring: every quantity a parameter, `spring.c`
/// with a slider from 0.02 to 2.
const SPRING: &str = r#"{"format": 1, "blocks": [{"name": "spring", "type": "eq.equations", "equations": [
    "param F [N] = 1", "param m [kg] = 1", "param k [N/m] = 1", "param c [N*s/m] = 0.2",
    "param w [rad/s] = 1", "amplitude = F/sqrt((k - m*w^2)^2 + (c*w)^2) [m]"]}],
  "controls": {"params": {"spring.c": {"slider": true, "range": [0.02, 2.0], "pin": true}}}}"#;

#[test]
fn a_studys_sample_is_checked_strictly() {
    use serde_json::json;
    let spring = load(SPRING, &registry()).unwrap();
    let plan = |sample: serde_json::Value| -> Result<simsandbox_file::Plan, FileError> {
        let s: simsandbox_file::Sampling =
            serde_json::from_value(sample).map_err(|e| FileError::Invalid {
                path: "sample".into(),
                message: e.to_string(),
            })?;
        spring.plan_of(&s)
    };
    let one = plan(json!({"params": [{"param": "spring.w", "range": [0.0, 3.0], "points": 600}]}))
        .unwrap();
    assert_eq!(one.keys, ["spring.w"]);
    assert_eq!(one.ranges, [[0.0, 3.0]]);
    assert_eq!(one.grid, Some(vec![600]));
    assert_eq!(one.points.len(), 600);
    assert_eq!(one.points[599], [3.0]);
    let path = |sample: serde_json::Value| match plan(sample) {
        Err(FileError::Invalid { path, .. }) => path,
        Err(e) => panic!("{e}"),
        Ok(_) => panic!("expected an error"),
    };
    let w = json!({"param": "spring.w"});
    let c = json!({"param": "spring.c"});
    assert_eq!(
        path(json!({"params": [{"param": "spring.q"}]})),
        "sample.params[0].param"
    );
    assert_eq!(path(json!({"params": [w, w]})), "sample.params[1].param");
    assert_eq!(
        path(json!({"params": [{"param": "spring.w", "range": [3.0, 0.0]}]})),
        "sample.params[0].range"
    );
    assert_eq!(
        path(
            json!({"params": [{"param": "spring.w", "points": 1000}, {"param": "spring.c", "points": 1000}]})
        ),
        "sample.params"
    );
    assert_eq!(path(json!({"params": []})), "sample.params");
    assert_eq!(
        path(json!({"design": "random", "params": [w], "count": 0})),
        "sample.count"
    );
    assert_eq!(
        path(json!({"design": "list", "params": [w, c], "values": [[1.0]]})),
        "sample.values[0]"
    );
    assert_eq!(
        path(json!({"params": [w], "replicates": 0})),
        "sample.replicates"
    );
    assert!(plan(json!({"params": [w], "shuffle": true})).is_err());

    // Defaults: the slider's range, 100 points each on a two-parameter grid.
    let two = plan(json!({"params": [w, c]})).unwrap();
    assert_eq!(two.ranges[1], [0.02, 2.0]);
    assert_eq!(two.grid, Some(vec![100, 100]));
    let random =
        plan(json!({"design": "latin_hypercube", "params": [w, c], "count": 50, "seed": 3}))
            .unwrap();
    assert_eq!((random.points.len(), random.grid), (50, None));
    let list =
        plan(json!({"design": "list", "params": [w, c], "values": [[1.0, 0.5], [2.0, 0.1]]}))
            .unwrap();
    assert_eq!(list.points, [[1.0, 0.5], [2.0, 0.1]]);
}

#[test]
fn sweeps_written_in_the_file_are_refused_or_dropped() {
    use serde_json::json;
    // ADR 0071: the `sample` section is refused, saying what to write.
    let mut v: serde_json::Value = serde_json::from_str(SPRING).unwrap();
    v["sample"] = json!({"params": [{"param": "spring.w"}]});
    match load(&v.to_string(), &registry()) {
        Err(FileError::Invalid {
            path,
            message: reason,
        }) => {
            assert_eq!(path, "sample");
            assert!(reason.contains("study"), "{reason}");
        }
        other => panic!("{:?}", other.map(|l| l.warnings)),
    }
    // The older sweep controls are dropped with a warning.
    let mut v: serde_json::Value = serde_json::from_str(SPRING).unwrap();
    v["controls"]["sweep"] = json!({"param": "spring.w"});
    let l = load(&v.to_string(), &registry()).unwrap();
    assert_eq!(l.warnings.len(), 1, "{:?}", l.warnings);
    assert!(l.warnings[0].contains("controls.sweep"), "{:?}", l.warnings);
    assert!(l.stateless());
}

#[test]
fn formulas_and_maps_need_their_methods() {
    // Maps and formulas need the matching method.
    let wrong = LOGISTIC.replace(
        r#""type": "eq.equations","#,
        r#""type": "eq.equations", "method": {"name": "rk4"},"#,
    );
    assert!(matches!(
        load(&wrong, &registry()),
        Err(FileError::Invalid { path, .. }) if path == "blocks[0].method"
    ));
}

#[test]
fn block_positions_are_optional_and_round_trip() {
    let (mut file, _) = ModelFile::from_json(CRUISE).unwrap();
    assert!(file.blocks.iter().all(|b| b.canvas.is_none()));
    file.blocks[0].canvas = Some([120.0, -40.5]);
    let text = file.to_json();
    assert!(
        text.contains("\"canvas\": [\n        120.0,\n        -40.5\n      ]"),
        "{text}"
    );
    let (again, _) = ModelFile::from_json(&text).unwrap();
    assert_eq!(again.blocks[0].canvas, Some([120.0, -40.5]));
    assert_eq!(again.blocks[1].canvas, None);
    load(&text, &registry()).unwrap();
    let bad = text.replace("-40.5", "\"up\"");
    assert!(load(&bad, &registry()).is_err());
}

#[test]
fn numbers_read_back_exactly_as_written() {
    let (mut file, _) = ModelFile::from_json(CRUISE).unwrap();
    let values: Vec<f64> = (1..2000).map(|k| (k as f64 * 0.7368).sin() / 3.0).collect();
    for (k, v) in values.iter().enumerate() {
        file.blocks[0].params.insert(format!("p{k}"), (*v).into());
    }
    let (again, _) = ModelFile::from_json(&file.to_json()).unwrap();
    for (k, v) in values.iter().enumerate() {
        assert_eq!(again.blocks[0].params[&format!("p{k}")].number(), Some(*v));
    }
}

#[test]
fn filters_and_views_keep_their_place_on_the_canvas() {
    // A cut's own `at` (where it cuts) stays a setting; `canvas` is where
    // its node sits (ADR 0050).
    let text = r#"{"format": 1, "blocks": [], "controls": {
      "filters": [{"name": "c", "type": "cut", "inputs": ["g"], "mode": "along_x",
                   "at": [0.1, 0.2, 0.3], "canvas": [400.0, 20.0]}],
      "views": [{"type": "plot.xy", "bind": {"x": "t"}, "canvas": [600.0, 0.0]}]}}"#;
    let (f, _) = ModelFile::from_json(text).unwrap();
    let cut = &f.controls.filters[0];
    assert_eq!(cut.canvas, Some([400.0, 20.0]));
    assert_eq!(cut.settings["at"], serde_json::json!([0.1, 0.2, 0.3]));
    assert_eq!(f.controls.views[0].canvas, Some([600.0, 0.0]));
    let (again, _) = ModelFile::from_json(&f.to_json()).unwrap();
    assert_eq!(again, f);
}

#[test]
fn stateless_blocks_join_the_group_they_connect_but_never_merge_methods() {
    // a → c (a conversion) → b: c joins a and b when they share a method,
    // and keeps apart blocks that do not (ADR 0051).
    let text = |method_b: &str| {
        format!(
            r#"{{"format": 1, "run": {{"dt": 0.01}}, "blocks": [
              {{"name": "a", "type": "eq.equations", "method": {{"name": "rk4"}},
               "equations": ["dx/dt = -x"]}},
              {{"name": "c", "type": "units.convert"}},
              {{"name": "f", "type": "eq.equations", "equations": ["input u", "y = 2*u"]}},
              {{"name": "b", "type": "eq.equations", "method": {{"name": "{method_b}"}},
               "equations": ["input u", "dx/dt = u - x"]}}
            ], "connections": [
              {{"from": "a.x", "to": "c.u"}}, {{"from": "c.y", "to": "f.u"}},
              {{"from": "f.y", "to": "b.u"}}
            ]}}"#
        )
    };
    let loaded = load(&text("rk4"), &registry()).unwrap();
    let blocks: Vec<&str> = loaded.groups[0].blocks.iter().map(String::as_str).collect();
    assert_eq!((loaded.groups.len(), blocks), (1, vec!["a", "c", "f", "b"]));
    // With another method, b stays apart; the stateless blocks stay with
    // a, the set they joined first, and are solved with it (ADR 0095).
    let loaded = load(&text("dopri5"), &registry()).unwrap();
    let blocks: Vec<&str> = loaded.groups[0].blocks.iter().map(String::as_str).collect();
    assert_eq!((loaded.groups.len(), blocks), (1, vec!["a", "c", "f"]));
    // A group of only stateless blocks is refused when asked for.
    let explicit = text("rk4").replace(
        r#""connections""#,
        r#""groups": [{"blocks": ["c", "f"], "method": {"name": "rk4"}}], "connections""#,
    );
    let err = load(&explicit, &registry()).err().unwrap().to_string();
    assert!(err.contains("block with states"), "{err}");
}

/// One block with states and a formula wired in a circle with it are
/// solved together (ADR 0095): a mass and a spring written as a formula
/// block follow cos(2t) to RK4's accuracy. Stepped apart (`fusion: off`)
/// the force reaches the mass a step late and the run is 5% off at t = 5.
#[test]
fn a_formula_in_a_loop_with_one_block_with_states_is_fused() {
    let text = |fusion: &str| {
        format!(
            r#"{{"format": 1, "run": {{"dt": 0.01}}, {fusion} "blocks": [
              {{"name": "mass", "type": "eq.equations", "equations": [
                "input F [N]", "param m [kg] = 2", "state x [m] = 1", "state v [m/s] = 0",
                "dx/dt = v", "dv/dt = F/m"]}},
              {{"name": "spring", "type": "eq.equations", "equations": [
                "input x [m]", "param k [N/m] = 8", "F = -k*x [N]"]}}
            ], "connections": [{{"from": "mass.x", "to": "spring.x"}},
                               {{"from": "spring.F", "to": "mass.F"}}]}}"#
        )
    };
    let x_at_5 = |fusion: &str| {
        let loaded = load(&text(fusion), &registry()).unwrap();
        let groups = loaded.groups.clone();
        let mass = loaded.ids["mass"];
        let mut sim = Simulator::new(loaded.model, 0.0).unwrap();
        for _ in 0..500 {
            sim.step(0.01).unwrap();
        }
        (sim.output(mass, "x").unwrap()[0], groups)
    };
    let exact = (2.0f64 * 5.0).cos();
    let (x, groups) = x_at_5("");
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].blocks, ["mass", "spring"]);
    assert!(!groups[0].explicit);
    assert!((x - exact).abs() < 1e-7, "{x} against {exact}");
    let (apart, groups) = x_at_5(r#""fusion": "off","#);
    assert!(groups.is_empty());
    assert!((apart - exact).abs() > 0.03, "{apart}");
    // A formula wired to nothing with states is left alone.
    let alone = r#"{"format": 1, "blocks": [
        {"name": "a", "type": "eq.equations", "equations": ["y = 2"]},
        {"name": "b", "type": "eq.equations", "equations": ["input u", "z = 3*u"]}
      ], "connections": [{"from": "a.y", "to": "b.u"}]}"#;
    assert!(load(alone, &registry()).unwrap().groups.is_empty());
}

#[test]
fn blocks_fuse_by_the_method_they_run_not_how_it_is_written() {
    // `a` leaves its method out (RK4, 1 substep, for typed equations); `b`
    // names it.
    let text = |method_b: &str| {
        format!(
            r#"{{"format": 1, "run": {{"dt": 0.01}}, "blocks": [
              {{"name": "a", "type": "eq.equations", "equations": ["dx/dt = -x"]}},
              {{"name": "b", "type": "eq.equations", "method": {method_b},
               "equations": ["input u", "dx/dt = u - x"]}}
            ], "connections": [{{"from": "a.x", "to": "b.u"}}]}}"#
        )
    };
    for (method_b, fused) in [
        (r#"{"name": "rk4"}"#, true),
        (r#"{"name": "rk4", "substeps": 1}"#, true),
        (r#"{"name": "rk4", "substeps": 4}"#, false),
        (r#"{"name": "dopri5"}"#, false),
    ] {
        let loaded = load(&text(method_b), &registry()).unwrap();
        assert_eq!(
            !loaded.groups.is_empty(),
            fused,
            "{method_b}: {:?}",
            loaded.groups
        );
        if fused {
            assert_eq!(loaded.groups[0].method, "RK4 (1 substeps)");
        }
    }
    // Both left out: the type's default.
    let both = text(r#"{"name": "rk4"}"#).replace(r#""method": {"name": "rk4"},"#, "");
    let loaded = load(&both, &registry()).unwrap();
    assert_eq!(loaded.groups[0].method, "RK4 (1 substeps)");
}

/// An option that is a choice is written by its name and comes back so;
/// one the method does not have, or of another kind, is an error.
#[test]
fn method_options_that_are_choices_round_trip() {
    let registry = registry();
    let text = |method: &str| {
        format!(
            r#"{{"format": 1, "run": {{"dt": 0.1, "t_end": 1}}, "blocks": [
                {{"name": "b", "type": "eq.equations", "method": {method},
                  "equations": ["state x = 1", "dx/dt = -x"]}}]}}"#
        )
    };
    let m = r#"{"name": "trbdf2", "atol": 1e-12, "jacobian": "differences"}"#;
    let file = ModelFile::from_json(&text(m)).unwrap().0;
    let again = ModelFile::from_json(&file.to_json()).unwrap().0;
    assert_eq!(file, again);
    assert!(file.to_json().contains(r#""jacobian": "differences""#));
    assert!(load(&file.to_json(), &registry).is_ok());
    for bad in [
        r#"{"name": "trbdf2", "jacobian": "guess"}"#,
        r#"{"name": "rk4", "jacobian": "exact"}"#,
        r#"{"name": "trbdf2", "substeps": "two"}"#,
    ] {
        assert!(load(&text(bad), &registry).is_err(), "{bad}");
    }
}

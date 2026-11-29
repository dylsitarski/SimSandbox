//! ADR 0115: parameters are set, inputs are wired and may have defaults.

use serde_json::{json, Value};
use simsandbox_session::describe::{check, upgrade};
use simsandbox_session::examples::registry;
use simsandbox_session::run::run;

fn model(equations: &[&str], extra: Value, connections: Value) -> Value {
    let mut m = json!({"format": 1, "blocks": [
        {"name": "src", "type": "eq.equations", "equations": ["param g0 [N] = 5", "G = g0"]},
        {"name": "a", "type": "eq.equations", "equations": equations}
    ], "connections": connections, "run": {"dt": 0.1, "t_end": 1.0}});
    if let Some(o) = extra.as_object() {
        for (k, v) in o {
            m["blocks"][1][k] = v.clone();
        }
    }
    m
}

fn x_at_end(m: &Value) -> f64 {
    let r = run(&m.to_string(), &registry(), None, None).unwrap();
    *r.outputs
        .iter()
        .find(|o| o.name == "a.x")
        .unwrap()
        .values
        .last()
        .unwrap()
}

const SHEET: [&str; 4] = [
    "input F [N] = 2",
    "param k [N] = 1",
    "state x [N*s] = 0",
    "dx/dt = F + k",
];

#[test]
fn an_input_with_a_default_reads_it_unwired_and_follows_its_wire() {
    let alone = model(&SHEET, json!({}), json!([]));
    assert!(
        (x_at_end(&alone) - 3.0).abs() < 1e-9,
        "default 2 and k = 1 over 1 s"
    );
    let wired = model(&SHEET, json!({}), json!([{"from": "src.G", "to": "a.F"}]));
    assert!(
        (x_at_end(&wired) - 6.0).abs() < 1e-9,
        "the wire's 5 in place of 2"
    );
    // Its value is set as a parameter's: here 4 instead of 2.
    let set = model(&SHEET, json!({"params": {"F": 4}}), json!([]));
    assert!((x_at_end(&set) - 5.0).abs() < 1e-9);
    // `check` says it is an input.
    let report = check(&alone.to_string(), &registry());
    let f = report["params"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["key"] == "a.F")
        .unwrap();
    assert_eq!(f["input"], true);
}

#[test]
fn a_wire_into_a_parameter_makes_it_an_input_as_the_file_is_read() {
    // As ADR 0110's refusal, this one is a conversion on every load: a
    // wire into a parameter, written by hand or by an older tool, makes it
    // an input, and `check` says so. A mechanism's mass, a built-in type:
    // listed in its inputs.
    let mech = json!({"format": 1, "blocks": [
        {"name": "src", "type": "eq.equations", "equations": ["param g0 [kg] = 2", "G = g0"]},
        {"name": "m", "type": "mech.planar", "bodies": [
            {"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1}]}
    ], "connections": [{"from": "src.G", "to": "m.cart_mass"}], "run": {"dt": 0.01, "t_end": 0.1}});
    let (text, conversions, _) = upgrade(&mech.to_string(), &registry()).unwrap();
    assert!(
        conversions
            .iter()
            .any(|c| c.contains("'cart_mass' listed in its inputs")),
        "{conversions:?}"
    );
    let upgraded: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(upgraded["blocks"][1]["inputs"], json!(["cart_mass"]));
    let report = check(&mech.to_string(), &registry());
    assert_eq!(report["ok"], true, "{report}");
    assert!(
        report["conversions"]
            .as_array()
            .is_some_and(|c| !c.is_empty()),
        "{report}"
    );
    // A force is an input by its type: nothing to convert.
    let mut force = mech.clone();
    force["connections"] = json!([{"from": "src.G", "to": "m.slider_force"}]);
    force["blocks"][0]["equations"] = json!(["param g0 [N] = 2", "G = g0"]);
    let (_, conversions, _) = upgrade(&force.to_string(), &registry()).unwrap();
    assert!(conversions.is_empty(), "{conversions:?}");
}

#[test]
fn older_wires_into_typed_parameters_become_input_lines() {
    let old = model(&SHEET, json!({}), json!([{"from": "src.G", "to": "a.k"}]));
    let (text, conversions, _) = upgrade(&old.to_string(), &registry()).unwrap();
    assert!(
        conversions
            .iter()
            .any(|c| c.contains("'param k' is now 'input k'")),
        "{conversions:?}"
    );
    let upgraded: Value = serde_json::from_str(&text).unwrap();
    assert!(upgraded["blocks"][1]["equations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|l| l == "input k [N] = 1"));
    // And it runs as before: F's default 2 plus the wire's 5.
    assert!((x_at_end(&upgraded) - 7.0).abs() < 1e-9);
}

#[test]
fn inputs_and_show_name_what_the_block_has() {
    let bad_input = model(&SHEET, json!({"inputs": ["nothing"]}), json!([]));
    let report = check(&bad_input.to_string(), &registry());
    assert_eq!(
        report["errors"][0]["path"], "blocks[1].inputs[0]",
        "{report}"
    );
    let bad_show = model(&SHEET, json!({"show": ["k"]}), json!([]));
    let report = check(&bad_show.to_string(), &registry());
    assert_eq!(report["errors"][0]["path"], "blocks[1].show[0]", "{report}");
    // An output, an input with a default, and a parameter made an input
    // may be shown.
    let good = model(
        &SHEET,
        json!({"inputs": ["k"], "show": ["x", "F", "k"]}),
        json!([]),
    );
    assert!(check(&good.to_string(), &registry())["ok"] == true);
}

#[test]
fn a_typed_input_with_a_default_is_one_name() {
    let two = model(
        &["input F, G [N] = 2", "state x = 0", "dx/dt = F"],
        json!({}),
        json!([]),
    );
    let report = check(&two.to_string(), &registry());
    assert!(
        report["errors"][0]["message"]
            .as_str()
            .unwrap()
            .contains("one name"),
        "{report}"
    );
}

#[test]
fn a_mechanisms_forces_are_inputs_with_defaults() {
    let mech = json!({"format": 1, "blocks": [
        {"name": "m", "type": "mech.planar", "bodies": [
            {"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1}]}
    ], "run": {"dt": 0.01, "t_end": 0.1}});
    let report = check(&mech.to_string(), &registry());
    let input = |key: &str| {
        report["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["key"] == key)
            .map(|p| p["input"].clone())
    };
    assert_eq!(input("m.slider_force"), Some(json!(true)));
    assert_eq!(input("m.cart_fx"), Some(json!(true)));
    assert_eq!(input("m.cart_mass"), Some(json!(false)));
}

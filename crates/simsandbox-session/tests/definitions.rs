//! The Definitions projection (ADR 0108): each block where it is defined,
//! with its values now.

use simsandbox_session::definition::definition;
use simsandbox_session::examples::{registry, EXAMPLES};
use simsandbox_session::session::Session;

fn session(name: &str) -> Session {
    let e = EXAMPLES.iter().find(|e| e.name.starts_with(name)).unwrap();
    Session::load(e.name, e.text, &registry()).unwrap()
}

#[test]
fn typed_equations_are_a_sheet_with_each_lines_value() {
    let s = session("Cart-pole");
    let d = definition(&s, "control").unwrap();
    assert_eq!(d["kind"], "equations");
    let line = |name: &str| {
        d["lines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"] == name)
            .unwrap_or_else(|| panic!("no line for {name}"))
            .clone()
    };
    // A parameter, with its value and unit and the note after it.
    let k1 = line("k1");
    assert_eq!(
        (k1["what"].as_str(), k1["unit"].as_str()),
        (Some("param"), Some("N/m"))
    );
    assert!(k1["note"].as_str().is_some_and(|n| !n.is_empty()));
    // An input: what its wire carries (the pole starts 0.1 rad from upright).
    let th = line("th");
    assert_eq!(th["what"], "input");
    assert!((th["value"].as_f64().unwrap() - 0.1).abs() < 1e-12);
    // A defined quantity: the block's output now.
    let f = line("F");
    assert_eq!(f["what"], "defined");
    assert_eq!(f["unit"], "N");
    assert!(f["value"].as_f64().is_some());
    // Every line is there, in order.
    let e = &s
        .file
        .blocks
        .iter()
        .find(|b| b.name == "control")
        .unwrap()
        .equations;
    assert_eq!(d["lines"].as_array().unwrap().len(), e.len());
}

#[test]
fn a_mechanism_a_study_a_use_and_other_blocks_are_shown_as_what_defines_them() {
    let s = session("Cart-pole");
    let d = definition(&s, "cartpole").unwrap();
    assert_eq!(d["kind"], "bodies");
    assert_eq!(d["bodies"].as_array().unwrap().len(), 2);
    assert_eq!(d["pictures"], serde_json::json!(["cartpole/bodies"]));
    let d = definition(&s, "hand").unwrap();
    assert_eq!(d["kind"], "parameters");
    assert!(d["params"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["name"] == "x"));
    assert!(definition(&s, "nothing").is_err());
    let d = definition(&session("Tuning"), "tuning").unwrap();
    assert_eq!(d["kind"], "study");
    assert!(d["sample"].is_object());
    let d = definition(&session("Platoon"), "car1").unwrap();
    assert_eq!(d["kind"], "model");
}

#[test]
fn a_mechanism_opens_in_its_sketcher_at_the_start_pose() {
    let s = session("Cart-pole");
    let d = definition(&s, "cartpole").unwrap();
    // The editor its type names (ADR 0116 point 1).
    let reg = registry();
    let editor = |t: &str| reg.info(t).and_then(|i| i.editor.clone());
    assert_eq!(d["editor"], editor(d["type"].as_str().unwrap()).unwrap());
    let eq = definition(&s, "control").unwrap();
    assert_eq!(eq["editor"], editor(eq["type"].as_str().unwrap()).unwrap());
    // Its sketch: the cart's box and the pole's rod, the slider's track.
    let sk = &d["sketch"];
    assert_eq!(sk["bodies"][0]["shape"], "box");
    assert_eq!(sk["bodies"][1]["shape"], "rod");
    assert_eq!(sk["joints"][0]["kind"], "prismatic");
    assert!(sk["joints"][0]["track"].is_array());
    assert!(sk["joints"][1]["track"].is_null());
    assert!(sk["gravity"].as_f64().unwrap() > 9.0);
}

#[test]
fn a_block_inside_a_used_model_is_named_by_its_path() {
    // ADR 0118: its definition with this use's values, and where it is
    // written.
    let s = session("Platoon");
    let d = definition(&s, "car2/car").unwrap();
    assert_eq!(d["kind"], "equations");
    assert_eq!(d["block"], "car2/car");
    assert_eq!(
        d["written"],
        serde_json::json!({"inside": "car2", "model": "follower", "uses": 3})
    );
    let lines = d["lines"].as_array().unwrap();
    let c = lines.iter().find(|l| l["name"] == "c").unwrap();
    let row = s
        .params()
        .into_iter()
        .find(|r| r.key == "car2/car.c")
        .unwrap();
    assert_eq!(c["value"], row.value);
    // An output now, and an input by what its wire carries.
    for l in lines
        .iter()
        .filter(|l| l["what"] == "input" || l["what"] == "defined")
    {
        assert!(l["value"].is_number(), "{l}");
    }
    for (name, says) in [
        ("car2/nothing", "no block 'nothing' in car2"),
        ("nobody/car", "no model used as 'nobody'"),
    ] {
        assert_eq!(definition(&s, name).unwrap_err(), says);
    }
    // The model a study studies does not run here: values as written.
    let s = session("Tuning");
    let d = definition(&s, "tuning/car").unwrap();
    assert_eq!(d["written"]["inside"], "tuning");
    let m = d["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "m")
        .unwrap()
        .clone();
    assert!(m["value"].as_f64().unwrap() > 1.0, "{m}");
}

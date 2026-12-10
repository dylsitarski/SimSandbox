//! Bodies' shapes (ADR 0116 point 2): checked, their sizes parameters only
//! when given, drawn true to size, never simulated; and a uniform body's
//! mass properties from its shape against the formulas.

use serde_json::{json, Map, Value};
use simsandbox_core::block::{Block, StepContext, StepIo};
use simsandbox_core::registry::BlockConfig;
use simsandbox_mech::block::build;
use simsandbox_mech::picture;
use simsandbox_mech::rows::{self, Shape};

const CART: &str =
    r#"{"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1.0}"#;
const POLE: &str = r#"{"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute", "mass": 0.1, "centre": [0, 0.5], "inertia": 0.0083, "start": [0.1, 0]}"#;

fn with(line: &str, extra: Value) -> String {
    let mut v: Map<String, Value> = serde_json::from_str(line).unwrap();
    v.extend(extra.as_object().unwrap().clone());
    Value::Object(v).to_string()
}

fn block(lines: &[String]) -> Box<dyn Block> {
    let c = BlockConfig {
        method: simsandbox_core::registry::MethodSettings::new("rk4"),
        definition: lines.to_vec(),
        ..BlockConfig::default()
    };
    build("cp", &c).unwrap()
}

fn shaped() -> Vec<String> {
    vec![
        with(CART, json!({"shape": "box", "size": [0.4, 0.2]})),
        with(POLE, json!({"shape": "rod", "width": 0.04})),
    ]
}

fn params(b: &dyn Block) -> Vec<String> {
    b.spec().params.iter().map(|p| p.name.clone()).collect()
}

/// The outputs over `steps` steps of 1 ms, as bits.
fn run(b: &mut dyn Block, steps: usize) -> Vec<u64> {
    let p: Vec<f64> = b.spec().params.iter().map(|q| q.default).collect();
    let mut x = vec![0.0; 4];
    b.init(&p, &mut x).unwrap();
    let mut y = vec![0.0; b.spec().output_len()];
    let mut rows = vec![Vec::new(); 6];
    let mut out = Vec::new();
    for k in 0..steps {
        b.do_step(
            StepContext {
                t: k as f64 * 1e-3,
                dt: 1e-3,
                step: k as u64,
                seed: 0,
            },
            StepIo {
                params: &p,
                inputs: &[],
                state: &mut x,
                outputs: &mut y,
                tables: &mut [],
                population_inputs: &[],
                population_outputs: &mut rows,
            },
        )
        .unwrap();
        out.extend(y.iter().map(|v| v.to_bits()));
        out.extend(rows.iter().flatten().map(|v| v.to_bits()));
    }
    out
}

#[test]
fn shapes_change_no_results_and_add_parameters_only_when_given() {
    let plain = [CART.to_string(), POLE.to_string()];
    let mut a = block(&plain);
    let mut b = block(&shaped());
    // The parameters without shapes are as they were; with them, the
    // sizes follow, as geometry.
    let (pa, pb) = (params(a.as_ref()), params(b.as_ref()));
    assert!(!pa.iter().any(|p| p.contains("size") || p.contains("end")));
    for p in [
        "cart_size_x",
        "cart_size_y",
        "pole_end_x",
        "pole_end_y",
        "pole_width",
    ] {
        let q = b.spec().params.iter().find(|q| q.name == p).unwrap();
        assert_eq!(q.role, simsandbox_core::block::ParamRole::Geometry, "{p}");
    }
    assert_eq!(pb.iter().filter(|p| !pa.contains(p)).count(), 5, "{pb:?}");
    // A rod's end defaults to twice its centre of mass.
    let end_y = b
        .spec()
        .params
        .iter()
        .find(|q| q.name == "pole_end_y")
        .unwrap();
    assert_eq!(end_y.default, 1.0);
    assert_eq!(run(a.as_mut(), 2000), run(b.as_mut(), 2000));
}

#[test]
fn shape_columns_are_checked() {
    let cases = [
        (json!({"radius": 0.1}), "bodies[1].radius: only a disc"),
        (
            json!({"shape": "box"}),
            "bodies[1].size: a box needs its sides",
        ),
        (
            json!({"shape": "box", "size": [0.1, 0]}),
            "bodies[1].size: both sides",
        ),
        (json!({"shape": "disc"}), "bodies[1].radius: a disc needs"),
        (
            json!({"shape": "disc", "radius": -1}),
            "bodies[1].radius: must be more than 0",
        ),
        (
            json!({"shape": "rod", "centre": [0, 0]}),
            "bodies[1].end: a rod needs a far end",
        ),
        (
            json!({"shape": "rod", "width": 0}),
            "bodies[1].width: must be more than 0",
        ),
        (
            json!({"shape": "rod", "size": [1, 1]}),
            "bodies[1].size: only a box",
        ),
        (json!({"shape": "blob"}), "bodies[1]: unknown variant"),
    ];
    for (extra, says) in cases {
        let lines = vec![CART.to_string(), with(POLE, extra.clone())];
        let e = rows::read(&lines).unwrap_err();
        assert!(e.contains(says), "{extra}: {e}");
    }
    let r = &rows::read(&shaped()).unwrap()[1];
    assert_eq!(
        r.shape(),
        Shape::Rod {
            end: [0.0, 1.0],
            width: 0.04
        }
    );
}

#[test]
fn the_picture_draws_each_shape_true_to_size() {
    let mut lines = shaped();
    lines.push(
        r#"{"name": "wheel", "parent": "cart", "joint": "axle", "kind": "revolute", "mass": 0.2, "shape": "disc", "radius": 0.1}"#
            .into(),
    );
    let rows = rows::read(&lines).unwrap();
    let t = picture::bodies(&rows);
    let layers = t["layers"].as_array().unwrap();
    let drawn = |body: &str, draw: &str| {
        layers
            .iter()
            .find(|l| l["in"] == body && l["draw"] == draw)
            .unwrap_or_else(|| panic!("{body} as {draw}: {layers:?}"))["bind"]
            .clone()
    };
    let cart = drawn("cart", "boxes");
    assert_eq!(
        (&cart["width"], &cart["height"]),
        (&json!("$cart_size_x"), &json!("$cart_size_y"))
    );
    let pole = drawn("pole", "rods");
    assert_eq!(
        (&pole["x2"], &pole["y2"], &pole["width"]),
        (
            &json!("$pole_end_x"),
            &json!("$pole_end_y"),
            &json!("$pole_width")
        )
    );
    assert_eq!(drawn("wheel", "discs")["radius"], json!("$wheel_radius"));
    // Each shape outlined, so overlapping bodies are told apart.
    for (body, draw) in [("cart", "boxes"), ("pole", "rods"), ("wheel", "discs")] {
        assert_eq!(drawn(body, draw)["outline"], json!("$outline"), "{body}");
    }
    assert_eq!(t["params"]["outline"]["value"], "black");
    // Every size is an input of the template, bound to the parameter of
    // that name.
    for n in ["cart_size_x", "pole_end_y", "pole_width", "wheel_radius"] {
        assert_eq!(t["inputs"][n]["unit"], "m", "{n}");
    }
    // A body without a shape is drawn as before: a stick and a disc.
    let plain = rows::read(&[CART.to_string(), POLE.to_string()]).unwrap();
    let t = picture::bodies(&plain);
    let draws: Vec<_> = t["layers"]
        .as_array()
        .unwrap()
        .iter()
        // The slider's track is drawn as a thin box, not a body.
        .filter(|l| l["bind"]["width"] != json!("$track"))
        .map(|l| l["draw"].clone())
        .collect();
    assert!(!draws.contains(&json!("rods")) && !draws.contains(&json!("boxes")));
}

fn row(v: Value) -> Map<String, Value> {
    v.as_object().unwrap().clone()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-12 * b.abs().max(1.0)
}

#[test]
fn mass_from_shape_matches_the_uniform_bodies_formulas() {
    // A rod 1 m long, 0.04 m wide, 0.1 kg: centre at its middle,
    // I = m (L² + w²) / 12.
    let mut r = row(
        json!({"name": "pole", "parent": "ground", "joint": "j", "kind": "revolute",
        "mass": 0.1, "shape": "rod", "end": [0, 1], "width": 0.04}),
    );
    rows::mass_from_shape(&mut r, None).unwrap();
    assert_eq!(r["centre"], json!([0.0, 0.5]));
    assert!(close(
        r["inertia"].as_f64().unwrap(),
        0.1 * (1.0 + 0.0016) / 12.0
    ));
    assert_eq!(r["mass"], json!(0.1));
    // A box 0.4 × 0.2 at 50 kg/m²: m = 4 kg, I = m (w² + h²) / 12.
    let mut r = row(
        json!({"name": "cart", "parent": "ground", "joint": "j", "kind": "prismatic",
        "mass": 1, "shape": "box", "size": [0.4, 0.2]}),
    );
    let said = rows::mass_from_shape(&mut r, Some(50.0)).unwrap();
    assert!(close(r["mass"].as_f64().unwrap(), 4.0), "{said}");
    assert!(close(r["inertia"].as_f64().unwrap(), 4.0 * 0.2 / 12.0));
    assert!(
        !r.contains_key("centre"),
        "a box is centred where its mass is"
    );
    // A disc of radius 0.1 at 100 kg/m²: m = π r² ρ, I = m r² / 2.
    let mut r = row(
        json!({"name": "w", "parent": "ground", "joint": "j", "kind": "revolute",
        "mass": 1, "shape": "disc", "radius": 0.1}),
    );
    rows::mass_from_shape(&mut r, Some(100.0)).unwrap();
    let m = std::f64::consts::PI * 0.01 * 100.0;
    assert!(close(r["mass"].as_f64().unwrap(), m));
    assert!(close(r["inertia"].as_f64().unwrap(), m * 0.01 / 2.0));
    // Refused: no shape, a density not above 0.
    let mut r = row(serde_json::from_str(CART).unwrap());
    assert!(rows::mass_from_shape(&mut r, None)
        .unwrap_err()
        .contains("no shape"));
    let mut r = row(
        json!({"name": "w", "parent": "ground", "joint": "j", "kind": "revolute",
        "mass": 1, "shape": "disc", "radius": 0.1}),
    );
    assert!(rows::mass_from_shape(&mut r, Some(0.0))
        .unwrap_err()
        .contains("more than 0"));
}

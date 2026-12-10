//! Joint limits as hard stops (ADR 0117), against their closed forms: a
//! slider reaching its stop at a known instant and leaving with `e` of its
//! speed; a drop on a vertical track bouncing to `e²` of its height; an
//! arm held on its stop by gravity and let go when pushed off; a cart
//! stopped dead under its pole, the hinge's momentum kept; stops that are
//! never reached changing nothing, bit for bit.

use serde_json::{json, Map, Value};
use simsandbox_core::block::{Block, StepContext, StepIo};
use simsandbox_core::registry::BlockConfig;
use simsandbox_mech::block::build;

fn row(v: Value) -> String {
    v.to_string()
}

fn block(lines: &[String]) -> Box<dyn Block> {
    let c = BlockConfig {
        method: simsandbox_core::registry::MethodSettings::new("rk4"),
        definition: lines.to_vec(),
        ..BlockConfig::default()
    };
    build("m", &c).unwrap()
}

/// A block stepped by its own method, its parameters at their defaults
/// but those `set` gives.
struct Run {
    b: Box<dyn Block>,
    p: Vec<f64>,
    x: Vec<f64>,
    y: Vec<f64>,
    rows: Vec<Vec<f64>>,
    t: f64,
}

impl Run {
    fn new(lines: &[String], set: &[(&str, f64)]) -> Self {
        let mut b = block(lines);
        let mut p: Vec<f64> = b.spec().params.iter().map(|q| q.default).collect();
        for (name, v) in set {
            let k = b
                .spec()
                .params
                .iter()
                .position(|q| q.name == *name)
                .unwrap();
            p[k] = *v;
        }
        let mut x = vec![0.0; b.spec().states.len()];
        b.init(&p, &mut x).unwrap();
        let y = vec![0.0; b.spec().output_len()];
        Run {
            b,
            p,
            x,
            y,
            rows: vec![Vec::new(); 6],
            t: 0.0,
        }
    }

    fn step(&mut self, dt: f64) {
        self.b
            .do_step(
                StepContext {
                    t: self.t,
                    dt,
                    step: 0,
                    seed: 0,
                },
                StepIo {
                    params: &self.p,
                    inputs: &[],
                    state: &mut self.x,
                    outputs: &mut self.y,
                    tables: &mut [],
                    population_inputs: &[],
                    population_outputs: &mut self.rows,
                },
            )
            .unwrap();
        self.t += dt;
    }

    fn until(&mut self, t: f64, dt: f64) {
        while self.t + dt <= t + 1e-12 {
            self.step(dt);
        }
        if t - self.t > 1e-12 {
            self.step(t - self.t);
        }
    }
}

fn slider(extra: Value) -> String {
    let mut v: Map<String, Value> = serde_json::from_value(json!({
        "name": "block", "parent": "ground", "joint": "slide", "kind": "prismatic", "mass": 2.0
    }))
    .unwrap();
    v.extend(extra.as_object().unwrap().clone());
    row(Value::Object(v))
}

#[test]
fn a_slider_rebounds_from_its_stop_at_the_instant_it_reaches_it() {
    // Along x (gravity is along −y): 1 m/s toward a stop 0.5 m away; it
    // arrives at 0.5 s and leaves at e = 0.5 of its speed.
    let lines = [slider(
        json!({"start": [0.0, 1.0], "limits": [null, 0.5], "restitution": 0.5}),
    )];
    let mut r = Run::new(&lines, &[]);
    r.until(1.0, 0.03);
    assert!((r.x[0] - 0.25).abs() < 1e-9, "{:?}", r.x);
    assert!((r.x[1] + 0.5).abs() < 1e-9, "{:?}", r.x);
    // Its parameters, present because given.
    let names: Vec<&str> = r.b.spec().params.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"slide_upper") && names.contains(&"slide_restitution"));
    assert!(!names.contains(&"slide_lower"));
}

#[test]
fn a_drop_bounces_to_e_squared_of_its_height() {
    // A vertical track (turned a quarter): dropped from 1 m onto a stop at
    // 0. RK4 is exact for a fall, so the apex after the bounce is e² m at
    // √(2/g)(1 + e).
    let e: f64 = 0.8;
    let g: f64 = 9.81;
    let lines = [slider(json!({
        "turn": std::f64::consts::FRAC_PI_2, "start": [1.0, 0.0],
        "limits": [0.0, null], "restitution": e
    }))];
    let mut r = Run::new(&lines, &[]);
    let apex = (2.0 / g).sqrt() * (1.0 + e);
    r.until(apex, 0.01);
    assert!((r.x[0] - e * e).abs() < 1e-9, "{:?}", r.x);
    assert!(r.x[1].abs() < 1e-8, "{:?}", r.x);
}

#[test]
fn slow_bounces_end_with_the_body_at_rest_on_its_stop() {
    let lines = [slider(json!({
        "turn": std::f64::consts::FRAC_PI_2, "start": [0.2, 0.0],
        "limits": [0.0, null], "restitution": 0.5
    }))];
    let mut r = Run::new(&lines, &[]);
    for _ in 0..300 {
        r.step(0.01);
        assert!(r.x[0] >= 0.0, "{:?} at {}", r.x, r.t);
    }
    assert_eq!(r.x, vec![0.0, 0.0]);
}

#[test]
fn an_arm_is_held_on_its_stop_while_pushed_into_it() {
    // A horizontal arm on a pivot, gravity turning it down (negative
    // angle), a stop at 0: it stays, exactly.
    let arm = row(json!({
        "name": "arm", "parent": "ground", "joint": "pivot", "kind": "revolute",
        "mass": 1.0, "centre": [0.5, 0.0], "inertia": 0.02, "limits": [0.0, 1.0]
    }));
    let mut r = Run::new(std::slice::from_ref(&arm), &[]);
    r.until(1.0, 0.01);
    assert_eq!(r.x, vec![0.0, 0.0]);
    // A torque lifting it more than gravity holds it lifts it off.
    let mut r = Run::new(&[arm], &[("pivot_torque", 10.0)]);
    r.until(0.1, 0.01);
    assert!(r.x[0] > 0.0 && r.x[1] > 0.0, "{:?}", r.x);
}

#[test]
fn a_cart_stopped_dead_keeps_its_poles_hinge_momentum() {
    // Without gravity: the cart at 1 m/s reaches a plastic stop; the pole
    // (upright, at rest) answers through the hinge, whose generalized
    // momentum −m l ẋ + J θ̇ (J = I + m l²) the impulse on the cart does not
    // change: θ̇ = −m l / J after.
    let (m, l, i) = (0.1, 0.5, 0.0083);
    let cart = row(json!({
        "name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic",
        "mass": 1.0, "start": [0.0, 1.0], "limits": [null, 0.1]
    }));
    let pole = row(json!({
        "name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute",
        "mass": m, "centre": [0.0, l], "inertia": i
    }));
    let mut r = Run::new(&[cart, pole], &[("g", 0.0)]);
    r.until(0.1 + 1e-6, 0.03);
    let j = i + m * l * l;
    assert_eq!(r.x[0], 0.1);
    assert_eq!(r.x[2], 0.0);
    let expect = -m * l / j;
    assert!(
        (r.x[3] - expect).abs() < 1e-4,
        "{} against {expect}",
        r.x[3]
    );
}

#[test]
fn stops_never_reached_change_nothing() {
    // A pendulum swinging inside its stops: accelerating, so a step that
    // differed from dt by a rounding would show.
    let arm = |extra: Value| {
        let mut v: Map<String, Value> = serde_json::from_value(json!({
            "name": "arm", "parent": "ground", "joint": "pivot", "kind": "revolute",
            "mass": 1.0, "centre": [0.5, 0.0], "inertia": 0.02, "start": [-0.3, 0.0]
        }))
        .unwrap();
        v.extend(extra.as_object().unwrap().clone());
        row(Value::Object(v))
    };
    let free = [arm(json!({}))];
    let stopped = [arm(json!({"limits": [-3.0, 3.0], "restitution": 0.5}))];
    let (mut a, mut b) = (Run::new(&free, &[]), Run::new(&stopped, &[]));
    for _ in 0..3000 {
        a.step(1e-3);
        b.step(1e-3);
    }
    assert_eq!(a.x, b.x);
    assert_eq!(a.y, b.y);
}

#[test]
fn limits_are_checked() {
    let cases = [
        (
            json!({"limits": [1.0, 0.0]}),
            "the lower stop must be below the upper",
        ),
        (json!({"limits": [0.5, null]}), "outside the limits"),
        (json!({"restitution": 0.5}), "needs limits"),
        (
            json!({"limits": [-1, 1], "restitution": 1.5}),
            "from 0 to 1",
        ),
        (
            json!({"kind": "fixed", "limits": [-1, 1]}),
            "a fixed joint does not move",
        ),
    ];
    for (extra, want) in cases {
        let c = BlockConfig {
            method: simsandbox_core::registry::MethodSettings::new("rk4"),
            definition: vec![slider(extra)],
            ..BlockConfig::default()
        };
        let e = match build("m", &c) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("accepted: {want}"),
        };
        assert!(e.contains(want), "{e} (wanted {want})");
    }
}

#[test]
fn the_picture_draws_a_slider_s_track_between_its_stops() {
    use simsandbox_mech::{picture, rows};
    let layers = |extra: Value| {
        let t = picture::bodies(&rows::read(&[slider(extra)]).unwrap());
        (t["layers"].as_array().unwrap().clone(), t["inputs"].clone())
    };
    let (both, inputs) = layers(json!({"limits": [-1.0, 2.0]}));
    // The track from stop to stop, a bar at each, bound to their
    // parameters.
    assert_eq!(both[0]["draw"], "segments");
    assert_eq!(
        (&both[0]["bind"]["x1"], &both[0]["bind"]["x2"]),
        (&json!("$slide_lower"), &json!("$slide_upper"))
    );
    assert_eq!(both[1]["bind"]["x"], "$slide_lower");
    assert_eq!(both[2]["bind"]["x"], "$slide_upper");
    assert_eq!(inputs["slide_upper"]["unit"], "m");
    // One stop: the track drawn as without, and its bar.
    let (one, inputs) = layers(json!({"limits": [null, 2.0]}));
    assert_eq!(one[0]["bind"]["width"], "$track");
    assert_eq!(one[1]["bind"]["x"], "$slide_upper");
    assert!(inputs.get("slide_lower").is_none());
}

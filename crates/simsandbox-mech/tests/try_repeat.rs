//! ADR 0116 points 6 and 7: Try runs a mechanism alone and the sketch
//! follows it; Repeat copies a body into a chain; a body's ports are
//! listed for its node.

use serde_json::{json, Map, Value};
use simsandbox_mech::drawing;
use simsandbox_mech::rows;
use simsandbox_mech::sketch::Sketch;
use simsandbox_mech::trial::trial;

fn lines(v: &[Value]) -> Vec<String> {
    v.iter().map(Value::to_string).collect()
}

#[test]
fn try_drops_a_block_as_gravity_says_and_the_sketch_follows() {
    // A box on a vertical track: free fall, which RK4 integrates exactly.
    let l = lines(&[
        json!({"name": "box", "parent": "ground", "joint": "rail", "kind": "prismatic",
        "turn": std::f64::consts::FRAC_PI_2, "mass": 2.0, "shape": "box", "size": [0.2, 0.2]}),
    ]);
    let t = trial("m", &l, "", |_| None, 1.0, 0.01, 10).unwrap();
    assert_eq!((t.frames.len(), t.stopped.clone()), (11, None));
    assert!((t.every - 0.1).abs() < 1e-15);
    // Along the track, which points up: −g t² / 2.
    let [x, y, _] = t.frames[10][0];
    assert!(x.abs() < 1e-12 && (y + 9.81 / 2.0).abs() < 1e-9, "{y}");
    // A value given: lunar gravity.
    let moon = trial("m", &l, "", |n| (n == "g").then_some(1.62), 1.0, 0.01, 10).unwrap();
    assert!((moon.frames[10][0][1] + 0.81).abs() < 1e-9);
    // The sketch moved to the last frame: the box with it, the track
    // and ground still.
    let s = Sketch::new("m", &rows::read(&l).unwrap(), |_| None).unwrap();
    let m = s.moved(&t.frames[10]);
    assert!((m.bodies[0].centre[1] - y).abs() < 1e-12);
    for (a, b) in s.bodies[0].outline.iter().zip(&m.bodies[0].outline) {
        assert!((b[1] - a[1] - y).abs() < 1e-12 && (b[0] - a[0]).abs() < 1e-12);
    }
    assert_eq!(m.joints[0].track, s.joints[0].track);
    assert!(m.handles.is_empty());
}

#[test]
fn a_pendulum_tried_turns_its_child_with_it() {
    // An arm on the ground with a disc welded at its end: the disc's
    // drawing turns with the arm.
    let l = lines(&[
        json!({"name": "arm", "parent": "ground", "joint": "pivot", "kind": "revolute",
            "mass": 1.0, "centre": [0.5, 0], "inertia": 0.1, "shape": "rod", "end": [1, 0]}),
        json!({"name": "bob", "parent": "arm", "joint": "weld", "kind": "fixed", "at": [1, 0],
            "mass": 1.0, "shape": "disc", "radius": 0.1}),
    ]);
    let t = trial("m", &l, "dopri5", |_| None, 0.5, 0.005, 20).unwrap();
    let s = Sketch::new("m", &rows::read(&l).unwrap(), |_| None).unwrap();
    let last = t.frames.last().unwrap();
    let m = s.moved(last);
    let a = last[0][2];
    // Fallen from level: the bob at the arm's end, turned by its angle.
    assert!(a < -0.5, "{a}");
    let c = m.bodies[1].centre;
    assert!(
        (c[0] - a.cos()).abs() < 1e-9 && (c[1] - a.sin()).abs() < 1e-9,
        "{c:?}"
    );
    assert!((m.joints[1].at[0] - a.cos()).abs() < 1e-9);
    // A mechanism that does not build says why.
    assert!(trial(
        "m",
        &lines(&[json!({"name": "x"})]),
        "",
        |_| None,
        1.0,
        0.01,
        1
    )
    .is_err());
}

fn maps(v: &[Value]) -> Vec<Map<String, Value>> {
    v.iter().map(|r| r.as_object().unwrap().clone()).collect()
}

fn names(rows: &[Map<String, Value>], col: &str) -> Vec<String> {
    rows.iter()
        .map(|r| r[col].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn repeat_makes_a_chain_of_rods_each_at_the_one_before_s_end() {
    let link = json!({"name": "link1", "parent": "ground", "joint": "pin1", "kind": "revolute",
        "mass": 0.1, "shape": "rod", "end": [0, -0.2], "centre": [0, -0.1], "start": [0.3, 0]});
    let other = json!({"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1.0});
    let mut rows = maps(&[link, other]);
    let note = drawing::repeat(&mut rows, 0, 3).unwrap();
    assert_eq!(note, "repeated link1 3 times: link2 to link4");
    assert_eq!(
        names(&rows, "name"),
        ["link1", "link2", "link3", "link4", "cart"]
    );
    assert_eq!(
        names(&rows, "joint"),
        ["pin1", "pin2", "pin3", "pin4", "slider"]
    );
    assert_eq!(names(&rows, "parent")[1..4], ["link1", "link2", "link3"]);
    for r in &rows[1..4] {
        // At the far end of the one before; the rest copied.
        assert_eq!(
            (&r["at"], &r["start"]),
            (&json!([0, -0.2]), &json!([0.3, 0]))
        );
    }
    // It builds: a 200-link chain is one call.
    let mut long = maps(&[
        json!({"name": "link", "parent": "ground", "joint": "pin", "kind": "revolute",
        "mass": 0.1, "centre": [0, -0.1], "shape": "rod"}),
    ]);
    drawing::repeat(&mut long, 0, 199).unwrap();
    assert_eq!(long.len(), 200);
    // Without an `end`, a rod's far end is twice its centre.
    assert_eq!(long[1]["at"], json!([0.0, -0.2]));
    let l: Vec<String> = long
        .iter()
        .map(|r| Value::Object(r.clone()).to_string())
        .collect();
    assert_eq!(rows::read(&l).unwrap().len(), 200);
    // Refused: no copies, too many, no row.
    for n in [0, drawing::MOST_REPEATS + 1] {
        assert!(drawing::repeat(&mut rows.clone(), 0, n).is_err());
    }
    assert!(drawing::repeat(&mut rows, 9, 1).is_err());
}

#[test]
fn a_disc_repeated_hangs_at_its_own_joint_s_point() {
    let wheel = json!({"name": "wheel", "parent": "ground", "joint": "axle", "kind": "revolute",
        "at": [0.5, 0], "mass": 1.0, "shape": "disc", "radius": 0.1});
    let mut rows = maps(&[wheel]);
    let note = drawing::repeat(&mut rows, 0, 1).unwrap();
    assert_eq!(note, "repeated wheel: wheel1");
    assert_eq!(
        (&rows[1]["parent"], &rows[1]["at"]),
        (&json!("wheel"), &json!([0.5, 0]))
    );
    assert_eq!(rows[1]["joint"], json!("axle1"));
}

#[test]
fn a_body_s_ports_are_its_joint_s_and_its_own() {
    let r = rows::read(&lines(&[
        json!({"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1.0}),
        json!({"name": "tip", "parent": "cart", "joint": "weld", "kind": "fixed", "mass": 1.0}),
    ]))
    .unwrap();
    let ports = drawing::ports_of(&r[0]);
    let named: Vec<(String, bool, bool)> = ports
        .iter()
        .map(|p| (p.names.join(","), p.input, p.joint))
        .collect();
    assert_eq!(
        named[..6],
        [
            ("slider_position".into(), false, true),
            ("slider_speed".into(), false, true),
            ("slider_force".into(), true, true),
            ("cart_fx".into(), true, false),
            ("cart_fy".into(), true, false),
            ("cart_torque".into(), true, false),
        ]
    );
    assert_eq!(ports[6].names, ["x", "y", "angle", "vx", "vy", "omega"]);
    // A weld moves nothing: only the body's own.
    assert!(drawing::ports_of(&r[1]).iter().all(|p| !p.joint));
}

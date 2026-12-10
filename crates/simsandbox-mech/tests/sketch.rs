//! A mechanism at its start, as its editor draws it (ADR 0116 point 3):
//! the cart-pole's shapes, joints and track where its rows put them, its
//! parameters' values taking the place of what the rows write, and a press
//! finding the body under it.

use serde_json::{Map, Value};
use simsandbox_mech::rows;
use simsandbox_mech::sketch::Sketch;

const CART: &str = r#"{"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1.0, "shape": "box", "size": [0.4, 0.2]}"#;
const POLE: &str = r#"{"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute", "mass": 0.1, "centre": [0, 0.5], "inertia": 0.0083, "start": [0.1, 0], "shape": "rod", "width": 0.04}"#;

fn rows_of(lines: &[&str]) -> Vec<rows::Row> {
    rows::read(&lines.iter().map(|l| l.to_string()).collect::<Vec<_>>()).unwrap()
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-12
}

#[test]
fn the_cart_pole_is_drawn_at_its_start_pose() {
    let s = Sketch::new("cp", &rows_of(&[CART, POLE]), |_| None).unwrap();
    assert_eq!(s.gravity, 9.81);
    let (cart, pole) = (&s.bodies[0], &s.bodies[1]);
    assert_eq!((cart.shape.as_str(), pole.shape.as_str()), ("box", "rod"));
    // The box about its centre of mass, the cart's origin.
    for c in [[-0.2, -0.1], [0.2, -0.1], [0.2, 0.1], [-0.2, 0.1]] {
        assert!(cart.outline.iter().any(|q| close(*q, c)), "{c:?}");
    }
    // The rod from the hinge to twice its centre, turned by its start.
    let (s1, c1) = 0.1f64.sin_cos();
    let end = [-s1, c1];
    let tip = [
        (pole.outline[1][0] + pole.outline[2][0]) / 2.0,
        (pole.outline[1][1] + pole.outline[2][1]) / 2.0,
    ];
    assert!(close(tip, end), "{tip:?}");
    assert!(close(pole.centre, [-0.5 * s1, 0.5 * c1]));
    assert!((pole.angle - 0.1).abs() < 1e-12);
    // The slider's track lies along x on the ground; the hinge is a pin on
    // the cart.
    let (slider, hinge) = (&s.joints[0], &s.joints[1]);
    assert_eq!(
        (slider.kind.as_str(), slider.parent.as_str()),
        ("prismatic", "ground")
    );
    let [a, b] = slider.track.unwrap();
    assert!(a[1] == 0.0 && b[1] == 0.0 && a[0] < -0.2 && b[0] > 0.2);
    assert_eq!(
        (hinge.kind.as_str(), hinge.parent.as_str()),
        ("revolute", "cart")
    );
    assert!(hinge.track.is_none() && close(hinge.at, [0.0, 0.0]));
    // Everything inside the bounds.
    let [x0, y0, x1, y1] = s.bounds;
    assert!(x0 < -0.2 && y0 < -0.1 && x1 > 0.2 && y1 > c1);
}

#[test]
fn values_take_the_place_of_what_the_rows_write() {
    let s = Sketch::new("cp", &rows_of(&[CART, POLE]), |n| match n {
        "slider_position0" => Some(0.5),
        "cart_size_x" => Some(1.0),
        "g" => Some(1.62),
        _ => None,
    })
    .unwrap();
    assert_eq!(s.gravity, 1.62);
    let cart = &s.bodies[0];
    assert!(cart.outline.iter().any(|q| close(*q, [0.0, -0.1])));
    assert!(cart.outline.iter().any(|q| close(*q, [1.0, 0.1])));
    assert!(close(s.joints[1].at, [0.5, 0.0]));
}

#[test]
fn a_press_finds_the_body_under_it() {
    let s = Sketch::new("cp", &rows_of(&[CART, POLE]), |_| None).unwrap();
    assert_eq!(s.body_at([0.15, -0.05], 0.01), Some(0));
    assert_eq!(s.body_at([-0.05, 0.6], 0.01), Some(1));
    assert_eq!(s.body_at([0.6, 0.6], 0.01), None);
    // A body with no shape is pressed at its centre of mass.
    let mut v: Map<String, Value> = serde_json::from_str(POLE).unwrap();
    v.remove("shape");
    v.remove("width");
    let bare = Value::Object(v).to_string();
    let s = Sketch::new("cp", &rows_of(&[CART, &bare]), |_| None).unwrap();
    assert!(s.bodies[1].outline.is_empty());
    let c = s.bodies[1].centre;
    assert_eq!(s.body_at([c[0] + 0.005, c[1]], 0.01), Some(1));
}

#[test]
fn a_mechanism_that_does_not_build_has_no_sketch() {
    let bad = r#"{"name": "pole", "parent": "ground", "joint": "hinge", "kind": "revolute", "mass": 0.0}"#;
    assert!(Sketch::new("cp", &rows_of(&[bad]), |_| None).is_err());
}

#[test]
fn the_ground_is_beside_a_slider_s_track_and_under_a_pin() {
    let s = Sketch::new("cp", &rows_of(&[CART, POLE]), |_| None).unwrap();
    // Just under the track, along all of it: the track is fixed.
    let [a, b] = s.joints[0].ground.unwrap();
    let [ta, tb] = s.joints[0].track.unwrap();
    assert!(a[1] == b[1] && a[1] < 0.0 && a[1] > -0.05);
    assert!(a[0] == ta[0] && b[0] == tb[0]);
    assert!(s.joints[1].ground.is_none());
    assert!(s.bounds[1] < a[1]);
    let pin = r#"{"name": "arm", "parent": "ground", "joint": "pivot", "kind": "revolute", "mass": 1.0, "centre": [0.5, 0], "inertia": 0.1}"#;
    let s = Sketch::new("p", &rows_of(&[pin]), |_| None).unwrap();
    let [a, b] = s.joints[0].ground.unwrap();
    assert!(a[1] < 0.0 && a[0] < 0.0 && b[0] > 0.0);
}

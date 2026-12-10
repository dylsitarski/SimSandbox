//! Building a mechanism by drawing (ADR 0116 point 5): what each tool
//! writes into the rows, where the new row goes, reattaching by a pin,
//! removing, and the refusals. Each drawn mechanism builds and is drawn
//! where it was drawn.

use serde_json::{json, Map, Value};
use simsandbox_mech::drawing::{self, Draw, Join, Tool};
use simsandbox_mech::rows;
use simsandbox_mech::sketch::{Handle, Sketch};

const CART: &str = r#"{"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1.0, "shape": "box", "size": [0.4, 0.2]}"#;
const POLE: &str = r#"{"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute", "mass": 0.1, "centre": [0, 0.5], "inertia": 0.0083, "shape": "rod", "width": 0.04}"#;

fn maps(lines: &[&str]) -> Vec<Map<String, Value>> {
    lines
        .iter()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

fn sketch_of(rows: &[Map<String, Value>]) -> Sketch {
    if rows.is_empty() {
        return Sketch::empty(9.81);
    }
    let lines: Vec<String> = rows
        .iter()
        .map(|r| Value::Object(r.clone()).to_string())
        .collect();
    Sketch::new("m", &rows::read(&lines).unwrap(), |_| None).unwrap()
}

fn draw(tool: Tool, from: [f64; 2], to: [f64; 2], join: Join) -> Draw {
    Draw {
        tool,
        from,
        to,
        join,
        tolerance: 0.01,
    }
}

fn close(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

fn names(rows: &[Map<String, Value>]) -> Vec<&str> {
    rows.iter().map(|r| r["name"].as_str().unwrap()).collect()
}

#[test]
fn the_first_body_is_drawn_on_the_ground() {
    // An empty mechanism: a disc pinned at (1, 2), its rim through (1, 2.5).
    let mut rows = Vec::new();
    let d = sketch_of(&rows)
        .draw(
            &mut rows,
            &draw(Tool::Disc, [1.0, 2.0], [1.0, 2.5], Join::Pin),
        )
        .unwrap();
    assert_eq!(d.row, 0);
    let r = &rows[0];
    assert_eq!(
        (&r["name"], &r["parent"], &r["joint"], &r["kind"]),
        (
            &json!("disc1"),
            &json!("ground"),
            &json!("pin1"),
            &json!("revolute")
        )
    );
    assert_eq!((&r["at"], &r["radius"]), (&json!([1.0, 2.0]), &json!(0.5)));
    // A uniform disc of 1 kg: m r² / 2.
    assert_eq!(r["inertia"], json!(0.125));
    let s = sketch_of(&rows);
    assert!(close(s.bodies[0].centre, [1.0, 2.0]));
}

#[test]
fn a_rod_drawn_from_a_body_hangs_from_it_there() {
    // From the cart's right edge, down and to the right.
    let mut rows = maps(&[CART, POLE]);
    let s = sketch_of(&rows);
    let d = s
        .draw(
            &mut rows,
            &draw(Tool::Rod, [0.15, 0.05], [0.45, -0.35], Join::Pin),
        )
        .unwrap();
    // After the cart and the pole hanging from it.
    assert_eq!(d.row, 2);
    assert_eq!(names(&rows), ["cart", "pole", "rod1"]);
    let r = &rows[2];
    assert_eq!(
        (&r["parent"], &r["at"]),
        (&json!("cart"), &json!([0.15, 0.05]))
    );
    assert_eq!(r["end"], json!([0.3, -0.4]));
    // Its centre at its middle; drawn where it was drawn.
    assert_eq!(r["centre"], json!([0.15, -0.2]));
    let s = sketch_of(&rows);
    let tip = s.bodies[2].outline[1];
    assert!(
        (tip[0] - 0.45).abs() < 0.02 && (tip[1] + 0.35).abs() < 0.02,
        "{tip:?}"
    );
    // A second rod on the ground goes last; names count on.
    let d = s
        .draw(
            &mut rows,
            &draw(Tool::Rod, [2.0, 2.0], [2.0, 1.0], Join::Weld),
        )
        .unwrap();
    assert_eq!((d.row, rows[3]["name"].clone()), (3, json!("rod2")));
    assert_eq!(
        (&rows[3]["kind"], &rows[3]["joint"]),
        (&json!("fixed"), &json!("weld1"))
    );
}

#[test]
fn a_body_drawn_on_a_turned_body_keeps_its_drawn_direction() {
    // The pole leans 0.3 rad at the start; a box welded on it is drawn
    // level in the world, so its joint frame turns back by 0.3.
    let lean = r#"{"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute", "mass": 0.1, "centre": [0, 0.5], "inertia": 0.0083, "shape": "rod", "width": 0.04, "start": [0.3, 0]}"#;
    let mut rows = maps(&[CART, lean]);
    let s = sketch_of(&rows);
    let on = [-0.4 * 0.3f64.sin(), 0.4 * 0.3f64.cos()];
    s.draw(
        &mut rows,
        &draw(Tool::Box, on, [on[0] + 0.1, on[1] + 0.05], Join::Weld),
    )
    .unwrap();
    let r = &rows[2];
    assert_eq!((&r["parent"], &r["turn"]), (&json!("pole"), &json!(-0.3)));
    assert_eq!(r["size"], json!([0.2, 0.1]));
    let s = sketch_of(&rows);
    assert!(s.bodies[2].angle.abs() < 1e-4);
    assert!(close(
        s.bodies[2].centre.map(|v| (v * 1e3).round()),
        on.map(|v| (v * 1e3).round())
    ));
}

#[test]
fn a_track_then_a_body_on_it_makes_a_slider_with_stops_at_its_ends() {
    let mut rows = Vec::new();
    let track = [[-1.0, 1.0], [1.0, -1.0]];
    let s = sketch_of(&rows);
    s.draw(
        &mut rows,
        &draw(
            Tool::Box,
            [0.5, -0.4],
            [0.7, -0.4],
            Join::Slide { track: Some(track) },
        ),
    )
    .unwrap();
    let r = &rows[0];
    let h = (2.0f64).sqrt();
    assert_eq!(r["kind"], json!("prismatic"));
    // Its zero at the track's middle, along it, stops at its ends.
    assert!(r.get("at").is_none());
    assert_eq!(
        r["turn"],
        json!((-std::f64::consts::FRAC_PI_4 * 1e4).round() / 1e4)
    );
    assert_eq!(
        r["limits"],
        json!([-(h * 1e4).round() / 1e4, (h * 1e4).round() / 1e4])
    );
    // It starts where it was pressed, projected on the track.
    let start = r["start"][0].as_f64().unwrap();
    assert!((start - 0.9 / h).abs() < 1e-4, "{start}");
    // A slide without a track runs along x through the press, no stops.
    s.draw(
        &mut rows,
        &draw(
            Tool::Disc,
            [3.0, 0.0],
            [3.1, 0.0],
            Join::Slide { track: None },
        ),
    )
    .unwrap();
    assert!(rows[1].get("turn").is_none() && rows[1].get("limits").is_none());
    assert_eq!(rows[1]["joint"], json!("slide2"));
}

#[test]
fn drawings_that_are_not_bodies_are_refused() {
    let mut rows = maps(&[CART, POLE]);
    let s = sketch_of(&rows);
    let refused = |d: Draw, says: &str| {
        let mut r = rows.clone();
        let e = s.draw(&mut r, &d).unwrap_err();
        assert!(e.contains(says), "{e}");
    };
    refused(
        draw(Tool::Rod, [1.0, 1.0], [1.0, 1.0], Join::Pin),
        "far end",
    );
    refused(draw(Tool::Box, [1.0, 1.0], [1.5, 1.0], Join::Pin), "corner");
    refused(draw(Tool::Disc, [1.0, 1.0], [1.0, 1.0], Join::Pin), "rim");
    refused(
        draw(
            Tool::Box,
            [0.0, 0.0],
            [1.0, 1.0],
            Join::Slide {
                track: Some([[1.0, 1.0], [1.0, 1.0]]),
            },
        ),
        "track",
    );
    // A rod from the ground ending on the pole's pin would close a loop.
    refused(
        draw(Tool::Rod, [1.0, 1.0], [0.0, 0.0], Join::Pin),
        "closed loops",
    );
    s.draw(
        &mut rows,
        &draw(Tool::Rod, [1.0, 1.0], [0.5, 0.5], Join::Pin),
    )
    .unwrap();
}

#[test]
fn a_pin_dropped_on_another_body_reattaches_its_body() {
    // A rod on the ground; the pole's pin dropped on it.
    let rod = r#"{"name": "arm", "parent": "ground", "joint": "pivot", "kind": "revolute", "mass": 1.0, "at": [2, 0], "shape": "rod", "end": [1, 0], "centre": [0.5, 0]}"#;
    let mut rows = maps(&[CART, POLE, rod]);
    let s = sketch_of(&rows);
    let d = s
        .drag(&mut rows, Handle::Pin { row: 1 }, [2.5, 0.0])
        .unwrap();
    assert!(d.note.contains("hung pole from arm"), "{}", d.note);
    assert_eq!(d.params, ["hinge_at_x", "hinge_at_y", "hinge_turn"]);
    // Tree order kept: the pole now after its new parent.
    assert_eq!(names(&rows), ["cart", "arm", "pole"]);
    assert_eq!(
        (&rows[2]["parent"], &rows[2]["at"]),
        (&json!("arm"), &json!([0.5, 0.0]))
    );
    let s = sketch_of(&rows);
    assert!(close(s.joints[2].at, [2.5, 0.0]));
    // Dropped on its own body or on a body hanging from it, the pin only
    // moves: the cart's pin on the pole's middle stays the cart's.
    let mut rows = maps(&[CART, POLE]);
    let s = sketch_of(&rows);
    let d = s
        .drag(&mut rows, Handle::Pin { row: 0 }, [0.0, 0.5])
        .unwrap();
    assert!(d.note.contains("moved joint slider"), "{}", d.note);
    assert_eq!(rows[0]["parent"], json!("ground"));
}

#[test]
fn a_body_is_removed_with_its_children_or_they_hang_from_its_parent() {
    let tip = r#"{"name": "tip", "parent": "pole", "joint": "end", "kind": "fixed", "mass": 0.1, "at": [0, 1]}"#;
    let all = maps(&[CART, POLE, tip]);
    assert!(drawing::has_children(&all, 0) && !drawing::has_children(&all, 2));
    let mut rows = all.clone();
    let note = drawing::remove(&mut rows, 1, true).unwrap();
    assert_eq!(
        (names(&rows), note.as_str()),
        (vec!["cart"], "removed pole, tip")
    );
    let mut rows = all.clone();
    let note = drawing::remove(&mut rows, 1, false).unwrap();
    assert_eq!(names(&rows), ["cart", "tip"]);
    assert_eq!(rows[1]["parent"], json!("cart"));
    assert!(note.contains("hangs from cart"), "{note}");
    assert!(drawing::remove(&mut rows, 5, false).is_err());
}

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

mod handles {
    use super::*;
    use simsandbox_mech::sketch::{Handle, Part};

    fn maps(lines: &[&str]) -> Vec<Map<String, Value>> {
        lines
            .iter()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    fn cart_pole() -> (Sketch, Vec<Map<String, Value>>) {
        let s = Sketch::new("cp", &rows_of(&[CART, POLE]), |_| None).unwrap();
        (s, maps(&[CART, POLE]))
    }

    fn pair(v: &Value) -> [f64; 2] {
        [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()]
    }

    #[test]
    fn each_shape_and_joint_offers_its_handles() {
        let (s, _) = cart_pole();
        let kinds: Vec<Handle> = s.handles.iter().map(|h| h.handle).collect();
        assert!(kinds.contains(&Handle::Pin { row: 0 }));
        assert!(kinds.contains(&Handle::Pin { row: 1 }));
        assert!(kinds.contains(&Handle::Track { row: 0 }));
        assert!(kinds.contains(&Handle::End { row: 1 }));
        for c in 0..4 {
            assert!(kinds.contains(&Handle::Corner { row: 0, corner: c }));
        }
        // The rod's end handle at its tip.
        let end = s
            .handles
            .iter()
            .find(|h| h.handle == Handle::End { row: 1 })
            .unwrap();
        let (s1, c1) = 0.1f64.sin_cos();
        assert!(close(end.at, [-s1, c1]));
        // A press grabs the nearest handle of the selected part, else the
        // body under it: a body's shape, a joint's pin (ADR 0119).
        assert_eq!(
            s.grab([-s1, c1 + 0.01], 0.02, Some(Part::Body(1))),
            Some(Handle::End { row: 1 })
        );
        assert_eq!(
            s.grab([0.0, 0.0], 0.02, Some(Part::Joint(1))),
            Some(Handle::Pin { row: 1 })
        );
        assert_eq!(
            s.grab([0.0, 0.0], 0.02, Some(Part::Joint(0))),
            Some(Handle::Pin { row: 0 })
        );
        // The body selected: its joint's pin is not grabbed.
        assert!(!matches!(
            s.grab([0.0, 0.0], 0.02, Some(Part::Body(1))),
            Some(Handle::Pin { .. })
        ));
        // The joint selected: the body's end is not grabbed.
        assert_ne!(
            s.grab([-s1, c1 + 0.01], 0.02, Some(Part::Joint(1))),
            Some(Handle::End { row: 1 })
        );
        // A press on a pin selects the joint; on the shape, the body; a
        // child's pin over its parent's.
        assert_eq!(s.part_at([0.0, 0.0], 0.02), Some(Part::Joint(1)));
        assert_eq!(s.part_at([-s1 / 2.0, c1 / 2.0], 0.02), Some(Part::Body(1)));
        assert_eq!(s.part_at([0.9, 0.9], 0.02), None);
        assert_eq!(
            s.grab([-s1, c1 - 0.01], 0.02, Some(Part::Body(0))),
            Some(Handle::Body {
                row: 1,
                from: [-s1, c1 - 0.01]
            })
        );
        assert_eq!(
            s.grab([0.1, -0.05], 0.02, None),
            Some(Handle::Body {
                row: 0,
                from: [0.1, -0.05]
            })
        );
        assert_eq!(s.grab([0.9, 0.9], 0.02, Some(Part::Body(1))), None);
        // As JSON, each handle names itself.
        let v = serde_json::to_value(s.handles[0]).unwrap();
        assert_eq!(v["handle"], "pin");
        assert!(v["at"].is_array());
    }

    #[test]
    fn a_drag_writes_the_column_it_changes() {
        let (s, rows) = cart_pole();
        let (s1, c1) = 0.1f64.sin_cos();
        let drag = |h: Handle, to: [f64; 2]| {
            let mut r = rows.clone();
            let d = s.drag(&mut r, h, to).unwrap();
            (r, d)
        };
        // The hinge moved on the cart (the cart's frame is the world's).
        let (r, d) = drag(Handle::Pin { row: 1 }, [0.1, 0.05]);
        assert_eq!(pair(&r[1]["at"]), [0.1, 0.05]);
        assert_eq!(d.params, ["hinge_at_x", "hinge_at_y"]);
        // The rod's end, in the pole's frame (turned by 0.1).
        let (r, d) = drag(Handle::End { row: 1 }, [-1.2 * s1, 1.2 * c1]);
        assert_eq!(pair(&r[1]["end"]), [0.0, 1.2]);
        assert_eq!(d.params, ["pole_end_x", "pole_end_y"]);
        // The box's corner: its size about its centre.
        let (r, _) = drag(Handle::Corner { row: 0, corner: 2 }, [0.3, 0.2]);
        assert_eq!(pair(&r[0]["size"]), [0.6, 0.4]);
        // The track turned to 40°.
        let a = 40f64.to_radians();
        let (r, d) = drag(Handle::Track { row: 0 }, [a.cos(), a.sin()]);
        assert_eq!(r[0]["turn"].as_f64().unwrap(), 0.6981);
        assert_eq!(d.params, ["slider_turn"]);
        // The pole turned 0.2 further about its pin; its rate kept.
        let c = s.bodies[1].centre;
        let (sn, cs) = 0.2f64.sin_cos();
        let to = [cs * c[0] - sn * c[1], sn * c[0] + cs * c[1]];
        let (r, d) = drag(Handle::Body { row: 1, from: c }, to);
        assert_eq!(pair(&r[1]["start"]), [0.3, 0.0]);
        assert_eq!(d.params, ["hinge_angle0"]);
        // The cart slid 0.3 along its track (the drag across it ignored).
        let (r, d) = drag(
            Handle::Body {
                row: 0,
                from: [0.1, 0.0],
            },
            [0.4, 0.1],
        );
        assert_eq!(pair(&r[0]["start"]), [0.3, 0.0]);
        assert_eq!(d.params, ["slider_position0"]);
        // What was dragged draws where it was dragged to.
        let moved = Sketch::new(
            "cp",
            &rows::read(
                &r.iter()
                    .map(|m| Value::Object(m.clone()).to_string())
                    .collect::<Vec<_>>(),
            )
            .unwrap(),
            |_| None,
        )
        .unwrap();
        assert!(close(moved.bodies[0].origin, [0.3, 0.0]));
    }

    #[test]
    fn a_disc_s_rim_sets_its_radius_and_a_weld_does_not_move() {
        let wheel = r#"{"name": "wheel", "parent": "ground", "joint": "axle", "kind": "revolute", "mass": 1.0, "inertia": 0.1, "shape": "disc", "radius": 0.2}"#;
        let tag = r#"{"name": "tag", "parent": "wheel", "joint": "weld", "kind": "fixed", "mass": 0.1, "at": [0.2, 0], "shape": "box", "size": [0.05, 0.05]}"#;
        let s = Sketch::new("w", &rows_of(&[wheel, tag]), |_| None).unwrap();
        let rim = s
            .handles
            .iter()
            .find(|h| h.handle == Handle::Rim { row: 0 })
            .unwrap();
        assert!(close(rim.at, [0.2, 0.0]));
        let mut r = maps(&[wheel, tag]);
        let d = s.drag(&mut r, Handle::Rim { row: 0 }, [0.0, 0.35]).unwrap();
        assert_eq!(r[0]["radius"].as_f64(), Some(0.35));
        assert_eq!(d.params, ["wheel_radius"]);
        // The welded tag is grabbed by its corners, never as a body.
        assert!(s
            .grab([0.2, 0.0], 0.001, Some(Part::Joint(1)))
            .is_some_and(|h| !matches!(h, Handle::Body { .. })));
        assert_eq!(s.grab([0.21, 0.01], 0.001, None), None);
        let e = s
            .drag(
                &mut r,
                Handle::Body {
                    row: 1,
                    from: [0.2, 0.0],
                },
                [0.3, 0.0],
            )
            .unwrap_err();
        assert!(e.contains("welded"), "{e}");
    }

    #[test]
    fn a_snap_lands_on_a_point_near_or_on_the_grid() {
        let (s, _) = cart_pole();
        let end = Handle::End { row: 1 };
        // Near the cart's corner: onto it.
        assert_eq!(s.snap([0.205, 0.103], end, 0.1, 0.02), [0.2, 0.1]);
        // Elsewhere: onto the grid.
        let g = s.snap([0.43, 0.77], end, 0.1, 0.02);
        assert!(close(g, [0.4, 0.8]), "{g:?}");
        // Never onto itself.
        let own = s.handles.iter().find(|h| h.handle == end).unwrap().at;
        let q = [own[0] + 0.004, own[1]];
        assert_ne!(s.snap(q, end, 0.0, 0.02), own);
    }
}

/// A joint's stops (ADR 0117): drawn where they hold, and dragged.
mod stops {
    use super::*;
    use simsandbox_mech::sketch::Handle;

    const STOPPED: &str = r#"{"name": "cart", "parent": "ground", "joint": "slider", "kind": "prismatic", "mass": 1.0, "shape": "box", "size": [0.4, 0.2], "turn": 0.3, "limits": [-2.0, 1.5]}"#;
    const HINGED: &str = r#"{"name": "pole", "parent": "cart", "joint": "hinge", "kind": "revolute", "mass": 0.1, "centre": [0, 0.5], "inertia": 0.0083, "start": [0.1, 0], "shape": "rod", "width": 0.04, "limits": [null, 0.5]}"#;

    fn sketch() -> (Sketch, Vec<Map<String, Value>>) {
        let s = Sketch::new("cp", &rows_of(&[STOPPED, HINGED]), |_| None).unwrap();
        let maps = [STOPPED, HINGED]
            .iter()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        (s, maps)
    }

    #[test]
    fn a_slider_s_track_runs_between_its_stops() {
        let (s, _) = sketch();
        let j = &s.joints[0];
        let (sn, cs) = 0.3f64.sin_cos();
        let along = |d: f64| [cs * d, sn * d];
        assert_eq!(j.stops.len(), 2);
        let (lo, hi) = (&j.stops[0], &j.stops[1]);
        assert!(!lo.upper && lo.value == -2.0 && hi.upper && hi.value == 1.5);
        // Each bar's foot on the track where the cart's origin stops.
        assert!(close(lo.mark[0], along(-2.0)) && close(hi.mark[0], along(1.5)));
        let [a, b] = j.track.unwrap();
        assert!(close(a, along(-2.0)) && close(b, along(1.5)));
        // The bar runs across the track.
        let d = [hi.mark[1][0] - hi.mark[0][0], hi.mark[1][1] - hi.mark[0][1]];
        assert!((d[0] * cs + d[1] * sn).abs() < 1e-12 && d[0].hypot(d[1]) > 0.0);
        // A value for a stop's parameter moves it.
        let s = Sketch::new("cp", &rows_of(&[STOPPED, HINGED]), |n| {
            (n == "slider_upper").then_some(1.0)
        })
        .unwrap();
        assert_eq!(s.joints[0].stops[1].value, 1.0);
    }

    #[test]
    fn a_hinge_s_stop_is_a_ray_along_the_angle_it_holds() {
        let (s, _) = sketch();
        let j = &s.joints[1];
        assert_eq!(j.stops.len(), 1);
        let st = &j.stops[0];
        assert!(st.upper && st.value == 0.5);
        // The cart is turned 0.3 with its track; the pole's angle at the
        // stop is 0.3 + 0.5 in the world.
        let d = [st.mark[1][0] - st.mark[0][0], st.mark[1][1] - st.mark[0][1]];
        assert!(close(st.mark[0], j.at));
        assert!((d[1].atan2(d[0]) - 0.8).abs() < 1e-12);
    }

    #[test]
    fn dragging_a_stop_writes_its_limit() {
        let (s, mut rows) = sketch();
        let kinds: Vec<Handle> = s.handles.iter().map(|h| h.handle).collect();
        for h in [
            Handle::Lower { row: 0 },
            Handle::Upper { row: 0 },
            Handle::Upper { row: 1 },
        ] {
            assert!(kinds.contains(&h), "{h:?}");
        }
        assert!(!kinds.contains(&Handle::Lower { row: 1 }));
        // The slider's upper stop, dragged along its track (and off it).
        let (sn, cs) = 0.3f64.sin_cos();
        let to = [cs * 1.0 - sn * 0.2, sn * 1.0 + cs * 0.2];
        let d = s.drag(&mut rows, Handle::Upper { row: 0 }, to).unwrap();
        assert_eq!(d.params, ["slider_upper"]);
        assert_eq!(rows[0]["limits"], serde_json::json!([-2.0, 1.0]));
        // The hinge's, to 0.3 rad from the cart's axis; its lower stays
        // unset.
        let a = 0.3f64 + 0.3;
        let at = s.joints[1].at;
        let to = [at[0] + a.cos(), at[1] + a.sin()];
        s.drag(&mut rows, Handle::Upper { row: 1 }, to).unwrap();
        assert_eq!(rows[1]["limits"], serde_json::json!([null, 0.3]));
        // A stop may not pass the start (0.1) or its other stop.
        let to = [at[0] + 0.3f64.cos(), at[1] + 0.3f64.sin()];
        assert!(s.drag(&mut rows, Handle::Upper { row: 1 }, to).is_err());
        assert!(s
            .drag(&mut rows, Handle::Lower { row: 0 }, [cs * 2.0, sn * 2.0])
            .is_err());
    }

    #[test]
    fn a_body_dragged_past_a_stop_starts_on_it() {
        let (s, mut rows) = sketch();
        let (sn, cs) = 0.3f64.sin_cos();
        s.drag(
            &mut rows,
            Handle::Body {
                row: 0,
                from: [0.0, 0.0],
            },
            [cs * 3.0, sn * 3.0],
        )
        .unwrap();
        assert_eq!(rows[0]["start"], serde_json::json!([1.5, 0.0]));
    }
}

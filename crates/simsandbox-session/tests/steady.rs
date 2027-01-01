//! Steady states (ADR 0127 point 4) in whole models: the example's plot
//! against a parameter, a slow part beside a fast one at rest, labels, a
//! run started again from where it is, and a method changed to it.

use serde_json::json;
use simsandbox_session::examples::{registry, EXAMPLES};
use simsandbox_session::session::Session;

fn load(text: &str) -> Session {
    Session::load("m", text, &registry()).unwrap()
}

fn output(s: &Session, block: &str, port: &str) -> f64 {
    let all = s.outputs_of(block);
    all.iter().find(|o| o.0 == port).unwrap().1
}

/// The cubic r + x - x^3 = 0: its largest root, and by symmetry its
/// smallest, in closed form.
fn largest(r: f64) -> f64 {
    let fold = 2.0 / 27f64.sqrt();
    let a = if r <= fold {
        ((r / fold).acos() / 3.0).cos()
    } else {
        ((r / fold).acosh() / 3.0).cosh()
    };
    2.0 / 3f64.sqrt() * a
}

#[test]
fn the_examples_branches_are_the_cubics_roots_up_to_their_folds() {
    let e = EXAMPLES.iter().find(|e| e.name.contains("rests")).unwrap();
    let l = simsandbox_file::load(e.text, &registry()).unwrap();
    let s = simsandbox_core::sim::Simulator::new(l.model, 0.0).unwrap();
    let of = |p: &str| s.output(l.ids["curve"], p).unwrap();
    let (r, above, below) = (of("r"), of("above_x"), of("below_x"));
    assert_eq!(r.len(), 401);
    let fold = 2.0 / 27f64.sqrt();
    for k in 0..r.len() {
        let up = if r[k] > -fold {
            largest(r[k])
        } else {
            -largest(-r[k])
        };
        let down = if r[k] < fold {
            -largest(-r[k])
        } else {
            largest(r[k])
        };
        assert!((above[k] - up).abs() < 1e-9, "{}: {} {up}", r[k], above[k]);
        assert!(
            (below[k] - down).abs() < 1e-9,
            "{}: {} {down}",
            r[k],
            below[k]
        );
    }
}

fn slow_and_fast(more: serde_json::Value) -> String {
    let mut fast = json!({"name": "fast", "type": "eq.equations",
        "equations": ["input s", "state x = 1", "dx/dt = 1000*(1 - x*(1 + s))"]});
    fast["method"] = more;
    json!({"format": 1, "run": {"dt": 0.01}, "blocks": [
        {"name": "slow", "type": "eq.equations",
         "equations": ["input x", "state s = 2", "ds/dt = -x"]}, fast],
        "connections": [{"from": "slow.s", "to": "fast.s"}, {"from": "fast.x", "to": "slow.x"}]})
    .to_string()
}

/// s + s^2/2 falls by t where the fast part is at rest at each instant.
#[test]
fn a_fast_part_at_rest_beside_a_slow_one() {
    let mut s = load(&slow_and_fast(json!({"name": "steady"})));
    let l = s.labels().unwrap();
    assert_eq!(format!("{:?}", l.labels.speed), "Responsive");
    assert_eq!(l.speed[0].block, "fast");
    for _ in 0..200 {
        s.step().unwrap();
    }
    let want = (1.0 + 2.0 * (4.0 - 2.0f64)).sqrt() - 1.0;
    assert!((output(&s, "slow", "s") - want).abs() < 1e-9);
    // From now: the search's start with the state.
    let x = output(&s, "fast", "x");
    let notes = s.start_from_now().unwrap();
    assert!(notes.iter().any(|n| n.contains("x0 = 0.44")), "{notes:?}");
    assert!((output(&s, "fast", "x") - x).abs() < 1e-12);
}

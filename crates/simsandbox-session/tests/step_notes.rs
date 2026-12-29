//! The step-size warning (ADR 0060): given where an explicit method blows
//! up on a grid whose stability limit is known, and not where it is stable.

use serde_json::{json, Value};
use simsandbox_session::examples::registry;
use simsandbox_session::run::run;
use simsandbox_session::Session;

/// Heat in a closed ring of 50 cells 0.02 m long: the fastest mode of the
/// discretised equation (neighbours of opposite sign) decays at `4 a / dx²`.
const A: f64 = 0.01;

fn fastest() -> f64 {
    4.0 * A / (0.02 * 0.02)
}

fn rod(method: Value, dt: f64) -> String {
    json!({
        "format": 1, "run": {"dt": dt, "t_end": 400.0 * dt},
        "blocks": [{"name": "rod", "type": "eq.equations", "method": method, "equations": [
            "grid x [m] = 0 .. 1, 50", format!("param a [m^2/s] = {A}"),
            "param w [m] = 0.03", "param mid [m] = 0.5", "state u[x] = exp(-((x - mid)/w)^2)",
            "edge u: x periodic", "du/dt = a*lap(u)"]}]
    })
    .to_string()
}

fn notes(text: &str) -> Vec<String> {
    let s = Session::load("rod", text, &registry()).unwrap();
    let w = s.warnings.iter();
    w.filter(|w| w.contains("step is too long"))
        .cloned()
        .collect()
}

/// The largest value the run ends with.
fn end(text: &str) -> f64 {
    let r = run(text, &registry(), None, None).unwrap();
    let last = r.outputs[0].values.iter().rev().take(50);
    last.fold(0.0, |m, v| {
        if v.is_finite() {
            v.abs().max(m)
        } else {
            f64::INFINITY
        }
    })
}

#[test]
fn the_warning_is_given_where_an_explicit_method_blows_up() {
    for (method, limit) in [
        (json!({"name": "euler", "substeps": 1}), 2.0),
        (json!({"name": "rk4", "substeps": 1}), 2.785_293_563),
        (json!({"name": "rk4", "substeps": 4}), 4.0 * 2.785_293_563),
    ] {
        let stable = rod(method.clone(), 0.97 * limit / fastest());
        assert_eq!(notes(&stable), Vec::<String>::new(), "{method}");
        assert!(end(&stable) <= 1.0, "{method} is stable");
        let unstable = rod(method.clone(), 1.08 * limit / fastest());
        assert!(end(&unstable) > 1e3, "{method} blows up");
        let n = notes(&unstable);
        assert_eq!(n.len(), 1, "{method}: {n:?}");
        assert!(
            n[0].starts_with("rod: ") && n[0].contains("'trbdf2'"),
            "{n:?}"
        );
    }
    // The method it suggests runs the same step, and has nothing to say.
    let implicit = rod(json!({"name": "trbdf2"}), 1.08 * 2.785 / fastest());
    assert_eq!(notes(&implicit), Vec::<String>::new());
    assert!(end(&implicit) <= 1.0);
}

/// Headless runs say it too, with the step they were given, and blocks
/// solved together are one system.
#[test]
fn a_run_says_it_with_its_own_step_and_groups_are_one_system() {
    let limit = 2.785_293_563 / fastest();
    let mut v: Value =
        serde_json::from_str(&rod(json!({"name": "rk4", "substeps": 1}), 0.5 * limit)).unwrap();
    v["blocks"].as_array_mut().unwrap().push(json!({
        "name": "sink", "type": "eq.equations", "method": {"name": "rk4", "substeps": 1},
        "equations": ["input h", "state q = 0", "dq/dt = h - q"]}));
    v["blocks"][0]["equations"]
        .as_array_mut()
        .unwrap()
        .push(json!("level = mean(u)"));
    v["connections"] = json!([{"from": "rod.level", "to": "sink.h"}]);
    let text = v.to_string();
    let notes = |dt: Option<f64>| {
        let end = Some(3.0 * limit);
        run(&text, &registry(), end, dt).unwrap().notes
    };
    assert_eq!(notes(None), Vec::<String>::new());
    let n = notes(Some(1.1 * limit));
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(n[0].starts_with("rod, sink: the step is too long"), "{n:?}");
}

/// No built-in example is stepped too far.
#[test]
fn no_example_is_warned_about() {
    for e in simsandbox_session::examples::EXAMPLES {
        let folder = e.folder();
        let s = Session::load_in(e.name, e.text, &registry(), folder.as_deref()).unwrap();
        let bad: Vec<_> = s
            .warnings
            .iter()
            .filter(|w| w.contains("step is too long"))
            .collect();
        assert!(bad.is_empty(), "{}: {bad:?}", e.name);
    }
}

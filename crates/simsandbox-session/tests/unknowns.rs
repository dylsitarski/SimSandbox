//! Unknowns (ADR 0127) in whole models: in a study each point searches
//! afresh, a run is started again from where it is, one written and read
//! back goes on with the same bits, and the equation sheet names them.

use serde_json::json;
use simsandbox_session::definition::definition;
use simsandbox_session::examples::{registry, EXAMPLES};
use simsandbox_session::session::Session;

fn load(text: &str) -> Session {
    Session::load("m", text, &registry()).unwrap()
}

fn output(s: &Session, block: &str, port: &str) -> f64 {
    let all = s.outputs_of(block);
    all.iter().find(|o| o.0 == port).unwrap().1
}

/// x^3 - x = h swept over h: each point starts from x0 = 1, so a point
/// does not depend on those before it, and h = 0 gives 1 whichever way.
#[test]
fn each_point_of_a_study_searches_from_the_same_start() {
    let sweep = |hs: [f64; 5]| {
        let text = json!({
            "format": 1,
            "models": {"root": {"blocks": [{"name": "r", "type": "eq.equations",
                "equations": ["param h = 0", "unknown x = 1", "x^3 - x = h"]}]}},
            "blocks": [{"name": "all", "type": "study", "model": "root",
                "sample": {"design": "list",
                    "params": [{"param": "r.h"}], "values": hs.map(|h| [h]),
                    "reduce": {"x": "final(r.x)"}}}]
        });
        let l = simsandbox_file::load(&text.to_string(), &registry()).unwrap();
        let s = simsandbox_core::sim::Simulator::new(l.model, 0.0).unwrap();
        s.output(l.ids["all"], "x").unwrap().to_vec()
    };
    let (up, mut down) = (
        sweep([-3.0, -1.5, 0.0, 1.5, 3.0]),
        sweep([3.0, 1.5, 0.0, -1.5, -3.0]),
    );
    down.reverse();
    assert_eq!(up, down);
    assert_eq!(up[2], 1.0);
    for (k, x) in up.iter().enumerate() {
        let h = -3.0 + 1.5 * k as f64;
        assert!((x.powi(3) - x - h).abs() < 1e-12, "{x} at {h}");
    }
}

#[test]
fn a_run_starts_again_from_the_solution_it_has() {
    // From x0 = -1 the other root of x^2 = 4; once started from now, its
    // own number.
    let text = json!({"format": 1, "run": {"dt": 0.1}, "blocks": [
        {"name": "a", "type": "eq.equations",
         "equations": ["state s = 4", "unknown x = -1", "x^2 = s", "ds/dt = 1"]}]});
    let mut s = load(&text.to_string());
    for _ in 0..10 {
        s.step().unwrap();
    }
    let x = output(&s, "a", "x");
    assert!((x + 5.0f64.sqrt()).abs() < 1e-9);
    let notes = s.start_from_now().unwrap();
    assert!(notes.iter().any(|n| n.contains("x0 = -2.23")), "{notes:?}");
    assert!((output(&s, "a", "x") - x).abs() < 1e-12);
}

#[test]
fn the_sheet_tells_an_equation_from_a_definition() {
    let e = EXAMPLES.iter().find(|e| e.name.contains("Kepler")).unwrap();
    let mut s = Session::load(e.name, e.text, &registry()).unwrap();
    s.step().unwrap();
    let d = definition(&s, "comet").unwrap();
    let lines = d["lines"].as_array().unwrap();
    let unknown = lines.iter().find(|l| l["what"] == "unknown").unwrap();
    assert_eq!(
        (unknown["name"].as_str(), unknown["unit"].as_str()),
        (Some("E"), Some(""))
    );
    assert!(unknown["value"].as_f64().unwrap() > 0.0);
    let what: Vec<&str> = lines
        .iter()
        .filter(|l| l["text"].as_str().unwrap().starts_with("M ="))
        .map(|l| l["what"].as_str().unwrap())
        .collect();
    assert_eq!(what, ["defined", "equation"]);
}

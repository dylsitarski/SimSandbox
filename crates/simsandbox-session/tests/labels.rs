//! Labels where results are read (ADR 0121): what sets each limit, and
//! the wires held over each step (ADR 0002).

use simsandbox_session::diagram::Diagram;
use simsandbox_session::examples::{registry, EXAMPLES};
use simsandbox_session::{labels, Session};

fn eq(name: &str, method: &str, lines: &[&str]) -> serde_json::Value {
    let mut b = serde_json::json!({"name": name, "type": "eq.equations", "equations": lines});
    if !method.is_empty() {
        b["method"] = serde_json::json!({"name": method});
    }
    b
}

fn model(blocks: Vec<serde_json::Value>, wires: &[(&str, &str)], more: &str) -> String {
    let mut m = serde_json::json!({"format": 1, "blocks": blocks});
    m["connections"] = wires
        .iter()
        .map(|(a, b)| serde_json::json!({"from": a, "to": b}))
        .collect();
    let more: serde_json::Value = serde_json::from_str(more).unwrap();
    for (k, v) in more.as_object().unwrap() {
        m[k] = v.clone();
    }
    m.to_string()
}

fn load(text: &str) -> Session {
    Session::load("test", text, &registry()).unwrap()
}

fn held(s: &Session) -> Vec<String> {
    let l = s.labels().unwrap();
    let mut v: Vec<String> = l
        .held
        .iter()
        .map(|w| format!("{}>{}", w.from, w.to))
        .collect();
    v.sort();
    v
}

#[test]
fn the_blocks_that_set_a_limit_are_named() {
    let decay = ["dx/dt = -x", "state x = 1"];
    let two = [eq("rough", "euler", &decay), eq("fine", "rk4", &decay)];
    let s = load(&model(two.to_vec(), &[], "{}"));
    let l = s.labels().unwrap();
    assert_eq!(labels::line(&l), "RealTime · Qualitative: rough");
    let v = labels::json(&l);
    assert_eq!(v["accuracy"], "Qualitative");
    assert_eq!(v["set_by"]["accuracy"][0]["block"], "rough");
    assert_eq!(v["set_by"]["accuracy"].as_array().unwrap().len(), 1);
    // Nothing limits a real-time model's speed.
    assert!(v["set_by"]["speed"].as_array().unwrap().is_empty());
    assert!(labels::help(&l).contains("set by rough ("));
    // At the best a method may declare, no block is named.
    let s = load(&model(vec![two[1].clone()], &[], "{}"));
    assert_eq!(
        labels::line(&s.labels().unwrap()),
        "RealTime · Quantitative"
    );
    // The slowest, too; many are counted.
    let slow: Vec<_> = ["a", "b", "c", "d"]
        .iter()
        .map(|n| eq(n, "dopri5", &decay))
        .collect();
    let l = load(&model(slow, &[], "{}")).labels().unwrap();
    assert_eq!(
        labels::line(&l),
        "Responsive: a, b and 2 more · Quantitative"
    );
    assert!(labels::help(&l).contains("d ("));
}

#[test]
fn wires_are_held_where_a_value_changes_within_the_step_of_a_part_apart() {
    let blocks = vec![
        serde_json::json!({"name": "knob", "type": "input.value"}),
        eq("a", "rk4", &["dx/dt = u - x", "input u", "state x = 1"]),
        eq("twice", "", &["y = 2*x", "input x"]),
        eq("b", "rk4", &["dz/dt = v - z", "input v", "state z = 0"]),
        eq("clock", "", &["s = sin(t)"]),
        eq("c", "rk4", &["dw/dt = s - w", "input s", "state w = 0"]),
    ];
    let wires = [
        ("knob.y", "a.u"),
        ("a.x", "twice.x"),
        ("twice.y", "b.v"),
        ("clock.s", "c.s"),
    ];
    // Solved together: exact inside, nothing held.
    assert_eq!(
        held(&load(&model(blocks.clone(), &wires, "{}"))),
        Vec::<String>::new()
    );
    // Apart: not from the input, set between steps, nor into the formula,
    // computed at the instant; but from the formula, which follows `a`.
    let s = load(&model(blocks, &wires, r#"{"fusion": "off"}"#));
    assert_eq!(held(&s), ["clock.s>c.s", "twice.y>b.v"]);
    assert!(labels::line(&s.labels().unwrap()).ends_with(" · 2 held wires"));
}

#[test]
fn of_the_examples_only_the_agents_wires_are_held() {
    for e in EXAMPLES {
        let s = Session::load_in(e.name, e.text, &registry(), e.folder().as_deref()).unwrap();
        let expected: &[&str] = if e.name.starts_with("Sheep") {
            &["grass.grass>sheep.grass", "sheep.grazing>grass.grazing"]
        } else {
            &[]
        };
        assert_eq!(held(&s), expected, "{}", e.name);
        let d = {
            let mut d = Diagram::new(&s.file, &registry());
            d.mark_held(&s.file, e.folder().as_deref(), &s.labels().unwrap().held);
            d
        };
        let marked = d.wires.iter().filter(|w| d.is_held(w)).count();
        assert_eq!(marked, expected.len(), "{}", e.name);
    }
}

#[test]
fn wires_between_used_models_are_marked_by_the_blocks_they_join() {
    let e = EXAMPLES
        .iter()
        .find(|e| e.name.starts_with("Platoon"))
        .unwrap();
    let mut v: serde_json::Value = serde_json::from_str(e.text).unwrap();
    v["fusion"] = "off".into();
    let s = load(&v.to_string());
    let held = s.labels().unwrap().held;
    let mut d = Diagram::new(&s.file, &registry());
    d.mark_held(&s.file, None, &held);
    // The wire into car2 joins car1/car to car2/control.
    let into: Vec<&str> = d.held.iter().map(String::as_str).collect();
    assert!(into.contains(&"car2/lead"), "{into:?}");
    // Expanded in place, the same wires by their inner ends.
    d.expand(&s.file, &registry(), &["car2".to_string()]);
    d.mark_held(&s.file, None, &held);
    assert!(
        d.held.iter().any(|k| k.starts_with("car2/control.")),
        "{:?}",
        d.held
    );
}

#[test]
fn exports_carry_the_labels() {
    let v = serde_json::json!({"probes": [{"name": "p", "record": ["rough.x"], "to": "out.csv"}]});
    let more = serde_json::json!({"controls": v, "run": {"dt": 0.1, "t_end": 1.0}}).to_string();
    let text = model(
        vec![eq("rough", "euler", &["dx/dt = -x", "state x = 1"])],
        &[],
        &more,
    );
    let dir = std::env::temp_dir().join(format!("simsandbox-labels-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // Headless and from the app, beside the probe's file.
    let r = simsandbox_session::run::run_probes(
        &text,
        &registry(),
        None,
        None,
        Vec::new(),
        &[],
        Some(&dir),
        None,
    )
    .unwrap();
    let beside = dir.join("out.labels.json");
    let (written, _) = r.write_files(&dir).unwrap();
    assert_eq!(written, [dir.join("out.csv"), beside.clone()]);
    let read = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(&beside).unwrap()).unwrap()
    };
    assert_eq!(read()["accuracy"], "Qualitative");
    assert_eq!(read()["file"], "out.csv");
    assert_eq!(read()["set_by"]["accuracy"][0]["block"], "rough");
    std::fs::remove_file(&beside).unwrap();
    let mut s = load(&text);
    s.run_until(1.0).unwrap();
    let (written, _) = s.write_probe_files(&dir).unwrap();
    assert!(written.contains(&beside), "{written:?}");
    assert_eq!(read()["accuracy"], "Qualitative");
    std::fs::remove_dir_all(&dir).unwrap();
}

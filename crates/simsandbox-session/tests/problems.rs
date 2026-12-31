//! Every problem of a model that does not work, at its place (ADR 0125).

use serde_json::{json, Value};
use simsandbox_file::ModelFile;
use simsandbox_session::examples::registry;
use simsandbox_session::problems::{problems, At, Problem};

fn found(model: Value) -> Vec<Problem> {
    let file = ModelFile::as_written(&model.to_string()).unwrap();
    problems(&file, &registry(), None)
}

fn paths(p: &[Problem]) -> Vec<&str> {
    p.iter().map(|p| p.path.as_str()).collect()
}

fn block(name: &str, equations: &[&str]) -> Value {
    json!({"name": name, "type": "eq.equations", "equations": equations})
}

/// `a.x -> b.u`, `b.y -> c.w`, each block edited by `with`.
fn chain(a: &[&str], b: &[&str], c: &[&str]) -> Value {
    json!({"format": 1, "blocks": [block("a", a), block("b", b), block("c", c)],
        "connections": [{"from": "a.x", "to": "b.u"}, {"from": "b.y", "to": "c.w"}]})
}

const A: &[&str] = &["dx/dt = -x"];
const B: &[&str] = &["input u", "y = 2*u"];
const C: &[&str] = &["input w", "dz/dt = w - z"];

#[test]
fn every_problem_is_found_and_nothing_that_only_follows() {
    assert_eq!(found(chain(A, B, C)), []);
    // An output renamed: the wire from it, not the input it fed.
    let p = found(chain(&["dq/dt = -q"], B, C));
    assert_eq!(paths(&p), ["connections[0]"]);
    assert_eq!(p[0].place(), "a.x -> b.u");
    // With an input added, a mistake elsewhere: each once.
    let p = found(chain(
        &["dq/dt = -q"],
        &["input u", "input v", "y = 2*u + v"],
        &["input w", "dz/dt = = w"],
    ));
    assert_eq!(
        paths(&p),
        ["blocks[2].equations", "connections[0]", "blocks[1]"]
    );
    assert_eq!(
        p[2].at,
        At::Block {
            name: "b".into(),
            item: Some("v".into())
        }
    );
    // A block that cannot be built hides only what is wired to it.
    let p = found(chain(
        &["dx/dt = = 1"],
        B,
        &["input w", "input k", "dz/dt = w - z"],
    ));
    assert_eq!(paths(&p), ["blocks[0].equations", "blocks[2]"]);
    // Nor does it hide that the other end of its wires is gone.
    let p = found(chain(
        &["dq/dt = -q"],
        &["input u", "y = 2*u +"],
        &["dz/dt = -z"],
    ));
    assert_eq!(
        paths(&p),
        ["blocks[1].equations", "connections[0]", "connections[1]"]
    );
}

#[test]
fn values_and_wires_of_one_block_are_all_looked_at() {
    let mut m = chain(A, B, C);
    m["blocks"][1]["params"] = json!({"k": "nope", "j": 1});
    m["blocks"][1]["equations"] = json!(["input u [m]", "param k = 1", "y = k*u"]);
    let p = found(m);
    assert_eq!(p.len(), 4, "{p:#?}");
    assert!(paths(&p).contains(&"blocks[1].params.k"), "{p:#?}");
    assert!(paths(&p).contains(&"blocks[1].params.j"), "{p:#?}");
    for wire in ["a.x -> b.u", "b.y -> c.w"] {
        assert!(p.iter().any(|p| p.place() == wire), "{p:#?}");
    }
}

#[test]
fn models_that_use_models_say_all_of_it() {
    let car = json!({"inputs": [{"name": "push", "to": ["body.f"]}],
        "outputs": [{"name": "v", "from": "body.v"}],
        "blocks": [block("body", &["input f", "dv/dt = f - v"])]});
    let model = |car: &Value| {
        json!({"format": 1, "models": {"car": car},
            "blocks": [{"name": "one", "model": "car"}, {"name": "two", "model": "car"},
                block("s", A), block("g", &["input a", "input b", "y = a + b"])],
            "connections": [{"from": "s.x", "to": "one/push"}, {"from": "s.x", "to": "two/push"},
                {"from": "one/v", "to": "g.a"}, {"from": "two/v", "to": "g.b"}]})
    };
    assert_eq!(found(model(&car)), []);
    // Its problem once, though used twice, with those outside it.
    let mut bad = car.clone();
    bad["blocks"][0]["equations"] = json!(["input f", "input drag", "dv/dt = f - v"]);
    let mut m = model(&bad);
    m["blocks"][2]["params"] = json!({"nope": 1});
    let p = found(m);
    assert_eq!(paths(&p), ["models.car.blocks[0]", "blocks[2].params.nope"]);
    assert_eq!(p[0].inside, ["one"]);
    assert_eq!(p[0].place(), "one › body.drag");
    // Its interface changed: both wires that no longer reach it.
    let mut renamed = car.clone();
    renamed["outputs"][0]["name"] = json!("speed");
    let p = found(model(&renamed));
    assert_eq!(
        paths(&p),
        ["connections[2].from", "connections[3].from"],
        "{p:#?}"
    );
    // Two of its inputs that nothing feeds, and a wire to a missing one.
    let mut m = model(&car);
    m["connections"][0]["to"] = json!("one/pull");
    m["connections"][1]["to"] = json!("two/pull");
    let p = found(m);
    assert_eq!(p.len(), 4, "{p:#?}");
    assert!(p.iter().any(|p| p.place() == "one.push"));
    assert!(p.iter().any(|p| p.place() == "two.push"));
    // An output of a block that is gone; a model that uses another one.
    let mut gone = car.clone();
    gone["outputs"][0]["from"] = json!("engine.v");
    let mut m = model(&gone);
    m["models"]["pair"] = json!({"outputs": [{"name": "v", "from": "in/v"}],
        "blocks": [{"name": "in", "model": "car"}, block("p", A)],
        "connections": [{"from": "p.x", "to": "in/push"}]});
    m["blocks"][1] = json!({"name": "two", "model": "pair"});
    m["connections"].as_array_mut().unwrap().remove(1);
    let p = found(m);
    assert_eq!(paths(&p), ["models.car.outputs[0].from"], "{p:#?}");
}

#[test]
fn a_problem_of_the_whole_model_is_still_said() {
    let p =
        found(json!({"format": 1, "run": {"dt": -1.0}, "blocks": [block("a", &["dx/dt = = 1"])]}));
    assert_eq!(paths(&p), ["run.dt", "blocks[0].equations"]);
    let p = found(json!({"format": 1, "run": {"loops": "refuse"}, "blocks": [
        block("a", &["input u", "y = u/2 + 1"]), block("b", &["input u", "y = u/2"])],
        "connections": [{"from": "a.y", "to": "b.u"}, {"from": "b.y", "to": "a.u"}]}));
    assert_eq!(p.len(), 1);
    assert!(p[0].message.contains("loop"), "{p:?}");
}

#[test]
fn the_diagram_marks_each_problem_where_it_is() {
    use simsandbox_session::diagram::Diagram;
    let m = json!({"format": 1, "models": {"car": {
            "inputs": [{"name": "push", "to": ["body.f"]}],
            "blocks": [block("body", &["input f", "input drag", "dv/dt = f - v"])]}},
        "blocks": [block("s", A), {"name": "car1", "model": "car"}, block("g", &["input a", "y = a"])],
        "connections": [{"from": "s.x", "to": "car1/push"}, {"from": "motor.w", "to": "g.a"}]});
    let file = ModelFile::as_written(&m.to_string()).unwrap();
    let p = problems(&file, &registry(), None);
    let mut d = Diagram::new(&file, &registry());
    assert_eq!(d.dangling, [("motor.w".to_string(), "g.a".to_string())]);
    d.keep_broken();
    d.mark_problems(&[], &p);
    assert_eq!((d.wires.len(), d.dangling.len()), (2, 0));
    assert_eq!(d.broken.keys().collect::<Vec<_>>(), ["g.a"]);
    let node = |d: &Diagram, n: &str| d.nodes[d.node(n).unwrap()].clone();
    assert!(node(&d, "motor").gone());
    let car = node(&d, "car1").wrong().unwrap();
    assert!(car.starts_with("Inside: body.drag"), "{car}");
    assert_eq!(node(&d, "s").wrong(), None);
    // No two nodes on top of each other.
    let at: Vec<_> = d.nodes.iter().map(|n| n.at.map(|v| v as i64)).collect();
    assert!((1..at.len()).all(|k| !at[..k].contains(&at[k])), "{at:?}");
    // Seen from inside the use, and drawn expanded in place.
    let inner = file.blocks[1].resolved.as_deref().unwrap();
    let mut d = Diagram::new(inner, &registry());
    d.mark_problems(&["car1".to_string()], &p);
    assert!(node(&d, "body").wrong().unwrap().contains("not connected"));
    let mut d = Diagram::new(&file, &registry());
    d.keep_broken();
    d.expand(&file, &registry(), &["car1".to_string()]);
    d.mark_problems(&[], &p);
    assert!(node(&d, "car1/body").wrong().is_some());
    // Deleting the block that is not there takes its wires.
    let mut file = file;
    let delete = simsandbox_session::diagram::Edit::Delete {
        block: "motor".into(),
    };
    simsandbox_session::diagram::apply(&mut file, &registry(), &delete).unwrap();
    assert_eq!(file.connections.len(), 1);
}

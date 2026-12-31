//! The offers beside a problem (ADR 0125 point 7): each row of its table,
//! taken as the app takes them, puts the model right.

use serde_json::{json, Value};
use simsandbox_session::diagram::{apply, apply_in, Edit, Scope};
use simsandbox_session::edit_use::{self, Edited};
use simsandbox_session::examples::registry;
use simsandbox_session::offers::{offers, Offer, Running};
use simsandbox_session::problems::{problems, Problem};
use simsandbox_session::renames::Renames;
use simsandbox_session::ModelFile;

fn file(v: Value) -> ModelFile {
    ModelFile::as_written(&v.to_string()).unwrap()
}

fn eq(name: &str, method: &str, lines: &[&str]) -> Value {
    json!({"name": name, "type": "eq.equations", "method": {"name": method}, "equations": lines})
}

fn wires(ends: &[[&str; 2]]) -> Value {
    ends.iter()
        .map(|[a, b]| json!({"from": a, "to": b}))
        .collect()
}

/// `a.x`, a decaying length, read by `b.u` and `c.w`, a view and a filter.
fn chain() -> ModelFile {
    file(json!({"format": 1,
        "blocks": [
            eq("a", "rk4", &["param k [1/s] = 0.5", "state x [m] = 1", "dx/dt = -k*x"]),
            eq("b", "evaluate", &["input u [m]", "y = 2*u"]),
            eq("c", "evaluate", &["input w [m]", "z = 3*w"])],
        "connections": wires(&[["a.x", "b.u"], ["a.x", "c.w"]]),
        "controls": {
            "views": [{"type": "plot.time", "bind": {"signals": ["a.x", "b.y"]}}],
            "filters": [{"name": "f", "expr": "a.x + 2*b.y"}],
            "probes": [{"name": "p", "record": ["a.x"]}]}}))
}

fn set(f: &mut ModelFile, block: &str, lines: &[&str]) {
    let e = Edit::SetEquations {
        block: block.into(),
        equations: lines.iter().map(|l| l.to_string()).collect(),
    };
    apply(f, &registry(), &e).unwrap();
}

/// What is wrong with `f` and what is offered, `run` having run before.
fn look(f: &ModelFile, run: Option<&ModelFile>) -> Vec<(Problem, Vec<Offer>)> {
    let r = registry();
    let found = problems(f, &r, None);
    let mut renames = Renames::default();
    if let Some(run) = run {
        renames.follow(run, f);
    }
    let edited = Edited::new();
    let run = run.map(|file| Running {
        file,
        edited: &edited,
        renames: &renames,
    });
    let offered = offers(f, &found, &r, None, run);
    assert_eq!(found.len(), offered.len());
    found.into_iter().zip(offered).collect()
}

fn labels(l: &[(Problem, Vec<Offer>)]) -> Vec<Vec<&str>> {
    l.iter()
        .map(|(_, o)| o.iter().map(|o| o.label.as_str()).collect())
        .collect()
}

fn take(f: &mut ModelFile, o: &Offer) {
    for e in &o.edits {
        apply(f, &registry(), e).unwrap();
    }
}

fn works(f: &ModelFile) {
    let left = problems(f, &registry(), None);
    assert!(left.is_empty(), "{left:?}");
}

#[test]
fn a_renamed_output_is_offered_for_all_that_named_it() {
    let run = chain();
    let mut f = run.clone();
    let lines = [
        "param k [1/s] = 0.5",
        "state pos [m] = 1",
        "dpos/dt = -k*pos",
    ];
    set(&mut f, "a", &lines);
    let l = look(&f, Some(&run));
    assert_eq!(labels(&l), [["Use a.pos for a.x"], ["Use a.pos for a.x"]]);
    take(&mut f, &l[0].1[0]);
    works(&f);
    let mut expected = serde_json::to_value(&run).unwrap().to_string();
    for (old, new) in [("\"a.x\"", "\"a.pos\""), ("a.x + 2", "a.pos + 2")] {
        expected = expected.replace(old, new);
    }
    let mut expected = ModelFile::as_written(&expected).unwrap();
    expected.blocks = f.blocks.clone();
    assert_eq!(f, expected, "wires, views, filters and probes follow");

    // The same in a file opened so: `pos` is what nothing names.
    let mut f = run.clone();
    set(&mut f, "a", &lines);
    assert_eq!(labels(&look(&f, None))[0], ["Use a.pos for a.x"]);
}

#[test]
fn a_port_is_offered_only_if_it_is_new_alone_and_of_the_same_unit() {
    let run = chain();
    let with = |lines: &[&str]| {
        let mut f = run.clone();
        set(&mut f, "a", lines);
        look(&f, Some(&run))[0].1.clone()
    };
    let two = [
        "param k [1/s] = 0.5",
        "state p [m] = 1",
        "dp/dt = -k*p",
        "q = 2*p",
    ];
    assert_eq!(with(&two), [], "it could be either");
    let other = ["param k [1/s] = 0.5", "state p [s] = 1", "dp/dt = -k*p"];
    assert_eq!(with(&other), [], "another unit");
    // One of two, by its unit.
    let one = [
        "param k [1/s] = 0.5",
        "state p [m] = 1",
        "dp/dt = -k*p",
        "v = -k*p",
    ];
    assert_eq!(with(&one)[0].label, "Use a.p for a.x");
}

#[test]
fn a_renamed_input_is_offered_for_its_wire() {
    let run = chain();
    let mut f = run.clone();
    set(&mut f, "b", &["input v [m]", "y = 2*v"]);
    let l = look(&f, Some(&run));
    let all: Vec<&str> = labels(&l).concat();
    assert!(all.contains(&"Use b.v for b.u"), "{all:?}");
    let o = l
        .iter()
        .flat_map(|(_, o)| o)
        .find(|o| o.label.starts_with("Use"));
    take(&mut f, o.unwrap());
    works(&f);
    assert_eq!(f.connections[0].to, "b.v");
}

#[test]
fn units_of_one_kind_are_converted_or_the_input_changed() {
    let run = chain();
    let mut f = run.clone();
    set(&mut f, "b", &["input u [mm]  # how far", "y = 2*u"]);
    let l = look(&f, Some(&run));
    assert_eq!(labels(&l), [["Convert m to mm", "Take b.u in m"]]);
    let mut taken = f.clone();
    take(&mut taken, &l[0].1[1]);
    works(&taken);
    assert_eq!(taken.blocks[1].equations[0], "input u [m]  # how far");
    let mut converted = f.clone();
    for (k, b) in converted.blocks.iter_mut().enumerate() {
        b.canvas = Some([260.0 * k as f64, 0.0]);
    }
    take(&mut converted, &l[0].1[0]);
    works(&converted);
    let c = converted.blocks.last().unwrap();
    assert_eq!(
        (c.name.as_str(), c.type_name.as_str()),
        ("convert1", "units.convert")
    );

    // It stands between the two, which make room; what is left stays.
    let x: Vec<f64> = converted
        .blocks
        .iter()
        .map(|b| b.canvas.unwrap()[0])
        .collect();
    assert_eq!(x, [0.0, 460.0, 720.0, 230.0]);

    // A second reader keeps its own wire.
    assert!(converted
        .connections
        .iter()
        .any(|c| c.from == "a.x" && c.to == "c.w"));

    // Of another kind: nothing.
    set(&mut f, "b", &["input u [kg]", "y = 2*u"]);
    assert_eq!(labels(&look(&f, Some(&run))), [Vec::<&str>::new()]);
}

#[test]
fn an_unwired_input_is_given_a_value() {
    let run = chain();
    let mut f = run.clone();
    set(
        &mut f,
        "b",
        &["input u [m]", "input push [m]", "y = 2*u + push"],
    );
    let l = look(&f, Some(&run));
    assert_eq!(labels(&l), [["Give b.push a value"]]);
    assert_eq!(l[0].1[0].select.as_deref(), Some("push"));
    take(&mut f, &l[0].1[0]);
    works(&f);
    assert_eq!(f.blocks.last().unwrap().settings["unit"], "m");
}

#[test]
fn an_undeclared_parameter_is_declared_as_what_reads_it() {
    let run = chain();
    let formula = |text: &str| {
        let mut f = run.clone();
        let e = Edit::SetFormula {
            block: "a".into(),
            param: "k".into(),
            formula: text.into(),
        };
        apply(&mut f, &registry(), &e).unwrap();
        f
    };
    for (text, label) in [
        // The name alone: the value it had, in its unit.
        ("rate", "Declare rate [1/s] = 0.5"),
        ("2*rate", "Declare rate [1/s] = 1"),
        // In 1/s it would not balance.
        ("1/rate", "Declare rate = 1"),
    ] {
        let mut f = formula(text);
        let l = look(&f, Some(&run));
        assert_eq!(labels(&l), [[label]], "{text}");
        take(&mut f, &l[0].1[0]);
        works(&f);
    }
    assert_eq!(
        labels(&look(&formula("2*("), Some(&run))),
        [Vec::<&str>::new()]
    );
}

/// `chain`'s first two blocks as a definition used as `m`, whose output `y`
/// is read outside.
fn used() -> ModelFile {
    let c = chain();
    file(json!({"format": 1,
        "models": {"pair": {
            "blocks": serde_json::to_value(&c.blocks[..2]).unwrap(),
            "connections": wires(&[["a.x", "b.u"]]),
            "outputs": [{"name": "y", "from": "b.y"}]}},
        "blocks": [{"name": "m", "model": "pair"}, eq("d", "evaluate", &["input u [m]", "z = u"])],
        "connections": wires(&[["m/y", "d.u"]]),
        "controls": {"views": [{"type": "plot.time", "bind": {"signals": ["m/y"]}}]}}))
}

#[test]
fn inside_a_used_model_the_offer_is_an_edit_of_that_model() {
    let run = used();
    works(&run);
    let r = registry();
    let mut f = run.clone();
    let (mut inner, target) = edit_use::level_at(&f, None, &["m".into()]).unwrap();
    set(
        &mut inner,
        "a",
        &["param k [1/s] = 0.5", "state p [m] = 1", "dp/dt = -k*p"],
    );
    let mut edited = Edited::new();
    edit_use::write(&mut f, &mut edited, &target, &inner).unwrap();
    let l = look(&f, Some(&run));
    assert_eq!(labels(&l), [["Use a.p for a.x"]]);
    assert_eq!(l[0].0.inside, ["m"]);
    let mut inner = edit_use::level_at(&f, None, &["m".into()]).unwrap().0;
    apply_in(&mut inner, &Scope::Model, &r, &l[0].1[0].edits[0]).unwrap();
    edit_use::write(&mut f, &mut edited, &target, &inner).unwrap();
    works(&f);
}

#[test]
fn a_used_models_output_offered_by_another_name_is_found() {
    let run = used();
    let mut v = serde_json::to_value(&run).unwrap();
    v["models"]["pair"]["outputs"][0]["name"] = json!("twice");
    let mut f = file(v);
    let l = look(&f, Some(&run));
    assert_eq!(labels(&l), [["Use m/twice for m/y"]], "{l:?}");
    take(&mut f, &l[0].1[0]);
    works(&f);
    let text = f.to_json();
    assert!(
        !text.contains("m/y") && text.matches("m/twice").count() == 2,
        "{text}"
    );
}

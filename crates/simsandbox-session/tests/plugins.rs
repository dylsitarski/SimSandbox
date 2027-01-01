//! Plugin packages of models (ADR 0123 step 1): `tests/plugins/springs`
//! used by every way a model names another, against the same model used by
//! its file.

use serde_json::{json, Value};
use simsandbox_core::reading::{self, Context};
use simsandbox_file::ModelFile;
use simsandbox_session::describe::check;
use simsandbox_session::diagram::{apply_in, Diagram, Edit, Scope};
use simsandbox_session::edit_use::{self, Edited, How};
use simsandbox_session::examples::registry;
use simsandbox_session::run::{model_hash, run};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/plugins")
}

/// Run `f` as for a model saved in the fixtures' folder.
fn here<T>(f: impl FnOnce() -> T) -> T {
    reading::with(Context::open(Some(&fixtures()), &[]), f)
}

fn two_springs() -> Value {
    let text = std::fs::read_to_string(fixtures().join("two-springs.ssbx.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

/// The same, each use naming the plugin's file itself.
fn by_file(mut v: Value) -> Value {
    v.as_object_mut().unwrap().remove("plugins");
    for b in v["blocks"].as_array_mut().unwrap() {
        if b["model"] == "sp.damped" {
            let b = b.as_object_mut().unwrap();
            b.remove("model");
            b.insert("file".into(), json!("springs/damped.ssbx.json"));
        }
    }
    v
}

fn outputs(v: &Value) -> Vec<(String, Vec<u64>)> {
    run(&v.to_string(), &registry(), None, None)
        .unwrap()
        .outputs
        .into_iter()
        .map(|o| (o.name, o.values.iter().map(|x| x.to_bits()).collect()))
        .collect()
}

fn first_error(v: &Value) -> (String, String) {
    let r = here(|| check(&v.to_string(), &registry()));
    assert_eq!(r["ok"], false, "{r}");
    let e = &r["errors"][0];
    (
        e["path"].as_str().unwrap_or_default().into(),
        e["message"].as_str().unwrap().into(),
    )
}

/// The file model with the fixtures' folder set, as the app holds it.
fn file(v: &Value) -> ModelFile {
    let (mut f, _) = ModelFile::from_json(&v.to_string()).unwrap();
    f.folder = Some(fixtures());
    f
}

#[test]
fn a_plugins_model_runs_as_its_file_does() {
    here(|| {
        // On its user's clock, on its own, and inside a model defined here.
        let shared = two_springs();
        assert_eq!(outputs(&shared), outputs(&by_file(shared.clone())));

        let own = json!({"format": 1, "plugins": {"sp": "springs"}, "run": {"t_end": 1},
            "blocks": [{"name": "s", "model": "sp.damped", "clock": {"dt": 0.05}}]});
        assert_eq!(outputs(&own), outputs(&by_file(own.clone())));

        let mut inside = shared.clone();
        let o = inside.as_object_mut().unwrap();
        let (blocks, wires) = (
            o.remove("blocks").unwrap(),
            o.remove("connections").unwrap(),
        );
        inside["models"] = json!({"pair": {"blocks": blocks, "connections": wires}});
        inside["blocks"] = json!([{"name": "p", "model": "pair", "clock": "shared"}]);
        let plain: Vec<_> = outputs(&shared).into_iter().map(|(_, v)| v).collect();
        let nested: Vec<_> = outputs(&inside).into_iter().map(|(_, v)| v).collect();
        assert_eq!(plain, nested);
    });
}

#[test]
fn studies_run_a_plugins_model_and_one_defined_here_that_uses_it() {
    let study = |model: &str, param: &str| {
        json!({"format": 1, "plugins": {"sp": "springs"},
            "models": {"one": {
                "run": {"t_end": 5},
                "params": {"k": {"value": 4, "unit": "N/m"}},
                "blocks": [{"name": "s", "model": "sp.damped", "clock": "shared", "params": {"k": "k"}}],
                "outputs": [{"name": "x", "from": "s/x"}]}},
            "connections": if model == "one" { json!([]) } else { json!([{"from": "zero.y", "to": "s.push"}]) },
            "blocks": [{"name": "zero", "type": "input.value", "settings": {"unit": "N"}},
                {"name": "s", "type": "study", "model": model,
                "sample": {"design": "grid",
                    "params": [{"param": param, "range": [1, 9], "points": 3}],
                    "reduce": {"end": if model == "one" { "mean(s/mass.x)" } else { "mean(mass.x)" }}}}]})
    };
    here(|| {
        let ends = |v: &Value| {
            let r = run(&v.to_string(), &registry(), None, None).unwrap();
            let o = r.outputs.iter().find(|o| o.name.ends_with("end"));
            o.unwrap_or_else(|| {
                panic!(
                    "{:?}",
                    r.outputs.iter().map(|o| &o.name).collect::<Vec<_>>()
                )
            })
            .values
            .clone()
        };
        let direct = ends(&study("sp.damped", "k"));
        assert_eq!(direct.len(), 3);
        assert!(direct[0] != direct[2]);
        assert_eq!(direct, ends(&study("one", "k")));
    });
}

#[test]
fn mistakes_are_reported_where_they_are_written() {
    let with = |change: &dyn Fn(&mut Value)| {
        let mut v = two_springs();
        change(&mut v);
        first_error(&v)
    };
    let (path, e) = with(&|v| v["blocks"][0]["model"] = json!("sp.damp"));
    assert_eq!(path, "blocks[0].model");
    assert!(
        e.contains("offers no model 'damp'") && e.contains("damped"),
        "{e}"
    );
    let (path, e) = with(&|v| v["blocks"][2]["model"] = json!("sq.damped"));
    assert_eq!(path, "blocks[2].model");
    assert!(e.contains("no plugin 'sq' is listed"), "{e}");
    // A plugin listed and not used is read too.
    let (path, _) = with(&|v| v["plugins"]["other"] = json!("nowhere"));
    assert_eq!(path, "plugins.other");
    // Names built-in types use, and names that are not plain.
    for bad in ["eq", "study", "a.b"] {
        let (path, _) = with(&|v| v["plugins"][bad] = json!("springs"));
        assert_eq!(path, format!("plugins.{bad}"));
    }
    // Outside the project folder (ADR 0092).
    let (path, e) = with(&|v| v["plugins"]["sp"] = json!("../plugins2/springs"));
    assert_eq!(path, "plugins.sp");
    assert!(e.contains("may not be read"), "{e}");
}

/// A package written to a folder of its own, removed when dropped.
struct Copy(PathBuf);

impl Copy {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("ssb-plugin-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("springs/tests")).unwrap();
        for f in [
            "springs/plugin.json",
            "springs/damped.ssbx.json",
            "springs/tests/free.ssbx.json",
        ] {
            std::fs::copy(fixtures().join(f), root.join(f)).unwrap();
        }
        Self(reading::resolve(&root))
    }

    fn change(&self, file: &str, from: &str, to: &str) {
        let at = self.0.join("springs").join(file);
        let text = std::fs::read_to_string(&at).unwrap();
        assert!(text.contains(from), "{file} has no {from}");
        std::fs::write(at, text.replacen(from, to, 1)).unwrap();
    }

    fn here<T>(&self, f: impl FnOnce() -> T) -> T {
        reading::with(Context::open(Some(&self.0), &[]), f)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_hash_follows_what_is_used_of_a_plugin() {
    let c = Copy::new("hash");
    let hash = |v: &Value| c.here(|| model_hash(&v.to_string()).unwrap());
    let v = two_springs();
    let before = hash(&v);
    // What the manifest says of itself changes no result.
    c.change("plugin.json", "Springs with dampers.", "Damped springs.");
    assert_eq!(hash(&v), before);
    // Nor does a plugin listed and not used.
    let mut listed = v.clone();
    listed["plugins"]["again"] = json!("springs");
    assert_eq!(hash(&listed), before);
    // The model does.
    c.change("damped.ssbx.json", "param m [kg] = 1", "param m [kg] = 2");
    assert_ne!(hash(&v), before);
}

#[test]
fn check_and_describe_say_what_a_plugin_offers() {
    let r = here(|| check(&two_springs().to_string(), &registry()));
    assert_eq!(r["ok"], true, "{r}");
    let sp = &r["plugins"]["sp"];
    assert_eq!(sp["package"], "springs");
    assert_eq!(sp["models"]["damped"]["inputs"], json!(["push"]));
    assert_eq!(sp["models"]["damped"]["outputs"][0]["name"], "x");
    assert_eq!(sp["models"]["damped"]["params"][1]["name"], "k");
    let reads = r["reads"].to_string();
    assert!(reads.contains("plugin.json") && reads.contains("damped.ssbx.json"));

    let d = simsandbox_session::plugins::describe_folder(&fixtures().join("springs")).unwrap();
    assert_eq!(d["models"], sp["models"]);
}

#[test]
fn a_packages_tests_pass_and_fail_as_they_should() {
    let r = registry();
    let test = |p: &Path| simsandbox_session::plugins::test(p, &r);
    let ok = test(&fixtures().join("springs"));
    assert_eq!(ok["ok"], true, "{ok}");
    assert_eq!(ok["tests"][0]["compared"].as_array().unwrap().len(), 2);

    let c = Copy::new("tests");
    let springs = c.0.join("springs");
    // Another mass: the model checks, the test does not pass.
    c.change("damped.ssbx.json", "param m [kg] = 1", "param m [kg] = 1.1");
    let bad = test(&springs);
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["models"]["damped"]["ok"], true);
    assert_eq!(bad["tests"][0]["ok"], false);
    // A time the run does not reach by its steps, and an unknown output.
    c.change("plugin.json", "\"t\": 1.0", "\"t\": 1.005");
    let e = test(&springs)["tests"][0]["compared"][0]["error"].to_string();
    assert!(e.contains("not a time of the run"), "{e}");
    c.change("plugin.json", "\"t\": 1.005", "\"t\": 1.0");
    c.change("plugin.json", "spring/mass.x", "spring/mass.y");
    let e = test(&springs)["tests"][0]["compared"][0]["error"].to_string();
    assert!(e.contains("no output"), "{e}");
    // A model that does not load.
    c.change("damped.ssbx.json", "dx/dt = v", "dx/dt = w +");
    assert_eq!(test(&springs)["models"]["damped"]["ok"], false);
}

#[test]
fn manifests_are_held_to_their_form() {
    let c = Copy::new("manifest");
    let springs = c.0.join("springs");
    let text = std::fs::read_to_string(springs.join("plugin.json")).unwrap();
    let error = |change: &dyn Fn(&mut Value)| {
        let mut v: Value = serde_json::from_str(&text).unwrap();
        change(&mut v);
        std::fs::write(springs.join("plugin.json"), v.to_string()).unwrap();
        simsandbox_session::plugins::test(&springs, &registry())["errors"][0]["message"]
            .as_str()
            .unwrap_or_else(|| panic!("no error for {v}"))
            .to_string()
    };
    assert!(error(&|v| v["format"] = json!(2)).contains("format 2"));
    assert!(error(&|v| v["nope"] = json!(1)).contains("unknown field"));
    assert!(error(&|v| v["code"] = json!({"contract": 1})).contains("either `wasm` or `process`"));
    assert!(error(&|v| v["license"] = json!("")).contains("`license` is empty"));
    assert!(error(&|v| v["tests"][0]["source"] = json!(" ")).contains("tests[0].source"));
    for out in ["../two.ssbx.json", "/etc/x.ssbx.json", "a\\b.ssbx.json", ""] {
        assert!(
            error(&|v| v["models"]["damped"] = json!(out)).contains("not a file in the package")
        );
    }
}

#[test]
fn it_is_added_and_used_by_edits() {
    here(|| {
        let r = registry();
        let mut f = file(&json!({"format": 1, "blocks": []}));
        let add = Edit::AddPlugin {
            folder: fixtures().join("springs").to_string_lossy().into_owned(),
        };
        apply_in(&mut f, &Scope::Model, &r, &add).unwrap();
        assert_eq!(f.plugins["springs"], "springs");
        assert!(apply_in(&mut f, &Scope::Model, &r, &add).is_err(), "twice");
        assert_eq!(
            Diagram::new(&f, &r).plugin_offers,
            [("springs.damped".into(), "A model".into())]
        );
        let use_it = Edit::Add {
            type_name: "springs.damped".into(),
            at: [0.0, 0.0],
        };
        apply_in(&mut f, &Scope::Model, &r, &use_it).unwrap();
        let name = f.blocks[0].name.clone();
        // Its node has the model's ports, and a study of it can be added.
        let d = Diagram::new(&f, &r);
        let node = &d.nodes[d.node(&name).unwrap()];
        assert_eq!(node.type_name, "springs.damped");
        assert_eq!(node.error, None);
        assert!(node.inputs.iter().any(|p| p.name == "push"));
        let study = Edit::Study { block: name };
        apply_in(&mut f, &Scope::Model, &r, &study).unwrap();
        // Its input is then to be wired, and `check` says so as `run` does.
        let report = check(&f.to_json(), &r);
        assert_eq!(report["ok"], false, "{report}");
        assert_eq!(
            report["errors"][0]["message"],
            "input 'damped1_study.push' is not connected"
        );
        let mut v: Value = serde_json::from_str(&f.to_json()).unwrap();
        let push = json!({"name": "push", "type": "input.value", "settings": {"unit": "N"}});
        v["blocks"].as_array_mut().unwrap().push(push);
        v["connections"] = json!([{"from": "push.y", "to": "damped1_study.push"}]);
        let report = check(&v.to_string(), &r);
        assert_eq!(report["ok"], true, "{report}");
    });
}

#[test]
fn copies_of_a_plugins_model_stand_on_their_own() {
    here(|| {
        let r = registry();
        let v = two_springs();
        let before = outputs(&v);
        let values = |f: &ModelFile| {
            let v: Value = serde_json::from_str(&f.to_json()).unwrap();
            outputs(&v)
        };
        // A copy for one use, and the plugin's model put in the file.
        let mut f = file(&v);
        edit_use::prepare(
            &mut f,
            Some(&fixtures()),
            &mut Edited::new(),
            &["stiff".into()],
            How::LocalCopy,
        )
        .unwrap();
        assert_eq!(f.blocks[0].model.as_deref(), Some("stiff"));
        assert_eq!(values(&f), before);
        let mut f = file(&v);
        let key = edit_use::file_to_definition(&mut f, Some(&fixtures()), "stiff").unwrap();
        assert_eq!(key, "damped");
        assert!(f.blocks[0].model == f.blocks[2].model);
        assert_eq!(values(&f), before);
        // A model defined here that uses the plugin, moved to its own file:
        // the plugin is listed there.
        let mut f = file(&json!({"format": 1, "plugins": {"sp": "springs"},
            "models": {"one": {"blocks": [{"name": "s", "model": "sp.damped", "clock": "shared"}]}},
            "blocks": [{"name": "a", "model": "one", "clock": "shared"}]}));
        let mut edited = Edited::new();
        let to = fixtures().join("parts/one.ssbx.json");
        edit_use::definition_to_file(&mut f, Some(&fixtures()), &mut edited, "one", &to).unwrap();
        let moved: Value = serde_json::from_str(&edited[&to]).unwrap();
        let listed = moved["plugins"]["sp"].as_str().unwrap();
        assert!(Path::new(listed).is_absolute(), "{listed}");
        let report = check(&f.to_json(), &r);
        assert_eq!(report["ok"], true, "{report}");
        simsandbox_file::compose::set_edited(Edited::new());
    });
}

#[test]
fn a_value_inside_a_plugins_model_is_exposed_there() {
    let mut v = two_springs();
    v["blocks"][0]["params"] = json!({"mass.m": 2});
    v["blocks"][0]["agent"] = json!(true);
    let r = here(|| simsandbox_session::describe::check_with(&v.to_string(), &registry(), true));
    let all = r.to_string();
    assert!(
        all.contains("reaches inside the model file sp.damped"),
        "{all}"
    );
}

/// A model in another folder, with plugins of its own, holds a study of one.
#[test]
fn a_used_file_finds_its_own_plugins_from_its_folder() {
    let c = Copy::new("own");
    std::fs::create_dir_all(c.0.join("parts")).unwrap();
    let write = |by_file: bool| {
        let named = |b: Value| {
            let mut b = b;
            if by_file {
                b["file"] = json!("../springs/damped.ssbx.json");
            } else {
                b["model"] = json!("sp.damped");
            }
            b
        };
        let part = json!({"format": 1, "plugins": {"sp": "../springs"}, "blocks": [
            named(json!({"name": "s", "clock": "shared"})),
            named(json!({"name": "sweep", "type": "study",
                "sample": {"params": [{"param": "k", "range": [1, 9], "points": 3}],
                           "reduce": {"m": "mean(mass.x)"}}})),
            {"name": "zero", "type": "input.value", "settings": {"unit": "N"}}],
            "connections": [{"from": "zero.y", "to": "sweep.push"}]});
        std::fs::write(c.0.join("parts/part.ssbx.json"), part.to_string()).unwrap();
    };
    let top = |clock: Value| {
        json!({"format": 1, "plugins": {"sp": "springs"}, "run": {"t_end": 0.1},
            "blocks": [{"name": "p", "file": "parts/part.ssbx.json", "clock": clock}]})
    };
    c.here(|| {
        for clock in [json!("shared"), json!({"dt": 0.01})] {
            write(true);
            let by_file = outputs(&top(clock.clone()));
            assert!(by_file.iter().any(|(n, _)| n.contains("sweep")));
            write(false);
            assert_eq!(outputs(&top(clock)), by_file);
        }
    });
}

//! What a model may read (ADR 0092), by every way a model file names a
//! file: refused outside the project folder, listed by `check`, read with
//! a project marker or a folder granted.

use serde_json::{json, Value};
use simsandbox_core::reading::{self, Context, MARKER};
use simsandbox_session::describe::check;
use simsandbox_session::examples::registry;
use std::path::{Path, PathBuf};

const MESH: &str = "$MeshFormat\n2.2 0 8\n$EndMeshFormat\n$Nodes\n3\n1 0 0 0\n2 1 0 0\n3 0 1 0\n$EndNodes\n$Elements\n1\n1 2 2 1 1 1 2 3\n$EndElements\n";

/// `root/models` for the model opened, `root/data` for what it names.
fn folders(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("ssb-may-read-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("models")).unwrap();
    std::fs::create_dir_all(root.join("data")).unwrap();
    let root = reading::resolve(&root);
    let data = |f: &str, text: &str| std::fs::write(root.join("data").join(f), text).unwrap();
    data("wind.csv", "t,v\n0,1\n1,3\n");
    data("rows.csv", "x\n1\n2\n");
    data("mass.csv", "m\n1\n2\n");
    data("points.csv", "g.k\n1\n2\n");
    data("part.msh", MESH);
    data("gain.ssbx.json", &gain().to_string());
    // A plugin offering it (ADR 0123).
    let manifest = json!({"format": 1, "name": "gains", "version": "1", "summary": "Gains.",
        "license": "MIT", "models": {"gain": "gain.ssbx.json"}});
    data("plugin.json", &manifest.to_string());
    // A used model that reads beside itself.
    let reader = json!({"format": 1, "run": {"dt": 0.5, "t_end": 1},
        "blocks": [{"name": "w", "type": "input.file", "settings": {"file": "wind.csv"}}],
        "outputs": [{"name": "v", "from": "w.v"}]});
    data("reader.ssbx.json", &reader.to_string());
    root
}

fn gain() -> Value {
    json!({"format": 1,
        "blocks": [{"name": "g", "type": "eq.equations",
                    "equations": ["param k = 2", "y = 3 * k"]}],
        "outputs": [{"name": "y", "from": "g.y"}]})
}

fn equations(lines: &[&str]) -> Value {
    json!({"format": 1, "run": {"dt": 1, "t_end": 1},
        "blocks": [{"name": "m", "type": "eq.equations", "equations": lines}]})
}

/// Each way a model names a file: the model, and the files of `data` read.
fn ways() -> Vec<(&'static str, Value, Vec<&'static str>)> {
    let block = |b: Value| json!({"format": 1, "run": {"dt": 0.5, "t_end": 1}, "blocks": [b]});
    let mut defined = block(json!({"name": "u", "model": "inner"}));
    defined["models"] = json!({"inner": {"run": {"dt": 0.5}, "blocks": [
        {"name": "w", "type": "input.file", "settings": {"file": "../data/wind.csv"}}]}});
    let mut points = block(json!({"name": "s", "type": "study", "model": "gain",
        "sample": {"design": "file", "file": "../data/points.csv"}}));
    let mut inner = gain();
    inner.as_object_mut().unwrap().remove("format");
    points["models"] = json!({"gain": inner});
    let mut plugin = block(json!({"name": "u", "model": "g.gain"}));
    plugin["plugins"] = json!({"g": "../data"});
    vec![
        (
            "a setting",
            block(json!({"name": "w", "type": "input.file",
                         "settings": {"file": "../data/wind.csv"}})),
            vec!["wind.csv"],
        ),
        (
            "a table's rows",
            equations(&[
                "table pts",
                "start pts = file \"../data/rows.csv\"",
                "state x[pts]",
                "x[n+1] = x",
            ]),
            vec!["rows.csv"],
        ),
        (
            "a mesh",
            equations(&[
                "table pts",
                "state x[pts]",
                "state y[pts]",
                "x[n+1] = x",
                "y[n+1] = y",
                "cells c of pts: triangle",
                "start c = file \"../data/part.msh\" at x, y",
            ]),
            vec!["part.msh"],
        ),
        (
            "an array parameter",
            equations(&[
                "grid i = 2",
                "param m[i] = file \"../data/mass.csv\"",
                "total = sum(m)",
            ]),
            vec!["mass.csv"],
        ),
        (
            "a used model, and what it reads",
            block(json!({"name": "u", "file": "../data/reader.ssbx.json"})),
            vec!["reader.ssbx.json", "wind.csv"],
        ),
        ("a model defined here", defined, vec!["wind.csv"]),
        (
            "a study's model",
            block(
                json!({"name": "s", "type": "study", "file": "../data/gain.ssbx.json",
                "sample": {"design": "grid", "params": [{"param": "g.k", "range": [1, 2], "points": 2}]}}),
            ),
            vec!["gain.ssbx.json"],
        ),
        ("a study's points", points, vec!["points.csv"]),
        (
            "a plugin's model",
            plugin,
            vec!["plugin.json", "gain.ssbx.json"],
        ),
    ]
}

fn reads(report: &Value) -> Vec<(String, String)> {
    report["reads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let file = Path::new(r["path"].as_str().unwrap());
            (
                file.file_name().unwrap().to_string_lossy().into_owned(),
                r["in"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

#[test]
fn every_way_to_name_a_file_is_held_to_the_project_and_the_grants() {
    let r = registry();
    let root = folders("ways");
    let (models, data) = (root.join("models"), root.join("data"));
    let each = |place: &str, files: &[&str]| -> Vec<(String, String)> {
        files
            .iter()
            .map(|f| (f.to_string(), place.into()))
            .collect()
    };
    for (way, model, files) in ways() {
        // As `check` lists them.
        let mut sorted = files.clone();
        sorted.sort_unstable();
        let relative = model.to_string();
        // The same by full path, as another folder's model may write it.
        let full = relative.replace("../data", data.to_str().unwrap());
        for text in [&relative, &full] {
            let refused = reading::in_folder(Some(&models), || check(text, &r));
            assert_eq!(refused["ok"], false, "{way}: {refused}");
            let message = refused["errors"].to_string();
            assert!(message.contains("may not be read"), "{way}: {message}");
            assert!(
                message.contains(&format!("--allow-read {}", data.display())),
                "{way}: {message}"
            );
            // The first is refused, so what that one reads is not known.
            assert_eq!(reads(&refused), each("refused", &files[..1]), "{way}");

            let grant = Context::open(Some(&models), std::slice::from_ref(&data));
            let granted = reading::with(grant, || check(text, &r));
            assert_eq!(granted["ok"], true, "{way}: {granted}");
            assert_eq!(reads(&granted), each("granted", &sorted), "{way}");
        }
        std::fs::write(root.join(MARKER), r#"{"format": 1}"#).unwrap();
        let shared = reading::in_folder(Some(&models), || check(&relative, &r));
        assert_eq!(shared["ok"], true, "{way}: {shared}");
        assert_eq!(reads(&shared), each("project", &sorted), "{way}");
        std::fs::remove_file(root.join(MARKER)).unwrap();
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// A used model has the rights of the one opened, not of its own folder.
#[test]
fn a_used_model_does_not_widen_what_is_read() {
    let r = registry();
    let root = folders("used");
    let models = root.join("models");
    let used = json!({"format": 1, "run": {"dt": 0.5}, "blocks": [
        {"name": "w", "type": "input.file", "settings": {"file": "../../data/wind.csv"}}]});
    std::fs::create_dir_all(models.join("parts")).unwrap();
    std::fs::write(models.join("parts/used.ssbx.json"), used.to_string()).unwrap();
    // Even with a marker of its own beside it.
    std::fs::write(models.join("parts").join(MARKER), r#"{"format": 1}"#).unwrap();
    let top = json!({"format": 1, "blocks": [{"name": "u", "file": "parts/used.ssbx.json"}]});
    let report = reading::in_folder(Some(&models), || check(&top.to_string(), &r));
    assert_eq!(report["ok"], false, "{report}");
    let mut want = vec![
        ("wind.csv".to_string(), "refused".to_string()),
        ("used.ssbx.json".into(), "project".into()),
    ];
    want.sort();
    let mut got = reads(&report);
    got.sort();
    assert_eq!(got, want);
    std::fs::remove_dir_all(root).unwrap();
}

/// All files refused are listed at once, not one a try.
#[test]
fn every_refused_file_is_listed() {
    let r = registry();
    let root = folders("all");
    let models = root.join("models");
    let top = json!({"format": 1, "run": {"dt": 0.5, "t_end": 1}, "blocks": [
        {"name": "u", "file": "../data/reader.ssbx.json"},
        {"name": "w", "type": "input.file", "settings": {"file": "../data/wind.csv"}}]});
    let report = reading::in_folder(Some(&models), || check(&top.to_string(), &r));
    assert_eq!(reads(&report).len(), 2, "{report}");
    std::fs::remove_dir_all(root).unwrap();
}

/// Upgrading reads the model's files too, and says what it cannot change.
#[test]
fn upgrading_says_where_files_lie() {
    let r = registry();
    let root = folders("upgrade");
    let (models, data) = (root.join("models"), root.join("data"));
    let text = ways()[0].1.to_string();
    let upgrade = || simsandbox_session::describe::upgrade(&text, &r);
    let e = reading::in_folder(Some(&models), upgrade).unwrap_err();
    assert!(e.contains("Upgrading cannot change"), "{e}");
    let (_, _, warnings) = reading::with(Context::open(Some(&models), &[data]), upgrade).unwrap();
    assert!(
        warnings.iter().any(|w| w.contains("wind.csv")),
        "{warnings:?}"
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// A model that names nothing reads nothing, and its marker is checked.
#[test]
fn a_marker_this_version_does_not_know_is_an_error() {
    let r = registry();
    let root = folders("marker");
    let text = equations(&["param k = 1", "y = k"]).to_string();
    let here = || reading::in_folder(Some(&root), || check(&text, &r));
    assert_eq!(here()["reads"], json!([]));
    for (marker, says) in [
        (r#"{"format": 2}"#, "format 2"),
        ("{}", "format"),
        (r#"{"format": 1, "allow": ["/"]}"#, "allow"),
    ] {
        std::fs::write(root.join(MARKER), marker).unwrap();
        let report = here();
        assert_eq!(report["ok"], false, "{marker}");
        assert!(report["errors"].to_string().contains(says), "{report}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// A model used from another folder of the project, on its user's clock,
/// finds the files its equations and studies name beside itself; and the
/// hash does not say where the project is.
#[test]
fn a_model_used_from_a_sibling_folder_reads_beside_itself() {
    let r = registry();
    let hash = |name: &str| {
        let root = folders(name);
        std::fs::write(root.join(MARKER), r#"{"format": 1}"#).unwrap();
        let used = json!({"format": 1,
            "blocks": [
                {"name": "m", "type": "eq.equations", "equations": [
                    "table pts", "start pts = file \"rows.csv\"", "state x[pts]",
                    "x[n+1] = x", "s = sum(x)"]},
                {"name": "a", "type": "eq.equations", "equations": [
                    "grid i = 2", "param m[i] = file \"mass.csv\"", "total = sum(m)"]},
                {"name": "g", "type": "study", "file": "gain.ssbx.json",
                 "sample": {"design": "file", "file": "points.csv"}}],
            "outputs": [{"name": "s", "from": "m.s"}, {"name": "total", "from": "a.total"}]});
        std::fs::write(root.join("data/used.ssbx.json"), used.to_string()).unwrap();
        let top = json!({"format": 1, "run": {"dt": 1, "t_end": 1}, "blocks": [
            {"name": "u", "file": "../data/used.ssbx.json"},
            {"name": "sum", "type": "eq.equations", "equations": ["input a", "input b", "y = a + b"]}],
            "connections": [{"from": "u/s", "to": "sum.a"}, {"from": "u/total", "to": "sum.b"}]});
        let hash = reading::in_folder(Some(&root.join("models")), || {
            let report = check(&top.to_string(), &r);
            assert_eq!(report["ok"], true, "{report}");
            assert_eq!(reads(&report).len(), 5, "{report}");
            let s = simsandbox_session::Session::load("top", &top.to_string(), &r).unwrap();
            let h = s.signals();
            assert_eq!(*h.values(h.resolve("sum.y").unwrap()).last().unwrap(), 6.0);
            simsandbox_session::run::model_hash(&top.to_string()).unwrap()
        });
        std::fs::remove_dir_all(root).unwrap();
        hash
    };
    assert_eq!(hash("sibling"), hash("sibling-elsewhere"));
}

/// A study of a model defined in a used file runs as in the file alone,
/// wherever the file is: the definition goes with it, with the files it,
/// the definitions it uses and the study's points name.
#[test]
fn a_used_models_study_of_its_own_definition_runs() {
    let r = registry();
    let root = folders("study");
    std::fs::write(root.join(MARKER), r#"{"format": 1}"#).unwrap();
    // `y` is k times the rows' sum, 3, plus the last wind, 3; `rows` is
    // used by `gain` from the definitions beside it.
    let used = json!({"format": 1, "run": {"dt": 1, "t_end": 1},
        "models": {
            "rows": {
                "blocks": [{"name": "m", "type": "eq.equations", "equations": [
                    "table pts", "start pts = file \"rows.csv\"", "state x[pts]",
                    "x[n+1] = x", "s = sum(x)"]}],
                "outputs": [{"name": "s", "from": "m.s"}]},
            "gain": {
                "run": {"dt": 1, "t_end": 1},
                "blocks": [
                    {"name": "r", "model": "rows"},
                    {"name": "w", "type": "input.file", "settings": {"file": "wind.csv"}},
                    {"name": "g", "type": "eq.equations", "equations": [
                        "param k = 2", "input s", "input w", "y = k*s + w"]}],
                "connections": [{"from": "r/s", "to": "g.s"}, {"from": "w.v", "to": "g.w"}]}},
        "blocks": [
            {"name": "study", "type": "study", "model": "gain",
             "sample": {"design": "file", "file": "points.csv",
                        "reduce": {"y": "final(g.y)"}}},
            {"name": "all", "type": "eq.equations",
             "equations": ["grid run = 2", "input y[run]", "total = sum(y)"]}],
        "connections": [{"from": "study.y", "to": "all.y"}],
        "outputs": [{"name": "total", "from": "all.total"}]});
    // Used through another model too, and twice, so names meet.
    let mut inner = used.clone();
    inner.as_object_mut().unwrap().remove("run");
    std::fs::write(root.join("data/used.ssbx.json"), inner.to_string()).unwrap();
    std::fs::create_dir_all(root.join("middle")).unwrap();
    let middle = json!({"format": 1,
        "blocks": [{"name": "in", "file": "../data/used.ssbx.json", "clock": "shared"}],
        "outputs": [{"name": "total", "from": "in/total"}]});
    std::fs::write(root.join("middle/m.ssbx.json"), middle.to_string()).unwrap();

    let last = |text: &str, folder: &str, name: &str| {
        reading::in_folder(Some(&root.join(folder)), || {
            let report = check(text, &r);
            assert_eq!(report["ok"], true, "{folder}: {report}");
            assert!(
                report["reads"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|r| r["in"] == "project"),
                "{report}"
            );
            let s = simsandbox_session::Session::load("m", text, &r).unwrap();
            let h = s.signals();
            *h.values(h.resolve(name).unwrap()).last().unwrap()
        })
    };
    let alone = last(&used.to_string(), "data", "all.total");
    assert_eq!(alone, (3.0 + 3.0) + (6.0 + 3.0));
    for (folder, file) in [
        ("data", "used.ssbx.json"),
        ("models", "../data/used.ssbx.json"),
        ("models", "../middle/m.ssbx.json"),
    ] {
        let top = json!({"format": 1, "run": {"dt": 1, "t_end": 1},
            // A definition of the same name is another model.
            "models": {"u_gain": {"blocks": [
                {"name": "g", "type": "eq.equations", "equations": ["param k = 1", "y = k"]}]}},
            "blocks": [
                {"name": "u", "file": file}, {"name": "v", "file": file},
                {"name": "sum", "type": "eq.equations",
                 "equations": ["input a", "input b", "y = a + b"]}],
            "connections": [{"from": "u/total", "to": "sum.a"}, {"from": "v/total", "to": "sum.b"}]});
        assert_eq!(
            last(&top.to_string(), folder, "sum.y"),
            2.0 * alone,
            "{folder}: {file}"
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}
